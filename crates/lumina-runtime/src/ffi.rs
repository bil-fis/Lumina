//! Dynamic library loading and C ABI marshalling for `extern fn`.
//!
//! FFI is a trust boundary: the declared signature of an `extern fn` must match
//! the exported C function. A mismatched signature can crash the process, and
//! validating it is the caller's responsibility.

use std::collections::HashMap;
use std::ffi::{c_void, CStr, CString};
use std::rc::Rc;

use libffi::middle::{arg, Arg, Cif, CodePtr, Type};
use lumina_lir::{Program, ValueType};

use crate::error::RuntimeError;
use crate::value::Value;

/// Loads dynamic libraries on first use and calls their exported C functions.
///
/// Library handles are cached for the lifetime of the interpreter and are not
/// unloaded explicitly; the operating system reclaims them at process exit.
pub struct FfiRuntime {
    modules: HashMap<String, *mut c_void>,
}

impl Default for FfiRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl FfiRuntime {
    /// Creates an empty FFI runtime with no loaded libraries.
    pub fn new() -> Self {
        Self {
            modules: HashMap::new(),
        }
    }

    /// Loads `dll_name` if not already loaded and returns its module handle.
    fn load_module(&mut self, dll_name: &str) -> Result<*mut c_void, RuntimeError> {
        if let Some(module) = self.modules.get(dll_name) {
            return Ok(*module);
        }
        let module = load_library(dll_name)?;
        self.modules.insert(dll_name.to_owned(), module);
        Ok(module)
    }

    /// Calls the C function `fn_name` exported by `dll_name` using `libffi`.
    ///
    /// `args` and `param_tys` must have the same length; `return_ty` is `None`
    /// for a `void` function. `program` is used to recognize `System.IntPtr`.
    ///
    /// # Safety
    /// The native function's C signature must agree with `param_tys` and
    /// `return_ty`. A mismatch can violate memory safety.
    pub unsafe fn call(
        &mut self,
        program: &Program,
        dll_name: &str,
        fn_name: &str,
        args: &[Value],
        param_tys: &[ValueType],
        return_ty: Option<&ValueType>,
    ) -> Result<Value, RuntimeError> {
        if args.len() != param_tys.len() {
            return Err(RuntimeError::FfiCallFailed {
                message: format!(
                    "{}: expected {} arguments, got {}",
                    fn_name,
                    param_tys.len(),
                    args.len()
                ),
            });
        }

        let module = self.load_module(dll_name)?;
        let symbol = get_symbol(module, dll_name, fn_name)?;

        let c_param_tys = param_tys
            .iter()
            .map(|ty| c_type(program, ty))
            .collect::<Result<Vec<_>, _>>()?;
        let c_return_ty = match return_ty {
            Some(ty) => c_type(program, ty)?,
            None => Type::void(),
        };
        let cif = Cif::new(c_param_tys, c_return_ty);

        let storage = args
            .iter()
            .zip(param_tys.iter())
            .map(|(value, ty)| marshal_arg(program, value, ty))
            .collect::<Result<Vec<_>, _>>()?;
        let ffi_args: Vec<Arg> = storage.iter().map(as_ffi_arg).collect();
        let code_ptr = CodePtr(symbol);

        match return_ty {
            None => {
                cif.call::<()>(code_ptr, &ffi_args);
                Ok(Value::Null)
            }
            Some(ValueType::Bool) => Ok(Value::Bool(cif.call::<i32>(code_ptr, &ffi_args) != 0)),
            Some(ValueType::Int) => Ok(Value::Int(cif.call::<i32>(code_ptr, &ffi_args))),
            Some(ValueType::Long) => Ok(Value::Long(cif.call::<i64>(code_ptr, &ffi_args))),
            Some(ValueType::Float) => Ok(Value::Float(cif.call::<f32>(code_ptr, &ffi_args))),
            Some(ValueType::Double) => Ok(Value::Double(cif.call::<f64>(code_ptr, &ffi_args))),
            Some(ValueType::Char) => {
                #[cfg(windows)]
                let bits = u32::from(cif.call::<u16>(code_ptr, &ffi_args));
                #[cfg(not(windows))]
                let bits = cif.call::<u32>(code_ptr, &ffi_args);
                Ok(Value::Char(
                    char::from_u32(bits).unwrap_or(char::REPLACEMENT_CHARACTER),
                ))
            }
            Some(ValueType::String) => {
                let ptr = cif.call::<*const u8>(code_ptr, &ffi_args);
                if ptr.is_null() {
                    return Ok(Value::Null);
                }
                let text = unsafe { CStr::from_ptr(ptr.cast()) }
                    .to_str()
                    .map_err(|error| RuntimeError::FfiCallFailed {
                        message: format!("returned string is not valid UTF-8: {error}"),
                    })?;
                Ok(Value::String(Rc::from(text)))
            }
            Some(ty) if is_int_ptr(program, ty) => {
                Ok(ptr_value(cif.call::<*mut c_void>(code_ptr, &ffi_args)))
            }
            Some(ty) => Err(RuntimeError::FfiUnsupportedType(ty.clone())),
        }
    }
}

