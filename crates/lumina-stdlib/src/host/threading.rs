//! Native `System.Threading.Thread` members.
//!
//! Every Lumina thread runs in its own `Interpreter` with a thread-local GC
//! heap and thread-local statics. Threads do not share runtime objects; use
//! FFI (`@import`) to reach OS synchronization primitives when needed.

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use lumina_runtime::{Interpreter, RuntimeError, Value};

use super::host_fns;

static NEXT_THREAD_ID: AtomicU64 = AtomicU64::new(1);
thread_local! {
    static CURRENT_THREAD_ID: Cell<u64> = const { Cell::new(0) };
}

fn next_thread_id() -> u64 {
    NEXT_THREAD_ID.fetch_add(1, Ordering::Relaxed)
}

fn current_thread_id() -> u64 {
    CURRENT_THREAD_ID.with(|cell| {
        let id = cell.get();
        if id != 0 {
            return id;
        }
        let id = next_thread_id();
        cell.set(id);
        id
    })
}

fn arg(args: &[Value], index: usize) -> Result<&Value, RuntimeError> {
    args.get(index).ok_or(RuntimeError::StackUnderflow)
}

/// Starts a new interpreter thread executing the delegate's chunk.
pub fn host_thread_start(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let chunk_idx = match arg(args, 0)? {
        Value::Delegate(delegate) => delegate.chunk_idx,
        other => {
            return Err(RuntimeError::TypeMismatch {
                expected: "delegate",
                got: other.type_name(),
                pc: 0,
            });
        }
    };
    let program = interp
        .program_arc()
        .ok_or(RuntimeError::Unimplemented("thread_start", 0))?;
    let verified = interp
        .verified_arc()
        .ok_or(RuntimeError::Unimplemented("thread_start", 0))?;
    let program_args = interp.program_args().to_vec();
    let tid = next_thread_id();

    let handle = std::thread::spawn(move || {
        CURRENT_THREAD_ID.with(|cell| cell.set(tid));
        let mut sub = Interpreter::new();
        sub.register_host_fns(host_fns());
        sub.set_program_args(program_args);
        let _ = sub.execute_program(&program, &verified, chunk_idx, Vec::new());
    });
    interp.insert_thread_handle(tid, handle);

    let type_idx = interp
        .program()
        .and_then(|program| {
            program
                .types
                .iter()
                .position(|ty| ty.name == "System.Threading.Thread")
        })
        .ok_or(RuntimeError::Unimplemented("thread_start", 0))?;
    Ok(interp.alloc_object(type_idx as u32, vec![Value::Long(tid as i64)]))
}

/// Waits for the thread represented by `args[0]` to finish.
pub fn host_thread_join(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let object = arg(args, 0)?.as_object()?;
    let tid = match object.fields.borrow().first() {
        Some(Value::Long(id)) => *id as u64,
        Some(Value::Int(id)) => *id as u64,
        _ => {
            return Err(RuntimeError::TypeMismatch {
                expected: "int",
                got: "object",
                pc: 0,
            });
        }
    };
    if let Some(handle) = interp.take_thread_handle(tid) {
        let _ = handle.join();
    }
    Ok(Value::Null)
}

/// Suspends the calling OS thread for `args[0]` milliseconds.
pub fn host_thread_sleep(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let ms = arg(args, 0)?.as_int()?;
    if ms > 0 {
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
    Ok(Value::Null)
}

/// Returns the current thread's numeric identifier.
pub fn host_thread_current_id(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Int(current_thread_id() as i32))
}
