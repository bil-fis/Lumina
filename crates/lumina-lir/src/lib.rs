//! LIR intermediate representation for the Lumina compiler.

mod op;
mod stack_effect;
mod verify;

pub use op::Op;
pub use stack_effect::stack_effect;
pub use verify::{verify, VerifiedChunk};

/// A complete LIR program.
#[derive(Clone, Debug)]
pub struct Program {
    /// Code chunks in stable order.
    pub chunks: Vec<Chunk>,
    /// Index of the entry chunk, when present.
    pub entry: Option<u32>,
}

/// One executable chunk of LIR instructions.
#[derive(Clone, Debug)]
pub struct Chunk {
    /// Stable chunk identifier.
    pub id: u32,
    /// Human-readable chunk name used in diagnostics.
    pub name: String,
    /// Instructions in execution order.
    pub ops: Vec<Op>,
    /// Constant pool referenced by instructions such as `PushString`.
    pub constants: Vec<Constant>,
    /// Local variable slots, excluding parameters.
    pub locals: Vec<LocalSlot>,
    /// Number of argument slots.
    pub arg_count: u16,
    /// Whether the chunk returns a value.
    pub return_kind: ReturnKind,
    /// Role of this chunk.
    pub kind: ChunkKind,
    /// Maximum operand stack depth; filled by the verifier.
    pub max_stack: u16,
}

/// One local variable slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalSlot {
    /// Source-level local name.
    pub name: String,
    /// LIR type tag.
    pub ty: ValueType,
}

/// Role of a LIR chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChunkKind {
    /// Ordinary instance or static method.
    Method,
    /// Constructor.
    Constructor,
    /// Destructor.
    Destructor,
    /// Static constructor.
    StaticCtor,
    /// Compiled lambda body.
    Lambda,
    /// Program entry point.
    Entry,
}

/// Whether a chunk returns a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReturnKind {
    /// No return value.
    Void,
    /// Returns one stack value.
    Value,
}

/// A constant stored in a chunk's constant pool.
#[derive(Clone, Debug)]
pub enum Constant {
    /// 32-bit integer.
    Int(i32),
    /// 64-bit integer.
    Long(i64),
    /// 32-bit float.
    Float(f32),
    /// 64-bit float.
    Double(f64),
    /// String value.
    String(String),
    /// Character value.
    Char(char),
    /// Boolean value.
    Bool(bool),
}

/// Coarse LIR type tag used by slots and verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ValueType {
    /// Boolean.
    Bool,
    /// 32-bit integer.
    Int,
    /// 64-bit integer.
    Long,
    /// 32-bit float.
    Float,
    /// 64-bit float.
    Double,
    /// Character.
    Char,
    /// String.
    String,
    /// Any reference type.
    Object,
    /// User-defined type id.
    Type(u32),
}
