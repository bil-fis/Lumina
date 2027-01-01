use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::table::{SemWhereConstraint, SymbolTable};
use crate::ty::SemTy;

/// Checks that generic type constraints are interfaces (or `object`).
pub fn check_generic_constraints(table: &SymbolTable, diags: &mut Vec<Diagnostic>) {
    for info in &table.types {
        for clause in &info.where_constraints {
            for constraint in &clause.constraints {
                let SemWhereConstraint::Type(ty) = constraint else {
                    continue;
                };
                if is_invalid_constraint(ty) {
                    error(
                        diags,
                        "LUM0521",
                        "generic type constraint must be an interface or object",
                        clause.span,
                    );
                }
            }
        }
    }
}

fn is_invalid_constraint(ty: &SemTy) -> bool {
    match ty {
        SemTy::Error
        | SemTy::Object
        | SemTy::Interface(_)
        | SemTy::GenericParam(_)
        | SemTy::GenericInstance(_, _) => false,
        SemTy::Class(_)
        | SemTy::Struct(_)
        | SemTy::Enum(_)
        | SemTy::Void
        | SemTy::Bool
        | SemTy::Int
        | SemTy::Long
        | SemTy::Float
        | SemTy::Double
        | SemTy::Char
        | SemTy::String
        | SemTy::Nullable(_)
        | SemTy::Array(_)
        | SemTy::Function { .. }
        | SemTy::Tuple(_)
        | SemTy::Null
        | SemTy::Range => true,
    }
}

fn error(diags: &mut Vec<Diagnostic>, code: &'static str, message: &str, span: Span) {
    diags.push(Diagnostic {
        code,
        severity: Severity::Error,
        message: message.to_owned(),
        message_key: Some(format!("{code}.message")),
        message_args: Default::default(),
        span,
        labels: vec![Label {
            span,
            message: message.to_owned(),
            message_key: Some(format!("{code}.message")),
            message_args: Default::default(),
        }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    });
}
