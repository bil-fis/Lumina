//! Single-file bootstrap.
//!
//! The runtime is linked into this executable and `lumina build --single-file`
//! appends the serialized program to it, so the result runs without any
//! neighbouring files and never extracts anything to disk.

include!(concat!(env!("OUT_DIR"), "/i18n_section.rs"));

fn main() {
    lumina_diag::i18n::init();
    lumina_diag::i18n::register_section_bytes(Some(i18n_blob()));
    lumina_bootstrap::run(lumina_bootstrap::RuntimeMode::Static);
}
