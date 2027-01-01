//! Execution engine abstraction for the Lumina runtime.
//!
//! The interpreter is the default [`ExecutionEngine`]; a future JIT backend
//! (see `docs/jit-abi.md`) implements the same trait so call sites can switch
//! between tiers without touching the LIR program.

use std::sync::Arc;

use crate::error::RuntimeError;
use crate::interp::Interpreter;
use crate::value::Value;
use lumina_lir::Program;

/// Executes LIR chunks. Implemented by the interpreter today and by the JIT
/// compiler tomorrow; both tiers share this interface (tiered compilation).
pub trait ExecutionEngine {
    /// Executes the chunk at `chunk_idx` with `args` and returns its result.
    ///
    /// `args` are the callee's argument slot values in declaration order.
    fn execute_chunk(&mut self, chunk_idx: u32, args: Vec<Value>) -> Result<Value, RuntimeError>;
}

impl ExecutionEngine for Interpreter {
    fn execute_chunk(&mut self, chunk_idx: u32, args: Vec<Value>) -> Result<Value, RuntimeError> {
        let program: Arc<Program> = self.program.clone().ok_or(RuntimeError::ProgramNotLoaded)?;
        let verified = self
            .verified
            .clone()
            .ok_or(RuntimeError::ProgramNotLoaded)?;
        self.run_chunk(&program, &verified, chunk_idx, args)
    }
}
