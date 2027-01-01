//! LIR intermediate representation for the Lumina compiler.

use serde::{Deserialize, Serialize};

mod op;
mod serialize;
mod stack_effect;
mod verify;

pub use op::Op;
pub use serialize::{
    deserialize_program, serialize_program, SerializeError, CURRENT_FORMAT_VERSION, MAGIC,
};
pub use stack_effect::stack_effect;
pub use verify::{verify, VerifiedChunk};

/// A complete LIR program.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Program {
    /// Code chunks in stable order.
    pub chunks: Vec<Chunk>,
    /// Index of the entry chunk, when present.
    pub entry: Option<u32>,
    /// Runtime type metadata.
    pub types: Vec<LirTypeInfo>,
    /// Flattened field metadata.
    pub fields: Vec<LirField>,
    /// Flattened method metadata.
    pub methods: Vec<LirMethod>,
    /// Per-method execution state (tier, JIT pointer, call count), index-aligned with `methods`.
    pub method_handles: Vec<MethodHandle>,
    /// Metadata for host functions, indexed by `Op::CallHost`.
    pub host_functions: Vec<HostFnMeta>,
    /// Metadata for dynamically loaded `extern fn` declarations, indexed by `Op::CallExtern`.
    pub extern_functions: Vec<LirExternFn>,
    /// Metadata for .NET CLR methods, indexed by `Op::CallClr`.
    pub clr_methods: Vec<LirClrMethod>,
    /// CLR types instantiable with `Op::NewClrObject`, indexed by instruction operand.
    pub clr_object_types: Vec<LirClrType>,
    /// CLR instance properties, indexed by `Op::GetClrProperty` / `Op::SetClrProperty`.
    pub clr_properties: Vec<LirClrProperty>,
    /// Per-type static initialization chunk index (index = TypeId).
    /// `None` means the type has no static initializer.
    pub type_init_chunks: Vec<Option<u32>>,
}

/// Metadata for one .NET CLR method invoked via `Op::CallClr`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LirClrMethod {
    /// Fully qualified CLR type name, e.g. `System.Console`.
    pub type_name: String,
    /// CLR method name, e.g. `WriteLine`.
    pub method_name: String,
    /// Parameter value types in declaration order.
    pub param_tys: Vec<ValueType>,
    /// Return value type; `None` for void methods.
    pub return_ty: Option<ValueType>,
}

/// Metadata for one instantiable CLR type (`Op::NewClrObject`, CLR-10).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LirClrType {
    /// Fully qualified CLR type name, e.g. `System.Windows.Window`.
    pub type_name: String,
    /// Constructor parameter value types in declaration order.
    pub param_tys: Vec<ValueType>,
}

/// Metadata for one CLR instance property (CLR-10).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LirClrProperty {
    /// Fully qualified CLR type name, used for diagnostics.
    pub type_name: String,
    /// Property name, e.g. `Title`.
    pub property_name: String,
}

/// Metadata for one host function implemented by the embedding runtime.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HostFnMeta {
    /// Diagnostic name such as `Console.WriteLine`.
    pub name: String,
    /// Number of operand stack values consumed.
    pub arg_count: u16,
    /// Whether a return value is pushed onto the operand stack.
    pub returns_value: bool,
}

/// Metadata for one `extern fn` resolved through dynamic library loading.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LirExternFn {
    /// Dynamic library name from `@import("...")`.
    pub dll_name: String,
    /// Exported C symbol name.
    pub fn_name: String,
    /// LIR types of the parameters, in declaration order.
    pub param_tys: Vec<ValueType>,
    /// LIR return type, or `None` for `void`.
    pub return_ty: Option<ValueType>,
}

/// Runtime metadata for one LIR type.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LirTypeInfo {
    /// Fully qualified type name.
    pub name: String,
    /// Short type name without namespace qualification.
    pub short_name: String,
    /// Index of the parent type, when present.
    pub parent: Option<u32>,
    /// Fields declared directly by this type.
    pub local_fields: Vec<u32>,
    /// Total field count including inherited fields.
    pub total_field_count: u32,
    /// Virtual method slots; empty until vtable construction.
    pub vtable: Vec<u32>,
    /// Methods declared directly by this type.
    pub local_methods: Vec<u32>,
    /// Kind of type.
    pub kind: LirTypeKind,
    /// Built-in collection representation, when this is an injected container.
    pub builtin_kind: Option<BuiltinKind>,
}

/// Runtime representation of an injected built-in collection type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuiltinKind {
    /// Boxed value array (`List<T>`).
    List,
    /// Linear key-value vector (`Map<K, V>`).
    Map,
    /// Key-value vector with null values (`Set<T>`).
    Set,
    /// FIFO array-backed queue (`Queue<T>`).
    Queue,
    /// LIFO array-backed stack (`Stack<T>`).
    Stack,
}

/// Kind of a LIR type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LirTypeKind {
    /// Class type.
    Class,
    /// Struct type.
    Struct,
    /// Enum type.
    Enum,
    /// Interface type.
    Interface,
}

