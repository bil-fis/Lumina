use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::thread::JoinHandle;

use lumina_lir::{CatchType, Constant, Op, Program, ReturnKind, ValueType, VerifiedChunk};

use crate::clr::ClrRuntime;
use crate::engine::ExecutionEngine;
use crate::error::{RuntimeError, TraceEntry};
use crate::ffi::FfiRuntime;
use crate::gc::Heap;
use crate::value::{DelegateInstance, ObjectInstance, Value};

/// A native function implemented by the embedding runtime.
pub type HostFn = fn(&[Value], &mut Interpreter) -> Result<Value, RuntimeError>;

/// Executes verified LIR chunks.
pub struct Interpreter {
    statics: Vec<Option<Value>>,
    host_fns: Vec<HostFn>,
    program_args: Vec<String>,
    /// Program currently loaded into the engine (interpreter or JIT).
    pub(crate) program: Option<Arc<Program>>,
    /// Verified chunk metadata for the loaded program.
    pub(crate) verified: Option<Arc<Vec<VerifiedChunk>>>,
    /// Call counters per flat method index, feeding future tier-up decisions
    /// (JIT-2). `Program::method_handles` mirrors these counts when serialized.
    call_counters: Vec<u64>,
    /// Join handles for threads started by `Thread.Start`, keyed by thread id.
    thread_handles: HashMap<u64, JoinHandle<()>>,
    /// Extra GC roots live during a host function call (operand stack, locals,
    /// statics and the host's own arguments).
    active_roots: Vec<Value>,
    /// Method names of active chunks, outermost first.
    call_stack: Vec<String>,
    /// Types whose static initializer has already run.
    initialized_types: HashSet<u32>,
    /// Dynamic library loader and C ABI marshaller for `extern fn` calls.
    ffi: FfiRuntime,
    /// GC heap owning object, array and map allocations.
    heap: Heap,
    /// .NET CLR host, initialized on demand for `Op::CallClr`.
    clr: Option<ClrRuntime>,
}

/// Ensures a type's static initializer has run, at most once per type.
/// The type is marked initialized *before* running its chunk to avoid
/// infinite recursion when two types' initializers reference each other.
fn ensure_type_initialized(
    interp: &mut Interpreter,
    program: &Program,
    verified: &[VerifiedChunk],
    type_idx: u32,
) -> Result<(), RuntimeError> {
    if interp.initialized_types.contains(&type_idx) {
        return Ok(());
    }
    interp.initialized_types.insert(type_idx);
    if let Some(init_chunk) = program
        .type_init_chunks
        .get(type_idx as usize)
        .copied()
        .flatten()
    {
        interp.run_chunk(program, verified, init_chunk, Vec::new())?;
    }
    Ok(())
}

impl Interpreter {
    /// Creates a new interpreter.
    pub fn new() -> Self {
        Self {
            statics: Vec::new(),
            host_fns: Vec::new(),
            program_args: Vec::new(),
            program: None,
            verified: None,
            call_counters: Vec::new(),
            thread_handles: HashMap::new(),
            active_roots: Vec::new(),
            call_stack: Vec::new(),
            initialized_types: HashSet::new(),
            ffi: FfiRuntime::new(),
            heap: Heap::new(),
            clr: None,
        }
    }

    /// Installs a pre-initialized .NET CLR host for `Op::CallClr`.
    pub fn set_clr(&mut self, clr: ClrRuntime) {
        self.clr = Some(clr);
    }

    /// Returns the installed .NET CLR host, if any.
    pub fn clr(&self) -> Option<&ClrRuntime> {
        self.clr.as_ref()
    }

    /// Creates an interpreter with a custom GC collection threshold in bytes.
    pub fn with_gc_threshold(threshold: usize) -> Self {
        let mut interp = Self::new();
        interp.heap = Heap::with_threshold(threshold);
        interp
    }

    /// Allocates a GC-managed object instance.
    pub fn alloc_object(&mut self, type_idx: u32, fields: Vec<Value>) -> Value {
        Value::Object(self.heap.alloc(ObjectInstance {
            type_idx,
            fields: std::cell::RefCell::new(fields),
        }))
    }

    /// Allocates a GC-managed array with the given elements.
    pub fn alloc_array(&mut self, elements: Vec<Value>) -> Value {
        Value::Array(self.heap.alloc(std::cell::RefCell::new(elements)))
    }

    /// Allocates a GC-managed map with the given key-value entries.
    pub fn alloc_map(&mut self, entries: Vec<(Value, Value)>) -> Value {
        Value::Map(self.heap.alloc(std::cell::RefCell::new(entries)))
    }

    /// Returns the GC heap owned by this interpreter.
    pub fn heap(&self) -> &Heap {
        &self.heap
    }

    /// Returns a mutable reference to the GC heap, for host functions that
    /// allocate runtime values.
    pub fn heap_mut(&mut self) -> &mut Heap {
        &mut self.heap
    }

    /// Runs a mark-sweep collection with `roots` as the explicit root set.
    ///
    /// Live host-call roots and static fields are always included, so calling
    /// this from a host function (e.g. `GC.Collect`) cannot free values still
    /// reachable by the caller.
    pub fn collect_garbage(&mut self, roots: &[Value]) {
        let mut all_roots =
            Vec::with_capacity(roots.len() + self.active_roots.len() + self.statics.len());
        all_roots.extend_from_slice(roots);
        all_roots.extend_from_slice(&self.active_roots);
        all_roots.extend(self.statics.iter().flatten().cloned());
        self.heap.collect(&all_roots);
    }

    /// Triggers a collection when the heap exceeds its threshold.
    fn maybe_collect(&mut self, stack: &[Value], locals: &[Value], args: &[Value]) {
        if !self.heap.should_collect() {
            return;
        }
        let mut roots =
            Vec::with_capacity(stack.len() + locals.len() + args.len() + self.statics.len());
        roots.extend_from_slice(stack);
        roots.extend_from_slice(locals);
        roots.extend_from_slice(args);
        roots.extend(self.statics.iter().flatten().cloned());
        if self.heap.incremental_active() {
            self.heap.collect_incremental(&roots, 256);
        } else {
            self.heap.collect(&roots);
        }
    }

    /// Registers one host function. Call before `execute_program`.
    pub fn register_host_fn(&mut self, f: HostFn) {
        self.host_fns.push(f);
    }

    /// Registers host functions in `host_fn_idx` order. Call before `execute_program`.
    pub fn register_host_fns(&mut self, fns: Vec<HostFn>) {
        self.host_fns = fns;
    }

    /// Sets the program arguments exposed to host functions (e.g. `Environment.Args`).
    /// Call before `execute_program`.
    pub fn set_program_args(&mut self, args: Vec<String>) {
        self.program_args = args;
    }

    /// Returns the program arguments set by `set_program_args`.
    pub fn program_args(&self) -> &[String] {
        &self.program_args
    }

    /// Returns the current program, when executing via `execute_program`.
    pub fn program(&self) -> Option<&Program> {
        self.program.as_deref()
    }

    /// Returns a shared handle to the current program, for spawning threads.
    pub fn program_arc(&self) -> Option<Arc<Program>> {
        self.program.clone()
    }

    /// Returns a shared handle to the verified chunks, for spawning threads.
    pub fn verified_arc(&self) -> Option<Arc<Vec<VerifiedChunk>>> {
        self.verified.clone()
    }

    /// Registers a spawned thread's join handle under `tid`.
    pub fn insert_thread_handle(&mut self, tid: u64, handle: JoinHandle<()>) {
        self.thread_handles.insert(tid, handle);
    }

    /// Removes the join handle registered under `tid`, if any.
    pub fn take_thread_handle(&mut self, tid: u64) -> Option<JoinHandle<()>> {
        self.thread_handles.remove(&tid)
    }

    /// Returns the current method-level call stack as trace entries.
    pub fn call_stack_trace(&self) -> Vec<TraceEntry> {
        self.call_stack
            .iter()
            .map(|name| TraceEntry {
                method_name: name.clone(),
            })
            .collect()
    }

