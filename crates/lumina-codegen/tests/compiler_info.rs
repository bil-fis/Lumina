//! Round-trip tests for the `.luminac` compiler metadata section.

use lumina_codegen::{
    build_compiler_info_section, parse_compiler_info, CompilerInfo, COMPILER_INFO_MAGIC,
};

#[test]
fn compiler_info_roundtrip() {
    let sources = vec!["src/Main.lu".to_owned(), "src/Util.lu".to_owned()];
    let info = CompilerInfo {
        version: "0.2.1",
        commit: "abc1234",
        dirty: false,
        host: "windows-x86_64",
        timestamp: 0,
        tier: 2,
        lir_format_version: 6,
        locales: "en,zh-CN",
        source_files: &sources,
    };
    let bytes = build_compiler_info_section(&info).expect("serialize compiler info");
    assert!(bytes.starts_with(COMPILER_INFO_MAGIC));
    assert!(
        bytes.windows(15).any(|w| w == b"Lumina Compiler"),
        "plain-ASCII compiler signature must be present"
    );

    let parsed = parse_compiler_info(&bytes).expect("parse compiler info");
    assert_eq!(parsed.version, "0.2.1");
    assert_eq!(parsed.commit, "abc1234");
    assert!(!parsed.dirty);
    assert_eq!(parsed.timestamp, 0);
    assert_eq!(parsed.host, "windows-x86_64");
    assert_eq!(parsed.tier, 2);
    assert_eq!(parsed.lir_format_version, 6);
    assert_eq!(parsed.locales, "en,zh-CN");
    assert_eq!(parsed.source_files, sources);
    assert!(parsed.marker.contains("Lumina Compiler v0.2.1"));
    assert!(parsed.marker.contains("LuminaCompilerMetadata"));
}

#[test]
fn rejects_invalid_section() {
    assert!(parse_compiler_info(b"NOPE").is_err());
    assert!(parse_compiler_info(b"LUMC").is_err());
}
