use std::collections::{HashMap, VecDeque};

use lumina_diag::{Diagnostic, FileId, Label, Severity, Span};

use crate::stack_effect::stack_effect;
use crate::{Chunk, Constant, Op, Program, ReturnKind, ValueType};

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
    pub return_kind: ReturnKind,
    /// Chunk role.
    pub kind: crate::ChunkKind,
    /// Maximum operand stack depth.
    pub max_stack: u16,
    /// Whether the chunk is static.
    pub is_static: bool,
    /// Exception handlers active for instruction ranges in this chunk.
    pub exception_table: Vec<crate::ExceptionEntry>,
}

/// Verifies every chunk in `program` and fills each `max_stack`.
pub fn verify(program: &Program) -> Result<Vec<VerifiedChunk>, Vec<Diagnostic>> {
    let mut all_diags = Vec::new();
    let mut verified = Vec::new();
    check_program_structure(program, &mut all_diags);

    for chunk in &program.chunks {
        let mut diags = Vec::new();
        check_basic(program, chunk, &mut diags);
        if !diags.is_empty() {
            all_diags.extend(diags);
            continue;
        }

        match check_stack(program, chunk) {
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

fn check_program_structure(program: &Program, diags: &mut Vec<Diagnostic>) {
    for (index, method) in program.methods.iter().enumerate() {
        if method.chunk_idx != u32::MAX && method.chunk_idx as usize >= program.chunks.len() {
            diags.push(structural_diagnostic(
                "LUM0609",
                format!(
                    "method {index} references chunk {} out of bounds",
                    method.chunk_idx
                ),
            ));
        }
        if method.host_fn_idx.is_some() && method.chunk_idx != u32::MAX {
            diags.push(structural_diagnostic(
                "LUM0614",
                format!("host method {index} must not reference an executable chunk"),
            ));
        }
        if method.declaring_type as usize >= program.types.len() {
            diags.push(structural_diagnostic(
                "LUM0606",
                format!(
                    "method {index} references type {} out of bounds",
                    method.declaring_type
                ),
            ));
        }
    }

    for (index, field) in program.fields.iter().enumerate() {
        if field.declaring_type as usize >= program.types.len() {
            diags.push(structural_diagnostic(
                "LUM0606",
                format!(
                    "field {index} references type {} out of bounds",
                    field.declaring_type
                ),
            ));
            continue;
        }
        let total = program.types[field.declaring_type as usize].total_field_count;
        if field.is_static {
            if field.local_slot != u32::MAX {
                diags.push(structural_diagnostic(
                    "LUM0610",
                    format!(
                        "static field {index} has instance slot {}",
                        field.local_slot
                    ),
                ));
            }
        } else if field.local_slot >= total {
            diags.push(structural_diagnostic(
                "LUM0610",
                format!("field {index} has invalid local slot {}", field.local_slot),
            ));
        }
    }

    for (index, ty) in program.types.iter().enumerate() {
        if let Some(parent) = ty.parent {
            if parent as usize >= program.types.len() || parent as usize == index {
                diags.push(structural_diagnostic(
                    "LUM0606",
                    format!("type {index} has invalid parent {parent}"),
                ));
                continue;
            }
            let parent_total = u64::from(program.types[parent as usize].total_field_count);
            let local_count = ty
                .local_fields
                .iter()
                .filter(|&&field| {
                    program
                        .fields
                        .get(field as usize)
                        .is_some_and(|info| !info.is_static)
                })
                .count() as u64;
            let total = u64::from(ty.total_field_count);
            if parent_total + local_count != total {
                diags.push(structural_diagnostic(
                    "LUM0610",
                    format!(
                        "type {index} field count {total} does not match parent {parent_total} plus {local_count} local fields"
                    ),
                ));
            }
        }
    }

    for (index, ty) in program.types.iter().enumerate() {
        if ty.builtin_kind.is_some() && (ty.total_field_count != 0 || !ty.vtable.is_empty()) {
            diags.push(structural_diagnostic(
                "LUM0615",
                format!("builtin collection type {index} must have no fields or vtable"),
            ));
        }
    }

    let expected_vtable = program
        .types
        .iter()
        .find(|ty| ty.builtin_kind.is_none())
        .map_or(0, |ty| ty.vtable.len());
    for (index, ty) in program.types.iter().enumerate() {
        if ty.builtin_kind.is_some() {
            continue;
        }
        if ty.vtable.len() != expected_vtable {
            diags.push(structural_diagnostic(
                "LUM0610",
                format!(
                    "type {index} vtable length {} does not match {expected_vtable}",
                    ty.vtable.len()
                ),
            ));
        }
    }
}

fn check_basic(program: &Program, chunk: &Chunk, diags: &mut Vec<Diagnostic>) {
    for entry in &chunk.exception_table {
        let valid = entry.try_start < entry.try_end
            && entry.try_end as usize <= chunk.ops.len()
            && (entry.handler as usize) < chunk.ops.len();
        if !valid {
            diags.push(diagnostic(
                "LUM0613",
                "invalid exception table entry".to_owned(),
                entry.handler as usize,
            ));
        }
    }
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
                let arg_slots = chunk.arg_count as usize + usize::from(!chunk.is_static);
                if *index as usize >= arg_slots {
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
            Op::NewDelegate(index) if *index as usize >= program.chunks.len() => {
                diags.push(diagnostic(
                    "LUM0612",
                    format!("delegate chunk index {} out of bounds", index),
                    pc,
                ));
            }
            Op::CallHost(index) if *index as usize >= program.host_functions.len() => {
                diags.push(diagnostic(
                    "LUM0613",
                    format!("host function index {} out of bounds", index),
                    pc,
                ));
            }
            Op::CallExtern(index) if *index as usize >= program.extern_functions.len() => {
                diags.push(diagnostic(
                    "LUM0618",
                    format!("extern function index {} out of bounds", index),
                    pc,
                ));
            }
            Op::CallClr(index) if *index as usize >= program.clr_methods.len() => {
                diags.push(diagnostic(
                    "LUM0619",
                    format!("CLR method index {} out of bounds", index),
                    pc,
                ));
            }
            Op::NewClrObject(index) if *index as usize >= program.clr_object_types.len() => {
                diags.push(diagnostic(
                    "LUM0620",
                    format!("CLR object type index {} out of bounds", index),
                    pc,
                ));
            }
            Op::CallClrInstance(index) if *index as usize >= program.clr_methods.len() => {
                diags.push(diagnostic(
                    "LUM0620",
                    format!("CLR instance method index {} out of bounds", index),
                    pc,
                ));
            }
            Op::GetClrProperty(index) | Op::SetClrProperty(index)
                if *index as usize >= program.clr_properties.len() =>
            {
                diags.push(diagnostic(
                    "LUM0620",
                    format!("CLR property index {} out of bounds", index),
                    pc,
                ));
            }
            Op::LoadType(index) if *index as usize >= program.types.len() => {
                diags.push(diagnostic(
                    "LUM0616",
                    format!("type index {} out of bounds", index),
                    pc,
                ));
            }
            Op::IsPrimitive(vt)
                if !matches!(
                    vt,
                    crate::ValueType::Bool
                        | crate::ValueType::Int
                        | crate::ValueType::Long
                        | crate::ValueType::Float
                        | crate::ValueType::Double
                        | crate::ValueType::Char
                        | crate::ValueType::String
                ) =>
            {
                diags.push(diagnostic(
                    "LUM0617",
                    format!("IsPrimitive requires a primitive value type, got {vt:?}"),
                    pc,
                ));
            }
            Op::NewObj(index)
            | Op::CastClass(index)
            | Op::IsInstance(index)
            | Op::AsInstance(index) => {
                if *index as usize >= program.types.len() {
                    diags.push(diagnostic(
                        "LUM0606",
                        format!("type index {} out of bounds", index),
                        pc,
                    ));
                }
            }
            Op::Convert { from, to } => {
                if !is_convert_value_type(from) || !is_convert_value_type(to) {
                    diags.push(diagnostic(
                        "LUM0611",
                        format!("unsupported Convert types {from:?} -> {to:?}"),
                        pc,
                    ));
                }
            }
            Op::LoadStaticField(index) | Op::StoreStaticField(index) => {
                let valid = program
                    .fields
                    .get(*index as usize)
                    .is_some_and(|field| field.is_static);
                if !valid {
                    diags.push(diagnostic(
                        "LUM0607",
                        format!("static field index {} is invalid", index),
                        pc,
                    ));
                }
            }
            Op::Call(index) | Op::CallVirtual(index)
                if *index as usize >= program.methods.len() =>
            {
                diags.push(diagnostic(
                    "LUM0608",
                    format!("method index {} out of bounds", index),
                    pc,
                ));
            }
            _ => {}
        }
    }
}

fn is_convert_value_type(ty: &ValueType) -> bool {
    matches!(
        ty,
        ValueType::Bool
            | ValueType::Int
            | ValueType::Long
            | ValueType::Float
            | ValueType::Double
            | ValueType::Char
    )
}

fn check_stack(program: &Program, chunk: &Chunk) -> Result<u16, Vec<Diagnostic>> {
    if chunk.ops.is_empty() {
        return Ok(0);
    }

    let mut entry_depth: HashMap<usize, u16> = HashMap::new();
    let mut queue: VecDeque<usize> = VecDeque::new();
    entry_depth.insert(0, 0);
    queue.push_back(0);
    for entry in &chunk.exception_table {
        visit(
            entry.handler as usize,
            1,
            &mut entry_depth,
            &mut queue,
            chunk,
        )?;
    }
    let mut max_seen = 0u16;

    while let Some(pc) = queue.pop_front() {
        let depth = *entry_depth.get(&pc).unwrap_or(&0);
        let op = &chunk.ops[pc];
        let (pop, push) = effective_stack_effect(program, op);
        if depth < pop {
            return Err(vec![diagnostic(
                "LUM0602",
                format!(
                    "stack underflow in chunk {}: at pc {}: need {} values, have {}",
                    chunk.name, pc, pop, depth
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
            Op::RetVoid | Op::RetValue | Op::AssertMsg | Op::Throw => {}
            _ => visit(pc + 1, new_depth, &mut entry_depth, &mut queue, chunk)?,
        }
    }

    Ok(max_seen)
}

fn effective_stack_effect(program: &Program, op: &Op) -> (u16, u16) {
    match op {
        Op::Call(index) => {
            let Some(method) = program.methods.get(*index as usize) else {
                return (0, 0);
            };
            let pop = method.arg_count + u16::from(!method.is_static);
            let push = program
                .chunks
                .get(method.chunk_idx as usize)
                .filter(|chunk| chunk.return_kind == ReturnKind::Value)
                .map_or(0, |_| 1);
            (pop, push)
        }
        Op::CallVirtual(index) => {
            let Some(method) = program.methods.get(*index as usize) else {
                return (0, 0);
            };
            let pop = method.arg_count + u16::from(!method.is_static);
            (pop, u16::from(method.return_ty.is_some()))
        }
        Op::CallHost(index) => {
            let Some(meta) = program.host_functions.get(*index as usize) else {
                return (0, 0);
            };
            (meta.arg_count, u16::from(meta.returns_value))
        }
        Op::CallExtern(index) => {
            let Some(extern_fn) = program.extern_functions.get(*index as usize) else {
                return (0, 0);
            };
            (
                extern_fn.param_tys.len() as u16,
                u16::from(extern_fn.return_ty.is_some()),
            )
        }
        Op::CallClr(index) => {
            let Some(clr_method) = program.clr_methods.get(*index as usize) else {
                return (0, 0);
            };
            (
                clr_method.param_tys.len() as u16,
                u16::from(clr_method.return_ty.is_some()),
            )
        }
        Op::NewClrObject(index) => {
            let Some(clr_type) = program.clr_object_types.get(*index as usize) else {
                return (0, 0);
            };
            (clr_type.param_tys.len() as u16, 1)
        }
        Op::CallClrInstance(index) => {
            let Some(clr_method) = program.clr_methods.get(*index as usize) else {
                return (0, 0);
            };
            (
                clr_method.param_tys.len() as u16 + 1,
                u16::from(clr_method.return_ty.is_some()),
            )
        }
        Op::GetClrProperty(_) => (1, 1),
        Op::SetClrProperty(_) => (2, 0),
        _ => stack_effect(op),
    }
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
            format!("stack depth mismatch at pc {pc}: {existing} vs {depth}"),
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
        is_static: chunk.is_static,
        exception_table: chunk.exception_table.clone(),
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
        message_key: None,
        message_args: Default::default(),
        span,
        labels: vec![Label { span, message, message_key: None, message_args: Default::default() }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    }
}

fn structural_diagnostic(code: &'static str, message: impl Into<String>) -> Diagnostic {
    diagnostic(code, message, 0)
}