/// Owned storage for marshalled C arguments, kept alive during the call.
enum CArg {
    I32(i32),
    I64(i64),
    F32(f32),
    F64(f64),
    U16(u16),
    #[cfg(not(windows))]
    U32(u32),
    Ptr(*mut c_void),
    Bytes(CString),
}

fn as_ffi_arg(arg_value: &CArg) -> Arg {
    match arg_value {
        CArg::I32(value) => arg(value),
        CArg::I64(value) => arg(value),
        CArg::F32(value) => arg(value),
        CArg::F64(value) => arg(value),
        CArg::U16(value) => arg(value),
        #[cfg(not(windows))]
        CArg::U32(value) => arg(value),
        CArg::Ptr(value) => arg(value),
        CArg::Bytes(value) => {
            let ptr = value.as_ptr();
            arg(&ptr)
        }
    }
}

fn is_int_ptr(program: &Program, ty: &ValueType) -> bool {
    matches!(ty, ValueType::Type(id) if program.types.get(*id as usize).is_some_and(|info| {
        info.name == "System.IntPtr" || info.short_name == "IntPtr"
    }))
}

fn char_type() -> Type {
    #[cfg(windows)]
    {
        Type::u16()
    }
    #[cfg(not(windows))]
    {
        Type::u32()
    }
}

fn c_type(program: &Program, ty: &ValueType) -> Result<Type, RuntimeError> {
    match ty {
        ValueType::Bool => Ok(Type::i32()),
        ValueType::Int => Ok(Type::i32()),
        ValueType::Long => Ok(Type::i64()),
        ValueType::Float => Ok(Type::f32()),
        ValueType::Double => Ok(Type::f64()),
        ValueType::Char => Ok(char_type()),
        ValueType::String => Ok(Type::pointer()),
        _ if is_int_ptr(program, ty) => Ok(Type::pointer()),
        _ => Err(RuntimeError::FfiUnsupportedType(ty.clone())),
    }
}

fn marshal_arg(program: &Program, value: &Value, ty: &ValueType) -> Result<CArg, RuntimeError> {
    match ty {
        ValueType::Bool => Ok(CArg::I32(i32::from(value.as_bool()?))),
        ValueType::Int => Ok(CArg::I32(value.as_int()?)),
        ValueType::Long => Ok(CArg::I64(value.as_long()?)),
        ValueType::Float => Ok(CArg::F32(value.as_float()?)),
        ValueType::Double => Ok(CArg::F64(value.as_double()?)),
        ValueType::Char => {
            let ch = value.as_char()?;
            #[cfg(windows)]
            {
                Ok(CArg::U16(ch as u16))
            }
            #[cfg(not(windows))]
            {
                Ok(CArg::U32(ch as u32))
            }
        }
        ValueType::String => {
            let text = value.as_string()?;
            let bytes = CString::new(text).map_err(|error| RuntimeError::FfiCallFailed {
                message: format!("string argument contains a NUL byte: {error}"),
            })?;
            Ok(CArg::Bytes(bytes))
        }
        _ if is_int_ptr(program, ty) => {
            let bits = match value {
                Value::Null => 0usize,
                Value::Int(number) => *number as usize,
                Value::Long(number) => *number as usize,
                _ => {
                    return Err(RuntimeError::FfiCallFailed {
                        message: format!(
                            "IntPtr argument must be an integer or null, got {}",
                            value.type_name()
                        ),
                    });
                }
            };
            Ok(CArg::Ptr(bits as *mut c_void))
        }
        _ => Err(RuntimeError::FfiUnsupportedType(ty.clone())),
    }
}

