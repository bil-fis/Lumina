use std::collections::{HashMap, HashSet};

use lumina_ast::{MethodName, OperatorKind};
use lumina_diag::{Diagnostic, FileId, Span};
use lumina_lir::{
    BuiltinKind, HostFnMeta, LirExternFn, LirField, LirMethod, LirTypeInfo, LirTypeKind,
    MethodHandle, Program, ValueType,
};
use lumina_sema::{SemTy, StdlibInfo, SymbolTable, TypeId};

use crate::map::sem_ty_to_value_type;

fn to_lir_builtin_kind(kind: lumina_sema::BuiltinKind) -> BuiltinKind {
    match kind {
        lumina_sema::BuiltinKind::List => BuiltinKind::List,
        lumina_sema::BuiltinKind::Map => BuiltinKind::Map,
        lumina_sema::BuiltinKind::Set => BuiltinKind::Set,
        lumina_sema::BuiltinKind::Queue => BuiltinKind::Queue,
        lumina_sema::BuiltinKind::Stack => BuiltinKind::Stack,
    }
}

/// Maps a concrete generic instantiation to its generated `LirTypeInfo` index.
pub type InstantiationMap = HashMap<(TypeId, Vec<SemTy>), u32>;

/// One monomorphized method derived from a generic template method.
#[derive(Debug, Clone)]
pub struct InstantiationMethodInfo {
    pub new_type_id: u32,
    pub base_type_id: TypeId,
    pub base_method_flat_index: u32,
    pub instance_flat_index: u32,
    pub type_args: Vec<SemTy>,
    pub method_name: String,
    pub is_static: bool,
}

/// All monomorphization metadata produced by the link stage.
#[derive(Debug, Clone)]
pub struct MonoPlan {
    pub instantiation_map: InstantiationMap,
    /// `(base_flat_index, new_type_id)` -> instance_flat_index.
    pub method_remap: HashMap<(u32, u32), u32>,
    pub instance_methods: Vec<InstantiationMethodInfo>,
}

/// Collects `extern fn` declarations into the LIR extern table and maps each
/// method's `flat_index` to its index in that table.
pub(crate) fn collect_extern_functions(
    table: &SymbolTable,
) -> (Vec<LirExternFn>, HashMap<u32, u32>) {
    let mut functions = Vec::new();
    let mut map = HashMap::new();
    for (flat_index, _) in table.flat_methods.iter().enumerate() {
        let Some(method) = table
            .types
            .iter()
            .flat_map(|ty| ty.members.methods.values().flatten())
            .find(|method| method.flat_index as usize == flat_index)
        else {
            continue;
        };
        if !method.is_extern {
            continue;
        }
        let Some(dll_name) = method.import_dll.clone() else {
            continue;
        };
        let extern_idx = functions.len() as u32;
        functions.push(LirExternFn {
            dll_name,
            fn_name: method
                .extern_name
                .clone()
                .unwrap_or_else(|| method_display_name(&method.name)),
            param_tys: method
                .params
                .iter()
                .map(|(_, ty)| value_type_of(ty))
                .collect(),
            return_ty: if method.ret == SemTy::Void {
                None
            } else {
                sem_ty_to_value_type(&method.ret, dummy_span()).ok()
            },
        });
        map.insert(method.flat_index, extern_idx);
    }
    (functions, map)
}

