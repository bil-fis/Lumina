use std::collections::HashSet;

use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::table::{SymbolTable, TypeKind};
use crate::ty::{SemTy, TypeId};

/// Detects inheritance cycles and reports one `LUM0510` per cycle.
pub fn check_inheritance_cycles(table: &SymbolTable, diags: &mut Vec<Diagnostic>) {
    let mut cycles: HashSet<Vec<TypeId>> = HashSet::new();
    for index in 0..table.types.len() {
        let mut stack = Vec::new();
        let mut visited = HashSet::new();
        dfs(
            TypeId(index as u32),
            table,
            &mut stack,
            &mut visited,
            &mut cycles,
        );
    }

    let mut cycles: Vec<Vec<TypeId>> = cycles.into_iter().collect();
    cycles.sort_by_key(|cycle| {
        cycle
            .iter()
            .copied()
            .min_by_key(|id| id.0)
            .unwrap_or(TypeId(u32::MAX))
            .0
    });
    for cycle in cycles {
        let Some(min_id) = cycle.iter().copied().min_by_key(|id| id.0) else {
            continue;
        };
        let span = cycle_span(table, min_id, &cycle);
        let names = cycle
            .iter()
            .filter_map(|id| table.types.get(id.0 as usize))
            .map(|info| info.name.name.as_str())
            .collect::<Vec<_>>()
            .join(" -> ");
        error(
            diags,
            "LUM0510",
            format!("inheritance cycle: {names}"),
            span,
        );
    }
}

fn dfs(
    id: TypeId,
    table: &SymbolTable,
    stack: &mut Vec<TypeId>,
    visited: &mut HashSet<TypeId>,
    cycles: &mut HashSet<Vec<TypeId>>,
) {
    if let Some(position) = stack.iter().position(|current| *current == id) {
        let cycle = &stack[position..];
        let Some(min_id) = cycle.iter().copied().min_by_key(|id| id.0) else {
            return;
        };
        let min_position = cycle
            .iter()
            .position(|current| *current == min_id)
            .unwrap_or(0);
        let mut normalized = cycle[min_position..].to_vec();
        normalized.extend_from_slice(&cycle[..min_position]);
        cycles.insert(normalized);
        return;
    }
    if !visited.insert(id) {
        return;
    }

    stack.push(id);
    for target in direct_targets(table, id) {
        dfs(target, table, stack, visited, cycles);
    }
    stack.pop();
}

fn direct_targets(table: &SymbolTable, id: TypeId) -> Vec<TypeId> {
    table
        .types
        .get(id.0 as usize)
        .into_iter()
        .flat_map(|info| info.extends_resolved.iter())
        .filter_map(|extend| type_id_of(&extend.ty))
        .collect()
}

fn type_id_of(ty: &SemTy) -> Option<TypeId> {
    match ty {
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => Some(*id),
        _ => None,
    }
}

/// Returns whether `ancestor_id` is `descendant_id` or appears in its base-type chain.
///
/// Returns `None` when the chain contains an unresolved type.
pub fn is_ancestor_or_self(
    table: &SymbolTable,
    ancestor_id: TypeId,
    descendant_id: TypeId,
) -> Option<bool> {
    if ancestor_id == descendant_id {
        return Some(true);
    }

    let mut stack = vec![descendant_id];
    let mut visited = HashSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let info = table.types.get(id.0 as usize)?;
        for extend in &info.extends_resolved {
            if extend.ty.is_error() {
                return None;
            }
            let Some(target) = type_id_of(&extend.ty) else {
                continue;
            };
            if target == ancestor_id {
                return Some(true);
            }
            stack.push(target);
        }
    }
    Some(false)
}

fn cycle_span(table: &SymbolTable, min_id: TypeId, cycle: &[TypeId]) -> Span {
    let cycle_set: HashSet<TypeId> = cycle.iter().copied().collect();
    table
        .types
        .get(min_id.0 as usize)
        .and_then(|info| {
            info.extends_resolved
                .iter()
                .find(|extend| type_id_of(&extend.ty).is_some_and(|id| cycle_set.contains(&id)))
                .map(|extend| extend.span)
        })
        .or_else(|| table.types.get(min_id.0 as usize).map(|info| info.span))
        .unwrap_or(Span {
            file: lumina_diag::FileId(0),
            start: 0,
            end: 0,
        })
}

/// Checks that `extends` lists follow the language's kind restrictions.
pub fn check_extends_wellformedness(table: &SymbolTable, diags: &mut Vec<Diagnostic>) {
    for info in &table.types {
        if matches!(info.kind, TypeKind::Struct | TypeKind::Enum)
            && !info.extends_resolved.is_empty()
        {
            error(
                diags,
                "LUM0511",
                format!("{} cannot have a base type", kind_name(info.kind)),
                info.extends_resolved[0].span,
            );
        }

        match info.kind {
            TypeKind::Interface => {
                for extend in &info.extends_resolved {
                    if !matches!(extend.ty, SemTy::Interface(_)) {
                        error(
                            diags,
                            "LUM0513",
                            "interface can only extend interfaces",
                            extend.span,
                        );
                    }
                }
            }
            TypeKind::Class => {
                let mut class_count = 0usize;
                for extend in &info.extends_resolved {
                    match extend.ty {
                        SemTy::Class(id) => {
                            if id == info.id {
                                let already_cycle = diags.iter().any(|diagnostic| {
                                    diagnostic.code == "LUM0510" && diagnostic.span == extend.span
                                });
                                if !already_cycle {
                                    error(
                                        diags,
                                        "LUM0514",
                                        "type cannot inherit from itself",
                                        extend.span,
                                    );
                                }
                            }
                            class_count += 1;
                            if class_count > 1 {
                                error(
                                    diags,
                                    "LUM0512",
                                    "class can have at most one base class",
                                    extend.span,
                                );
                            }
                        }
                        SemTy::Struct(_) | SemTy::Enum(_) => error(
                            diags,
                            "LUM0515",
                            "class cannot extend a struct or enum",
                            extend.span,
                        ),
                        _ => {}
                    }
                }
            }
            TypeKind::Struct | TypeKind::Enum => {}
        }
    }
}

fn kind_name(kind: TypeKind) -> &'static str {
    match kind {
        TypeKind::Class => "class",
        TypeKind::Struct => "struct",
        TypeKind::Enum => "enum",
        TypeKind::Interface => "interface",
    }
}

fn error(diags: &mut Vec<Diagnostic>, code: &'static str, message: impl Into<String>, span: Span) {
    let message = message.into();
    diags.push(Diagnostic {
        code,
        severity: Severity::Error,
        message: message.clone(),
        message_key: Some(format!("{code}.message")),
        message_args: Default::default(),
        span,
        labels: vec![Label { span, message, message_key: Some(format!("{code}.message")), message_args: Default::default() }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    });
}
