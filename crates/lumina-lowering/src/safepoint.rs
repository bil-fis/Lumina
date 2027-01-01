//! Safepoint annotation and stack maps for generated chunks (JIT-3 / JIT-4).
//!
//! Every call, allocation and loop back edge becomes a safepoint so a future
//! JIT can coordinate GC pauses (see `docs/jit-abi.md`). Each safepoint gets a
//! stack map listing the local slots the GC must scan.

use lumina_lir::{LiveSlot, Op, Program, Safepoint, SafepointKind, StackMap, ValueType};

/// Annotates every chunk of `program` with safepoints and stack maps.
pub(crate) fn annotate_safepoints(program: &mut Program) {
    for chunk in &mut program.chunks {
        chunk.safepoints.clear();
        chunk.stack_maps.clear();
        // v0.1 simplification: every local is reported live at every
        // safepoint; `is_ref` comes from the slot's declared value type.
        let live_slots: Vec<LiveSlot> = chunk
            .locals
            .iter()
            .enumerate()
            .map(|(slot, local)| LiveSlot {
                slot: slot as u16,
                is_ref: matches!(local.ty, ValueType::Object | ValueType::Type(_)),
            })
            .collect();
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
            chunk.stack_maps.push(StackMap {
                pc: pc as u32,
                live_slots: live_slots.clone(),
            });
        }
    }
}