/// Builds type/field/method metadata for a program without emitting chunks.
pub fn build_program_metadata(
    table: &SymbolTable,
    stdlib: Option<&StdlibInfo>,
    expr_types: &HashMap<lumina_diag::Span, SemTy>,
) -> (Program, Vec<Diagnostic>, MonoPlan) {
    let diags = Vec::new();
    let host_functions: Vec<HostFnMeta> = stdlib.map_or_else(Vec::new, |info| {
        info.host_fns
            .iter()
            .map(|meta| HostFnMeta {
                name: meta.name.clone(),
                arg_count: meta.arg_count,
                returns_value: meta.returns_value,
            })
            .collect()
    });
    let (extern_functions, _) = collect_extern_functions(table);
    let mut program = Program {
        chunks: Vec::new(),
        entry: None,
        types: Vec::new(),
        fields: Vec::new(),
        methods: Vec::new(),
        host_functions,
        extern_functions,
        clr_methods: Vec::new(),
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        method_handles: Vec::new(),
        type_init_chunks: Vec::new(),
    };

    for (index, info) in table.types.iter().enumerate() {
        let parent = info
            .extends_resolved
            .iter()
            .find_map(|extend| match extend.ty {
                lumina_sema::SemTy::Class(id)
                | lumina_sema::SemTy::Struct(id)
                | lumina_sema::SemTy::Enum(id)
                | lumina_sema::SemTy::Interface(id)
                    if id.0 as usize != index =>
                {
                    Some(id.0)
                }
                _ => None,
            });
        let mut local_fields: Vec<u32> = info
            .members
            .fields
            .values()
            .map(|field| field.global_field_idx)
            .collect();
        local_fields.sort_unstable();
        let mut local_methods: Vec<u32> = info
            .members
            .methods
            .values()
            .flatten()
            .map(|method| method.flat_index)
            .collect();
        local_methods.sort_unstable();
        program.types.push(LirTypeInfo {
            name: info.full_name.clone(),
            short_name: info.name.name.clone(),
            parent,
            local_fields,
            total_field_count: 0,
            vtable: Vec::new(),
            local_methods,
            kind: match info.kind {
                lumina_sema::TypeKind::Class => LirTypeKind::Class,
                lumina_sema::TypeKind::Struct => LirTypeKind::Struct,
                lumina_sema::TypeKind::Enum => LirTypeKind::Enum,
                lumina_sema::TypeKind::Interface => LirTypeKind::Interface,
            },
            builtin_kind: stdlib
                .and_then(|info| info.type_builtin_kind.get(&(index as u32)).copied())
                .map(to_lir_builtin_kind),
        });
        for field in info.members.fields.values() {
            program.fields.push(LirField {
                name: field.name.name.clone(),
                ty: value_type_of(&field.ty),
                declaring_type: index as u32,
                is_static: field.is_static,
                local_slot: u32::MAX,
            });
        }
    }

    program.fields.clear();
    let mut all_fields: Vec<(u32, LirField)> = Vec::new();
    for info in &table.types {
        for field in info.members.fields.values() {
            all_fields.push((
                field.global_field_idx,
                LirField {
                    name: field.name.name.clone(),
                    ty: value_type_of(&field.ty),
                    declaring_type: info.id.0,
                    is_static: field.is_static,
                    local_slot: u32::MAX,
                },
            ));
        }
    }
    all_fields.sort_by_key(|(idx, _)| *idx);
    program.fields = all_fields.into_iter().map(|(_, field)| field).collect();

    for (flat_index, flat) in table.flat_methods.iter().enumerate() {
        let info = table
            .types
            .iter()
            .flat_map(|ty| ty.members.methods.values().flatten())
            .find(|method| method.flat_index as usize == flat_index);
        let Some(method) = info else {
            continue;
        };
        let param_tys = method
            .params
            .iter()
            .map(|(_, ty)| value_type_of(ty))
            .collect();
        let return_ty = if method.ret == lumina_sema::SemTy::Void {
            None
        } else {
            sem_ty_to_value_type(&method.ret, dummy_span()).ok()
        };
        program.methods.push(LirMethod {
            name: method_display_name(&method.name),
            declaring_type: flat.declaring_ty.0,
            chunk_idx: u32::MAX,
            is_static: method.is_static,
            is_ctor: matches!(method.name, MethodName::Constructor),
            is_dtor: matches!(method.name, MethodName::Destructor),
            arg_count: method.params.len() as u16,
            slot: None,
            param_tys,
            return_ty,
            host_fn_idx: method.host_fn_idx,
        });
        program.method_handles.push(MethodHandle {
            chunk_idx: u32::MAX,
            jit_fn_ptr: 0,
            tier: 0,
            call_count: 0,
        });
    }

    let order = topological_types(&program.types);
    for &type_idx in &order {
        let parent_offset = program.types[type_idx as usize]
            .parent
            .map(|parent| program.types[parent as usize].total_field_count)
            .unwrap_or(0);
        let mut local_slots = Vec::new();
        for &field_idx in &program.types[type_idx as usize].local_fields {
            if let Some(field) = program.fields.get_mut(field_idx as usize) {
                if !field.is_static {
                    field.local_slot = parent_offset + local_slots.len() as u32;
                    local_slots.push(field_idx);
                }
            }
        }
        program.types[type_idx as usize].total_field_count =
            parent_offset + local_slots.len() as u32;
    }
    build_vtables(&mut program, &order);

    // Lowering-layer monomorphization: create one LirTypeInfo per concrete
    // generic instantiation found in the analyzed program.
    let instantiation_map = generate_monomorphized_types(table, &mut program, expr_types);
    let (method_remap, instance_methods) =
        build_instantiation_methods(table, &mut program, &instantiation_map);

    (
        program,
        diags,
        MonoPlan {
            instantiation_map,
            method_remap,
            instance_methods,
        },
    )
}

