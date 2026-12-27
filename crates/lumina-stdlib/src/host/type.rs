//! Native `System.Type` and numeric parsing helpers.

use std::rc::Rc;

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn arg(args: &[Value], index: usize) -> Result<&Value, RuntimeError> {
    args.get(index).ok_or(RuntimeError::StackUnderflow)
}

fn as_type(value: &Value) -> Result<&Rc<lumina_runtime::TypeInstance>, RuntimeError> {
    match value {
        Value::Type(ty) => Ok(ty),
        other => Err(RuntimeError::TypeMismatch {
            expected: "Type",
            got: other.type_name(),
            pc: 0,
        }),
    }
}

fn str_value(text: String) -> Value {
    Value::String(Rc::from(text.as_str()))
}

/// Returns the short name of a runtime type handle.
pub fn host_type_name(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(str_value(as_type(arg(args, 0)?)?.name.clone()))
}

/// Returns the fully qualified name of a runtime type handle.
pub fn host_type_full_name(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(str_value(as_type(arg(args, 0)?)?.full_name.clone()))
}

/// Returns whether a value is an instance of the described type.
pub fn host_type_is_instance_of(
    args: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let ty = as_type(arg(args, 0)?)?;
    let value = arg(args, 1)?;
    // Erased runtime: an exact type-id match is sufficient for S4a. Inheritance
    // chains are not consulted (documented limitation).
    let result = match value {
        Value::Object(object) => object.type_idx == ty.type_id,
        _ => false,
    };
    Ok(Value::Bool(result))
}

/// Returns a runtime type handle for a value (`GetType`).
pub fn host_object_get_type(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let value = arg(args, 0)?;
    let (type_id, name, full_name) = match value {
        Value::Object(object) => {
            if let Some(program) = interp.program() {
                if let Some(info) = program.types.get(object.type_idx as usize) {
                    (object.type_idx, info.short_name.clone(), info.name.clone())
                } else {
                    (
                        object.type_idx,
                        format!("Type{}", object.type_idx),
                        format!("Type{}", object.type_idx),
                    )
                }
            } else {
                (
                    object.type_idx,
                    format!("Type{}", object.type_idx),
                    format!("Type{}", object.type_idx),
                )
            }
        }
        // Primitive values have no TypeInfo; report String's handle as a fallback.
        _ => {
            if let Some(program) = interp.program() {
                if let Some(info) = program.types.get(1) {
                    (1, info.short_name.clone(), info.name.clone())
                } else {
                    (1, "String".to_owned(), "System.String".to_owned())
                }
            } else {
                (1, "String".to_owned(), "System.String".to_owned())
            }
        }
    };
    Ok(Value::Type(Rc::new(lumina_runtime::TypeInstance {
        type_id,
        name,
        full_name,
    })))
}

/// Parses a string as a 32-bit integer, returning 0 on failure.
pub fn host_text_parse_int(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = arg(args, 0)?.as_string()?;
    // Strip a UTF-8 BOM that some terminals/pipes prepend to the first line.
    let text = text.trim().trim_start_matches('\u{feff}').trim();
    Ok(Value::Int(text.parse::<i32>().unwrap_or(0)))
}

/// Parses a string as a 64-bit float, returning 0 on failure.
pub fn host_text_parse_float(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = arg(args, 0)?.as_string()?;
    let text = text.trim().trim_start_matches('\u{feff}').trim();
    Ok(Value::Double(text.parse::<f64>().unwrap_or(0.0)))
}
