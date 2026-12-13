use std::cell::RefCell;
use std::rc::Rc;

use crate::error::RuntimeError;

/// Mutable state behind a `Stopwatch` value.
#[derive(Debug, PartialEq)]
pub struct StopwatchState {
    /// Instant the stopwatch was started, or `None` while stopped/reset.
    pub start: Option<std::time::Instant>,
}

/// A heap-allocated delegate binding.
#[derive(Debug, PartialEq, Eq)]
pub struct DelegateInstance {
    /// Chunk to invoke when the delegate is called.
    pub chunk_idx: u32,
}

/// A runtime type handle produced by `typeof` / `GetType`.
#[derive(Debug, PartialEq, Eq)]
pub struct TypeInstance {
    /// Index of the described type in `Program.types`.
    pub type_id: u32,
    /// Short type name such as `Rect`.
    pub name: String,
    /// Fully qualified type name such as `Lumina.Example.Me.Rect`.
    pub full_name: String,
}

/// A heap-allocated runtime object.
#[derive(Debug)]
pub struct ObjectInstance {
    /// Index of the object's LIR type.
    pub type_idx: u32,
    /// Mutable field slots.
    pub fields: RefCell<Vec<Value>>,
}

impl PartialEq for ObjectInstance {
    fn eq(&self, other: &Self) -> bool {
        self.type_idx == other.type_idx && *self.fields.borrow() == *other.fields.borrow()
    }
}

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
    /// Object instance.
    Object(Rc<ObjectInstance>),
    /// Delegate instance.
    Delegate(Rc<DelegateInstance>),
    /// Array instance with erased element type.
    Array(Rc<RefCell<Vec<Value>>>),
    /// Map instance with linear key-value lookup.
    Map(Rc<RefCell<Vec<(Value, Value)>>>),
    /// Date and time as Unix nanoseconds in UTC.
    DateTime(i64),
    /// Time interval as nanoseconds.
    TimeSpan(i64),
    /// Stopwatch with mutable running state.
    Stopwatch(Rc<RefCell<StopwatchState>>),
    /// Runtime type handle.
    Type(Rc<TypeInstance>),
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
            Value::Object(_) => "object",
            Value::Delegate(_) => "delegate",
            Value::Array(_) => "array",
            Value::Map(_) => "map",
            Value::DateTime(_) => "DateTime",
            Value::TimeSpan(_) => "TimeSpan",
            Value::Stopwatch(_) => "Stopwatch",
            Value::Type(_) => "Type",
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

    /// Returns the object instance when this value is an object.
    pub fn as_object(&self) -> Result<&Rc<ObjectInstance>, RuntimeError> {
        match self {
            Value::Object(value) => Ok(value),
            _ => Err(Self::mismatch("object", self)),
        }
    }

    /// Returns the delegate instance when this value is a delegate.
    pub fn as_delegate(&self) -> Result<&Rc<DelegateInstance>, RuntimeError> {
        match self {
            Value::Delegate(value) => Ok(value),
            _ => Err(Self::mismatch("delegate", self)),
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

/// Compares two runtime values for equality.
///
/// Scalars compare by value; heap references (objects, arrays, maps, delegates)
/// compare by identity. Used by collection operations and the `Eq` opcode.
pub fn value_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Long(x), Value::Long(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Double(x), Value::Double(y)) => x == y,
        (Value::Char(x), Value::Char(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Object(x), Value::Object(y)) => Rc::ptr_eq(x, y),
        (Value::Array(x), Value::Array(y)) => Rc::ptr_eq(x, y),
        (Value::Map(x), Value::Map(y)) => Rc::ptr_eq(x, y),
        (Value::Delegate(x), Value::Delegate(y)) => Rc::ptr_eq(x, y),
        (Value::DateTime(x), Value::DateTime(y)) => x == y,
        (Value::TimeSpan(x), Value::TimeSpan(y)) => x == y,
        (Value::Stopwatch(x), Value::Stopwatch(y)) => Rc::ptr_eq(x, y),
        (Value::Type(x), Value::Type(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}
