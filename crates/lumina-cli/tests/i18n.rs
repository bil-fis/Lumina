//! Tests for the embedded `.i18n` section in `lumina.exe`.

use std::path::Path;

#[test]
fn test_i18n_section_embedded() {
    let exe = env!("CARGO_BIN_EXE_lumina");
    let bytes = std::fs::read(exe).expect("lumina executable");
    assert!(
        bytes.windows(5).any(|window| window == b"LI18N"),
        "lumina.exe should embed the .i18n blob"
    );
    let _ = Path::new(exe);
}
