use lumina_ast::*;
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::resolve::{resolve_type_ref, ResolveCtx};
use crate::table::SymbolTable;
use crate::termination::block_terminates;
use crate::ty::{SemTy, TypeId};

/// Checks unreachable statements and missing return paths in `file`.
pub fn check_reachability(file: &SourceFile, table: &SymbolTable, diags: &mut Vec<Diagnostic>) {
    let file_ns: Vec<Ident> = file
        .namespaces
        .iter()
        .flat_map(|decl| decl.path.iter().cloned())
        .collect();
    walk_items(&file.items, &file_ns, &file_ns, table, diags);
}

fn walk_items(
    items: &[Item],
    current_ns: &[Ident],
    file_ns: &[Ident],
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) {
    for item in items {
        match item {
            Item::Class(class) => {
                if let Some(id) = table.user_type_id(&full_name(current_ns, &class.name.name)) {
                    check_members(id, &class.members, table, diags);
                }
            }
            Item::Struct(value) => {
                if let Some(id) = table.user_type_id(&full_name(current_ns, &value.name.name)) {
                    check_members(id, &value.members, table, diags);
                }
            }
            Item::Namespace(block) => {
                let ns = effective_namespace(&block.path, current_ns, file_ns);
                walk_items(&block.items, &ns, file_ns, table, diags);
            }
            Item::Enum(_) | Item::Import(_) => {}
        }
    }
}

fn effective_namespace(path: &[Ident], current_ns: &[Ident], file_ns: &[Ident]) -> Vec<Ident> {
    let is_absolute = !file_ns.is_empty()
        && path
            .first()
            .is_some_and(|first| first.name == file_ns[0].name);
    if is_absolute {
        return path.to_vec();
    }
    let mut result = current_ns.to_vec();
    result.extend(path.iter().cloned());
    result
}

fn full_name(ns: &[Ident], name: &str) -> String {
    if ns.is_empty() {
        name.to_owned()
    } else {
        format!(
            "{}.{}",
            ns.iter()
                .map(|part| part.name.as_str())
                .collect::<Vec<_>>()
                .join("."),
            name
        )
    }
}

fn check_members(
    id: TypeId,
    members: &[ClassMember],
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) {
    let Some(info) = table.types.get(id.0 as usize).cloned() else {
        return;
    };
    for member in members {
        match member {
            ClassMember::Method(method) => {
                if let Some(body) = &method.body {
                    let ret = resolve_return_type(
                        method.return_type.as_ref(),
                        &info,
                        &method.generics,
                        table,
                    );
                    check_body(body, &ret, method.span, table, diags);
                }
            }
            ClassMember::Property(property) => {
                if let Some(getter) = &property.getter {
                    let ret = resolve_return_type(Some(&property.ty), &info, &[], table);
                    check_body(getter, &ret, property.span, table, diags);
                }
                if let Some(setter) = &property.setter {
                    check_body(&setter.body, &SemTy::Void, setter.span, table, diags);
                }
            }
            ClassMember::Field(_) | ClassMember::Const(_) => {}
        }
    }
}

fn resolve_return_type(
    ty: Option<&TypeRef>,
    info: &crate::table::TypeInfo,
    method_generics: &[GenericParam],
    table: &SymbolTable,
) -> SemTy {
    let Some(ty) = ty else {
        return SemTy::Void;
    };
    let mut generics = info.generics.clone();
    generics.extend(method_generics.iter().map(|param| param.name.clone()));
    let ctx = ResolveCtx {
        current_ns: &info.parent_ns,
        current_generics: &generics,
    };
    let mut ignored = Vec::new();
    resolve_type_ref(ty, &ctx, table, &mut ignored)
}

fn check_body(
    body: &BlockStmt,
    ret: &SemTy,
    span: Span,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) {
    if !ret.is_error() && *ret != SemTy::Void && !block_terminates(body) {
        diags.push(Diagnostic {
            code: "LUM0321",
            severity: Severity::Error,
            message: "method may not return a value on all paths".to_owned(),
            message_key: Some("LUM0321.message".into()),
            message_args: Default::default(),
            span,
            labels: vec![Label {
                span,
                message: "missing return on some paths".to_owned(),
                message_key: None,
                message_args: Default::default(),
            }],
            notes: Vec::new(),
            suggestions: Vec::new(),
        });
    }
    check_block_reachability(body, diags);
    let _ = table;
}

fn check_block_reachability(block: &BlockStmt, diags: &mut Vec<Diagnostic>) {
    let mut terminated = false;
    let mut reported_unreachable = false;
    for statement in &block.stmts {
        if terminated {
            if !reported_unreachable {
                let span = stmt_span(statement);
                diags.push(Diagnostic {
                    code: "LUM0320",
                    severity: Severity::Warning,
                    message: "unreachable statement".to_owned(),
                    message_key: None,
                    message_args: Default::default(),
                    span,
                    labels: vec![Label {
                        span,
                        message: "unreachable".to_owned(),
                        message_key: None,
                        message_args: Default::default(),
                    }],
                    notes: Vec::new(),
                    suggestions: Vec::new(),
                });
                reported_unreachable = true;
            }
            continue;
        }
        if crate::termination::stmt_terminates(statement) {
            terminated = true;
        }
        check_sub_block_reachability(statement, diags);
    }
}

