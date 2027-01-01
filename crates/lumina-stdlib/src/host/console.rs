//! Native `System.Console` methods.

use std::io::BufRead;
use std::rc::Rc;

use lumina_runtime::{Interpreter, RuntimeError, Value};

fn first(args: &[Value]) -> Result<&Value, RuntimeError> {
    args.first().ok_or(RuntimeError::StackUnderflow)
}

/// Writes a string followed by a newline to standard output.
pub fn host_console_writeline_string(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let text = first(args)?.as_string()?;
    interp.write_stdout(text);
    interp.write_stdout("\n");
    Ok(Value::Null)
}

/// Writes an integer followed by a newline to standard output.
pub fn host_console_writeline_int(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let value = first(args)?.as_int()?;
    interp.write_stdout(&format!("{value}\n"));
    Ok(Value::Null)
}

/// Writes a newline to standard output.
pub fn host_console_writeline_empty(
    _: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    interp.write_stdout("\n");
    Ok(Value::Null)
}

/// Writes a string to standard output without a newline.
pub fn host_console_write_string(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let text = first(args)?.as_string()?;
    interp.write_stdout(text);
    Ok(Value::Null)
}

/// Writes an integer to standard output without a newline.
pub fn host_console_write_int(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let value = first(args)?.as_int()?;
    interp.write_stdout(&value.to_string());
    Ok(Value::Null)
}

/// Writes any value followed by a newline to standard output.
pub fn host_console_writeline_object(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let value = first(args)?;
    let text = match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => {
            if *value {
                "True".to_owned()
            } else {
                "False".to_owned()
            }
        }
        Value::Int(value) => value.to_string(),
        Value::Long(value) => value.to_string(),
        Value::Float(value) => value.to_string(),
        Value::Double(value) => value.to_string(),
        Value::Char(value) => value.to_string(),
        Value::String(value) => value.to_string(),
        Value::Object(_)
        | Value::Array(_)
        | Value::Map(_)
        | Value::Delegate(_)
        | Value::DateTime(_)
        | Value::TimeSpan(_)
        | Value::Stopwatch(_)
        | Value::Type(_)
        | Value::ClrObject(_) => value.type_name().to_owned(),
    };
    interp.write_stdout(&text);
    interp.write_stdout("\n");
    Ok(Value::Null)
}

/// Reads one line from standard input and returns it without line endings.
pub fn host_console_readline(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|_| RuntimeError::Unimplemented("Console.ReadLine", 0))?;
    while line.ends_with('\n') || line.ends_with('\r') {
        line.pop();
    }
    Ok(Value::String(Rc::from(line.as_str())))
}

/// Waits for a key press (line-buffered: reads one character followed by Enter)
/// and returns it as a one-character string.
pub fn host_console_readkey(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|_| RuntimeError::Unimplemented("Console.ReadKey", 0))?;
    let ch = line.chars().next().unwrap_or('\0');
    Ok(Value::String(Rc::from(ch.to_string().as_str())))
}
