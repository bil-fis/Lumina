//! .NET CLR host integration through the `hostfxr` C API.
//!
//! `hostfxr` is loaded on demand when a program contains `Op::CallClr`. Each
//! interpreter owns its CLR host handle; there is no shared global state.

pub mod json;

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr;

use libffi::middle::{arg as ffi_arg, Arg, Cif, CodePtr, Type};
use lumina_lir::ValueType;

use crate::error::RuntimeError;
use crate::value::Value;

/// `hostfxr_initialize_for_runtime_config` signature.
type HostFxrInitializeFn = unsafe extern "C" fn(*const u16, *const c_void, *mut *mut c_void) -> i32;
/// `hostfxr_get_runtime_delegate` signature.
type HostFxrGetDelegateFn = unsafe extern "C" fn(*mut c_void, i32, *mut *mut c_void) -> i32;
/// `hdt_load_assembly_and_get_function_pointer` delegate signature.
type LoadAssemblyFn = unsafe extern "C" fn(
    *const u16,
    *const u16,
    *const u16,
    *const u16,
    *mut c_void,
    *mut *mut c_void,
) -> i32;

/// `hdt_load_assembly_and_get_function_pointer` delegate type.
const HDT_LOAD_ASSEMBLY_AND_GET_FUNCTION_POINTER: i32 = 5;

#[cfg(windows)]
type LibraryHandle = *mut c_void;

#[cfg(windows)]
unsafe extern "system" {
    fn LoadLibraryW(path: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const i8) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
}

/// A loaded .NET CLR host capable of invoking CLR methods.
pub struct ClrRuntime {
    load_fn: LoadAssemblyFn,
    /// `<DotNetReference>` names preloaded after initialization (CLR-9).
    references: Vec<String>,
    #[cfg(windows)]
    module: LibraryHandle,
}

fn to_utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn find_hostfxr_dll() -> Result<PathBuf, RuntimeError> {
    if let Ok(path) = std::env::var("LUMINA_HOSTFXR_PATH") {
        let candidate = PathBuf::from(path);
        return if candidate.exists() {
            Ok(candidate)
        } else {
            Err(RuntimeError::ClrRuntimeNotFound)
        };
    }
    let mut roots = Vec::new();
    if let Ok(root) = std::env::var("DOTNET_ROOT") {
        roots.push(PathBuf::from(root));
    }
    roots.push(PathBuf::from(r"C:\Program Files\dotnet"));

    for root in roots {
        let fxr_dir = root.join("host").join("fxr");
        let Ok(entries) = std::fs::read_dir(&fxr_dir) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for version in versions {
            let candidate = version.join("hostfxr.dll");
            if candidate.exists() {
                return Ok(candidate);
            }
        }
    }
    Err(RuntimeError::ClrRuntimeNotFound)
}

#[cfg(not(windows))]
fn find_hostfxr_dll() -> Result<PathBuf, RuntimeError> {
    Err(RuntimeError::ClrRuntimeNotFound)
}

