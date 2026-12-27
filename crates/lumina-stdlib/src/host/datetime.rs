//! Native `System.DateTime` and `System.TimeSpan` methods.

use std::rc::Rc;

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn first(args: &[Value]) -> Result<&Value, RuntimeError> {
    args.first().ok_or(RuntimeError::StackUnderflow)
}

fn nanos_of(value: &Value, expected: &'static str) -> Result<i64, RuntimeError> {
    match value {
        Value::DateTime(nanos) if expected == "DateTime" => Ok(*nanos),
        Value::TimeSpan(nanos) if expected == "TimeSpan" => Ok(*nanos),
        other => Err(RuntimeError::TypeMismatch {
            expected,
            got: other.type_name(),
            pc: 0,
        }),
    }
}

fn now_since_epoch() -> Result<Value, RuntimeError> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| RuntimeError::Unimplemented("time before epoch", 0))?;
    Ok(Value::DateTime(duration.as_nanos() as i64))
}

/// Returns the current local date and time.
pub fn host_datetime_now(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    now_since_epoch()
}

/// Returns the current UTC date and time.
pub fn host_datetime_utcnow(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    now_since_epoch()
}

/// Formats a date and time as `<DateTime:{nanos}>`.
pub fn host_datetime_to_string(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let nanos = nanos_of(first(args)?, "DateTime")?;
    Ok(Value::String(Rc::from(
        format!("<DateTime:{nanos}>").as_str(),
    )))
}

/// Subtracts two date-times, returning the interval between them.
pub fn host_datetime_sub(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let a = nanos_of(first(args)?, "DateTime")?;
    let b = nanos_of(args.get(1).ok_or(RuntimeError::StackUnderflow)?, "DateTime")?;
    Ok(Value::TimeSpan(a - b))
}

/// Returns the interval in whole seconds as a double.
pub fn host_timespan_total_seconds(
    args: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    Ok(Value::Double(
        nanos_of(first(args)?, "TimeSpan")? as f64 / 1e9,
    ))
}

/// Returns the interval in whole milliseconds as a double.
pub fn host_timespan_total_milliseconds(
    args: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    Ok(Value::Double(
        nanos_of(first(args)?, "TimeSpan")? as f64 / 1e6,
    ))
}

/// Returns the interval in whole minutes as a double.
pub fn host_timespan_total_minutes(
    args: &[Value],
    _: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    Ok(Value::Double(
        nanos_of(first(args)?, "TimeSpan")? as f64 / 60e9,
    ))
}

/// Formats an interval as `<TimeSpan:{nanos}>`.
pub fn host_timespan_to_string(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let nanos = nanos_of(first(args)?, "TimeSpan")?;
    Ok(Value::String(Rc::from(
        format!("<TimeSpan:{nanos}>").as_str(),
    )))
}
