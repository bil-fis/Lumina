use lumina_ast::TypeRef;
use lumina_diag::{Diagnostic, Label, Severity, Span};
use lumina_lir::ValueType;
use lumina_sema::{resolve_type_ref, ResolveCtx, SemTy, SymbolTable};

/// Maps a semantic type to a LIR value type.
///
/// Types without a direct runtime representation produce `LUM0701`.
pub fn sem_ty_to_value_type(ty: &SemTy, span: Span) -> Result<ValueType, Diagnostic> {
    let mapped = match ty {
        SemTy::Bool => ValueType::Bool,
        SemTy::Int => ValueType::Int,
        SemTy::Long => ValueType::Long,
        SemTy::Float => ValueType::Float,
        SemTy::Double => ValueType::Double,
        SemTy::Char => ValueType::Char,
        SemTy::String => ValueType::String,
        // A range value is represented as a 3-element array at runtime.
        SemTy::Range => ValueType::Object,
        // Until monomorphization, an instantiated generic type maps to its
        // base type so `new Box<int>(..)` can construct the generic class.
        SemTy::GenericInstance(id, _) => ValueType::Type(id.0),
        SemTy::GenericParam(_) => ValueType::Object,
        SemTy::Object => ValueType::Object,
        SemTy::Nullable(inner) => return sem_ty_to_value_type(inner, span),
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => {
            ValueType::Type(id.0)
        }
        SemTy::Array(_) | SemTy::Function { .. } | SemTy::Tuple(_) => ValueType::Object,
        SemTy::Void | SemTy::Null | SemTy::Error => {
            return Err(mapping_error(span, ty));
        }
    };
    Ok(mapped)
}

/// Resolves an AST type reference and maps it to a LIR value type.
///
/// Resolution warnings are suppressed here because semantic analysis already reports them.
pub fn type_ref_to_value_type(
    ty: &TypeRef,
    ctx: &ResolveCtx,
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) -> ValueType {
    let mut ignored = Vec::new();
    let sem = resolve_type_ref(ty, ctx, table, &mut ignored);
    if sem.is_error() {
        return ValueType::Object;
    }
    match sem_ty_to_value_type(&sem, ty.span) {
        Ok(value) => value,
        Err(diagnostic) => {
            diags.push(diagnostic);
            ValueType::Object
        }
    }
}

fn mapping_error(span: Span, ty: &SemTy) -> Diagnostic {
    let message = format!("cannot map semantic type to LIR value type: {ty:?}");
    Diagnostic {
        code: "LUM0701",
        severity: Severity::Error,
        message: message.clone(),
        message_key: None,
        message_args: Default::default(),
        span,
        labels: vec![Label { span, message, message_key: None, message_args: Default::default() }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    }
}