fn check_sub_block_reachability(stmt: &Stmt, diags: &mut Vec<Diagnostic>) {
    match stmt {
        Stmt::Block(block) => check_block_reachability(block, diags),
        Stmt::If(value) => {
            check_block_reachability(&value.then_branch, diags);
            match &value.else_branch {
                Some(ElseBranch::Else(block)) => check_block_reachability(block, diags),
                Some(ElseBranch::ElseIf(inner)) => {
                    check_sub_block_reachability(&Stmt::If((**inner).clone()), diags)
                }
                None => {}
            }
            visit_expr_lambdas(&value.cond, diags);
        }
        Stmt::While(value) => {
            check_block_reachability(&value.body, diags);
            visit_expr_lambdas(&value.cond, diags);
        }
        Stmt::For(value) => {
            if let Some(init) = &value.init {
                check_sub_block_reachability(init, diags);
            }
            if let Some(cond) = &value.cond {
                visit_expr_lambdas(cond, diags);
            }
            if let Some(update) = &value.update {
                check_sub_block_reachability(update, diags);
            }
            check_block_reachability(&value.body, diags);
        }
        Stmt::ForIn(value) => {
            visit_expr_lambdas(&value.iterable, diags);
            check_block_reachability(&value.body, diags);
        }
        Stmt::Switch(value) => {
            visit_expr_lambdas(&value.value, diags);
            for case in &value.cases {
                for pattern in &case.patterns {
                    visit_pattern_lambdas(pattern, diags);
                }
                if let Some(guard) = &case.guard {
                    visit_expr_lambdas(guard, diags);
                }
                for statement in &case.body {
                    check_sub_block_reachability(statement, diags);
                }
            }
            if let Some(default) = &value.default {
                for statement in default {
                    check_sub_block_reachability(statement, diags);
                }
            }
        }
        Stmt::Try(value) => {
            check_block_reachability(&value.body, diags);
            for catch in &value.catches {
                check_block_reachability(&catch.body, diags);
            }
            if let Some(finally) = &value.finally {
                check_block_reachability(finally, diags);
            }
        }
        Stmt::Var(value) => {
            if let Some(initializer) = &value.initializer {
                visit_expr_lambdas(initializer, diags);
            }
        }
        Stmt::Expr(value) => visit_expr_lambdas(&value.expr, diags),
        Stmt::Return(value) => {
            if let Some(expr) = &value.expr {
                visit_expr_lambdas(expr, diags);
            }
        }
        Stmt::Throw(value) => visit_expr_lambdas(&value.expr, diags),
        Stmt::AssertIf(value) => {
            visit_expr_lambdas(&value.cond, diags);
            visit_expr_lambdas(&value.message, diags);
        }
        Stmt::AssertMsg(value) => visit_expr_lambdas(&value.message, diags),
        Stmt::Break(_) | Stmt::Continue(_) | Stmt::Empty(_) => {}
    }
}

fn visit_pattern_lambdas(pattern: &Pattern, diags: &mut Vec<Diagnostic>) {
    match pattern {
        Pattern::Const(expr) => visit_expr_lambdas(expr, diags),
        Pattern::Or(patterns) => {
            for pattern in patterns {
                visit_pattern_lambdas(pattern, diags);
            }
        }
        Pattern::Type { .. } => {}
    }
}

fn visit_expr_lambdas(expr: &Expr, diags: &mut Vec<Diagnostic>) {
    match expr {
        Expr::Lambda(value) => check_block_reachability(&value.body, diags),
        Expr::Binary(value) => {
            visit_expr_lambdas(&value.lhs, diags);
            visit_expr_lambdas(&value.rhs, diags);
        }
        Expr::Unary(value) => visit_expr_lambdas(&value.operand, diags),
        Expr::Ternary(value) => {
            visit_expr_lambdas(&value.cond, diags);
            visit_expr_lambdas(&value.then_expr, diags);
            visit_expr_lambdas(&value.else_expr, diags);
        }
        Expr::Assign(value) => {
            visit_expr_lambdas(&value.target, diags);
            visit_expr_lambdas(&value.value, diags);
        }
        Expr::Call(value) => {
            visit_expr_lambdas(&value.callee, diags);
            for arg in &value.args {
                visit_expr_lambdas(arg, diags);
            }
        }
        Expr::Index(value) => {
            visit_expr_lambdas(&value.obj, diags);
            visit_expr_lambdas(&value.index, diags);
        }
        Expr::Member(value) => visit_expr_lambdas(&value.obj, diags),
        Expr::NullCondMember(value) => visit_expr_lambdas(&value.obj, diags),
        Expr::New(value) => {
            for arg in &value.args {
                visit_expr_lambdas(arg, diags);
            }
        }
        Expr::NewArray(value) => visit_expr_lambdas(&value.size, diags),
        Expr::Cast(value) => visit_expr_lambdas(&value.expr, diags),
        Expr::Is(value) => visit_expr_lambdas(&value.expr, diags),
        Expr::As(value) => visit_expr_lambdas(&value.expr, diags),
        Expr::Range(value) => {
            if let Some(start) = &value.start {
                visit_expr_lambdas(start, diags);
            }
            if let Some(end) = &value.end {
                visit_expr_lambdas(end, diags);
            }
        }
        Expr::ArrayLit(value) => {
            for element in &value.elements {
                visit_expr_lambdas(element, diags);
            }
        }
        Expr::Paren(value) => visit_expr_lambdas(&value.inner, diags),
        _ => {}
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
