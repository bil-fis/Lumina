#![allow(clippy::too_many_arguments)]

use std::collections::{HashMap, HashSet};

use lumina_ast::*;
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::convert::{is_implicitly_convertible, numeric_promote};
use crate::inheritance::is_ancestor_or_self;
use crate::interface_check::collect_class_methods;
use crate::overload::{collect_methods_by_name, resolve_overload};
use crate::resolve::{resolve_type_ref, ResolveCtx};
use crate::scope::ScopeStack;
use crate::table::{
    ConstValue, MemberHandle, MemberKind, MethodHandle, MethodInfo, SymbolTable, TypeInfo, TypeKind,
};
use crate::ty::{SemTy, TypeId};
use crate::visibility::{is_member_visible, report_inaccessible};

/// Body type-checking context for one function.
pub struct FnCtx<'a> {
    /// Symbol table of the compilation unit.
    pub table: &'a SymbolTable,
    /// Lexical scope stack.
    pub scopes: ScopeStack,
    /// Diagnostics emitted by this body.
    pub diags: &'a mut Vec<Diagnostic>,
    /// Type containing the current function, when applicable.
    pub class_id: Option<TypeId>,
    /// Methods selected at call sites inside the current body.
    pub resolved_calls: &'a mut HashMap<Span, MethodHandle>,
    /// Fields selected at access sites inside the current body.
    pub resolved_members: &'a mut HashMap<Span, MemberHandle>,
    /// Constant values selected at reference sites inside the current body.
    pub resolved_consts: &'a mut HashMap<Span, ConstValue>,
    /// Inferred type of every checked expression.
    pub expr_types: &'a mut HashMap<Span, SemTy>,
    /// Methods selected by method-reference expressions.
    pub resolved_method_refs: &'a mut HashMap<Span, MethodHandle>,
    ns: Vec<Ident>,
    generics: Vec<Ident>,
}

/// Type-checks every method, property accessor and lambda body in `file`.
pub fn check_all_bodies(
    file: &SourceFile,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &mut HashMap<Span, MethodHandle>,
    resolved_members: &mut HashMap<Span, MemberHandle>,
    resolved_consts: &mut HashMap<Span, ConstValue>,
    expr_types: &mut HashMap<Span, SemTy>,
    resolved_method_refs: &mut HashMap<Span, MethodHandle>,
) {
    let file_ns = file_namespaces(file);
    walk_items(
        &file.items,
        &file_ns,
        &file_ns,
        table,
        diags,
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
    );
}

