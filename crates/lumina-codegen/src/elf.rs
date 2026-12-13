//! ELF image generation.

use lumina_lir::Program;
use object::write::{Object, SectionKind};
use object::{Architecture, BinaryFormat, Endianness};

use crate::{program_blob, CodegenError, LUMINA_SECTION};

/// Builds ELF images embedding a serialized Lumina program.
pub struct ElfImageBuilder;

impl ElfImageBuilder {
    /// Builds a 64-bit little-endian ELF image for `program`.
    pub fn build(program: &Program) -> Result<Vec<u8>, CodegenError> {
        let blob = program_blob(program)?;
        let mut object = Object::new(BinaryFormat::Elf, Architecture::X86_64, Endianness::Little);
        let section = object.add_section(Vec::new(), LUMINA_SECTION.to_vec(), SectionKind::Data);
        object.set_section_data(section, blob, 1);
        object
            .write()
            .map_err(|e| CodegenError::Container(e.to_string()))
    }
}
