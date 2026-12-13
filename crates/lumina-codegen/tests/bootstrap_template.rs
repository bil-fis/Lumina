use lumina_codegen::{append_blob, extract_base_exe, BLOB_MAGIC};
use object::{Object, ObjectSection};

fn template_path() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target/release/luminabase.dll")
}

fn ensure_template() -> Vec<u8> {
    let path = template_path();
    if !path.exists() {
        let bootstrap = std::process::Command::new("cargo")
            .args(["build", "--release", "-p", "lumina-bootstrap"])
            .status()
            .expect("spawn cargo build");
        assert!(bootstrap.success());
        let packager = std::process::Command::new("cargo")
            .args(["build", "-p", "lumina-packager"])
            .status()
            .expect("spawn cargo build");
        assert!(packager.success());
        let packed = std::process::Command::new(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent().unwrap().parent().unwrap()
                .join("target/debug/luminapack.exe"),
        )
        .arg(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent().unwrap().parent().unwrap()
            .join("target/release/luminabase.exe"))
        .arg(&path)
        .status()
        .expect("spawn luminapack");
        assert!(packed.success());
    }
    assert!(path.exists(), "luminabase.dll not built at {path:?}");
    std::fs::read(path).unwrap()
}

#[test]
fn test_luminabase_dll_has_base_section() {
    let dll = ensure_template();
    let file = object::File::parse(&dll[..]).expect("parse luminabase.dll");
    let section = file.section_by_name(".base").expect(".base section exists");
    let data = section.data().unwrap();
    assert!(data.starts_with(b"MZ"), ".base should contain an MZ image");
}

#[test]
fn test_extract_base_exe() {
    let dll = ensure_template();
    let exe = extract_base_exe(&dll).expect("extract base exe");
    assert!(exe.starts_with(b"MZ"));
}

#[test]
fn test_append_blob() {
    let mut bytes = b"MZ-template".to_vec();
    append_blob(&mut bytes, b"LUMI-payload");
    assert!(bytes.ends_with(b"LUMI-payload"));
    let magic_at = bytes.len() - 4 - 8 - 12;
    assert_eq!(&bytes[magic_at..magic_at + 4], BLOB_MAGIC);
    let len = u64::from_le_bytes(bytes[magic_at + 4..magic_at + 12].try_into().unwrap());
    assert_eq!(len, 12);
}