impl ClrRuntime {
    /// Initializes a CLR host from a `.runtimeconfig.json` file.
    pub fn new(runtime_config_path: &str) -> Result<Self, RuntimeError> {
        let hostfxr_path = find_hostfxr_dll()?;
        let config = to_utf16(runtime_config_path);
        #[cfg(windows)]
        let module = unsafe { LoadLibraryW(to_utf16(&hostfxr_path.to_string_lossy()).as_ptr()) };
        #[cfg(windows)]
        if module.is_null() {
            return Err(RuntimeError::ClrInitFailed {
                message: format!("cannot load {}", hostfxr_path.display()),
            });
        }
        #[cfg(windows)]
        let initialize = unsafe {
            GetProcAddress(
                module,
                c"hostfxr_initialize_for_runtime_config".as_ptr().cast(),
            )
        };
        #[cfg(windows)]
        let get_delegate =
            unsafe { GetProcAddress(module, c"hostfxr_get_runtime_delegate".as_ptr().cast()) };
        #[cfg(windows)]
        if initialize.is_null() || get_delegate.is_null() {
            unsafe { FreeLibrary(module) };
            return Err(RuntimeError::ClrInitFailed {
                message: "hostfxr exports missing".to_owned(),
            });
        }
        #[cfg(windows)]
        let initialize: HostFxrInitializeFn = unsafe { std::mem::transmute(initialize) };
        #[cfg(windows)]
        let get_delegate: HostFxrGetDelegateFn = unsafe { std::mem::transmute(get_delegate) };

        let mut context: *mut c_void = ptr::null_mut();
        let rc = unsafe { initialize(config.as_ptr(), ptr::null(), &mut context) };
        if rc != 0 || context.is_null() {
            #[cfg(windows)]
            unsafe {
                FreeLibrary(module)
            };
            return Err(RuntimeError::ClrInitFailed {
                message: format!("hostfxr_initialize_for_runtime_config returned {rc:#x}"),
            });
        }

        let mut delegate: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            get_delegate(
                context,
                HDT_LOAD_ASSEMBLY_AND_GET_FUNCTION_POINTER,
                &mut delegate,
            )
        };
        if rc != 0 || delegate.is_null() {
            #[cfg(windows)]
            unsafe {
                FreeLibrary(module)
            };
            return Err(RuntimeError::ClrInitFailed {
                message: format!("hostfxr_get_runtime_delegate returned {rc:#x}"),
            });
        }

