//! ECMA-335 metadata generation backed by `windows-metadata`.

use lumina_ast::MethodName;
use lumina_lir::{LirMethod, Program, ValueType};
use lumina_sema::{FieldInfo, MethodInfo, SemTy, SymbolTable};
use object::{Object, ObjectSection};
use windows_metadata::writer::{self, MemberRefParent, TypeDefOrRef};
use windows_metadata::{
    FieldAttributes, MethodAttributes, MethodImplAttributes, Signature, Type, TypeAttributes,
};

use crate::{CodegenError, HOSTMETA_SECTION};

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

/// Standard-library binding of a generated assembly.
///
/// When present, the first `stdlib_count` entries of `program.types` are treated
/// as declarations of the `Lumina.Runtime` assembly: they become `TypeRef`s plus
/// `MemberRef`s instead of `TypeDef`s.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeBinding<'a> {
    /// Number of injected standard-library types at the start of `program.types`.
    pub stdlib_count: usize,
    /// The embedded `Lumina.Runtime` metadata image from `luminart.dll`.
    pub metadata: &'a [u8],
}

/// Generates the `.text` section bytes (CLI header + metadata streams) for `program`.
///
/// `windows-metadata` emits a complete PE; this extracts its single `.text`
/// section, which contains the COR20 header followed immediately by the BSJB
/// metadata root.
pub fn build_managed_text(
    program: &Program,
    asm: &AssemblyInfo,
    runtime: Option<&RuntimeBinding<'_>>,
) -> Result<Vec<u8>, CodegenError> {
    let mut file = writer::File::new(&asm.name);
    let stdlib_count = runtime.map_or(0, |binding| binding.stdlib_count.min(program.types.len()));
    if let Some(binding) = runtime {
        // With a reference index the writer scopes `TypeRef`s to the assembly
        // that declares them, which produces the `Lumina.Runtime` AssemblyRef.
        let reader =
            windows_metadata::reader::File::new(binding.metadata.to_vec()).ok_or_else(|| {
                CodegenError::Container("cannot read Lumina.Runtime metadata".to_owned())
            })?;
        file.set_reference(windows_metadata::reader::Index::new(vec![reader]));
    }
    let object_ref = file.TypeRef("System", "Object");

    // `writer::File::new` already emitted `<Module>` as TypeDef row 1.
    // TypeDef.MethodList/FieldList are recorded at creation time, so fields and
    // methods must be appended before creating the next TypeDef.
    for (type_index, ty) in program.types.iter().enumerate() {
        let (namespace, short) = split_full_name(&ty.name);
        let short = if short.is_empty() { &ty.short_name } else { short };
        if type_index < stdlib_count {
            let type_ref = file.TypeRef(namespace, short);
            for method in program
                .methods
                .iter()
                .filter(|m| m.declaring_type == type_index as u32)
            {
                let _ = file.MemberRef(
                    method_short_name(&method.name),
                    &method_signature(method),
                    MemberRefParent::TypeRef(type_ref),
                );
            }
            continue;
        }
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
    let mut managed = extract_managed_text(&pe, asm)?;
    if let Some(binding) = runtime {
        if let Some(version) = runtime_assembly_version(binding.metadata) {
            patch_runtime_assembly_ref(&mut managed, version)?;
        }
    }
    Ok(managed)
}

/// Extracts the CLI header and metadata streams from a `windows-metadata` PE.
///
/// The assembly identity and metadata root version are rewritten in place.
fn extract_managed_text(pe: &[u8], asm: &AssemblyInfo) -> Result<Vec<u8>, CodegenError> {
    let parsed = object::File::parse(pe)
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

/// Reads the four-part version from the `Assembly` row of a metadata image.
///
/// `windows-metadata` stamps every `Assembly` row with `HashAlgId = 0x00008004`,
/// a unique byte pattern used here to locate it.
fn runtime_assembly_version(metadata: &[u8]) -> Option<[u16; 4]> {
    const HASH_ALG_ID: [u8; 4] = [0x04, 0x80, 0x00, 0x00];
    let root = metadata.windows(4).position(|window| window == b"BSJB")?;
    let offset = metadata[root..]
        .windows(4)
        .position(|window| window == HASH_ALG_ID)?
        + root;
    let mut version = [0u16; 4];
    for (index, part) in version.iter_mut().enumerate() {
        let at = offset + 4 + index * 2;
        *part = u16::from_le_bytes(metadata.get(at..at + 2)?.try_into().ok()?);
    }
    Some(version)
}

fn read_index(bytes: &[u8], at: usize, width: usize) -> Option<usize> {
    match width {
        2 => Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as usize),
        4 => Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize),
        _ => None,
    }
}

