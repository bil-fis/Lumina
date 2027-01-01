//! Tests for dynamic `extern fn` calls through `FfiRuntime`.

use std::rc::Rc;

use lumina_lir::{Chunk, ChunkKind, LirTypeInfo, LirTypeKind, Op, Program, ReturnKind, ValueType};
use lumina_runtime::{ffi::FfiRuntime, RuntimeError, Value};

fn program() -> Program {
    Program {
        chunks: vec![Chunk {
            id: 0,
            name: "test".to_owned(),
            ops: vec![Op::RetVoid],
            constants: Vec::new(),
            locals: Vec::new(),
            arg_count: 0,
            return_kind: ReturnKind::Void,
            kind: ChunkKind::Method,
            max_stack: 0,
            is_static: true,
            exception_table: Vec::new(),
            safepoints: Vec::new(),
            stack_maps: Vec::new(),
        }],
        entry: Some(0),
        types: vec![LirTypeInfo {
            name: "System.IntPtr".to_owned(),
            short_name: "IntPtr".to_owned(),
            parent: None,
            local_fields: Vec::new(),
            total_field_count: 0,
            vtable: Vec::new(),
            local_methods: Vec::new(),
            kind: LirTypeKind::Class,
            builtin_kind: None,
        }],
        fields: Vec::new(),
        methods: Vec::new(),
        host_functions: Vec::new(),
        extern_functions: Vec::new(),
        clr_methods: Vec::new(),
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        method_handles: Vec::new(),
        type_init_chunks: Vec::new(),
    }
}

fn call(
    dll: &str,
    symbol: &str,
    args: &[Value],
    param_tys: &[ValueType],
    return_ty: Option<ValueType>,
) -> Result<Value, RuntimeError> {
    let program = program();
    unsafe { FfiRuntime::new().call(&program, dll, symbol, args, param_tys, return_ty.as_ref()) }
}

#[cfg(windows)]
mod windows {
    use super::*;

    #[test]
    fn test_ffi_get_current_process_id() {
        let value = call(
            "kernel32.dll",
            "GetCurrentProcessId",
            &[],
            &[],
            Some(ValueType::Int),
        )
        .expect("GetCurrentProcessId");
        assert!(value.as_int().expect("int") > 0);
    }

    #[test]
    fn test_ffi_get_tick_count() {
        let value = call(
            "kernel32.dll",
            "GetTickCount",
            &[],
            &[],
            Some(ValueType::Int),
        )
        .expect("GetTickCount");
        assert_ne!(value.as_int().expect("int"), 0);
    }

    #[test]
    fn test_ffi_lstrlen() {
        let value = call(
            "kernel32.dll",
            "lstrlenA",
            &[Value::String(Rc::from("hello"))],
            &[ValueType::String],
            Some(ValueType::Int),
        )
        .expect("lstrlenA");
        assert_eq!(value.as_int().expect("int"), 5);
    }

    #[test]
    fn test_ffi_lstrlen_empty() {
        let value = call(
            "kernel32.dll",
            "lstrlenA",
            &[Value::String(Rc::from(""))],
            &[ValueType::String],
            Some(ValueType::Int),
        )
        .expect("lstrlenA");
        assert_eq!(value.as_int().expect("int"), 0);
    }

    #[test]
    fn test_ffi_math_sqrt() {
        let value = call(
            "msvcrt.dll",
            "sqrt",
            &[Value::Double(16.0)],
            &[ValueType::Double],
            Some(ValueType::Double),
        )
        .expect("sqrt");
        assert_eq!(value.as_double().expect("double"), 4.0);
    }

    #[test]
    fn test_ffi_void_return() {
        let value = call(
            "kernel32.dll",
            "Sleep",
            &[Value::Int(0)],
            &[ValueType::Int],
            None,
        )
        .expect("Sleep");
        assert_eq!(value, Value::Null);
    }

