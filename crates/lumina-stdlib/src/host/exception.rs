//! Native implementations for `System.Exception` and its subclasses.
//!
//! Exception objects carry their message in instance field slot 0. The
//! runtime gives every class at least one object field slot, so this is
//! safe for injected exception types that do not declare fields in source.

use std::rc::Rc;

use lumina_runtime::{Gc, Interpreter, RuntimeError, Value};

fn receiver(args: &[Value]) -> Result<&Gc<lumina_runtime::ObjectInstance>, RuntimeError> {
    args.first()
        .ok_or(RuntimeError::StackUnderflow)?
        .as_object()
}

fn set_message(args: &[Value], default: &str) -> Result<Value, RuntimeError> {
    let object = receiver(args)?;
    let message = match args.get(1) {
        Some(Value::String(text)) => text.to_string(),
        Some(_) => {
            return Err(RuntimeError::TypeMismatch {
                expected: "string",
                got: args.get(1).map_or("null", Value::type_name),
                pc: 0,
            })
        }
        None => default.to_owned(),
    };
    let mut fields = object.fields.borrow_mut();
    if fields.is_empty() {
        fields.push(Value::Null);
    }
    fields[0] = Value::String(Rc::from(message.as_str()));
    Ok(Value::Null)
}

/// `_init()` with a default message.
pub fn host_exception_init_default(
    args: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    set_message(args, "exception")
}

/// `_init(string message)`.
pub fn host_exception_init_string(
    args: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    set_message(args, "exception")
}

/// `Message` property getter.
pub fn host_exception_get_message(
    args: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let object = receiver(args)?;
    let fields = object.fields.borrow();
    Ok(fields.first().cloned().unwrap_or(Value::Null))
}
