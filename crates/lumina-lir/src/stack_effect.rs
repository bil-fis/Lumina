use crate::Op;

/// Returns `(pop_count, push_count)` for `op`.
///
/// Instructions with variable effects are represented by their fixed pop or push portion;
/// control-flow termination is handled by the verifier and interpreter.
pub fn stack_effect(op: &Op) -> (u16, u16) {
    match op {
        Op::PushInt(_)
        | Op::PushLong(_)
        | Op::PushFloat(_)
        | Op::PushDouble(_)
        | Op::PushString(_)
        | Op::PushChar(_)
        | Op::PushBool(_)
        | Op::PushNull
        | Op::LoadLocal(_)
        | Op::LoadArg(_)
        | Op::Dup => (0, 1),
        Op::StoreLocal(_) | Op::StoreArg(_) | Op::Pop => (1, 0),
        Op::Add
        | Op::Sub
        | Op::Mul
        | Op::Div
        | Op::Rem
        | Op::Eq
        | Op::Ne
        | Op::Lt
        | Op::Gt
        | Op::Le
        | Op::Ge
        | Op::And
        | Op::Or
        | Op::BitAnd
        | Op::BitOr
        | Op::BitXor
        | Op::Shl
        | Op::Shr => (2, 1),
        Op::Neg | Op::Not | Op::BitNot => (1, 1),
        Op::Jump(_) | Op::Swap | Op::RetVoid | Op::Nop => (0, 0),
        Op::JumpIfTrue(_) | Op::JumpIfFalse(_) | Op::JumpIfNull(_) | Op::Switch(_) => (1, 0),
        Op::RetValue => (1, 0),
    }
}
