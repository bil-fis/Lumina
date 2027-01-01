use lumina_ast::{Ident, TypeRef, TypeRefKind};
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::table::{SymbolTable, TypeKind};
use crate::ty::{SemTy, TypeId};

/// Context used while resolving a type reference.
#[derive(Debug, Clone, Copy)]
pub struct ResolveCtx<'a> {
    /// Namespace containing the reference.
    pub current_ns: &'a [Ident],
    /// Generic parameters visible at the reference site.
    pub current_generics: &'a [Ident],
}

/// Resolves an AST type reference into a semantic type.
///
/// Resolution failures produce `SemTy::Error` and a warning diagnostic.
pub fn resolve_type_ref(
    ty: &TypeRef,
    ctx: &ResolveCtx,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) -> SemTy {
    match &ty.kind {
        TypeRefKind::Void => SemTy::Void,
        TypeRefKind::Named { path, generic_args } => {
            resolve_named(path, generic_args, ty.span, ctx, table, diags)
        }
        TypeRefKind::Nullable(inner) => {
            SemTy::Nullable(Box::new(resolve_type_ref(inner, ctx, table, diags)))
        }
        TypeRefKind::Function {
            params,
            return_type,
        } => SemTy::Function {
            params: params
                .iter()
                .map(|param| resolve_type_ref(param, ctx, table, diags))
                .collect(),
            ret: Box::new(resolve_type_ref(return_type, ctx, table, diags)),
        },
        TypeRefKind::Tuple(items) => SemTy::Tuple(
            items
                .iter()
                .map(|item| resolve_type_ref(item, ctx, table, diags))
                .collect(),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_named(
    path: &[Ident],
    generic_args: &[TypeRef],
    span: Span,
    ctx: &ResolveCtx,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) -> SemTy {
    if path.first().is_some_and(|segment| segment.name == "DotNet") {
        // CLR type references are lowered to `Op::CallClr`; they are resolved
        // by the host runtime, not by Lumina's symbol table.
        return SemTy::Error;
    }
    let Some(name) = path.last() else {
        warning(diags, "LUM0501", "undefined type", span);
        return SemTy::Error;
    };
    let name = &name.name;

    if ctx.current_generics.iter().any(|param| param.name == *name) {
        return SemTy::GenericParam(name.to_owned());
    }

    if let Some(builtin) = SymbolTable::builtin(name) {
        return resolve_builtin(name, builtin, generic_args, span, ctx, table, diags);
    }

    let full_name = if path.len() == 1 {
        find_relative_name(name, ctx.current_ns, table)
    } else {
        let absolute = path
            .iter()
            .map(|part| part.name.as_str())
            .collect::<Vec<_>>()
            .join(".");
        table.user_type_id(&absolute).map(|id| (id, absolute))
    };

    if let Some((id, full_name)) = full_name {
        let _ = full_name;
        let is_injected_collection = table
            .types
            .get(id.0 as usize)
            .is_some_and(|info| info.full_name.starts_with("Lumina.Generic."));
        if !generic_args.is_empty() && !is_injected_collection {
            let args = generic_args
                .iter()
                .map(|arg| resolve_type_ref(arg, ctx, table, diags))
                .collect();
            return SemTy::GenericInstance(id, args);
        }
        return sem_ty_of(id, table);
    }

    warning(diags, "LUM0501", format!("undefined type `{name}`"), span);
    SemTy::Error
}

fn resolve_builtin(
    name: &str,
    builtin: SemTy,
    generic_args: &[TypeRef],
    span: Span,
    ctx: &ResolveCtx,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) -> SemTy {
    if name == "Array" || name == "array" {
        let element = generic_args
            .first()
            .map(|arg| resolve_type_ref(arg, ctx, table, diags))
            .unwrap_or(SemTy::Error);
        return SemTy::Array(Box::new(element));
    }

    if !generic_args.is_empty() {
        warning(
            diags,
            "LUM0502",
            format!("primitive type `{name}` cannot have generic arguments"),
            span,
        );
    }
    builtin
}

fn find_relative_name(
    name: &str,
    current_ns: &[Ident],
    table: &SymbolTable,
) -> Option<(TypeId, String)> {
    for depth in (0..=current_ns.len()).rev() {
        let prefix = current_ns[..depth]
            .iter()
            .map(|part| part.name.as_str())
            .collect::<Vec<_>>()
            .join(".");
        let full_name = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}.{name}")
        };
        if let Some(id) = table.user_type_id(&full_name) {
            return Some((id, full_name));
        }
    }
    None
}

fn sem_ty_of(id: TypeId, table: &SymbolTable) -> SemTy {
    match table
        .types
        .get(id.0 as usize)
        .map(|info| info.kind)
        .unwrap_or(TypeKind::Class)
    {
        TypeKind::Class => SemTy::Class(id),
        TypeKind::Struct => SemTy::Struct(id),
        TypeKind::Enum => SemTy::Enum(id),
        TypeKind::Interface => SemTy::Interface(id),
    }
}

fn warning(
    diags: &mut Vec<Diagnostic>,
    code: &'static str,
    message: impl Into<String>,
    span: Span,
) {
    let message = message.into();
    diags.push(Diagnostic {
        code,
        severity: Severity::Warning,
        message: message.clone(),
        message_key: Some(format!("{code}.message")),
        message_args: Default::default(),
        span,
        labels: vec![Label { span, message, message_key: Some(format!("{code}.message")), message_args: Default::default() }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    });
}
