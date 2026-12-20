use std::path::PathBuf;

use object::Object;

/// Reads the built runtime DLL and verifies its C ABI export table.
#[test]
fn test_dll_export_table() {
    let dll_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target")
        .join("debug")
        .join(if cfg!(windows) { "luminart.dll" } else { "libluminart.so" });

    if !dll_path.exists() {
        // `cargo test` does not always build the cdylib before integration tests.
        let status = std::process::Command::new("cargo")
            .args(["build", "-p", "lumina-runtime-dll"])
            .status()
            .expect("spawn cargo build should succeed");
        assert!(status.success(), "cargo build -p lumina-runtime-dll failed");
    }
    assert!(dll_path.exists(), "DLL not built: {dll_path:?}");

    let bytes = std::fs::read(&dll_path).expect("read DLL should succeed");
    let file = object::File::parse(&bytes[..]).expect("parse DLL should succeed");
    let exports: Vec<String> = file
        .exports()
        .expect("read export table should succeed")
        .iter()
        .map(|export| String::from_utf8_lossy(export.name()).into_owned())
        .collect();

    for name in [
        "LuminaGetRuntimeApi",
        "LuminaRuntimeVersion",
        "LuminaRuntimeStart",
    ] {
        assert!(
            exports.iter().any(|export| export == name),
            "missing {name} in exports: {exports:?}"
        );
    }
}
