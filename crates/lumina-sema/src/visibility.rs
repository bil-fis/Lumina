use lumina_ast::Visibility;
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::inheritance::is_ancestor_or_self;
use crate::table::SymbolTable;
use crate::ty::TypeId;

/// Returns whether a member with `visibility` is accessible from `current_ty`.
pub fn is_member_visible(
    visibility: &Visibility,
    declaring_ty: TypeId,
    current_ty: Option<TypeId>,
    table: &SymbolTable,
) -> bool {
    match visibility {
        Visibility::Public | Visibility::Inherit => true,
        Visibility::Private => current_ty == Some(declaring_ty),
        Visibility::Protected => {
            let Some(current) = current_ty else {
                return false;
            };
            is_ancestor_or_self(table, declaring_ty, current).unwrap_or(true)
        }
    }
}

/// Appends an `LUM0530` diagnostic for an inaccessible member.
pub fn report_inaccessible(
    diags: &mut Vec<Diagnostic>,
    span: Span,
    member_name: &str,
    visibility: &Visibility,
) {
    let message = format!(
        "`{member_name}` is {} and cannot be accessed from here",
        visibility_name(visibility)
    );
    diags.push(Diagnostic {
        code: "LUM0530",
        severity: Severity::Error,
        message: message.clone(),
        message_key: Some("LUM0530.message".into()),
        message_args: Default::default(),
        span,
        labels: vec![Label { span, message, message_key: None, message_args: Default::default() }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    });
}

fn visibility_name(visibility: &Visibility) -> &'static str {
    match visibility {
        Visibility::Inherit => "inherited",
        Visibility::Public => "public",
        Visibility::Private => "private",
        Visibility::Protected => "protected",
    }
}