        let runtime = Self {
            load_fn: unsafe { std::mem::transmute::<*mut c_void, LoadAssemblyFn>(delegate) },
            references: Vec::new(),
            #[cfg(windows)]
            module,
        };
        let mut runtime = runtime;
        // Preload `<DotNetReference>` assemblies (CLR-9).
        if let Ok(config_text) = std::fs::read_to_string(runtime_config_path) {
            let names = json::parse_string_array_field(&config_text, "dotnetReferences");
            if !names.is_empty() {
                if let Err(error) = runtime.preload_assemblies(&names) {
                    eprintln!("warning: CLR reference preload failed: {error}");
                } else {
                    runtime.references = names;
                }
            }
        }
        Ok(runtime)
    }

    /// Loads every `<DotNetReference>` assembly through the bridge (CLR-9).
    fn preload_assemblies(&self, names: &[String]) -> Result<(), RuntimeError> {
        let names_json = json::write_string_array(names);
        let names_wide = to_utf16(&names_json);
        let fn_ptr = self.load_bridge_fn("PreloadAssemblies")?;
        let cif = Cif::new(vec![Type::pointer()], Type::void());
        unsafe {
            cif.call::<()>(CodePtr(fn_ptr), &[ffi_arg(&names_wide.as_ptr())]);
        }
        Ok(())
    }

    /// Returns the `<DotNetReference>` names preloaded by this runtime.
    pub fn references(&self) -> &[String] {
        &self.references
    }

    /// Invokes a CLR method with the given arguments.
    ///
    /// All calls route through the bridge (CLR-6/7/8): `Console.WriteLine`
    /// uses typed overloads, `Console.ReadLine` returns a string pointer, and
    /// every other method goes through the generic reflection `Invoke` entry.
    pub fn call_clr_method(
        &self,
        type_name: &str,
        method_name: &str,
        args: &[Value],
        param_tys: &[ValueType],
        _return_ty: Option<&ValueType>,
    ) -> Result<Value, RuntimeError> {
        let orig_type_name = type_name.to_owned();
        let orig_method_name = method_name.to_owned();
        // `System.Console.WriteLine` is not `[UnmanagedCallersOnly]`, so hostfxr
        // cannot hand out a direct function pointer (it returns 0x80004003).
        // Route every call through the `UnmanagedCallersOnly` bridge instead.
        let bridge_method_name = if type_name == "System.Console" && method_name == "ReadLine" {
            Some("ReadLine")
        } else if type_name == "System.Console" {
            bridge_write_line_method(param_tys.first())
        } else {
            Some("Invoke")
        };
        let (assembly_path, resolved_type, resolved_method) = if let Some(name) = bridge_method_name
        {
            let path = bridge_assembly_path()?;
            (
                Some(path.to_string_lossy().into_owned()),
                BRIDGE_TYPE_NAME.to_owned(),
                name.to_owned(),
            )
        } else {
            return Err(RuntimeError::ClrUnsupportedType(
                param_tys.first().cloned().unwrap_or(ValueType::Object),
            ));
        };
        let is_invoke = resolved_method == "Invoke";
        let returns_pointer = is_invoke || resolved_method == "ReadLine";
        let assembly_path = assembly_path.as_deref().map(to_utf16);
        let type_name = to_utf16(&resolved_type);
        let method_name = to_utf16(&resolved_method);
        let mut fn_ptr: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            (self.load_fn)(
                assembly_path
                    .as_ref()
                    .map_or(ptr::null_mut(), |path| path.as_ptr()),
                type_name.as_ptr(),
                method_name.as_ptr(),
                // `UNMANAGEDCALLERSONLY_METHOD` is `(const char_t*)-1`.
                usize::MAX as *const u16,
                ptr::null_mut(),
                &mut fn_ptr,
            )
        };
        if rc != 0 || fn_ptr.is_null() {
            return Err(RuntimeError::ClrMethodNotFound {
                type_name: resolved_type,
                method_name: resolved_method,
                message: format!("load_assembly_and_get_function_pointer returned {rc:#x}"),
            });
        }
        // Build the native call frame with libffi, marshalling `System.String`
        // as a UTF-16 pointer. Typed storage outlives `call_args` (CLR-6).
        let mut wide_storage: Vec<Vec<u16>> = Vec::with_capacity(args.len());
        let mut int_storage: Vec<i32> = vec![0; args.len()];
        let mut long_storage: Vec<i64> = vec![0; args.len()];
        let mut float_storage: Vec<f32> = vec![0.0; args.len()];
        let mut double_storage: Vec<f64> = vec![0.0; args.len()];
        let mut char_storage: Vec<u16> = vec![0; args.len()];
        let mut c_param_tys: Vec<Type> = Vec::with_capacity(param_tys.len());
        for (index, (arg, ty)) in args.iter().zip(param_tys.iter()).enumerate() {
            match (arg, ty) {
                (Value::String(text), ValueType::String) => {
                    wide_storage.push(to_utf16(text));
                    c_param_tys.push(Type::pointer());
                }
                (Value::Null, ValueType::String | ValueType::Object) => {
                    wide_storage.push(Vec::new());
                    c_param_tys.push(Type::pointer());
                }
                (Value::Int(value), ValueType::Int) => {
                    int_storage[index] = *value;
                    c_param_tys.push(Type::i32());
                }
                (Value::Bool(value), ValueType::Bool) => {
                    int_storage[index] = i32::from(*value);
                    c_param_tys.push(Type::i32());
                }
                (Value::Long(value), ValueType::Long) => {
                    long_storage[index] = *value;
                    c_param_tys.push(Type::i64());
                }
                (Value::Float(value), ValueType::Float) => {
                    float_storage[index] = *value;
                    c_param_tys.push(Type::f32());
                }
                (Value::Double(value), ValueType::Double) => {
                    double_storage[index] = *value;
                    c_param_tys.push(Type::f64());
                }
                (Value::Char(value), ValueType::Char) => {
                    char_storage[index] = u16::try_from(*value)
                        .map_err(|_| RuntimeError::ClrUnsupportedType(ty.clone()))?;
                    c_param_tys.push(Type::u16());
                }
                _ => {
                    return Err(RuntimeError::ClrUnsupportedType(ty.clone()));
                }
            }
        }
        let ptr_storage: Vec<*const u16> = wide_storage
            .iter()
            .map(|wide| {
                if wide.is_empty() {
                    ptr::null()
                } else {
                    wide.as_ptr()
                }
            })
            .collect();
        let bridge_length = wide_storage
            .first()
            .map_or(0, |wide| wide.len().saturating_sub(1) as i32);
        let invoke_type = if is_invoke {
            to_utf16(&orig_type_name)
        } else {
            Vec::new()
        };
        let invoke_method = if is_invoke {
            to_utf16(&orig_method_name)
        } else {
            Vec::new()
        };
        let invoke_args_json = if is_invoke {
            to_utf16(&json::write_args_json(args, param_tys)?)
        } else {
            Vec::new()
        };
        let invoke_ptrs = [
            invoke_type.as_ptr(),
            invoke_method.as_ptr(),
            invoke_args_json.as_ptr(),
        ];
        let (c_param_tys, call_args) = if is_invoke {
            // Generic reflection bridge (CLR-8): type name, method name and a
            // JSON argument array; all UTF-16 pointers.
            (
                vec![Type::pointer(); 3],
                vec![
                    ffi_arg(&invoke_ptrs[0]),
                    ffi_arg(&invoke_ptrs[1]),
                    ffi_arg(&invoke_ptrs[2]),
                ],
            )
        } else if resolved_method == "WriteLine" {
            // The bridge entry point is selected by parameter type (CLR-6);
            // the string overload takes a UTF-16 pointer plus code-unit length.
            let call_args: Vec<Arg> = match param_tys.first() {
                Some(ValueType::String) => {
                    vec![ffi_arg(&ptr_storage[0]), ffi_arg(&bridge_length)]
                }
                Some(ValueType::Int) => vec![ffi_arg(&int_storage[0])],
                Some(ValueType::Long) => vec![ffi_arg(&long_storage[0])],
                Some(ValueType::Float) => vec![ffi_arg(&float_storage[0])],
                Some(ValueType::Double) => vec![ffi_arg(&double_storage[0])],
                Some(ValueType::Bool) => vec![ffi_arg(&int_storage[0])],
                Some(ValueType::Char) => vec![ffi_arg(&char_storage[0])],
                _ => Vec::new(),
            };
            let c_param_tys: Vec<Type> = match param_tys.first() {
                Some(ValueType::String) => vec![Type::pointer(), Type::i32()],
                Some(ValueType::Int) => vec![Type::i32()],
                Some(ValueType::Long) => vec![Type::i64()],
                Some(ValueType::Float) => vec![Type::f32()],
                Some(ValueType::Double) => vec![Type::f64()],
                Some(ValueType::Bool) => vec![Type::i32()],
                Some(ValueType::Char) => vec![Type::u16()],
                _ => Vec::new(),
            };
            (c_param_tys, call_args)
        } else {
            let mut call_args: Vec<Arg> = Vec::with_capacity(args.len());
            for (index, ty) in param_tys.iter().enumerate() {
                let value = match ty {
                    ValueType::String | ValueType::Object => ffi_arg(&ptr_storage[index]),
                    ValueType::Int | ValueType::Bool => ffi_arg(&int_storage[index]),
                    ValueType::Long => ffi_arg(&long_storage[index]),
                    ValueType::Float => ffi_arg(&float_storage[index]),
                    ValueType::Double => ffi_arg(&double_storage[index]),
                    ValueType::Char => ffi_arg(&char_storage[index]),
                    _ => return Err(RuntimeError::ClrUnsupportedType(ty.clone())),
                };
                call_args.push(value);
            }
            (c_param_tys, call_args)
        };
        let cif = Cif::new(
            c_param_tys,
            if returns_pointer {
                Type::pointer()
            } else {
                Type::void()
            },
        );
        if returns_pointer {
            let result: *mut u16 = unsafe { cif.call(CodePtr(fn_ptr), &call_args) };
            let text = unsafe { read_utf16_string(result) };
            self.free_bridge_pointer(result)?;
            if is_invoke {
                json::parse_result_json(&text)
            } else {
                Ok(Value::String(text.into()))
            }
        } else {
            unsafe {
                cif.call::<()>(CodePtr(fn_ptr), &call_args);
            }
            Ok(Value::Null)
        }
    }

    /// Loads a bridge method's native entry point by name.
    fn load_bridge_fn(&self, method: &str) -> Result<*mut c_void, RuntimeError> {
        let assembly_path = to_utf16(&bridge_assembly_path()?.to_string_lossy());
        let type_name = to_utf16(BRIDGE_TYPE_NAME);
        let method_name = to_utf16(method);
        let mut fn_ptr: *mut c_void = ptr::null_mut();
        let rc = unsafe {
            (self.load_fn)(
                assembly_path.as_ptr(),
                type_name.as_ptr(),
                method_name.as_ptr(),
                // `UNMANAGEDCALLERSONLY_METHOD` is `(const char_t*)-1`.
                usize::MAX as *const u16,
                ptr::null_mut(),
                &mut fn_ptr,
            )
        };
        if rc != 0 || fn_ptr.is_null() {
            return Err(RuntimeError::ClrMethodNotFound {
                type_name: BRIDGE_TYPE_NAME.to_owned(),
                method_name: method.to_owned(),
                message: format!("load_assembly_and_get_function_pointer returned {rc:#x}"),
            });
        }
        Ok(fn_ptr)
    }

    /// Frees a pointer the bridge allocated with `Marshal.StringToHGlobalUni`.
    fn free_bridge_pointer(&self, ptr: *mut u16) -> Result<(), RuntimeError> {
        let fn_ptr = self.load_bridge_fn("FreeHGlobal")?;
        let cif = Cif::new(vec![Type::pointer()], Type::void());
        unsafe {
            cif.call::<()>(CodePtr(fn_ptr), &[ffi_arg(&ptr)]);
        }
        Ok(())
    }
}

