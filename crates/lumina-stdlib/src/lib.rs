//! Minimal standard library for the Lumina language.
//!
//! This crate injects a small `System` type set into semantic analysis and
//! supplies the native functions that back its methods.

mod host;
mod registry;
mod types;

pub use host::{host_fn_by_name, host_fn_table, host_fns};
pub use registry::inject_builtins;
