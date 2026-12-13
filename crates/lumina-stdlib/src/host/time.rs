//! Native `Time` and `Time.Stopwatch` methods.

use std::cell::RefCell;
use std::rc::Rc;

use lumina_runtime::{Interpreter, RuntimeError, StopwatchState, Value};

fn first(args: &[Value]) -> Result<&Value, RuntimeError> {
    args.first().ok_or(RuntimeError::StackUnderflow)
}

fn now_since_epoch() -> Result<Value, RuntimeError> {
    let duration = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| RuntimeError::Unimplemented("time before epoch", 0))?;
    Ok(Value::DateTime(duration.as_nanos() as i64))
}

fn as_stopwatch(value: &Value) -> Result<&Rc<RefCell<StopwatchState>>, RuntimeError> {
    match value {
        Value::Stopwatch(stopwatch) => Ok(stopwatch),
        other => Err(RuntimeError::TypeMismatch {
            expected: "Stopwatch",
            got: other.type_name(),
            pc: 0,
        }),
    }
}

/// Returns the current local date and time.
pub fn host_time_now(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    now_since_epoch()
}

/// Returns the current UTC date and time.
pub fn host_time_utcnow(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    now_since_epoch()
}

/// Suspends execution for the given number of milliseconds.
pub fn host_time_sleep(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let ms = first(args)?.as_int()?;
    if ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(ms as u64));
    }
    Ok(Value::Null)
}

/// Creates and starts a new stopwatch.
pub fn host_stopwatch_start_new(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Stopwatch(Rc::new(RefCell::new(StopwatchState {
        start: Some(std::time::Instant::now()),
    }))))
}

/// Stops a stopwatch, freezing its elapsed time.
pub fn host_stopwatch_stop(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let stopwatch = as_stopwatch(first(args)?)?;
    stopwatch.borrow_mut().start = None;
    Ok(Value::Null)
}

/// Returns the elapsed time of a stopwatch as a `TimeSpan`.
pub fn host_stopwatch_elapsed(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let stopwatch = as_stopwatch(first(args)?)?;
    let nanos = stopwatch
        .borrow()
        .start
        .map(|start| start.elapsed().as_nanos() as i64)
        .unwrap_or(0);
    Ok(Value::TimeSpan(nanos))
}

/// Resets a stopwatch and starts it again.
pub fn host_stopwatch_reset(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let stopwatch = as_stopwatch(first(args)?)?;
    stopwatch.borrow_mut().start = Some(std::time::Instant::now());
    Ok(Value::Null)
}
