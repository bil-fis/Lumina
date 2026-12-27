//! Single-file bootstrap.
//!
//! The runtime is linked into this executable and `lumina build --single-file`
//! appends the serialized program to it, so the result runs without any
//! neighbouring files and never extracts anything to disk.

fn main() {
    lumina_bootstrap::run(lumina_bootstrap::RuntimeMode::Static);
}
