use std::collections::HashMap;

use lumina_ast::*;
use lumina_diag::{Diagnostic, Label, Severity, Span};
use lumina_lir::{
    CatchType, Chunk, ChunkKind, Constant, ExceptionEntry, LirField, LirMethod, LirTypeInfo, Op,
    Program, ReturnKind, ValueType,
};
use lumina_sema::{
    resolve_type_ref, ConstValue, MemberHandle, MemberKind, MethodHandle, ResolveCtx, SemTy,
    SymbolTable, TypeId,
};

use crate::link::substitute_generic_params;
use crate::link::MonoPlan;
use crate::map::{sem_ty_to_value_type, type_ref_to_value_type};

/// Context for lowering a monomorphized method body.
#[derive(Debug, Clone)]
pub struct InstantiationContext {
    pub base_type_id: TypeId,
    pub new_type_id: u32,
    pub type_args: Vec<SemTy>,
}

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

/// A lambda body queued for second-pass lowering.
#[derive(Clone, Debug)]
pub struct PendingLambda {
    /// Chunk index reserved for this lambda.
    pub chunk_idx: u32,
    /// Lambda parameters.
    pub params: Vec<Param>,
    /// Declared return type, if any.
    pub return_type: Option<TypeRef>,
    /// Lambda body.
    pub body: BlockStmt,
    /// Enclosing type, retained for semantic lookup.
    pub class_id: Option<TypeId>,
    /// Enclosing namespace path.
    pub current_ns: Vec<Ident>,
    /// Source span for diagnostics.
    pub span: Span,
}

#[derive(Default)]
struct SwitchSetup {
    match_jumps: Vec<usize>,
    fail_jumps: Vec<usize>,
    /// Local slot for a type-pattern binding, when present.
    bind_slot: Option<u16>,
    /// Name of the type-pattern binding.
    bind_name: Option<String>,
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
    /// Methods selected at call sites.
    pub resolved_calls: &'a HashMap<Span, MethodHandle>,
    /// Fields selected at access sites.
    pub resolved_members: &'a HashMap<Span, MemberHandle>,
    /// Constant values selected at reference sites.
    pub resolved_consts: &'a HashMap<Span, ConstValue>,
    /// Inferred types of checked expressions.
    pub expr_types: &'a HashMap<Span, SemTy>,
    /// Methods selected by method-reference expressions.
    pub resolved_method_refs: &'a HashMap<Span, MethodHandle>,
    /// Lambdas queued for chunk generation.
    pub pending_lambdas: &'a mut Vec<PendingLambda>,
    /// Counter used to name lambda chunks.
    pub lambda_counter: &'a mut u32,
    /// Program being built, used to reserve lambda chunks.
    pub program: &'a mut Program,
    /// Current enclosing type.
    pub class_id: Option<TypeId>,
    /// Auto-property initializers to emit in constructors.
    pub property_initializers: Vec<(u32, Expr)>,
    /// Method references to methods lowered later: (op index, flat method index).
    pub pending_delegates: Vec<(u32, u32)>,
    /// Whether the current expression is the root of an expression statement.
    pub in_expr_stmt: bool,
    /// LIR type metadata.
    pub program_types: &'a [LirTypeInfo],
    /// LIR field metadata.
    pub program_fields: &'a [LirField],
    /// LIR method metadata.
    pub program_methods: &'a [LirMethod],
    /// Maps flat method indices to `Program::extern_functions` indices.
    pub extern_map: HashMap<u32, u32>,
    /// Monomorphization metadata (type instances and method remaps).
    pub mono_plan: Option<&'a MonoPlan>,
    /// Current instantiation being lowered, if any.
    pub current_instantiation: Option<InstantiationContext>,
    /// Generic parameter substitution (e.g. `T` -> `Int`).
    pub type_subst: HashMap<String, SemTy>,
    ns: Vec<Ident>,
    generics: Vec<Ident>,
}

