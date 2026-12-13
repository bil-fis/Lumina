//! ECMA-335 metadata generation backed by `windows-metadata`.

use lumina_lir::{LirMethod, Program, ValueType};
use object::{Object, ObjectSection};
use windows_metadata::writer::{self, TypeDefOrRef};
use windows_metadata::{
    FieldAttributes, MethodAttributes, MethodImplAttributes, Signature, Type, TypeAttributes,
};

use crate::CodegenError;

/// Splits a full type name into `(namespace, short_name)`.
fn split_full_name(full: &str) -> (&str, &str) {
    match full.rsplit_once('.') {
        Some((namespace, name)) => (namespace, name),
        None => ("", full),
    }
}

/// Maps a LIR value type to a `windows-metadata` signature type.
fn map_value_type(ty: &ValueType) -> Type {
    match ty {
        ValueType::Bool => Type::Bool,
        ValueType::Int => Type::I32,
        ValueType::Long => Type::I64,
        ValueType::Float => Type::F32,
        ValueType::Double => Type::F64,
        ValueType::Char => Type::Char,
        ValueType::String => Type::String,
        ValueType::Object | ValueType::Type(_) => Type::Object,
    }
}

/// Builds a method signature from a LIR method declaration.
fn method_signature(method: &LirMethod) -> Signature {
    Signature {
        // Default has HASTHIS; clear it for static methods.
        flags: if method.is_static {
            Default::default()
        } else {
            windows_metadata::MethodCallAttributes::HASTHIS
        },
        return_type: method
            .return_ty
            .as_ref()
            .map_or(Type::Void, map_value_type),
        types: method.param_tys.iter().map(map_value_type).collect(),
    }
}

fn method_short_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

/// Generates the `.text` section bytes (CLI header + metadata streams) for `program`.
///
/// `windows-metadata` emits a complete PE; this extracts its single `.text`
/// section, which contains the COR20 header followed immediately by the BSJB
/// metadata root.
pub fn build_managed_text(program: &Program) -> Result<Vec<u8>, CodegenError> {
    let mut file = writer::File::new("app");
    let object_ref = file.TypeRef("System", "Object");

    // `writer::File::new` already emitted `<Module>` as TypeDef row 1.
    // TypeDef.MethodList/FieldList are recorded at creation time, so fields and
    // methods must be appended before creating the next TypeDef.
    for (type_index, ty) in program.types.iter().enumerate() {
        let (namespace, short) = split_full_name(&ty.name);
        let short = if short.is_empty() { &ty.short_name } else { short };
        let _type_def = file.TypeDef(
            namespace,
            short,
            TypeDefOrRef::TypeRef(object_ref),
            TypeAttributes::Public,
        );

        for &field_index in &ty.local_fields {
            let field = program.fields.get(field_index as usize).ok_or_else(|| {
                CodegenError::Container(format!("field index {field_index} out of range"))
            })?;
            let flags = if field.is_static {
                FieldAttributes::Public | FieldAttributes::Static
            } else {
                FieldAttributes::Public
            };
            let _ = file.Field(&field.name, &map_value_type(&field.ty), flags);
        }

        for method in program
            .methods
            .iter()
            .filter(|m| m.declaring_type == type_index as u32)
        {
            let flags = if method.is_static {
                MethodAttributes::Public | MethodAttributes::Static
            } else {
                MethodAttributes::Public
            };
            let _method_def = file.MethodDef(
                method_short_name(&method.name),
                &method_signature(method),
                flags,
                MethodImplAttributes::Runtime,
            );
        }
    }

    let pe = file.into_stream();
    let parsed = object::File::parse(&pe[..])
        .map_err(|e| CodegenError::Container(format!("parse generated PE: {e}")))?;
    let text = parsed
        .section_by_name(".text")
        .ok_or_else(|| CodegenError::Container("generated PE has no .text section".to_owned()))?;
    Ok(text
        .data()
        .map_err(|e| CodegenError::Container(format!("read .text data: {e}")))?
        .to_vec())
}