/// Rewrites the `Lumina.Runtime` AssemblyRef version and clears its WinRT flag.
///
/// The writer stamps extra AssemblyRefs with version `0xFFFF` and
/// `AssemblyFlags::WindowsRuntime`; a .NET Framework reference needs a real
/// version and zeroed flags. Nothing is patched when the row is absent.
fn patch_runtime_assembly_ref(metadata: &mut [u8], version: [u16; 4]) -> Result<(), CodegenError> {
    const RUNTIME_NAME: &[u8] = b"Lumina.Runtime\0";
    let missing = |what: &str| CodegenError::Container(format!("metadata {what} not found"));
    let root = metadata
        .windows(4)
        .position(|window| window == b"BSJB")
        .ok_or_else(|| missing("root"))?;
    let metadata = &mut metadata[root..];
    let version_len = u32::from_le_bytes(
        metadata
            .get(12..16)
            .ok_or_else(|| missing("version length"))?
            .try_into()
            .map_err(|_| missing("version length"))?,
    ) as usize;
    let base = 16 + align4(version_len);
    let stream_count = u16::from_le_bytes([metadata[base + 2], metadata[base + 3]]) as usize;
    let mut at = base + 4;
    let mut tilde = None;
    let mut strings = None;
    for _ in 0..stream_count {
        let offset = u32::from_le_bytes(
            metadata
                .get(at..at + 4)
                .ok_or_else(|| missing("stream offset"))?
                .try_into()
                .map_err(|_| missing("stream offset"))?,
        ) as usize;
        let name_end = metadata[at + 8..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| at + 8 + position)
            .ok_or_else(|| missing("stream name"))?;
        match &metadata[at + 8..name_end] {
            b"#~" => tilde = Some(offset),
            b"#Strings" => strings = Some(offset),
            _ => {}
        }
        at = align4(name_end + 1);
    }
    let (tilde, strings) = match (tilde, strings) {
        (Some(tilde), Some(strings)) => (tilde, strings),
        _ => return Ok(()),
    };
    // The AssemblyRef `Name` column holds the offset of the name in `#Strings`.
    let name_offset = metadata
        .windows(RUNTIME_NAME.len())
        .position(|window| window == RUNTIME_NAME)
        .ok_or_else(|| missing("Lumina.Runtime name"))?;
    let name_index = u32::try_from(name_offset.saturating_sub(strings))
        .map_err(|_| missing("Lumina.Runtime name index"))? as usize;

    let heap_sizes = metadata[tilde + 6];
    let string_width = if heap_sizes & 0x01 != 0 { 4 } else { 2 };
    let blob_width = if heap_sizes & 0x04 != 0 { 4 } else { 2 };
    // 4x u16 version, u32 flags, then PublicKeyOrToken/Name/Culture/HashValue.
    let row_width = 12 + blob_width + string_width + string_width + blob_width;
    // `File::new` writes `mscorlib 4.0.0.0` with zeroed flags as the first
    // AssemblyRef row, so its 12-byte prefix anchors the table without having to
    // compute the width of every preceding table.
    const MSCORLIB_ROW: [u8; 12] = [4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    for anchor in 0..metadata.len().saturating_sub(MSCORLIB_ROW.len()) {
        if metadata[anchor..anchor + MSCORLIB_ROW.len()] != MSCORLIB_ROW {
            continue;
        }
        let start = anchor + row_width;
        let name_at = start + 12 + blob_width;
        if read_index(metadata, name_at, string_width) != Some(name_index) {
            continue;
        }
        for (index, part) in version.iter().enumerate() {
            let at = start + index * 2;
            metadata[at..at + 2].copy_from_slice(&part.to_le_bytes());
        }
        metadata[start + 8..start + 12].copy_from_slice(&0u32.to_le_bytes());
        return Ok(());
    }
    Ok(())
}

/// Maps a semantic type to a `windows-metadata` signature type.
///
/// Reference types and generic parameters become `Object`; the runtime only
/// needs the value-type distinction for signatures it never executes.
fn map_sem_ty(ty: &SemTy) -> Type {
    match ty {
        SemTy::Bool => Type::Bool,
        SemTy::Int => Type::I32,
        SemTy::Long => Type::I64,
        SemTy::Float => Type::F32,
        SemTy::Double => Type::F64,
        SemTy::Char => Type::Char,
        SemTy::String => Type::String,
        _ => Type::Object,
    }
}

/// Returns the ECMA-335 name of a declared method.
fn sem_method_name(name: &MethodName) -> String {
    match name {
        MethodName::Constructor => ".ctor".to_owned(),
        MethodName::Destructor => "Finalize".to_owned(),
        MethodName::Named(ident) => ident.name.clone(),
        MethodName::Operator(op) => operator_method_name(op).to_owned(),
    }
}

/// Returns the ECMA-335 name of an overloaded operator.
fn operator_method_name(op: &lumina_ast::OperatorKind) -> &'static str {
    use lumina_ast::OperatorKind;
    match op {
        OperatorKind::Plus => "op_Addition",
        OperatorKind::Minus => "op_Subtraction",
        OperatorKind::Star => "op_Multiply",
        OperatorKind::Slash => "op_Division",
        OperatorKind::Percent => "op_Modulus",
        OperatorKind::EqEq => "op_Equality",
        OperatorKind::NotEq => "op_Inequality",
        OperatorKind::Lt => "op_LessThan",
        OperatorKind::Gt => "op_GreaterThan",
        OperatorKind::Le => "op_LessThanOrEqual",
        OperatorKind::Ge => "op_GreaterThanOrEqual",
        OperatorKind::Index => "op_Index",
        OperatorKind::UnaryMinus => "op_UnaryNegation",
    }
}