/// Flattened metadata for one field.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LirField {
    /// Field name.
    pub name: String,
    /// LIR value type.
    pub ty: ValueType,
    /// Index of the declaring type.
    pub declaring_type: u32,
    /// Whether this is a static field.
    pub is_static: bool,
    /// Slot inside an object instance; `u32::MAX` for static fields.
    pub local_slot: u32,
}

/// Flattened metadata for one method.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LirMethod {
    /// Diagnostic name such as `Rect.Area`.
    pub name: String,
    /// Index of the declaring type.
    pub declaring_type: u32,
    /// Index of the executable chunk.
    pub chunk_idx: u32,
    /// Whether the method is static.
    pub is_static: bool,
    /// Whether the method is a constructor.
    pub is_ctor: bool,
    /// Whether the method is a destructor.
    pub is_dtor: bool,
    /// Declared argument count, excluding `this`.
    pub arg_count: u16,
    /// Virtual method slot.
    pub slot: Option<u32>,
    /// Declared parameter types, excluding `this`.
    pub param_tys: Vec<ValueType>,
    /// Declared return type.
    pub return_ty: Option<ValueType>,
    /// Index into `Program.host_functions` when this method is host-implemented.
    pub host_fn_idx: Option<u32>,
}

/// Execution state for one method (tiered compilation, JIT-2).
///
/// Index-aligned with `Program::methods`. `jit_fn_ptr` is stored as `usize`
/// (0 = none) so `Program` stays `Send + Sync` while being shared across
/// threads through `Arc<Program>`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MethodHandle {
    /// Index of the interpreted chunk backing this method.
    pub chunk_idx: u32,
    /// JIT entry point as a raw address; `0` until tier-up compiles it.
    pub jit_fn_ptr: usize,
    /// Execution tier: 0 = interpreter, 1 = baseline JIT, 2 = optimizing JIT.
    pub tier: u8,
    /// Invocation counter feeding future tier-up decisions.
    pub call_count: u64,
}

impl MethodHandle {
    /// Returns the JIT entry point, if one has been compiled.
    pub fn jit_fn(&self) -> Option<*const u8> {
        if self.jit_fn_ptr == 0 {
            None
        } else {
            Some(self.jit_fn_ptr as *const u8)
        }
    }
}

/// One executable chunk of LIR instructions.
#[derive(Clone, Debug, Serialize, Deserialize)]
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
    /// Whether this chunk is a static method.
    pub is_static: bool,
    /// Exception handlers active for instruction ranges in this chunk.
    pub exception_table: Vec<ExceptionEntry>,
    /// GC coordination points (JIT-3), sorted by `pc`.
    pub safepoints: Vec<Safepoint>,
    /// Live-slot maps for each safepoint (JIT-4), index-aligned with `safepoints`.
    pub stack_maps: Vec<StackMap>,
}

/// Live local slots at one safepoint, used by a future JIT to let the GC scan
/// native stack frames (JIT-4).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct StackMap {
    /// Instruction index of the corresponding safepoint.
    pub pc: u32,
    /// Local slots live at the safepoint.
    pub live_slots: Vec<LiveSlot>,
}

/// One live local slot in a [`StackMap`] (JIT-4).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveSlot {
    /// Local slot index.
    pub slot: u16,
    /// Whether the slot holds a GC reference.
    pub is_ref: bool,
}

/// A GC coordination point inside a chunk (JIT-3).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Safepoint {
    /// Instruction index of the safepoint.
    pub pc: u32,
    /// What happens at this safepoint.
    pub kind: SafepointKind,
}

/// Kind of safepoint (JIT-3).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum SafepointKind {
    /// A call (`Call` / `CallVirtual` / `CallHost` / `CallDelegate` /
    /// `CallExtern` / `CallClr`).
    Call,
    /// An allocation (`NewObj` / `NewArray` / `NewArraySized` / `ArrayLit`).
    Allocation,
    /// A loop back edge (backward jump).
    LoopBackEdge,
}

/// One catch handler entry in a chunk's exception table.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExceptionEntry {
    /// First protected instruction, inclusive.
    pub try_start: u32,
    /// First instruction after the protected range, exclusive.
    pub try_end: u32,
    /// Handler entry point.
    pub handler: u32,
    /// Type matched by this handler.
    pub catch_type: CatchType,
}

/// Type matched by a catch handler.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CatchType {
    /// Matches any thrown value.
    Any,
    /// Matches instances of a class type.
    Class(u32),
    /// Matches string exceptions.
    String,
}

/// One local variable slot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalSlot {
    /// Source-level local name.
    pub name: String,
    /// LIR type tag.
    pub ty: ValueType,
}

/// Role of a LIR chunk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReturnKind {
    /// No return value.
    Void,
    /// Returns one stack value.
    Value,
}

/// A constant stored in a chunk's constant pool.
#[derive(Clone, Debug, Serialize, Deserialize)]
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
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
