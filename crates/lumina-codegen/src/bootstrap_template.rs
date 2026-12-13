//! Bootstrap template handling: extract the base EXE and append the program blob.

use object::{Object, ObjectSection};

/// Errors produced while handling the bootstrap template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TemplateError {
    /// Template PE could not be parsed.
    Parse(String),
    /// The `.base` section is missing.
    MissingBase,
    /// The `.base` section data could not be read.
    ReadBase(String),
    /// The `.base` section does not hold a PE image.
    InvalidBase,
}

impl std::fmt::Display for TemplateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Parse(message) => write!(f, "template parse error: {message}"),
            Self::MissingBase => write!(f, "bootstrap template has no .base section"),
            Self::ReadBase(message) => write!(f, "cannot read .base section: {message}"),
            Self::InvalidBase => write!(f, ".base section does not contain an MZ image"),
        }
    }
}

impl std::error::Error for TemplateError {}

impl From<TemplateError> for crate::CodegenError {
    fn from(error: TemplateError) -> Self {
        Self::Container(error.to_string())
    }
}

/// Magic prefix for the blob appended to a built EXE.
pub const BLOB_MAGIC: &[u8; 4] = b"LUMI";

/// Extracts the base EXE bytes from a `luminabase.dll` template's `.base` section.
pub fn extract_base_exe(dll_bytes: &[u8]) -> Result<Vec<u8>, TemplateError> {
    let file = object::File::parse(dll_bytes).map_err(|e| TemplateError::Parse(e.to_string()))?;
    let section = file.section_by_name(".base").ok_or(TemplateError::MissingBase)?;
    let data = section.data().map_err(|e| TemplateError::ReadBase(e.to_string()))?;
    if !data.starts_with(b"MZ") {
        return Err(TemplateError::InvalidBase);
    }
    Ok(data.to_vec())
}

/// Appends `[LUMI magic][u64 length][blob]` to an EXE image in place.
pub fn append_blob(exe_bytes: &mut Vec<u8>, blob: &[u8]) {
    exe_bytes.extend_from_slice(BLOB_MAGIC);
    exe_bytes.extend_from_slice(&(blob.len() as u64).to_le_bytes());
    exe_bytes.extend_from_slice(blob);
}
