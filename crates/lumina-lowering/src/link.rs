use std::collections::{HashMap, HashSet};

use lumina_ast::{MethodName, OperatorKind};
use lumina_diag::{Diagnostic, FileId, Span};
use lumina_lir::{
    BuiltinKind, HostFnMeta, LirField, LirMethod, LirTypeInfo, LirTypeKind, Program, ValueType,
};
use lumina_sema::{StdlibInfo, SymbolTable};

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

/// Builds type/field/method metadata for a program without emitting chunks.
pub fn build_program_metadata(
    table: &SymbolTable,
    stdlib: Option<&StdlibInfo>,
) -> (Program, Vec<Diagnostic>) {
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
    let mut program = Program {
        chunks: Vec::new(),
        entry: None,
        types: Vec::new(),
        fields: Vec::new(),
        methods: Vec::new(),
        host_functions,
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

    (program, diags)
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
