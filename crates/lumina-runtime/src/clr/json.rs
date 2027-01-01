//! Minimal JSON marshalling for the generic CLR reflection bridge (CLR-8).
//!
//! Arguments are serialized to a JSON array; the bridge's reflection result
//! comes back as a JSON document that this module maps back to `Value`s.
//! Numbers without a fractional part become `Value::Int` (or `Value::Long`
//! when they overflow `i32`), everything else keeps its JSON type.

use std::fmt::Write as _;
use std::rc::Rc;

use lumina_lir::ValueType;

use crate::error::RuntimeError;
use crate::value::Value;

/// Serializes `args` as a JSON array for the reflection bridge.
pub fn write_args_json(args: &[Value], param_tys: &[ValueType]) -> Result<String, RuntimeError> {
    let mut out = String::from("[");
    for (index, (arg, ty)) in args.iter().zip(param_tys.iter()).enumerate() {
        if index > 0 {
            out.push(',');
        }
        write_value_json(arg, ty, &mut out)?;
    }
    out.push(']');
    Ok(out)
}

fn write_value_json(arg: &Value, ty: &ValueType, out: &mut String) -> Result<(), RuntimeError> {
    match (arg, ty) {
        (Value::String(text), ValueType::String) => write_json_string(text, out),
        (Value::Null, ValueType::String | ValueType::Object) => out.push_str("null"),
        (Value::Int(value), ValueType::Int) => {
            let _ = write!(out, "{value}");
        }
        (Value::Long(value), ValueType::Long) => {
            let _ = write!(out, "{value}");
        }
        (Value::Float(value), ValueType::Float) => {
            let _ = write!(out, "{value}");
        }
        (Value::Double(value), ValueType::Double) => {
            let _ = write!(out, "{value}");
        }
        (Value::Bool(value), ValueType::Bool) => {
            out.push_str(if *value { "true" } else { "false" });
        }
        (Value::Char(value), ValueType::Char) => {
            write_json_string(&value.to_string(), out);
        }
        (Value::ClrObject(handle), ValueType::Object) => {
            let _ = write!(out, "{{\"$clr\":{handle}}}");
        }
        _ => return Err(RuntimeError::ClrUnsupportedType(ty.clone())),
    }
    Ok(())
}

