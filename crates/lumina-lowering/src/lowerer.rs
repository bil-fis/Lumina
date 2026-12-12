use std::collections::HashMap;

use lumina_ast::*;
use lumina_diag::{Diagnostic, Label, Severity, Span};
use lumina_lir::{Chunk, ChunkKind, Constant, Op, ReturnKind, ValueType};
use lumina_sema::{ResolveCtx, SymbolTable, TypeId};

use crate::map::type_ref_to_value_type;

#[derive(Clone, Copy)]
enum JumpOp {
    Jump,
    JumpIfTrue,
    JumpIfFalse,
    JumpIfNull,
}

#[derive(Clone, Copy)]
enum LValue {
    Local(u16),
    Arg(u16),
}

/// A break/continue target frame for structured control flow.
#[derive(Debug)]
pub enum ControlFrame {
    /// A `while` or `for` loop frame.
    Loop {
        /// Target pc for `continue`; `usize::MAX` until a `for` update block is emitted.
        continue_target: usize,
        /// Unpatched `continue` jumps collected while `continue_target` is unknown.
        continue_jumps: Vec<usize>,
        /// Unpatched `break` jumps collected inside the loop body.
        break_jumps: Vec<usize>,
    },
    /// A `switch` frame; `continue` skips this frame and targets an outer loop.
    Switch {
        /// Unpatched `break` jumps collected inside case bodies.
        break_jumps: Vec<usize>,
    },
}

#[derive(Default)]
struct SwitchSetup {
    match_jumps: Vec<usize>,
    fail_jumps: Vec<usize>,
}

/// Lowers one method body into a LIR chunk.
pub struct MethodLowerer<'a> {
    /// Symbol table from semantic analysis.
    pub table: &'a SymbolTable,
    /// Chunk currently being built.
    pub chunk: Chunk,
    /// Diagnostics emitted for this chunk.
    pub diags: &'a mut Vec<Diagnostic>,
    /// Lexical scopes mapping names to local slots.
    pub scopes: Vec<HashMap<String, u16>>,
    /// Parameter name to argument slot mapping.
    pub arg_slots: HashMap<String, u16>,
    /// Whether lowering this chunk has failed.
    pub failed: bool,
    /// Break/continue target frames.
    pub control_stack: Vec<ControlFrame>,
    ns: Vec<Ident>,
    generics: Vec<Ident>,
}

impl<'a> MethodLowerer<'a> {
    /// Creates an empty method lowerer.
    pub fn new(table: &'a SymbolTable, diags: &'a mut Vec<Diagnostic>) -> Self {
        Self {
            table,
            chunk: Chunk {
                id: 0,
                name: String::new(),
                ops: Vec::new(),
                constants: Vec::new(),
                locals: Vec::new(),
                arg_count: 0,
                return_kind: ReturnKind::Void,
                kind: ChunkKind::Method,
                max_stack: 0,
            },
            diags,
            scopes: Vec::new(),
            arg_slots: HashMap::new(),
            failed: false,
            control_stack: Vec::new(),
            ns: Vec::new(),
            generics: Vec::new(),
        }
    }

    /// Lowers `method` into `self.chunk`; returns false when the chunk must be discarded.
    pub fn lower_method(
        &mut self,
        class_name: &str,
        method: &MethodDecl,
        class_id: Option<TypeId>,
        current_ns: &[Ident],
    ) -> bool {
        let _ = class_id;
        if method.body.is_none() {
            return false;
        }

        self.chunk.name = format!("{class_name}.{}", method_display_name(&method.name));
        self.chunk.kind = match &method.name {
            MethodName::Constructor => ChunkKind::Constructor,
            MethodName::Destructor => ChunkKind::Destructor,
            MethodName::Named(name) if name.name == class_name => ChunkKind::StaticCtor,
            _ => ChunkKind::Method,
        };
        self.chunk.return_kind = if method.return_type.is_some() {
            ReturnKind::Value
        } else {
            ReturnKind::Void
        };
        self.chunk.arg_count = method.params.len() as u16;
        self.ns = current_ns.to_vec();
        self.generics = method
            .generics
            .iter()
            .map(|param| param.name.clone())
            .collect();

        for (index, param) in method.params.iter().enumerate() {
            self.arg_slots.insert(param.name.name.clone(), index as u16);
        }

        if let Some(return_type) = &method.return_type {
            let _ = self.resolve_value_type(return_type);
        }

        self.push_scope();
        if let Some(body) = &method.body {
            for statement in &body.stmts {
                self.lower_stmt(statement);
                if self.failed {
                    break;
                }
            }
        }
        self.pop_scope();

        if !self.failed
            && self.chunk.return_kind == ReturnKind::Void
            && !matches!(
                self.chunk.ops.last(),
                Some(Op::RetVoid) | Some(Op::RetValue)
            )
        {
            self.emit(Op::RetVoid);
        }
        if !self.failed {
            self.ensure_valid_jump_targets();
        }
        self.control_stack.clear();
        !self.failed
    }

