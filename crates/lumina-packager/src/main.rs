//! Packages `luminabase.exe` into `luminabase.dll` with a `.base` section.

use object::pe;
use object::write::pe::{NtHeaders, Writer};

const SECTION_ALIGN: u32 = 0x1000;
const FILE_ALIGN: u32 = 0x200;

fn build_dll(exe_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut buffer: Vec<u8> = Vec::new();
    {
        let mut writer = Writer::new(true, SECTION_ALIGN, FILE_ALIGN, &mut buffer);
        writer.reserve_dos_header_and_stub();
        writer.reserve_nt_headers(16);
        writer.reserve_section_headers(1);
        let base = writer.reserve_section(
            *b".base\0\0\0",
            pe::IMAGE_SCN_CNT_INITIALIZED_DATA | pe::IMAGE_SCN_MEM_READ,
            exe_bytes.len() as u32,
            exe_bytes.len() as u32,
        );
        writer
            .write_dos_header_and_stub()
            .map_err(|e| e.to_string())?;
        writer.write_nt_headers(NtHeaders {
            machine: pe::IMAGE_FILE_MACHINE_AMD64,
            time_date_stamp: 0,
            characteristics: pe::IMAGE_FILE_DLL | pe::IMAGE_FILE_EXECUTABLE_IMAGE,
            major_linker_version: 1,
            minor_linker_version: 0,
            address_of_entry_point: 0,
            image_base: 0x1800_0000,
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
        writer.write_section(base.file_offset, exe_bytes);
    }
    Ok(buffer)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: luminapack <luminabase.exe> <luminabase.dll>");
        std::process::exit(1);
    }
    let exe_bytes = std::fs::read(&args[1]).unwrap_or_else(|e| {
        eprintln!("error: cannot read '{}': {}", args[1], e);
        std::process::exit(1);
    });
    if !exe_bytes.starts_with(b"MZ") {
        eprintln!("error: '{}' is not a PE image", args[1]);
        std::process::exit(1);
    }
    let dll_bytes = build_dll(&exe_bytes).unwrap_or_else(|e| {
        eprintln!("error: cannot build DLL: {e}");
        std::process::exit(1);
    });
    if let Err(error) = std::fs::write(&args[2], &dll_bytes) {
        eprintln!("error: cannot write '{}': {}", args[2], error);
        std::process::exit(1);
    }
    eprintln!(
        "packed {} ({} bytes) -> {} ({} bytes)",
        args[1],
        exe_bytes.len(),
        args[2],
        dll_bytes.len()
    );
}
