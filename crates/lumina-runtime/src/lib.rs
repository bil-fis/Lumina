//! Minimal LIR runtime for the Lumina interpreter.

mod error;
mod interp;
mod value;

pub use error::{RuntimeError, TraceEntry};
pub use interp::{HostFn, Interpreter};
pub use value::{value_eq, DelegateInstance, ObjectInstance, StopwatchState, TypeInstance, Value};
