use serde::{Deserialize, Serialize};

use crate::ValueType;

/// One LIR instruction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Op {
    /// Push a 32-bit integer constant.
    PushInt(i32),
    /// Push a 64-bit integer constant.
    PushLong(i64),
    /// Push a 32-bit float constant.
    PushFloat(f32),
    /// Push a 64-bit float constant.
    PushDouble(f64),
    /// Push a constant-pool string by index.
    PushString(u32),
    /// Push a character constant.
    PushChar(char),
    /// Push a boolean constant.
    PushBool(bool),
    /// Push a null reference.
    PushNull,

    /// Load a local slot.
    LoadLocal(u16),
    /// Store into a local slot.
    StoreLocal(u16),
    /// Load an argument slot.
    LoadArg(u16),
    /// Store into an argument slot.
    StoreArg(u16),

    /// Integer or floating-point addition.
    Add,
    /// Integer or floating-point subtraction.
    Sub,
    /// Integer or floating-point multiplication.
    Mul,
    /// Integer or floating-point division.
    Div,
    /// Integer or floating-point remainder.
    Rem,
    /// Numeric negation.
    Neg,

    /// Equality comparison.
    Eq,
    /// Inequality comparison.
    Ne,
    /// Less-than comparison.
    Lt,
    /// Greater-than comparison.
    Gt,
    /// Less-than-or-equal comparison.
    Le,
    /// Greater-than-or-equal comparison.
    Ge,

    /// Non-short-circuit boolean and.
    And,
    /// Non-short-circuit boolean or.
    Or,
    /// Boolean negation.
    Not,

    /// Bitwise and.
    BitAnd,
    /// Bitwise or.
    BitOr,
    /// Bitwise xor.
    BitXor,
    /// Left shift.
    Shl,
    /// Right shift.
    Shr,
    /// Bitwise complement.
    BitNot,

    /// Unconditional jump.
    Jump(u32),
    /// Jump when the popped boolean is true.
    JumpIfTrue(u32),
    /// Jump when the popped boolean is false.
    JumpIfFalse(u32),
    /// Jump when the popped reference is null.
    JumpIfNull(u32),
    /// Jump through a table using a popped integer index.
    Switch(Vec<u32>),

    /// Pop the stack top.
    Pop,
    /// Duplicate the stack top.
    Dup,
    /// Swap the two stack top values.
    Swap,

    /// Return without a value.
    RetVoid,
    /// Pop and return the stack top.
    RetValue,

    /// No operation.
    Nop,

    /// Allocate an object instance of a type and push it.
    NewObj(u32),
    /// Pop an object and push one of its fields.
    LoadField(u32),
    /// Pop a value and an object, then write a field.
    StoreField(u32),
    /// Push a static field value.
    LoadStaticField(u32),
    /// Pop a value and write a static field.
    StoreStaticField(u32),
    /// Invoke a method directly by method index.
    Call(u32),
    /// Invoke a method virtually by declaration method index.
    CallVirtual(u32),

    /// Pop a value and push its string representation.
    ToString,
    /// Convert between value types.
    Convert {
        /// Source value type.
        from: ValueType,
        /// Target value type.
        to: ValueType,
    },
    /// Cast an object to a class type.
    CastClass(u32),
    /// Push whether an object is an instance of a class type.
    IsInstance(u32),
    /// Cast an object to a class type or push null.
    AsInstance(u32),
    /// Pop a string message and fail the assertion.
    AssertMsg,

    /// Push a delegate bound to a chunk.
    NewDelegate(u32),
    /// Pop arguments and a delegate, then invoke the delegate.
    CallDelegate(u16),
    /// Pop a value and throw it as an exception.
    Throw,

    /// Push an empty array.
    NewArray,
    /// Pop `n` values and push an array containing them.
    ArrayLit(u32),
    /// Pop an index and array, then push the element.
    LoadElem,
    /// Pop a value, index and array, then write the element.
    StoreElem,
    /// Pop an array and push its length.
    ArrayLength,
    /// Pop a size and push an array pre-filled with nulls.
    NewArraySized,
    /// Invoke a registered host function by index.
    CallHost(u32),
    /// Invoke a dynamically loaded `extern fn` by index into `Program::extern_functions`.
    CallExtern(u32),
    /// Invoke a .NET CLR method by index into `Program::clr_methods`.
    CallClr(u32),
    /// Instantiate a CLR type by index into `Program::clr_object_types`.
    NewClrObject(u32),
    /// Invoke a CLR instance method; `this` is a popped `ClrObject` handle.
    CallClrInstance(u32),
    /// Pop a `ClrObject` handle and push a property value.
    GetClrProperty(u32),
    /// Pop a value and a `ClrObject` handle, then write the property.
    SetClrProperty(u32),
    /// Pop a key and map, then push the value (or null when absent).
    MapGet,
    /// Pop a value, key and map, then write the entry.
    MapSet,
    /// Pop a key and map, then push whether the key exists.
    MapContains,
    /// Pop a key and map, then push whether the key was removed.
    MapRemove,
    /// Pop a map and push its entry count.
    MapLength,
    /// Push a runtime type handle for `program.types[idx]`.
    LoadType(u32),
    /// Pop a value and push whether its variant matches a primitive value type.
    IsPrimitive(crate::ValueType),
}

