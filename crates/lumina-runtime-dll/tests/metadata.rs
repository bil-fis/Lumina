//! Verifies the `Lumina.Runtime` metadata embedded in `luminart.dll`.

use std::path::PathBuf;

use object::{Object, ObjectSection};

/// Locates the runtime DLL, building it first so tests never inspect stale bytes.
fn dll_path() -> PathBuf {
    static BUILD: std::sync::Once = std::sync::Once::new();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target")
        .join("debug")
        .join(if cfg!(windows) {
            "luminart.dll"
        } else {
            "libluminart.so"
        });
    BUILD.call_once(|| {
        // `cargo test` builds the test binaries but not the cdylib target.
        let status = std::process::Command::new("cargo")
            .args(["build", "-p", "lumina-runtime-dll"])
            .status()
            .expect("spawn cargo build should succeed");
        assert!(status.success(), "cargo build -p lumina-runtime-dll failed");
    });
    assert!(path.exists(), "DLL not built: {path:?}");
    path
}

fn dll_bytes() -> Vec<u8> {
    std::fs::read(dll_path()).expect("read DLL should succeed")
}

/// Returns the data of the named section of a PE image.
fn section(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let file = object::File::parse(bytes).expect("parse PE should succeed");
    file.section_by_name(name)
        .and_then(|section| section.data().ok())
        .map(<[u8]>::to_vec)
}

/// Extracts the embedded `Lumina.Runtime` metadata image from `luminart.dll`.
fn runtime_metadata(dll: &[u8]) -> Vec<u8> {
    section(dll, ".meta").expect("luminart.dll has a .meta section")
}

/// Returns the CLI header and metadata streams of the embedded image.
fn managed_text(metadata: &[u8]) -> Vec<u8> {
    section(metadata, ".text").expect("embedded image has .text")
}

/// Reads the number of rows in a metadata table from the `#~` stream.
fn table_rows(metadata: &[u8], table: u32) -> usize {
    assert_eq!(&metadata[..4], b"BSJB");
    let version_len = u32::from_le_bytes(metadata[12..16].try_into().unwrap()) as usize;
    let stream_count_offset = 16 + version_len.div_ceil(4) * 4 + 2;
    let stream_count = u16::from_le_bytes(
        metadata[stream_count_offset..stream_count_offset + 2]
            .try_into()
            .unwrap(),
    ) as usize;
    let mut offset = stream_count_offset + 2;
    let mut tilde = None;
    for _ in 0..stream_count {
        let stream_offset =
            u32::from_le_bytes(metadata[offset..offset + 4].try_into().unwrap()) as usize;
        let name_end = metadata[offset + 8..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| offset + 8 + position)
            .unwrap();
        if std::str::from_utf8(&metadata[offset + 8..name_end]).unwrap() == "#~" {
            tilde = Some(stream_offset);
        }
        offset = name_end + 1;
        while !offset.is_multiple_of(4) {
            offset += 1;
        }
    }
    let tables = &metadata[tilde.expect("#~ stream missing")..];
    let valid = u64::from_le_bytes(tables[8..16].try_into().unwrap());
    assert_eq!(
        valid & (1 << table),
        1 << table,
        "table {table} not present"
    );
    let prior = (0..table).filter(|bit| valid & (1 << bit) != 0).count();
    let rows_offset = 24 + prior * 4;
    u32::from_le_bytes(tables[rows_offset..rows_offset + 4].try_into().unwrap()) as usize
}

/// Collects `(RVA, ImplFlags)` of MethodDef rows by their fixed prefix pattern.
fn method_def_flags(metadata: &[u8]) -> Vec<(u32, u16)> {
    metadata
        .windows(6)
        .filter(|window| window[4] == 3 && window[5] == 0)
        .map(|window| {
            (
                u32::from_le_bytes(window[0..4].try_into().unwrap()),
                u16::from_le_bytes(window[4..6].try_into().unwrap()),
            )
        })
        .collect()
}

/// Reads the `(method_token, host_name)` entries of a `.hostmap` payload.
fn host_entries(payload: &[u8]) -> Vec<(u32, String)> {
    assert_eq!(&payload[..5], b"LHOST", "hostmap magic");
    let count = u32::from_le_bytes(payload[5..9].try_into().unwrap()) as usize;
    let mut at = 9;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let token = u32::from_le_bytes(payload[at..at + 4].try_into().unwrap());
        let len = u32::from_le_bytes(payload[at + 4..at + 8].try_into().unwrap()) as usize;
        let name = String::from_utf8(payload[at + 8..at + 8 + len].to_vec()).unwrap();
        at += 8 + len;
        entries.push((token, name));
    }
    assert_eq!(at, payload.len(), "hostmap has trailing bytes");
    entries
}

