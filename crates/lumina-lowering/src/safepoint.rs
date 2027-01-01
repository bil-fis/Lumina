//! Safepoint annotation for generated chunks (JIT-3).
//!
//! Every call, allocation and loop back edge becomes a safepoint so a future
//! JIT can coordinate GC pauses (see `docs/jit-abi.md`).

use lumina_lir::{Op, Program, Safepoint, SafepointKind};

/// Annotates every chunk of `program` with safepoints derived from its ops.
pub(crate) fn annotate_safepoints(program: &mut Program) {
    for chunk in &mut program.chunks {
        chunk.safepoints.clear();
        for (pc, op) in chunk.ops.iter().enumerate() {
            let kind = match op {
                Op::Call(_)
                | Op::CallVirtual(_)
                | Op::CallDelegate(_)
                | Op::CallHost(_)
                | Op::CallExtern(_)
                | Op::CallClr(_) => SafepointKind::Call,
                Op::NewObj(_) | Op::NewArray | Op::NewArraySized | Op::ArrayLit(_) => {
                    SafepointKind::Allocation
                }
                Op::Jump(target)
                | Op::JumpIfTrue(target)
                | Op::JumpIfFalse(target)
                | Op::JumpIfNull(target)
                    if (*target as usize) < pc =>
                {
                    SafepointKind::LoopBackEdge
                }
                _ => continue,
            };
            chunk.safepoints.push(Safepoint {
                pc: pc as u32,
                kind,
            });
        }
    }
}