impl<'a> MethodLowerer<'a> {
    /// Creates an empty method lowerer.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        table: &'a SymbolTable,
        diags: &'a mut Vec<Diagnostic>,
        program: &'a mut Program,
        resolved_calls: &'a HashMap<Span, MethodHandle>,
        resolved_members: &'a HashMap<Span, MemberHandle>,
        resolved_consts: &'a HashMap<Span, ConstValue>,
        expr_types: &'a HashMap<Span, SemTy>,
        resolved_method_refs: &'a HashMap<Span, MethodHandle>,
        pending_lambdas: &'a mut Vec<PendingLambda>,
        lambda_counter: &'a mut u32,
        program_types: &'a [LirTypeInfo],
        program_fields: &'a [LirField],
        program_methods: &'a [LirMethod],
        mono_plan: Option<&'a MonoPlan>,
    ) -> Self {
        Self {
            table,
            program,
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
                is_static: false,
                exception_table: Vec::new(),
                safepoints: Vec::new(),
                stack_maps: Vec::new(),
            },
            diags,
            scopes: Vec::new(),
            arg_slots: HashMap::new(),
            failed: false,
            control_stack: Vec::new(),
            resolved_calls,
            resolved_members,
            resolved_consts,
            expr_types,
            resolved_method_refs,
            pending_lambdas,
            lambda_counter,
            class_id: None,
            property_initializers: Vec::new(),
            pending_delegates: Vec::new(),
            in_expr_stmt: false,
            program_types,
            program_fields,
            program_methods,
            extern_map: crate::link::collect_extern_functions(table).1,
            mono_plan,
            current_instantiation: None,
            type_subst: HashMap::new(),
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
        let returns_void = method
            .return_type
            .as_ref()
            .is_some_and(|ty| matches!(ty.kind, lumina_ast::TypeRefKind::Void));
        self.chunk.return_kind = if returns_void || method.return_type.is_none() {
            ReturnKind::Void
        } else {
            ReturnKind::Value
        };
        self.chunk.arg_count = method.params.len() as u16;
        self.chunk.is_static = method.is_static;
        self.ns = current_ns.to_vec();
        self.class_id = class_id;
        self.generics = method
            .generics
            .iter()
            .map(|param| param.name.clone())
            .collect();

        let arg_base = u16::from(!method.is_static);
        for (index, param) in method.params.iter().enumerate() {
            self.arg_slots
                .insert(param.name.name.clone(), index as u16 + arg_base);
        }

        if matches!(method.name, MethodName::Constructor) {
            self.emit_parent_constructor(class_id, method.span);
            if self.failed {
                return false;
            }
            let initializers = self.property_initializers.clone();
            for (field_idx, expr) in initializers {
                let field = self.program_fields.get(field_idx as usize);
                let Some(field) = field else {
                    self.unsupported(method.span, "property initializer field out of bounds");
                    return false;
                };
                if field.is_static {
                    self.lower_expr(&expr);
                    self.emit(Op::StoreStaticField(field_idx));
                } else {
                    self.emit(Op::LoadArg(0));
                    self.lower_expr(&expr);
                    self.emit(Op::StoreField(field.local_slot));
                }
                if self.failed {
                    return false;
                }
            }
        }

        if let Some(return_type) = &method.return_type {
            if !matches!(return_type.kind, lumina_ast::TypeRefKind::Void) {
                let _ = self.resolve_value_type(return_type);
            }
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

    fn emit_parent_constructor(&mut self, class_id: Option<TypeId>, span: Span) {
        let Some(id) = class_id else {
            return;
        };
        let Some(info) = self.table.types.get(id.0 as usize).cloned() else {
            return;
        };
        let Some(parent) = info
            .extends_resolved
            .iter()
            .find_map(|extend| match extend.ty {
                SemTy::Class(parent) => Some(parent),
                _ => None,
            })
        else {
            return;
        };
        let Some(parent_info) = self.table.types.get(parent.0 as usize).cloned() else {
            return;
        };
        let Some(ctor) = parent_info
            .members
            .methods
            .values()
            .flatten()
            .find(|method| matches!(method.name, MethodName::Constructor))
            .cloned()
        else {
            return;
        };
        let method_idx = ctor.flat_index as usize;
        let arg_count = self
            .program_methods
            .get(method_idx)
            .map_or(ctor.params.len() as u16, |method| method.arg_count);
        if arg_count > 0 {
            self.unsupported(span, "parent constructor with parameters");
            return;
        }
        self.emit(Op::LoadArg(0));
        self.emit(Op::Call(method_idx as u32));
    }

    /// Lowers one synthesized property accessor into its reserved chunk.
    pub fn lower_property_accessor(
        &mut self,
        property: &PropertyDecl,
        is_getter: bool,
        backing_field_idx: Option<u32>,
    ) -> bool {
        self.arg_slots.clear();
        self.scopes.clear();
        self.control_stack.clear();
        self.failed = false;
        let arg_base = u16::from(!property.is_static);
        if !is_getter {
            let parameter = property
                .setter
                .as_ref()
                .and_then(|setter| setter.param.as_ref())
                .map(|param| param.name.clone())
                .unwrap_or_else(|| "value".to_owned());
            self.arg_slots.insert(parameter, arg_base);
        }
        self.push_scope();
        if is_getter {
            if let Some(body) = &property.getter {
                for statement in &body.stmts {
                    self.lower_stmt(statement);
                    if self.failed {
                        break;
                    }
                }
            } else if let Some(field_idx) = backing_field_idx {
                let field = self.program_fields.get(field_idx as usize);
                if let Some(field) = field {
                    if field.is_static {
                        self.emit(Op::LoadStaticField(field_idx));
                    } else {
                        self.emit(Op::LoadArg(0));
                        self.emit(Op::LoadField(field.local_slot));
                    }
                    self.emit(Op::RetValue);
                } else {
                    self.unsupported(property.span, "property backing field out of bounds");
                }
            } else {
                self.unsupported(property.span, "property getter without backing field");
            }
        } else if let Some(setter) = &property.setter {
            for statement in &setter.body.stmts {
                self.lower_stmt(statement);
                if self.failed {
                    break;
                }
            }
        } else if let Some(field_idx) = backing_field_idx {
            let field = self.program_fields.get(field_idx as usize);
            if let Some(field) = field {
                if field.is_static {
                    self.emit(Op::LoadArg(0));
                    self.emit(Op::StoreStaticField(field_idx));
                } else {
                    self.emit(Op::LoadArg(0));
                    self.emit(Op::LoadArg(arg_base));
                    self.emit(Op::StoreField(field.local_slot));
                }
            } else {
                self.unsupported(property.span, "property backing field out of bounds");
            }
        } else {
            self.unsupported(property.span, "property setter without backing field");
        }
        self.pop_scope();
        if !self.failed
            && !is_getter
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
        !self.failed
    }

    /// Lowers a queued lambda body into its reserved chunk.
    pub fn lower_lambda_body(&mut self, lambda: &PendingLambda) -> bool {
        let Some(chunk) = self.program.chunks.get(lambda.chunk_idx as usize).cloned() else {
            self.unsupported(lambda.span, "lambda chunk index out of bounds");
            return false;
        };
        self.chunk = chunk;
        self.arg_slots.clear();
        self.scopes.clear();
        self.control_stack.clear();
        self.failed = false;
        self.class_id = lambda.class_id;
        self.ns = lambda.current_ns.clone();
        self.generics.clear();
        for (index, param) in lambda.params.iter().enumerate() {
            self.arg_slots.insert(param.name.name.clone(), index as u16);
        }
        self.push_scope();
        for statement in &lambda.body.stmts {
            self.lower_stmt(statement);
            if self.failed {
                break;
            }
        }
        self.pop_scope();
        let returns_void = lambda
            .return_type
            .as_ref()
            .is_none_or(|ty| matches!(ty.kind, lumina_ast::TypeRefKind::Void));
        if !self.failed
            && returns_void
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
        !self.failed
    }

    /// Builds a per-type static initializer chunk from field initializer expressions.
    /// Each initializer is lowered and stored into its static field slot.
    pub fn lower_static_init(
        &mut self,
        type_name: &str,
        inits: &[(u32, Expr)],
        ctor_method: Option<u32>,
    ) -> bool {
        self.chunk.name = format!("{type_name}.<static_init>");
        self.chunk.kind = ChunkKind::StaticCtor;
        self.chunk.is_static = true;
        self.chunk.arg_count = 0;
        self.chunk.return_kind = ReturnKind::Void;
        self.chunk.ops.clear();
        self.chunk.constants.clear();
        self.chunk.locals.clear();
        self.chunk.max_stack = 0;
        self.class_id = None;
        self.scopes.clear();
        self.arg_slots.clear();
        self.control_stack.clear();
        self.failed = false;
        self.push_scope();
        for (field_idx, expr) in inits {
            self.lower_expr(expr);
            self.emit(Op::StoreStaticField(*field_idx));
            if self.failed {
                break;
            }
        }
        self.pop_scope();
        if !self.failed {
            // C# semantics: field initializers run before the static
            // constructor body. Call the static ctor as a separate chunk so
            // its local slots stay independent of this init chunk.
            if let Some(method_idx) = ctor_method {
                self.emit(Op::Call(method_idx));
            }
            if !matches!(self.chunk.ops.last(), Some(Op::RetVoid)) {
                self.emit(Op::RetVoid);
            }
        }
        !self.failed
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

    fn const_value(&self, span: Span) -> Option<ConstValue> {
        self.resolved_consts.get(&span).cloned().or_else(|| {
            self.resolved_consts
                .iter()
                .find(|(key, _)| key.file == span.file && key.start == span.start)
                .map(|(_, value)| value.clone())
        })
    }

    fn member_handle(&self, span: Span) -> Option<MemberHandle> {
        self.resolved_members.get(&span).cloned().or_else(|| {
            self.resolved_members
                .iter()
                .find(|(key, _)| key.file == span.file && key.start == span.start)
                .map(|(_, handle)| handle.clone())
        })
    }

    fn expr_type(&self, span: Span) -> Option<SemTy> {
        let ty = self.expr_types.get(&span).cloned().or_else(|| {
            self.expr_types
                .iter()
                .find(|(key, _)| key.file == span.file && key.start == span.start)
                .map(|(_, ty)| ty.clone())
        })?;
        Some(substitute_generic_params(&ty, &self.type_subst))
    }

    /// Remaps a generic template method handle to its monomorphized instance.
    fn remap_method(&self, flat_index: u32, new_type_id: Option<u32>) -> u32 {
        let Some(new_type_id) = new_type_id else {
            return flat_index;
        };
        let Some(plan) = self.mono_plan else {
            return flat_index;
        };
        plan.method_remap
            .get(&(flat_index, new_type_id))
            .copied()
            .unwrap_or(flat_index)
    }

    fn quiet_sem_type(&self, ty: &TypeRef) -> SemTy {
        let ctx = ResolveCtx {
            current_ns: &self.ns,
            current_generics: &self.generics,
        };
        let mut ignored = Vec::new();
        let sem = resolve_type_ref(ty, &ctx, self.table, &mut ignored);
        substitute_generic_params(&sem, &self.type_subst)
    }

    fn quiet_value_type(&self, ty: &TypeRef) -> Option<ValueType> {
        let sem = self.quiet_sem_type(ty);
        sem_ty_to_value_type(&sem, ty.span).ok()
    }

    fn type_idx_of(&self, ty: &TypeRef) -> Option<u32> {
        match self.quiet_sem_type(ty) {
            SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => {
                Some(id.0)
            }
            _ => None,
        }
    }

    fn lower_lambda(&mut self, value: &LambdaExpr) {
        let chunk_idx = self.program.chunks.len() as u32;
        let index = *self.lambda_counter;
        *self.lambda_counter += 1;
        let chunk_name = format!("{}::lambda_{index}", self.chunk.name);
        let placeholder = Chunk {
            id: chunk_idx,
            name: chunk_name,
            ops: Vec::new(),
            constants: Vec::new(),
            locals: Vec::new(),
            arg_count: value.params.len() as u16,
            return_kind: if value.return_type.is_some() {
                ReturnKind::Value
            } else {
                ReturnKind::Void
            },
            kind: ChunkKind::Lambda,
            max_stack: 0,
            is_static: true,
            exception_table: Vec::new(),
            safepoints: Vec::new(),
            stack_maps: Vec::new(),
        };
        self.program.chunks.push(placeholder);
        self.pending_lambdas.push(PendingLambda {
            chunk_idx,
            params: value.params.clone(),
            return_type: value.return_type.clone(),
            body: value.body.clone(),
            class_id: self.class_id,
            current_ns: self.ns.clone(),
            span: value.span,
        });
        self.emit(Op::NewDelegate(chunk_idx));
    }

    fn lower_interpolated(&mut self, value: &InterpolatedString) {
        if value.parts.is_empty() {
            let index = self.intern_string("");
            self.emit(Op::PushString(index));
            return;
        }
        for (index, part) in value.parts.iter().enumerate() {
            match part {
                InterpolatedPart::Literal(text) => {
                    let constant = self.intern_string(text);
                    self.emit(Op::PushString(constant));
                }
                InterpolatedPart::Expr(expr) => {
                    self.lower_expr(expr);
                    self.emit(Op::ToString);
                }
            }
            if index > 0 {
                self.emit(Op::Add);
            }
        }
    }

    fn lower_cast(&mut self, value: &CastExpr) {
        let Some(src_ty) = self.expr_type(value.expr.span()) else {
            self.unsupported(value.span, "cast from unknown type");
            return;
        };
        let Ok(src_vt) = sem_ty_to_value_type(&src_ty, value.expr.span()) else {
            self.unsupported(value.span, "cast from unresolvable type");
            return;
        };
        let Some(dst_vt) = self.quiet_value_type(&value.ty) else {
            self.unsupported(value.span, "cast to unresolvable type");
            return;
        };
        self.lower_expr(&value.expr);
        if src_vt == dst_vt {
            return;
        }
        let numeric = |ty: &ValueType| {
            matches!(
                ty,
                ValueType::Int
                    | ValueType::Long
                    | ValueType::Float
                    | ValueType::Double
                    | ValueType::Char
            )
        };
        if numeric(&src_vt) && numeric(&dst_vt) {
            self.emit(Op::Convert {
                from: src_vt,
                to: dst_vt,
            });
            return;
        }
        if matches!(dst_vt, ValueType::Object) {
            return;
        }
        if let ValueType::Type(type_idx) = dst_vt {
            self.emit(Op::CastClass(type_idx));
            return;
        }
        self.unsupported(value.span, "cast between value and reference types");
    }

    fn lower_is(&mut self, value: &IsExpr) {
        self.lower_expr(&value.expr);
        let Some(type_idx) = self.type_idx_of(&value.ty) else {
            self.unsupported(value.span, "is against unresolvable type");
            return;
        };
        self.emit(Op::IsInstance(type_idx));
    }

    fn lower_as(&mut self, value: &AsExpr) {
        self.lower_expr(&value.expr);
        let Some(type_idx) = self.type_idx_of(&value.ty) else {
            self.unsupported(value.span, "as against unresolvable type");
            return;
        };
        self.emit(Op::AsInstance(type_idx));
    }

    fn lower_sizeof(&mut self, value: &SizeofExpr) {
        let Some(vt) = self.quiet_value_type(&value.ty) else {
            self.unsupported(value.span, "sizeof unresolvable type");
            return;
        };
        let size = match vt {
            ValueType::Bool | ValueType::Int | ValueType::Float | ValueType::Char => 4,
            ValueType::Long | ValueType::Double => 8,
            ValueType::String | ValueType::Object | ValueType::Type(_) => 8,
        };
        self.emit(Op::PushInt(size));
    }

    fn lower_nameof(&mut self, value: &NameofExpr) {
        let name = value
            .path
            .segments
            .last()
            .map(|segment| segment.name.clone())
            .unwrap_or_default();
        let index = self.intern_string(&name);
        self.emit(Op::PushString(index));
    }

    fn lower_assert_msg(&mut self, value: &AssertMsgStmt) {
        self.lower_expr(&value.message);
        self.emit(Op::AssertMsg);
    }

    fn lower_assert_if(&mut self, value: &AssertIfStmt) {
        self.lower_expr(&value.cond);
        let skip = self.emit_jump(JumpOp::JumpIfFalse);
        self.lower_expr(&value.message);
        self.emit(Op::AssertMsg);
        self.patch_to_here(skip);
    }

    fn emit_const_value(&mut self, value: &ConstValue) {
        match value {
            ConstValue::Int(value) => self.emit(Op::PushInt(*value)),
            ConstValue::Long(value) => self.emit(Op::PushLong(*value)),
            ConstValue::Float(value) => self.emit(Op::PushFloat(*value)),
            ConstValue::Double(value) => self.emit(Op::PushDouble(*value)),
            ConstValue::String(value) => {
                let index = self.intern_string(value);
                self.emit(Op::PushString(index));
            }
            ConstValue::Char(value) => self.emit(Op::PushChar(*value)),
            ConstValue::Bool(value) => self.emit(Op::PushBool(*value)),
            ConstValue::Null => self.emit(Op::PushNull),
        }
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
        let index = self.alloc_local(name, ty);
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), index);
        }
        index
    }

    /// Allocates a local slot without binding it into the current scope.
    fn alloc_local(&mut self, name: &str, ty: ValueType) -> u16 {
        let index = self.chunk.locals.len() as u16;
        self.chunk.locals.push(lumina_lir::LocalSlot {
            name: name.to_owned(),
            ty,
        });
        index
    }

    /// Binds an existing slot to a name in the current scope.
    fn bind_local(&mut self, name: &str, slot: u16) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_owned(), slot);
        }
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
            message_key: None,
            message_args: Default::default(),
            span,
            labels: vec![Label { span, message, message_key: None, message_args: Default::default() }],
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
                            // Insert a user-defined `@implicit` conversion when
                            // the initializer type differs from the declared type.
                            let declared = self.quiet_sem_type(&value.ty);
                            if let Some(source) = self.expr_type(initializer.span()) {
                                if source != declared {
                                    if let Some(&method_idx) =
                                        self.table.implicit_conversions.get(&(source, declared))
                                    {
                                        self.emit(Op::Call(method_idx));
                                    }
                                }
                            }
                            self.emit(Op::StoreLocal(slot));
                        }
                    }
                    None => {
                        self.unsupported(value.span, "variable declaration without initializer")
                    }
                }
            }
            Stmt::Expr(value) => {
                let leaves_value = !matches!(&value.expr, Expr::Call(call)
                    if is_dotnet_call(call) && self.clr_return_ty_of(call).is_none())
                    && !matches!(&value.expr, Expr::Call(call)
                    if self
                        .resolved_calls
                        .get(&call.span)
                        .and_then(|handle| self.program_methods.get(handle.flat_index as usize))
                        .is_some_and(|method| method.return_ty.is_none()))
                    && !matches!(&value.expr, Expr::Assign(assign)
                    if matches!(assign.target.as_ref(), Expr::Member(member)
                        if self.member_handle(member.span).is_some_and(|handle| {
                            matches!(handle.kind,
                                MemberKind::InstanceProperty { .. }
                                | MemberKind::StaticProperty { .. })
                                })))
                    && !matches!(&value.expr, Expr::Assign(assign)
                    if matches!(assign.target.as_ref(), Expr::Member(member)
                        if self.member_handle(member.span).is_none()
                            && matches!(member.obj.as_ref(), Expr::Path(_))
                            && self
                                .expr_type(member.obj.as_ref().span())
                                .is_none_or(|ty| ty.is_error())))
                    && !matches!(&value.expr, Expr::Assign(assign)
                                if matches!(assign.target.as_ref(), Expr::Index(_)));
                self.in_expr_stmt = true;
                self.lower_expr(&value.expr);
                self.in_expr_stmt = false;
                if !self.failed && leaves_value {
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
            Stmt::ForIn(value) => self.lower_for_in(value),
            Stmt::Throw(value) => {
                self.lower_expr(&value.expr);
                self.emit(Op::Throw);
            }
            Stmt::Try(value) => self.lower_try(value),
            Stmt::AssertIf(value) => self.lower_assert_if(value),
            Stmt::AssertMsg(value) => self.lower_assert_msg(value),
        }
    }

    fn lower_for_in(&mut self, value: &ForInStmt) {
        let Some(var_ty) = &value.var_ty else {
            self.unsupported(value.span, "for-in without explicit variable type");
            return;
        };
        let var_value_type = self.resolve_value_type(var_ty);
        match self.expr_type(value.iterable.span()) {
            Some(SemTy::Range) => {
                let (start, end, inclusive) = match &value.iterable {
                    Expr::Range(range) => match (&range.start, &range.end) {
                        (Some(start), Some(end)) => (start.as_ref(), end.as_ref(), range.inclusive),
                        _ => {
                            self.unsupported(value.span, "for-in over open-ended range");
                            return;
                        }
                    },
                    Expr::Binary(binary)
                        if matches!(binary.op, BinaryOp::Range | BinaryOp::RangeInclusive) =>
                    {
                        (
                            binary.lhs.as_ref(),
                            binary.rhs.as_ref(),
                            matches!(binary.op, BinaryOp::RangeInclusive),
                        )
                    }
                    _ => {
                        self.unsupported(value.span, "for-in over non-literal range");
                        return;
                    }
                };
                self.push_scope();
                let end_slot = self.declare_local("__forin_end", ValueType::Int);
                self.lower_expr(end);
                self.emit(Op::StoreLocal(end_slot));
                let idx_slot = self.declare_local("__forin_idx", ValueType::Int);
                self.lower_expr(start);
                self.emit(Op::StoreLocal(idx_slot));
                let var_slot = self.declare_local(&value.var_name.name, var_value_type);
                let loop_start = self.chunk.ops.len();
                self.emit(Op::LoadLocal(idx_slot));
                self.emit(Op::LoadLocal(end_slot));
                self.emit(if inclusive { Op::Le } else { Op::Lt });
                let to_end = self.emit_jump(JumpOp::JumpIfFalse);
                self.emit(Op::LoadLocal(idx_slot));
                self.emit(Op::StoreLocal(var_slot));
                self.control_stack.push(ControlFrame::Loop {
                    continue_target: usize::MAX,
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });
                self.lower_stmts(&value.body.stmts);
                let update_start = self.chunk.ops.len();
                let mut continue_jumps = Vec::new();
                if let Some(ControlFrame::Loop {
                    continue_target,
                    continue_jumps: jumps,
                    ..
                }) = self.control_stack.last_mut()
                {
                    *continue_target = update_start;
                    continue_jumps = std::mem::take(jumps);
                }
                for jump in continue_jumps {
                    self.patch_to(jump, update_start);
                }
                self.emit(Op::LoadLocal(idx_slot));
                self.emit(Op::PushInt(1));
                self.emit(Op::Add);
                self.emit(Op::StoreLocal(idx_slot));
                self.emit(Op::Jump(loop_start as u32));
                let end = self.chunk.ops.len();
                self.patch_to(to_end, end);
                self.finish_loop_frame(end);
                self.pop_scope();
            }
            Some(SemTy::Array(_)) => {
                self.push_scope();
                let arr_slot = self.declare_local("__forin_arr", ValueType::Object);
                self.lower_expr(&value.iterable);
                self.emit(Op::StoreLocal(arr_slot));
                let len_slot = self.declare_local("__forin_len", ValueType::Int);
                self.emit(Op::LoadLocal(arr_slot));
                self.emit(Op::ArrayLength);
                self.emit(Op::StoreLocal(len_slot));
                let idx_slot = self.declare_local("__forin_idx", ValueType::Int);
                self.emit(Op::PushInt(0));
                self.emit(Op::StoreLocal(idx_slot));
                let var_slot = self.declare_local(&value.var_name.name, var_value_type);
                let loop_start = self.chunk.ops.len();
                self.emit(Op::LoadLocal(idx_slot));
                self.emit(Op::LoadLocal(len_slot));
                self.emit(Op::Lt);
                let to_end = self.emit_jump(JumpOp::JumpIfFalse);
                self.emit(Op::LoadLocal(arr_slot));
                self.emit(Op::LoadLocal(idx_slot));
                self.emit(Op::LoadElem);
                self.emit(Op::StoreLocal(var_slot));
                self.control_stack.push(ControlFrame::Loop {
                    continue_target: usize::MAX,
                    continue_jumps: Vec::new(),
                    break_jumps: Vec::new(),
                });
                self.lower_stmts(&value.body.stmts);
                let update_start = self.chunk.ops.len();
                let mut continue_jumps = Vec::new();
                if let Some(ControlFrame::Loop {
                    continue_target,
                    continue_jumps: jumps,
                    ..
                }) = self.control_stack.last_mut()
                {
                    *continue_target = update_start;
                    continue_jumps = std::mem::take(jumps);
                }
                for jump in continue_jumps {
                    self.patch_to(jump, update_start);
                }
                self.emit(Op::LoadLocal(idx_slot));
                self.emit(Op::PushInt(1));
                self.emit(Op::Add);
                self.emit(Op::StoreLocal(idx_slot));
                self.emit(Op::Jump(loop_start as u32));
                let end = self.chunk.ops.len();
                self.patch_to(to_end, end);
                self.finish_loop_frame(end);
                self.pop_scope();
            }
            _ => self.unsupported(value.span, "for-in over unsupported type"),
        }
    }

    fn lower_try(&mut self, value: &TryStmt) {
        let try_start = self.chunk.ops.len() as u32;
        self.lower_stmts(&value.body.stmts);
        if let Some(finally) = &value.finally {
            self.lower_stmts(&finally.stmts);
        }
        let to_end = self.emit_jump(JumpOp::Jump);
        let try_end = self.chunk.ops.len() as u32;

        let mut handlers = Vec::new();
        for catch in &value.catches {
            let handler = self.chunk.ops.len() as u32;
            let sem = self.quiet_sem_type(&catch.ty);
            let value_type = sem_ty_to_value_type(&sem, catch.span).unwrap_or(ValueType::Object);
            let catch_type = match &sem {
                SemTy::String => CatchType::String,
                SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => {
                    CatchType::Class(id.0)
                }
                _ => CatchType::Any,
            };
            self.push_scope();
            let slot = self.declare_local(&catch.var.name, value_type);
            self.emit(Op::StoreLocal(slot));
            self.lower_stmts(&catch.body.stmts);
            if let Some(finally) = &value.finally {
                self.lower_stmts(&finally.stmts);
            }
            self.pop_scope();
            handlers.push((handler, catch_type, self.emit_jump(JumpOp::Jump)));
        }

        let end = self.chunk.ops.len();
        self.patch_to(to_end, end);
        for (handler, catch_type, jump) in handlers {
            self.patch_to(jump, end);
            self.chunk.exception_table.push(ExceptionEntry {
                try_start,
                try_end,
                handler,
                catch_type,
            });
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
                bind_slot: None,
                bind_name: None,
            };
            for pattern in &case.patterns {
                match pattern {
                    Pattern::Const(expr) => {
                        self.emit(Op::Dup);
                        self.lower_expr(expr);
                        self.emit(Op::Eq);
                        setup.match_jumps.push(self.emit_jump(JumpOp::JumpIfTrue));
                    }
                    Pattern::Type { ty, bind } => {
                        let Some(op) = self.type_pattern_op(ty) else {
                            self.unsupported(
                                pattern_span(pattern, value.span),
                                "unsupported type pattern",
                            );
                            self.control_stack.pop();
                            return;
                        };
                        self.emit(Op::Dup);
                        self.emit(op);
                        setup.match_jumps.push(self.emit_jump(JumpOp::JumpIfTrue));
                        if let Some(name) = bind {
                            setup.bind_slot = Some(self.alloc_local(&name.name, ValueType::Object));
                            setup.bind_name = Some(name.name.clone());
                        }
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

            // Pattern matched: materialize a type-pattern binding (if any) before
            // the guard/body. The switch value is still on the stack at this point.
            let match_pc = self.chunk.ops.len();
            if let Some(slot) = setup.bind_slot {
                // Keep a copy on the stack: if the guard fails, the next case
                // expects the switch value to still be present.
                self.emit(Op::Dup);
                self.emit(Op::StoreLocal(slot));
            }

            if let Some(guard) = &case.guard {
                for jump in setup.match_jumps.drain(..) {
                    self.patch_to(jump, match_pc);
                }
                let guard_scope = setup.bind_name.is_some() && setup.bind_slot.is_some();
                if guard_scope {
                    self.push_scope();
                    self.bind_local(setup.bind_name.as_ref().unwrap(), setup.bind_slot.unwrap());
                }
                self.lower_expr(guard);
                if guard_scope {
                    self.pop_scope();
                }
                let guard_fail = self.emit_jump(JumpOp::JumpIfFalse);
                setup.fail_jumps.push(guard_fail);
                setup.match_jumps.push(self.emit_jump(JumpOp::Jump));
            } else {
                // No guard: route the match through the binding code above and
                // jump to the case body (patched later).
                for jump in setup.match_jumps.drain(..) {
                    self.patch_to(jump, match_pc);
                }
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
            for jump in setup.match_jumps.drain(..) {
                self.patch_to(jump, body_start);
            }
            // Discard the switch value retained for guard-failure paths.
            self.emit(Op::Pop);
            if let (Some(name), Some(slot)) = (setup.bind_name.take(), setup.bind_slot) {
                self.push_scope();
                self.bind_local(&name, slot);
                self.lower_stmts(&case.body);
                self.pop_scope();
            } else {
                self.lower_stmts(&case.body);
            }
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
                if let Some(constant) = self.const_value(value.span) {
                    self.emit_const_value(&constant);
                    return;
                }
                if let Some(handle) = self.resolved_method_refs.get(&value.span).copied() {
                    let chunk_idx = self
                        .program
                        .methods
                        .get(handle.flat_index as usize)
                        .map(|method| method.chunk_idx);
                    match chunk_idx {
                        Some(index) if index != u32::MAX => {
                            self.emit(Op::NewDelegate(index));
                            return;
                        }
                        Some(_) => {
                            let op_index = self.chunk.ops.len() as u32;
                            self.emit(Op::NewDelegate(u32::MAX));
                            self.pending_delegates.push((op_index, handle.flat_index));
                            return;
                        }
                        None => {}
                    }
                }
                if value.path.segments.len() == 1 {
                    let name = &value.path.segments[0].name;
                    if name == "this" && !self.chunk.is_static {
                        self.emit(Op::LoadArg(0));
                        return;
                    }
                    if let Some(slot) = self.lookup_local(name) {
                        self.emit(Op::LoadLocal(slot));
                        return;
                    }
                    if let Some(slot) = self.arg_slots.get(name).copied() {
                        self.emit(Op::LoadArg(slot));
                        return;
                    }
                    // An unqualified static field reference inside a field
                    // initializer or static method (`a` meaning `C.a`).
                    if let Some(handle) = self.member_handle(value.span) {
                        match handle.kind {
                            MemberKind::StaticField => {
                                self.emit(Op::LoadStaticField(handle.global_field_idx));
                                return;
                            }
                            MemberKind::InstanceField if !self.chunk.is_static => {
                                self.emit(Op::LoadArg(0));
                                self.emit(Op::LoadField(handle.global_field_idx));
                                return;
                            }
                            _ => {}
                        }
                    }
                    self.unsupported(value.span, "unresolved path");
                    return;
                }
                if value.path.segments.len() >= 2 {
                    let first = value.path.segments[0].clone();
                    let obj = Expr::Path(PathExpr {
                        path: Path::single(first.clone()),
                        span: first.span,
                    });
                    if value.path.segments.len() == 2
                        && value.path.segments[1].name == "Length"
                        && matches!(self.expr_type(obj.span()), Some(SemTy::Array(_)))
                    {
                        self.lower_expr(&obj);
                        self.emit(Op::ArrayLength);
                        return;
                    }
                    if let Some(handle) = self.member_handle(value.span) {
                        match handle.kind {
                            MemberKind::StaticProperty {
                                getter: Some(getter),
                                ..
                            } => {
                                let host_idx = self
                                    .program_methods
                                    .get(getter as usize)
                                    .and_then(|method| method.host_fn_idx);
                                if let Some(host_idx) = host_idx {
                                    self.emit(Op::CallHost(host_idx));
                                } else {
                                    self.emit(Op::Call(getter));
                                }
                                return;
                            }
                            MemberKind::StaticField => {
                                self.emit(Op::LoadStaticField(handle.global_field_idx));
                                return;
                            }
                            MemberKind::InstanceField => {
                                let first = value.path.segments[0].clone();
                                let obj = Expr::Path(PathExpr {
                                    path: Path::single(first.clone()),
                                    span: first.span,
                                });
                                self.lower_expr(&obj);
                                let slot = self
                                    .program_fields
                                    .get(handle.global_field_idx as usize)
                                    .map_or(u32::MAX, |field| field.local_slot);
                                if slot == u32::MAX {
                                    self.unsupported(value.span, "invalid instance field slot");
                                    return;
                                }
                                self.emit(Op::LoadField(slot));
                                return;
                            }
                            MemberKind::InstanceProperty {
                                getter: Some(getter),
                                ..
                            } => {
                                let first = value.path.segments[0].clone();
                                let obj = Expr::Path(PathExpr {
                                    path: Path::single(first.clone()),
                                    span: first.span,
                                });
                                self.lower_expr(&obj);
                                let host_idx = self
                                    .program_methods
                                    .get(getter as usize)
                                    .and_then(|method| method.host_fn_idx);
                                if let Some(host_idx) = host_idx {
                                    self.emit(Op::CallHost(host_idx));
                                } else {
                                    self.emit(Op::CallVirtual(getter));
                                }
                                return;
                            }
                            MemberKind::InstanceProperty { .. }
                            | MemberKind::StaticProperty { .. } => {
                                self.unsupported(value.span, "property access without getter");
                                return;
                            }
                        }
                    }
                    self.unsupported(value.span, "multi-segment path that is not a field");
                    return;
                }
                self.unsupported(value.span, "path with too many segments");
            }
            Expr::Paren(value) => self.lower_expr(&value.inner),
            Expr::Binary(value) => self.lower_binary(value),
            Expr::Unary(value) => self.lower_unary(value),
            Expr::Ternary(value) => self.lower_ternary(value),
            Expr::Assign(value) => self.lower_assign(value),
            Expr::Interpolated(value) => self.lower_interpolated(value),
            Expr::ArrayLit(value) => {
                for element in &value.elements {
                    self.lower_expr(element);
                }
                self.emit(Op::ArrayLit(value.elements.len() as u32));
            }
            Expr::Call(value) => self.lower_call(value),
            Expr::Member(value) => self.lower_member_expr(value),
            Expr::NullCondMember(value) => {
                // `obj?.name`: if obj is null the result is null; otherwise
                // access `name` on the object already left on the stack.
                self.lower_expr(&value.obj);
                self.emit(Op::Dup);
                let null_branch = self.emit_jump(JumpOp::JumpIfNull);
                let Some(handle) = self.member_handle(value.span) else {
                    self.unsupported(
                        value.span,
                        "null-conditional member without resolved member",
                    );
                    return;
                };
                self.emit_member_access_on_stack(handle, value.span);
                let end = self.emit_jump(JumpOp::Jump);
                self.patch_to_here(null_branch);
                self.emit(Op::Pop);
                self.emit(Op::PushNull);
                self.patch_to_here(end);
            }
            Expr::Index(value) => {
                let op = self.index_load_op(value.obj.span());
                let Some(op) = op else {
                    self.unsupported(expr.span(), "index on unsupported type");
                    return;
                };
                self.lower_expr(&value.obj);
                self.lower_expr(&value.index);
                self.emit(op);
            }
            Expr::New(value) => self.lower_new(value),
            Expr::NewArray(value) => {
                self.lower_expr(&value.size);
                self.emit(Op::NewArraySized);
            }
            Expr::Cast(value) => self.lower_cast(value),
            Expr::Is(value) => self.lower_is(value),
            Expr::As(value) => self.lower_as(value),
            Expr::Range(range) => {
                // A range value is represented as [start, end, inclusive].
                // `for-in` over a range uses a dedicated path and does not
                // consume this representation.
                match &range.start {
                    Some(start) => self.lower_expr(start),
                    None => self.emit(Op::PushNull),
                }
                match &range.end {
                    Some(end) => self.lower_expr(end),
                    None => self.emit(Op::PushNull),
                }
                self.emit(Op::PushBool(range.inclusive));
                self.emit(Op::ArrayLit(3));
            }
            Expr::Lambda(value) => self.lower_lambda(value),
            Expr::Typeof(value) => {
                let ctx = ResolveCtx {
                    current_ns: &self.ns,
                    current_generics: &self.generics,
                };
                let sem = lumina_sema::resolve_type_ref(&value.ty, &ctx, self.table, self.diags);
                let type_id = match &sem {
                    SemTy::String => self.table.name_to_ty.get("String").and_then(|ty| match ty {
                        SemTy::Class(id) => Some(id.0),
                        _ => None,
                    }),
                    SemTy::Class(id)
                    | SemTy::Struct(id)
                    | SemTy::Enum(id)
                    | SemTy::Interface(id) => Some(id.0),
                    _ => None,
                };
                match type_id {
                    Some(id) => self.emit(Op::LoadType(id)),
                    None => self.unsupported(expr.span(), "typeof unresolvable type"),
                }
            }
            Expr::Sizeof(value) => self.lower_sizeof(value),
            Expr::Nameof(value) => self.lower_nameof(value),
        }
    }

    /// Returns the type-check opcode for a `Pattern::Type` type reference.
    fn type_pattern_op(&self, ty: &TypeRef) -> Option<Op> {
        let ctx = ResolveCtx {
            current_ns: &self.ns,
            current_generics: &self.generics,
        };
        let mut ignored = Vec::new();
        let sem = lumina_sema::resolve_type_ref(ty, &ctx, self.table, &mut ignored);
        match sem {
            SemTy::Bool => Some(Op::IsPrimitive(ValueType::Bool)),
            SemTy::Int => Some(Op::IsPrimitive(ValueType::Int)),
            SemTy::Long => Some(Op::IsPrimitive(ValueType::Long)),
            SemTy::Float => Some(Op::IsPrimitive(ValueType::Float)),
            SemTy::Double => Some(Op::IsPrimitive(ValueType::Double)),
            SemTy::Char => Some(Op::IsPrimitive(ValueType::Char)),
            SemTy::String => Some(Op::IsPrimitive(ValueType::String)),
            SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => {
                Some(Op::IsInstance(id.0))
            }
            _ => None,
        }
    }

    /// Returns the element-load opcode for a receiver type, if indexable.
    fn index_load_op(&self, obj_span: Span) -> Option<Op> {
        match self.expr_type(obj_span) {
            Some(SemTy::Array(_)) => Some(Op::LoadElem),
            Some(SemTy::Class(id)) => match self
                .program_types
                .get(id.0 as usize)
                .and_then(|ty| ty.builtin_kind)
            {
                Some(
                    lumina_lir::BuiltinKind::List
                    | lumina_lir::BuiltinKind::Queue
                    | lumina_lir::BuiltinKind::Stack,
                ) => Some(Op::LoadElem),
                Some(lumina_lir::BuiltinKind::Map) => Some(Op::MapGet),
                Some(lumina_lir::BuiltinKind::Set) | None => None,
            },
            _ => None,
        }
    }

    /// Returns the element-store opcode for a receiver type, if index-assignable.
    fn index_store_op(&self, obj_span: Span) -> Option<Op> {
        match self.expr_type(obj_span) {
            Some(SemTy::Array(_)) => Some(Op::StoreElem),
            Some(SemTy::Class(id)) => match self
                .program_types
                .get(id.0 as usize)
                .and_then(|ty| ty.builtin_kind)
            {
                Some(
                    lumina_lir::BuiltinKind::List
                    | lumina_lir::BuiltinKind::Queue
                    | lumina_lir::BuiltinKind::Stack,
                ) => Some(Op::StoreElem),
                Some(lumina_lir::BuiltinKind::Map) => Some(Op::MapSet),
                Some(lumina_lir::BuiltinKind::Set) | None => None,
            },
            _ => None,
        }
    }

    /// Returns the supported CLR return type of a `DotNet.` call, if any (CLR-7).
    ///
    /// v0.1 supports `string` (bridge pointer) and `double` (JSON reflection).
    fn clr_return_ty_of(&self, call: &CallExpr) -> Option<ValueType> {
        self.expr_type(call.span)
            .and_then(|sem| sem_ty_to_value_type(&sem, call.span).ok())
            .filter(|ty| matches!(ty, ValueType::String | ValueType::Double))
    }

    fn lower_call(&mut self, value: &CallExpr) {
        if is_dotnet_call(value) {
            let return_ty = self.clr_return_ty_of(value);
            if !self.in_expr_stmt && return_ty.is_none() {
                self.diags.push(lumina_diag::Diagnostic {
                    code: "LUM0711",
                    severity: lumina_diag::Severity::Error,
                    message: "CLR method with return value not supported in v0.1".to_owned(),
                    message_key: None,
                    message_args: Default::default(),
                    span: value.span,
                    labels: vec![lumina_diag::Label {
                        span: value.span,
                        message: "CLR method with return value not supported in v0.1".to_owned(),
                        message_key: None,
                        message_args: Default::default(),
                    }],
                    notes: Vec::new(),
                    suggestions: Vec::new(),
                });
                return;
            }
            if let Expr::Path(path) = value.callee.as_ref() {
                let segments: Vec<&str> = path.path.segments[1..]
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect();
                let Some(method_name) = segments.last().copied() else {
                    self.unsupported(value.span, "incomplete DotNet path");
                    return;
                };
                let type_name = segments[..segments.len() - 1].join(".");
                let param_tys: Vec<ValueType> = value
                    .args
                    .iter()
                    .map(|arg| {
                        self.expr_type(arg.span())
                            .and_then(|sem| sem_ty_to_value_type(&sem, arg.span()).ok())
                            .unwrap_or(ValueType::Object)
                    })
                    .collect();
                let clr_idx = self.program.clr_methods.len() as u32;
                self.program.clr_methods.push(lumina_lir::LirClrMethod {
                    type_name,
                    method_name: method_name.to_owned(),
                    param_tys,
                    return_ty,
                });
                for arg in &value.args {
                    self.lower_expr(arg);
                }
                self.emit(Op::CallClr(clr_idx));
                return;
            }
        }
        // `extern fn` declarations have no LIR chunk: dispatch through the FFI table.
        if let Some(extern_idx) = self
            .resolved_calls
            .get(&value.span)
            .and_then(|handle| self.extern_map.get(&handle.flat_index))
            .copied()
        {
            for arg in &value.args {
                self.lower_expr(arg);
            }
            self.emit(Op::CallExtern(extern_idx));
            return;
        }
        if let Expr::Path(path) = value.callee.as_ref() {
            if path.path.segments.len() >= 2 {
                let Some(handle) = self.resolved_calls.get(&value.span).copied() else {
                    self.unsupported(value.span, "call to unresolved static method");
                    return;
                };
                let host_idx = self
                    .program_methods
                    .get(handle.flat_index as usize)
                    .and_then(|method| method.host_fn_idx);
                for arg in &value.args {
                    self.lower_expr(arg);
                }
                if let Some(host_idx) = host_idx {
                    self.emit(Op::CallHost(host_idx));
                } else {
                    self.emit(Op::Call(handle.flat_index));
                }
                return;
            }
            if path.path.segments.len() == 1 {
                let name = &path.path.segments[0].name;
                if (self.lookup_local(name).is_some() || self.arg_slots.contains_key(name))
                    && matches!(
                        self.expr_type(value.callee.span()),
                        Some(SemTy::Function { .. })
                    )
                {
                    self.lower_expr(&value.callee);
                    for arg in &value.args {
                        self.lower_expr(arg);
                    }
                    self.emit(Op::CallDelegate(value.args.len() as u16));
                    return;
                }
                // Unqualified call to a method of the enclosing class.
                if let Some(handle) = self.resolved_calls.get(&value.span).copied() {
                    let method = self.program_methods.get(handle.flat_index as usize);
                    if let Some(method) = method {
                        if !method.is_static && self.chunk.is_static {
                            self.unsupported(value.span, "instance call from static");
                            return;
                        }
                        let host_idx = method.host_fn_idx;
                        if !method.is_static {
                            self.emit(Op::LoadArg(0));
                        }
                        for arg in &value.args {
                            self.lower_expr(arg);
                        }
                        if let Some(host_idx) = host_idx {
                            self.emit(Op::CallHost(host_idx));
                        } else if method.is_static {
                            self.emit(Op::Call(handle.flat_index));
                        } else {
                            self.emit(Op::CallVirtual(handle.flat_index));
                        }
                        return;
                    }
                }
            }
        }

        if let Expr::Member(member) = value.callee.as_ref() {
            if self.resolved_calls.get(&value.span).is_none()
                && matches!(member.obj.as_ref(), Expr::Path(_))
                && self
                    .expr_type(member.obj.as_ref().span())
                    .is_none_or(|ty| ty.is_error())
            {
                // CLR instance call on a DotNet-typed variable (CLR-10).
                let param_tys: Vec<ValueType> = value
                    .args
                    .iter()
                    .map(|arg| {
                        self.expr_type(arg.span())
                            .and_then(|sem| sem_ty_to_value_type(&sem, arg.span()).ok())
                            .unwrap_or(ValueType::Object)
                    })
                    .collect();
                let clr_idx = self.program.clr_methods.len() as u32;
                self.program.clr_methods.push(lumina_lir::LirClrMethod {
                    type_name: String::new(),
                    method_name: member.name.name.clone(),
                    param_tys,
                    return_ty: Some(ValueType::Object),
                });
                self.lower_expr(&member.obj);
                for arg in &value.args {
                    self.lower_expr(arg);
                }
                self.emit(Op::CallClrInstance(clr_idx));
                return;
            }
            let Some(handle) = self.resolved_calls.get(&value.span).copied() else {
                self.unsupported(value.span, "call to unresolved instance method");
                return;
            };
            let method = self.program_methods.get(handle.flat_index as usize);
            if method.is_none_or(|method| method.is_static) {
                if expr_is_type_path(&member.obj, self.table) {
                    let host_idx = self
                        .program_methods
                        .get(handle.flat_index as usize)
                        .and_then(|method| method.host_fn_idx);
                    for arg in &value.args {
                        self.lower_expr(arg);
                    }
                    if let Some(host_idx) = host_idx {
                        self.emit(Op::CallHost(host_idx));
                    } else {
                        self.emit(Op::Call(handle.flat_index));
                    }
                    return;
                }
                self.unsupported(value.span, "static method called via instance");
                return;
            }
            if method.is_some_and(|method| method.is_ctor || method.is_dtor) {
                self.unsupported(value.span, "constructor called as method");
                return;
            }
            // If the receiver is a concrete generic instance, remap the
            // template method handle to the monomorphized method.
            let inst_type = match self.expr_type(member.obj.span()) {
                Some(SemTy::GenericInstance(base_id, args)) => self
                    .mono_plan
                    .and_then(|plan| plan.instantiation_map.get(&(base_id, args)).copied()),
                _ => None,
            };
            self.lower_expr(&member.obj);
            for arg in &value.args {
                self.lower_expr(arg);
            }
            let flat = self.remap_method(handle.flat_index, inst_type);
            let host_idx = self
                .program_methods
                .get(flat as usize)
                .and_then(|method| method.host_fn_idx);
            if let Some(host_idx) = host_idx {
                self.emit(Op::CallHost(host_idx));
            } else {
                self.emit(Op::CallVirtual(flat));
            }
            return;
        }

        self.unsupported(value.span, "unsupported call form");
    }

    /// Emits a member access on the object already on the operand stack.
    /// Used by null-conditional access, where lowering the object twice would
    /// duplicate side effects.
    fn emit_member_access_on_stack(&mut self, handle: MemberHandle, span: Span) {
        match handle.kind {
            MemberKind::InstanceField => {
                let slot = self
                    .program_fields
                    .get(handle.global_field_idx as usize)
                    .map_or(u32::MAX, |field| field.local_slot);
                if slot == u32::MAX {
                    self.unsupported(span, "invalid instance field slot");
                    return;
                }
                self.emit(Op::LoadField(slot));
            }
            MemberKind::StaticField => {
                self.emit(Op::Pop); // static access does not consume the receiver
                self.emit(Op::LoadStaticField(handle.global_field_idx));
            }
            MemberKind::InstanceProperty {
                getter: Some(getter),
                ..
            } => {
                let host_idx = self
                    .program_methods
                    .get(getter as usize)
                    .and_then(|method| method.host_fn_idx);
                if let Some(host_idx) = host_idx {
                    self.emit(Op::CallHost(host_idx));
                } else {
                    self.emit(Op::CallVirtual(getter));
                }
            }
            MemberKind::StaticProperty {
                getter: Some(getter),
                ..
            } => {
                self.emit(Op::Pop); // static getter does not consume the receiver
                let host_idx = self
                    .program_methods
                    .get(getter as usize)
                    .and_then(|method| method.host_fn_idx);
                if let Some(host_idx) = host_idx {
                    self.emit(Op::CallHost(host_idx));
                } else {
                    self.emit(Op::Call(getter));
                }
            }
            _ => self.unsupported(span, "null-conditional member without getter"),
        }
    }

    fn lower_member_expr(&mut self, value: &MemberExpr) {
        if let Some(constant) = self.const_value(value.span) {
            self.emit_const_value(&constant);
            return;
        }
        if self.resolved_method_refs.get(&value.span).is_none()
            && self.member_handle(value.span).is_none()
            && matches!(value.obj.as_ref(), Expr::Path(_))
            && self
                .expr_type(value.obj.as_ref().span())
                .is_none_or(|ty| ty.is_error())
        {
            // CLR property getter on a DotNet-typed variable (CLR-10).
            let prop_idx = self.program.clr_properties.len() as u32;
            self.program
                .clr_properties
                .push(lumina_lir::LirClrProperty {
                    type_name: String::new(),
                    property_name: value.name.name.clone(),
                });
            self.lower_expr(&value.obj);
            self.emit(Op::GetClrProperty(prop_idx));
            return;
        }
        if let Some(handle) = self.resolved_method_refs.get(&value.span).copied() {
            let chunk_idx = self
                .program
                .methods
                .get(handle.flat_index as usize)
                .map(|method| method.chunk_idx);
            match chunk_idx {
                Some(index) if index != u32::MAX => {
                    self.emit(Op::NewDelegate(index));
                    return;
                }
                Some(_) => {
                    let op_index = self.chunk.ops.len() as u32;
                    self.emit(Op::NewDelegate(u32::MAX));
                    self.pending_delegates.push((op_index, handle.flat_index));
                    return;
                }
                None => {}
            }
        }
        if value.name.name == "Length"
            && matches!(self.expr_type(value.obj.span()), Some(SemTy::Array(_)))
        {
            self.lower_expr(&value.obj);
            self.emit(Op::ArrayLength);
            return;
        }
        let Some(handle) = self.member_handle(value.span) else {
            self.unsupported(value.span, "property access or unresolved member");
            return;
        };
        match handle.kind {
            MemberKind::InstanceField => {
                self.lower_expr(&value.obj);
                let slot = self
                    .program_fields
                    .get(handle.global_field_idx as usize)
                    .map_or(u32::MAX, |field| field.local_slot);
                if slot == u32::MAX {
                    self.unsupported(value.span, "invalid instance field slot");
                    return;
                }
                self.emit(Op::LoadField(slot));
            }
            MemberKind::StaticField => self.emit(Op::LoadStaticField(handle.global_field_idx)),
            MemberKind::InstanceProperty {
                getter: Some(getter),
                ..
            } => {
                self.lower_expr(&value.obj);
                let host_idx = self
                    .program_methods
                    .get(getter as usize)
                    .and_then(|method| method.host_fn_idx);
                if let Some(host_idx) = host_idx {
                    self.emit(Op::CallHost(host_idx));
                } else {
                    self.emit(Op::CallVirtual(getter));
                }
            }
            MemberKind::StaticProperty {
                getter: Some(getter),
                ..
            } => {
                let host_idx = self
                    .program_methods
                    .get(getter as usize)
                    .and_then(|method| method.host_fn_idx);
                if let Some(host_idx) = host_idx {
                    self.emit(Op::CallHost(host_idx));
                } else {
                    self.emit(Op::Call(getter));
                }
            }
            MemberKind::InstanceProperty { .. } | MemberKind::StaticProperty { .. } => {
                self.unsupported(value.span, "property access without getter");
            }
        }
    }

    fn lower_new(&mut self, value: &NewExpr) {
        if let TypeRefKind::Named { path, .. } = &value.ty.kind {
            if path.first().is_some_and(|segment| segment.name == "DotNet") {
                // CLR instantiation (CLR-10): lower args, then allocate.
                let type_name = path[1..]
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect::<Vec<_>>()
                    .join(".");
                let param_tys: Vec<ValueType> = value
                    .args
                    .iter()
                    .map(|arg| {
                        self.expr_type(arg.span())
                            .and_then(|sem| sem_ty_to_value_type(&sem, arg.span()).ok())
                            .unwrap_or(ValueType::Object)
                    })
                    .collect();
                let clr_idx = self.program.clr_object_types.len() as u32;
                self.program.clr_object_types.push(lumina_lir::LirClrType {
                    type_name,
                    param_tys,
                });
                for arg in &value.args {
                    self.lower_expr(arg);
                }
                self.emit(Op::NewClrObject(clr_idx));
                return;
            }
        }
        let handle = self.resolved_calls.get(&value.span).copied();
        if handle.is_none() && !value.args.is_empty() {
            self.unsupported(value.span, "new without resolved constructor");
            return;
        }
        // For `new Box<int>(..)` the instantiated type is the generated
        // `Box__int`, not the generic template type.
        let inst_type = match self.expr_type(value.span) {
            Some(SemTy::GenericInstance(base_id, args)) => self
                .mono_plan
                .and_then(|plan| plan.instantiation_map.get(&(base_id, args)).copied()),
            _ => None,
        };
        let type_idx = inst_type.or_else(|| match self.resolve_value_type(&value.ty) {
            ValueType::Type(index) => Some(index),
            _ => None,
        });
        let Some(type_idx) = type_idx else {
            self.unsupported(value.span, "new with unresolvable type");
            return;
        };
        self.emit(Op::NewObj(type_idx));
        if let Some(handle) = handle {
            self.emit(Op::Dup);
            for arg in &value.args {
                self.lower_expr(arg);
            }
            let flat = self.remap_method(handle.flat_index, inst_type);
            let host_idx = self
                .program_methods
                .get(flat as usize)
                .and_then(|method| method.host_fn_idx);
            if let Some(host_idx) = host_idx {
                self.emit(Op::CallHost(host_idx));
            } else {
                self.emit(Op::Call(flat));
            }
        }
    }

    fn lower_binary(&mut self, value: &BinaryExpr) {
        // User-defined operator overload: sema records a call handle on the
        // expression span when it resolves one.
        if let Some(handle) = self.resolved_calls.get(&value.span).copied() {
            self.lower_expr(&value.lhs);
            self.lower_expr(&value.rhs);
            let method = self.program_methods.get(handle.flat_index as usize);
            if let Some(host_idx) = method.and_then(|method| method.host_fn_idx) {
                self.emit(Op::CallHost(host_idx));
            } else {
                self.emit(Op::Call(handle.flat_index));
            }
            return;
        }
        // String concatenation with implicit ToString on non-string operands.
        if matches!(value.op, BinaryOp::Add)
            && matches!(self.expr_type(value.span), Some(SemTy::String))
        {
            let lhs_is_str = matches!(self.expr_type(value.lhs.span()), Some(SemTy::String));
            let rhs_is_str = matches!(self.expr_type(value.rhs.span()), Some(SemTy::String));
            if !lhs_is_str || !rhs_is_str {
                self.lower_expr(&value.lhs);
                if !lhs_is_str {
                    self.emit(Op::ToString);
                }
                self.lower_expr(&value.rhs);
                if !rhs_is_str {
                    self.emit(Op::ToString);
                }
                self.emit(Op::Add);
                return;
            }
        }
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
                self.lower_expr(&value.lhs);
                self.lower_expr(&value.rhs);
                self.emit(Op::PushBool(matches!(value.op, BinaryOp::RangeInclusive)));
                self.emit(Op::ArrayLit(3));
            }
            _ => self.unsupported(value.span, "binary operator"),
        }
    }

    fn lower_unary(&mut self, value: &UnaryExpr) {
        if let Some(handle) = self.resolved_calls.get(&value.span).copied() {
            self.lower_expr(&value.operand);
            let method = self.program_methods.get(handle.flat_index as usize);
            if let Some(host_idx) = method.and_then(|method| method.host_fn_idx) {
                self.emit(Op::CallHost(host_idx));
            } else {
                self.emit(Op::Call(handle.flat_index));
            }
            return;
        }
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
        if let Expr::Path(path) = value.target.as_ref() {
            if path.path.segments.len() == 2 && self.member_handle(value.target.span()).is_some() {
                let first = path.path.segments[0].clone();
                let obj = Expr::Path(PathExpr {
                    path: Path::single(first.clone()),
                    span: first.span,
                });
                let target = Expr::Member(MemberExpr {
                    obj: Box::new(obj),
                    name: path.path.segments[1].clone(),
                    span: value.span,
                });
                let rewritten = AssignExpr {
                    op: value.op.clone(),
                    target: Box::new(target),
                    value: value.value.clone(),
                    span: value.span,
                };
                self.lower_assign(&rewritten);
                return;
            }
        }
        if let Expr::Index(index) = value.target.as_ref() {
            if !matches!(value.op, AssignOp::Assign) || !self.in_expr_stmt {
                self.unsupported(
                    value.span,
                    "array assignment is only supported as a statement",
                );
                return;
            }
            let Some(op) = self.index_store_op(index.obj.span()) else {
                self.unsupported(value.span, "index assignment on unsupported type");
                return;
            };
            self.lower_expr(&index.obj);
            self.lower_expr(&index.index);
            self.lower_expr(&value.value);
            self.emit(op);
            return;
        }
        if let Expr::Member(member) = value.target.as_ref() {
            if self.member_handle(member.span).is_none()
                && matches!(member.obj.as_ref(), Expr::Path(_))
                && self
                    .expr_type(member.obj.as_ref().span())
                    .is_none_or(|ty| ty.is_error())
            {
                // CLR property setter on a DotNet-typed variable (CLR-10).
                if !matches!(value.op, AssignOp::Assign) || !self.in_expr_stmt {
                    self.unsupported(
                        value.span,
                        "CLR property assignment is only supported as a statement",
                    );
                    return;
                }
                let prop_idx = self.program.clr_properties.len() as u32;
                self.program
                    .clr_properties
                    .push(lumina_lir::LirClrProperty {
                        type_name: String::new(),
                        property_name: member.name.name.clone(),
                    });
                self.lower_expr(&member.obj);
                self.lower_expr(&value.value);
                self.emit(Op::SetClrProperty(prop_idx));
                return;
            }
            let Some(handle) = self.member_handle(member.span) else {
                self.unsupported(member.span, "assignment to unresolved member");
                return;
            };
            if matches!(handle.kind, MemberKind::InstanceProperty { .. })
                || matches!(handle.kind, MemberKind::StaticProperty { .. })
            {
                if !matches!(value.op, AssignOp::Assign) || !self.in_expr_stmt {
                    self.unsupported(
                        value.span,
                        "property assignment is only supported as a statement",
                    );
                    return;
                }
                match handle.kind {
                    MemberKind::InstanceProperty {
                        setter: Some(setter),
                        ..
                    } => {
                        self.lower_expr(&member.obj);
                        self.lower_expr(&value.value);
                        self.emit(Op::CallVirtual(setter));
                    }
                    MemberKind::StaticProperty {
                        setter: Some(setter),
                        ..
                    } => {
                        self.lower_expr(&value.value);
                        self.emit(Op::Call(setter));
                    }
                    _ => self.unsupported(member.span, "property assignment without setter"),
                }
                return;
            }
            if matches!(handle.kind, MemberKind::StaticField) {
                if !matches!(value.op, AssignOp::Assign) {
                    self.unsupported(value.span, "compound assignment to static field");
                    return;
                }
                let temp = self.declare_local("__static_assign_tmp", ValueType::Object);
                self.lower_expr(&value.value);
                self.emit(Op::StoreLocal(temp));
                self.emit(Op::LoadLocal(temp));
                self.emit(Op::StoreStaticField(handle.global_field_idx));
                self.emit(Op::LoadLocal(temp));
                return;
            }
            if !matches!(handle.kind, MemberKind::InstanceField) {
                self.unsupported(member.span, "assignment to non-instance-field member");
                return;
            }
            let slot = self
                .program_fields
                .get(handle.global_field_idx as usize)
                .map_or(u32::MAX, |field| field.local_slot);
            if slot == u32::MAX {
                self.unsupported(member.span, "invalid instance field slot");
                return;
            }
            if matches!(value.op, AssignOp::NullCoalesceAssign) {
                self.unsupported(value.span, "??= on instance field");
                return;
            }
            let temp = self.declare_local("__field_assign_tmp", ValueType::Object);
            if matches!(value.op, AssignOp::Assign) {
                self.lower_expr(&member.obj);
                self.lower_expr(&value.value);
                self.emit(Op::StoreLocal(temp));
                self.emit(Op::LoadLocal(temp));
                self.emit(Op::StoreField(slot));
                self.emit(Op::LoadLocal(temp));
                return;
            }
            if let Some(op) = map_assign_op(&value.op) {
                self.lower_expr(&member.obj);
                self.emit(Op::Dup);
                self.emit(Op::LoadField(slot));
                self.lower_expr(&value.value);
                self.emit(op);
                self.emit(Op::StoreLocal(temp));
                self.emit(Op::LoadLocal(temp));
                self.emit(Op::StoreField(slot));
                self.emit(Op::LoadLocal(temp));
            } else {
                self.unsupported(value.span, "assignment operator");
            }
            return;
        }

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

/// Whether a path-like expression (`A.B.C`) names a registered type.
fn expr_is_type_path(expr: &Expr, table: &SymbolTable) -> bool {
    let mut segments = Vec::new();
    let mut current = expr;
    loop {
        match current {
            Expr::Path(path) => {
                segments.extend(path.path.segments.iter().map(|ident| ident.name.clone()));
                break;
            }
            Expr::Member(member) => {
                segments.push(member.name.name.clone());
                current = &member.obj;
            }
            _ => return false,
        }
    }
    if segments.is_empty() {
        return false;
    }
    segments.reverse();
    let full = segments.join(".");
    table.name_to_ty.contains_key(&full)
        || segments
            .last()
            .is_some_and(|short| table.name_to_ty.contains_key(short))
}

fn method_display_name(name: &MethodName) -> String {
    match name {
        MethodName::Constructor => "_init".to_owned(),
        MethodName::Destructor => "_destroy".to_owned(),
        MethodName::Named(ident) => ident.name.clone(),
        MethodName::Operator(op) => operator_display_name(op).to_owned(),
    }
}

fn operator_display_name(op: &OperatorKind) -> &'static str {
    match op {
        OperatorKind::Plus => "+",
        OperatorKind::Minus | OperatorKind::UnaryMinus => "-",
        OperatorKind::Star => "*",
        OperatorKind::Slash => "/",
        OperatorKind::Percent => "%",
        OperatorKind::EqEq => "==",
        OperatorKind::NotEq => "!=",
        OperatorKind::Lt => "<",
        OperatorKind::Gt => ">",
        OperatorKind::Le => "<=",
        OperatorKind::Ge => ">=",
        OperatorKind::Index => "[]",
    }
}

#[allow(dead_code)]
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

/// Returns whether `call` invokes a `DotNet.` / `DotNet::` CLR path.
fn is_dotnet_call(call: &CallExpr) -> bool {
    matches!(
        call.callee.as_ref(),
        Expr::Path(path)
            if path.path.segments.first().is_some_and(|segment| segment.name == "DotNet")
    )
}