/// Appends `LirMethod` entries for each monomorphized method and inherits
/// vtable slots from the generic template methods.
fn build_instantiation_methods(
    table: &SymbolTable,
    program: &mut Program,
    instantiation_map: &InstantiationMap,
) -> (HashMap<(u32, u32), u32>, Vec<InstantiationMethodInfo>) {
    let mut method_remap = HashMap::new();
    let mut instance_methods = Vec::new();

    // Deterministic order: sort by generated type id.
    let mut entries: Vec<_> = instantiation_map.iter().collect();
    entries.sort_by_key(|(_, type_id)| **type_id);

    for ((base_type_id, type_args), new_type_id) in entries {
        let base_info = &table.types[base_type_id.0 as usize];
        let subst: HashMap<String, SemTy> = base_info
            .generics
            .iter()
            .zip(type_args.iter())
            .map(|(param, arg)| (param.name.clone(), arg.clone()))
            .collect();
        let base_name = &base_info.name.name;

        for methods in base_info.members.methods.values() {
            for method in methods {
                // Skip static constructors; they are type-level, not instances.
                if method.is_static
                    && matches!(&method.name, MethodName::Named(n) if n.name == *base_name)
                {
                    continue;
                }
                let base_flat = method.flat_index;
                let base_lir = program.methods.get(base_flat as usize);
                let slot = base_lir.and_then(|m| m.slot);
                let host_fn_idx = base_lir.and_then(|m| m.host_fn_idx);

                let param_tys = method
                    .params
                    .iter()
                    .map(|(_, ty)| {
                        let resolved = substitute_generic_params(ty, &subst);
                        sem_ty_to_value_type(&resolved, method.span).unwrap_or(ValueType::Object)
                    })
                    .collect();
                let return_ty = if method.ret == SemTy::Void {
                    None
                } else {
                    let resolved = substitute_generic_params(&method.ret, &subst);
                    Some(sem_ty_to_value_type(&resolved, method.span).unwrap_or(ValueType::Object))
                };

                let instance_flat = program.methods.len() as u32;
                program.methods.push(LirMethod {
                    name: method_display_name(&method.name),
                    declaring_type: *new_type_id,
                    chunk_idx: u32::MAX,
                    is_static: method.is_static,
                    is_ctor: matches!(method.name, MethodName::Constructor),
                    is_dtor: matches!(method.name, MethodName::Destructor),
                    arg_count: method.params.len() as u16,
                    slot,
                    param_tys,
                    return_ty,
                    host_fn_idx,
                });
                program.method_handles.push(MethodHandle {
                    chunk_idx: u32::MAX,
                    jit_fn_ptr: 0,
                    tier: 0,
                    call_count: 0,
                });

                if let (Some(slot), Some(vtable)) = (
                    slot,
                    program
                        .types
                        .get_mut(*new_type_id as usize)
                        .map(|ty| &mut ty.vtable),
                ) {
                    if (slot as usize) < vtable.len() {
                        vtable[slot as usize] = instance_flat;
                    }
                }

                method_remap.insert((base_flat, *new_type_id), instance_flat);
                instance_methods.push(InstantiationMethodInfo {
                    new_type_id: *new_type_id,
                    base_type_id: *base_type_id,
                    base_method_flat_index: base_flat,
                    instance_flat_index: instance_flat,
                    type_args: type_args.clone(),
                    method_name: method_display_name(&method.name),
                    is_static: method.is_static,
                });
            }
        }
    }

    (method_remap, instance_methods)
}

/// A concrete generic instantiation: base type id plus substituted type args.
pub type GenericInstanceKey = (TypeId, Vec<SemTy>);

/// Collects every `GenericInstance` appearing in field/method signatures.
pub fn collect_generic_instances(
    table: &SymbolTable,
    expr_types: &HashMap<lumina_diag::Span, SemTy>,
) -> HashSet<GenericInstanceKey> {
    let mut out = HashSet::new();
    // Instantiations often appear only in local variable expressions, which
    // live in `expr_types` rather than in declared field/method signatures.
    for ty in expr_types.values() {
        collect_in_sem_ty(ty, &mut out);
    }
    for info in &table.types {
        for field in info.members.fields.values() {
            collect_in_sem_ty(&field.ty, &mut out);
        }
        for methods in info.members.methods.values() {
            for method in methods {
                for (_, ty) in &method.params {
                    collect_in_sem_ty(ty, &mut out);
                }
                collect_in_sem_ty(&method.ret, &mut out);
            }
        }
        for constraint in &info.where_constraints {
            for clause in &constraint.constraints {
                if let lumina_sema::SemWhereConstraint::Type(ty) = clause {
                    collect_in_sem_ty(ty, &mut out);
                }
            }
        }
    }
    out
}

