//! Native container generation for Lumina programs.
//!
//! Produces PE (Windows) and ELF (Linux) images that embed the serialized
//! `.lumina` program section. CLI metadata (ECMA-335) is added in a later layer.

mod bootstrap_template;
mod compiler_info;
mod elf;
mod metadata;
mod pe;
mod resources;

pub use bootstrap_template::{append_blob, extract_base_exe, TemplateError, BLOB_MAGIC};
pub use compiler_info::{
    build_compiler_info_section, parse_compiler_info, CompilerInfo, CompilerInfoData,
    COMPILER_INFO_MAGIC, COMPILER_INFO_RESOURCE_ID, COMPILER_INFO_VERSION,
};
pub use elf::ElfImageBuilder;
pub use metadata::{build_managed_text, build_runtime_dll_metadata, AssemblyInfo, RuntimeBinding};
pub use pe::{add_pe_section, PeImageBuilder};
pub use resources::{
    build_resource_section, fill_resource_section, parse_assembly_config, parse_manifest,
    parse_version, AssemblyConfig, ExecutableManifest, ManifestError, ResourceError,
};

use lumina_lir::{serialize_program, Program, SerializeError};
use object::{Object, ObjectSection};

/// Errors produced while building a native image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodegenError {
    /// The program could not be serialized into a `.lumina` blob.
    Serialize(String),
    /// The container writer rejected the image.
    Container(String),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Serialize(message) => write!(f, "serialization error: {message}"),
            Self::Container(message) => write!(f, "container error: {message}"),
        }
    }
}

impl std::error::Error for CodegenError {}

impl From<SerializeError> for CodegenError {
    fn from(error: SerializeError) -> Self {
        Self::Serialize(error.to_string())
    }
}

/// Name of the custom section holding the serialized program.
pub const LUMINA_SECTION: &[u8] = b".lumina";

/// Name of the section mapping `@host` method tokens to host function names.
///
/// PE section names are limited to eight bytes, hence `.hostmap` rather than
/// the descriptive `.hostmeta`.
pub const HOSTMETA_SECTION: &[u8] = b".hostmap";

/// Serializes `program` into the blob embedded in native images.
pub fn program_blob(program: &Program) -> Result<Vec<u8>, CodegenError> {
    Ok(serialize_program(program)?)
}

/// Returns the data of the named section of a PE image.
pub fn pe_section(pe: &[u8], name: &str) -> Option<Vec<u8>> {
    let file = object::File::parse(pe).ok()?;
    file.section_by_name(name)
        .and_then(|section| section.data().ok())
        .map(<[u8]>::to_vec)
}