#[test]
fn test_runtime_dll_has_metadata() {
    let metadata = runtime_metadata(&dll_bytes());
    assert_eq!(&metadata[..2], b"MZ", "embedded image is a PE");
    let text = managed_text(&metadata);
    assert_eq!(
        u32::from_le_bytes(text[0..4].try_into().unwrap()),
        72,
        "COR20 header size"
    );
    assert_eq!(&text[72..76], b"BSJB", "metadata root magic");
    assert!(
        windows_metadata::reader::File::new(metadata).is_some(),
        "windows-metadata reader accepts the embedded image"
    );
}

#[test]
fn test_runtime_dll_assembly_name() {
    let metadata = runtime_metadata(&dll_bytes());
    let file = windows_metadata::reader::File::new(metadata).expect("read metadata");
    assert_eq!(file.assembly_name(), Some("Lumina.Runtime"));
}

#[test]
fn test_runtime_dll_typedef_count() {
    let metadata = runtime_metadata(&dll_bytes());
    let text = managed_text(&metadata);
    // One row per standard-library declaration plus the writer's `<Module>` row.
    assert_eq!(lumina_stdlib::STDLIB_FILES.len(), 34);
    assert_eq!(table_rows(&text[72..], 2), 34 + 1);
}

#[test]
fn test_runtime_dll_methoddef_rva_zero() {
    let metadata = runtime_metadata(&dll_bytes());
    let text = managed_text(&metadata);
    let rows = table_rows(&text[72..], 6);
    assert!(rows >= 100, "expected a full stdlib method set, got {rows}");
    let runtime_rows = method_def_flags(&text[72..])
        .iter()
        .filter(|(rva, impl_flags)| *rva == 0 && impl_flags & 0x0003 == 0x0003)
        .count();
    assert!(
        runtime_rows >= rows,
        "expected >= {rows} RVA=0/Runtime MethodDefs, got {runtime_rows}"
    );
}

#[test]
fn test_runtime_dll_hostmap_section() {
    let metadata = runtime_metadata(&dll_bytes());
    let payload = section(&metadata, ".hostmap").expect("embedded image has .hostmap");
    let top_level = section(&dll_bytes(), ".hostmap").expect("DLL exposes .hostmap");
    assert_eq!(top_level, payload, "sections agree with the embedded image");
    let entries = host_entries(&payload);
    assert!(
        entries.len() >= 100,
        "expected a full host binding set, got {}",
        entries.len()
    );
    for (token, name) in &entries {
        assert_eq!(
            token >> 24,
            0x06,
            "token is a MethodDef token: {token:#010x}"
        );
        assert!(
            lumina_stdlib::host_fn_by_name(name).is_some(),
            "unknown host name in hostmap: {name}"
        );
    }
    assert!(
        entries
            .iter()
            .any(|(_, name)| name == "console_writeline_string"),
        "console binding present"
    );
}

#[test]
fn test_runtime_metadata_reader() {
    // The embedded image must decode into the standard-library declarations the
    // runtime checks programs against.
    let metadata = runtime_metadata(&dll_bytes());
    let parsed = lumina_runtime::load_runtime_metadata(&metadata).expect("metadata decodes");
    assert_eq!(parsed.types.len(), 34);
    let console = parsed.type_named("System.Console").expect("Console");
    let write_line = console
        .methods
        .iter()
        .find(|method| method.name == "WriteLine")
        .expect("Console.WriteLine");
    assert_eq!(write_line.host.as_deref(), Some("console_writeline_string"));
    for (_, host) in &parsed.host_bindings {
        assert!(lumina_stdlib::host_fn_by_name(host).is_some(), "{host}");
    }
    assert!(parsed.host_bindings.len() >= 100);
}

#[test]
fn test_runtime_dll_export_metadata() {
    let path = dll_path();
    let metadata = runtime_metadata(&std::fs::read(&path).unwrap());
    let library = unsafe { libloading::Library::new(&path) }.expect("load luminart.dll");
    let get: libloading::Symbol<unsafe extern "C" fn(*mut usize) -> *const u8> =
        unsafe { library.get(b"LuminaGetRuntimeMetadata") }.expect("export present");
    let mut len = 0usize;
    let pointer = unsafe { get(&mut len) };
    assert!(!pointer.is_null());
    let bytes = unsafe { std::slice::from_raw_parts(pointer, len) };
    assert_eq!(bytes, metadata.as_slice());
}

#[test]
fn test_runtime_dll_keeps_native_exports() {
    // Adding `.meta` must not disturb the native export table.
    let bytes = dll_bytes();
    let file = object::File::parse(&bytes[..]).expect("parse DLL");
    let exports: Vec<String> = file
        .exports()
        .expect("export table")
        .iter()
        .map(|export| String::from_utf8_lossy(export.name()).into_owned())
        .collect();
    for name in [
        "LuminaGetRuntimeApi",
        "LuminaRuntimeVersion",
        "LuminaRuntimeStart",
        "LuminaGetRuntimeMetadata",
    ] {
        assert!(
            exports.iter().any(|export| export == name),
            "missing {name}"
        );
    }
}
