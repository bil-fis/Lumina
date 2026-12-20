//! Native runtime DLL for Lumina programs.
//!
//! Exposes a stable C ABI: three standalone symbols plus a function-pointer
//! table (`LuminaRuntimeApi`) for hosts that prefer indirect dispatch.

use lumina_runtime::{Interpreter, RuntimeError, Value};

/// ABI version returned by [`LuminaRuntimeVersion`].
pub const RUNTIME_API_VERSION: u32 = 1;

/// C-compatible table of runtime entry points and optional services.
#[repr(C)]
pub struct LuminaRuntimeApi {
    /// ABI version of this table.
    pub version: u32,
    /// Entry point that runs a serialized program.
    pub program_start: unsafe extern "C" fn(
        program_blob: *const u8,
        program_blob_len: usize,
        args: *const *const u8,
        args_len: usize,
    ) -> i32,
    /// Optional garbage-collector allocation hook.
    pub gc_alloc: Option<unsafe extern "C" fn(usize) -> *mut u8>,
    /// Optional GC safepoint hook.
    pub gc_safepoint: Option<unsafe extern "C" fn()>,
    /// Optional string-concatenation hook.
    pub string_concat:
        Option<unsafe extern "C" fn(*const u8, usize, *const u8, usize) -> *mut u8>,
    /// Optional throw hook.
    pub throw: Option<unsafe extern "C" fn(*const u8) -> !>,
    /// Optional string-free hook.
    pub free_string: Option<unsafe extern "C" fn(*mut u8)>,
}

/// Converts a C string array into owned Rust strings.
///
/// # Safety
/// `args` must point to `args_len` valid NUL-terminated C strings, or be null
/// when `args_len == 0`.
unsafe fn decode_args(args: *const *const u8, args_len: usize) -> Vec<String> {
    if args.is_null() || args_len == 0 {
        return Vec::new();
    }
    let mut result = Vec::with_capacity(args_len);
    for index in 0..args_len {
        let ptr = *args.add(index);
        if ptr.is_null() {
            result.push(String::new());
            continue;
        }
        result.push(
            std::ffi::CStr::from_ptr(ptr as *const std::os::raw::c_char)
                .to_string_lossy()
                .into_owned(),
        );
    }
    result
}

/// Runs a serialized Lumina program and returns its process exit code.
///
/// # Safety
/// `program_blob` must point to `program_blob_len` bytes of a valid `.lumina`
/// blob; `args` must satisfy the contract of [`decode_args`].
#[no_mangle]
pub unsafe extern "C" fn LuminaRuntimeStart(
    program_blob: *const u8,
    program_blob_len: usize,
    args: *const *const u8,
    args_len: usize,
) -> i32 {
    if program_blob.is_null() || program_blob_len == 0 {
        return 1;
    }
    let bytes = std::slice::from_raw_parts(program_blob, program_blob_len);
    let program = match lumina_lir::deserialize_program(bytes) {
        Ok(program) => program,
        Err(_) => return 1,
    };
    let Some(entry) = program.entry else {
        return 1;
    };
    let verified = match lumina_lir::verify(&program) {
        Ok(verified) => verified,
        Err(_) => return 1,
    };

    let mut interp = Interpreter::new();
    interp.register_host_fns(lumina_stdlib::host_fns());
    interp.set_program_args(decode_args(args, args_len));
    match interp.execute_program(&program, &verified, entry, Vec::new()) {
        Ok(Value::Int(code)) => code,
        Ok(_) => 0,
        Err(RuntimeError::Exception { value, trace }) => {
            eprintln!("uncaught exception: {value:?}");
            for frame in trace.iter().rev() {
                eprintln!("  at {}", frame.method_name);
            }
            1
        }
        Err(error) => {
            eprintln!("runtime error: {error}");
            1
        }
    }
}

/// Returns the runtime ABI version.
#[no_mangle]
pub extern "C" fn LuminaRuntimeVersion() -> u32 {
    RUNTIME_API_VERSION
}

/// Returns a pointer to the static runtime API table.
#[no_mangle]
pub extern "C" fn LuminaGetRuntimeApi() -> *const LuminaRuntimeApi {
    &API_TABLE
}

static API_TABLE: LuminaRuntimeApi = LuminaRuntimeApi {
    version: RUNTIME_API_VERSION,
    program_start: LuminaRuntimeStart,
    gc_alloc: None,
    gc_safepoint: None,
    string_concat: None,
    throw: None,
    free_string: None,
};

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_lir::{Chunk, ChunkKind, Op, Program, ReturnKind};

    fn simple_program() -> Program {
        Program {
            chunks: vec![Chunk {
                id: 0,
                name: "main".to_owned(),
                ops: vec![Op::PushInt(0), Op::RetValue],
                constants: Vec::new(),
                locals: Vec::new(),
                arg_count: 0,
                return_kind: ReturnKind::Value,
                kind: ChunkKind::Entry,
                max_stack: 2,
                is_static: true,
                exception_table: Vec::new(),
            }],
            entry: Some(0),
            types: Vec::new(),
            fields: Vec::new(),
            methods: Vec::new(),
            // The DLL always registers the full stdlib host table; a real
            // program's metadata must match that length.
            host_functions: (0..lumina_stdlib::host_fns().len())
                .map(|index| lumina_lir::HostFnMeta {
                    name: format!("host{index}"),
                    arg_count: 0,
                    returns_value: false,
                })
                .collect(),
            type_init_chunks: Vec::new(),
        }
    }

    #[test]
    fn test_get_runtime_api_version() {
        assert_eq!(LuminaRuntimeVersion(), RUNTIME_API_VERSION);
        unsafe {
            let api = LuminaGetRuntimeApi();
            assert!(!api.is_null());
            assert_eq!((*api).version, RUNTIME_API_VERSION);
            assert!((*api).gc_alloc.is_none());
        }
    }

    #[test]
    fn test_lumina_runtime_start_simple() {
        let blob =
            lumina_lir::serialize_program(&simple_program()).expect("serialize should succeed");
        let code = unsafe { LuminaRuntimeStart(blob.as_ptr(), blob.len(), std::ptr::null(), 0) };
        assert_eq!(code, 0);
    }

    #[test]
    fn test_dll_exports() {
        // Taking the addresses proves all three symbols are exported.
        let version_fn: extern "C" fn() -> u32 = LuminaRuntimeVersion;
        let start_fn: unsafe extern "C" fn(*const u8, usize, *const *const u8, usize) -> i32 =
            LuminaRuntimeStart;
        let api_fn: extern "C" fn() -> *const LuminaRuntimeApi = LuminaGetRuntimeApi;
        assert_eq!(version_fn(), RUNTIME_API_VERSION);
        assert!(!api_fn().is_null());
        let _ = start_fn as usize;
    }
}