impl Op {
    /// Returns a stable instruction name for diagnostics and debugging.
    pub fn name(&self) -> &'static str {
        match self {
            Op::PushInt(_) => "PushInt",
            Op::PushLong(_) => "PushLong",
            Op::PushFloat(_) => "PushFloat",
            Op::PushDouble(_) => "PushDouble",
            Op::PushString(_) => "PushString",
            Op::PushChar(_) => "PushChar",
            Op::PushBool(_) => "PushBool",
            Op::PushNull => "PushNull",
            Op::LoadLocal(_) => "LoadLocal",
            Op::StoreLocal(_) => "StoreLocal",
            Op::LoadArg(_) => "LoadArg",
            Op::StoreArg(_) => "StoreArg",
            Op::Add => "Add",
            Op::Sub => "Sub",
            Op::Mul => "Mul",
            Op::Div => "Div",
            Op::Rem => "Rem",
            Op::Neg => "Neg",
            Op::Eq => "Eq",
            Op::Ne => "Ne",
            Op::Lt => "Lt",
            Op::Gt => "Gt",
            Op::Le => "Le",
            Op::Ge => "Ge",
            Op::And => "And",
            Op::Or => "Or",
            Op::Not => "Not",
            Op::BitAnd => "BitAnd",
            Op::BitOr => "BitOr",
            Op::BitXor => "BitXor",
            Op::Shl => "Shl",
            Op::Shr => "Shr",
            Op::BitNot => "BitNot",
            Op::Jump(_) => "Jump",
            Op::JumpIfTrue(_) => "JumpIfTrue",
            Op::JumpIfFalse(_) => "JumpIfFalse",
            Op::JumpIfNull(_) => "JumpIfNull",
            Op::Switch(_) => "Switch",
            Op::Pop => "Pop",
            Op::Dup => "Dup",
            Op::Swap => "Swap",
            Op::RetVoid => "RetVoid",
            Op::RetValue => "RetValue",
            Op::Nop => "Nop",
            Op::NewObj(_) => "NewObj",
            Op::LoadField(_) => "LoadField",
            Op::StoreField(_) => "StoreField",
            Op::LoadStaticField(_) => "LoadStaticField",
            Op::StoreStaticField(_) => "StoreStaticField",
            Op::Call(_) => "Call",
            Op::CallVirtual(_) => "CallVirtual",
            Op::ToString => "ToString",
            Op::Convert { .. } => "Convert",
            Op::CastClass(_) => "CastClass",
            Op::IsInstance(_) => "IsInstance",
            Op::AsInstance(_) => "AsInstance",
            Op::AssertMsg => "AssertMsg",
            Op::NewDelegate(_) => "NewDelegate",
            Op::CallDelegate(_) => "CallDelegate",
            Op::Throw => "Throw",
            Op::NewArray => "NewArray",
            Op::ArrayLit(_) => "ArrayLit",
            Op::LoadElem => "LoadElem",
            Op::StoreElem => "StoreElem",
            Op::ArrayLength => "ArrayLength",
            Op::NewArraySized => "NewArraySized",
            Op::CallHost(_) => "CallHost",
            Op::CallExtern(_) => "CallExtern",
            Op::CallClr(_) => "CallClr",
            Op::NewClrObject(_) => "NewClrObject",
            Op::CallClrInstance(_) => "CallClrInstance",
            Op::GetClrProperty(_) => "GetClrProperty",
            Op::SetClrProperty(_) => "SetClrProperty",
            Op::MapGet => "MapGet",
            Op::MapSet => "MapSet",
            Op::MapContains => "MapContains",
            Op::MapRemove => "MapRemove",
            Op::MapLength => "MapLength",
            Op::LoadType(_) => "LoadType",
            Op::IsPrimitive(_) => "IsPrimitive",
        }
    }
}
