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
        | Op::LoadStaticField(_)
        | Op::Dup => (0, 1),
        Op::StoreLocal(_) | Op::StoreArg(_) | Op::Pop | Op::StoreStaticField(_) => (1, 0),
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
        Op::Neg
        | Op::Not
        | Op::BitNot
        | Op::ToString
        | Op::Convert { .. }
        | Op::CastClass(_)
        | Op::IsInstance(_)
        | Op::AsInstance(_) => (1, 1),
        Op::NewObj(_) | Op::NewDelegate(_) | Op::NewArray => (0, 1),
        Op::NewArraySized => (1, 1),
        Op::LoadField(_) => (1, 1),
        Op::StoreField(_) => (2, 0),
        Op::Jump(_) | Op::Swap | Op::RetVoid | Op::Nop | Op::Call(_) | Op::CallVirtual(_) => (0, 0),
        Op::CallDelegate(count) => (count + 1, 1),
        Op::ArrayLit(count) => (*count as u16, 1),
        Op::LoadElem => (2, 1),
        Op::StoreElem => (3, 0),
        Op::ArrayLength => (1, 1),
        Op::JumpIfTrue(_) | Op::JumpIfFalse(_) | Op::JumpIfNull(_) | Op::Switch(_) => (1, 0),
        Op::RetValue | Op::AssertMsg | Op::Throw => (1, 0),
        Op::CallHost(_) | Op::CallExtern(_) | Op::CallClr(_) => (0, 0),
        // CLR instance ops are resolved through the verifier's program-aware
        // stack effect; these are safe fallbacks for unverified programs.
        Op::NewClrObject(_) | Op::GetClrProperty(_) => (0, 1),
        Op::SetClrProperty(_) => (0, 0),
        Op::CallClrInstance(_) => (1, 0),
        Op::MapGet | Op::MapContains | Op::MapRemove => (2, 1),
        Op::MapSet => (3, 0),
        Op::MapLength => (1, 1),
        Op::LoadType(_) => (0, 1),
        Op::IsPrimitive(_) => (1, 1),
    }
}
