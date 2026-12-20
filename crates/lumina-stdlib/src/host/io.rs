//! Native `IO.File` / `IO.Dir` / `IO.Path` methods.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn arg(args: &[Value], index: usize) -> Result<&Value, RuntimeError> {
    args.get(index).ok_or(RuntimeError::StackUnderflow)
}

fn string_arg(args: &[Value], index: usize) -> Result<&str, RuntimeError> {
    arg(args, index)?.as_string()
}

fn io_error(message: String) -> RuntimeError {
    RuntimeError::Exception {
        value: Value::String(Rc::from(message.as_str())),
        trace: Vec::new(),
    }
}

fn str_value(text: String) -> Value {
    Value::String(Rc::from(text.as_str()))
}

// ---- File ----

/// Reads a whole file as a UTF-8 string.
pub fn host_file_read_all_text(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let path = string_arg(args, 0)?;
    let text = std::fs::read_to_string(path).map_err(|e| io_error(format!("io error: {e}")))?;
    Ok(str_value(text))
}

/// Writes a UTF-8 string to a file, replacing its contents.
pub fn host_file_write_all_text(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let path = string_arg(args, 0)?;
    let content = string_arg(args, 1)?;
    std::fs::write(path, content).map_err(|e| io_error(format!("io error: {e}")))?;
    Ok(Value::Null)
}

/// Returns whether a file exists.
pub fn host_file_exists(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(Path::new(string_arg(args, 0)?).exists()))
}

/// Deletes a file.
pub fn host_file_delete(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    std::fs::remove_file(string_arg(args, 0)?).map_err(|e| io_error(format!("io error: {e}")))?;
    Ok(Value::Null)
}

/// Copies a file.
pub fn host_file_copy(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    std::fs::copy(string_arg(args, 0)?, string_arg(args, 1)?)
        .map_err(|e| io_error(format!("io error: {e}")))?;
    Ok(Value::Null)
}

/// Moves or renames a file.
pub fn host_file_move(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    std::fs::rename(string_arg(args, 0)?, string_arg(args, 1)?)
        .map_err(|e| io_error(format!("io error: {e}")))?;
    Ok(Value::Null)
}

// ---- Dir ----

/// Creates a directory.
pub fn host_dir_create(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    std::fs::create_dir(string_arg(args, 0)?).map_err(|e| io_error(format!("io error: {e}")))?;
    Ok(Value::Null)
}

/// Deletes a directory.
pub fn host_dir_delete(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    std::fs::remove_dir(string_arg(args, 0)?).map_err(|e| io_error(format!("io error: {e}")))?;
    Ok(Value::Null)
}

/// Returns whether a directory exists.
pub fn host_dir_exists(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(Path::new(string_arg(args, 0)?).is_dir()))
}

/// Lists directory entries as an array of name strings.
pub fn host_dir_list(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let entries = std::fs::read_dir(string_arg(args, 0)?)
        .map_err(|e| io_error(format!("io error: {e}")))?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| io_error(format!("io error: {e}")))?;
        names.push(str_value(entry.file_name().to_string_lossy().into_owned()));
    }
    Ok(Value::Array(Rc::new(RefCell::new(names))))
}

/// Returns the current working directory.
pub fn host_dir_current(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let path = std::env::current_dir().map_err(|e| io_error(format!("io error: {e}")))?;
    Ok(str_value(path.to_string_lossy().into_owned()))
}

// ---- Path ----

/// Joins two path components.
pub fn host_path_join(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let path = PathBuf::from(string_arg(args, 0)?).join(string_arg(args, 1)?);
    Ok(str_value(path.to_string_lossy().into_owned()))
}

/// Returns the file extension including the leading dot, or an empty string.
pub fn host_path_get_ext(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let ext = Path::new(string_arg(args, 0)?)
        .extension()
        .map(|ext| format!(".{}", ext.to_string_lossy()))
        .unwrap_or_default();
    Ok(str_value(ext))
}

/// Returns the last path component as a string.
pub fn host_path_get_file_name(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let name = Path::new(string_arg(args, 0)?)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(str_value(name))
}

/// Returns the parent directory as a string.
pub fn host_path_get_dir(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let dir = Path::new(string_arg(args, 0)?)
        .parent()
        .map(|dir| dir.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(str_value(dir))
}