    fn ensure_valid_jump_targets(&mut self) {
        let max_target = self
            .chunk
            .ops
            .iter()
            .filter_map(|op| match op {
                Op::Jump(target)
                | Op::JumpIfTrue(target)
                | Op::JumpIfFalse(target)
                | Op::JumpIfNull(target) => Some(*target as usize),
                _ => None,
            })
            .max();
        if let Some(max_target) = max_target {
            while self.chunk.ops.len() <= max_target {
                self.emit(Op::Nop);
            }
        }
    }

    fn emit(&mut self, op: Op) {
        self.chunk.ops.push(op);
    }

    fn emit_jump(&mut self, kind: JumpOp) -> usize {
        let pc = self.chunk.ops.len();
        let op = match kind {
            JumpOp::Jump => Op::Jump(0),
            JumpOp::JumpIfTrue => Op::JumpIfTrue(0),
            JumpOp::JumpIfFalse => Op::JumpIfFalse(0),
            JumpOp::JumpIfNull => Op::JumpIfNull(0),
        };
        self.emit(op);
        pc
    }

    fn patch_to_here(&mut self, pc: usize) {
        let target = self.chunk.ops.len();
        self.patch_to(pc, target);
    }

    fn patch_to(&mut self, pc: usize, target: usize) {
        let Some(mut op) = self.chunk.ops.get(pc).cloned() else {
            return;
        };
        match &mut op {
            Op::Jump(value) => *value = target as u32,
            Op::JumpIfTrue(value) => *value = target as u32,
            Op::JumpIfFalse(value) => *value = target as u32,
            Op::JumpIfNull(value) => *value = target as u32,
            _ => return,
        }
        self.chunk.ops[pc] = op;
    }

