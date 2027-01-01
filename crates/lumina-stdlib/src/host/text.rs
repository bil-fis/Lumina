//! Native `Text` module methods.

use std::rc::Rc;

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn arg(args: &[Value], index: usize) -> Result<&Value, RuntimeError> {
    args.get(index).ok_or(RuntimeError::StackUnderflow)
}

fn string_arg(args: &[Value], index: usize) -> Result<&str, RuntimeError> {
    arg(args, index)?.as_string()
}

fn int_arg(args: &[Value], index: usize) -> Result<usize, RuntimeError> {
    Ok(arg(args, index)?.as_int()? as usize)
}

fn as_text(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(v) => {
            if *v {
                "True".to_owned()
            } else {
                "False".to_owned()
            }
        }
        Value::Int(v) => v.to_string(),
        Value::Long(v) => v.to_string(),
        Value::Float(v) => v.to_string(),
        Value::Double(v) => v.to_string(),
        Value::Char(v) => v.to_string(),
        Value::String(v) => v.to_string(),
        Value::DateTime(_)
        | Value::TimeSpan(_)
        | Value::Object(_)
        | Value::Array(_)
        | Value::Map(_)
        | Value::Delegate(_)
        | Value::Stopwatch(_)
        | Value::Type(_)
        | Value::ClrObject(_) => value.type_name().to_owned(),
    }
}

fn str_value(text: String) -> Value {
    Value::String(Rc::from(text.as_str()))
}

/// Converts a string to upper case.
pub fn host_text_upper(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(str_value(string_arg(args, 0)?.to_uppercase()))
}

/// Converts a string to lower case.
pub fn host_text_lower(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(str_value(string_arg(args, 0)?.to_lowercase()))
}

/// Removes leading and trailing whitespace.
pub fn host_text_trim(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(str_value(string_arg(args, 0)?.trim().to_owned()))
}

/// Splits a string by a separator into an array of strings.
///
/// Keeps a trailing empty segment (C# `String.Split` semantics). Use
/// `Text.SplitLines` when trailing empty lines should be dropped.
pub fn host_text_split(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = string_arg(args, 0)?;
    let sep = string_arg(args, 1)?;
    let parts: Vec<Value> = text
        .split(sep)
        .map(|part| str_value(part.to_owned()))
        .collect();
    Ok(interp.alloc_array(parts))
}

/// Splits text into lines, dropping one trailing empty line (Python splitlines semantics).
pub fn host_text_split_lines(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let text = string_arg(args, 0)?;
    if text.is_empty() {
        return Ok(interp.alloc_array(Vec::new()));
    }
    let mut lines: Vec<Value> = Vec::new();
    for line in text.split('\n') {
        lines.push(str_value(line.trim_end_matches('\r').to_owned()));
    }
    if text.ends_with('\n') {
        lines.pop();
    }
    Ok(interp.alloc_array(lines))
}

/// Joins an array of values with a separator.
pub fn host_text_join(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let parts = match arg(args, 0)? {
        Value::Array(array) => array.borrow().clone(),
        other => {
            return Err(RuntimeError::TypeMismatch {
                expected: "array",
                got: other.type_name(),
                pc: 0,
            })
        }
    };
    let sep = string_arg(args, 1)?;
    let text = parts.iter().map(as_text).collect::<Vec<_>>().join(sep);
    Ok(str_value(text))
}

/// Replaces every occurrence of a substring.
pub fn host_text_replace(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = string_arg(args, 0)?;
    let old = string_arg(args, 1)?;
    let new = string_arg(args, 2)?;
    Ok(str_value(text.replace(old, new)))
}

/// Returns whether a string contains a substring.
pub fn host_text_contains(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(
        string_arg(args, 0)?.contains(string_arg(args, 1)?),
    ))
}

/// Returns whether a string starts with a prefix.
pub fn host_text_starts_with(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(
        string_arg(args, 0)?.starts_with(string_arg(args, 1)?),
    ))
}

/// Returns whether a string ends with a suffix.
pub fn host_text_ends_with(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(
        string_arg(args, 0)?.ends_with(string_arg(args, 1)?),
    ))
}

/// Returns a substring starting at `start` with length `len`.
pub fn host_text_substring(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = string_arg(args, 0)?;
    let start = int_arg(args, 1)?;
    let len = int_arg(args, 2)?;
    let chars: Vec<char> = text.chars().collect();
    if start > chars.len() || start + len > chars.len() {
        return Err(RuntimeError::IndexOutOfRange {
            idx: (start + len) as i64,
            len: chars.len(),
            pc: 0,
        });
    }
    Ok(str_value(chars[start..start + len].iter().collect()))
}

/// Replaces `{0}` / `{1}` placeholders with values from an array.
pub fn host_text_format(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let fmt = string_arg(args, 0)?;
    let values = match arg(args, 1)? {
        Value::Array(array) => array.borrow().clone(),
        other => {
            return Err(RuntimeError::TypeMismatch {
                expected: "array",
                got: other.type_name(),
                pc: 0,
            })
        }
    };
    let mut result = fmt.to_owned();
    for (index, value) in values.iter().enumerate() {
        result = result.replace(&format!("{{{index}}}"), &as_text(value));
    }
    Ok(str_value(result))
}

/// Returns whether a string is empty.
pub fn host_text_is_empty(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(string_arg(args, 0)?.is_empty()))
}

/// Returns whether a string contains only whitespace.
pub fn host_text_is_whitespace(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(
        string_arg(args, 0)?.chars().all(char::is_whitespace),
    ))
}
