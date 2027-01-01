use std::collections::HashSet;

use lumina_ast::MethodName;
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::table::{MethodInfo, PropertyInfo, SymbolTable, TypeInfo, TypeKind};
use crate::ty::{SemTy, TypeId};

#[derive(Clone)]
struct RequiredMethod {
    iface_id: TypeId,
    name: MethodName,
    params: Vec<SemTy>,
    ret: SemTy,
    span: Span,
}

#[derive(Clone)]
struct RequiredProperty {
    iface_id: TypeId,
    name: String,
    ty: SemTy,
    has_getter: bool,
    has_setter: bool,
    span: Span,
}

/// Checks that concrete classes implement the interfaces they inherit.
pub fn check_interface_implementation(table: &SymbolTable, diags: &mut Vec<Diagnostic>) {
    for index in 0..table.types.len() {
        let info = table.types[index].clone();
        if info.kind != TypeKind::Class {
            continue;
        }

        let interfaces = required_interfaces(table, &info);
        let mut required_methods = Vec::new();
        let mut required_properties = Vec::new();
        for iface_id in interfaces {
            let Some(iface) = table.types.get(iface_id.0 as usize) else {
                continue;
            };
            for methods in iface.members.methods.values() {
                for method in methods {
                    if matches!(
                        method.name,
                        MethodName::Constructor | MethodName::Destructor
                    ) {
                        continue;
                    }
                    required_methods.push(RequiredMethod {
                        iface_id,
                        name: method.name.clone(),
                        params: method.params.iter().map(|(_, ty)| ty.clone()).collect(),
                        ret: method.ret.clone(),
                        span: method.span,
                    });
                }
            }
            for property in iface.members.properties.values() {
                required_properties.push(RequiredProperty {
                    iface_id,
                    name: property.name.name.clone(),
                    ty: property.ty.clone(),
                    has_getter: property.has_getter,
                    has_setter: property.has_setter,
                    span: property.span,
                });
            }
        }

        let methods = collect_class_methods(table, info.id);
        let properties = collect_class_properties(table, info.id);

        for required in required_methods {
            if method_is_satisfied(&required, &methods) {
                continue;
            }
            let iface_name = type_name(table, required.iface_id);
            error(
                diags,
                "LUM0520",
                format!(
                    "missing implementation for `{}::{}` in `{}`",
                    iface_name,
                    method_display(&required.name),
                    info.name.name
                ),
                required.span,
            );
        }

        for required in required_properties {
            if property_is_satisfied(&required, &properties) {
                continue;
            }
            let iface_name = type_name(table, required.iface_id);
            error(
                diags,
                "LUM0520",
                format!(
                    "missing implementation for `{}::{}` in `{}`",
                    iface_name, required.name, info.name.name
                ),
                required.span,
            );
        }
    }
}

/// Collects all methods available to `id`, including inherited class methods.
pub fn collect_class_methods(table: &SymbolTable, id: TypeId) -> Vec<&MethodInfo> {
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    collect_class_methods_inner(table, id, &mut visited, &mut result);
    result
}

fn collect_class_methods_inner<'a>(
    table: &'a SymbolTable,
    id: TypeId,
    visited: &mut HashSet<TypeId>,
    result: &mut Vec<&'a MethodInfo>,
) {
    if !visited.insert(id) {
        return;
    }
    let Some(info) = table.types.get(id.0 as usize) else {
        return;
    };
    result.extend(info.members.methods.values().flatten());
    for parent in class_parent_ids(info) {
        collect_class_methods_inner(table, parent, visited, result);
    }
}

/// Collects all properties available to `id`, including inherited class properties.
pub fn collect_class_properties(table: &SymbolTable, id: TypeId) -> Vec<&PropertyInfo> {
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    collect_class_properties_inner(table, id, &mut visited, &mut result);
    result
}

fn collect_class_properties_inner<'a>(
    table: &'a SymbolTable,
    id: TypeId,
    visited: &mut HashSet<TypeId>,
    result: &mut Vec<&'a PropertyInfo>,
) {
    if !visited.insert(id) {
        return;
    }
    let Some(info) = table.types.get(id.0 as usize) else {
        return;
    };
    result.extend(info.members.properties.values());
    for parent in class_parent_ids(info) {
        collect_class_properties_inner(table, parent, visited, result);
    }
}

fn class_parent_ids(info: &TypeInfo) -> Vec<TypeId> {
    info.extends_resolved
        .iter()
        .filter_map(|extend| match extend.ty {
            SemTy::Class(id) => Some(id),
            _ => None,
        })
        .collect()
}

fn required_interfaces(table: &SymbolTable, info: &TypeInfo) -> Vec<TypeId> {
    let mut result = HashSet::new();
    let mut stack: Vec<TypeId> = info
        .extends_resolved
        .iter()
        .filter_map(|extend| match extend.ty {
            SemTy::Interface(id) => Some(id),
            _ => None,
        })
        .collect();

    while let Some(id) = stack.pop() {
        if !result.insert(id) {
            continue;
        }
        if let Some(iface) = table.types.get(id.0 as usize) {
            for extend in &iface.extends_resolved {
                if let SemTy::Interface(parent) = extend.ty {
                    stack.push(parent);
                }
            }
        }
    }

    let mut result: Vec<TypeId> = result.into_iter().collect();
    result.sort_by_key(|id| id.0);
    result
}

fn method_is_satisfied(required: &RequiredMethod, methods: &[&MethodInfo]) -> bool {
    if required.params.iter().any(SemTy::is_error) || required.ret.is_error() {
        return true;
    }
    methods.iter().any(|method| {
        if method.params.iter().any(|(_, ty)| ty.is_error()) || method.ret.is_error() {
            return false;
        }
        if !method_name_eq(&method.name, &required.name) {
            return false;
        }
        let params: Vec<SemTy> = method.params.iter().map(|(_, ty)| ty.clone()).collect();
        if params != required.params || method.ret != required.ret {
            return false;
        }
        match method.explicit_interface {
            None => true,
            Some(SemTy::Interface(id)) => id == required.iface_id,
            _ => false,
        }
    })
}

fn property_is_satisfied(required: &RequiredProperty, properties: &[&PropertyInfo]) -> bool {
    if required.ty.is_error() {
        return true;
    }
    properties.iter().any(|property| {
        if property.ty.is_error() {
            return false;
        }
        property.name.name == required.name
            && property.ty == required.ty
            && (!required.has_getter || property.has_getter)
            && (!required.has_setter || property.has_setter)
    })
}

fn method_name_eq(left: &MethodName, right: &MethodName) -> bool {
    match (left, right) {
        (MethodName::Named(a), MethodName::Named(b)) => a.name == b.name,
        (a, b) => format!("{a:?}") == format!("{b:?}"),
    }
}

fn method_display(name: &MethodName) -> String {
    match name {
        MethodName::Named(ident) => ident.name.clone(),
        other => format!("{other:?}"),
    }
}

fn type_name(table: &SymbolTable, id: TypeId) -> String {
    table
        .types
        .get(id.0 as usize)
        .map(|info| info.name.name.clone())
        .unwrap_or_else(|| "<unknown>".to_owned())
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
