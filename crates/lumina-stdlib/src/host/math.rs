//! Native `System.Math` methods.

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn first(args: &[Value]) -> Result<&Value, RuntimeError> {
    args.first().ok_or(RuntimeError::StackUnderflow)
}

/// Returns the square root of a double value.
pub fn host_math_sqrt(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Double(first(args)?.as_double()?.sqrt()))
}

/// Returns the square root of a 32-bit float value.
pub fn host_math_sqrt_float(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Float((first(args)?.as_float()?).sqrt()))
}

/// Returns the absolute value of a double value.
pub fn host_math_abs_double(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Double(first(args)?.as_double()?.abs()))
}

/// Returns the absolute value of an integer value.
pub fn host_math_abs_int(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Int(first(args)?.as_int()?.abs()))
}
