//! Packages `luminabase.exe` into `luminabase.dll` with a `.base` section.

use lumina_diag::i18n;
use object::pe;
use object::write::pe::{NtHeaders, Writer};
use std::collections::HashMap;
use std::path::Path;

include!(concat!(env!("OUT_DIR"), "/i18n_section.rs"));

const SECTION_ALIGN: u32 = 0x1000;
const FILE_ALIGN: u32 = 0x200;

/// Formats a localized message template with `args`.
fn message(key: &str, fallback: &str, args: &[(&str, String)]) -> String {
    let lang = i18n::current_lang();
    let template = i18n::lookup(key, lang).unwrap_or(fallback);
    let map: HashMap<String, String> = args
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    i18n::fill_template(template, &map)
}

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
    i18n::init();
    i18n::register_section_bytes(Some(i18n_blob()));
    let args: Vec<String> = std::env::args().collect();
    if args.len() != 3 {
        eprintln!("usage: luminapack <luminabase.exe> <luminabase.dll>");
        std::process::exit(1);
    }
    let exe_bytes = std::fs::read(Path::new(&args[1])).unwrap_or_else(|error| {
        eprintln!(
            "{}",
            message(
                "packager.read_failed",
                "error: cannot read '{input}': {error}",
                &[("input", args[1].clone()), ("error", error.to_string())],
            )
        );
        std::process::exit(1);
    });
    if !exe_bytes.starts_with(b"MZ") {
        eprintln!(
            "{}",
            message(
                "packager.not_pe",
                "error: '{input}' is not a PE image",
                &[("input", args[1].clone())],
            )
        );
        std::process::exit(1);
    }
    let dll_bytes = build_dll(&exe_bytes).unwrap_or_else(|error| {
        eprintln!(
            "{}",
            message(
                "packager.build_failed",
                "error: cannot build DLL: {error}",
                &[("error", error)],
            )
        );
        std::process::exit(1);
    });
    if let Err(error) = std::fs::write(Path::new(&args[2]), &dll_bytes) {
        eprintln!(
            "{}",
            message(
                "packager.write_failed",
                "error: cannot write '{output}': {error}",
                &[("output", args[2].clone()), ("error", error.to_string())],
            )
        );
        std::process::exit(1);
    }
    eprintln!(
        "{}",
        message(
            "packager.packed",
            "packed {input} ({input_bytes} bytes) -> {output} ({output_bytes} bytes)",
            &[
                ("input", args[1].clone()),
                ("input_bytes", exe_bytes.len().to_string()),
                ("output", args[2].clone()),
                ("output_bytes", dll_bytes.len().to_string()),
            ],
        )
    );
}
