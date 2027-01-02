//! Language Server Protocol support for Lumina source files.

mod backend;
mod dotnet;
mod navigation;
mod symbols;

pub use backend::Backend;