/// Reads a NUL-terminated UTF-16 string from a native pointer.
///
/// # Safety
/// `ptr` must point to a NUL-terminated UTF-16 buffer.
unsafe fn read_utf16_string(ptr: *const u16) -> String {
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
}

/// Maps a `System.Console.WriteLine` parameter type to its bridge method name
/// (CLR-6). Returns `None` when no typed bridge exists for the signature.
fn bridge_write_line_method(param_ty: Option<&ValueType>) -> Option<&'static str> {
    match param_ty? {
        ValueType::String => Some("WriteLine"),
        ValueType::Int => Some("WriteLineInt"),
        ValueType::Long => Some("WriteLineLong"),
        ValueType::Float => Some("WriteLineFloat"),
        ValueType::Double => Some("WriteLineDouble"),
        ValueType::Bool => Some("WriteLineBool"),
        ValueType::Char => Some("WriteLineChar"),
        _ => None,
    }
}

/// Assembly-qualified name of the bridge type inside `LuminaClrBridge.dll`.
const BRIDGE_TYPE_NAME: &str = "Lumina.Clr.Bridge, LuminaClrBridge";

/// Returns the path of the bridge assembly next to the runtime configuration.
fn bridge_assembly_path() -> Result<PathBuf, RuntimeError> {
    let path = runtime_dir().join("LuminaClrBridge.dll");
    if !path.exists() {
        return Err(RuntimeError::ClrMethodNotFound {
            type_name: BRIDGE_TYPE_NAME.to_owned(),
            method_name: "*".to_owned(),
            message: format!("bridge assembly not found: {}", path.display()),
        });
    }
    Ok(path)
}