    fn intern_string(&mut self, text: &str) -> u32 {
        for (index, constant) in self.chunk.constants.iter().enumerate() {
            if let Constant::String(existing) = constant {
                if existing == text {
                    return index as u32;
                }
            }
        }
        let index = self.chunk.constants.len() as u32;
        self.chunk.constants.push(Constant::String(text.to_owned()));
        index
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    fn declare_local(&mut self, name: &str, ty: ValueType) -> u16 {
        let index = self.chunk.locals.len() as u16;
        self.chunk.locals.push(lumina_lir::LocalSlot {
            name: name.to_owned(),
            ty,
        });
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), index);
        }
        index
    }

    fn lookup_local(&self, name: &str) -> Option<u16> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
    }

    fn unsupported(&mut self, span: Span, what: &str) {
        let message = format!("lowering not implemented: {what}");
        self.diags.push(Diagnostic {
            code: "LUM0700",
            severity: Severity::Error,
            message: message.clone(),
            span,
            labels: vec![Label { span, message }],
            notes: Vec::new(),
            suggestions: Vec::new(),
        });
        self.failed = true;
    }

    fn resolve_value_type(&mut self, ty: &TypeRef) -> ValueType {
        let ctx = ResolveCtx {
            current_ns: &self.ns,
            current_generics: &self.generics,
        };
        let table = self.table;
        let diags = &mut *self.diags;
        type_ref_to_value_type(ty, &ctx, table, diags)
    }

    fn lower_stmt(&mut self, stmt: &Stmt) {
        if self.failed {
            return;
        }
        match stmt {
            Stmt::Var(value) => {
                let value_type = self.resolve_value_type(&value.ty);
                let slot = self.declare_local(&value.name.name, value_type);
                match &value.initializer {
                    Some(initializer) => {
                        self.lower_expr(initializer);
                        if !self.failed {
                            self.emit(Op::StoreLocal(slot));
                        }
                    }
                    None => {
                        self.unsupported(value.span, "variable declaration without initializer")
                    }
                }
            }
            Stmt::Expr(value) => {
                self.lower_expr(&value.expr);
                if !self.failed {
                    self.emit(Op::Pop);
                }
            }
            Stmt::Block(block) => {
                self.push_scope();
                for statement in &block.stmts {
                    self.lower_stmt(statement);
                    if self.failed {
                        break;
                    }
                }
                self.pop_scope();
            }
            Stmt::Return(value) => match &value.expr {
                Some(expr) => {
                    self.lower_expr(expr);
                    if !self.failed {
                        self.emit(Op::RetValue);
                    }
                }
                None => self.emit(Op::RetVoid),
            },
            Stmt::Empty(_) => {}
            Stmt::If(value) => self.lower_if(value),
            Stmt::While(value) => self.lower_while(value),
            Stmt::For(value) => self.lower_for(value),
            Stmt::Switch(value) => self.lower_switch(value),
            Stmt::Break(span) => self.lower_break(*span),
            Stmt::Continue(span) => self.lower_continue(*span),
            Stmt::ForIn(_) => self.unsupported(stmt_span(stmt), "for-in statement"),
            Stmt::Throw(_) => self.unsupported(stmt_span(stmt), "throw statement"),
            Stmt::Try(_) => self.unsupported(stmt_span(stmt), "try statement"),
            Stmt::AssertIf(_) | Stmt::AssertMsg(_) => {
                self.unsupported(stmt_span(stmt), "assert statement")
            }
        }
    }

    fn lower_stmts(&mut self, stmts: &[Stmt]) {
        self.push_scope();
        for statement in stmts {
            self.lower_stmt(statement);
            if self.failed {
                break;
            }
        }
        self.pop_scope();
    }

    fn lower_block_statements(&mut self, block: &BlockStmt) {
        self.lower_stmts(&block.stmts);
    }

    fn lower_if(&mut self, value: &IfStmt) {
        self.lower_expr(&value.cond);
        if self.failed {
            return;
        }
        let to_else = self.emit_jump(JumpOp::JumpIfFalse);
        self.lower_block_statements(&value.then_branch);

        match &value.else_branch {
            Some(ElseBranch::Else(block)) => {
                let to_end = self.emit_jump(JumpOp::Jump);
                self.patch_to_here(to_else);
                self.lower_block_statements(block);
                self.patch_to_here(to_end);
            }
            Some(ElseBranch::ElseIf(nested)) => {
                let to_end = self.emit_jump(JumpOp::Jump);
                self.patch_to_here(to_else);
                self.lower_if(nested);
                self.patch_to_here(to_end);
            }
            None => self.patch_to_here(to_else),
        }
    }

    fn lower_while(&mut self, value: &WhileStmt) {
        let loop_start = self.chunk.ops.len();
        self.lower_expr(&value.cond);
        if self.failed {
            return;
        }
        let to_end = self.emit_jump(JumpOp::JumpIfFalse);
        self.control_stack.push(ControlFrame::Loop {
            continue_target: loop_start,
            continue_jumps: Vec::new(),
            break_jumps: Vec::new(),
        });

        self.lower_block_statements(&value.body);
        self.emit(Op::Jump(loop_start as u32));
        let end_pc = self.chunk.ops.len();
        self.patch_to(to_end, end_pc);
        self.finish_loop_frame(end_pc);
    }

    fn lower_for(&mut self, value: &ForStmt) {
        self.push_scope();
        if let Some(init) = &value.init {
            self.lower_stmt(init);
            if self.failed {
                self.pop_scope();
                return;
            }
        }

        let cond_start = self.chunk.ops.len();
        let to_end = match &value.cond {
            Some(cond) => {
                self.lower_expr(cond);
                if self.failed {
                    self.pop_scope();
                    return;
                }
                Some(self.emit_jump(JumpOp::JumpIfFalse))
            }
            None => None,
        };

        self.control_stack.push(ControlFrame::Loop {
            continue_target: usize::MAX,
            continue_jumps: Vec::new(),
            break_jumps: Vec::new(),
        });
        self.lower_block_statements(&value.body);

        let update_start = self.chunk.ops.len();
        let mut continue_jumps = Vec::new();
        if let Some(ControlFrame::Loop {
            continue_target,
            continue_jumps: pending,
            ..
        }) = self.control_stack.last_mut()
        {
            *continue_target = update_start;
            continue_jumps = std::mem::take(pending);
        }
        for jump in continue_jumps {
            self.patch_to(jump, update_start);
        }

        if let Some(update) = &value.update {
            self.lower_stmt(update);
        }
        self.emit(Op::Jump(cond_start as u32));
        let end_pc = self.chunk.ops.len();
        if let Some(jump) = to_end {
            self.patch_to(jump, end_pc);
        }
        self.finish_loop_frame(end_pc);
        self.pop_scope();
    }

    fn finish_loop_frame(&mut self, end_pc: usize) {
        let mut break_jumps = Vec::new();
        if let Some(ControlFrame::Loop {
            break_jumps: jumps, ..
        }) = self.control_stack.pop()
        {
            break_jumps = jumps;
        }
        for jump in break_jumps {
            self.patch_to(jump, end_pc);
        }
    }

    fn lower_break(&mut self, span: Span) {
        if self.control_stack.is_empty() {
            self.unsupported(span, "break outside loop or switch");
            return;
        }
        let jump = self.chunk.ops.len();
        self.emit(Op::Jump(0));
        match self.control_stack.last_mut() {
            Some(ControlFrame::Loop { break_jumps, .. })
            | Some(ControlFrame::Switch { break_jumps }) => break_jumps.push(jump),
            None => self.unsupported(span, "break outside loop or switch"),
        }
    }

    fn lower_continue(&mut self, span: Span) {
        let Some(index) = self
            .control_stack
            .iter()
            .rposition(|frame| matches!(frame, ControlFrame::Loop { .. }))
        else {
            self.unsupported(span, "continue outside loop");
            return;
        };
        let jump = self.chunk.ops.len();
        self.emit(Op::Jump(0));
        let target = match &mut self.control_stack[index] {
            ControlFrame::Loop {
                continue_target,
                continue_jumps,
                ..
            } => {
                if *continue_target == usize::MAX {
                    continue_jumps.push(jump);
                    None
                } else {
                    Some(*continue_target)
                }
            }
            _ => None,
        };
        if let Some(target) = target {
            self.patch_to(jump, target);
        }
    }

    fn lower_switch(&mut self, value: &SwitchStmt) {
        self.lower_expr(&value.value);
        if self.failed {
            return;
        }
        self.control_stack.push(ControlFrame::Switch {
            break_jumps: Vec::new(),
        });

        let mut setups = Vec::with_capacity(value.cases.len());
        let mut pending_fail_jumps: Vec<usize> = Vec::new();
        for case in &value.cases {
            let compare_start = self.chunk.ops.len();
            for jump in pending_fail_jumps.drain(..) {
                self.patch_to(jump, compare_start);
            }
            let mut setup = SwitchSetup {
                match_jumps: Vec::new(),
                fail_jumps: Vec::new(),
            };
            for pattern in &case.patterns {
                match pattern {
                    Pattern::Const(expr) => {
                        self.emit(Op::Dup);
                        self.lower_expr(expr);
                        self.emit(Op::Eq);
                        setup.match_jumps.push(self.emit_jump(JumpOp::JumpIfTrue));
                    }
                    Pattern::Type { .. } => {
                        self.unsupported(
                            pattern_span(pattern, value.span),
                            "type pattern in switch",
                        );
                        self.control_stack.pop();
                        return;
                    }
                    Pattern::Or(patterns) => {
                        for item in patterns {
                            match item {
                                Pattern::Const(expr) => {
                                    self.emit(Op::Dup);
                                    self.lower_expr(expr);
                                    self.emit(Op::Eq);
                                    setup.match_jumps.push(self.emit_jump(JumpOp::JumpIfTrue));
                                }
                                _ => {
                                    self.unsupported(
                                        pattern_span(item, value.span),
                                        "nested Or pattern",
                                    );
                                    self.control_stack.pop();
                                    return;
                                }
                            }
                        }
                    }
                }
            }
            setup.fail_jumps.push(self.emit_jump(JumpOp::Jump));

            if let Some(guard) = &case.guard {
                let guard_pc = self.chunk.ops.len();
                for jump in setup.match_jumps.drain(..) {
                    self.patch_to(jump, guard_pc);
                }
                self.lower_expr(guard);
                let guard_fail = self.emit_jump(JumpOp::JumpIfFalse);
                setup.fail_jumps.push(guard_fail);
                setup.match_jumps.push(self.emit_jump(JumpOp::Jump));
            }
            pending_fail_jumps.extend(setup.fail_jumps.iter().copied());
            setups.push(setup);
        }

        let no_match_start = self.chunk.ops.len();
        for jump in pending_fail_jumps {
            self.patch_to(jump, no_match_start);
        }
        self.emit(Op::Pop);
        let to_default = self.emit_jump(JumpOp::Jump);

        let mut body_end_jumps = Vec::new();
        for (setup, case) in setups.iter_mut().zip(value.cases.iter()) {
            let body_start = self.chunk.ops.len();
            for jump in &setup.match_jumps {
                self.patch_to(*jump, body_start);
            }
            self.emit(Op::Pop);
            self.lower_stmts(&case.body);
            if !self.failed {
                body_end_jumps.push(self.emit_jump(JumpOp::Jump));
            }
        }

        let default_start = self.chunk.ops.len();
        self.patch_to(to_default, default_start);
        if let Some(default_body) = &value.default {
            self.lower_stmts(default_body);
        }

        let end_pc = self.chunk.ops.len();
        for jump in body_end_jumps {
            self.patch_to(jump, end_pc);
        }
        let mut break_jumps = Vec::new();
        if let Some(ControlFrame::Switch { break_jumps: jumps }) = self.control_stack.pop() {
            break_jumps = jumps;
        }
        for jump in break_jumps {
            self.patch_to(jump, end_pc);
        }
    }

    fn lower_expr(&mut self, expr: &Expr) {
        if self.failed {
            return;
        }
        match expr {
            Expr::Int(value) => {
                if let Some(constant) = int_literal_value(&value.raw, &value.suffix) {
                    self.emit(constant);
                } else {
                    self.unsupported(value.span, "integer literal");
                }
            }
            Expr::Float(value) => {
                if let Some(number) = parse_float(&value.raw) {
                    match value.suffix {
                        Some(NumericSuffix::Float) => self.emit(Op::PushFloat(number as f32)),
                        _ => self.emit(Op::PushDouble(number)),
                    }
                } else {
                    self.unsupported(value.span, "float literal");
                }
            }
            Expr::Char(value) => {
                if let Some(ch) = parse_char(&value.raw) {
                    self.emit(Op::PushChar(ch));
                } else {
                    self.unsupported(value.span, "char literal");
                }
            }
            Expr::String(value) => {
                let text = match value.kind {
                    StringLitKind::Normal => parse_normal_string(&value.raw),
                    StringLitKind::Verbatim => Some(value.raw.replace("\"\"", "\"")),
                    StringLitKind::Multiline => Some(value.raw.clone()),
                };
                if let Some(text) = text {
                    let index = self.intern_string(&text);
                    self.emit(Op::PushString(index));
                } else {
                    self.unsupported(value.span, "string literal");
                }
            }
            Expr::Bool(value) => self.emit(Op::PushBool(value.value)),
            Expr::Null(_) => self.emit(Op::PushNull),
            Expr::Path(value) => {
                if value.path.segments.len() != 1 {
                    self.unsupported(value.span, "multi-segment path expression");
                    return;
                }
                let name = &value.path.segments[0].name;
                if let Some(slot) = self.lookup_local(name) {
                    self.emit(Op::LoadLocal(slot));
                } else if let Some(slot) = self.arg_slots.get(name).copied() {
                    self.emit(Op::LoadArg(slot));
                } else {
                    self.unsupported(value.span, "path expression that is not a local or arg");
                }
            }
            Expr::Paren(value) => self.lower_expr(&value.inner),
            Expr::Binary(value) => self.lower_binary(value),
            Expr::Unary(value) => self.lower_unary(value),
            Expr::Ternary(value) => self.lower_ternary(value),
            Expr::Assign(value) => self.lower_assign(value),
            Expr::Interpolated(_) => self.unsupported(expr.span(), "interpolated string"),
            Expr::ArrayLit(_) => self.unsupported(expr.span(), "array literal"),
            Expr::Call(_) => self.unsupported(expr.span(), "method call"),
            Expr::Member(_) => self.unsupported(expr.span(), "member access"),
            Expr::NullCondMember(_) => {
                self.unsupported(expr.span(), "null-conditional member access")
            }
            Expr::Index(_) => self.unsupported(expr.span(), "index expression"),
            Expr::New(_) => self.unsupported(expr.span(), "new expression"),
            Expr::NewArray(_) => self.unsupported(expr.span(), "new array expression"),
            Expr::Cast(_) => self.unsupported(expr.span(), "cast expression"),
            Expr::Is(_) => self.unsupported(expr.span(), "is expression"),
            Expr::As(_) => self.unsupported(expr.span(), "as expression"),
            Expr::Range(_) => self.unsupported(expr.span(), "range expression"),
            Expr::Lambda(_) => self.unsupported(expr.span(), "lambda expression"),
            Expr::Typeof(_) => self.unsupported(expr.span(), "typeof expression"),
            Expr::Sizeof(_) => self.unsupported(expr.span(), "sizeof expression"),
            Expr::Nameof(_) => self.unsupported(expr.span(), "nameof expression"),
        }
    }

    fn lower_binary(&mut self, value: &BinaryExpr) {
        if let Some(op) = map_binary_op(&value.op) {
            self.lower_expr(&value.lhs);
            self.lower_expr(&value.rhs);
            self.emit(op);
            return;
        }
        match value.op.clone() {
            BinaryOp::LogAnd => {
                self.lower_expr(&value.lhs);
                self.emit(Op::Dup);
                let end = self.emit_jump(JumpOp::JumpIfFalse);
                self.emit(Op::Pop);
                self.lower_expr(&value.rhs);
                self.patch_to_here(end);
            }
            BinaryOp::LogOr => {
                self.lower_expr(&value.lhs);
                self.emit(Op::Dup);
                let end = self.emit_jump(JumpOp::JumpIfTrue);
                self.emit(Op::Pop);
                self.lower_expr(&value.rhs);
                self.patch_to_here(end);
            }
            BinaryOp::NullCoalesce => {
                self.lower_expr(&value.lhs);
                self.emit(Op::Dup);
                let null = self.emit_jump(JumpOp::JumpIfNull);
                let end = self.emit_jump(JumpOp::Jump);
                self.patch_to_here(null);
                self.emit(Op::Pop);
                self.lower_expr(&value.rhs);
                self.patch_to_here(end);
            }
            BinaryOp::Range | BinaryOp::RangeInclusive => {
                self.unsupported(value.span, "range expression");
            }
            _ => self.unsupported(value.span, "binary operator"),
        }
    }

    fn lower_unary(&mut self, value: &UnaryExpr) {
        match value.op {
            UnaryOp::Neg | UnaryOp::Not | UnaryOp::BitNot => {
                self.lower_expr(&value.operand);
                let op = match value.op {
                    UnaryOp::Neg => Op::Neg,
                    UnaryOp::Not => Op::Not,
                    UnaryOp::BitNot => Op::BitNot,
                    _ => return,
                };
                self.emit(op);
            }
            UnaryOp::PreIncrement
            | UnaryOp::PreDecrement
            | UnaryOp::PostIncrement
            | UnaryOp::PostDecrement => {
                let Some(target) = self.resolve_lvalue(&value.operand) else {
                    return;
                };
                let is_post = matches!(value.op, UnaryOp::PostIncrement | UnaryOp::PostDecrement);
                self.emit_load(target);
                if is_post {
                    self.emit(Op::Dup);
                }
                self.emit(Op::PushInt(1));
                self.emit(
                    if matches!(value.op, UnaryOp::PreIncrement | UnaryOp::PostIncrement) {
                        Op::Add
                    } else {
                        Op::Sub
                    },
                );
                if !is_post {
                    self.emit(Op::Dup);
                }
                self.emit_store(target);
            }
        }
    }

    fn lower_ternary(&mut self, value: &TernaryExpr) {
        self.lower_expr(&value.cond);
        let else_pc = self.emit_jump(JumpOp::JumpIfFalse);
        self.lower_expr(&value.then_expr);
        let end = self.emit_jump(JumpOp::Jump);
        self.patch_to_here(else_pc);
        self.lower_expr(&value.else_expr);
        self.patch_to_here(end);
    }

    fn lower_assign(&mut self, value: &AssignExpr) {
        let Some(target) = self.resolve_lvalue(&value.target) else {
            return;
        };
        if matches!(value.op, AssignOp::NullCoalesceAssign) {
            self.emit_load(target);
            self.emit(Op::Dup);
            let null = self.emit_jump(JumpOp::JumpIfNull);
            let end = self.emit_jump(JumpOp::Jump);
            self.patch_to_here(null);
            self.emit(Op::Pop);
            self.lower_expr(&value.value);
            self.emit(Op::Dup);
            self.emit_store(target);
            self.patch_to_here(end);
            return;
        }
        if matches!(value.op, AssignOp::Assign) {
            self.lower_expr(&value.value);
            self.emit(Op::Dup);
            self.emit_store(target);
            return;
        }
        if let Some(op) = map_assign_op(&value.op) {
            self.emit_load(target);
            self.lower_expr(&value.value);
            self.emit(op);
            self.emit(Op::Dup);
            self.emit_store(target);
        } else {
            self.unsupported(value.span, "assignment operator");
        }
    }

    fn resolve_lvalue(&mut self, expr: &Expr) -> Option<LValue> {
        if let Expr::Path(value) = expr {
            if value.path.segments.len() == 1 {
                let name = &value.path.segments[0].name;
                if let Some(slot) = self.lookup_local(name) {
                    return Some(LValue::Local(slot));
                }
                if let Some(slot) = self.arg_slots.get(name).copied() {
                    return Some(LValue::Arg(slot));
                }
            }
        }
        self.unsupported(expr.span(), "assignment target must be a local variable");
        None
    }

    fn emit_load(&mut self, target: LValue) {
        match target {
            LValue::Local(slot) => self.emit(Op::LoadLocal(slot)),
            LValue::Arg(slot) => self.emit(Op::LoadArg(slot)),
        }
    }

    fn emit_store(&mut self, target: LValue) {
        match target {
            LValue::Local(slot) => self.emit(Op::StoreLocal(slot)),
            LValue::Arg(slot) => self.emit(Op::StoreArg(slot)),
        }
    }
}

