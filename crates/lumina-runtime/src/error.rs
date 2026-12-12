use std::fmt;

/// Error produced while executing a LIR chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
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
        }
    }
}

impl std::error::Error for RuntimeError {}
