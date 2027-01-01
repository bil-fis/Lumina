use std::collections::HashSet;

use lumina_ast::MethodName;
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::convert::{is_implicitly_convertible, numeric_promote};
use crate::table::{MethodInfo, SymbolTable};
use crate::ty::{SemTy, TypeId};
use crate::visibility::is_member_visible;

/// Result of overload resolution.
pub struct OverloadResolution {
    /// Index of the selected method within the supplied candidate slice.
    pub selected: Option<usize>,
    /// Diagnostic produced when resolution fails.
    pub error: Option<Diagnostic>,
}

/// Resolves a method call among same-named candidates.
pub fn resolve_overload(
    candidates: &[&MethodInfo],
    arg_tys: &[SemTy],
    current_ty: Option<TypeId>,
    table: &SymbolTable,
    call_span: Span,
) -> OverloadResolution {
    let arity_matches: Vec<(usize, &MethodInfo)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, method)| method.params.len() == arg_tys.len())
        .map(|(index, method)| (index, *method))
        .collect();
    if arity_matches.is_empty() {
        return OverloadResolution {
            selected: None,
            error: Some(error(
                "LUM0311",
                format!("no overload accepts {} argument(s)", arg_tys.len()),
                call_span,
                Vec::new(),
            )),
        };
    }

    let visible: Vec<(usize, &MethodInfo)> = arity_matches
        .into_iter()
        .filter(|(_, method)| {
            is_member_visible(&method.visibility, method.declaring_ty, current_ty, table)
        })
        .collect();
    if visible.is_empty() {
        return OverloadResolution {
            selected: None,
            error: Some(error(
                "LUM0530",
                "no accessible overload for this call",
                call_span,
                Vec::new(),
            )),
        };
    }

    let mut scored: Vec<(usize, &MethodInfo, u16, bool)> = Vec::new();
    for (index, method) in visible {
        let mut total = 0u16;
        let mut undecidable = false;
        let mut compatible = true;
        for (arg, (_, expected)) in arg_tys.iter().zip(method.params.iter()) {
            match conversion_cost(arg, expected, table) {
                Some(cost) => total += u16::from(cost),
                None if arg.is_error() || expected.is_error() => undecidable = true,
                None => {
                    compatible = false;
                    break;
                }
            }
        }
        if compatible {
            scored.push((index, method, total, undecidable));
        }
    }

    if scored.is_empty() {
        return OverloadResolution {
            selected: None,
            error: Some(error(
                "LUM0304",
                "no overload matches the argument types",
                call_span,
                Vec::new(),
            )),
        };
    }

    if scored.iter().all(|(_, _, _, undecidable)| *undecidable) {
        return OverloadResolution {
            selected: Some(scored[0].0),
            error: None,
        };
    }

    let decidable: Vec<&(usize, &MethodInfo, u16, bool)> = scored
        .iter()
        .filter(|(_, _, _, undecidable)| !undecidable)
        .collect();
    let best_cost = decidable
        .iter()
        .map(|(_, _, cost, _)| *cost)
        .min()
        .unwrap_or(u16::MAX);
    let mut best: Vec<(usize, &MethodInfo)> = decidable
        .into_iter()
        .filter(|(_, _, cost, _)| *cost == best_cost)
        .map(|(index, method, _, _)| (*index, *method))
        .collect();
    if best.len() > 1 {
        let notes = best
            .iter()
            .enumerate()
            .map(|(position, (_, method))| {
                format!(
                    "candidate {}: {}",
                    position + 1,
                    display_method(method, table)
                )
            })
            .chain(std::iter::once(
                "use an explicit cast to disambiguate".to_owned(),
            ))
            .collect();
        let name = best
            .first()
            .map(|(_, method)| method_name(&method.name))
            .unwrap_or_else(|| "method".to_owned());
        return OverloadResolution {
            selected: None,
            error: Some(error(
                "LUM0316",
                format!("ambiguous method call to `{name}`"),
                call_span,
                notes,
            )),
        };
    }

    if let Some((index, _)) = best.pop() {
        OverloadResolution {
            selected: Some(index),
            error: None,
        }
    } else {
        OverloadResolution {
            selected: Some(scored[0].0),
            error: None,
        }
    }
}

/// Returns the conversion cost of one argument, or `None` when unavailable.
pub fn conversion_cost(src: &SemTy, dst: &SemTy, table: &SymbolTable) -> Option<u8> {
    if src.is_error() || dst.is_error() {
        return None;
    }
    if src == dst {
        return Some(0);
    }
    if numeric_promote(src, dst).as_ref() == Some(dst) {
        return Some(1);
    }
    // Unboxing from the erased `Object` type costs more than a reference
    // conversion so exact overloads stay preferred (e.g. WriteLine(string)).
    if matches!(src, SemTy::Object) && crate::convert::is_unbox_target(dst) {
        return Some(3);
    }
    // ToString sugar costs more than a reference conversion so WriteLine(Object)
    // is preferred over WriteLine(string) for non-string primitives.
    if *dst == SemTy::String && crate::convert::is_to_string_source(src) {
        return Some(3);
    }
    if is_implicitly_convertible(src, dst, table) {
        return Some(2);
    }
    None
}

/// Collects same-named methods along the inheritance chain, stopping on unresolved bases.
pub(crate) fn collect_methods_by_name<'a>(
    table: &'a SymbolTable,
    start: TypeId,
    name: &str,
) -> Vec<&'a MethodInfo> {
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    let mut stack = vec![start];
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Some(info) = table.types.get(id.0 as usize) else {
            continue;
        };
        for method in info
            .members
            .methods
            .values()
            .flatten()
            .filter(|method| method_name_matches(&method.name, name))
        {
            let params: Vec<SemTy> = method.params.iter().map(|(_, ty)| ty.clone()).collect();
            let duplicate = result.iter().any(|existing: &&MethodInfo| {
                existing.ret == method.ret
                    && existing
                        .params
                        .iter()
                        .map(|(_, ty)| ty.clone())
                        .collect::<Vec<_>>()
                        == params
            });
            if !duplicate {
                result.push(method);
            }
        }
        for extend in &info.extends_resolved {
            if extend.ty.is_error() {
                continue;
            }
            match extend.ty {
                SemTy::Class(parent)
                | SemTy::Struct(parent)
                | SemTy::Enum(parent)
                | SemTy::Interface(parent) => stack.push(parent),
                _ => {}
            }
        }
    }
    result
}

fn method_name_matches(name: &MethodName, expected: &str) -> bool {
    match name {
        MethodName::Named(ident) => ident.name == expected,
        other => format!("{other:?}") == expected,
    }
}

fn method_name(name: &MethodName) -> String {
    match name {
        MethodName::Named(ident) => ident.name.clone(),
        other => format!("{other:?}"),
    }
}

fn display_method(method: &MethodInfo, table: &SymbolTable) -> String {
    let params = method
        .params
        .iter()
        .map(|(_, ty)| ty.display(table))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "{}({}) -> {}",
        method_name(&method.name),
        params,
        method.ret.display(table)
    )
}

fn error(
    code: &'static str,
    message: impl Into<String>,
    span: Span,
    notes: Vec<String>,
) -> Diagnostic {
    let message = message.into();
    Diagnostic {
        code,
        severity: Severity::Error,
        message: message.clone(),
        message_key: Some(format!("{code}.message")),
        message_args: Default::default(),
        span,
        labels: vec![Label { span, message, message_key: Some(format!("{code}.message")), message_args: Default::default() }],
        notes,
        suggestions: Vec::new(),
    }
}