fn method_display_name(name: &MethodName) -> String {
    match name {
        MethodName::Constructor => "_init".to_owned(),
        MethodName::Destructor => "_destroy".to_owned(),
        MethodName::Named(ident) => ident.name.clone(),
        MethodName::Operator(op) => format!("operator{op:?}"),
    }
}

fn stmt_span(stmt: &Stmt) -> Span {
    match stmt {
        Stmt::Var(value) => value.span,
        Stmt::Expr(value) => value.span,
        Stmt::Block(value) => value.span,
        Stmt::If(value) => value.span,
        Stmt::While(value) => value.span,
        Stmt::For(value) => value.span,
        Stmt::ForIn(value) => value.span,
        Stmt::Switch(value) => value.span,
        Stmt::Break(span) | Stmt::Continue(span) | Stmt::Empty(span) => *span,
        Stmt::Return(value) => value.span,
        Stmt::Throw(value) => value.span,
        Stmt::Try(value) => value.span,
        Stmt::AssertIf(value) => value.span,
        Stmt::AssertMsg(value) => value.span,
    }
}

fn pattern_span(pattern: &Pattern, fallback: Span) -> Span {
    match pattern {
        Pattern::Const(expr) => expr.span(),
        Pattern::Type { ty, .. } => ty.span,
        Pattern::Or(patterns) => patterns
            .first()
            .map_or(fallback, |item| pattern_span(item, fallback)),
    }
}