/// Returns the directory containing `runtime_config.json` and the CLR bridge.
fn runtime_dir() -> PathBuf {
    std::env::var("LUMINA_RUNTIME_CONFIG")
        .ok()
        .map(PathBuf::from)
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(Path::to_path_buf))
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

impl Drop for ClrRuntime {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            FreeLibrary(self.module);
        }
    }
}

impl ClrRuntime {
    /// Instantiates a CLR type and wraps it in a GCHandle (`Value::ClrObject`).
    pub fn new_clr_object(
        &self,
        type_name: &str,
        args: &[Value],
        param_tys: &[ValueType],
    ) -> Result<Value, RuntimeError> {
        let args_json = json::write_args_json(args, param_tys)?;
        let type_wide = to_utf16(type_name);
        let args_wide = to_utf16(&args_json);
        let fn_ptr = self.load_bridge_fn("NewClrObject")?;
        let cif = Cif::new(vec![Type::pointer(), Type::pointer()], Type::pointer());
        let handle: *mut c_void = unsafe {
            cif.call(
                CodePtr(fn_ptr),
                &[ffi_arg(&type_wide.as_ptr()), ffi_arg(&args_wide.as_ptr())],
            )
        };
        if handle.is_null() {
            return Err(self.last_clr_error()?);
        }
        Ok(Value::ClrObject(handle as u64))
    }

