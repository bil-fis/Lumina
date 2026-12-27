//! PE (Portable Executable) image generation.

use lumina_lir::Program;
use object::pe;
use object::write::pe::{NtHeaders, Writer};
use object::LittleEndian as LE;

use crate::{
    build_managed_text, program_blob, AssemblyInfo, CodegenError, RuntimeBinding, LUMINA_SECTION,
};

/// Builds PE images embedding a serialized Lumina program.
pub struct PeImageBuilder;

const SECTION_ALIGN: u32 = 0x1000;
const FILE_ALIGN: u32 = 0x200;
const IMAGE_BASE: u64 = 0x1400_0000;

fn section_name(bytes: &[u8]) -> [u8; 8] {
    let mut name = [0u8; 8];
    let len = bytes.len().min(8);
    name[..len].copy_from_slice(&bytes[..len]);
    name
}

impl PeImageBuilder {
    /// Builds a PE image for `program` with CLI metadata and the `.lumina` section.
    pub fn build(
        program: &Program,
        asm: &AssemblyInfo,
        runtime: Option<&RuntimeBinding<'_>>,
    ) -> Result<Vec<u8>, CodegenError> {
        let blob = program_blob(program)?;
        let managed = build_managed_text(program, asm, runtime)?;
        build_managed_image(&managed, &[(LUMINA_SECTION, &blob)])
    }
}

/// Builds a managed PE image whose `.text` holds a CLI header and metadata.
///
/// Each entry of `sections` becomes one additional read-only data section.
pub(crate) fn build_managed_image(
    managed: &[u8],
    sections: &[(&[u8], &[u8])],
) -> Result<Vec<u8>, CodegenError> {
    let mut buffer: Vec<u8> = Vec::new();
    {
        let mut writer = Writer::new(true, SECTION_ALIGN, FILE_ALIGN, &mut buffer);

        writer.reserve_dos_header_and_stub();
        writer.reserve_nt_headers(16);
        let section_count = u16::try_from(sections.len() + 1)
            .map_err(|_| CodegenError::Container("too many PE sections".to_owned()))?;
        writer.reserve_section_headers(section_count);

        let text = writer.reserve_section(
            section_name(b".text"),
            pe::IMAGE_SCN_CNT_CODE | pe::IMAGE_SCN_MEM_EXECUTE | pe::IMAGE_SCN_MEM_READ,
            managed.len() as u32,
            managed.len() as u32,
        );
        let mut reserved = Vec::with_capacity(sections.len());
        for &(name, data) in sections {
            if name.len() > 8 {
                return Err(CodegenError::Container(format!(
                    "PE section name too long: {}",
                    String::from_utf8_lossy(name)
                )));
            }
            let range = writer.reserve_section(
                section_name(name),
                pe::IMAGE_SCN_CNT_INITIALIZED_DATA | pe::IMAGE_SCN_MEM_READ,
                data.len() as u32,
                data.len() as u32,
            );
            reserved.push((range, data));
        }

        // DataDirectory[14] = CLI Header (COR20) at the start of .text.
        writer.set_data_directory(14, text.virtual_address, 72);

        writer
            .write_dos_header_and_stub()
            .map_err(|e| CodegenError::Container(e.to_string()))?;
        writer.write_nt_headers(NtHeaders {
            machine: pe::IMAGE_FILE_MACHINE_I386,
            time_date_stamp: 0,
            characteristics: pe::IMAGE_FILE_EXECUTABLE_IMAGE | pe::IMAGE_FILE_LARGE_ADDRESS_AWARE,
            major_linker_version: 1,
            minor_linker_version: 0,
            address_of_entry_point: 0,
            image_base: IMAGE_BASE,
            major_operating_system_version: 6,
            minor_operating_system_version: 0,
            major_image_version: 0,
            minor_image_version: 0,
            major_subsystem_version: 6,
            minor_subsystem_version: 0,
            subsystem: pe::IMAGE_SUBSYSTEM_WINDOWS_CUI,
            dll_characteristics: 0,
            size_of_stack_reserve: 0x10_0000,
            size_of_stack_commit: 0x1000,
            size_of_heap_reserve: 0x10_0000,
            size_of_heap_commit: 0x1000,
        });
        writer.write_section_headers();
        writer.write_section(text.file_offset, managed);
        for (range, data) in reserved {
            writer.write_section(range.file_offset, data);
        }
    }
    let _ = LE;
    Ok(buffer)
}
