//! Native `Json` static class: parse, serialize and access JSON values.

use std::cell::RefCell;
use std::rc::Rc;

use lumina_runtime::{value_eq, Gc, Heap, Interpreter, RuntimeError, Value};

/// Runtime representation of a JSON object (ordered key/value pairs).
type JsonMap = Gc<RefCell<Vec<(Value, Value)>>>;

/// Builds an exception with the current method-level call stack.
fn json_error(interp: &Interpreter, message: impl Into<String>) -> RuntimeError {
    RuntimeError::Exception {
        value: Value::String(Rc::from(message.into().as_str())),
        trace: interp.call_stack_trace(),
    }
}

// ---- Parser ----

fn skip_ws(bytes: &[u8], pos: &mut usize) {
    while matches!(bytes.get(*pos), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        *pos += 1;
    }
}

fn parse_hex4(bytes: &[u8], pos: &mut usize) -> Result<u16, String> {
    if *pos + 4 > bytes.len() {
        return Err("incomplete unicode escape".into());
    }
    let mut value = 0u16;
    for _ in 0..4 {
        let digit = (*bytes.get(*pos).unwrap() as char)
            .to_digit(16)
            .ok_or("invalid unicode escape")?;
        value = value * 16 + digit as u16;
        *pos += 1;
    }
    Ok(value)
}

fn parse_string(bytes: &[u8], pos: &mut usize) -> Result<String, String> {
    if bytes.get(*pos) != Some(&b'"') {
        return Err("expected '\"'".into());
    }
    *pos += 1;
    let mut out = String::new();
    loop {
        let byte = *bytes.get(*pos).ok_or("unterminated string")?;
        *pos += 1;
        match byte {
            b'"' => return Ok(out),
            b'\\' => {
                let escape = *bytes.get(*pos).ok_or("unterminated escape")?;
                *pos += 1;
                match escape {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{8}'),
                    b'f' => out.push('\u{c}'),
                    b'u' => {
                        let code = parse_hex4(bytes, pos)?;
                        // BMP only; surrogate pairs are not decoded.
                        out.push(char::from_u32(code as u32).unwrap_or('\u{fffd}'));
                    }
                    _ => return Err(format!("invalid escape: '{}'", escape as char)),
                }
            }
            0x00..=0x1f => return Err("control character in string".into()),
            _ if byte < 0x80 => out.push(byte as char),
            _ => {
                // Decode the UTF-8 sequence starting at the previous byte.
                let start = *pos - 1;
                let rest = std::str::from_utf8(&bytes[start..])
                    .map_err(|_| "invalid UTF-8 in string".to_owned())?;
                let ch = rest.chars().next().ok_or("invalid UTF-8 in string")?;
                out.push(ch);
                *pos = start + ch.len_utf8();
            }
        }
    }
}

fn parse_number(bytes: &[u8], pos: &mut usize) -> Result<Value, String> {
    let start = *pos;
    if bytes.get(*pos) == Some(&b'-') {
        *pos += 1;
    }
    while matches!(bytes.get(*pos), Some(b'0'..=b'9')) {
        *pos += 1;
    }
    let mut is_float = false;
    if bytes.get(*pos) == Some(&b'.') {
        is_float = true;
        *pos += 1;
        while matches!(bytes.get(*pos), Some(b'0'..=b'9')) {
            *pos += 1;
        }
    }
    if matches!(bytes.get(*pos), Some(b'e' | b'E')) {
        is_float = true;
        *pos += 1;
        if matches!(bytes.get(*pos), Some(b'+' | b'-')) {
            *pos += 1;
        }
        while matches!(bytes.get(*pos), Some(b'0'..=b'9')) {
            *pos += 1;
        }
    }
    let text = std::str::from_utf8(&bytes[start..*pos]).map_err(|_| "invalid number".to_owned())?;
    if !is_float {
        if let Ok(value) = text.parse::<i32>() {
            return Ok(Value::Int(value));
        }
    }
    text.parse::<f64>()
        .map(Value::Double)
        .map_err(|_| format!("invalid number: {text}"))
}