fn collect_in_sem_ty(ty: &SemTy, out: &mut HashSet<GenericInstanceKey>) {
    match ty {
        SemTy::GenericInstance(id, args) => {
            out.insert((*id, args.clone()));
            for arg in args {
                collect_in_sem_ty(arg, out);
            }
        }
        SemTy::Array(inner) | SemTy::Nullable(inner) => collect_in_sem_ty(inner, out),
        SemTy::Function { params, ret } => {
            for param in params {
                collect_in_sem_ty(param, out);
            }
            collect_in_sem_ty(ret, out);
        }
        SemTy::Tuple(items) => {
            for item in items {
                collect_in_sem_ty(item, out);
            }
        }
        _ => {}
    }
}

/// Mangles a generic instantiation name, e.g. `Box<int>` -> `Box__int`.
pub fn mangle_generic_name(base: &str, args: &[SemTy], table: &SymbolTable) -> String {
    let mut name = base.to_owned();
    for arg in args {
        name.push_str("__");
        name.push_str(&sem_ty_mangle(arg, table));
    }
    name
}

fn sem_ty_mangle(ty: &SemTy, table: &SymbolTable) -> String {
    match ty {
        SemTy::Int => "int".to_owned(),
        SemTy::Long => "long".to_owned(),
        SemTy::Float => "float".to_owned(),
        SemTy::Double => "double".to_owned(),
        SemTy::Bool => "bool".to_owned(),
        SemTy::Char => "char".to_owned(),
        SemTy::String => "string".to_owned(),
        SemTy::Object => "object".to_owned(),
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => table
            .types
            .get(id.0 as usize)
            .map_or_else(|| format!("type{}", id.0), |info| info.name.name.clone()),
        SemTy::GenericInstance(id, args) => mangle_generic_name(
            table
                .types
                .get(id.0 as usize)
                .map_or("Generic", |info| &info.name.name),
            args,
            table,
        ),
        SemTy::Nullable(inner) => format!("Nullable__{}", sem_ty_mangle(inner, table)),
        _ => "object".to_owned(),
    }
}

/// Substitutes generic parameters in a semantic type.
pub fn substitute_generic_params(ty: &SemTy, subst: &HashMap<String, SemTy>) -> SemTy {
    match ty {
        SemTy::GenericParam(name) => subst.get(name).cloned().unwrap_or_else(|| ty.clone()),
        SemTy::GenericInstance(id, args) => SemTy::GenericInstance(
            *id,
            args.iter()
                .map(|arg| substitute_generic_params(arg, subst))
                .collect(),
        ),
        SemTy::Array(inner) => SemTy::Array(Box::new(substitute_generic_params(inner, subst))),
        SemTy::Nullable(inner) => {
            SemTy::Nullable(Box::new(substitute_generic_params(inner, subst)))
        }
        SemTy::Function { params, ret } => SemTy::Function {
            params: params
                .iter()
                .map(|p| substitute_generic_params(p, subst))
                .collect(),
            ret: Box::new(substitute_generic_params(ret, subst)),
        },
        SemTy::Tuple(items) => SemTy::Tuple(
            items
                .iter()
                .map(|item| substitute_generic_params(item, subst))
                .collect(),
        ),
        _ => ty.clone(),
    }
}

/// Adds one `LirTypeInfo` (plus fields) per generic instantiation.
fn generate_monomorphized_types(
    table: &SymbolTable,
    program: &mut Program,
    expr_types: &HashMap<lumina_diag::Span, SemTy>,
) -> InstantiationMap {
    let mut instances: Vec<GenericInstanceKey> = collect_generic_instances(table, expr_types)
        .into_iter()
        .collect();
    // Process shallow instantiations first so nested ones can reuse mappings.
    instances.sort_by_key(|(_, args)| {
        args.iter()
            .map(|arg| matches!(arg, SemTy::GenericInstance(_, _)) as u32)
            .sum::<u32>()
    });

    let vtable_len = program
        .types
        .iter()
        .find(|ty| ty.builtin_kind.is_none())
        .map_or(0, |ty| ty.vtable.len());
    let mut map = HashMap::new();
    for (base_id, args) in instances {
        let base_info = &table.types[base_id.0 as usize];
        let mangled = mangle_generic_name(&base_info.name.name, &args, table);
        let new_type_id = program.types.len() as u32;

        // Fields: substitute generic params, append to program.fields.
        let subst: HashMap<String, SemTy> = base_info
            .generics
            .iter()
            .zip(args.iter())
            .map(|(param, arg)| (param.name.clone(), arg.clone()))
            .collect();
        let mut local_fields = Vec::new();
        let mut next_slot = 0u32;
        for field in base_info.members.fields.values() {
            if field.is_static {
                continue;
            }
            let field_ty = substitute_generic_params(&field.ty, &subst);
            let value_ty = sem_ty_to_value_type(&field_ty, field.span).unwrap_or(ValueType::Object);
            let global_idx = program.fields.len() as u32;
            program.fields.push(LirField {
                name: field.name.name.clone(),
                ty: value_ty,
                declaring_type: new_type_id,
                is_static: false,
                local_slot: next_slot,
            });
            local_fields.push(global_idx);
            next_slot += 1;
        }

        program.types.push(LirTypeInfo {
            name: mangled.clone(),
            short_name: mangled,
            parent: None,
            local_fields,
            total_field_count: next_slot,
            vtable: vec![u32::MAX; vtable_len],
            local_methods: Vec::new(),
            kind: LirTypeKind::Class,
            builtin_kind: None,
        });
        map.insert((base_id, args), new_type_id);
    }
    map
}

