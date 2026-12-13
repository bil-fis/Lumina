//! Native `System.String` methods.

use std::rc::Rc;

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn arg(args: &[Value], index: usize) -> Result<&Value, RuntimeError> {
    args.get(index).ok_or(RuntimeError::StackUnderflow)
}

/// Returns the number of Unicode scalar values in a string.
pub fn host_string_length(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = arg(args, 0)?.as_string()?;
    Ok(Value::Int(text.chars().count() as i32))
}

/// Concatenates two strings.
pub fn host_string_concat(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let left = arg(args, 0)?.as_string()?;
    let right = arg(args, 1)?.as_string()?;
    let text = format!("{left}{right}");
    Ok(Value::String(Rc::from(text.as_str())))
}

/// Converts a string to upper case.
pub fn host_string_toupper(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = arg(args, 0)?.as_string()?.to_uppercase();
    Ok(Value::String(Rc::from(text.as_str())))
}

/// Converts a string to lower case.
pub fn host_string_tolower(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = arg(args, 0)?.as_string()?.to_lowercase();
    Ok(Value::String(Rc::from(text.as_str())))
}

/// Returns `len` Unicode characters of a string starting at `start`.
pub fn host_string_substring(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = arg(args, 0)?.as_string()?;
    let start = arg(args, 1)?.as_int()?;
    let len = arg(args, 2)?.as_int()?;
    let chars: Vec<char> = text.chars().collect();
    if start < 0 || len < 0 || (start as usize) > chars.len() {
        return Err(RuntimeError::IndexOutOfRange {
            idx: start as i64,
            len: chars.len(),
            pc: 0,
        });
    }
    let end = start as usize + len as usize;
    if end > chars.len() {
        return Err(RuntimeError::IndexOutOfRange {
            idx: end as i64,
            len: chars.len(),
            pc: 0,
        });
    }
    let result: String = chars[start as usize..end].iter().collect();
    Ok(Value::String(Rc::from(result.as_str())))
}