fn write_json_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if (other as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", other as u32);
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

/// Parses a JSON document produced by the reflection bridge into a `Value`.
pub fn parse_result_json(text: &str) -> Result<Value, RuntimeError> {
    let bytes = text.as_bytes();
    let mut pos = 0usize;
    let value = parse_value(bytes, &mut pos)?;
    Ok(value)
}

fn parse_value(bytes: &[u8], pos: &mut usize) -> Result<Value, RuntimeError> {
    skip_ws(bytes, pos);
    match bytes.get(*pos) {
        Some(b'"') => {
            let text = parse_json_string(bytes, pos)?;
            Ok(Value::String(Rc::from(text.as_str())))
        }
        Some(b't') => {
            expect_literal(bytes, pos, "true")?;
            Ok(Value::Bool(true))
        }
        Some(b'f') => {
            expect_literal(bytes, pos, "false")?;
            Ok(Value::Bool(false))
        }
        Some(b'n') => {
            expect_literal(bytes, pos, "null")?;
            Ok(Value::Null)
        }
        Some(b'{') => parse_object(bytes, pos),
        Some(c) if c.is_ascii_digit() || *c == b'-' => parse_json_number(bytes, pos),
        _ => Err(RuntimeError::ClrCallFailed {
            message: "unsupported JSON result from CLR bridge".to_owned(),
        }),
    }
}

fn skip_ws(bytes: &[u8], pos: &mut usize) {
    while matches!(bytes.get(*pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        *pos += 1;
    }
}

fn expect_literal(bytes: &[u8], pos: &mut usize, literal: &str) -> Result<(), RuntimeError> {
    if bytes.get(*pos..*pos + literal.len()) == Some(literal.as_bytes()) {
        *pos += literal.len();
        Ok(())
    } else {
        Err(RuntimeError::ClrCallFailed {
            message: format!("invalid JSON literal, expected `{literal}`"),
        })
    }
}

fn parse_json_string(bytes: &[u8], pos: &mut usize) -> Result<String, RuntimeError> {
    *pos += 1; // opening quote
    let mut out = String::new();
    loop {
        let byte = *bytes.get(*pos).ok_or(RuntimeError::ClrCallFailed {
            message: "unterminated JSON string".to_owned(),
        })?;
        *pos += 1;
        match byte {
            b'"' => return Ok(out),
            b'\\' => {
                let escape = *bytes.get(*pos).ok_or(RuntimeError::ClrCallFailed {
                    message: "unterminated JSON escape".to_owned(),
                })?;
                *pos += 1;
                match escape {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'u' => {
                        let hex = bytes
                            .get(*pos..*pos + 4)
                            .and_then(|slice| std::str::from_utf8(slice).ok())
                            .and_then(|text| u16::from_str_radix(text, 16).ok())
                            .ok_or(RuntimeError::ClrCallFailed {
                                message: "invalid JSON unicode escape".to_owned(),
                            })?;
                        *pos += 4;
                        out.push(char::from_u32(hex as u32).unwrap_or('\u{FFFD}'));
                    }
                    _ => {
                        return Err(RuntimeError::ClrCallFailed {
                            message: "invalid JSON escape".to_owned(),
                        })
                    }
                }
            }
            other => out.push(other as char),
        }
    }
}

fn parse_json_number(bytes: &[u8], pos: &mut usize) -> Result<Value, RuntimeError> {
    let start = *pos;
    if bytes.get(*pos) == Some(&b'-') {
        *pos += 1;
    }
    let mut is_float = false;
    while let Some(&byte) = bytes.get(*pos) {
        if byte.is_ascii_digit() {
            *pos += 1;
        } else if matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-') {
            is_float = true;
            *pos += 1;
        } else {
            break;
        }
    }
    let text = std::str::from_utf8(&bytes[start..*pos]).unwrap_or_default();
    if is_float {
        let value: f64 = text.parse().unwrap_or(0.0);
        Ok(Value::Double(value))
    } else if let Ok(value) = text.parse::<i32>() {
        Ok(Value::Int(value))
    } else if let Ok(value) = text.parse::<i64>() {
        Ok(Value::Long(value))
    } else {
        Err(RuntimeError::ClrCallFailed {
            message: format!("JSON number out of range: {text}"),
        })
    }
}

/// Parses a JSON object returned by the bridge: either a `{"$clr": handle}`
/// live-object reference (CLR-10) or an error document.
fn parse_object(bytes: &[u8], pos: &mut usize) -> Result<Value, RuntimeError> {
    *pos += 1; // opening brace
    skip_ws(bytes, pos);
    if bytes.get(*pos) == Some(&b'}') {
        return Err(RuntimeError::ClrCallFailed {
            message: "CLR bridge returned an empty object".to_owned(),
        });
    }
    let key = parse_json_string(bytes, pos)?;
    skip_ws(bytes, pos);
    if bytes.get(*pos) != Some(&b':') {
        return Err(RuntimeError::ClrCallFailed {
            message: "invalid JSON object from CLR bridge".to_owned(),
        });
    }
    *pos += 1;
    skip_ws(bytes, pos);
    match key.as_str() {
        "__clrError" => {
            let message = parse_json_string(bytes, pos)?;
            Err(RuntimeError::ClrCallFailed {
                message: format!("CLR reflection failed: {message}"),
            })
        }
        "$clr" => {
            let handle = parse_json_number(bytes, pos)?;
            Ok(Value::ClrObject(handle_as_handle(&handle)))
        }
        _ => Err(RuntimeError::ClrCallFailed {
            message: "unsupported JSON object from CLR bridge".to_owned(),
        }),
    }
}

/// Converts a parsed JSON number into a CLR GCHandle id (CLR-10).
fn handle_as_handle(value: &Value) -> u64 {
    match value {
        Value::Int(number) => *number as u64,
        Value::Long(number) => *number as u64,
        _ => 0,
    }
}

/// Extracts a top-level `"<field>": ["a", "b"]` string array from the
/// generated `runtime_config.json` text (CLR-9).
///
/// The config is produced by `lumina build`, so a targeted scan is enough.
pub fn parse_string_array_field(text: &str, field: &str) -> Vec<String> {
    let marker = format!("\"{field}\":");
    let Some(start) = text.find(&marker) else {
        return Vec::new();
    };
    let bytes = text.as_bytes();
    let Some(open) = bytes[start + marker.len()..]
        .iter()
        .position(|&b| b == b'[')
    else {
        return Vec::new();
    };
    let open = start + marker.len() + open;
    let Some(close) = bytes[open..].iter().position(|&b| b == b']') else {
        return Vec::new();
    };
    let body = &text[open + 1..open + close];
    body.split(',')
        .map(|item| item.trim().trim_matches('"').trim().to_owned())
        .filter(|item| !item.is_empty())
        .collect()
}

/// Serializes a string list as a JSON array for the bridge (CLR-9).
pub fn write_string_array(values: &[String]) -> String {
    let mut out = String::from("[");
    for (index, value) in values.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        write_json_string(value, &mut out);
    }
    out.push(']');
    out
}

/// Serializes a single value as a JSON scalar for property writes (CLR-10).
pub fn write_scalar_json(value: &Value) -> Result<String, RuntimeError> {
    let mut out = String::new();
    match value {
        Value::String(text) => write_json_string(text, &mut out),
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(v) => {
            let _ = write!(out, "{v}");
        }
        Value::Long(v) => {
            let _ = write!(out, "{v}");
        }
        Value::Float(v) => {
            let _ = write!(out, "{v}");
        }
        Value::Double(v) => {
            let _ = write!(out, "{v}");
        }
        Value::Char(v) => write_json_string(&v.to_string(), &mut out),
        Value::ClrObject(handle) => {
            let _ = write!(out, "{{\"$clr\":{handle}}}");
        }
        _other => {
            return Err(RuntimeError::ClrUnsupportedType(ValueType::Object));
        }
    }
    Ok(out)
}
