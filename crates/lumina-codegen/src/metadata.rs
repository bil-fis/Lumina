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

/// Identity metadata for the generated .NET assembly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssemblyInfo {
    /// Assembly simple name (also used as the Module name).
    pub name: String,
    /// Four-part assembly version.
    pub version: [u16; 4],
}

impl Default for AssemblyInfo {
    fn default() -> Self {
        Self {
            name: "app".to_owned(),
            version: [0, 0, 0, 0],
        }
    }
}

/// Patches the single Assembly row's version fields in a BSJB metadata stream.
///
/// `windows-metadata` writes one Assembly row with `HashAlgId = 0x00008004`
/// (a unique byte pattern in the stream) and version `0xFFFF`. The four u16
/// version fields live at `hash_offset + 4`, followed by the Assembly flags.
fn patch_assembly_version(metadata: &mut [u8], version: [u16; 4]) -> Result<(), CodegenError> {
    const HASH_ALG_ID: [u8; 4] = [0x04, 0x80, 0x00, 0x00];
    let offset = metadata
        .windows(4)
        .position(|window| window == HASH_ALG_ID)
        .ok_or_else(|| CodegenError::Container("Assembly row not found in metadata".to_owned()))?;
    for (index, part) in version.iter().enumerate() {
        let at = offset + 4 + index * 2;
        if at + 2 > metadata.len() {
            return Err(CodegenError::Container(
                "Assembly version field out of bounds".to_owned(),
            ));
        }
        metadata[at..at + 2].copy_from_slice(&part.to_le_bytes());
    }
    // The writer stamps the Assembly row as a WinRT assembly; a .NET Framework
    // assembly leaves the flags zeroed.
    let flags_at = offset + 12;
    if flags_at + 4 > metadata.len() {
        return Err(CodegenError::Container(
            "Assembly flags field out of bounds".to_owned(),
        ));
    }
    metadata[flags_at..flags_at + 4].copy_from_slice(&0u32.to_le_bytes());
    Ok(())
}

/// Version string written into the metadata root.
///
/// `windows-metadata` writes the WinRT marker (`WindowsRuntime 1.4`), which
/// makes dnSpy and dotPeek report a Windows Runtime assembly. The framework
/// marker is what identifies the target as .NET Framework 4.x.
const TARGET_FRAMEWORK: &str = ".NETFramework,Version=v4.0";

/// Size of the CLI header (COR20) that precedes the metadata root in `.text`.
const CLI_HEADER_SIZE: usize = 72;

fn align4(value: usize) -> usize {
    (value + 3) & !3
}

/// Replaces the metadata root version string, keeping every stream reachable.
///
/// Stream offsets are relative to the metadata root, so changing the length of
/// the version field shifts all of them by the same delta.
fn rewrite_target_framework(metadata: &mut Vec<u8>) -> Result<(), CodegenError> {
    if metadata.len() < 20 || &metadata[..4] != b"BSJB" {
        return Err(CodegenError::Container(
            "metadata root not found in .text".to_owned(),
        ));
    }
    let old_len = u32::from_le_bytes(
        metadata[12..16]
            .try_into()
            .map_err(|_| CodegenError::Container("metadata version length missing".to_owned()))?,
    ) as usize;
    let old_field = align4(old_len);
    let new_field = align4(TARGET_FRAMEWORK.len() + 1);
    let delta = new_field as i64 - old_field as i64;

    let mut out = Vec::with_capacity(metadata.len() + new_field.abs_diff(old_field));
    out.extend_from_slice(&metadata[..12]);
    // The length field covers the padded field, as Roslyn does.
    out.extend_from_slice(&(new_field as u32).to_le_bytes());
    out.extend_from_slice(TARGET_FRAMEWORK.as_bytes());
    out.push(0);
    out.resize(16 + new_field, 0);

    let rest_start = 16 + old_field;
    if metadata.len() < rest_start + 4 {
        return Err(CodegenError::Container(
            "metadata version field out of bounds".to_owned(),
        ));
    }
    out.extend_from_slice(&metadata[rest_start..]);

    // magic(4) + major(2) + minor(2) + reserved(4) + length(4) + version field,
    // then `Flags` (u16) and `StreamCount` (u16) before the stream headers.
    let base = 16 + new_field;
    let stream_count = u16::from_le_bytes([out[base + 2], out[base + 3]]) as usize;
    let mut at = base + 4;
    for _ in 0..stream_count {
        if at + 8 > out.len() {
            return Err(CodegenError::Container(
                "metadata stream header out of bounds".to_owned(),
            ));
        }
        let offset = u32::from_le_bytes(
            out[at..at + 4]
                .try_into()
                .map_err(|_| CodegenError::Container("stream offset missing".to_owned()))?,
        );
        let shifted = i64::from(offset) + delta;
        if !(0..=i64::from(u32::MAX)).contains(&shifted) {
            return Err(CodegenError::Container(
                "metadata stream offset out of range".to_owned(),
            ));
        }
        out[at..at + 4].copy_from_slice(&(shifted as u32).to_le_bytes());
        let name_end = out[at + 8..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| at + 8 + position)
            .ok_or_else(|| CodegenError::Container("unterminated stream name".to_owned()))?;
        at = align4(name_end + 1);
    }

    *metadata = out;
    Ok(())
}


/// Generates the `.text` section bytes (CLI header + metadata streams) for `program`.
///
/// `windows-metadata` emits a complete PE; this extracts its single `.text`
/// section, which contains the COR20 header followed immediately by the BSJB
/// metadata root.
pub fn build_managed_text(
    program: &Program,
    asm: &AssemblyInfo,
) -> Result<Vec<u8>, CodegenError> {
    let mut file = writer::File::new(&asm.name);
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
    let mut managed = text
        .data()
        .map_err(|e| CodegenError::Container(format!("read .text data: {e}")))?
        .to_vec();
    // CLI header is 72 bytes; metadata root follows immediately.
    if managed.len() > CLI_HEADER_SIZE {
        let mut metadata = managed.split_off(CLI_HEADER_SIZE);
        let original_len = metadata.len();
        rewrite_target_framework(&mut metadata)?;
        patch_assembly_version(&mut metadata, asm.version)?;
        // COR20 `MetaData.Size` (offset 12) must cover the rewritten root.
        let size =
            u32::from_le_bytes(managed[12..16].try_into().map_err(|_| {
                CodegenError::Container("CLI header metadata size missing".to_owned())
            })?) as usize
                + (metadata.len() - original_len);
        if size > u32::MAX as usize {
            return Err(CodegenError::Container(
                "metadata size out of range".to_owned(),
            ));
        }
        managed[12..16].copy_from_slice(&(size as u32).to_le_bytes());
        managed.extend_from_slice(&metadata);
    }
    Ok(managed)
}
