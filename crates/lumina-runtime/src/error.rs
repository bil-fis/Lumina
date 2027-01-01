use std::fmt;

use lumina_lir::ValueType;

use crate::value::Value;

/// One frame of a user exception's call stack (method-level, no line numbers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceEntry {
    /// Name of the method/frame, taken from the LIR chunk name.
    pub method_name: String,
}

/// Error produced while executing a LIR chunk.
#[derive(Debug, Clone, PartialEq)]
pub enum RuntimeError {
    /// The instruction tried to pop from an empty operand stack.
    StackUnderflow,
    /// The operand stack exceeded its verified capacity.
    StackOverflow,
    /// The program counter left the instruction stream.
    InvalidPc(usize),
    /// A local slot index was invalid.
    InvalidLocal(u16),
    /// An argument slot index was invalid.
    InvalidArg(u16),
    /// A constant pool index was invalid or held the wrong kind of value.
    InvalidConstant(u32),
    /// An instruction received a value of the wrong runtime type.
    TypeMismatch {
        /// Expected runtime type name.
        expected: &'static str,
        /// Actual runtime type name.
        got: &'static str,
        /// Instruction position.
        pc: usize,
    },
    /// Integer division or remainder by zero.
    DivisionByZero,
    /// The instruction is reserved for a future phase.
    Unimplemented(&'static str, usize),
    /// The value is not an object instance.
    NotAnObject {
        /// Actual runtime type name.
        got: &'static str,
        /// Instruction position.
        pc: usize,
    },
    /// A type index was invalid.
    InvalidTypeIdx(u32),
    /// A field index was invalid.
    InvalidFieldIdx(u32),
    /// A method index was invalid.
    InvalidMethodIdx(u32),
    /// Virtual dispatch is reserved for Phase 4b.
    CallVirtualUnimplemented(usize),
    /// A value could not be cast to the requested class.
    InvalidCast {
        /// Runtime type name of the value.
        got: &'static str,
        /// Requested LIR type index.
        target_type_idx: u32,
        /// Instruction position.
        pc: usize,
    },
    /// An assertion failed.
    AssertionFailed {
        /// Assertion message.
        message: String,
        /// Instruction position.
        pc: usize,
    },
    /// The value is not an array.
    NotAnArray {
        /// Actual runtime type name.
        got: &'static str,
        /// Instruction position.
        pc: usize,
    },
    /// An array index was out of range.
    IndexOutOfRange {
        /// Requested index.
        idx: i64,
        /// Array length.
        len: usize,
        /// Instruction position.
        pc: usize,
    },
    /// The value is not a map.
    NotAMap {
        /// Actual runtime type name.
        got: &'static str,
        /// Instruction position.
        pc: usize,
    },
    /// A user-thrown exception value, with its method-level call stack.
    /// The trace is ordered from the outermost frame to the innermost.
    Exception {
        /// The thrown value.
        value: Value,
        /// Call-stack frames captured at the throw site.
        trace: Vec<TraceEntry>,
    },
    /// The program requested termination with an exit code.
    ProcessExit(i32),
    /// The value is not a delegate.
    NotADelegate {
        /// Actual runtime type name.
        got: &'static str,
        /// Instruction position.
        pc: usize,
    },
    /// The verified chunk count does not match the program chunk count.
    VerifyMismatch {
        /// Number of chunks in the program.
        program_chunks: usize,
        /// Number of verified chunks supplied.
        verified_chunks: usize,
    },
    /// The number of registered host functions does not match the program metadata.
    HostFnsMismatch {
        /// Number of host functions declared by the program.
        expected: usize,
        /// Number of host functions registered with the interpreter.
        got: usize,
    },
    /// A dynamic library required by an `extern fn` could not be loaded.
    FfiLoadFailed {
        /// Library name from `@import("...")`.
        dll: String,
        /// Platform error details.
        message: String,
    },
    /// The exported symbol was not found in the dynamic library.
    FfiSymbolNotFound {
        /// Library name from `@import("...")`.
        dll: String,
        /// Missing symbol name.
        symbol: String,
    },
    /// An `extern fn` parameter or return type cannot be marshalled.
    FfiUnsupportedType(ValueType),
    /// The C function call could not be performed.
    FfiCallFailed {
        /// Error details.
        message: String,
    },
    /// No .NET CLR host (`hostfxr`) was found on this machine.
    ClrRuntimeNotFound,
    /// The .NET CLR host could not be initialized.
    ClrInitFailed {
        /// Error details.
        message: String,
    },
    /// The requested CLR method could not be loaded.
    ClrMethodNotFound {
        /// CLR type name.
        type_name: String,
        /// CLR method name.
        method_name: String,
        /// Error details.
        message: String,
    },
    /// The CLR method call could not be performed.
    ClrCallFailed {
        /// Error details.
        message: String,
    },
    /// A `CallClr` instruction ran without an initialized CLR host.
    ClrNotInitialized,
    /// A CLR parameter or return type cannot be marshalled.
    ClrUnsupportedType(ValueType),
    /// `execute_chunk` was called before a program was loaded.
    ProgramNotLoaded,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuntimeError::StackUnderflow => write!(f, "operand stack underflow"),
            RuntimeError::StackOverflow => write!(f, "operand stack overflow"),
            RuntimeError::InvalidPc(pc) => write!(f, "invalid program counter {pc}"),
            RuntimeError::InvalidLocal(index) => write!(f, "invalid local slot {index}"),
            RuntimeError::InvalidArg(index) => write!(f, "invalid argument slot {index}"),
            RuntimeError::InvalidConstant(index) => write!(f, "invalid constant slot {index}"),
            RuntimeError::TypeMismatch { expected, got, pc } => write!(
                f,
                "type mismatch at pc {pc}: expected {expected}, got {got}"
            ),
            RuntimeError::DivisionByZero => write!(f, "division by zero"),
            RuntimeError::Unimplemented(op, pc) => {
                write!(f, "instruction {op} is not implemented at pc {pc}")
            }
            RuntimeError::NotAnObject { got, pc } => {
                write!(f, "expected object at pc {pc}, got {got}")
            }
            RuntimeError::InvalidTypeIdx(index) => write!(f, "invalid type index {index}"),
            RuntimeError::InvalidFieldIdx(index) => write!(f, "invalid field index {index}"),
            RuntimeError::InvalidMethodIdx(index) => write!(f, "invalid method index {index}"),
            RuntimeError::CallVirtualUnimplemented(pc) => {
                write!(f, "virtual call is not implemented at pc {pc}")
            }
            RuntimeError::InvalidCast {
                got,
                target_type_idx,
                pc,
            } => write!(
                f,
                "invalid cast at pc {pc}: {got} cannot be cast to type {target_type_idx}"
            ),
            RuntimeError::AssertionFailed { message, pc } => {
                write!(f, "assertion failed at pc {pc}: {message}")
            }
            RuntimeError::NotAnArray { got, pc } => {
                write!(f, "expected array at pc {pc}, got {got}")
            }
            RuntimeError::IndexOutOfRange { idx, len, pc } => {
                write!(f, "array index {idx} out of range at pc {pc} (len {len})")
            }
            RuntimeError::NotAMap { got, pc } => {
                write!(f, "expected map at pc {pc}, got {got}")
            }
            RuntimeError::Exception { value, .. } => match value {
                Value::String(text) => write!(f, "{text}"),
                Value::Int(number) => write!(f, "{number}"),
                other => write!(f, "{other:?}"),
            },
            RuntimeError::ProcessExit(code) => write!(f, "process exit with code {code}"),
            RuntimeError::NotADelegate { got, pc } => {
                write!(f, "expected delegate at pc {pc}, got {got}")
            }
            RuntimeError::VerifyMismatch {
                program_chunks,
                verified_chunks,
            } => write!(
                f,
                "verified chunk count {verified_chunks} does not match program chunk count {program_chunks}"
            ),
            RuntimeError::HostFnsMismatch { expected, got } => write!(
                f,
                "host function count mismatch: program expects {expected}, registered {got}"
            ),
            RuntimeError::FfiLoadFailed { dll, message } => {
                write!(f, "failed to load dynamic library {dll}: {message}")
            }
            RuntimeError::FfiSymbolNotFound { dll, symbol } => {
                write!(f, "symbol {symbol} not found in dynamic library {dll}")
            }
            RuntimeError::FfiUnsupportedType(ty) => {
                write!(f, "unsupported FFI value type: {ty:?}")
            }
            RuntimeError::FfiCallFailed { message } => write!(f, "FFI call failed: {message}"),
            RuntimeError::ClrRuntimeNotFound => write!(f, ".NET runtime (hostfxr) not found"),
            RuntimeError::ClrInitFailed { message } => {
                write!(f, ".NET runtime initialization failed: {message}")
            }
            RuntimeError::ClrMethodNotFound {
                type_name,
                method_name,
                message,
            } => write!(f, "CLR method {type_name}.{method_name} not found: {message}"),
            RuntimeError::ClrCallFailed { message } => write!(f, "CLR call failed: {message}"),
            RuntimeError::ClrNotInitialized => write!(f, "CLR host not initialized"),
            RuntimeError::ClrUnsupportedType(ty) => {
                write!(f, "unsupported CLR type {ty:?}")
            }
            RuntimeError::ProgramNotLoaded => write!(f, "no program loaded"),
        }
    }
}

impl std::error::Error for RuntimeError {}