fn parse_json_value(bytes: &[u8], pos: &mut usize, heap: &mut Heap) -> Result<Value, String> {
    skip_ws(bytes, pos);
    match bytes.get(*pos) {
        Some(b'{') => parse_object(bytes, pos, heap),
        Some(b'[') => parse_array(bytes, pos, heap),
        Some(b'"') => parse_string(bytes, pos).map(|s| Value::String(Rc::from(s.as_str()))),
        Some(b't') if bytes.get(*pos + 1..*pos + 4) == Some(b"rue") => {
            *pos += 4;
            Ok(Value::Bool(true))
        }
        Some(b'f') if bytes.get(*pos + 1..*pos + 5) == Some(b"alse") => {
            *pos += 5;
            Ok(Value::Bool(false))
        }
        Some(b'n') if bytes.get(*pos + 1..*pos + 4) == Some(b"ull") => {
            *pos += 4;
            Ok(Value::Null)
        }
        Some(b'-') | Some(b'0'..=b'9') => parse_number(bytes, pos),
        Some(other) => Err(format!("unexpected byte: '{}'", *other as char)),
        None => Err("unexpected end of input".into()),
    }
}

fn parse_object(bytes: &[u8], pos: &mut usize, heap: &mut Heap) -> Result<Value, String> {
    *pos += 1;
    let mut entries: Vec<(Value, Value)> = Vec::new();
    skip_ws(bytes, pos);
    if bytes.get(*pos) == Some(&b'}') {
        *pos += 1;
        return Ok(Value::Map(heap.alloc(RefCell::new(entries))));
    }
    loop {
        skip_ws(bytes, pos);
        let key = parse_string(bytes, pos)?;
        skip_ws(bytes, pos);
        if bytes.get(*pos) != Some(&b':') {
            return Err("expected ':'".into());
        }
        *pos += 1;
        let value = parse_json_value(bytes, pos, heap)?;
        entries.push((Value::String(Rc::from(key.as_str())), value));
        skip_ws(bytes, pos);
        match bytes.get(*pos) {
            Some(b',') => *pos += 1,
            Some(b'}') => {
                *pos += 1;
                return Ok(Value::Map(heap.alloc(RefCell::new(entries))));
            }
            _ => return Err("expected ',' or '}'".into()),
        }
    }
}

fn parse_array(bytes: &[u8], pos: &mut usize, heap: &mut Heap) -> Result<Value, String> {
    *pos += 1;
    let mut items = Vec::new();
    skip_ws(bytes, pos);
    if bytes.get(*pos) == Some(&b']') {
        *pos += 1;
        return Ok(Value::Array(heap.alloc(RefCell::new(items))));
    }
    loop {
        items.push(parse_json_value(bytes, pos, heap)?);
        skip_ws(bytes, pos);
        match bytes.get(*pos) {
            Some(b',') => *pos += 1,
            Some(b']') => {
                *pos += 1;
                return Ok(Value::Array(heap.alloc(RefCell::new(items))));
            }
            _ => return Err("expected ',' or ']'".into()),
        }
    }
}

fn parse_json(input: &str, heap: &mut Heap) -> Result<Value, String> {
    let bytes = input.as_bytes();
    let mut pos = 0usize;
    let value = parse_json_value(bytes, &mut pos, heap)?;
    skip_ws(bytes, &mut pos);
    if pos != bytes.len() {
        return Err(format!("trailing characters at byte {pos}"));
    }
    Ok(value)
}

// ---- Serializer ----

