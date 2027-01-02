//! Framework-dependent bootstrap.
//!
//! `lumina build` copies this EXE next to `app.dll` and `luminart.dll`. At run
//! time the executable reads itself to find its own directory, extracts the
//! program from `app.dll`'s `.lumina` section, loads `luminart.dll` from the
//! same directory and calls `LuminaRuntimeStart`.

include!(concat!(env!("OUT_DIR"), "/i18n_section.rs"));

fn main() {
    lumina_diag::i18n::init();
    lumina_diag::i18n::register_section_bytes(Some(i18n_blob()));
    lumina_bootstrap::run(lumina_bootstrap::RuntimeMode::Dynamic);
}