    /// Writes text to standard output from a host function.
    pub fn write_stdout(&mut self, text: &str) {
        use std::io::Write;
        let stdout = std::io::stdout();
        let mut handle = stdout.lock();
        let _ = handle.write_all(text.as_bytes());
        let _ = handle.flush();
    }

    /// Executes `chunk` with `args` and returns its result value.
    pub fn execute(
        &mut self,
        chunk: &VerifiedChunk,
        mut args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let mut stack: Vec<Value> = Vec::with_capacity(chunk.max_stack as usize);
        let mut locals: Vec<Value> = vec![Value::Null; chunk.locals.len()];
        let mut pc: usize = 0;
        let capacity = chunk.max_stack as usize;

        loop {
            let op = chunk
                .ops
                .get(pc)
                .ok_or(RuntimeError::InvalidPc(pc))?
                .clone();
            match op {
                Op::CallClr(index) => call_clr_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    index,
                    &mut stack,
                )?,
                Op::NewClrObject(index) => clr_instance_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    &op,
                    index,
                    &mut stack,
                )?,
                Op::CallClrInstance(index) => clr_instance_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    &op,
                    index,
                    &mut stack,
                )?,
                Op::GetClrProperty(index) => clr_instance_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    &op,
                    index,
                    &mut stack,
                )?,
                Op::SetClrProperty(index) => clr_instance_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    &op,
                    index,
                    &mut stack,
                )?,
                Op::PushInt(value) => push(&mut stack, Value::Int(value), capacity)?,
                Op::PushLong(value) => push(&mut stack, Value::Long(value), capacity)?,
                Op::PushFloat(value) => push(&mut stack, Value::Float(value), capacity)?,
                Op::PushDouble(value) => push(&mut stack, Value::Double(value), capacity)?,
                Op::PushString(index) => {
                    let constant = chunk
                        .constants
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidConstant(index))?;
                    let Constant::String(text) = constant else {
                        return Err(RuntimeError::InvalidConstant(index));
                    };
                    push(
                        &mut stack,
                        Value::String(Rc::<str>::from(text.as_str())),
                        capacity,
                    )?;
                }
                Op::PushChar(value) => push(&mut stack, Value::Char(value), capacity)?,
                Op::PushBool(value) => push(&mut stack, Value::Bool(value), capacity)?,
                Op::PushNull => push(&mut stack, Value::Null, capacity)?,
                Op::LoadLocal(index) => {
                    let value = locals
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidLocal(index))?
                        .clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::StoreLocal(index) => {
                    let value = pop(&mut stack)?;
                    let slot = locals
                        .get_mut(index as usize)
                        .ok_or(RuntimeError::InvalidLocal(index))?;
                    *slot = value;
                }
                Op::LoadArg(index) => {
                    let value = args
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidArg(index))?
                        .clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::StoreArg(index) => {
                    let value = pop(&mut stack)?;
                    let slot = args
                        .get_mut(index as usize)
                        .ok_or(RuntimeError::InvalidArg(index))?;
                    *slot = value;
                }
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = numeric_binary(a, b, &op, pc)?;
                    push(&mut stack, result, capacity)?;
                }
                Op::Neg => {
                    let value = pop(&mut stack)?;
                    let result = match value {
                        Value::Int(number) => Value::Int(-number),
                        Value::Long(number) => Value::Long(-number),
                        Value::Float(number) => Value::Float(-number),
                        Value::Double(number) => Value::Double(-number),
                        _ => return Err(type_mismatch("number", &value, pc)),
                    };
                    push(&mut stack, result, capacity)?;
                }
                Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = compare(&a, &b, &op, pc)?;
                    push(&mut stack, Value::Bool(result), capacity)?;
                }
                Op::And | Op::Or => {
                    let b = expect_bool(pop(&mut stack)?, pc)?;
                    let a = expect_bool(pop(&mut stack)?, pc)?;
                    let result = match op {
                        Op::And => a && b,
                        Op::Or => a || b,
                        _ => unreachable!(),
                    };
                    push(&mut stack, Value::Bool(result), capacity)?;
                }
                Op::Not => {
                    let value = expect_bool(pop(&mut stack)?, pc)?;
                    push(&mut stack, Value::Bool(!value), capacity)?;
                }
                Op::BitAnd | Op::BitOr | Op::BitXor => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = bitwise_binary(a, b, &op, pc)?;
                    push(&mut stack, result, capacity)?;
                }
                Op::Shl | Op::Shr => {
                    let amount = pop(&mut stack)?;
                    let value = pop(&mut stack)?;
                    let result = shift(value, amount, &op, pc)?;
                    push(&mut stack, result, capacity)?;
                }
                Op::BitNot => {
                    let value = pop(&mut stack)?;
                    let result = match value {
                        Value::Int(number) => Value::Int(!number),
                        Value::Long(number) => Value::Long(!number),
                        Value::Bool(value) => Value::Bool(!value),
                        _ => return Err(type_mismatch("integer or bool", &value, pc)),
                    };
                    push(&mut stack, result, capacity)?;
                }
                Op::Jump(target) => {
                    pc = target as usize;
                    continue;
                }
                Op::JumpIfTrue(target) => {
                    let value = expect_bool(pop(&mut stack)?, pc)?;
                    if value {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::JumpIfFalse(target) => {
                    let value = expect_bool(pop(&mut stack)?, pc)?;
                    if !value {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::JumpIfNull(target) => {
                    let value = pop(&mut stack)?;
                    if value.is_null() {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::Switch(targets) => {
                    let value = pop(&mut stack)?;
                    if let Value::Int(index) = value {
                        if index >= 0 && (index as usize) < targets.len() {
                            pc = targets[index as usize] as usize;
                            continue;
                        }
                    }
                }
                Op::Pop => {
                    pop(&mut stack)?;
                }
                Op::Dup => {
                    let value = stack.last().ok_or(RuntimeError::StackUnderflow)?.clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::Swap => {
                    let a = pop(&mut stack)?;
                    let b = pop(&mut stack)?;
                    push(&mut stack, a, capacity)?;
                    push(&mut stack, b, capacity)?;
                }
                Op::RetVoid => return Ok(Value::Null),
                Op::RetValue => return pop(&mut stack),
                Op::Nop => {}
                Op::NewObj(_)
                | Op::LoadField(_)
                | Op::StoreField(_)
                | Op::LoadStaticField(_)
                | Op::StoreStaticField(_)
                | Op::Call(_)
                | Op::CallVirtual(_)
                | Op::ToString
                | Op::Convert { .. }
                | Op::CastClass(_)
                | Op::IsInstance(_)
                | Op::AsInstance(_)
                | Op::AssertMsg
                | Op::NewDelegate(_)
                | Op::CallDelegate(_)
                | Op::Throw
                | Op::NewArray
                | Op::ArrayLit(_)
                | Op::LoadElem
                | Op::StoreElem
                | Op::ArrayLength
                | Op::NewArraySized
                | Op::CallHost(_)
                | Op::CallExtern(_)
                | Op::MapGet
                | Op::MapSet
                | Op::MapContains
                | Op::MapRemove
                | Op::MapLength
                | Op::LoadType(_)
                | Op::IsPrimitive(_) => {
                    return Err(RuntimeError::Unimplemented(op.name(), pc));
                }
            }
            pc += 1;
        }
    }

    /// Executes a chunk from a complete verified program.
    pub fn execute_program(
        &mut self,
        program: &Program,
        verified: &[VerifiedChunk],
        entry_chunk_idx: u32,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        if self.host_fns.len() != program.host_functions.len() {
            return Err(RuntimeError::HostFnsMismatch {
                expected: program.host_functions.len(),
                got: self.host_fns.len(),
            });
        }
        if verified.len() != program.chunks.len() {
            return Err(RuntimeError::VerifyMismatch {
                program_chunks: program.chunks.len(),
                verified_chunks: verified.len(),
            });
        }
        if self.statics.len() < program.fields.len() {
            self.statics.resize(program.fields.len(), None);
        }
        self.load_program(program, verified)?;
        if !program.clr_methods.is_empty() && self.clr.is_none() {
            let config = std::env::var("LUMINA_RUNTIME_CONFIG")
                .ok()
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::current_exe()
                        .ok()
                        .and_then(|exe| exe.parent().map(|dir| dir.join("runtime_config.json")))
                });
            if let Some(config) = config.filter(|path| path.exists()) {
                self.clr = Some(ClrRuntime::new(&config.to_string_lossy())?);
            }
        }
        match self.execute_chunk(entry_chunk_idx, args) {
            Err(RuntimeError::ProcessExit(code)) => Ok(Value::Int(code)),
            other => other,
        }
    }

    /// Loads a program and its verification metadata into the engine so
    /// [`ExecutionEngine::execute_chunk`](crate::engine::ExecutionEngine) can
    /// run any of its chunks.
    pub fn load_program(
        &mut self,
        program: &Program,
        verified: &[VerifiedChunk],
    ) -> Result<(), RuntimeError> {
        if self.host_fns.len() != program.host_functions.len() {
            return Err(RuntimeError::HostFnsMismatch {
                expected: program.host_functions.len(),
                got: self.host_fns.len(),
            });
        }
        if verified.len() != program.chunks.len() {
            return Err(RuntimeError::VerifyMismatch {
                program_chunks: program.chunks.len(),
                verified_chunks: verified.len(),
            });
        }
        if self.statics.len() < program.fields.len() {
            self.statics.resize(program.fields.len(), None);
        }
        if self.call_counters.len() < program.methods.len() {
            self.call_counters.resize(program.methods.len(), 0);
        }
        self.program = Some(Arc::new(program.clone()));
        self.verified = Some(Arc::new(verified.to_vec()));
        Ok(())
    }

    /// Records one invocation of the method at `method_idx` (JIT-2).
    ///
    /// Counts live in the engine rather than `Program::method_handles` because
    /// `Program` is shared immutably across threads through `Arc`.
    fn record_call(&mut self, method_idx: u32) {
        let index = method_idx as usize;
        if index >= self.call_counters.len() {
            self.call_counters.resize(index + 1, 0);
        }
        self.call_counters[index] += 1;
        if self.call_counters[index] == TIER_UP_THRESHOLD {
            self.tier_up(method_idx);
        }
    }

    /// Returns the recorded invocation count of the method at `method_idx`.
    pub fn call_count(&self, method_idx: u32) -> u64 {
        self.call_counters
            .get(method_idx as usize)
            .copied()
            .unwrap_or(0)
    }

    /// Promotes the method at `method_idx` to a faster tier.
    ///
    /// Reserved for the JIT backend: tier-up will compile the backing chunk,
    /// store the entry point in `Program::method_handles[method_idx]` and set
    /// `tier`. The interpreter keeps executing chunks until then.
    pub fn tier_up(&mut self, _method_idx: u32) {
        // v0.1 intentionally empty; see docs/jit-abi.md for the planned flow.
    }

    /// Runs a chunk, maintaining the method-level call stack for exception traces.
    pub(crate) fn run_chunk(
        &mut self,
        program: &Program,
        verified: &[VerifiedChunk],
        chunk_idx: u32,
        args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let name = verified
            .get(chunk_idx as usize)
            .map(|chunk| chunk.name.clone())
            .unwrap_or_default();
        self.call_stack.push(name);
        let result = self.run_chunk_inner(program, verified, chunk_idx, args);
        self.call_stack.pop();
        result
    }

    fn run_chunk_inner(
        &mut self,
        program: &Program,
        verified: &[VerifiedChunk],
        chunk_idx: u32,
        mut args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let chunk = verified
            .get(chunk_idx as usize)
            .ok_or(RuntimeError::InvalidPc(chunk_idx as usize))?;
        let arg_offset = if chunk.is_static { 0 } else { 1 };
        if args.len() < arg_offset + chunk.arg_count as usize {
            return Err(RuntimeError::InvalidArg(chunk.arg_count));
        }
        let mut stack: Vec<Value> = Vec::with_capacity(chunk.max_stack as usize);
        let mut locals: Vec<Value> = vec![Value::Null; chunk.locals.len()];
        let mut pc: usize = 0;
        let capacity = chunk.max_stack as usize;

        loop {
            let op = chunk
                .ops
                .get(pc)
                .ok_or(RuntimeError::InvalidPc(pc))?
                .clone();
            match op {
                Op::CallClr(index) => call_clr_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    index,
                    &mut stack,
                )?,
                Op::NewClrObject(index) => clr_instance_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    &op,
                    index,
                    &mut stack,
                )?,
                Op::CallClrInstance(index) => clr_instance_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    &op,
                    index,
                    &mut stack,
                )?,
                Op::GetClrProperty(index) => clr_instance_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    &op,
                    index,
                    &mut stack,
                )?,
                Op::SetClrProperty(index) => clr_instance_op(
                    self.clr.as_ref(),
                    self.program.as_deref(),
                    &op,
                    index,
                    &mut stack,
                )?,
                Op::PushInt(value) => push(&mut stack, Value::Int(value), capacity)?,
                Op::PushLong(value) => push(&mut stack, Value::Long(value), capacity)?,
                Op::PushFloat(value) => push(&mut stack, Value::Float(value), capacity)?,
                Op::PushDouble(value) => push(&mut stack, Value::Double(value), capacity)?,
                Op::PushString(index) => {
                    let constant = chunk
                        .constants
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidConstant(index))?;
                    let Constant::String(text) = constant else {
                        return Err(RuntimeError::InvalidConstant(index));
                    };
                    push(
                        &mut stack,
                        Value::String(Rc::<str>::from(text.as_str())),
                        capacity,
                    )?;
                }
                Op::PushChar(value) => push(&mut stack, Value::Char(value), capacity)?,
                Op::PushBool(value) => push(&mut stack, Value::Bool(value), capacity)?,
                Op::PushNull => push(&mut stack, Value::Null, capacity)?,
                Op::LoadLocal(index) => {
                    let value = locals
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidLocal(index))?
                        .clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::StoreLocal(index) => {
                    let value = pop(&mut stack)?;
                    let slot = locals
                        .get_mut(index as usize)
                        .ok_or(RuntimeError::InvalidLocal(index))?;
                    *slot = value;
                }
                Op::LoadArg(index) => {
                    let value = args
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidArg(index))?
                        .clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::StoreArg(index) => {
                    let value = pop(&mut stack)?;
                    let slot = args
                        .get_mut(index as usize)
                        .ok_or(RuntimeError::InvalidArg(index))?;
                    *slot = value;
                }
                Op::NewObj(type_idx) => {
                    ensure_type_initialized(self, program, verified, type_idx)?;
                    let type_info = program
                        .types
                        .get(type_idx as usize)
                        .ok_or(RuntimeError::InvalidTypeIdx(type_idx))?;
                    if let Some(kind) = &type_info.builtin_kind {
                        let value = match kind {
                            lumina_lir::BuiltinKind::List
                            | lumina_lir::BuiltinKind::Queue
                            | lumina_lir::BuiltinKind::Stack => self.alloc_array(Vec::new()),
                            lumina_lir::BuiltinKind::Map | lumina_lir::BuiltinKind::Set => {
                                self.alloc_map(Vec::new())
                            }
                        };
                        push(&mut stack, value, capacity)?;
                    } else {
                        let fields = vec![Value::Null; type_info.total_field_count as usize];
                        let value = self.alloc_object(type_idx, fields);
                        push(&mut stack, value, capacity)?;
                    }
                    self.maybe_collect(&stack, &locals, &args);
                }
                Op::LoadField(field_idx) => {
                    let value = pop(&mut stack)?;
                    let got = value.type_name();
                    let object = value
                        .as_object()
                        .map_err(|_| RuntimeError::NotAnObject { got, pc })?;
                    let value = object
                        .fields
                        .borrow()
                        .get(field_idx as usize)
                        .ok_or(RuntimeError::InvalidFieldIdx(field_idx))?
                        .clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::StoreField(field_idx) => {
                    let value = pop(&mut stack)?;
                    let target = pop(&mut stack)?;
                    let got = target.type_name();
                    let object = target
                        .as_object()
                        .map_err(|_| RuntimeError::NotAnObject { got, pc })?;
                    let mut fields = object.fields.borrow_mut();
                    let slot = fields
                        .get_mut(field_idx as usize)
                        .ok_or(RuntimeError::InvalidFieldIdx(field_idx))?;
                    *slot = value;
                    drop(fields);
                    self.heap.write_barrier(object);
                }
                Op::LoadStaticField(field_idx) => {
                    let field = program
                        .fields
                        .get(field_idx as usize)
                        .ok_or(RuntimeError::InvalidFieldIdx(field_idx))?;
                    if !field.is_static {
                        return Err(RuntimeError::InvalidFieldIdx(field_idx));
                    }
                    ensure_type_initialized(self, program, verified, field.declaring_type)?;
                    let value = self
                        .statics
                        .get(field_idx as usize)
                        .and_then(Clone::clone)
                        .unwrap_or(Value::Null);
                    push(&mut stack, value, capacity)?;
                }
                Op::StoreStaticField(field_idx) => {
                    let value = pop(&mut stack)?;
                    let field = program
                        .fields
                        .get(field_idx as usize)
                        .ok_or(RuntimeError::InvalidFieldIdx(field_idx))?;
                    if !field.is_static {
                        return Err(RuntimeError::InvalidFieldIdx(field_idx));
                    }
                    ensure_type_initialized(self, program, verified, field.declaring_type)?;
                    if self.statics.len() <= field_idx as usize {
                        self.statics.resize(field_idx as usize + 1, None);
                    }
                    self.statics[field_idx as usize] = Some(value);
                }
                Op::Call(method_idx) => {
                    self.record_call(method_idx);
                    let method = program
                        .methods
                        .get(method_idx as usize)
                        .ok_or(RuntimeError::InvalidMethodIdx(method_idx))?;
                    if method.is_static {
                        ensure_type_initialized(self, program, verified, method.declaring_type)?;
                    }
                    let pop_count = method.arg_count as usize + usize::from(!method.is_static);
                    if stack.len() < pop_count {
                        return Err(RuntimeError::StackUnderflow);
                    }
                    let mut call_args = vec![Value::Null; pop_count];
                    for index in (0..pop_count).rev() {
                        call_args[index] = pop(&mut stack)?;
                    }
                    match self.invoke_chunk(
                        program,
                        verified,
                        method.chunk_idx,
                        call_args,
                        chunk,
                        pc,
                        &mut stack,
                    )? {
                        CallOutcome::Return(value) => {
                            if let Some(value) = value {
                                push(&mut stack, value, capacity)?;
                            }
                        }
                        CallOutcome::Handled(handler) => {
                            pc = handler;
                            continue;
                        }
                    }
                }
                Op::CallVirtual(declaring_idx) => {
                    let declaring = program
                        .methods
                        .get(declaring_idx as usize)
                        .ok_or(RuntimeError::InvalidMethodIdx(declaring_idx))?;
                    let slot = declaring
                        .slot
                        .ok_or(RuntimeError::CallVirtualUnimplemented(pc))?;
                    let pop_count =
                        declaring.arg_count as usize + usize::from(!declaring.is_static);
                    if stack.len() < pop_count {
                        return Err(RuntimeError::StackUnderflow);
                    }
                    let mut call_args = vec![Value::Null; pop_count];
                    for index in (0..pop_count).rev() {
                        call_args[index] = pop(&mut stack)?;
                    }
                    let this = call_args.first().ok_or(RuntimeError::StackUnderflow)?;
                    let object = this
                        .as_object()
                        .map_err(|_| RuntimeError::NotAnObject {
                            got: this.type_name(),
                            pc,
                        })?
                        .clone();
                    let type_info = program
                        .types
                        .get(object.type_idx as usize)
                        .ok_or(RuntimeError::InvalidTypeIdx(object.type_idx))?;
                    let actual_idx = *type_info
                        .vtable
                        .get(slot as usize)
                        .ok_or(RuntimeError::CallVirtualUnimplemented(pc))?;
                    if actual_idx == u32::MAX {
                        return Err(RuntimeError::CallVirtualUnimplemented(pc));
                    }
                    self.record_call(actual_idx);
                    let actual = program
                        .methods
                        .get(actual_idx as usize)
                        .ok_or(RuntimeError::InvalidMethodIdx(actual_idx))?;
                    match self.invoke_chunk(
                        program,
                        verified,
                        actual.chunk_idx,
                        call_args,
                        chunk,
                        pc,
                        &mut stack,
                    )? {
                        CallOutcome::Return(value) => {
                            if let Some(value) = value {
                                push(&mut stack, value, capacity)?;
                            }
                        }
                        CallOutcome::Handled(handler) => {
                            pc = handler;
                            continue;
                        }
                    }
                }
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = match numeric_binary(a, b, &op, pc) {
                        Ok(value) => value,
                        Err(RuntimeError::DivisionByZero) => {
                            let exception = divide_by_zero_value(program, &mut self.heap);
                            if let Some(handler) = find_handler(chunk, pc, &exception, program) {
                                stack.clear();
                                stack.push(exception);
                                pc = handler;
                                continue;
                            }
                            return Err(RuntimeError::Exception {
                                value: exception,
                                trace: self.call_stack_trace(),
                            });
                        }
                        Err(error) => return Err(error),
                    };
                    push(&mut stack, result, capacity)?;
                }
                Op::Neg => {
                    let value = pop(&mut stack)?;
                    let result = match value {
                        Value::Int(number) => Value::Int(-number),
                        Value::Long(number) => Value::Long(-number),
                        Value::Float(number) => Value::Float(-number),
                        Value::Double(number) => Value::Double(-number),
                        _ => return Err(type_mismatch("number", &value, pc)),
                    };
                    push(&mut stack, result, capacity)?;
                }
                Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = compare(&a, &b, &op, pc)?;
                    push(&mut stack, Value::Bool(result), capacity)?;
                }
                Op::And | Op::Or => {
                    let b = expect_bool(pop(&mut stack)?, pc)?;
                    let a = expect_bool(pop(&mut stack)?, pc)?;
                    let result = match &op {
                        Op::And => a && b,
                        Op::Or => a || b,
                        _ => false,
                    };
                    push(&mut stack, Value::Bool(result), capacity)?;
                }
                Op::Not => {
                    let value = expect_bool(pop(&mut stack)?, pc)?;
                    push(&mut stack, Value::Bool(!value), capacity)?;
                }
                Op::BitAnd | Op::BitOr | Op::BitXor => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = bitwise_binary(a, b, &op, pc)?;
                    push(&mut stack, result, capacity)?;
                }
                Op::Shl | Op::Shr => {
                    let amount = pop(&mut stack)?;
                    let value = pop(&mut stack)?;
                    let result = shift(value, amount, &op, pc)?;
                    push(&mut stack, result, capacity)?;
                }
                Op::BitNot => {
                    let value = pop(&mut stack)?;
                    let result = match value {
                        Value::Int(number) => Value::Int(!number),
                        Value::Long(number) => Value::Long(!number),
                        Value::Bool(value) => Value::Bool(!value),
                        _ => return Err(type_mismatch("integer or bool", &value, pc)),
                    };
                    push(&mut stack, result, capacity)?;
                }
                Op::Jump(target) => {
                    pc = target as usize;
                    continue;
                }
                Op::JumpIfTrue(target) => {
                    if expect_bool(pop(&mut stack)?, pc)? {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::JumpIfFalse(target) => {
                    if !expect_bool(pop(&mut stack)?, pc)? {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::JumpIfNull(target) => {
                    if pop(&mut stack)?.is_null() {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::Switch(targets) => {
                    let value = pop(&mut stack)?;
                    if let Value::Int(index) = value {
                        if index >= 0 && (index as usize) < targets.len() {
                            pc = targets[index as usize] as usize;
                            continue;
                        }
                    }
                }
                Op::Pop => {
                    pop(&mut stack)?;
                }
                Op::Dup => {
                    let value = stack.last().ok_or(RuntimeError::StackUnderflow)?.clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::Swap => {
                    let a = pop(&mut stack)?;
                    let b = pop(&mut stack)?;
                    push(&mut stack, a, capacity)?;
                    push(&mut stack, b, capacity)?;
                }
                Op::ToString => {
                    let value = pop(&mut stack)?;
                    let text = runtime_to_string(&value, program)?;
                    push(
                        &mut stack,
                        Value::String(Rc::<str>::from(text.as_str())),
                        capacity,
                    )?;
                }
                Op::Convert { from, to } => {
                    let value = pop(&mut stack)?;
                    // Unboxing from the erased `Object` type validates the runtime
                    // variant and otherwise passes the tagged value through.
                    if from == ValueType::Object {
                        let ok = matches!(
                            (to, &value),
                            (ValueType::String, Value::String(_))
                                | (ValueType::Int, Value::Int(_))
                                | (ValueType::Long, Value::Long(_))
                                | (ValueType::Float, Value::Float(_))
                                | (ValueType::Double, Value::Double(_))
                                | (ValueType::Bool, Value::Bool(_))
                                | (ValueType::Char, Value::Char(_))
                        );
                        if !ok {
                            return Err(RuntimeError::TypeMismatch {
                                expected: "unbox",
                                got: value.type_name(),
                                pc,
                            });
                        }
                        push(&mut stack, value, capacity)?;
                    } else {
                        push(&mut stack, convert_value(value, &from, &to, pc)?, capacity)?;
                    }
                }
                Op::CastClass(type_idx) => {
                    let value = pop(&mut stack)?;
                    match &value {
                        Value::Object(object)
                            if is_instance_of(object.type_idx, type_idx, program) =>
                        {
                            push(&mut stack, value, capacity)?;
                        }
                        Value::Null => push(&mut stack, Value::Null, capacity)?,
                        other => {
                            return Err(RuntimeError::InvalidCast {
                                got: other.type_name(),
                                target_type_idx: type_idx,
                                pc,
                            });
                        }
                    }
                }
                Op::IsInstance(type_idx) => {
                    let value = pop(&mut stack)?;
                    let result = match &value {
                        Value::Object(object) => is_instance_of(object.type_idx, type_idx, program),
                        _ => false,
                    };
                    push(&mut stack, Value::Bool(result), capacity)?;
                }
                Op::LoadType(type_idx) => {
                    let info = program
                        .types
                        .get(type_idx as usize)
                        .ok_or(RuntimeError::InvalidTypeIdx(type_idx))?;
                    let handle = crate::TypeInstance {
                        type_id: type_idx,
                        name: info.short_name.clone(),
                        full_name: info.name.clone(),
                    };
                    push(&mut stack, Value::Type(Rc::new(handle)), capacity)?;
                }
                Op::IsPrimitive(vt) => {
                    let value = pop(&mut stack)?;
                    let matches = matches!(
                        (vt, &value),
                        (ValueType::Bool, Value::Bool(_))
                            | (ValueType::Int, Value::Int(_))
                            | (ValueType::Long, Value::Long(_))
                            | (ValueType::Float, Value::Float(_))
                            | (ValueType::Double, Value::Double(_))
                            | (ValueType::Char, Value::Char(_))
                            | (ValueType::String, Value::String(_))
                    );
                    push(&mut stack, Value::Bool(matches), capacity)?;
                }
                Op::AsInstance(type_idx) => {
                    let value = pop(&mut stack)?;
                    match &value {
                        Value::Object(object)
                            if is_instance_of(object.type_idx, type_idx, program) =>
                        {
                            push(&mut stack, value, capacity)?;
                        }
                        Value::Null => push(&mut stack, Value::Null, capacity)?,
                        _ => push(&mut stack, Value::Null, capacity)?,
                    }
                }
                Op::AssertMsg => {
                    let value = pop(&mut stack)?;
                    let Value::String(message) = value else {
                        return Err(RuntimeError::TypeMismatch {
                            expected: "string",
                            got: value.type_name(),
                            pc,
                        });
                    };
                    return Err(RuntimeError::Exception {
                        value: Value::String(Rc::<str>::from(message.as_ref())),
                        trace: self.call_stack_trace(),
                    });
                }
                Op::NewDelegate(chunk_idx) => {
                    push(
                        &mut stack,
                        Value::Delegate(Rc::new(DelegateInstance { chunk_idx })),
                        capacity,
                    )?;
                }
                Op::CallDelegate(arg_count) => {
                    let count = arg_count as usize;
                    if stack.len() < count + 1 {
                        return Err(RuntimeError::StackUnderflow);
                    }
                    let mut call_args = vec![Value::Null; count];
                    for index in (0..count).rev() {
                        call_args[index] = pop(&mut stack)?;
                    }
                    let delegate = pop(&mut stack)?;
                    let got = delegate.type_name();
                    let delegate = delegate
                        .as_delegate()
                        .map_err(|_| RuntimeError::NotADelegate { got, pc })?;
                    match self.invoke_chunk(
                        program,
                        verified,
                        delegate.chunk_idx,
                        call_args,
                        chunk,
                        pc,
                        &mut stack,
                    )? {
                        CallOutcome::Return(value) => {
                            if let Some(value) = value {
                                push(&mut stack, value, capacity)?;
                            }
                        }
                        CallOutcome::Handled(handler) => {
                            pc = handler;
                            continue;
                        }
                    }
                }
                Op::NewArray => {
                    let value = self.alloc_array(Vec::new());
                    push(&mut stack, value, capacity)?;
                    self.maybe_collect(&stack, &locals, &args);
                }
                Op::NewArraySized => {
                    let size = pop(&mut stack)?;
                    let size = size.as_int()? as i64;
                    if size < 0 {
                        return Err(RuntimeError::IndexOutOfRange {
                            idx: size,
                            len: 0,
                            pc,
                        });
                    }
                    let value = self.alloc_array(vec![Value::Null; size as usize]);
                    push(&mut stack, value, capacity)?;
                    self.maybe_collect(&stack, &locals, &args);
                }
                Op::ArrayLit(count) => {
                    let count = count as usize;
                    if stack.len() < count {
                        return Err(RuntimeError::StackUnderflow);
                    }
                    let mut elements = vec![Value::Null; count];
                    for index in (0..count).rev() {
                        elements[index] = pop(&mut stack)?;
                    }
                    let value = self.alloc_array(elements);
                    push(&mut stack, value, capacity)?;
                    self.maybe_collect(&stack, &locals, &args);
                }
                Op::LoadElem => {
                    let index = pop(&mut stack)?;
                    let array = pop(&mut stack)?;
                    let got = array.type_name();
                    let array = match array {
                        Value::Array(array) => array,
                        _ => return Err(RuntimeError::NotAnArray { got, pc }),
                    };
                    let index = index.as_int()? as i64;
                    let values = array.borrow();
                    if index < 0 || index as usize >= values.len() {
                        return Err(RuntimeError::IndexOutOfRange {
                            idx: index,
                            len: values.len(),
                            pc,
                        });
                    }
                    push(&mut stack, values[index as usize].clone(), capacity)?;
                }
                Op::StoreElem => {
                    let value = pop(&mut stack)?;
                    let index = pop(&mut stack)?;
                    let array = pop(&mut stack)?;
                    let got = array.type_name();
                    let array = match array {
                        Value::Array(array) => array,
                        _ => return Err(RuntimeError::NotAnArray { got, pc }),
                    };
                    let index = index.as_int()? as i64;
                    let mut values = array.borrow_mut();
                    if index < 0 || index as usize >= values.len() {
                        return Err(RuntimeError::IndexOutOfRange {
                            idx: index,
                            len: values.len(),
                            pc,
                        });
                    }
                    values[index as usize] = value;
                }
                Op::ArrayLength => {
                    let array = pop(&mut stack)?;
                    let got = array.type_name();
                    let length = match array {
                        Value::Array(array) => array.borrow().len() as i32,
                        _ => return Err(RuntimeError::NotAnArray { got, pc }),
                    };
                    push(&mut stack, Value::Int(length), capacity)?;
                }
                Op::MapGet => {
                    let key = pop(&mut stack)?;
                    let map = pop(&mut stack)?;
                    let got = map.type_name();
                    let map_ref = match map {
                        Value::Map(map) => map,
                        _ => return Err(RuntimeError::NotAMap { got, pc }),
                    };
                    let value = map_ref
                        .borrow()
                        .iter()
                        .find(|(candidate, _)| crate::value::value_eq(candidate, &key))
                        .map(|(_, value)| value.clone())
                        .unwrap_or(Value::Null);
                    push(&mut stack, value, capacity)?;
                }
                Op::MapSet => {
                    let value = pop(&mut stack)?;
                    let key = pop(&mut stack)?;
                    let map = pop(&mut stack)?;
                    let got = map.type_name();
                    let map_ref = match map {
                        Value::Map(map) => map,
                        _ => return Err(RuntimeError::NotAMap { got, pc }),
                    };
                    let mut borrow = map_ref.borrow_mut();
                    if let Some(entry) = borrow
                        .iter_mut()
                        .find(|(candidate, _)| crate::value::value_eq(candidate, &key))
                    {
                        entry.1 = value;
                    } else {
                        borrow.push((key, value));
                    }
                }
                Op::MapContains | Op::MapRemove => {
                    let key = pop(&mut stack)?;
                    let map = pop(&mut stack)?;
                    let got = map.type_name();
                    let map_ref = match map {
                        Value::Map(map) => map,
                        _ => return Err(RuntimeError::NotAMap { got, pc }),
                    };
                    let mut borrow = map_ref.borrow_mut();
                    let index = borrow
                        .iter()
                        .position(|(candidate, _)| crate::value::value_eq(candidate, &key));
                    match op {
                        Op::MapContains => {
                            push(&mut stack, Value::Bool(index.is_some()), capacity)?
                        }
                        Op::MapRemove => {
                            let removed = index.is_some();
                            if let Some(index) = index {
                                borrow.remove(index);
                            }
                            push(&mut stack, Value::Bool(removed), capacity)?;
                        }
                        _ => unreachable!(),
                    }
                }
                Op::MapLength => {
                    let map = pop(&mut stack)?;
                    let got = map.type_name();
                    let length = match map {
                        Value::Map(map) => map.borrow().len() as i32,
                        _ => return Err(RuntimeError::NotAMap { got, pc }),
                    };
                    push(&mut stack, Value::Int(length), capacity)?;
                }
                Op::Throw => {
                    let value = pop(&mut stack)?;
                    if let Some(handler) = find_handler(chunk, pc, &value, program) {
                        stack.clear();
                        stack.push(value);
                        pc = handler;
                        continue;
                    }
                    return Err(RuntimeError::Exception {
                        value,
                        trace: self.call_stack_trace(),
                    });
                }
                Op::CallHost(index) => {
                    let meta = program
                        .host_functions
                        .get(index as usize)
                        .ok_or(RuntimeError::Unimplemented("CallHost", pc))?;
                    let n = meta.arg_count as usize;
                    if stack.len() < n {
                        return Err(RuntimeError::StackUnderflow);
                    }
                    let mut args = vec![Value::Null; n];
                    for i in (0..n).rev() {
                        args[i] = pop(&mut stack)?;
                    }
                    let f = *self
                        .host_fns
                        .get(index as usize)
                        .ok_or(RuntimeError::Unimplemented("CallHost", pc))?;
                    self.active_roots = Vec::with_capacity(
                        stack.len() + locals.len() + args.len() + self.statics.len(),
                    );
                    self.active_roots.extend_from_slice(&stack);
                    self.active_roots.extend_from_slice(&locals);
                    self.active_roots.extend_from_slice(&args);
                    self.active_roots
                        .extend(self.statics.iter().flatten().cloned());
                    let ret = f(&args, self);
                    self.active_roots.clear();
                    let ret = ret?;
                    if meta.returns_value {
                        push(&mut stack, ret, capacity)?;
                    }
                }
                Op::CallExtern(index) => {
                    let extern_fn = program.extern_functions.get(index as usize).ok_or(
                        RuntimeError::FfiCallFailed {
                            message: format!("invalid extern function index {index}"),
                        },
                    )?;
                    let n = extern_fn.param_tys.len();
                    if stack.len() < n {
                        return Err(RuntimeError::StackUnderflow);
                    }
                    let mut args = vec![Value::Null; n];
                    for i in (0..n).rev() {
                        args[i] = pop(&mut stack)?;
                    }
                    let result = unsafe {
                        self.ffi.call(
                            program,
                            &extern_fn.dll_name,
                            &extern_fn.fn_name,
                            &args,
                            &extern_fn.param_tys,
                            extern_fn.return_ty.as_ref(),
                        )
                    }?;
                    if extern_fn.return_ty.is_some() {
                        push(&mut stack, result, capacity)?;
                    }
                }
                Op::RetVoid => return Ok(Value::Null),
                Op::RetValue => return pop(&mut stack),
                Op::Nop => {}
            }
            pc += 1;
        }
    }
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

enum CallOutcome {
    Return(Option<Value>),
    Handled(usize),
}

impl Interpreter {
    #[allow(clippy::too_many_arguments)]
    fn invoke_chunk(
        &mut self,
        program: &Program,
        verified: &[VerifiedChunk],
        chunk_idx: u32,
        args: Vec<Value>,
        caller: &VerifiedChunk,
        pc: usize,
        stack: &mut Vec<Value>,
    ) -> Result<CallOutcome, RuntimeError> {
        match self.run_chunk(program, verified, chunk_idx, args) {
            Ok(value) => {
                let returns_value = verified
                    .get(chunk_idx as usize)
                    .is_some_and(|chunk| chunk.return_kind == ReturnKind::Value);
                Ok(CallOutcome::Return(returns_value.then_some(value)))
            }
            Err(RuntimeError::Exception { value, trace }) => {
                if let Some(handler) = find_handler(caller, pc, &value, program) {
                    // A catch starts a new execution path; the old trace is dropped.
                    stack.clear();
                    stack.push(value);
                    Ok(CallOutcome::Handled(handler))
                } else {
                    Err(RuntimeError::Exception { value, trace })
                }
            }
            Err(error) => Err(error),
        }
    }
}

/// Builds a `DivideByZeroException` instance as a catchable value.
fn divide_by_zero_value(program: &Program, heap: &mut Heap) -> Value {
    let type_idx = program
        .types
        .iter()
        .position(|ty| ty.name.ends_with("DivideByZeroException"))
        .unwrap_or(0) as u32;
    let field_count = program
        .types
        .get(type_idx as usize)
        .map_or(1, |ty| ty.total_field_count.max(1));
    let fields = vec![Value::String(Rc::from("division by zero")); field_count as usize];
    Value::Object(heap.alloc(ObjectInstance {
        type_idx,
        fields: RefCell::new(fields),
    }))
}

fn find_handler(
    chunk: &VerifiedChunk,
    pc: usize,
    exception: &Value,
    program: &Program,
) -> Option<usize> {
    for entry in &chunk.exception_table {
        if pc < entry.try_start as usize || pc >= entry.try_end as usize {
            continue;
        }
        let matches = match &entry.catch_type {
            CatchType::Any => true,
            CatchType::String => matches!(exception, Value::String(_)),
            CatchType::Class(type_idx) => match exception {
                Value::Object(object) => is_instance_of(object.type_idx, *type_idx, program),
                _ => false,
            },
        };
        if matches {
            return Some(entry.handler as usize);
        }
    }
    None
}

fn runtime_to_string(value: &Value, program: &Program) -> Result<String, RuntimeError> {
    Ok(match value {
        Value::Null => "null".to_owned(),
        Value::Bool(value) => {
            if *value {
                "True".to_owned()
            } else {
                "False".to_owned()
            }
        }
        Value::Int(value) => value.to_string(),
        Value::Long(value) => value.to_string(),
        Value::Float(value) => value.to_string(),
        Value::Double(value) => value.to_string(),
        Value::Char(value) => value.to_string(),
        Value::String(value) => value.to_string(),
        Value::Map(_) => "[map]".to_owned(),
        Value::DateTime(nanos) => format!("<DateTime:{nanos}>"),
        Value::TimeSpan(nanos) => format!("<TimeSpan:{nanos}>"),
        Value::Stopwatch(_) => "<Stopwatch>".to_owned(),
        Value::Object(object) => {
            let info = program
                .types
                .get(object.type_idx as usize)
                .ok_or(RuntimeError::InvalidTypeIdx(object.type_idx))?;
            format!("<{}>", info.name)
        }
        Value::Delegate(_) => "<delegate>".to_owned(),
        Value::Array(_) => "<array>".to_owned(),
        Value::Type(ty) => format!("<Type:{}>", ty.type_id),
        Value::ClrObject(handle) => format!("<clr object:{handle}>"),
    })
}

fn convert_value(
    value: Value,
    from: &ValueType,
    to: &ValueType,
    pc: usize,
) -> Result<Value, RuntimeError> {
    let converted = match (from, to) {
        (ValueType::Int, ValueType::Long) => Value::Long(value.as_int()? as i64),
        (ValueType::Int, ValueType::Float) => Value::Float(value.as_int()? as f32),
        (ValueType::Int, ValueType::Double) => Value::Double(value.as_int()? as f64),
        (ValueType::Long, ValueType::Int) => Value::Int(value.as_long()? as i32),
        (ValueType::Long, ValueType::Float) => Value::Float(value.as_long()? as f32),
        (ValueType::Long, ValueType::Double) => Value::Double(value.as_long()? as f64),
        (ValueType::Float, ValueType::Int) => Value::Int(value.as_float()? as i32),
        (ValueType::Float, ValueType::Long) => Value::Long(value.as_float()? as i64),
        (ValueType::Float, ValueType::Double) => Value::Double(value.as_float()? as f64),
        (ValueType::Double, ValueType::Int) => Value::Int(value.as_double()? as i32),
        (ValueType::Double, ValueType::Long) => Value::Long(value.as_double()? as i64),
        (ValueType::Double, ValueType::Float) => Value::Float(value.as_double()? as f32),
        (ValueType::Char, ValueType::Int) => Value::Int(value.as_char()? as i32),
        (ValueType::Char, ValueType::Long) => Value::Long(value.as_char()? as i64),
        (ValueType::Int, ValueType::Char) => Value::Char(value.as_int()? as u8 as char),
        _ if from == to => value,
        _ => {
            return Err(RuntimeError::TypeMismatch {
                expected: "convertible",
                got: value.type_name(),
                pc,
            });
        }
    };
    Ok(converted)
}

fn is_instance_of(obj_type_idx: u32, target_type_idx: u32, program: &Program) -> bool {
    if obj_type_idx == target_type_idx {
        return true;
    }
    let mut current = obj_type_idx;
    while let Some(info) = program.types.get(current as usize) {
        match info.parent {
            Some(parent) if parent == target_type_idx => return true,
            Some(parent) => current = parent,
            None => return false,
        }
    }
    false
}

fn push(stack: &mut Vec<Value>, value: Value, capacity: usize) -> Result<(), RuntimeError> {
    if stack.len() >= capacity {
        return Err(RuntimeError::StackOverflow);
    }
    stack.push(value);
    Ok(())
}

fn pop(stack: &mut Vec<Value>) -> Result<Value, RuntimeError> {
    stack.pop().ok_or(RuntimeError::StackUnderflow)
}

fn type_mismatch(expected: &'static str, value: &Value, pc: usize) -> RuntimeError {
    RuntimeError::TypeMismatch {
        expected,
        got: value.type_name(),
        pc,
    }
}

fn expect_bool(value: Value, pc: usize) -> Result<bool, RuntimeError> {
    match value {
        Value::Bool(value) => Ok(value),
        other => Err(type_mismatch("bool", &other, pc)),
    }
}

#[derive(Clone, Copy)]
enum Number {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}

impl Number {
    fn rank(self) -> u8 {
        match self {
            Number::Int(_) => 0,
            Number::Long(_) => 1,
            Number::Float(_) => 2,
            Number::Double(_) => 3,
        }
    }

    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Int(number) => Some(Number::Int(*number)),
            Value::Long(number) => Some(Number::Long(*number)),
            Value::Float(number) => Some(Number::Float(*number)),
            Value::Double(number) => Some(Number::Double(*number)),
            _ => None,
        }
    }

    fn into_value(self) -> Value {
        match self {
            Number::Int(number) => Value::Int(number),
            Number::Long(number) => Value::Long(number),
            Number::Float(number) => Value::Float(number),
            Number::Double(number) => Value::Double(number),
        }
    }

    fn promote(self, other: Self) -> (Self, Self) {
        if self.rank() >= other.rank() {
            (self, other.cast_to(self.rank()))
        } else {
            (self.cast_to(other.rank()), other)
        }
    }

    fn cast_to(self, rank: u8) -> Self {
        match (self, rank) {
            (Number::Int(number), 0) => Number::Int(number),
            (Number::Long(number), 1) => Number::Long(number),
            (Number::Float(number), 2) => Number::Float(number),
            (Number::Double(number), 3) => Number::Double(number),
            (Number::Int(number), 1) => Number::Long(i64::from(number)),
            (Number::Int(number), 2) => Number::Float(number as f32),
            (Number::Int(number), _) => Number::Double(f64::from(number)),
            (Number::Long(number), 2) => Number::Float(number as f32),
            (Number::Long(number), _) => Number::Double(number as f64),
            (Number::Float(number), _) => Number::Double(f64::from(number)),
            (value, _) => value,
        }
    }
}

fn numeric_binary(a: Value, b: Value, op: &Op, pc: usize) -> Result<Value, RuntimeError> {
    if matches!(op, &Op::Add) {
        if let (Value::String(left), Value::String(right)) = (&a, &b) {
            return Ok(Value::String(Rc::<str>::from(format!("{left}{right}"))));
        }
    }
    let left = Number::from_value(&a).ok_or_else(|| type_mismatch("number", &a, pc))?;
    let right = Number::from_value(&b).ok_or_else(|| type_mismatch("number", &b, pc))?;
    let (left, right) = left.promote(right);
    let result = match (op, left, right) {
        (&Op::Add, Number::Int(a), Number::Int(b)) => Number::Int(a.wrapping_add(b)),
        (&Op::Sub, Number::Int(a), Number::Int(b)) => Number::Int(a.wrapping_sub(b)),
        (&Op::Mul, Number::Int(a), Number::Int(b)) => Number::Int(a.wrapping_mul(b)),
        (&Op::Div, Number::Int(_), Number::Int(0)) => return Err(RuntimeError::DivisionByZero),
        (&Op::Div, Number::Int(a), Number::Int(b)) => Number::Int(a / b),
        (&Op::Rem, Number::Int(_), Number::Int(0)) => return Err(RuntimeError::DivisionByZero),
        (&Op::Rem, Number::Int(a), Number::Int(b)) => Number::Int(a % b),
        (&Op::Add, Number::Long(a), Number::Long(b)) => Number::Long(a.wrapping_add(b)),
        (&Op::Sub, Number::Long(a), Number::Long(b)) => Number::Long(a.wrapping_sub(b)),
        (&Op::Mul, Number::Long(a), Number::Long(b)) => Number::Long(a.wrapping_mul(b)),
        (&Op::Div, Number::Long(_), Number::Long(0)) => return Err(RuntimeError::DivisionByZero),
        (&Op::Div, Number::Long(a), Number::Long(b)) => Number::Long(a / b),
        (&Op::Rem, Number::Long(_), Number::Long(0)) => return Err(RuntimeError::DivisionByZero),
        (&Op::Rem, Number::Long(a), Number::Long(b)) => Number::Long(a % b),
        (&Op::Add, Number::Float(a), Number::Float(b)) => Number::Float(a + b),
        (&Op::Sub, Number::Float(a), Number::Float(b)) => Number::Float(a - b),
        (&Op::Mul, Number::Float(a), Number::Float(b)) => Number::Float(a * b),
        (&Op::Div, Number::Float(a), Number::Float(b)) => Number::Float(a / b),
        (&Op::Rem, Number::Float(a), Number::Float(b)) => Number::Float(a % b),
        (&Op::Add, Number::Double(a), Number::Double(b)) => Number::Double(a + b),
        (&Op::Sub, Number::Double(a), Number::Double(b)) => Number::Double(a - b),
        (&Op::Mul, Number::Double(a), Number::Double(b)) => Number::Double(a * b),
        (&Op::Div, Number::Double(a), Number::Double(b)) => Number::Double(a / b),
        (&Op::Rem, Number::Double(a), Number::Double(b)) => Number::Double(a % b),
        _ => return Err(RuntimeError::Unimplemented(op.name(), pc)),
    };
    Ok(result.into_value())
}

fn compare(a: &Value, b: &Value, op: &Op, pc: usize) -> Result<bool, RuntimeError> {
    if matches!(op, &Op::Eq | &Op::Ne) {
        let equal = values_equal(a, b);
        return Ok(if matches!(op, &Op::Eq) { equal } else { !equal });
    }
    if let (Some(left), Some(right)) = (Number::from_value(a), Number::from_value(b)) {
        let (left, right) = left.promote(right);
        let ordering = match (left, right) {
            (Number::Int(a), Number::Int(b)) => a.partial_cmp(&b),
            (Number::Long(a), Number::Long(b)) => a.partial_cmp(&b),
            (Number::Float(a), Number::Float(b)) => a.partial_cmp(&b),
            (Number::Double(a), Number::Double(b)) => a.partial_cmp(&b),
            _ => None,
        };
        return Ok(ordering.is_some_and(|ordering| compare_ordering(ordering, op)));
    }
    if let (Value::String(left), Value::String(right)) = (a, b) {
        let ordering = left.as_ref().cmp(right.as_ref());
        return Ok(compare_ordering(ordering, op));
    }
    Err(type_mismatch("comparable", a, pc))
}

fn compare_ordering(ordering: Ordering, op: &Op) -> bool {
    match *op {
        Op::Lt => ordering == Ordering::Less,
        Op::Gt => ordering == Ordering::Greater,
        Op::Le => ordering != Ordering::Greater,
        Op::Ge => ordering != Ordering::Less,
        _ => false,
    }
}

fn values_equal(a: &Value, b: &Value) -> bool {
    crate::value::value_eq(a, b)
}

fn bitwise_binary(a: Value, b: Value, op: &Op, pc: usize) -> Result<Value, RuntimeError> {
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(match *op {
            Op::BitAnd => a & b,
            Op::BitOr => a | b,
            Op::BitXor => a ^ b,
            _ => return Err(RuntimeError::Unimplemented(op.name(), pc)),
        })),
        (Value::Long(a), Value::Long(b)) => Ok(Value::Long(match *op {
            Op::BitAnd => a & b,
            Op::BitOr => a | b,
            Op::BitXor => a ^ b,
            _ => return Err(RuntimeError::Unimplemented(op.name(), pc)),
        })),
        (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(match *op {
            Op::BitAnd => a & b,
            Op::BitOr => a | b,
            Op::BitXor => a ^ b,
            _ => return Err(RuntimeError::Unimplemented(op.name(), pc)),
        })),
        (first, _) => Err(type_mismatch("integer or bool", &first, pc)),
    }
}