    #[test]
    fn test_ffi_intptr_return() {
        let int_ptr = ValueType::Type(0);
        let value = call(
            "user32.dll",
            "GetDesktopWindow",
            &[],
            &[],
            Some(int_ptr.clone()),
        )
        .expect("GetDesktopWindow");
        match value {
            Value::Long(handle) => assert_ne!(handle, 0),
            Value::Int(handle) => assert_ne!(handle, 0),
            other => panic!("expected IntPtr handle, got {other:?}"),
        }
    }

    #[test]
    fn test_ffi_intptr_arg() {
        let int_ptr = ValueType::Type(0);
        let handle = call(
            "kernel32.dll",
            "GetCurrentProcess",
            &[],
            &[],
            Some(int_ptr.clone()),
        )
        .expect("GetCurrentProcess");
        let pid = call(
            "kernel32.dll",
            "GetProcessId",
            &[handle],
            &[int_ptr],
            Some(ValueType::Int),
        )
        .expect("GetProcessId");
        assert!(pid.as_int().expect("int") > 0);
    }

    #[test]
    fn test_ffi_intptr_null_arg() {
        let value = call(
            "user32.dll",
            "IsWindow",
            &[Value::Null],
            &[ValueType::Type(0)],
            Some(ValueType::Int),
        )
        .expect("IsWindow");
        assert_eq!(value.as_int().expect("int"), 0);
    }

    #[test]
    fn test_ffi_unsupported_type() {
        let error = call(
            "kernel32.dll",
            "GetCurrentProcessId",
            &[Value::Null],
            &[ValueType::Object],
            Some(ValueType::Int),
        )
        .expect_err("object argument should be rejected");
        assert!(matches!(error, RuntimeError::FfiUnsupportedType(_)));
    }

    #[test]
    fn test_ffi_load_library_failure() {
        let error = call("nonexistent_xyz.dll", "Foo", &[], &[], Some(ValueType::Int))
            .expect_err("load should fail");
        assert!(
            matches!(error, RuntimeError::FfiLoadFailed { .. }),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn test_ffi_symbol_not_found() {
        let error = call(
            "kernel32.dll",
            "NoSuchFunctionXYZ",
            &[],
            &[],
            Some(ValueType::Int),
        )
        .expect_err("symbol lookup should fail");
        assert!(
            matches!(
                error,
                RuntimeError::FfiSymbolNotFound { ref dll, ref symbol }
                    if dll == "kernel32.dll" && symbol == "NoSuchFunctionXYZ"
            ),
            "unexpected error: {error}"
        );
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;

    #[test]
    fn test_ffi_linux_getpid() {
        let value = call("libc.so.6", "getpid", &[], &[], Some(ValueType::Int)).expect("getpid");
        assert!(value.as_int().expect("int") > 0);
    }

    #[test]
    fn test_ffi_linux_strlen() {
        let value = call(
            "libc.so.6",
            "strlen",
            &[Value::String(Rc::from("hello"))],
            &[ValueType::String],
            Some(ValueType::Int),
        )
        .expect("strlen");
        assert_eq!(value.as_int().expect("int"), 5);
    }

    #[test]
    fn test_ffi_linux_intptr_arg() {
        let ptr = call(
            "libc.so.6",
            "malloc",
            &[Value::Long(16)],
            &[ValueType::Long],
            Some(ValueType::Type(0)),
        )
        .expect("malloc");
        let value = call("libc.so.6", "free", &[ptr], &[ValueType::Type(0)], None).expect("free");
        assert_eq!(value, Value::Null);
    }

    #[test]
    fn test_ffi_load_library_failure() {
        let error = call("nonexistent_xyz.so", "Foo", &[], &[], Some(ValueType::Int))
            .expect_err("load should fail");
        assert!(matches!(error, RuntimeError::FfiLoadFailed { .. }));
    }

    #[test]
    fn test_ffi_symbol_not_found() {
        let error = call(
            "libc.so.6",
            "NoSuchFunctionXYZ",
            &[],
            &[],
            Some(ValueType::Int),
        )
        .expect_err("symbol lookup should fail");
        assert!(matches!(error, RuntimeError::FfiSymbolNotFound { .. }));
    }
}
