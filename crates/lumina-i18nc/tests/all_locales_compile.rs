//! Regression tests: every `*.lumi` in `locales/` must compile and end up in
//! the built `.i18n` blob — adding a locale file must never require manual
//! registration anywhere.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Repo-root `locales/` directory, located relative to this crate.
fn locales_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("locales")
}

fn lumi_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", dir.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("lumi"))
        .collect();
    files.sort();
    files
}

#[test]
fn every_lumi_in_locales_compiles() {
    let files = lumi_files(&locales_dir());
    assert!(
        files.len() >= 2,
        "expected at least 2 locale files in locales/, found {}",
        files.len()
    );
    for file in &files {
        let locale = lumina_i18nc::load_locale_file(file)
            .unwrap_or_else(|error| panic!("{} failed to parse: {error}", file.display()));
        assert!(
            !locale.messages.is_empty(),
            "{} has no translations",
            file.display()
        );
    }
}

#[test]
fn build_blob_includes_all_locales() {
    let dir = locales_dir();
    let expected: BTreeSet<String> = lumi_files(&dir)
        .iter()
        .map(|file| {
            lumina_i18nc::load_locale_file(file)
                .unwrap_or_else(|error| panic!("{} failed to parse: {error}", file.display()))
                .language
        })
        .collect();
    assert!(expected.len() >= 2);

    let blob = lumina_i18nc::build_locales(&dir)
        .unwrap_or_else(|error| panic!("build_locales failed: {error}"));
    let blob_path = std::env::temp_dir().join("lumina_i18nc_all_locales_test.bin");
    fs::write(&blob_path, &blob)
        .unwrap_or_else(|error| panic!("cannot write {}: {error}", blob_path.display()));
    let dump = lumina_i18nc::dump_blob(&blob_path)
        .unwrap_or_else(|error| panic!("dump_blob failed: {error}"));
    let _ = fs::remove_file(&blob_path);

    for language in &expected {
        // dump lines look like `[0] en (English) — 276 messages`.
        assert!(
            dump.contains(&format!("] {language} (")),
            "built blob is missing locale `{language}`\n{dump}"
        );
    }
}