fn file_namespaces(file: &SourceFile) -> Vec<Ident> {
    file.namespaces
        .iter()
        .flat_map(|decl| decl.path.iter().cloned())
        .collect()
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

fn walk_items(
    items: &[Item],
    current_ns: &[Ident],
    file_ns: &[Ident],
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &mut HashMap<Span, MethodHandle>,
    resolved_members: &mut HashMap<Span, MemberHandle>,
    resolved_consts: &mut HashMap<Span, ConstValue>,
    expr_types: &mut HashMap<Span, SemTy>,
    resolved_method_refs: &mut HashMap<Span, MethodHandle>,
) {
    for item in items {
        match item {
            Item::Class(class) => {
                if let Some(id) = table.user_type_id(&full_name(current_ns, &class.name.name)) {
                    check_type_members(
                        id,
                        &class.name,
                        &class.members,
                        table,
                        diags,
                        resolved_calls,
                        resolved_members,
                        resolved_consts,
                        expr_types,
                        resolved_method_refs,
                    );
                }
            }
            Item::Struct(value) => {
                if let Some(id) = table.user_type_id(&full_name(current_ns, &value.name.name)) {
                    check_type_members(
                        id,
                        &value.name,
                        &value.members,
                        table,
                        diags,
                        resolved_calls,
                        resolved_members,
                        resolved_consts,
                        expr_types,
                        resolved_method_refs,
                    );
                }
            }
            Item::Namespace(block) => {
                let ns = effective_namespace(&block.path, current_ns, file_ns);
                walk_items(
                    &block.items,
                    &ns,
                    file_ns,
                    table,
                    diags,
                    resolved_calls,
                    resolved_members,
                    resolved_consts,
                    expr_types,
                    resolved_method_refs,
                );
            }
            Item::Enum(_) | Item::Import(_) => {}
        }
    }
}

fn check_type_members(
    id: TypeId,
    type_name: &Ident,
    members: &[ClassMember],
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &mut HashMap<Span, MethodHandle>,
    resolved_members: &mut HashMap<Span, MemberHandle>,
    resolved_consts: &mut HashMap<Span, ConstValue>,
    expr_types: &mut HashMap<Span, SemTy>,
    resolved_method_refs: &mut HashMap<Span, MethodHandle>,
) {
    let Some(info) = table.types.get(id.0 as usize).cloned() else {
        return;
    };
    for member in members {
        match member {
            ClassMember::Method(method) if method.body.is_some() => {
                check_method_body(
                    method,
                    id,
                    type_name,
                    &info,
                    table,
                    diags,
                    resolved_calls,
                    resolved_members,
                    resolved_consts,
                    expr_types,
                    resolved_method_refs,
                );
            }
            ClassMember::Field(field) => {
                if let Some(initializer) = &field.initializer {
                    check_field_initializer(
                        field,
                        initializer,
                        id,
                        &info,
                        table,
                        diags,
                        resolved_calls,
                        resolved_members,
                        resolved_consts,
                        expr_types,
                        resolved_method_refs,
                    );
                }
            }
            ClassMember::Property(property) => {
                check_property_body(
                    property,
                    id,
                    &info,
                    table,
                    diags,
                    resolved_calls,
                    resolved_members,
                    resolved_consts,
                    expr_types,
                    resolved_method_refs,
                );
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_field_initializer(
    field: &FieldDecl,
    initializer: &Expr,
    id: TypeId,
    info: &TypeInfo,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &mut HashMap<Span, MethodHandle>,
    resolved_members: &mut HashMap<Span, MemberHandle>,
    resolved_consts: &mut HashMap<Span, ConstValue>,
    expr_types: &mut HashMap<Span, SemTy>,
    resolved_method_refs: &mut HashMap<Span, MethodHandle>,
) {
    let ctx = ResolveCtx {
        current_ns: &info.parent_ns,
        current_generics: &info.generics,
    };
    let declared_ty = resolve_type_ref(&field.ty, &ctx, table, diags);
    // Field initializers run in a static context (no `this`). Using a method
    // context with `this_ty = None` lets `TypeName.field` resolve and records
    // member handles into `resolved_members` for lowering.
    let mut fn_ctx = new_fn_ctx(
        declared_ty.clone(),
        None,
        info,
        id,
        table,
        diags,
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
    );
    let init_ty = fn_ctx.check_expr(initializer);
    if !init_ty.is_error()
        && !declared_ty.is_error()
        && !is_implicitly_convertible(&init_ty, &declared_ty, table)
    {
        fn_ctx.error(
            "LUM0304",
            format!(
                "field initializer type mismatch: expected {:?}, got {:?}",
                declared_ty, init_ty
            ),
            initializer.span(),
        );
    }
}

fn check_method_body(
    method: &MethodDecl,
    id: TypeId,
    type_name: &Ident,
    info: &TypeInfo,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &mut HashMap<Span, MethodHandle>,
    resolved_members: &mut HashMap<Span, MemberHandle>,
    resolved_consts: &mut HashMap<Span, ConstValue>,
    expr_types: &mut HashMap<Span, SemTy>,
    resolved_method_refs: &mut HashMap<Span, MethodHandle>,
) {
    let mut generics = info.generics.clone();
    generics.extend(method.generics.iter().map(|param| param.name.clone()));
    let ctx = ResolveCtx {
        current_ns: &info.parent_ns,
        current_generics: &generics,
    };
    let fn_ret = method
        .return_type
        .as_ref()
        .map(|ty| resolve_type_ref(ty, &ctx, table, diags))
        .unwrap_or(SemTy::Void);
    let this_ty = if method.is_static {
        None
    } else {
        Some(sem_ty_of_kind(info.kind, id))
    };

    let mut fn_ctx = FnCtx {
        table,
        scopes: ScopeStack::new(fn_ret, this_ty),
        diags,
        class_id: Some(id),
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
        ns: info.parent_ns.clone(),
        generics,
    };
    fn_ctx.scopes.in_static_ctor = method.is_static
        && matches!(&method.name, MethodName::Named(name) if name.name == type_name.name);
    fn_ctx.scopes.push();
    for param in &method.params {
        let ty = fn_ctx.resolve_ty_quiet(&param.ty);
        fn_ctx.scopes.insert(param.name.name.clone(), ty);
    }
    if let Some(body) = &method.body {
        fn_ctx.check_block(body);
    }
    fn_ctx.scopes.pop();
}

fn check_property_body(
    property: &PropertyDecl,
    id: TypeId,
    info: &TypeInfo,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &mut HashMap<Span, MethodHandle>,
    resolved_members: &mut HashMap<Span, MemberHandle>,
    resolved_consts: &mut HashMap<Span, ConstValue>,
    expr_types: &mut HashMap<Span, SemTy>,
    resolved_method_refs: &mut HashMap<Span, MethodHandle>,
) {
    let this_ty = Some(sem_ty_of_kind(info.kind, id));
    let ctx = ResolveCtx {
        current_ns: &info.parent_ns,
        current_generics: &info.generics,
    };
    let property_ty = resolve_type_ref(&property.ty, &ctx, table, diags);
    if let Some(getter) = &property.getter {
        let mut fn_ctx = new_fn_ctx(
            property_ty.clone(),
            this_ty.clone(),
            info,
            id,
            table,
            diags,
            resolved_calls,
            resolved_members,
            resolved_consts,
            expr_types,
            resolved_method_refs,
        );
        fn_ctx.check_block(getter);
    }
    if let Some(setter) = &property.setter {
        let mut fn_ctx = new_fn_ctx(
            SemTy::Void,
            this_ty,
            info,
            id,
            table,
            diags,
            resolved_calls,
            resolved_members,
            resolved_consts,
            expr_types,
            resolved_method_refs,
        );
        if let Some(param) = &setter.param {
            fn_ctx
                .scopes
                .insert(param.name.clone(), property_ty.clone());
        }
        fn_ctx.check_block(&setter.body);
    }
}

fn new_fn_ctx<'a>(
    fn_ret: SemTy,
    this_ty: Option<SemTy>,
    info: &TypeInfo,
    id: TypeId,
    table: &'a SymbolTable,
    diags: &'a mut Vec<Diagnostic>,
    resolved_calls: &'a mut HashMap<Span, MethodHandle>,
    resolved_members: &'a mut HashMap<Span, MemberHandle>,
    resolved_consts: &'a mut HashMap<Span, ConstValue>,
    expr_types: &'a mut HashMap<Span, SemTy>,
    resolved_method_refs: &'a mut HashMap<Span, MethodHandle>,
) -> FnCtx<'a> {
    FnCtx {
        table,
        scopes: ScopeStack::new(fn_ret, this_ty),
        diags,
        class_id: Some(id),
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
        ns: info.parent_ns.clone(),
        generics: info.generics.clone(),
    }
}

fn sem_ty_of_kind(kind: TypeKind, id: TypeId) -> SemTy {
    match kind {
        TypeKind::Class => SemTy::Class(id),
        TypeKind::Struct => SemTy::Struct(id),
        TypeKind::Enum => SemTy::Enum(id),
        TypeKind::Interface => SemTy::Interface(id),
    }
}

impl<'a> FnCtx<'a> {
    fn resolve_ty(&mut self, ty: &TypeRef) -> SemTy {
        let ctx = ResolveCtx {
            current_ns: &self.ns,
            current_generics: &self.generics,
        };
        resolve_type_ref(ty, &ctx, self.table, self.diags)
    }

    /// Resolves a type reference without emitting diagnostics.
    ///
    /// Used for type positions that `collect_members` already resolved, so
    /// reporting here would duplicate the `LUM0501` warning.
    fn resolve_ty_quiet(&mut self, ty: &TypeRef) -> SemTy {
        let ctx = ResolveCtx {
            current_ns: &self.ns,
            current_generics: &self.generics,
        };
        let mut ignored = Vec::new();
        resolve_type_ref(ty, &ctx, self.table, &mut ignored)
    }

    /// Reports `LUM0501` when the qualifier of a qualified path does not name a
    /// type (e.g. `File.Exists(...)` without `import IO;`).
    ///
    /// Locals and generic parameters shadow type names, and lowercase
    /// qualifiers are not types, so both are skipped.
    fn report_undefined_qualifier(&mut self, segments: &[Ident]) {
        let Some(first) = segments.first() else {
            return;
        };
        if self.scopes.lookup(&first.name).is_some() {
            return;
        }
        if self.generics.iter().any(|param| param.name == first.name) {
            return;
        }
        if !first
            .name
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
        {
            return;
        }
        let name = segments
            .iter()
            .map(|segment| segment.name.as_str())
            .collect::<Vec<_>>()
            .join(".");
        let end = segments
            .last()
            .map(|segment| segment.span.end)
            .unwrap_or(first.span.end);
        let span = Span {
            file: first.span.file,
            start: first.span.start,
            end,
        };
        let message = format!("undefined type `{name}`");
        self.diags.push(Diagnostic {
            code: "LUM0501",
            severity: Severity::Warning,
            message: message.clone(),
            message_key: Some("LUM0501.message".into()),
            message_args: Default::default(),
            span,
            labels: vec![Label {
                span,
                message,
                message_key: Some("LUM0501.label".into()),
                message_args: Default::default(),
            }],
            notes: Vec::new(),
            suggestions: Vec::new(),
        });
    }

    fn error(&mut self, code: &'static str, message: impl Into<String>, span: Span) {
        let message = message.into();
        let args = extract_message_args(&message);
        self.diags.push(Diagnostic {
            code,
            severity: Severity::Error,
            message: message.clone(),
            message_key: Some(format!("{code}.message")),
            message_args: args.clone(),
            span,
            labels: vec![Label {
                span,
                message,
                message_key: Some(format!("{code}.label")),
                message_args: args,
            }],
            notes: Vec::new(),
            suggestions: Vec::new(),
        });
    }

    fn check_visible(
        &mut self,
        visibility: &lumina_ast::Visibility,
        declaring_ty: TypeId,
        name: &str,
        span: Span,
    ) -> bool {
        if is_member_visible(visibility, declaring_ty, self.class_id, self.table) {
            return true;
        }
        report_inaccessible(self.diags, span, name, visibility);
        false
    }

    fn check_block(&mut self, block: &BlockStmt) {
        self.scopes.push();
        for statement in &block.stmts {
            self.check_stmt(statement);
        }
        self.scopes.pop();
    }

    fn check_bool(&mut self, ty: &SemTy, span: Span) {
        if !ty.is_error() && !is_implicitly_convertible(ty, &SemTy::Bool, self.table) {
            self.error("LUM0306", "condition must be bool", span);
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::Var(value) => {
                let target = self.resolve_ty(&value.ty);
                if let Some(initializer) = &value.initializer {
                    let source = self.check_expr(initializer);
                    if !is_assignable(&source, &target, self.table) {
                        self.error(
                            "LUM0304",
                            format!(
                                "type mismatch: expected {}, found {}",
                                target.display(self.table),
                                source.display(self.table)
                            ),
                            initializer.span(),
                        );
                    }
                }
                self.scopes.insert(value.name.name.clone(), target);
            }
            Stmt::Expr(value) => {
                let ty = self.check_expr(&value.expr);
                if ty == SemTy::Void && !matches!(value.expr, Expr::Call(_)) {
                    self.error("LUM0312", "void value cannot be used here", value.span);
                }
            }
            Stmt::Block(block) => self.check_block(block),
            Stmt::If(value) => {
                let cond = self.check_expr(&value.cond);
                self.check_bool(&cond, value.cond.span());
                self.check_block(&value.then_branch);
                match &value.else_branch {
                    Some(ElseBranch::Else(block)) => self.check_block(block),
                    Some(ElseBranch::ElseIf(inner)) => {
                        self.check_stmt(&Stmt::If((**inner).clone()))
                    }
                    None => {}
                }
            }
            Stmt::While(value) => {
                let cond = self.check_expr(&value.cond);
                self.check_bool(&cond, value.cond.span());
                self.check_block(&value.body);
            }
            Stmt::For(value) => {
                self.scopes.push();
                if let Some(init) = &value.init {
                    self.check_stmt(init);
                }
                if let Some(cond) = &value.cond {
                    let cond_ty = self.check_expr(cond);
                    self.check_bool(&cond_ty, cond.span());
                }
                if let Some(update) = &value.update {
                    self.check_stmt(update);
                }
                self.check_block(&value.body);
                self.scopes.pop();
            }
            Stmt::ForIn(value) => {
                let iterable = self.check_expr(&value.iterable);
                let var_ty = value.var_ty.as_ref().map(|ty| self.resolve_ty(ty));
                let iter_ty = match iterable {
                    SemTy::Range => Some(SemTy::Int),
                    SemTy::Array(inner) => Some(*inner),
                    _ => None,
                };
                if let (Some(iter), Some(target)) = (&iter_ty, &var_ty) {
                    if !is_implicitly_convertible(iter, target, self.table) {
                        self.error(
                            "LUM0304",
                            "type mismatch in for-in loop",
                            value.iterable.span(),
                        );
                    }
                }
                self.scopes
                    .insert(value.var_name.name.clone(), var_ty.unwrap_or(SemTy::Error));
                self.check_block(&value.body);
            }
            Stmt::Switch(value) => {
                let value_ty = self.check_expr(&value.value);
                for case in &value.cases {
                    self.check_switch_case(case, &value_ty);
                }
                if let Some(default) = &value.default {
                    for statement in default {
                        self.check_stmt(statement);
                    }
                }
            }
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Empty(_) => {}
            Stmt::Return(value) => {
                let fn_ret = self.scopes.fn_ret.clone();
                match (&value.expr, fn_ret) {
                    (Some(expr), SemTy::Void) => {
                        self.check_expr(expr);
                        self.error("LUM0308", "void method cannot return a value", value.span);
                    }
                    (Some(expr), expected) => {
                        let source = self.check_expr(expr);
                        if !is_assignable(&source, &expected, self.table) {
                            self.error(
                                "LUM0307",
                                format!(
                                    "return type mismatch: expected {}, found {}",
                                    expected.display(self.table),
                                    source.display(self.table)
                                ),
                                expr.span(),
                            );
                        }
                    }
                    (None, _) => {}
                }
            }
            Stmt::Throw(value) => {
                let ty = self.check_expr(&value.expr);
                if !ty.is_error() && is_exception(&ty, self.table) == Some(false) {
                    self.error(
                        "LUM0309",
                        "throw type must derive from Exception",
                        value.expr.span(),
                    );
                }
            }
            Stmt::Try(value) => {
                self.check_block(&value.body);
                for catch in &value.catches {
                    let catch_ty = self.resolve_ty(&catch.ty);
                    if !catch_ty.is_error() && is_exception(&catch_ty, self.table) == Some(false) {
                        self.error(
                            "LUM0309",
                            "catch type must derive from Exception",
                            catch.ty.span,
                        );
                    }
                    self.scopes.push();
                    self.scopes.insert(catch.var.name.clone(), catch_ty);
                    self.check_block(&catch.body);
                    self.scopes.pop();
                }
                if let Some(finally) = &value.finally {
                    self.check_block(finally);
                }
            }
            Stmt::AssertIf(value) => {
                let cond = self.check_expr(&value.cond);
                self.check_bool(&cond, value.cond.span());
                let message = self.check_expr(&value.message);
                if !message.is_error() && message != SemTy::String {
                    self.error(
                        "LUM0304",
                        "assert message must be a string",
                        value.message.span(),
                    );
                }
            }
            Stmt::AssertMsg(value) => {
                let message = self.check_expr(&value.message);
                if !message.is_error() && message != SemTy::String {
                    self.error(
                        "LUM0304",
                        "assert message must be a string",
                        value.message.span(),
                    );
                }
            }
        }
    }

    fn check_switch_case(&mut self, case: &SwitchCase, value_ty: &SemTy) {
        self.scopes.push();
        for pattern in &case.patterns {
            self.check_pattern(pattern, value_ty);
        }
        if let Some(guard) = &case.guard {
            let guard_ty = self.check_expr(guard);
            self.check_bool(&guard_ty, guard.span());
        }
        for statement in &case.body {
            self.check_stmt(statement);
        }
        self.scopes.pop();
    }

    fn check_pattern(&mut self, pattern: &Pattern, value_ty: &SemTy) -> bool {
        match pattern {
            Pattern::Const(expr) => {
                let pattern_ty = self.check_expr(expr);
                if pattern_ty.is_error() || value_ty.is_error() {
                    return true;
                }
                is_implicitly_convertible(&pattern_ty, value_ty, self.table)
            }
            Pattern::Or(patterns) => patterns
                .iter()
                .all(|pattern| self.check_pattern(pattern, value_ty)),
            Pattern::Type { ty, bind } => {
                let pattern_ty = self.resolve_ty(ty);
                if let Some(bind) = bind {
                    self.scopes.insert(bind.name.clone(), pattern_ty);
                }
                true
            }
        }
    }

    fn check_expr(&mut self, expr: &Expr) -> SemTy {
        let ty = self.check_expr_inner(expr);
        self.expr_types.insert(expr.span(), ty.clone());
        ty
    }

    fn check_expr_inner(&mut self, expr: &Expr) -> SemTy {
        match expr {
            Expr::Int(value) => check_int_literal(value, self),
            Expr::Float(value) => {
                if matches!(value.suffix, Some(NumericSuffix::Float)) {
                    SemTy::Float
                } else {
                    SemTy::Double
                }
            }
            Expr::Char(_) => SemTy::Char,
            Expr::String(_) => SemTy::String,
            Expr::Interpolated(value) => {
                for part in &value.parts {
                    if let InterpolatedPart::Expr(expr) = part {
                        self.check_expr(expr);
                    }
                }
                SemTy::String
            }
            Expr::Bool(_) => SemTy::Bool,
            Expr::Null(_) => SemTy::Null,
            Expr::ArrayLit(value) => {
                let Some(first) = value.elements.first() else {
                    return SemTy::Error;
                };
                let element_ty = self.check_expr(first);
                for element in value.elements.iter().skip(1) {
                    let ty = self.check_expr(element);
                    if !is_implicitly_convertible(&ty, &element_ty, self.table) {
                        self.error("LUM0304", "array element type mismatch", element.span());
                    }
                }
                SemTy::Array(Box::new(element_ty))
            }
            Expr::Path(value) => self.check_path_expr(value),
            Expr::Binary(value) => self.check_binary(value),
            Expr::Unary(value) => {
                let operand = self.check_expr(&value.operand);
                match value.op {
                    UnaryOp::Neg if operand.is_numeric() || operand.is_error() => operand,
                    UnaryOp::Neg => {
                        if let Some((ret, handle)) =
                            operator_return(self.table, &operand, OperatorKind::UnaryMinus, 1)
                        {
                            self.resolved_calls.insert(value.span, handle);
                            ret
                        } else if type_id_of(&operand).is_some() {
                            operand
                        } else {
                            self.error(
                                "LUM0304",
                                "unary '-' requires a numeric operand",
                                value.span,
                            );
                            SemTy::Error
                        }
                    }
                    UnaryOp::Not if operand == SemTy::Bool || operand.is_error() => SemTy::Bool,
                    UnaryOp::Not => {
                        self.error("LUM0304", "unary '!' requires bool", value.span);
                        SemTy::Bool
                    }
                    UnaryOp::BitNot
                        if matches!(operand, SemTy::Int | SemTy::Long) || operand.is_error() =>
                    {
                        operand
                    }
                    UnaryOp::BitNot => {
                        self.error("LUM0304", "unary '~' requires an integer", value.span);
                        SemTy::Error
                    }
                    UnaryOp::PreIncrement
                    | UnaryOp::PreDecrement
                    | UnaryOp::PostIncrement
                    | UnaryOp::PostDecrement
                        if operand.is_numeric() || operand.is_error() =>
                    {
                        operand
                    }
                    _ => {
                        self.error(
                            "LUM0304",
                            "increment requires a numeric operand",
                            value.span,
                        );
                        SemTy::Error
                    }
                }
            }
            Expr::Ternary(value) => {
                let cond = self.check_expr(&value.cond);
                self.check_bool(&cond, value.cond.span());
                let then_ty = self.check_expr(&value.then_expr);
                let else_ty = self.check_expr(&value.else_expr);
                if then_ty.is_error() || else_ty.is_error() {
                    return SemTy::Error;
                }
                if is_implicitly_convertible(&then_ty, &else_ty, self.table) {
                    else_ty
                } else if is_implicitly_convertible(&else_ty, &then_ty, self.table) {
                    then_ty
                } else {
                    self.error(
                        "LUM0304",
                        "ternary branches have incompatible types",
                        value.span,
                    );
                    SemTy::Error
                }
            }
            Expr::Assign(value) => self.check_assign(value),
            Expr::Call(value) => self.check_call(value),
            Expr::Index(value) => {
                let obj_ty = self.check_expr(&value.obj);
                let index_ty = self.check_expr(&value.index);
                if obj_ty.is_error() {
                    return SemTy::Error;
                }
                if let SemTy::Array(inner) = obj_ty {
                    if !matches!(index_ty, SemTy::Int | SemTy::Long | SemTy::Char)
                        && !index_ty.is_error()
                    {
                        self.error("LUM0304", "array index must be an integer", value.span);
                    }
                    *inner
                } else if let Some(elem) = collection_index_ty(self.table, &obj_ty) {
                    elem
                } else {
                    self.error("LUM0313", "only arrays can be indexed", value.span);
                    SemTy::Error
                }
            }
            Expr::Member(value) => self.check_member(&value.obj, &value.name, value.span),
            Expr::NullCondMember(value) => {
                let inner = self.check_expr(&value.obj);
                match inner {
                    SemTy::Nullable(inner) => {
                        let result =
                            self.check_member_expr_ty(*inner, &value.name.name, value.span);
                        SemTy::Nullable(Box::new(result))
                    }
                    ty if ty.is_reference_like() => {
                        let result = self.check_member_expr_ty(ty, &value.name.name, value.span);
                        SemTy::Nullable(Box::new(result))
                    }
                    SemTy::Error => SemTy::Error,
                    _ => {
                        self.error("LUM0304", "'?.' requires a nullable operand", value.span);
                        SemTy::Error
                    }
                }
            }
            Expr::New(value) => self.check_new(value),
            Expr::NewArray(value) => {
                let element = self.resolve_ty(&value.elem_ty);
                let size = self.check_expr(&value.size);
                if !matches!(size, SemTy::Int | SemTy::Long | SemTy::Char) && !size.is_error() {
                    self.error("LUM0304", "array size must be an integer", value.span);
                }
                SemTy::Array(Box::new(element))
            }
            Expr::Cast(value) => {
                let source = self.check_expr(&value.expr);
                let target = self.resolve_ty(&value.ty);
                if !is_cast_related(&source, &target, self.table) {
                    self.error("LUM0304", "invalid cast", value.span);
                }
                target
            }
            Expr::Is(value) => {
                let source = self.check_expr(&value.expr);
                let target = self.resolve_ty(&value.ty);
                if !is_cast_related(&source, &target, self.table) {
                    self.error("LUM0304", "invalid 'is' comparison", value.span);
                }
                SemTy::Bool
            }
            Expr::As(value) => {
                let source = self.check_expr(&value.expr);
                let target = self.resolve_ty(&value.ty);
                if !is_cast_related(&source, &target, self.table) {
                    self.error("LUM0304", "invalid 'as' conversion", value.span);
                }
                SemTy::Nullable(Box::new(target))
            }
            Expr::Range(_) => SemTy::Range,
            Expr::Lambda(value) => self.check_lambda(value),
            Expr::Typeof(value) => {
                let _ = self.resolve_ty(&value.ty);
                self.table
                    .name_to_ty
                    .get("Type")
                    .cloned()
                    .unwrap_or(SemTy::Object)
            }
            Expr::Sizeof(_) => SemTy::Int,
            Expr::Nameof(_) => SemTy::String,
            Expr::Paren(value) => self.check_expr(&value.inner),
        }
    }

    fn check_path_expr(&mut self, value: &PathExpr) -> SemTy {
        let segments = &value.path.segments;
        if segments
            .first()
            .is_some_and(|segment| segment.name == "DotNet")
        {
            return SemTy::Error;
        }
        if segments.len() == 1 {
            let name = &segments[0].name;
            if name == "this" {
                return self.scopes.this_ty.clone().unwrap_or_else(|| {
                    self.error(
                        "LUM0314",
                        "'this' is not available in a static context",
                        value.span,
                    );
                    SemTy::Error
                });
            }
            if let Some(ty) = self.scopes.lookup(name) {
                return ty.clone();
            }
            if self.table.name_to_ty.contains_key(name) {
                return SemTy::Error;
            }
            if let Some(id) = self.class_id {
                let member = self.lookup_member(id, name, value.span);
                if !member.is_error() {
                    return member;
                }
                // A member whose declared type could not be resolved (for
                // example an untyped `const`) is not an undefined type.
                if self.class_member_exists(id, name) {
                    return SemTy::Error;
                }
            }
            if name
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_uppercase())
            {
                // Type names used as qualifiers (`File.Exists`) reach this
                // branch through `Expr::Member`; an undeclared one is `LUM0501`.
                self.report_undefined_qualifier(&segments[..1]);
                return SemTy::Error;
            }
            self.error(
                "LUM0305",
                format!("undefined identifier `{name}`"),
                value.span,
            );
            return SemTy::Error;
        }
        if segments.len() >= 2 {
            let member_name = &segments[segments.len() - 1].name;
            if segments.len() == 2 {
                let type_name = &segments[0].name;
                if let Some(local_ty) = self.scopes.lookup(type_name).cloned() {
                    self.expr_types.insert(segments[0].span, local_ty.clone());
                    return self.check_member_expr_ty(local_ty, member_name, value.span);
                }
            }
            let type_name = segments[..segments.len() - 1]
                .iter()
                .map(|segment| segment.name.as_str())
                .collect::<Vec<_>>()
                .join(".");
            let Some(ty) = self.table.name_to_ty.get(&type_name).cloned() else {
                self.report_undefined_qualifier(&segments[..segments.len() - 1]);
                return SemTy::Error;
            };
            let Some(id) = type_id_of(&ty) else {
                return SemTy::Error;
            };
            if let Some(info) = self.table.types.get(id.0 as usize) {
                if let Some(method) = info
                    .members
                    .methods
                    .values()
                    .flatten()
                    .find(|method| method_name_matches(method, member_name))
                    .cloned()
                {
                    self.resolved_method_refs.insert(
                        value.span,
                        MethodHandle {
                            flat_index: method.flat_index,
                        },
                    );
                    return method_signature(&method);
                }
            }
            return self.lookup_member(id, member_name, value.span);
        }
        SemTy::Error
    }

    /// Returns true when `id` declares a member named `name`, regardless of
    /// whether its declared type could be resolved.
    fn class_member_exists(&self, id: TypeId, name: &str) -> bool {
        let Some(info) = self.table.types.get(id.0 as usize) else {
            return false;
        };
        info.members.consts.contains_key(name)
            || info.members.fields.contains_key(name)
            || info.members.properties.contains_key(name)
            || info
                .members
                .methods
                .values()
                .flatten()
                .any(|method| method_name_matches(method, name))
    }

    fn lookup_member(&mut self, id: TypeId, name: &str, span: Span) -> SemTy {
        let Some(info) = self.table.types.get(id.0 as usize).cloned() else {
            return SemTy::Error;
        };
        if let Some(method) = info
            .members
            .methods
            .values()
            .flatten()
            .find(|method| method_name_matches(method, name))
            .cloned()
        {
            if !self.check_visible(&method.visibility, method.declaring_ty, name, span) {
                return SemTy::Error;
            }
            return method_signature(&method);
        }
        if let Some(field) = info.members.fields.get(name).cloned() {
            if !self.check_visible(&field.visibility, field.declaring_ty, name, span) {
                return SemTy::Error;
            }
            self.resolved_members.insert(
                span,
                MemberHandle {
                    kind: if field.is_static {
                        MemberKind::StaticField
                    } else {
                        MemberKind::InstanceField
                    },
                    global_field_idx: field.global_field_idx,
                },
            );
            return field.ty;
        }
        if let Some(constant) = info.members.consts.get(name).cloned() {
            if !self.check_visible(&constant.visibility, constant.declaring_ty, name, span) {
                return SemTy::Error;
            }
            if let Some(value) = constant.value.clone() {
                self.resolved_consts.insert(span, value);
            }
            return constant.ty.unwrap_or(SemTy::Error);
        }
        if let Some(property) = info.members.properties.get(name).cloned() {
            if !self.check_visible(&property.visibility, property.declaring_ty, name, span) {
                return SemTy::Error;
            }
            self.resolved_members.insert(
                span,
                MemberHandle {
                    kind: if property.is_static {
                        MemberKind::StaticProperty {
                            getter: property.getter_flat_index,
                            setter: property.setter_flat_index,
                        }
                    } else {
                        MemberKind::InstanceProperty {
                            getter: property.getter_flat_index,
                            setter: property.setter_flat_index,
                        }
                    },
                    global_field_idx: property.backing_field_idx.unwrap_or(0),
                },
            );
            return property.ty;
        }
        SemTy::Error
    }

    fn check_member(&mut self, obj: &Expr, name: &Ident, span: Span) -> SemTy {
        // A dotted prefix such as `IO.Dir` names a type, not a value instance.
        if let Some(id) = expr_as_ty_id(obj, self.table) {
            let ty = self
                .table
                .types
                .get(id.0 as usize)
                .map_or(SemTy::Class(id), |info| sem_ty_of_kind(info.kind, id));
            return self.check_member_expr_ty(ty, &name.name, span);
        }
        let obj_ty = self.check_expr(obj);
        self.check_member_expr_ty(obj_ty, &name.name, span)
    }

    /// Finds a method on a generic parameter through its `where` constraints.
    fn generic_constraint_method(&self, param_name: &str, name: &str) -> Option<(u32, SemTy)> {
        let class_id = self.class_id?;
        let info = self.table.types.get(class_id.0 as usize)?;
        for clause in &info.where_constraints {
            if clause.param.name != param_name {
                continue;
            }
            for constraint in &clause.constraints {
                let crate::SemWhereConstraint::Type(bound) = constraint else {
                    continue;
                };
                let iface_id = type_id_of(bound).or(match bound {
                    SemTy::GenericInstance(id, _) => Some(*id),
                    _ => None,
                })?;
                let iface = self.table.types.get(iface_id.0 as usize)?;
                for methods in iface.members.methods.values() {
                    for method in methods {
                        if method_name_matches(method, name) {
                            return Some((method.flat_index, method.ret.clone()));
                        }
                    }
                }
            }
        }
        None
    }

    fn check_member_expr_ty(&mut self, obj_ty: SemTy, name: &str, span: Span) -> SemTy {
        if obj_ty.is_error() {
            return SemTy::Error;
        }
        if name == "Length" && matches!(obj_ty, SemTy::Array(_)) {
            return SemTy::Int;
        }
        let obj_ty = if obj_ty == SemTy::String
            && matches!(self.table.name_to_ty.get("String"), Some(SemTy::Class(_)))
        {
            self.table
                .name_to_ty
                .get("String")
                .cloned()
                .unwrap_or(obj_ty)
        } else if name == "Length" && obj_ty == SemTy::String {
            return SemTy::Int;
        } else {
            obj_ty
        };
        // An unbound generic parameter resolves members through its `where`
        // constraints (e.g. `T: IComparable<T>`). Record the interface method
        // handle; lowering remaps it to the concrete instance's method.
        if let SemTy::GenericParam(param_name) = &obj_ty {
            if let Some(class_id) = self.class_id {
                if let Some(info) = self.table.types.get(class_id.0 as usize) {
                    for clause in &info.where_constraints {
                        if clause.param.name != *param_name {
                            continue;
                        }
                        for constraint in &clause.constraints {
                            let crate::SemWhereConstraint::Type(bound) = constraint else {
                                continue;
                            };
                            let iface_id = type_id_of(bound).or(match bound {
                                SemTy::GenericInstance(id, _) => Some(*id),
                                _ => None,
                            });
                            if let Some(iface_id) = iface_id {
                                if let Some(iface) = self.table.types.get(iface_id.0 as usize) {
                                    for methods in iface.members.methods.values() {
                                        for method in methods {
                                            if method_name_matches(method, name) {
                                                self.resolved_calls.insert(
                                                    span,
                                                    MethodHandle {
                                                        flat_index: method.flat_index,
                                                    },
                                                );
                                                return method_signature(method);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            return SemTy::Error;
        }
        // A concrete generic instance looks up members on its base type.
        let lookup_ty = match &obj_ty {
            SemTy::GenericInstance(id, _) => SemTy::Class(*id),
            _ => obj_ty.clone(),
        };
        let Some(id) = type_id_of(&lookup_ty) else {
            return SemTy::Error;
        };
        let info = self.table.types.get(id.0 as usize).cloned();
        let Some(info) = info else {
            return SemTy::Error;
        };
        if info.members.fields.contains_key(name) || info.members.properties.contains_key(name) {
            return self.lookup_member(id, name, span);
        }
        // Method used as a value (e.g. `C.StaticAdd`): record a method reference
        // instead of a member access. Dotted identifiers lower to Member chains.
        if let Some(method) = info
            .members
            .methods
            .values()
            .flatten()
            .find(|method| method_name_matches(method, name))
            .cloned()
        {
            self.resolved_method_refs.insert(
                span,
                MethodHandle {
                    flat_index: method.flat_index,
                },
            );
            return method_signature(&method);
        }
        for parent in info
            .extends_resolved
            .iter()
            .filter_map(|extend| type_id_of(&extend.ty))
        {
            let parent_ty = self.lookup_member(parent, name, span);
            if !parent_ty.is_error() {
                return parent_ty;
            }
        }
        self.error("LUM0303", format!("undefined member `{name}`"), span);
        SemTy::Error
    }

    fn check_binary(&mut self, value: &BinaryExpr) -> SemTy {
        let lhs = self.check_expr(&value.lhs);
        let rhs = self.check_expr(&value.rhs);
        if lhs.is_error() || rhs.is_error() {
            return match value.op {
                BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::Lt
                | BinaryOp::Gt
                | BinaryOp::Le
                | BinaryOp::Ge
                | BinaryOp::LogAnd
                | BinaryOp::LogOr => SemTy::Bool,
                BinaryOp::Range | BinaryOp::RangeInclusive => SemTy::Range,
                _ => SemTy::Error,
            };
        }
        match value.op {
            BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                if matches!(value.op, BinaryOp::Add) {
                    let lhs_str = lhs == SemTy::String;
                    let rhs_str = rhs == SemTy::String;
                    if lhs_str || rhs_str {
                        if is_implicitly_convertible(&lhs, &SemTy::String, self.table)
                            && is_implicitly_convertible(&rhs, &SemTy::String, self.table)
                        {
                            return SemTy::String;
                        }
                        self.error("LUM0304", "incompatible string operands", value.span);
                        return SemTy::Error;
                    }
                }
                if let Some(promoted) = numeric_promote(&lhs, &rhs) {
                    return promoted;
                }
                if let Some(kind) = binary_operator_kind(&value.op) {
                    if let Some((ret, handle)) = operator_return(self.table, &lhs, kind, 2) {
                        self.resolved_calls.insert(value.span, handle);
                        return ret;
                    }
                    if type_id_of(&lhs).is_some() || type_id_of(&rhs).is_some() {
                        return lhs;
                    }
                }
                self.error("LUM0304", "invalid arithmetic operands", value.span);
                SemTy::Error
            }
            BinaryOp::Eq
            | BinaryOp::Ne
            | BinaryOp::Lt
            | BinaryOp::Gt
            | BinaryOp::Le
            | BinaryOp::Ge => {
                if let Some(kind) = binary_operator_kind(&value.op) {
                    for operand in [&lhs, &rhs] {
                        if let Some((ret, handle)) =
                            operator_return(self.table, operand, kind.clone(), 2)
                        {
                            self.resolved_calls.insert(value.span, handle);
                            return ret;
                        }
                    }
                }
                if type_id_of(&lhs).is_some() || type_id_of(&rhs).is_some() {
                    return SemTy::Bool;
                }
                let comparable = numeric_promote(&lhs, &rhs).is_some()
                    || (lhs == SemTy::String && rhs == SemTy::String)
                    || (lhs == SemTy::Bool && rhs == SemTy::Bool)
                    || (lhs.is_reference_like() && rhs.is_reference_like())
                    || (lhs == SemTy::Null
                        && (rhs.is_reference_like() || matches!(rhs, SemTy::Nullable(_))))
                    || (rhs == SemTy::Null
                        && (lhs.is_reference_like() || matches!(lhs, SemTy::Nullable(_))));
                if !comparable {
                    self.error("LUM0304", "incompatible comparison operands", value.span);
                }
                SemTy::Bool
            }
            BinaryOp::BitAnd
            | BinaryOp::BitOr
            | BinaryOp::BitXor
            | BinaryOp::Shl
            | BinaryOp::Shr => {
                if matches!(lhs, SemTy::Int | SemTy::Long)
                    && matches!(rhs, SemTy::Int | SemTy::Long)
                {
                    return if lhs == SemTy::Long || rhs == SemTy::Long {
                        SemTy::Long
                    } else {
                        SemTy::Int
                    };
                }
                self.error("LUM0304", "bitwise operators require integers", value.span);
                SemTy::Error
            }
            BinaryOp::LogAnd | BinaryOp::LogOr => {
                if lhs != SemTy::Bool || rhs != SemTy::Bool {
                    self.error("LUM0304", "logical operators require bool", value.span);
                }
                SemTy::Bool
            }
            BinaryOp::NullCoalesce => match &lhs {
                SemTy::Nullable(inner) => {
                    if is_implicitly_convertible(&rhs, inner, self.table) {
                        (**inner).clone()
                    } else if is_implicitly_convertible(&rhs, &lhs, self.table) {
                        lhs.clone()
                    } else {
                        self.error("LUM0304", "incompatible '??' operands", value.span);
                        SemTy::Error
                    }
                }
                ty if ty.is_reference_like() => {
                    if is_implicitly_convertible(&rhs, ty, self.table) {
                        lhs.clone()
                    } else {
                        self.error("LUM0304", "incompatible '??' operands", value.span);
                        SemTy::Error
                    }
                }
                _ => {
                    self.error(
                        "LUM0304",
                        "'??' requires a nullable left operand",
                        value.span,
                    );
                    SemTy::Error
                }
            },
            BinaryOp::Range | BinaryOp::RangeInclusive => {
                if lhs == SemTy::Int && rhs == SemTy::Int {
                    SemTy::Range
                } else {
                    self.error("LUM0304", "range bounds must be integers", value.span);
                    SemTy::Error
                }
            }
        }
    }

    fn check_assign(&mut self, value: &AssignExpr) -> SemTy {
        let target = self.check_lvalue(&value.target);
        let source = self.check_expr(&value.value);
        match value.op {
            AssignOp::Assign => {
                if !is_assignable(&source, &target, self.table) {
                    self.error("LUM0304", "assignment type mismatch", value.span);
                }
            }
            AssignOp::NullCoalesceAssign => {
                if let SemTy::Nullable(inner) = &target {
                    if !is_implicitly_convertible(&source, inner, self.table) {
                        self.error("LUM0304", "assignment type mismatch", value.span);
                    }
                }
            }
            _ => {
                if !is_assignable(&source, &target, self.table) {
                    self.error("LUM0304", "compound assignment type mismatch", value.span);
                }
            }
        }
        target
    }

    fn check_lvalue(&mut self, expr: &Expr) -> SemTy {
        let ty = self.check_lvalue_inner(expr);
        self.expr_types.insert(expr.span(), ty.clone());
        ty
    }

    fn check_lvalue_inner(&mut self, expr: &Expr) -> SemTy {
        match expr {
            Expr::Path(value) if value.path.segments.len() == 1 => {
                let name = &value.path.segments[0].name;
                if let Some(ty) = self.scopes.lookup(name) {
                    return ty.clone();
                }
                self.error(
                    "LUM0305",
                    format!("undefined identifier `{name}`"),
                    value.span,
                );
                SemTy::Error
            }
            Expr::Path(value) if value.path.segments.len() == 2 => self.check_path_expr(value),
            Expr::Member(_) | Expr::Index(_) => self.check_expr(expr),
            _ => {
                self.error("LUM0315", "expression cannot be assigned to", expr.span());
                SemTy::Error
            }
        }
    }

    fn check_call(&mut self, value: &CallExpr) -> SemTy {
        let args: Vec<SemTy> = value.args.iter().map(|arg| self.check_expr(arg)).collect();
        match &*value.callee {
            Expr::Path(path) if path.path.segments.len() == 1 => {
                let name = &path.path.segments[0].name;
                let Some(ty) = self.scopes.lookup(name).cloned() else {
                    // Unqualified call within a class body may name one of its
                    // own methods (e.g. `Convert(content)` in md2html.lu).
                    if let Some(class_id) = self.class_id {
                        let result = self.call_method(class_id, name, &args, value.span);
                        if !result.is_error() {
                            // Instance methods need `this`; reject bare calls from
                            // static contexts before lowering emits a bogus LoadArg(0).
                            if let Some(handle) = self.resolved_calls.get(&value.span) {
                                let is_instance = self
                                    .table
                                    .types
                                    .iter()
                                    .flat_map(|ty| ty.members.methods.values().flatten())
                                    .find(|method| method.flat_index == handle.flat_index)
                                    .is_some_and(|method| !method.is_static);
                                if is_instance && self.scopes.this_ty.is_none() {
                                    self.resolved_calls.remove(&value.span);
                                    self.error(
                                        "LUM0302",
                                        format!("cannot call instance method `{name}` from a static context"),
                                        value.span,
                                    );
                                    return SemTy::Error;
                                }
                            }
                            return result;
                        }
                    }
                    self.error("LUM0302", format!("`{name}` is not callable"), value.span);
                    return SemTy::Error;
                };
                self.expr_types.insert(path.span, ty.clone());
                match ty {
                    SemTy::Function { params, ret } => {
                        if params.len() != args.len() {
                            self.error("LUM0311", "wrong number of arguments", value.span);
                        }
                        *ret
                    }
                    SemTy::Error => SemTy::Error,
                    _ => {
                        self.error("LUM0302", format!("`{name}` is not callable"), value.span);
                        SemTy::Error
                    }
                }
            }
            Expr::Path(path) if path.path.segments.len() >= 2 => {
                if path.path.segments[0].name == "DotNet" {
                    return clr_call_return_ty(&path.path.segments);
                }
                let method_name = &path.path.segments[path.path.segments.len() - 1].name;
                let type_name = path.path.segments[..path.path.segments.len() - 1]
                    .iter()
                    .map(|segment| segment.name.as_str())
                    .collect::<Vec<_>>()
                    .join(".");
                let Some(ty) = self.table.name_to_ty.get(&type_name).cloned() else {
                    self.report_undefined_qualifier(
                        &path.path.segments[..path.path.segments.len() - 1],
                    );
                    return SemTy::Error;
                };
                let Some(id) = type_id_of(&ty) else {
                    return SemTy::Error;
                };
                self.call_method(id, method_name, &args, value.span)
            }
            Expr::Member(member) => {
                if let Some(id) = expr_as_ty_id(&member.obj, self.table) {
                    return self.call_method(id, &member.name.name, &args, value.span);
                }
                let obj_ty = self.check_expr(&member.obj);
                if obj_ty.is_error() {
                    return SemTy::Error;
                }
                // Generic parameter method call via `where` constraint.
                if let SemTy::GenericParam(param_name) = &obj_ty {
                    if let Some((flat_index, ret)) =
                        self.generic_constraint_method(param_name, &member.name.name)
                    {
                        self.resolved_calls
                            .insert(value.span, MethodHandle { flat_index });
                        return ret;
                    }
                    return SemTy::Error;
                }
                if obj_ty == SemTy::String && member.name.name == "Length" {
                    return SemTy::Int;
                }
                if let SemTy::Array(_) = obj_ty {
                    if member.name.name == "Length" {
                        return SemTy::Int;
                    }
                }
                // Primitive types resolve to injected wrapper TypeInfos so their
                // registered virtual methods (e.g. CompareTo) can dispatch.
                let obj_ty = primitive_wrapper_ty(&obj_ty, self.table).unwrap_or(obj_ty);
                // A concrete generic instance dispatches methods on its base type;
                // lowering remaps the handle to the monomorphized method.
                let method_type_id = type_id_of(&obj_ty).or(match &obj_ty {
                    SemTy::GenericInstance(id, _) => Some(*id),
                    _ => None,
                });
                if let Some(id) = method_type_id {
                    self.call_method(id, &member.name.name, &args, value.span)
                } else if obj_ty == SemTy::Object {
                    // Methods on System.Object (e.g. GetType) are callable on any
                    // Object-typed value.
                    if let Some(SemTy::Class(object_id)) =
                        self.table.name_to_ty.get("Object").cloned()
                    {
                        self.call_method(object_id, &member.name.name, &args, value.span)
                    } else {
                        SemTy::Error
                    }
                } else {
                    SemTy::Error
                }
            }
            other => {
                let ty = self.check_expr(other);
                match ty {
                    SemTy::Function { params, ret } => {
                        if params.len() != args.len() {
                            self.error("LUM0311", "wrong number of arguments", value.span);
                        }
                        *ret
                    }
                    SemTy::Error => SemTy::Error,
                    _ => {
                        self.error("LUM0302", "callee is not callable", value.span);
                        SemTy::Error
                    }
                }
            }
        }
    }

    fn call_method(&mut self, id: TypeId, name: &str, arg_tys: &[SemTy], span: Span) -> SemTy {
        let mut candidates = collect_methods_by_name(self.table, id, name);
        // `GetType` lives on System.Object and is inherited by all reference types.
        if candidates.is_empty() && name == "GetType" {
            if let Some(SemTy::Class(object_id)) = self.table.name_to_ty.get("Object").cloned() {
                candidates = collect_methods_by_name(self.table, object_id, name);
            }
        }
        if candidates.is_empty() {
            self.error("LUM0302", format!("method `{name}` is not defined"), span);
            return SemTy::Error;
        }
        let resolution = resolve_overload(&candidates, arg_tys, self.class_id, self.table, span);
        match resolution.selected {
            Some(index) => {
                self.resolved_calls.insert(
                    span,
                    MethodHandle {
                        flat_index: candidates[index].flat_index,
                    },
                );
                candidates[index].ret.clone()
            }
            None => {
                if let Some(diagnostic) = resolution.error {
                    self.diags.push(diagnostic);
                }
                candidates[0].ret.clone()
            }
        }
    }

    fn check_new(&mut self, value: &NewExpr) -> SemTy {
        let ty = self.resolve_ty(&value.ty);
        let arg_tys: Vec<SemTy> = value.args.iter().map(|arg| self.check_expr(arg)).collect();
        if ty.is_error() {
            return SemTy::Error;
        }
        let ctor_type_id = type_id_of(&ty).or(match &ty {
            SemTy::GenericInstance(id, _) => Some(*id),
            _ => None,
        });
        if let Some(id) = ctor_type_id {
            let constructors = collect_methods_by_name(self.table, id, "Constructor");
            if constructors.is_empty() {
                if !arg_tys.is_empty() {
                    self.error("LUM0311", "no matching constructor", value.span);
                }
            } else {
                let resolution = resolve_overload(
                    &constructors,
                    &arg_tys,
                    self.class_id,
                    self.table,
                    value.span,
                );
                match resolution.selected {
                    Some(index) => {
                        self.resolved_calls.insert(
                            value.span,
                            MethodHandle {
                                flat_index: constructors[index].flat_index,
                            },
                        );
                    }
                    None => {
                        if let Some(diagnostic) = resolution.error {
                            self.diags.push(diagnostic);
                        }
                    }
                }
            }
        }
        ty
    }

    fn check_lambda(&mut self, value: &LambdaExpr) -> SemTy {
        let mut params = Vec::new();
        for param in &value.params {
            params.push(self.resolve_ty(&param.ty));
        }
        let ret = value
            .return_type
            .as_ref()
            .map(|ty| self.resolve_ty(ty))
            .unwrap_or(SemTy::Void);
        let mut inner = FnCtx {
            table: self.table,
            scopes: ScopeStack::new(ret.clone(), None),
            diags: self.diags,
            class_id: self.class_id,
            resolved_calls: self.resolved_calls,
            resolved_members: self.resolved_members,
            resolved_consts: self.resolved_consts,
            expr_types: self.expr_types,
            resolved_method_refs: self.resolved_method_refs,
            ns: self.ns.clone(),
            generics: self.generics.clone(),
        };
        inner.scopes.push();
        for (param, ty) in value.params.iter().zip(params.iter()) {
            inner.scopes.insert(param.name.name.clone(), ty.clone());
        }
        inner.check_block(&value.body);
        inner.scopes.pop();
        SemTy::Function {
            params,
            ret: Box::new(ret),
        }
    }
}

fn check_int_literal(value: &IntLit, ctx: &mut FnCtx<'_>) -> SemTy {
    if matches!(value.suffix, Some(NumericSuffix::Long)) {
        return SemTy::Long;
    }
    let cleaned = value.raw.replace('_', "");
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
    let parsed = i64::from_str_radix(digits, radix).ok();
    match parsed {
        Some(number) if number > i32::MAX as i64 || number < i32::MIN as i64 => SemTy::Long,
        Some(_) => SemTy::Int,
        None => {
            ctx.error("LUM0301", "integer literal cannot be parsed", value.span);
            SemTy::Error
        }
    }
}

fn type_id_of(ty: &SemTy) -> Option<TypeId> {
    match ty {
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => Some(*id),
        _ => None,
    }
}

/// Flattens a path-like expression (`A.B.C`) into a type id when it names a type.
///
/// The parser represents `A.B.C` as nested `Member(Path(A), B)` then `Member(_, C)`,
/// so both `Path` and `Member` nodes are accepted.
fn expr_as_ty_id(expr: &Expr, table: &SymbolTable) -> Option<TypeId> {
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
            _ => return None,
        }
    }
    segments.reverse();
    if segments.is_empty() {
        return None;
    }
    let full = segments.join(".");
    if let Some(ty) = table.name_to_ty.get(&full) {
        return type_id_of(ty);
    }
    let short = segments.last()?;
    type_id_of(table.name_to_ty.get(short)?)
}

/// Maps a primitive semantic type to its injected wrapper class so virtual
/// methods such as `CompareTo` can be resolved on literal receivers.
fn primitive_wrapper_ty(ty: &SemTy, table: &SymbolTable) -> Option<SemTy> {
    let key = match ty {
        SemTy::Int => "System.Int32",
        SemTy::Long => "System.Int64",
        SemTy::Float => "System.Float32",
        SemTy::Double => "System.Float64",
        SemTy::Bool => "System.Boolean",
        SemTy::Char => "System.Char",
        SemTy::String => "String",
        _ => return None,
    };
    table.name_to_ty.get(key).cloned()
}

/// Returns the element/value type produced by indexing an injected collection.
fn collection_index_ty(table: &crate::table::SymbolTable, ty: &SemTy) -> Option<SemTy> {
    // A generic parameter may be instantiated to a collection; defer the
    // element type until monomorphization instead of rejecting the index.
    if matches!(ty, SemTy::GenericParam(_) | SemTy::GenericInstance(_, _)) {
        return Some(SemTy::Object);
    }
    let id = type_id_of(ty)?;
    let info = table.types.get(id.0 as usize)?;
    match info.full_name.as_str() {
        "Lumina.Generic.List"
        | "Lumina.Generic.Map"
        | "Lumina.Generic.Set"
        | "Lumina.Generic.Queue"
        | "Lumina.Generic.Stack" => Some(SemTy::Object),
        _ => None,
    }
}

fn method_name_matches(method: &MethodInfo, name: &str) -> bool {
    match &method.name {
        MethodName::Named(ident) => ident.name == name,
        other => format!("{other:?}") == name,
    }
}

fn method_signature(method: &MethodInfo) -> SemTy {
    SemTy::Function {
        params: method.params.iter().map(|(_, ty)| ty.clone()).collect(),
        ret: Box::new(method.ret.clone()),
    }
}

fn binary_operator_kind(op: &BinaryOp) -> Option<OperatorKind> {
    Some(match op {
        BinaryOp::Add => OperatorKind::Plus,
        BinaryOp::Sub => OperatorKind::Minus,
        BinaryOp::Mul => OperatorKind::Star,
        BinaryOp::Div => OperatorKind::Slash,
        BinaryOp::Rem => OperatorKind::Percent,
        BinaryOp::Eq => OperatorKind::EqEq,
        BinaryOp::Ne => OperatorKind::NotEq,
        BinaryOp::Lt => OperatorKind::Lt,
        BinaryOp::Gt => OperatorKind::Gt,
        BinaryOp::Le => OperatorKind::Le,
        BinaryOp::Ge => OperatorKind::Ge,
        _ => return None,
    })
}

fn operator_return(
    table: &SymbolTable,
    ty: &SemTy,
    kind: OperatorKind,
    arity: usize,
) -> Option<(SemTy, MethodHandle)> {
    let id = type_id_of(ty)?;
    let methods = collect_class_methods(table, id);
    methods
        .into_iter()
        .find(|method| {
            matches!(&method.name, MethodName::Operator(actual) if format!("{actual:?}") == format!("{kind:?}"))
                && method.params.len() == arity
        })
        .map(|method| {
            (
                method.ret.clone(),
                MethodHandle {
                    flat_index: method.flat_index,
                },
            )
        })
}

fn is_assignable(src: &SemTy, dst: &SemTy, table: &SymbolTable) -> bool {
    if is_implicitly_convertible(src, dst, table) {
        return true;
    }
    type_id_of(dst).is_some() && src.is_value_like()
}

fn is_cast_related(src: &SemTy, dst: &SemTy, table: &SymbolTable) -> bool {
    if src.is_error() || dst.is_error() {
        return true;
    }
    if src == dst || src == &SemTy::Object || dst == &SemTy::Object {
        return true;
    }
    if numeric_promote(src, dst).is_some() || numeric_promote(dst, src).is_some() {
        return true;
    }
    if let (Some(src_id), Some(dst_id)) = (type_id_of(src), type_id_of(dst)) {
        if is_ancestor_or_self(table, dst_id, src_id) == Some(true) {
            return true;
        }
        if is_ancestor_or_self(table, src_id, dst_id) == Some(true) {
            return true;
        }
    }
    false
}

fn is_exception(ty: &SemTy, table: &SymbolTable) -> Option<bool> {
    let id = type_id_of(ty)?;
    let mut stack = vec![id];
    let mut visited = HashSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let info = table.types.get(id.0 as usize)?;
        if info.full_name == "Exception" {
            return Some(true);
        }
        for extend in &info.extends_resolved {
            if extend.ty.is_error() {
                return None;
            }
            if let Some(parent) = type_id_of(&extend.ty) {
                stack.push(parent);
            }
        }
    }
    Some(false)
}

/// Returns the known return type of a `DotNet.` call (CLR-7).
///
/// v0.1 maps a small allow-list of `System.Console` members; everything else
/// is treated as unsupported (`SemTy::Error`), which the lowering layer turns
/// into `LUM0711` when the result is used as a value.
fn clr_call_return_ty(segments: &[Ident]) -> SemTy {
    let names: Vec<&str> = segments[1..]
        .iter()
        .map(|segment| segment.name.as_str())
        .collect();
    match names.as_slice() {
        ["System", "Console", "ReadLine"] => SemTy::String,
        ["System", "Math", "Sqrt"] => SemTy::Double,
        _ => SemTy::Error,
    }
}

/// Extracts placeholder arguments from an English diagnostic message so the
/// i18n template can reproduce the same values in another language.
fn extract_message_args(message: &str) -> std::collections::HashMap<String, String> {
    let mut args = std::collections::HashMap::new();
    // Matches `expected X, found Y` anywhere, including prefixes such as
    // `type mismatch: expected int, found string`.
    if let Some(index) = message.find("expected ") {
        let rest = &message[index + "expected ".len()..];
        if let Some((expected, tail)) = rest.split_once(", found ") {
            args.insert("expected".to_owned(), clean_arg(expected));
            args.insert("got".to_owned(), clean_arg(tail));
        }
    }
    if let Some(start) = message.find('`') {
        if let Some(end) = message[start + 1..].find('`') {
            args.insert(
                "name".to_owned(),
                message[start + 1..start + 1 + end].to_owned(),
            );
        }
    }
    args
}

/// Trims surrounding quotes/backticks and trailing punctuation from an arg.
fn clean_arg(text: &str) -> String {
    text.trim()
        .trim_matches(['`', '\'', '"'])
        .trim_end_matches(['.', ';', ','])
        .to_owned()
}
