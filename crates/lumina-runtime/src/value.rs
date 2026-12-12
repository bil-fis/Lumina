use std::rc::Rc;

use crate::error::RuntimeError;

/// A runtime value in the Phase 1 interpreter.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Null reference.
    Null,
    /// Boolean value.
    Bool(bool),
    /// 32-bit integer.
    Int(i32),
    /// 64-bit integer.
    Long(i64),
    /// 32-bit float.
    Float(f32),
    /// 64-bit float.
    Double(f64),
    /// Character value.
    Char(char),
    /// Reference-counted string.
    String(Rc<str>),
}

impl Value {
    /// Returns the runtime type name used in diagnostics.
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Bool(_) => "bool",
            Value::Int(_) => "int",
            Value::Long(_) => "long",
            Value::Float(_) => "float",
            Value::Double(_) => "double",
            Value::Char(_) => "char",
            Value::String(_) => "string",
        }
    }

    /// Converts this value to `bool`.
    pub fn as_bool(&self) -> Result<bool, RuntimeError> {
        match self {
            Value::Bool(value) => Ok(*value),
            _ => Err(Self::mismatch("bool", self)),
        }
    }

    /// Converts this value to `i32`.
    pub fn as_int(&self) -> Result<i32, RuntimeError> {
        match self {
            Value::Int(value) => Ok(*value),
            _ => Err(Self::mismatch("int", self)),
        }
    }

    /// Converts this value to `i64`.
    pub fn as_long(&self) -> Result<i64, RuntimeError> {
        match self {
            Value::Long(value) => Ok(*value),
            _ => Err(Self::mismatch("long", self)),
        }
    }

    /// Converts this value to `f32`.
    pub fn as_float(&self) -> Result<f32, RuntimeError> {
        match self {
            Value::Float(value) => Ok(*value),
            _ => Err(Self::mismatch("float", self)),
        }
    }

    /// Converts this value to `f64`.
    pub fn as_double(&self) -> Result<f64, RuntimeError> {
        match self {
            Value::Double(value) => Ok(*value),
            _ => Err(Self::mismatch("double", self)),
        }
    }

    /// Converts this value to `char`.
    pub fn as_char(&self) -> Result<char, RuntimeError> {
        match self {
            Value::Char(value) => Ok(*value),
            _ => Err(Self::mismatch("char", self)),
        }
    }

    /// Converts this value to a string slice.
    pub fn as_string(&self) -> Result<&str, RuntimeError> {
        match self {
            Value::String(value) => Ok(value),
            _ => Err(Self::mismatch("string", self)),
        }
    }

    /// Whether this value is the null reference.
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    fn mismatch(expected: &'static str, got: &Value) -> RuntimeError {
        RuntimeError::TypeMismatch {
            expected,
            got: got.type_name(),
            pc: 0,
        }
    }
}
