//! Minimal standard library for the Lumina language.
//!
//! This crate injects a small `System` type set into semantic analysis and
//! supplies the native functions that back its methods.

pub mod embedded;
mod host;
mod inject;

pub use embedded::STDLIB_FILES;
pub use host::{host_fn_by_name, host_fn_table, host_fns};
pub use inject::inject_builtins;
