use std::collections::{HashMap, VecDeque};

use lumina_diag::{Diagnostic, FileId, Label, Severity, Span};

use crate::stack_effect::stack_effect;
use crate::{Chunk, Constant, Op, Program};

/// A chunk that has passed verification and carries its computed `max_stack`.
#[derive(Clone, Debug)]
pub struct VerifiedChunk {
    /// Stable chunk identifier.
    pub id: u32,
    /// Human-readable chunk name.
    pub name: String,
    /// Instructions in execution order.
    pub ops: Vec<Op>,
    /// Constant pool.
    pub constants: Vec<Constant>,
    /// Local slots.
    pub locals: Vec<crate::LocalSlot>,
    /// Number of argument slots.
    pub arg_count: u16,
    /// Return shape.
    pub return_kind: crate::ReturnKind,
    /// Chunk role.
    pub kind: crate::ChunkKind,
    /// Maximum operand stack depth.
    pub max_stack: u16,
}

/// Verifies every chunk in `program` and fills each `max_stack`.
pub fn verify(program: &Program) -> Result<Vec<VerifiedChunk>, Vec<Diagnostic>> {
    let mut all_diags = Vec::new();
    let mut verified = Vec::new();

    for chunk in &program.chunks {
        let mut diags = Vec::new();
        check_basic(chunk, &mut diags);
        if !diags.is_empty() {
            all_diags.extend(diags);
            continue;
        }

        match check_stack(chunk) {
            Ok(max_stack) => verified.push(to_verified(chunk, max_stack)),
            Err(mut stack_diags) => all_diags.append(&mut stack_diags),
        }
    }

    if all_diags.is_empty() {
        Ok(verified)
    } else {
        Err(all_diags)
    }
}

fn check_basic(chunk: &Chunk, diags: &mut Vec<Diagnostic>) {
    for (pc, op) in chunk.ops.iter().enumerate() {
        match op {
            Op::Jump(target)
            | Op::JumpIfTrue(target)
            | Op::JumpIfFalse(target)
            | Op::JumpIfNull(target) => {
                if *target as usize >= chunk.ops.len() {
                    diags.push(diagnostic(
                        "LUM0600",
                        format!(
                            "jump target {} out of bounds in chunk `{}`",
                            target, chunk.name
                        ),
                        pc,
                    ));
                }
            }
            Op::Switch(targets) => {
                for target in targets {
                    if *target as usize >= chunk.ops.len() {
                        diags.push(diagnostic(
                            "LUM0600",
                            format!(
                                "switch target {} out of bounds in chunk `{}`",
                                target, chunk.name
                            ),
                            pc,
                        ));
                    }
                }
            }
            Op::LoadLocal(index) | Op::StoreLocal(index) => {
                if *index as usize >= chunk.locals.len() {
                    diags.push(diagnostic(
                        "LUM0603",
                        format!("local slot {} out of bounds", index),
                        pc,
                    ));
                }
            }
            Op::LoadArg(index) | Op::StoreArg(index) => {
                if *index as usize >= chunk.arg_count as usize {
                    diags.push(diagnostic(
                        "LUM0604",
                        format!("argument slot {} out of bounds", index),
                        pc,
                    ));
                }
            }
            Op::PushString(index) => {
                let valid = chunk
                    .constants
                    .get(*index as usize)
                    .is_some_and(|value| matches!(value, Constant::String(_)));
                if !valid {
                    diags.push(diagnostic(
                        "LUM0605",
                        format!("constant slot {} is not a string", index),
                        pc,
                    ));
                }
            }
            _ => {}
        }
    }
}

fn check_stack(chunk: &Chunk) -> Result<u16, Vec<Diagnostic>> {
    if chunk.ops.is_empty() {
        return Ok(0);
    }

    let mut entry_depth: HashMap<usize, u16> = HashMap::new();
    let mut queue: VecDeque<usize> = VecDeque::new();
    entry_depth.insert(0, 0);
    queue.push_back(0);
    let mut max_seen = 0u16;

    while let Some(pc) = queue.pop_front() {
        let depth = *entry_depth.get(&pc).unwrap_or(&0);
        let op = &chunk.ops[pc];
        let (pop, push) = stack_effect(op);
        if depth < pop {
            return Err(vec![diagnostic(
                "LUM0602",
                format!(
                    "stack underflow at pc {}: need {} values, have {}",
                    pc, pop, depth
                ),
                pc,
            )]);
        }
        let new_depth = u32::from(depth) - u32::from(pop) + u32::from(push);
        let new_depth = u16::try_from(new_depth).unwrap_or(u16::MAX);
        max_seen = max_seen.max(new_depth);

        match op {
            Op::Jump(target) => {
                visit(
                    *target as usize,
                    new_depth,
                    &mut entry_depth,
                    &mut queue,
                    chunk,
                )?;
            }
            Op::JumpIfTrue(target) | Op::JumpIfFalse(target) | Op::JumpIfNull(target) => {
                visit(
                    *target as usize,
                    new_depth,
                    &mut entry_depth,
                    &mut queue,
                    chunk,
                )?;
                visit(pc + 1, new_depth, &mut entry_depth, &mut queue, chunk)?;
            }
            Op::Switch(targets) => {
                for target in targets {
                    visit(
                        *target as usize,
                        new_depth,
                        &mut entry_depth,
                        &mut queue,
                        chunk,
                    )?;
                }
                visit(pc + 1, new_depth, &mut entry_depth, &mut queue, chunk)?;
            }
            Op::RetVoid | Op::RetValue => {}
            _ => visit(pc + 1, new_depth, &mut entry_depth, &mut queue, chunk)?,
        }
    }

    Ok(max_seen)
}

fn visit(
    pc: usize,
    depth: u16,
    entry_depth: &mut HashMap<usize, u16>,
    queue: &mut VecDeque<usize>,
    chunk: &Chunk,
) -> Result<(), Vec<Diagnostic>> {
    if pc >= chunk.ops.len() {
        return Ok(());
    }
    match entry_depth.get(&pc).copied() {
        Some(existing) if existing != depth => Err(vec![diagnostic(
            "LUM0601",
            format!(
                "stack depth mismatch at pc {}: {} vs {}",
                pc, existing, depth
            ),
            pc,
        )]),
        Some(_) => Ok(()),
        None => {
            entry_depth.insert(pc, depth);
            queue.push_back(pc);
            Ok(())
        }
    }
}

fn to_verified(chunk: &Chunk, max_stack: u16) -> VerifiedChunk {
    VerifiedChunk {
        id: chunk.id,
        name: chunk.name.clone(),
        ops: chunk.ops.clone(),
        constants: chunk.constants.clone(),
        locals: chunk.locals.clone(),
        arg_count: chunk.arg_count,
        return_kind: chunk.return_kind.clone(),
        kind: chunk.kind.clone(),
        max_stack,
    }
}

fn diagnostic(code: &'static str, message: impl Into<String>, pc: usize) -> Diagnostic {
    let message = message.into();
    let span = Span {
        file: FileId(0),
        start: pc as u32,
        end: (pc + 1) as u32,
    };
    Diagnostic {
        code,
        severity: Severity::Error,
        message: message.clone(),
        span,
        labels: vec![Label { span, message }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    }
}
