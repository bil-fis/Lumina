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

/// Appends a read-only data section to an existing PE32+ image in place.
///
/// The section header is written into the slack space after the existing
/// section table (the bootstrap template reserves it), the section data is
/// appended at the end of the file, and `NumberOfSections` / `SizeOfImage`
/// are updated. Returns `(virtual_address, raw_offset)` of the new section.
pub fn add_pe_section(
    exe: &mut Vec<u8>,
    name: &[u8],
    data: &[u8],
) -> Result<(u32, usize), CodegenError> {
    if name.len() > 8 {
        return Err(CodegenError::Container(format!(
            "PE section name too long: {}",
            String::from_utf8_lossy(name)
        )));
    }
    let missing = |what: &str| CodegenError::Container(format!("PE {what} not found"));
    if exe.len() < 0x40 || &exe[..2] != b"MZ" {
        return Err(missing("MZ header"));
    }
    let read_u32 = |at: usize| -> Result<u32, CodegenError> {
        let bytes: [u8; 4] = exe
            .get(at..at + 4)
            .ok_or_else(|| missing("field out of bounds"))?
            .try_into()
            .map_err(|_| missing("field out of bounds"))?;
        Ok(u32::from_le_bytes(bytes))
    };
    let read_u16 = |at: usize| -> Result<u16, CodegenError> {
        let bytes: [u8; 2] = exe
            .get(at..at + 2)
            .ok_or_else(|| missing("field out of bounds"))?
            .try_into()
            .map_err(|_| missing("field out of bounds"))?;
        Ok(u16::from_le_bytes(bytes))
    };
    let e_lfanew = read_u32(0x3c)? as usize;
    if exe.get(e_lfanew..e_lfanew + 4) != Some(&[0x50, 0x45, 0x00, 0x00]) {
        return Err(missing("PE signature"));
    }
    let nsec_at = e_lfanew + 6;
    let nsec = read_u16(nsec_at)?;
    let opt = e_lfanew + 24;
    let opt_size = read_u16(e_lfanew + 20)? as usize;
    if read_u16(opt)? != 0x20b {
        return Err(CodegenError::Container(
            "PE section injection requires PE32+".to_owned(),
        ));
    }
    let section_alignment = read_u32(opt + 32)? as usize;
    let file_alignment = read_u32(opt + 36)? as usize;
    let size_of_headers = read_u32(opt + 60)? as usize;
    let table_end = opt + opt_size + nsec as usize * 40;
    if table_end + 40 > size_of_headers {
        return Err(CodegenError::Container(
            "PE section table has no slack for another section header".to_owned(),
        ));
    }

    let sections_at = opt + opt_size;
    let mut max_raw_end = size_of_headers;
    let mut max_va_end = section_alignment;
    for index in 0..nsec as usize {
        let at = sections_at + index * 40;
        let virtual_size = read_u32(at + 8)? as usize;
        let virtual_address = read_u32(at + 12)? as usize;
        let raw_size = read_u32(at + 16)? as usize;
        let raw_offset = read_u32(at + 20)? as usize;
        max_raw_end = max_raw_end.max(raw_offset + raw_size);
        max_va_end = max_va_end.max(virtual_address + virtual_size);
    }
    let align = |value: usize, boundary: usize| value.div_ceil(boundary) * boundary;
    let raw_offset = align(max_raw_end, file_alignment);
    let virtual_address = align(max_va_end, section_alignment);

    let mut header = [0u8; 40];
    header[..name.len()].copy_from_slice(name);
    header[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
    header[12..16].copy_from_slice(&(virtual_address as u32).to_le_bytes());
    header[16..20].copy_from_slice(&(align(data.len(), file_alignment) as u32).to_le_bytes());
    header[20..24].copy_from_slice(&(raw_offset as u32).to_le_bytes());
    header[36..40].copy_from_slice(
        &(object::pe::IMAGE_SCN_CNT_INITIALIZED_DATA | object::pe::IMAGE_SCN_MEM_READ)
            .to_le_bytes(),
    );
    exe[table_end..table_end + 40].copy_from_slice(&header);

    let raw_size = align(data.len(), file_alignment);
    if exe.len() > raw_offset {
        return Err(CodegenError::Container(
            "PE trailing data would overlap the injected section".to_owned(),
        ));
    }
    exe.resize(raw_offset, 0);
    exe.extend_from_slice(data);
    exe.resize(raw_offset + raw_size, 0);

    exe[nsec_at..nsec_at + 2].copy_from_slice(&(nsec + 1).to_le_bytes());
    let size_of_image_at = opt + 56;
    let new_image_size = align(
        virtual_address + raw_size.max(section_alignment),
        section_alignment,
    );
    exe[size_of_image_at..size_of_image_at + 4]
        .copy_from_slice(&(new_image_size as u32).to_le_bytes());
    Ok((virtual_address as u32, raw_offset))
}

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
