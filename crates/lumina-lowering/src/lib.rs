//! AST-to-LIR lowering for Lumina programs.

// The public mapping API returns diagnostics by value by design.
#![allow(clippy::result_large_err)]

mod link;
mod lowerer;
mod map;
mod safepoint;

pub use link::{
    build_program_metadata, collect_generic_instances, mangle_generic_name,
    substitute_generic_params, GenericInstanceKey, InstantiationMap, InstantiationMethodInfo,
    MonoPlan,
};
pub use lowerer::{InstantiationContext, MethodLowerer, PendingLambda};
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
        message_key: None,
        message_args: Default::default(),
        span,
        labels: vec![Label { span, message, message_key: None, message_args: Default::default() }],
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
    lower_program_files(
        &[file],
        table,
        stdlib,
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
    )
}

/// Lowers a multi-file program whose ASTs have been analyzed together.
///
/// `files` contains the main source followed by its dependencies; each file
/// contributes its items and namespace declarations to the same [`Program`].
#[allow(clippy::too_many_arguments)]
pub fn lower_program_files(
    files: &[&SourceFile],
    table: &SymbolTable,
    stdlib: Option<&StdlibInfo>,
    resolved_calls: &HashMap<Span, MethodHandle>,
    resolved_members: &HashMap<Span, MemberHandle>,
    resolved_consts: &HashMap<Span, ConstValue>,
    expr_types: &HashMap<Span, SemTy>,
    resolved_method_refs: &HashMap<Span, MethodHandle>,
) -> (Program, Vec<Diagnostic>) {
    let (mut program, mut diags, mono_plan) = build_program_metadata(table, stdlib, expr_types);
    let _ = &mono_plan; // consumed in 6c-2 method chunk generation
    let methods_snapshot = program.methods.clone();
    let types_snapshot = program.types.clone();
    let fields_snapshot = program.fields.clone();

    let mut pending_lambdas: Vec<PendingLambda> = Vec::new();
    let mut lambda_counter = 0u32;
    let mut pending_delegates: Vec<(u32, u32, u32)> = Vec::new();
    for file in files {
        let mut ns_path: Vec<Ident> = file
            .namespaces
            .iter()
            .flat_map(|decl| decl.path.iter().cloned())
            .collect();
        let file_ns = ns_path.clone();
        lower_items(
            &mut pending_delegates,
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
    }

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
                None,
            );
            let chunk = lowerer.lower_lambda_body(&lambda).then_some(lowerer.chunk);
            if let Some(chunk) = chunk {
                program.chunks[lambda.chunk_idx as usize] = chunk;
            } else {
                diags.push(lumina_diag::Diagnostic {
                    code: "LUM0700",
                    severity: lumina_diag::Severity::Error,
                    message: "lambda lowering failed".to_owned(),
                    message_key: None,
                    message_args: Default::default(),
                    span: lambda.span,
                    labels: vec![lumina_diag::Label {
                        span: lambda.span,
                        message: "lambda lowering failed".to_owned(),
                        message_key: None,
                        message_args: Default::default(),
                    }],
                    notes: Vec::new(),
                    suggestions: Vec::new(),
                });
            }
        }
    }

    // 6c-2: generate chunks for monomorphized methods (e.g. Box<int>.Get).
    // These reuse the generic template's AST body but lower with type_subst
    // applied so `GenericParam("T")` becomes the concrete type argument.
    for info in &mono_plan.instance_methods {
        let base_info = &table.types[info.base_type_id.0 as usize];
        let subst: HashMap<String, SemTy> = base_info
            .generics
            .iter()
            .zip(info.type_args.iter())
            .map(|(param, arg)| (param.name.clone(), arg.clone()))
            .collect();
        let mut found = None;
        for file in files {
            let mut ns_path: Vec<Ident> = file
                .namespaces
                .iter()
                .flat_map(|decl| decl.path.iter().cloned())
                .collect();
            let file_ns = ns_path.clone();
            if let Some(decl) = find_method_decl(
                &file.items,
                &mut ns_path,
                &file_ns,
                &base_info.full_name,
                &info.method_name,
            ) {
                found = Some(decl);
                break;
            }
        }
        let Some(method_decl) = found else {
            continue;
        };
        let chunk_idx = program.chunks.len() as u32;
        let chunk_name = format!(
            "{}.{}",
            program.types[info.new_type_id as usize].short_name, info.method_name
        );
        let ctx = crate::InstantiationContext {
            base_type_id: info.base_type_id,
            new_type_id: info.new_type_id,
            type_args: info.type_args.clone(),
        };
        let chunk = {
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
                Some(&mono_plan),
            );
            lowerer.current_instantiation = Some(ctx);
            lowerer.type_subst = subst;
            let ok = lowerer.lower_method(
                &base_info.name.name,
                method_decl,
                Some(info.base_type_id),
                &base_info.parent_ns,
            );
            let mut chunk = lowerer.chunk;
            chunk.name = chunk_name;
            (ok, chunk)
        };
        if chunk.0 {
            program.chunks.push(chunk.1);
            program.methods[info.instance_flat_index as usize].chunk_idx = chunk_idx;
        }
    }

    // Generate per-type static initializer chunks from field initializers.
    // These run on first use of each type (see `ensure_type_initialized`).
    let mut static_types = Vec::new();
    for file in files {
        let mut ns_path: Vec<Ident> = file
            .namespaces
            .iter()
            .flat_map(|decl| decl.path.iter().cloned())
            .collect();
        let file_ns = ns_path.clone();
        static_types.extend(collect_static_field_initializers(
            &file.items,
            &mut ns_path,
            &file_ns,
            table,
        ));
    }
    let mut type_init_chunks = vec![None; program.types.len()];
    for (type_id, inits) in static_types.drain(..) {
        if type_id.0 as usize >= type_init_chunks.len() {
            continue;
        }
        let chunk_idx = program.chunks.len() as u32;
        let type_name = program.types[type_id.0 as usize].name.clone();
        // A static constructor (`static fn C()`) is emitted as a StaticCtor
        // method during method lowering. Call it from this type's init chunk
        // after field initializers, preserving C#-style .cctor semantics.
        let ctor_method = program
            .methods
            .iter()
            .position(|method| {
                method.name == type_name && method.is_static && method.declaring_type == type_id.0
            })
            .map(|index| index as u32);
        let chunk = {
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
                None,
            );
            if lowerer.lower_static_init(&type_name, &inits, ctor_method) {
                Some(lowerer.chunk)
            } else {
                None
            }
        };
        if let Some(chunk) = chunk {
            program.chunks.push(chunk);
            type_init_chunks[type_id.0 as usize] = Some(chunk_idx);
        }
    }
    program.type_init_chunks = type_init_chunks;

    // Patch method references to methods lowered later in declaration order.
    for (chunk_idx, op_index, flat_index) in &pending_delegates {
        if let (Some(chunk), Some(target)) = (
            program.chunks.get_mut(*chunk_idx as usize),
            program.methods.get(*flat_index as usize),
        ) {
            if target.chunk_idx != u32::MAX {
                if let Some(op) = chunk.ops.get_mut(*op_index as usize) {
                    if matches!(op, lumina_lir::Op::NewDelegate(index) if *index == u32::MAX) {
                        *op = lumina_lir::Op::NewDelegate(target.chunk_idx);
                    }
                }
            }
        }
    }

    let mut entry_main = Vec::new();
    for file in files {
        let mut ns_path: Vec<Ident> = file
            .namespaces
            .iter()
            .flat_map(|decl| decl.path.iter().cloned())
            .collect();
        let file_ns = ns_path.clone();
        collect_entry_main(&file.items, &mut ns_path, &file_ns, &mut entry_main);
    }
    if entry_main.len() == 1 {
        let wanted = &entry_main[0];
        if let Some(method) = program.methods.iter().find(|method| {
            method.is_static
                && method.chunk_idx != u32::MAX
                && program
                    .types
                    .get(method.declaring_type as usize)
                    .is_some_and(|ty| format!("{}.{}", ty.name, method.name) == *wanted)
        }) {
            program.entry = Some(method.chunk_idx);
        }
    }
    if program.entry.is_none() {
        if let Ok(entry) = find_entry(&program, table) {
            program.entry = Some(entry);
        }
    }

    safepoint::annotate_safepoints(&mut program);

    (program, diags)
}

