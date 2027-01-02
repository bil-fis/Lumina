//! Tests for the embedded `.i18n` section in `lumina-lsp.exe`.

#[test]
fn test_i18n_section_embedded_in_lsp() {
    let exe = env!("CARGO_BIN_EXE_lumina-lsp");
    let bytes = std::fs::read(exe).expect("lumina-lsp executable");
    // Pick the occurrence whose header decodes as version 1 (the literal
    // `b"LI18N"` also appears in emitted code bytes, followed by zeroes).
    let start = (0..bytes.len().saturating_sub(7))
        .find(|&index| {
            bytes[index..index + 5] == *b"LI18N" && bytes[index + 5] == 1 && bytes[index + 6] == 0
        })
        .expect("lumina-lsp.exe should embed the .i18n blob");
    let blob: &'static [u8] = Box::leak(bytes[start..].to_vec().into_boxed_slice());
    lumina_diag::i18n::register_section_bytes(Some(blob));

    // `LUM0304.explain` exists only in the compiled `.i18n` blob, not in the
    // BUILTIN fallback table, so a successful lookup proves the section works.
    assert!(
        lumina_diag::i18n::lookup("LUM0304.explain", "en").is_some(),
        "section lookup should resolve LUM0304.explain"
    );
    assert_eq!(
        lumina_diag::i18n::lookup("LUM0201.message", "zh-CN"),
        Some("无效的数字字面量")
    );
}
