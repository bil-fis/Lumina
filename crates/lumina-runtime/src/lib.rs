//! Minimal LIR runtime for the Lumina interpreter.

pub mod clr;
pub mod engine;
mod error;
pub mod ffi;
pub mod gc;
mod interp;
pub mod runtime_metadata;
mod value;

pub use clr::ClrRuntime;
pub use engine::ExecutionEngine;
pub use error::{RuntimeError, TraceEntry};
pub use gc::{Gc, GcTrace, Heap, Tracer};
pub use interp::{HostFn, Interpreter};
pub use runtime_metadata::{
    load_runtime_metadata, MetadataError, RuntimeMetadata, RuntimeMethod, RuntimeType,
};
pub use value::{value_eq, DelegateInstance, ObjectInstance, StopwatchState, TypeInstance, Value};