fn ptr_value(ptr: *mut c_void) -> Value {
    #[cfg(target_pointer_width = "64")]
    {
        Value::Long(ptr as usize as i64)
    }
    #[cfg(target_pointer_width = "32")]
    {
        Value::Int(ptr as usize as i32)
    }
}

#[cfg(windows)]
unsafe extern "system" {
    fn LoadLibraryW(lp_lib_name: *const u16) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const i8) -> *mut c_void;
    fn GetLastError() -> u32;
}

#[cfg(unix)]
unsafe extern "C" {
    fn dlopen(filename: *const u8, flags: i32) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const u8) -> *mut c_void;
    fn dlerror() -> *const u8;
}

#[cfg(unix)]
const RTLD_LAZY: i32 = 1;

fn load_library(dll_name: &str) -> Result<*mut c_void, RuntimeError> {
    #[cfg(windows)]
    unsafe {
        let wide: Vec<u16> = dll_name.encode_utf16().chain(std::iter::once(0)).collect();
        let module = LoadLibraryW(wide.as_ptr());
        if module.is_null() {
            return Err(RuntimeError::FfiLoadFailed {
                dll: dll_name.to_owned(),
                message: format!("LoadLibraryW failed (Win32 error {})", GetLastError()),
            });
        }
        Ok(module)
    }
    #[cfg(unix)]
    unsafe {
        let name = CString::new(dll_name).map_err(|error| RuntimeError::FfiLoadFailed {
            dll: dll_name.to_owned(),
            message: error.to_string(),
        })?;
        let module = dlopen(name.as_ptr(), RTLD_LAZY);
        if module.is_null() {
            let raw = dlerror();
            let message = if raw.is_null() {
                "dlopen failed".to_owned()
            } else {
                CStr::from_ptr(raw.cast()).to_string_lossy().into_owned()
            };
            return Err(RuntimeError::FfiLoadFailed {
                dll: dll_name.to_owned(),
                message,
            });
        }
        Ok(module)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = dll_name;
        Err(RuntimeError::FfiCallFailed {
            message: "dynamic library loading is unsupported on this platform".to_owned(),
        })
    }
}

fn get_symbol(
    module: *mut c_void,
    dll_name: &str,
    fn_name: &str,
) -> Result<*mut c_void, RuntimeError> {
    let name = CString::new(fn_name).map_err(|error| RuntimeError::FfiSymbolNotFound {
        dll: dll_name.to_owned(),
        symbol: error.to_string(),
    })?;
    #[cfg(windows)]
    let symbol = unsafe { GetProcAddress(module, name.as_ptr().cast()) };
    #[cfg(unix)]
    let symbol = unsafe {
        // Clear any stale error before resolving the symbol.
        dlerror();
        dlsym(module, name.as_ptr())
    };
    #[cfg(not(any(windows, unix)))]
    let symbol = {
        let _ = module;
        std::ptr::null_mut()
    };
    if symbol.is_null() {
        return Err(RuntimeError::FfiSymbolNotFound {
            dll: dll_name.to_owned(),
            symbol: fn_name.to_owned(),
        });
    }
    Ok(symbol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_lir::{Chunk, ChunkKind, Op, ReturnKind};

    fn empty_program() -> Program {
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
            types: Vec::new(),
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

    #[cfg(windows)]
    #[test]
    fn test_module_handle_is_cached() {
        let program = empty_program();
        let mut ffi = FfiRuntime::new();
        for _ in 0..2 {
            let pid = unsafe {
                ffi.call(
                    &program,
                    "kernel32.dll",
                    "GetCurrentProcessId",
                    &[],
                    &[],
                    Some(&ValueType::Int),
                )
            }
            .expect("GetCurrentProcessId");
            assert!(pid.as_int().expect("int") > 0);
        }
        assert_eq!(ffi.modules.len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn test_failed_load_is_not_cached() {
        let program = empty_program();
        let mut ffi = FfiRuntime::new();
        let error = unsafe {
            ffi.call(
                &program,
                "nonexistent_xyz.dll",
                "Foo",
                &[],
                &[],
                Some(&ValueType::Int),
            )
        }
        .expect_err("load should fail");
        assert!(
            matches!(error, RuntimeError::FfiLoadFailed { ref message, .. } if !message.is_empty())
        );
        assert!(ffi.modules.is_empty());
    }
}
