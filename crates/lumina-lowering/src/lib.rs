//! AST-to-LIR lowering for Lumina programs.

// The public mapping API returns diagnostics by value by design.
#![allow(clippy::result_large_err)]

mod link;
mod lowerer;
mod map;

pub use link::build_program_metadata;
pub use lowerer::{MethodLowerer, PendingLambda};
pub use map::{sem_ty_to_value_type, type_ref_to_value_type};

fn entry_diagnostic(code: &'static str, message: impl Into<String>) -> Diagnostic {
    let message = message.into();
    let span = Span {
        file: FileId(0),
        start: 0,
        end: 0,
    };
    Diagnostic {
        code,
        severity: Severity::Error,
        message: message.clone(),
        span,
        labels: vec![Label { span, message }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    }
}

/// Finds the single program entry point: a static `Main` with no arguments
/// that returns `int` or `void`.
pub fn find_entry(program: &Program, table: &SymbolTable) -> Result<u32, Vec<Diagnostic>> {
    let mut candidates = Vec::new();
    for (index, method) in program.methods.iter().enumerate() {
        if method.name != "Main" || !method.is_static || method.arg_count != 0 {
            continue;
        }
        if !matches!(&method.return_ty, None | Some(ValueType::Int)) {
            continue;
        }
        candidates.push((index, method));
    }
    match candidates.len() {
        0 => Err(vec![entry_diagnostic(
            "LUM0702",
            "no entry point: expected static fn Main() -> int or static fn Main()",
        )]),
        1 => Ok(candidates[0].1.chunk_idx),
        _ => {
            let names: Vec<String> = candidates
                .iter()
                .map(|(_, method)| {
                    table.types.get(method.declaring_type as usize).map_or_else(
                        || method.name.clone(),
                        |ty| format!("{}.{}", ty.full_name, method.name),
                    )
                })
                .collect();
            Err(vec![entry_diagnostic(
                "LUM0703",
                format!("multiple entry points: {}", names.join(", ")),
            )])
        }
    }
}

use std::collections::HashMap;

use lumina_ast::{ClassDecl, ClassMember, Expr, Ident, Item, SourceFile, StructDecl};
use lumina_diag::{Diagnostic, FileId, Label, Severity, Span};
use lumina_lir::{LirField, LirMethod, LirTypeInfo, Program, ValueType};
use lumina_sema::{ConstValue, MemberHandle, MethodHandle, SemTy, StdlibInfo, SymbolTable, TypeId};

/// Lowers a parsed and analyzed source file into a LIR program.
#[allow(clippy::too_many_arguments)]
pub fn lower_program(
    file: &SourceFile,
    table: &SymbolTable,
    stdlib: Option<&StdlibInfo>,
    resolved_calls: &HashMap<Span, MethodHandle>,
    resolved_members: &HashMap<Span, MemberHandle>,
    resolved_consts: &HashMap<Span, ConstValue>,
    expr_types: &HashMap<Span, SemTy>,
    resolved_method_refs: &HashMap<Span, MethodHandle>,
) -> (Program, Vec<Diagnostic>) {
    let (mut program, mut diags) = build_program_metadata(table, stdlib);
    let methods_snapshot = program.methods.clone();
    let types_snapshot = program.types.clone();
    let fields_snapshot = program.fields.clone();

    let mut ns_path: Vec<Ident> = file
        .namespaces
        .iter()
        .flat_map(|decl| decl.path.iter().cloned())
        .collect();
    let file_ns = ns_path.clone();
    let mut pending_lambdas: Vec<PendingLambda> = Vec::new();
    let mut lambda_counter = 0u32;
    lower_items(
        &file.items,
        &mut ns_path,
        &file_ns,
        table,
        &mut program,
        &mut diags,
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
        &mut pending_lambdas,
        &mut lambda_counter,
        &types_snapshot,
        &fields_snapshot,
        &methods_snapshot,
    );

    while !pending_lambdas.is_empty() {
        let batch = std::mem::take(&mut pending_lambdas);
        for lambda in batch {
            let mut lowerer = MethodLowerer::new(
                table,
                &mut diags,
                &mut program,
                resolved_calls,
                resolved_members,
                resolved_consts,
                expr_types,
                resolved_method_refs,
                &mut pending_lambdas,
                &mut lambda_counter,
                &types_snapshot,
                &fields_snapshot,
                &methods_snapshot,
            );
            let chunk = lowerer.lower_lambda_body(&lambda).then_some(lowerer.chunk);
            if let Some(chunk) = chunk {
                program.chunks[lambda.chunk_idx as usize] = chunk;
            } else {
                diags.push(lumina_diag::Diagnostic {
                    code: "LUM0700",
                    severity: lumina_diag::Severity::Error,
                    message: "lambda lowering failed".to_owned(),
                    span: lambda.span,
                    labels: vec![lumina_diag::Label {
                        span: lambda.span,
                        message: "lambda lowering failed".to_owned(),
                    }],
                    notes: Vec::new(),
                    suggestions: Vec::new(),
                });
            }
        }
    }

    if let Ok(entry) = find_entry(&program, table) {
        program.entry = Some(entry);
    }

    (program, diags)
}

#[allow(clippy::too_many_arguments)]
fn lower_items(
    items: &[Item],
    ns_path: &mut Vec<Ident>,
    file_ns: &[Ident],
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &HashMap<Span, MethodHandle>,
    resolved_members: &HashMap<Span, MemberHandle>,
    resolved_consts: &HashMap<Span, ConstValue>,
    expr_types: &HashMap<Span, SemTy>,
    resolved_method_refs: &HashMap<Span, MethodHandle>,
    pending_lambdas: &mut Vec<PendingLambda>,
    lambda_counter: &mut u32,
    program_types: &[LirTypeInfo],
    program_fields: &[LirField],
    program_methods: &[LirMethod],
) {
    for item in items {
        match item {
            Item::Class(class) => lower_class(
                class,
                ns_path,
                table,
                program,
                diags,
                resolved_calls,
                resolved_members,
                resolved_consts,
                expr_types,
                resolved_method_refs,
                pending_lambdas,
                lambda_counter,
                program_types,
                program_fields,
                program_methods,
            ),
            Item::Struct(value) => lower_struct(
                value,
                ns_path,
                table,
                program,
                diags,
                resolved_calls,
                resolved_members,
                resolved_consts,
                expr_types,
                resolved_method_refs,
                pending_lambdas,
                lambda_counter,
                program_types,
                program_fields,
                program_methods,
            ),
            Item::Namespace(block) => {
                let is_absolute = !file_ns.is_empty()
                    && block
                        .path
                        .first()
                        .is_some_and(|first| first.name == file_ns[0].name);
                let saved_len = ns_path.len();
                if is_absolute {
                    *ns_path = block.path.clone();
                } else {
                    ns_path.extend(block.path.iter().cloned());
                }
                lower_items(
                    &block.items,
                    ns_path,
                    file_ns,
                    table,
                    program,
                    diags,
                    resolved_calls,
                    resolved_members,
                    resolved_consts,
                    expr_types,
                    resolved_method_refs,
                    pending_lambdas,
                    lambda_counter,
                    program_types,
                    program_fields,
                    program_methods,
                );
                ns_path.truncate(saved_len);
            }
            Item::Enum(_) | Item::Import(_) => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_class(
    class: &ClassDecl,
    ns_path: &[Ident],
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &HashMap<Span, MethodHandle>,
    resolved_members: &HashMap<Span, MemberHandle>,
    resolved_consts: &HashMap<Span, ConstValue>,
    expr_types: &HashMap<Span, SemTy>,
    resolved_method_refs: &HashMap<Span, MethodHandle>,
    pending_lambdas: &mut Vec<PendingLambda>,
    lambda_counter: &mut u32,
    program_types: &[LirTypeInfo],
    program_fields: &[LirField],
    program_methods: &[LirMethod],
) {
    let full_name = full_type_name(ns_path, &class.name.name);
    let class_id = type_id_for(table, &full_name);
    let initializers = collect_property_initializers(table, class_id, &class.members);
    lower_property_accessors(
        &class.name.name,
        &class.members,
        class_id,
        ns_path,
        table,
        program,
        diags,
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
        pending_lambdas,
        lambda_counter,
        program_types,
        program_fields,
        program_methods,
    );
    for member in &class.members {
        if let lumina_ast::ClassMember::Method(method) = member {
            if method.body.is_none() {
                continue;
            }
            lower_one(
                &class.name.name,
                method,
                class_id,
                ns_path,
                initializers.clone(),
                table,
                program,
                diags,
                resolved_calls,
                resolved_members,
                resolved_consts,
                expr_types,
                resolved_method_refs,
                pending_lambdas,
                lambda_counter,
                program_types,
                program_fields,
                program_methods,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_struct(
    value: &StructDecl,
    ns_path: &[Ident],
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &HashMap<Span, MethodHandle>,
    resolved_members: &HashMap<Span, MemberHandle>,
    resolved_consts: &HashMap<Span, ConstValue>,
    expr_types: &HashMap<Span, SemTy>,
    resolved_method_refs: &HashMap<Span, MethodHandle>,
    pending_lambdas: &mut Vec<PendingLambda>,
    lambda_counter: &mut u32,
    program_types: &[LirTypeInfo],
    program_fields: &[LirField],
    program_methods: &[LirMethod],
) {
    let full_name = full_type_name(ns_path, &value.name.name);
    let class_id = type_id_for(table, &full_name);
    let initializers = collect_property_initializers(table, class_id, &value.members);
    lower_property_accessors(
        &value.name.name,
        &value.members,
        class_id,
        ns_path,
        table,
        program,
        diags,
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
        pending_lambdas,
        lambda_counter,
        program_types,
        program_fields,
        program_methods,
    );
    for member in &value.members {
        if let lumina_ast::ClassMember::Method(method) = member {
            if method.body.is_none() {
                continue;
            }
            lower_one(
                &value.name.name,
                method,
                class_id,
                ns_path,
                initializers.clone(),
                table,
                program,
                diags,
                resolved_calls,
                resolved_members,
                resolved_consts,
                expr_types,
                resolved_method_refs,
                pending_lambdas,
                lambda_counter,
                program_types,
                program_fields,
                program_methods,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_one(
    class_name: &str,
    method: &lumina_ast::MethodDecl,
    class_id: Option<TypeId>,
    ns_path: &[Ident],
    property_initializers: Vec<(u32, Expr)>,
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &HashMap<Span, MethodHandle>,
    resolved_members: &HashMap<Span, MemberHandle>,
    resolved_consts: &HashMap<Span, ConstValue>,
    expr_types: &HashMap<Span, SemTy>,
    resolved_method_refs: &HashMap<Span, MethodHandle>,
    pending_lambdas: &mut Vec<PendingLambda>,
    lambda_counter: &mut u32,
    program_types: &[LirTypeInfo],
    program_fields: &[LirField],
    program_methods: &[LirMethod],
) {
    let flat_index = class_id
        .and_then(|id| table.types.get(id.0 as usize))
        .and_then(|info| {
            info.members
                .methods
                .values()
                .flatten()
                .find(|candidate| candidate.span == method.span)
                .map(|candidate| candidate.flat_index as usize)
        });
    let chunk_idx = program.chunks.len() as u32;
    program.chunks.push(lumina_lir::Chunk {
        id: chunk_idx,
        name: format!("{class_name}.method"),
        ops: Vec::new(),
        constants: Vec::new(),
        locals: Vec::new(),
        arg_count: method.params.len() as u16,
        return_kind: if method.return_type.is_some() {
            lumina_lir::ReturnKind::Value
        } else {
            lumina_lir::ReturnKind::Void
        },
        kind: lumina_lir::ChunkKind::Method,
        max_stack: 0,
        is_static: method.is_static,
        exception_table: Vec::new(),
    });
    let chunk = {
        let mut lowerer = MethodLowerer::new(
            table,
            diags,
            program,
            resolved_calls,
            resolved_members,
            resolved_consts,
            expr_types,
            resolved_method_refs,
            pending_lambdas,
            lambda_counter,
            program_types,
            program_fields,
            program_methods,
        );
        lowerer.property_initializers = property_initializers;
        let ok = lowerer.lower_method(class_name, method, class_id, ns_path);
        lowerer.chunk.id = chunk_idx;
        (ok, lowerer.chunk)
    };
    if chunk.0 {
        program.chunks[chunk_idx as usize] = chunk.1;
        if let Some(index) = flat_index {
            if let Some(target) = program.methods.get_mut(index) {
                target.chunk_idx = chunk_idx;
            }
        }
    } else {
        program.chunks.truncate(chunk_idx as usize);
        pending_lambdas.retain(|lambda| lambda.chunk_idx < chunk_idx);
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_property_accessors(
    class_name: &str,
    members: &[ClassMember],
    class_id: Option<TypeId>,
    ns_path: &[Ident],
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
    resolved_calls: &HashMap<Span, MethodHandle>,
    resolved_members: &HashMap<Span, MemberHandle>,
    resolved_consts: &HashMap<Span, ConstValue>,
    expr_types: &HashMap<Span, SemTy>,
    resolved_method_refs: &HashMap<Span, MethodHandle>,
    pending_lambdas: &mut Vec<PendingLambda>,
    lambda_counter: &mut u32,
    program_types: &[LirTypeInfo],
    program_fields: &[LirField],
    program_methods: &[LirMethod],
) {
    let Some(id) = class_id else {
        return;
    };
    let Some(info) = table.types.get(id.0 as usize) else {
        return;
    };
    for member in members {
        let ClassMember::Property(property) = member else {
            continue;
        };
        let Some(property_info) = info.members.properties.get(&property.name.name) else {
            continue;
        };
        let accessors = [
            (true, property_info.getter_flat_index),
            (false, property_info.setter_flat_index),
        ];
        for (is_getter, flat_index) in accessors {
            let Some(flat_index) = flat_index else {
                continue;
            };
            let chunk_idx = program.chunks.len() as u32;
            let accessor_name = if is_getter {
                format!("get_{}", property.name.name)
            } else {
                format!("set_{}", property.name.name)
            };
            program.chunks.push(lumina_lir::Chunk {
                id: chunk_idx,
                name: format!("{class_name}.{accessor_name}"),
                ops: Vec::new(),
                constants: Vec::new(),
                locals: Vec::new(),
                arg_count: if is_getter { 0 } else { 1 },
                return_kind: if is_getter {
                    lumina_lir::ReturnKind::Value
                } else {
                    lumina_lir::ReturnKind::Void
                },
                kind: lumina_lir::ChunkKind::Method,
                max_stack: 0,
                is_static: property.is_static,
                exception_table: Vec::new(),
            });
            let placeholder = program.chunks[chunk_idx as usize].clone();
            let chunk = {
                let mut lowerer = MethodLowerer::new(
                    table,
                    diags,
                    program,
                    resolved_calls,
                    resolved_members,
                    resolved_consts,
                    expr_types,
                    resolved_method_refs,
                    pending_lambdas,
                    lambda_counter,
                    program_types,
                    program_fields,
                    program_methods,
                );
                lowerer.chunk = placeholder;
                let ok = lowerer.lower_property_accessor(
                    property,
                    is_getter,
                    property_info.backing_field_idx,
                );
                (ok, lowerer.chunk)
            };
            if chunk.0 {
                program.chunks[chunk_idx as usize] = chunk.1;
                if let Some(method) = program.methods.get_mut(flat_index as usize) {
                    method.chunk_idx = chunk_idx;
                }
            } else {
                program.chunks.truncate(chunk_idx as usize);
                pending_lambdas.retain(|lambda| lambda.chunk_idx < chunk_idx);
            }
        }
    }
    let _ = ns_path;
}

fn collect_property_initializers(
    table: &SymbolTable,
    class_id: Option<TypeId>,
    members: &[ClassMember],
) -> Vec<(u32, Expr)> {
    let Some(id) = class_id else {
        return Vec::new();
    };
    let Some(info) = table.types.get(id.0 as usize) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for member in members {
        if let ClassMember::Property(property) = member {
            if let (Some(initializer), Some(property_info)) = (
                &property.initializer,
                info.members.properties.get(&property.name.name),
            ) {
                if let Some(field_idx) = property_info.backing_field_idx {
                    result.push((field_idx, initializer.clone()));
                }
            }
        }
    }
    result
}

fn full_type_name(ns_path: &[Ident], name: &str) -> String {
    if ns_path.is_empty() {
        name.to_owned()
    } else {
        format!(
            "{}.{}",
            ns_path
                .iter()
                .map(|part| part.name.as_str())
                .collect::<Vec<_>>()
                .join("."),
            name
        )
    }
}

fn type_id_for(table: &SymbolTable, full_name: &str) -> Option<TypeId> {
    match table.name_to_ty.get(full_name)? {
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => Some(*id),
        _ => None,
    }
}