fn shift(value: Value, amount: Value, op: &Op, pc: usize) -> Result<Value, RuntimeError> {
    let count = match amount {
        Value::Int(number) => number as u32,
        Value::Long(number) => number as u32,
        other => return Err(type_mismatch("integer", &other, pc)),
    };
    match value {
        Value::Int(number) => Ok(Value::Int(if matches!(op, &Op::Shl) {
            number.wrapping_shl(count)
        } else {
            number.wrapping_shr(count)
        })),
        Value::Long(number) => Ok(Value::Long(if matches!(op, &Op::Shl) {
            number.wrapping_shl(count)
        } else {
            number.wrapping_shr(count)
        })),
        other => Err(type_mismatch("integer", &other, pc)),
    }
}

/// Executes `Op::CallClr` by popping arguments and dispatching to the CLR host.
fn call_clr_op(
    clr: Option<&ClrRuntime>,
    program: Option<&Program>,
    index: u32,
    stack: &mut Vec<Value>,
) -> Result<(), RuntimeError> {
    let program = program.ok_or(RuntimeError::ClrNotInitialized)?;
    let method = program
        .clr_methods
        .get(index as usize)
        .ok_or(RuntimeError::Unimplemented("CallClr", 0))?;
    let n = method.param_tys.len();
    if stack.len() < n {
        return Err(RuntimeError::StackUnderflow);
    }
    let mut args = vec![Value::Null; n];
    for slot in (0..n).rev() {
        args[slot] = stack.pop().unwrap_or(Value::Null);
    }
    let clr = clr.ok_or(RuntimeError::ClrNotInitialized)?;
    let result = clr.call_clr_method(
        &method.type_name,
        &method.method_name,
        &args,
        &method.param_tys,
        method.return_ty.as_ref(),
    )?;
    if method.return_ty.is_some() {
        stack.push(result);
    }
    Ok(())
}