fn map_binary_op(op: &BinaryOp) -> Option<Op> {
    Some(match op {
        BinaryOp::Add => Op::Add,
        BinaryOp::Sub => Op::Sub,
        BinaryOp::Mul => Op::Mul,
        BinaryOp::Div => Op::Div,
        BinaryOp::Rem => Op::Rem,
        BinaryOp::Eq => Op::Eq,
        BinaryOp::Ne => Op::Ne,
        BinaryOp::Lt => Op::Lt,
        BinaryOp::Gt => Op::Gt,
        BinaryOp::Le => Op::Le,
        BinaryOp::Ge => Op::Ge,
        BinaryOp::BitAnd => Op::BitAnd,
        BinaryOp::BitOr => Op::BitOr,
        BinaryOp::BitXor => Op::BitXor,
        BinaryOp::Shl => Op::Shl,
        BinaryOp::Shr => Op::Shr,
        BinaryOp::LogAnd | BinaryOp::LogOr | BinaryOp::NullCoalesce => return None,
        BinaryOp::Range | BinaryOp::RangeInclusive => return None,
    })
}

fn map_assign_op(op: &AssignOp) -> Option<Op> {
    Some(match op {
        AssignOp::AddAssign => Op::Add,
        AssignOp::SubAssign => Op::Sub,
        AssignOp::MulAssign => Op::Mul,
        AssignOp::DivAssign => Op::Div,
        AssignOp::RemAssign => Op::Rem,
        AssignOp::BitAndAssign => Op::BitAnd,
        AssignOp::BitOrAssign => Op::BitOr,
        AssignOp::BitXorAssign => Op::BitXor,
        AssignOp::ShlAssign => Op::Shl,
        AssignOp::ShrAssign => Op::Shr,
        AssignOp::Assign | AssignOp::NullCoalesceAssign => return None,
    })
}

