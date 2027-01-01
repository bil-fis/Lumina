//! Integration tests for `lumina-i18nc` and the `.i18n` runtime lookup.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_lumina-i18nc"))
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lumina_i18nc_test_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_lumina_i18nc_build() {
    let out = temp_dir("build").join("i18n.bin");
    let run = cli()
        .arg("build")
        .arg(repo_root().join("locales"))
        .arg("--output")
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(
        run.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let bytes = fs::read(&out).unwrap();
    assert_eq!(&bytes[0..5], b"LI18N");
    assert_eq!(u16::from_le_bytes(bytes[5..7].try_into().unwrap()), 1);
    let _ = fs::remove_dir_all(out.parent().unwrap());
}

#[test]
fn test_lumina_i18nc_check_placeholder_mismatch() {
    let dir = temp_dir("mismatch");
    fs::write(
        dir.join("en.lumi"),
        "[metadata]\nlanguage = \"en\"\n[messages.LUM0001]\nmessage = \"expected {expected}, got {got}\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("zh-CN.lumi"),
        "[metadata]\nlanguage = \"zh-CN\"\n[messages.LUM0001]\nmessage = \"期望 {expected}\"\n",
    )
    .unwrap();
    let run = cli().arg("check").arg(&dir).output().unwrap();
    assert_ne!(run.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&run.stderr).contains("placeholder mismatch"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_lumina_i18nc_check_missing_key() {
    let dir = temp_dir("missing");
    fs::write(
        dir.join("en.lumi"),
        "[metadata]\nlanguage = \"en\"\n[messages.LUM0001]\nmessage = \"one\"\n[messages.LUM0002]\nmessage = \"two\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("zh-CN.lumi"),
        "[metadata]\nlanguage = \"zh-CN\"\n[messages.LUM0001]\nmessage = \"一\"\n",
    )
    .unwrap();
    let run = cli().arg("check").arg(&dir).output().unwrap();
    assert_ne!(run.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&run.stderr).contains("missing key"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_lumina_i18nc_dump() {
    let out = temp_dir("dump").join("i18n.bin");
    let _ = cli()
        .arg("build")
        .arg(repo_root().join("locales"))
        .arg("--output")
        .arg(&out)
        .output()
        .unwrap();
    let run = cli().arg("dump").arg(&out).output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("LI18N v1"), "{stdout}");
    assert!(stdout.contains("类型不匹配"), "{stdout}");
    let _ = fs::remove_dir_all(out.parent().unwrap());
}

#[test]
fn test_i18n_lookup_zh_cn() {
    let blob: &'static [u8] = Box::leak(
        lumina_i18nc::build_locales(&repo_root().join("locales"))
            .unwrap()
            .into_boxed_slice(),
    );
    lumina_diag::i18n::register_section_bytes(Some(blob));
    assert_eq!(
        lumina_diag::i18n::lookup("LUM0304.message", "zh-CN"),
        Some("类型不匹配")
    );
}

#[test]
fn test_i18n_lookup_en() {
    let blob: &'static [u8] = Box::leak(
        lumina_i18nc::build_locales(&repo_root().join("locales"))
            .unwrap()
            .into_boxed_slice(),
    );
    lumina_diag::i18n::register_section_bytes(Some(blob));
    assert_eq!(
        lumina_diag::i18n::lookup("LUM0304.message", "en"),
        Some("type mismatch")
    );
}

#[test]
fn test_i18n_lookup_fallback_english() {
    let blob: &'static [u8] = Box::leak(
        lumina_i18nc::build_locales(&repo_root().join("locales"))
            .unwrap()
            .into_boxed_slice(),
    );
    lumina_diag::i18n::register_section_bytes(Some(blob));
    // `ja` is not in the bundle: `lookup` falls back to the default English blob.
    assert_eq!(
        lumina_diag::i18n::lookup("LUM0304.message", "ja"),
        Some("type mismatch")
    );
}