/// Invocation count at which `tier_up` is consulted (reserved for the JIT).
const TIER_UP_THRESHOLD: u64 = 10_000;

/// Executes `Op::NewClrObject` / `Op::CallClrInstance` /
/// `Op::GetClrProperty` / `Op::SetClrProperty` (CLR-10).
fn clr_instance_op(
    clr: Option<&ClrRuntime>,
    program: Option<&Program>,
    op: &Op,
    _index: u32,
    stack: &mut Vec<Value>,
) -> Result<(), RuntimeError> {
    let program = program.ok_or(RuntimeError::ClrNotInitialized)?;
    let clr = clr.ok_or(RuntimeError::ClrNotInitialized)?;
    match op {
        Op::NewClrObject(index) => {
            let clr_type = program
                .clr_object_types
                .get(*index as usize)
                .ok_or(RuntimeError::ClrNotInitialized)?;
            let args = pop_n(stack, clr_type.param_tys.len())?;
            let value = clr.new_clr_object(&clr_type.type_name, &args, &clr_type.param_tys)?;
            stack.push(value);
        }
        Op::CallClrInstance(index) => {
            let method = program
                .clr_methods
                .get(*index as usize)
                .ok_or(RuntimeError::ClrNotInitialized)?;
            let mut args = pop_n(stack, method.param_tys.len() + 1)?;
            let this = args.remove(0);
            let handle = clr_handle(&this)?;
            let value =
                clr.call_clr_instance(handle, &method.method_name, &args, &method.param_tys)?;
            if method.return_ty.is_some() {
                stack.push(value);
            }
        }
        Op::GetClrProperty(index) => {
            let property = program
                .clr_properties
                .get(*index as usize)
                .ok_or(RuntimeError::ClrNotInitialized)?;
            let this = pop(stack)?;
            let handle = clr_handle(&this)?;
            let value = clr.get_clr_property(handle, &property.property_name)?;
            stack.push(value);
        }
        Op::SetClrProperty(index) => {
            let property = program
                .clr_properties
                .get(*index as usize)
                .ok_or(RuntimeError::ClrNotInitialized)?;
            let value = pop(stack)?;
            let this = pop(stack)?;
            let handle = clr_handle(&this)?;
            clr.set_clr_property(handle, &property.property_name, &value)?;
        }
        _ => {}
    }
    Ok(())
}

/// Extracts the GCHandle of a `Value::ClrObject`.
fn clr_handle(value: &Value) -> Result<u64, RuntimeError> {
    match value {
        Value::ClrObject(handle) => Ok(*handle),
        _ => Err(RuntimeError::ClrCallFailed {
            message: format!("expected a CLR object, got {}", value.type_name()),
        }),
    }
}

/// Pops `count` values into argument order (bottom first).
fn pop_n(stack: &mut Vec<Value>, count: usize) -> Result<Vec<Value>, RuntimeError> {
    if stack.len() < count {
        return Err(RuntimeError::StackUnderflow);
    }
    let mut args = vec![Value::Null; count];
    for slot in (0..count).rev() {
        args[slot] = pop(stack)?;
    }
    Ok(args)
}