fn int_literal_value(raw: &str, suffix: &Option<NumericSuffix>) -> Option<Op> {
    let cleaned = raw.replace('_', "");
    let lower = cleaned.to_ascii_lowercase();
    let (digits, radix) = if let Some(rest) = lower.strip_prefix("0x") {
        (rest.strip_suffix('l').unwrap_or(rest), 16)
    } else if let Some(rest) = lower.strip_prefix("0b") {
        (rest.strip_suffix('l').unwrap_or(rest), 2)
    } else if let Some(rest) = lower.strip_prefix("0o") {
        (rest.strip_suffix('l').unwrap_or(rest), 8)
    } else {
        let rest = lower
            .strip_suffix('l')
            .or_else(|| lower.strip_suffix('f'))
            .or_else(|| lower.strip_suffix('d'))
            .unwrap_or(&lower);
        (rest, 10)
    };
    let number = i64::from_str_radix(digits, radix).ok()?;
    if matches!(suffix, Some(NumericSuffix::Long)) {
        return Some(Op::PushLong(number));
    }
    if number >= i32::MIN as i64 && number <= i32::MAX as i64 {
        Some(Op::PushInt(number as i32))
    } else {
        Some(Op::PushLong(number))
    }
}

fn parse_float(raw: &str) -> Option<f64> {
    let cleaned = raw.replace('_', "");
    let lower = cleaned.to_ascii_lowercase();
    let digits = lower
        .strip_suffix('f')
        .or_else(|| lower.strip_suffix('d'))
        .unwrap_or(&lower);
    digits.parse::<f64>().ok()
}

