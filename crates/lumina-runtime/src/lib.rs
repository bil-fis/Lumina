//! Minimal LIR runtime for the Lumina interpreter.

mod error;
mod interp;
mod value;

pub use error::RuntimeError;
pub use interp::Interpreter;
pub use value::Value;