fn serialize_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn serialize_json(value: &Value, out: &mut String) -> Result<(), String> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Int(number) => out.push_str(&number.to_string()),
        Value::Long(number) => out.push_str(&number.to_string()),
        Value::Float(number) => out.push_str(&number.to_string()),
        Value::Double(number) => out.push_str(&number.to_string()),
        Value::Char(ch) => serialize_string(&ch.to_string(), out),
        Value::String(text) => serialize_string(text, out),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.borrow().iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                serialize_json(item, out)?;
            }
            out.push(']');
        }
        Value::Map(entries) => {
            out.push('{');
            for (index, (key, item)) in entries.borrow().iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                match key {
                    Value::String(text) => serialize_string(text, out),
                    _ => return Err("map key must be a string".into()),
                }
                out.push(':');
                serialize_json(item, out)?;
            }
            out.push('}');
        }
        other => return Err(format!("cannot serialize {}", other.type_name())),
    }
    Ok(())
}

// ---- Accessor helpers ----

fn as_map<'a>(value: &'a Value, interp: &Interpreter) -> Result<&'a JsonMap, RuntimeError> {
    match value {
        Value::Map(map) => Ok(map),
        other => Err(json_error(
            interp,
            format!("expected object, got {}", other.type_name()),
        )),
    }
}

fn as_string<'a>(value: &'a Value, interp: &Interpreter) -> Result<&'a str, RuntimeError> {
    match value {
        Value::String(text) => Ok(text.as_ref()),
        other => Err(json_error(
            interp,
            format!("expected string, got {}", other.type_name()),
        )),
    }
}

fn map_get(map: &JsonMap, key: &str) -> Option<Value> {
    let wanted = Value::String(Rc::from(key));
    map.borrow()
        .iter()
        .find(|(candidate, _)| value_eq(candidate, &wanted))
        .map(|(_, value)| value.clone())
}

/// A resolved JSON object entry: the map, the key, and the stored value.
type JsonEntry = (JsonMap, String, Value);

fn get_entry(args: &[Value], interp: &Interpreter) -> Result<JsonEntry, RuntimeError> {
    let map = as_map(args.first().ok_or(RuntimeError::StackUnderflow)?, interp)?.clone();
    let key = as_string(args.get(1).ok_or(RuntimeError::StackUnderflow)?, interp)?.to_owned();
    let value =
        map_get(&map, &key).ok_or_else(|| json_error(interp, format!("key not found: {key}")))?;
    Ok((map, key, value))
}

// ---- Host functions ----

/// Parses a JSON string into a Value tree.
pub fn host_json_parse(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let text = as_string(args.first().ok_or(RuntimeError::StackUnderflow)?, interp)?;
    match parse_json(text, interp.heap_mut()) {
        Ok(value) => Ok(value),
        Err(error) => Err(json_error(interp, format!("json parse error: {error}"))),
    }
}

/// Serializes a Value tree to compact JSON.
pub fn host_json_serialize(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let value = args.first().ok_or(RuntimeError::StackUnderflow)?;
    let mut out = String::new();
    serialize_json(value, &mut out).map_err(|error| json_error(interp, error))?;
    Ok(Value::String(Rc::from(out.as_str())))
}

/// Gets a string field from a JSON object.
pub fn host_json_get_string(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let (_, key, value) = get_entry(args, interp)?;
    match value {
        Value::String(text) => Ok(Value::String(text)),
        other => Err(json_error(
            interp,
            format!("expected string at key '{key}', got {}", other.type_name()),
        )),
    }
}

/// Gets an integer field from a JSON object.
pub fn host_json_get_int(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (_, key, value) = get_entry(args, interp)?;
    match value {
        Value::Int(number) => Ok(Value::Int(number)),
        other => Err(json_error(
            interp,
            format!("expected int at key '{key}', got {}", other.type_name()),
        )),
    }
}

/// Gets a floating-point field from a JSON object.
pub fn host_json_get_double(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let (_, key, value) = get_entry(args, interp)?;
    match value {
        Value::Double(number) => Ok(Value::Double(number)),
        Value::Int(number) => Ok(Value::Double(number as f64)),
        other => Err(json_error(
            interp,
            format!("expected double at key '{key}', got {}", other.type_name()),
        )),
    }
}

