//! Native `System.Environment` members.

use std::cell::RefCell;
use std::rc::Rc;

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn arg(args: &[Value], index: usize) -> Result<&Value, RuntimeError> {
    args.get(index).ok_or(RuntimeError::StackUnderflow)
}

fn str_value(text: String) -> Value {
    Value::String(Rc::from(text.as_str()))
}

/// Returns the program arguments, including the script path at index 0.
pub fn host_environment_args(_: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let values: Vec<Value> = interp
        .program_args()
        .iter()
        .map(|text| str_value(text.clone()))
        .collect();
    Ok(Value::Array(Rc::new(RefCell::new(values))))
}

/// Terminates the process with the given exit code.
pub fn host_environment_exit(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Err(RuntimeError::ProcessExit(arg(args, 0)?.as_int()?))
}

/// Returns an environment variable, or null when it is not set.
pub fn host_environment_get_env(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let name = arg(args, 0)?.as_string()?;
    match std::env::var(name) {
        Ok(value) => Ok(str_value(value)),
        Err(_) => Ok(Value::Null),
    }
}

/// Sets an environment variable.
pub fn host_environment_set_env(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let name = arg(args, 0)?.as_string()?;
    let value = arg(args, 1)?.as_string()?;
    std::env::set_var(name, value);
    Ok(Value::Null)
}

/// Returns the current working directory as a string.
pub fn host_environment_current_dir(
    _: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let dir = std::env::current_dir().map_err(|e| RuntimeError::Exception {
        value: str_value(format!("io error: {e}")),
        trace: interp.call_stack_trace(),
    })?;
    Ok(str_value(dir.to_string_lossy().into_owned()))
}

/// Returns whether the host platform is Windows.
pub fn host_environment_is_windows(
    _: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(cfg!(windows)))
}

/// Returns whether the host platform is Linux.
pub fn host_environment_is_linux(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(cfg!(target_os = "linux")))
}

/// Returns whether the host platform is macOS.
pub fn host_environment_is_mac(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(cfg!(target_os = "macos")))
}

/// Returns a short platform name: `windows`, `linux`, `macos`, or `unknown`.
pub fn host_environment_platform_name(
    _: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let name = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "unknown"
    };
    Ok(str_value(name.to_owned()))
}