    /// Invokes a CLR instance method on a `ClrObject` handle.
    pub fn call_clr_instance(
        &self,
        handle: u64,
        method_name: &str,
        args: &[Value],
        param_tys: &[ValueType],
    ) -> Result<Value, RuntimeError> {
        let args_json =
            json::write_args_json(args, param_tys).map_err(|e| RuntimeError::ClrCallFailed {
                message: format!("marshal args for {method_name}: {e}"),
            })?;
        let method_wide = to_utf16(method_name);
        let args_wide = to_utf16(&args_json);
        let handle_ptr = handle as usize as *mut c_void;
        let fn_ptr = self.load_bridge_fn("CallClrInstance")?;
        let cif = Cif::new(
            vec![Type::pointer(), Type::pointer(), Type::pointer()],
            Type::pointer(),
        );
        let result: *mut u16 = unsafe {
            cif.call(
                CodePtr(fn_ptr),
                &[
                    ffi_arg(&handle_ptr),
                    ffi_arg(&method_wide.as_ptr()),
                    ffi_arg(&args_wide.as_ptr()),
                ],
            )
        };
        let text = unsafe { read_utf16_string(result) };
        self.free_bridge_pointer(result)?;
        json::parse_result_json(&text)
    }

    /// Reads a CLR instance property.
    pub fn get_clr_property(
        &self,
        handle: u64,
        property_name: &str,
    ) -> Result<Value, RuntimeError> {
        let name_wide = to_utf16(property_name);
        let handle_ptr = handle as usize as *mut c_void;
        let fn_ptr = self.load_bridge_fn("GetClrProperty")?;
        let cif = Cif::new(vec![Type::pointer(), Type::pointer()], Type::pointer());
        let result: *mut u16 = unsafe {
            cif.call(
                CodePtr(fn_ptr),
                &[ffi_arg(&handle_ptr), ffi_arg(&name_wide.as_ptr())],
            )
        };
        let text = unsafe { read_utf16_string(result) };
        self.free_bridge_pointer(result)?;
        json::parse_result_json(&text)
    }

    /// Writes a CLR instance property.
    pub fn set_clr_property(
        &self,
        handle: u64,
        property_name: &str,
        value: &Value,
    ) -> Result<(), RuntimeError> {
        let name_wide = to_utf16(property_name);
        let json_text = json::write_scalar_json(value)?;
        let json_wide = to_utf16(&json_text);
        let handle_ptr = handle as usize as *mut c_void;
        let fn_ptr = self.load_bridge_fn("SetClrProperty")?;
        let cif = Cif::new(
            vec![Type::pointer(), Type::pointer(), Type::pointer()],
            Type::void(),
        );
        unsafe {
            cif.call::<()>(
                CodePtr(fn_ptr),
                &[
                    ffi_arg(&handle_ptr),
                    ffi_arg(&name_wide.as_ptr()),
                    ffi_arg(&json_wide.as_ptr()),
                ],
            );
        }
        Ok(())
    }

    /// Returns the last bridge error captured for pointer-returning entries.
    fn last_clr_error(&self) -> Result<RuntimeError, RuntimeError> {
        let fn_ptr = self.load_bridge_fn("LastClrError")?;
        let cif = Cif::new(Vec::new(), Type::pointer());
        let result: *mut u16 = unsafe { cif.call(CodePtr(fn_ptr), &[]) };
        let text = unsafe { read_utf16_string(result) };
        self.free_bridge_pointer(result)?;
        Err(RuntimeError::ClrCallFailed { message: text })
    }
}