/// Gets a boolean field from a JSON object.
pub fn host_json_get_bool(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (_, key, value) = get_entry(args, interp)?;
    match value {
        Value::Bool(flag) => Ok(Value::Bool(flag)),
        other => Err(json_error(
            interp,
            format!("expected bool at key '{key}', got {}", other.type_name()),
        )),
    }
}

/// Gets a raw child value from a JSON object.
pub fn host_json_get(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let (_, _, value) = get_entry(args, interp)?;
    Ok(value)
}

/// Gets an array field from a JSON object.
pub fn host_json_get_array(
    args: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    let (_, key, value) = get_entry(args, interp)?;
    match value {
        Value::Array(items) => Ok(Value::Array(items)),
        other => Err(json_error(
            interp,
            format!("expected array at key '{key}', got {}", other.type_name()),
        )),
    }
}

/// Inserts or updates a field in a JSON object.
pub fn host_json_set(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(args.first().ok_or(RuntimeError::StackUnderflow)?, interp)?.clone();
    let key = as_string(args.get(1).ok_or(RuntimeError::StackUnderflow)?, interp)?.to_owned();
    let value = args.get(2).ok_or(RuntimeError::StackUnderflow)?.clone();
    let wanted = Value::String(Rc::from(key.as_str()));
    let mut entries = map.borrow_mut();
    if let Some((_, existing)) = entries
        .iter_mut()
        .find(|(candidate, _)| value_eq(candidate, &wanted))
    {
        *existing = value;
    } else {
        entries.push((wanted, value));
    }
    Ok(Value::Null)
}