fn build_vtables(program: &mut Program, order: &[u32]) {
    let mut slots: HashMap<(String, Vec<ValueType>), u32> = HashMap::new();
    let mut next_slot = 0u32;
    for index in 0..program.methods.len() {
        let method = &program.methods[index];
        if method.is_static
            || method.is_ctor
            || method.is_dtor
            || program
                .types
                .get(method.declaring_type as usize)
                .is_some_and(|ty| ty.builtin_kind.is_some())
        {
            continue;
        }
        let key = (method.name.clone(), method.param_tys.clone());
        let slot = if let Some(slot) = slots.get(&key) {
            *slot
        } else {
            let slot = next_slot;
            next_slot += 1;
            slots.insert(key, slot);
            slot
        };
        program.methods[index].slot = Some(slot);
    }
    let total = next_slot as usize;
    for &type_idx in order {
        if program.types[type_idx as usize].builtin_kind.is_some() {
            program.types[type_idx as usize].vtable.clear();
            continue;
        }
        let parent = program.types[type_idx as usize].parent;
        let mut vtable = parent
            .map(|idx| program.types[idx as usize].vtable.clone())
            .unwrap_or_default();
        vtable.resize(total, u32::MAX);
        for &method_idx in &program.types[type_idx as usize].local_methods {
            if let Some(slot) = program
                .methods
                .get(method_idx as usize)
                .and_then(|m| m.slot)
            {
                if (slot as usize) < vtable.len() {
                    vtable[slot as usize] = method_idx;
                }
            }
        }
        program.types[type_idx as usize].vtable = vtable;
    }
}

fn topological_types(types: &[LirTypeInfo]) -> Vec<u32> {
    let mut order = Vec::new();
    let mut visited = HashSet::new();
    for index in 0..types.len() {
        visit_type(index as u32, types, &mut visited, &mut order);
    }
    order
}

fn visit_type(index: u32, types: &[LirTypeInfo], visited: &mut HashSet<u32>, order: &mut Vec<u32>) {
    if !visited.insert(index) {
        return;
    }
    if let Some(parent) = types.get(index as usize).and_then(|ty| ty.parent) {
        visit_type(parent, types, visited, order);
    }
    order.push(index);
}

fn value_type_of(ty: &lumina_sema::SemTy) -> ValueType {
    sem_ty_to_value_type(ty, dummy_span()).unwrap_or(ValueType::Object)
}

fn dummy_span() -> Span {
    Span {
        file: FileId(0),
        start: 0,
        end: 0,
    }
}

fn method_display_name(name: &MethodName) -> String {
    match name {
        MethodName::Constructor => "_init".to_owned(),
        MethodName::Destructor => "_destroy".to_owned(),
        MethodName::Named(ident) => ident.name.clone(),
        MethodName::Operator(op) => operator_display_name(op).to_owned(),
    }
}

fn operator_display_name(op: &OperatorKind) -> &'static str {
    match op {
        OperatorKind::Plus => "+",
        OperatorKind::Minus | OperatorKind::UnaryMinus => "-",
        OperatorKind::Star => "*",
        OperatorKind::Slash => "/",
        OperatorKind::Percent => "%",
        OperatorKind::EqEq => "==",
        OperatorKind::NotEq => "!=",
        OperatorKind::Lt => "<",
        OperatorKind::Gt => ">",
        OperatorKind::Le => "<=",
        OperatorKind::Ge => ">=",
        OperatorKind::Index => "[]",
    }
}
