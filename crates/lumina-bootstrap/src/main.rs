//! Framework-dependent bootstrap.
//!
//! `lumina build` copies this EXE next to `app.dll` and `luminart.dll`. At run
//! time the executable reads itself to find its own directory, extracts the
//! program from `app.dll`'s `.lumina` section, loads `luminart.dll` from the
//! same directory and calls `LuminaRuntimeStart`.

fn main() {
    lumina_bootstrap::run(lumina_bootstrap::RuntimeMode::Dynamic);
}