/// Collects fully qualified `Type.Method` names marked with `@EntryMain`.
fn collect_entry_main(
    items: &[Item],
    ns_path: &mut Vec<Ident>,
    file_ns: &[Ident],
    out: &mut Vec<String>,
) {
    for item in items {
        match item {
            Item::Class(class) => {
                let full = full_type_name(ns_path, &class.name.name);
                for member in &class.members {
                    if let ClassMember::Method(method) = member {
                        let marked = method.annotations.iter().any(|annotation| {
                            annotation
                                .name
                                .segments
                                .last()
                                .is_some_and(|segment| segment.name == "EntryMain")
                        });
                        if marked {
                            if let lumina_ast::MethodName::Named(ident) = &method.name {
                                out.push(format!("{full}.{}", ident.name));
                            }
                        }
                    }
                }
            }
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
                collect_entry_main(&block.items, ns_path, file_ns, out);
                ns_path.truncate(saved_len);
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_items(
    pending_delegates: &mut Vec<(u32, u32, u32)>,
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
                pending_delegates,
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
                pending_delegates,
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
                    pending_delegates,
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
    pending_delegates: &mut Vec<(u32, u32, u32)>,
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
                pending_delegates,
                program_types,
                program_fields,
                program_methods,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_struct(
    pending_delegates: &mut Vec<(u32, u32, u32)>,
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
                pending_delegates,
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
    pending_delegates: &mut Vec<(u32, u32, u32)>,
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
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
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
            None,
        );
        lowerer.property_initializers = property_initializers;
        let ok = lowerer.lower_method(class_name, method, class_id, ns_path);
        lowerer.chunk.id = chunk_idx;
        (ok, lowerer.chunk, lowerer.pending_delegates)
    };
    if chunk.0 {
        program.chunks[chunk_idx as usize] = chunk.1.clone();
        for (op_index, flat_index) in chunk.2 {
            pending_delegates.push((chunk_idx, op_index, flat_index));
        }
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
                safepoints: Vec::new(),
                stack_maps: Vec::new(),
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
                    None,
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

/// Collects static field initializer expressions per type from the AST.
/// Returns `(TypeId, Vec<(global_field_idx, initializer)>)` in declaration order.
fn collect_static_field_initializers(
    items: &[Item],
    ns_path: &mut Vec<Ident>,
    file_ns: &[Ident],
    table: &SymbolTable,
) -> Vec<(TypeId, Vec<(u32, Expr)>)> {
    let mut result: Vec<(TypeId, Vec<(u32, Expr)>)> = Vec::new();
    for item in items {
        match item {
            Item::Class(class) => {
                let full_name = full_type_name(ns_path, &class.name.name);
                if let Some(type_id) = type_id_for(table, &full_name) {
                    let inits = collect_static_inits_from_members(table, type_id, &class.members);
                    if !inits.is_empty() {
                        result.push((type_id, inits));
                    }
                }
            }
            Item::Struct(value) => {
                let full_name = full_type_name(ns_path, &value.name.name);
                if let Some(type_id) = type_id_for(table, &full_name) {
                    let inits = collect_static_inits_from_members(table, type_id, &value.members);
                    if !inits.is_empty() {
                        result.push((type_id, inits));
                    }
                }
            }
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
                result.extend(collect_static_field_initializers(
                    &block.items,
                    ns_path,
                    file_ns,
                    table,
                ));
                ns_path.truncate(saved_len);
            }
            Item::Enum(_) | Item::Import(_) => {}
        }
    }
    result
}

fn collect_static_inits_from_members(
    table: &SymbolTable,
    type_id: TypeId,
    members: &[ClassMember],
) -> Vec<(u32, Expr)> {
    let Some(info) = table.types.get(type_id.0 as usize) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for member in members {
        if let ClassMember::Field(field) = member {
            if field.is_static {
                if let (Some(initializer), Some(field_info)) = (
                    &field.initializer,
                    info.members.fields.get(&field.name.name),
                ) {
                    result.push((field_info.global_field_idx, initializer.clone()));
                }
            }
        }
    }
    result
}

/// Finds a method declaration by its declaring type's full name and method name.
fn method_name_string(name: &lumina_ast::MethodName) -> String {
    match name {
        lumina_ast::MethodName::Named(ident) => ident.name.clone(),
        lumina_ast::MethodName::Constructor => "_init".to_owned(),
        lumina_ast::MethodName::Destructor => "_destroy".to_owned(),
        lumina_ast::MethodName::Operator(kind) => format!("{kind:?}"),
    }
}

fn find_method_decl<'a>(
    items: &'a [Item],
    ns_path: &mut Vec<Ident>,
    file_ns: &[Ident],
    target_type: &str,
    method_name: &str,
) -> Option<&'a lumina_ast::MethodDecl> {
    for item in items {
        match item {
            Item::Class(class) => {
                let full = full_type_name(ns_path, &class.name.name);
                if full == target_type {
                    for member in &class.members {
                        if let ClassMember::Method(method) = member {
                            if method_name_string(&method.name) == method_name {
                                return Some(method);
                            }
                        }
                    }
                }
            }
            Item::Struct(value) => {
                let full = full_type_name(ns_path, &value.name.name);
                if full == target_type {
                    for member in &value.members {
                        if let ClassMember::Method(method) = member {
                            if method_name_string(&method.name) == method_name {
                                return Some(method);
                            }
                        }
                    }
                }
            }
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
                let found =
                    find_method_decl(&block.items, ns_path, file_ns, target_type, method_name);
                ns_path.truncate(saved_len);
                if found.is_some() {
                    return found;
                }
            }
            Item::Enum(_) | Item::Import(_) => {}
        }
    }
    None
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