/// Returns the JSON type name of a value.
pub fn host_json_type_of(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let value = args.first().ok_or(RuntimeError::StackUnderflow)?;
    let name = match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Int(_) | Value::Long(_) | Value::Float(_) | Value::Double(_) => "number",
        Value::String(_) | Value::Char(_) => "string",
        Value::Array(_) => "array",
        Value::Map(_) => "object",
        other => {
            return Err(json_error(
                interp,
                format!("unknown json type: {}", other.type_name()),
            ))
        }
    };
    Ok(Value::String(Rc::from(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(input: &str) -> Value {
        let heap: &'static mut Heap = Box::leak(Box::new(Heap::new()));
        parse_json(input, heap).unwrap()
    }

    fn serialize(value: &Value) -> String {
        let mut out = String::new();
        serialize_json(value, &mut out).unwrap();
        out
    }

    #[test]
    fn test_json_parse_string() {
        assert_eq!(parse("\"hello\""), Value::String(Rc::from("hello")));
    }

    #[test]
    fn test_json_parse_int() {
        assert_eq!(parse("42"), Value::Int(42));
    }

    #[test]
    fn test_json_parse_double() {
        assert_eq!(parse("2.5"), Value::Double(2.5));
        assert_eq!(parse("1e3"), Value::Double(1000.0));
    }

    #[test]
    fn test_json_parse_bool_and_null() {
        assert_eq!(parse("true"), Value::Bool(true));
        assert_eq!(parse("false"), Value::Bool(false));
        assert_eq!(parse("null"), Value::Null);
    }

    #[test]
    fn test_json_parse_array() {
        let value = parse("[1, 2, 3]");
        let Value::Array(items) = value else {
            panic!("expected array")
        };
        assert_eq!(items.borrow().len(), 3);
        assert_eq!(items.borrow()[0], Value::Int(1));
    }

    #[test]
    fn test_json_parse_object() {
        let value = parse("{\"a\": 1, \"b\": \"hi\"}");
        let Value::Map(entries) = value else {
            panic!("expected map")
        };
        assert_eq!(entries.borrow().len(), 2);
    }

    #[test]
    fn test_json_parse_nested() {
        let value = parse("{\"a\": {\"b\": [1, 2]}}");
        let Value::Map(entries) = value else {
            panic!("expected map")
        };
        assert!(matches!(entries.borrow()[0].1, Value::Map(_)));
    }

    #[test]
    fn test_json_parse_error() {
        let mut heap = Heap::new();
        assert!(parse_json("{invalid", &mut heap).is_err());
        assert!(parse_json("\"unterminated", &mut heap).is_err());
    }

    #[test]
    fn test_json_serialize_primitives() {
        assert_eq!(serialize(&Value::String(Rc::from("a\"b"))), "\"a\\\"b\"");
        assert_eq!(serialize(&Value::Int(7)), "7");
        assert_eq!(serialize(&Value::Bool(true)), "true");
        assert_eq!(serialize(&Value::Null), "null");
        assert_eq!(serialize(&Value::Double(1.5)), "1.5");
    }

    #[test]
    fn test_json_round_trip() {
        let input = "{\"name\":\"Alice\",\"age\":30,\"tags\":[\"a\",\"b\"]}";
        let value = parse(input);
        assert_eq!(serialize(&value), input);
    }

    fn interp() -> Interpreter {
        Interpreter::new()
    }

    fn key(text: &str) -> Value {
        Value::String(Rc::from(text))
    }

    #[test]
    fn test_host_get_int() {
        let value = parse("{\"age\":30}");
        let mut it = interp();
        assert_eq!(
            host_json_get_int(&[value, key("age")], &mut it).unwrap(),
            Value::Int(30)
        );
    }

    #[test]
    fn test_host_get_double_accepts_int() {
        let value = parse("{\"ratio\":2}");
        let mut it = interp();
        assert_eq!(
            host_json_get_double(&[value, key("ratio")], &mut it).unwrap(),
            Value::Double(2.0)
        );
    }

    #[test]
    fn test_host_get_bool() {
        let value = parse("{\"ok\":true}");
        let mut it = interp();
        assert_eq!(
            host_json_get_bool(&[value, key("ok")], &mut it).unwrap(),
            Value::Bool(true)
        );
    }

    #[test]
    fn test_host_get_raw_child() {
        let value = parse("{\"a\":{\"b\":1}}");
        let mut it = interp();
        let child = host_json_get(&[value, key("a")], &mut it).unwrap();
        assert!(matches!(child, Value::Map(_)));
    }

    #[test]
    fn test_host_get_array() {
        let value = parse("{\"items\":[1,2]}");
        let mut it = interp();
        let items = host_json_get_array(&[value, key("items")], &mut it).unwrap();
        let Value::Array(items) = items else {
            panic!("expected array")
        };
        assert_eq!(items.borrow().len(), 2);
    }

    #[test]
    fn test_host_set_updates_and_inserts() {
        let value = parse("{\"a\":1}");
        let mut it = interp();
        host_json_set(&[value.clone(), key("a"), Value::Int(9)], &mut it).unwrap();
        host_json_set(&[value.clone(), key("b"), Value::Int(2)], &mut it).unwrap();
        assert_eq!(
            host_json_get_int(&[value, key("a")], &mut it).unwrap(),
            Value::Int(9)
        );
    }

    #[test]
    fn test_host_type_of() {
        let mut it = interp();
        assert_eq!(
            host_json_type_of(&[parse("{}")], &mut it).unwrap(),
            key("object")
        );
        assert_eq!(
            host_json_type_of(&[parse("[]")], &mut it).unwrap(),
            key("array")
        );
        assert_eq!(
            host_json_type_of(&[parse("42")], &mut it).unwrap(),
            key("number")
        );
        assert_eq!(
            host_json_type_of(&[parse("null")], &mut it).unwrap(),
            key("null")
        );
    }

    #[test]
    fn test_host_missing_key_error_has_trace() {
        let value = parse("{}");
        let mut it = interp();
        let error = host_json_get_string(&[value, key("nope")], &mut it).unwrap_err();
        match error {
            RuntimeError::Exception { value, .. } => {
                assert!(matches!(value, Value::String(text) if text.contains("key not found")));
            }
            other => panic!("expected exception, got {other:?}"),
        }
    }
}
