//! Native `CompareTo` implementations for primitive types.
//!
//! Each returns -1 / 0 / 1 for less / equal / greater. The receiver is
//! `args[0]` and the comparison operand is `args[1]`.

use std::cmp::Ordering;

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn cmp_result(order: Ordering) -> Value {
    Value::Int(match order {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    })
}

fn operands(args: &[Value]) -> Result<(&Value, &Value), RuntimeError> {
    let left = args.first().ok_or(RuntimeError::StackUnderflow)?;
    let right = args.get(1).ok_or(RuntimeError::StackUnderflow)?;
    Ok((left, right))
}

/// `Int32.CompareTo`
pub fn host_int32_compareto(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (left, right) = operands(args)?;
    Ok(cmp_result(left.as_int()?.cmp(&right.as_int()?)))
}

/// `Int64.CompareTo`
pub fn host_int64_compareto(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (left, right) = operands(args)?;
    Ok(cmp_result(left.as_long()?.cmp(&right.as_long()?)))
}

/// `Float32.CompareTo`
pub fn host_float32_compareto(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (left, right) = operands(args)?;
    Ok(cmp_result(
        left.as_float()?
            .partial_cmp(&right.as_float()?)
            .unwrap_or(Ordering::Equal),
    ))
}

/// `Float64.CompareTo`
pub fn host_float64_compareto(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (left, right) = operands(args)?;
    Ok(cmp_result(
        left.as_double()?
            .partial_cmp(&right.as_double()?)
            .unwrap_or(Ordering::Equal),
    ))
}

/// `Boolean.CompareTo`
pub fn host_bool_compareto(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (left, right) = operands(args)?;
    Ok(cmp_result(left.as_bool()?.cmp(&right.as_bool()?)))
}

/// `Char.CompareTo`
pub fn host_char_compareto(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (left, right) = operands(args)?;
    Ok(cmp_result(left.as_char()?.cmp(&right.as_char()?)))
}

/// `String.CompareTo`
pub fn host_string_compareto(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (left, right) = operands(args)?;
    Ok(cmp_result(left.as_string()?.cmp(right.as_string()?)))
}