fn parse_char(raw: &str) -> Option<char> {
    let inner = raw
        .strip_prefix('\'')
        .and_then(|text| text.strip_suffix('\''))
        .unwrap_or(raw);
    let mut chars = inner.chars();
    let first = chars.next()?;
    if first != '\\' {
        return Some(first);
    }
    match chars.next()? {
        'n' => Some('\n'),
        't' => Some('\t'),
        'r' => Some('\r'),
        '\'' => Some('\''),
        '\\' => Some('\\'),
        '0' => Some('\0'),
        'x' => {
            let digits: String = chars.by_ref().take(2).collect();
            char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
        }
        'u' => {
            let digits: String = chars.by_ref().take(4).collect();
            char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
        }
        _ => None,
    }
}

fn parse_normal_string(raw: &str) -> Option<String> {
    let mut result = String::new();
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            result.push(ch);
            continue;
        }
        match chars.next()? {
            'n' => result.push('\n'),
            't' => result.push('\t'),
            'r' => result.push('\r'),
            '"' => result.push('"'),
            '\\' => result.push('\\'),
            '0' => result.push('\0'),
            'x' => {
                let digits: String = chars.by_ref().take(2).collect();
                result.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
            }
            'u' => {
                let digits: String = chars.by_ref().take(4).collect();
                result.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
            }
            _ => return None,
        }
    }
    Some(result)
}
