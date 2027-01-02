//! Compiler identity embedded in built Lumina executables.
//!
//! The payload is stored as a custom `RT_LUMINAC` resource inside the PE
//! `.rsrc` section (rather than an extra PE section), keeping the section
//! count at the bootstrap template's baseline. It carries a plain-ASCII
//! compiler signature (visible to `strings`, resource inspectors and custom
//! TrID / DetectItEasy signatures) followed by structured key/value metadata.
//! Unlike a CLR header, it never causes Windows to load the .NET runtime.

use crate::CodegenError;

/// Custom Win32 resource type ID for the Lumina compiler metadata resource.
pub const COMPILER_INFO_RESOURCE_ID: u32 = 0x8001;

/// Magic prefix of the compiler metadata payload.
pub const COMPILER_INFO_MAGIC: &[u8; 4] = b"LUMC";

/// Current `.luminac` payload format version.
pub const COMPILER_INFO_VERSION: u8 = 1;

/// Compiler identity collected at build time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompilerInfo<'a> {
    /// Compiler version (`CARGO_PKG_VERSION`).
    pub version: &'a str,
    /// Short git commit of the compiler, or `"unknown"`.
    pub commit: &'a str,
    /// Whether the compiler worktree was dirty at build time.
    pub dirty: bool,
    /// Build host triple-like string (`os-arch`).
    pub host: &'a str,
    /// Build timestamp as Unix epoch seconds.
    pub timestamp: u64,
    /// Execution tier baked into the build (`0` = interp, `1` = jit, `2` = auto).
    pub tier: u8,
    /// LIR serialization format version.
    pub lir_format_version: u8,
    /// Comma-separated embedded locale tags.
    pub locales: &'a str,
    /// Source files passed to the compiler.
    pub source_files: &'a [String],
}

/// Parsed compiler identity read back from a `.luminac` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompilerInfoData {
    /// Compiler version.
    pub version: String,
    /// Short git commit of the compiler.
    pub commit: String,
    /// Whether the compiler worktree was dirty.
    pub dirty: bool,
    /// Build timestamp as Unix epoch seconds.
    pub timestamp: u64,
    /// Build host string.
    pub host: String,
    /// Execution tier (`0` = interp, `1` = jit, `2` = auto).
    pub tier: u8,
    /// LIR serialization format version.
    pub lir_format_version: u8,
    /// Embedded locale tags.
    pub locales: String,
    /// Source files passed to the compiler.
    pub source_files: Vec<String>,
    /// Plain-ASCII compiler signature string.
    pub marker: String,
}

fn push_short(out: &mut Vec<u8>, text: &str) -> Result<(), CodegenError> {
    let len = u8::try_from(text.len())
        .map_err(|_| CodegenError::Container("compiler metadata field too long".to_owned()))?;
    out.push(len);
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

/// Serializes the `RT_LUMINAC` resource payload for `info`.
pub fn build_compiler_info_section(info: &CompilerInfo<'_>) -> Result<Vec<u8>, CodegenError> {
    let marker = format!(
        "Lumina Compiler v{} ({}); Lumina,Version=v{}; LuminaCompilerMetadata",
        info.version, info.host, info.version
    );
    let mut out = Vec::new();
    out.extend_from_slice(COMPILER_INFO_MAGIC);
    out.push(COMPILER_INFO_VERSION);
    push_short(&mut out, &marker)?;
    push_short(&mut out, info.version)?;
    push_short(&mut out, info.commit)?;
    out.push(u8::from(info.dirty));
    out.extend_from_slice(&info.timestamp.to_le_bytes());
    push_short(&mut out, info.host)?;
    out.push(info.tier);
    out.push(info.lir_format_version);
    push_short(&mut out, info.locales)?;
    let count = u32::try_from(info.source_files.len())
        .map_err(|_| CodegenError::Container("too many source files".to_owned()))?;
    out.extend_from_slice(&count.to_le_bytes());
    for file in info.source_files {
        push_short(&mut out, file)?;
    }
    Ok(out)
}

fn read_short(data: &[u8], at: &mut usize) -> Result<String, CodegenError> {
    let len = *data
        .get(*at)
        .ok_or_else(|| CodegenError::Container("compiler metadata truncated".to_owned()))?
        as usize;
    *at += 1;
    let bytes = data
        .get(*at..*at + len)
        .ok_or_else(|| CodegenError::Container("compiler metadata truncated".to_owned()))?;
    *at += len;
    String::from_utf8(bytes.to_vec())
        .map_err(|_| CodegenError::Container("compiler metadata is not UTF-8".to_owned()))
}

fn read_bytes<const N: usize>(data: &[u8], at: &mut usize) -> Result<[u8; N], CodegenError> {
    let slice = data
        .get(*at..*at + N)
        .ok_or_else(|| CodegenError::Container("compiler metadata truncated".to_owned()))?;
    let bytes: [u8; N] = slice
        .try_into()
        .map_err(|_| CodegenError::Container("compiler metadata truncated".to_owned()))?;
    *at += N;
    Ok(bytes)
}

/// Parses an `RT_LUMINAC` payload produced by [`build_compiler_info_section`].
pub fn parse_compiler_info(data: &[u8]) -> Result<CompilerInfoData, CodegenError> {
    let malformed = || CodegenError::Container("invalid .luminac section".to_owned());
    if data.get(..4) != Some(COMPILER_INFO_MAGIC.as_slice()) {
        return Err(malformed());
    }
    let mut at = 4;
    if read_bytes::<1>(data, &mut at)?[0] != COMPILER_INFO_VERSION {
        return Err(malformed());
    }
    let marker = read_short(data, &mut at)?;
    let version = read_short(data, &mut at)?;
    let commit = read_short(data, &mut at)?;
    let dirty = read_bytes::<1>(data, &mut at)?[0] != 0;
    let timestamp = u64::from_le_bytes(read_bytes::<8>(data, &mut at)?);
    let host = read_short(data, &mut at)?;
    let tier = read_bytes::<1>(data, &mut at)?[0];
    let lir_format_version = read_bytes::<1>(data, &mut at)?[0];
    let locales = read_short(data, &mut at)?;
    let count = u32::from_le_bytes(read_bytes::<4>(data, &mut at)?);
    let mut source_files = Vec::with_capacity(count.min(1024) as usize);
    for _ in 0..count {
        source_files.push(read_short(data, &mut at)?);
    }
    Ok(CompilerInfoData {
        version,
        commit,
        dirty,
        timestamp,
        host,
        tier,
        lir_format_version,
        locales,
        source_files,
        marker,
    })
}
