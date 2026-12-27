//! Native `System.GC` members for the current thread's heap.

use lumina_runtime::{Interpreter, RuntimeError, Value};

/// Forces a mark-sweep collection on the current interpreter's heap.
pub fn host_gc_collect(_: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    interp.collect_garbage(&[]);
    Ok(Value::Null)
}

/// Returns the number of collections performed on the current thread.
pub fn host_gc_collection_count(
    _: &[Value],
    interp: &mut Interpreter,
) -> Result<Value, RuntimeError> {
    Ok(Value::Int(interp.heap().collection_count() as i32))
}