/// Serializes `(method_token, host_name)` bindings into the `.hostmeta` payload.
fn build_hostmeta(bindings: &[(u32, String)]) -> Result<Vec<u8>, CodegenError> {
    let mut out = Vec::new();
    out.extend_from_slice(b"LHOST");
    let count = u32::try_from(bindings.len())
        .map_err(|_| CodegenError::Container("too many host bindings".to_owned()))?;
    out.extend_from_slice(&count.to_le_bytes());
    for (token, name) in bindings {
        out.extend_from_slice(&token.to_le_bytes());
        let len = u32::try_from(name.len())
            .map_err(|_| CodegenError::Container("host name too long".to_owned()))?;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    Ok(out)
}

fn method_signature_of(method: &MethodInfo) -> Signature {
    Signature {
        // Default has HASTHIS; clear it for static methods.
        flags: if method.is_static {
            Default::default()
        } else {
            windows_metadata::MethodCallAttributes::HASTHIS
        },
        return_type: if method.ret == SemTy::Void {
            Type::Void
        } else {
            map_sem_ty(&method.ret)
        },
        types: method.params.iter().map(|(_, ty)| map_sem_ty(ty)).collect(),
    }
}

fn method_flags(method: &MethodInfo) -> MethodAttributes {
    if method.is_static {
        MethodAttributes::Public | MethodAttributes::Static
    } else {
        MethodAttributes::Public
    }
}

fn field_flags(field: &FieldInfo) -> FieldAttributes {
    if field.is_static {
        FieldAttributes::Public | FieldAttributes::Static
    } else {
        FieldAttributes::Public
    }
}

/// Generates the `Lumina.Runtime` assembly image embedded in `luminart.dll`.
///
/// The image holds one `TypeDef` per standard-library type and one `MethodDef`
/// per method (RVA 0, `Runtime` implementation), plus a `.hostmeta` section
/// mapping `@host` method tokens to their host function names. It is a complete
/// managed PE so hosts can read it with a regular metadata reader.
pub fn build_runtime_dll_metadata(
    table: &SymbolTable,
    asm: &AssemblyInfo,
) -> Result<Vec<u8>, CodegenError> {
    let mut file = writer::File::new(&asm.name);
    let object_ref = file.TypeRef("System", "Object");
    let mut bindings: Vec<(u32, String)> = Vec::new();
    // `File::new` adds no MethodDef, so rows are assigned in creation order and
    // the token of the next created method is `0x06000000 | (row + 1)`.
    let mut method_rows: u32 = 0;

    // TypeDef.MethodList/FieldList are recorded when the row is created, so the
    // members of a type must be appended before the next TypeDef is created.
    for info in &table.types {
        let (namespace, short) = split_full_name(&info.full_name);
        let short = if short.is_empty() {
            info.name.name.as_str()
        } else {
            short
        };
        let _type_def = file.TypeDef(
            namespace,
            short,
            TypeDefOrRef::TypeRef(object_ref),
            TypeAttributes::Public,
        );

        let mut fields: Vec<&FieldInfo> = info.members.fields.values().collect();
        fields.sort_by_key(|field| field.global_field_idx);
        for field in fields {
            let _ = file.Field(&field.name.name, &map_sem_ty(&field.ty), field_flags(field));
        }

        let mut methods: Vec<&MethodInfo> = info.members.methods.values().flatten().collect();
        methods.sort_by_key(|method| method.flat_index);
        for method in methods {
            let _method_def = file.MethodDef(
                &sem_method_name(&method.name),
                &method_signature_of(method),
                method_flags(method),
                MethodImplAttributes::Runtime,
            );
            method_rows = method_rows
                .checked_add(1)
                .ok_or_else(|| CodegenError::Container("too many methods".to_owned()))?;
            if let Some(host) = &method.host_fn_name {
                bindings.push((0x0600_0000 | method_rows, host.clone()));
            }
        }
    }

    let pe = file.into_stream();
    let managed = extract_managed_text(&pe, asm)?;
    let hostmeta = build_hostmeta(&bindings)?;
    crate::pe::build_managed_image(&managed, &[(HOSTMETA_SECTION, &hostmeta)])
}
