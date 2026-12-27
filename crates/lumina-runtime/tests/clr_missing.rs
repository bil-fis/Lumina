//! Verifies `ClrRuntimeNotFound` when no `hostfxr` is available.

use lumina_runtime::{ClrRuntime, RuntimeError};

#[test]
fn test_clr_missing_hostfxr() {
    std::env::set_var("LUMINA_HOSTFXR_PATH", "nonexistent_hostfxr.dll");
    let error = match ClrRuntime::new("runtime_config.json") {
        Ok(_) => panic!("expected ClrRuntimeNotFound"),
        Err(error) => error,
    };
    assert!(matches!(error, RuntimeError::ClrRuntimeNotFound));
}
