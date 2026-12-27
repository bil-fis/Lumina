//! Native implementations of generic collection methods.

use std::cell::RefCell;

use lumina_runtime::{value_eq, Gc, Interpreter, RuntimeError, Value};

type ArrayRef = Gc<RefCell<Vec<Value>>>;
type MapRef = Gc<RefCell<Vec<(Value, Value)>>>;

fn arg(args: &[Value], index: usize) -> Result<&Value, RuntimeError> {
    args.get(index).ok_or(RuntimeError::StackUnderflow)
}

fn as_array(value: &Value) -> Result<&ArrayRef, RuntimeError> {
    match value {
        Value::Array(array) => Ok(array),
        other => Err(RuntimeError::NotAnArray {
            got: other.type_name(),
            pc: 0,
        }),
    }
}

fn as_map(value: &Value) -> Result<&MapRef, RuntimeError> {
    match value {
        Value::Map(map) => Ok(map),
        other => Err(RuntimeError::NotAMap {
            got: other.type_name(),
            pc: 0,
        }),
    }
}

fn noop() -> Result<Value, RuntimeError> {
    Ok(Value::Null)
}

// ---- List ----

/// No-op constructor for `List<T>`.
pub fn host_list_init(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    noop()
}

/// Appends an item to a list.
pub fn host_list_add(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    array.borrow_mut().push(arg(args, 1)?.clone());
    noop()
}

/// Returns the item at an index.
pub fn host_list_get(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    let index = arg(args, 1)?.as_int()? as usize;
    let borrow = array.borrow();
    borrow
        .get(index)
        .cloned()
        .ok_or(RuntimeError::IndexOutOfRange {
            idx: index as i64,
            len: borrow.len(),
            pc: 0,
        })
}

/// Replaces the item at an index.
pub fn host_list_set(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    let index = arg(args, 1)?.as_int()? as usize;
    let mut borrow = array.borrow_mut();
    if index >= borrow.len() {
        return Err(RuntimeError::IndexOutOfRange {
            idx: index as i64,
            len: borrow.len(),
            pc: 0,
        });
    }
    borrow[index] = arg(args, 2)?.clone();
    noop()
}

/// Returns the number of items in a list.
pub fn host_list_count(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Int(as_array(arg(args, 0)?)?.borrow().len() as i32))
}

/// Removes all items from a list.
pub fn host_list_clear(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    as_array(arg(args, 0)?)?.borrow_mut().clear();
    noop()
}

/// Returns the first index of an item, or -1 when absent.
pub fn host_list_index_of(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    let target = arg(args, 1)?;
    let index = array
        .borrow()
        .iter()
        .position(|value| value_eq(value, target))
        .map_or(-1, |index| index as i32);
    Ok(Value::Int(index))
}

/// Returns whether a list contains an item.
pub fn host_list_contains(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    let target = arg(args, 1)?;
    Ok(Value::Bool(
        array.borrow().iter().any(|value| value_eq(value, target)),
    ))
}

/// Removes the first occurrence of an item.
pub fn host_list_remove(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    let target = arg(args, 1)?;
    let mut borrow = array.borrow_mut();
    if let Some(index) = borrow.iter().position(|value| value_eq(value, target)) {
        borrow.remove(index);
        Ok(Value::Bool(true))
    } else {
        Ok(Value::Bool(false))
    }
}

/// Removes the item at an index.
pub fn host_list_remove_at(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    let index = arg(args, 1)?.as_int()? as usize;
    let mut borrow = array.borrow_mut();
    if index >= borrow.len() {
        return Err(RuntimeError::IndexOutOfRange {
            idx: index as i64,
            len: borrow.len(),
            pc: 0,
        });
    }
    borrow.remove(index);
    noop()
}

/// Inserts an item at an index.
pub fn host_list_insert(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    let index = arg(args, 1)?.as_int()? as usize;
    let mut borrow = array.borrow_mut();
    if index > borrow.len() {
        return Err(RuntimeError::IndexOutOfRange {
            idx: index as i64,
            len: borrow.len(),
            pc: 0,
        });
    }
    borrow.insert(index, arg(args, 2)?.clone());
    noop()
}

// ---- Map ----

/// No-op constructor for `Map<K, V>`.
pub fn host_map_init(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    noop()
}

fn map_lookup<'a>(entries: &'a [(Value, Value)], key: &Value) -> Option<&'a Value> {
    entries
        .iter()
        .find(|(candidate, _)| value_eq(candidate, key))
        .map(|(_, value)| value)
}

/// Returns the value for a key, or null when absent.
pub fn host_map_get(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    Ok(map_lookup(&map.borrow(), arg(args, 1)?)
        .cloned()
        .unwrap_or(Value::Null))
}

/// Sets the value for a key, inserting when absent.
pub fn host_map_set(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    let key = arg(args, 1)?.clone();
    let value = arg(args, 2)?.clone();
    let mut borrow = map.borrow_mut();
    if let Some(entry) = borrow
        .iter_mut()
        .find(|(candidate, _)| value_eq(candidate, &key))
    {
        entry.1 = value;
    } else {
        borrow.push((key, value));
    }
    noop()
}

/// Returns whether a map contains a key.
pub fn host_map_contains_key(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    Ok(Value::Bool(
        map_lookup(&map.borrow(), arg(args, 1)?).is_some(),
    ))
}

/// Removes a key and returns whether it was present.
pub fn host_map_remove(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    let key = arg(args, 1)?;
    let mut borrow = map.borrow_mut();
    if let Some(index) = borrow
        .iter()
        .position(|(candidate, _)| value_eq(candidate, key))
    {
        borrow.remove(index);
        Ok(Value::Bool(true))
    } else {
        Ok(Value::Bool(false))
    }
}

/// Returns the number of entries in a map.
pub fn host_map_count(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Int(as_map(arg(args, 0)?)?.borrow().len() as i32))
}

/// Removes all entries from a map.
pub fn host_map_clear(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    as_map(arg(args, 0)?)?.borrow_mut().clear();
    noop()
}

/// Returns a snapshot array of all keys.
pub fn host_map_keys(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    let keys: Vec<Value> = map.borrow().iter().map(|(key, _)| key.clone()).collect();
    Ok(interp.alloc_array(keys))
}

/// Returns a snapshot array of all values.
pub fn host_map_values(args: &[Value], interp: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    let values: Vec<Value> = map
        .borrow()
        .iter()
        .map(|(_, value)| value.clone())
        .collect();
    Ok(interp.alloc_array(values))
}

// ---- Set ----

/// No-op constructor for `Set<T>`.
pub fn host_set_init(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    noop()
}

/// Adds an item to a set, ignoring duplicates.
pub fn host_set_add(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    let item = arg(args, 1)?.clone();
    let mut borrow = map.borrow_mut();
    if !borrow.iter().any(|(key, _)| value_eq(key, &item)) {
        borrow.push((item, Value::Null));
    }
    noop()
}

/// Returns whether a set contains an item.
pub fn host_set_contains(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    let item = arg(args, 1)?;
    Ok(Value::Bool(
        map.borrow().iter().any(|(key, _)| value_eq(key, item)),
    ))
}

/// Removes an item from a set.
pub fn host_set_remove(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let map = as_map(arg(args, 0)?)?;
    let item = arg(args, 1)?;
    let mut borrow = map.borrow_mut();
    if let Some(index) = borrow.iter().position(|(key, _)| value_eq(key, item)) {
        borrow.remove(index);
        Ok(Value::Bool(true))
    } else {
        Ok(Value::Bool(false))
    }
}

/// Returns the number of items in a set.
pub fn host_set_count(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Int(as_map(arg(args, 0)?)?.borrow().len() as i32))
}

/// Removes all items from a set.
pub fn host_set_clear(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    as_map(arg(args, 0)?)?.borrow_mut().clear();
    noop()
}

// ---- Queue ----

/// No-op constructor for `Queue<T>`.
pub fn host_queue_init(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    noop()
}

/// Appends an item to the tail of a queue.
pub fn host_queue_enqueue(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    array.borrow_mut().push(arg(args, 1)?.clone());
    noop()
}

/// Removes and returns the item at the head of a queue, or null when empty.
pub fn host_queue_dequeue(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    let mut borrow = array.borrow_mut();
    if borrow.is_empty() {
        Ok(Value::Null)
    } else {
        Ok(borrow.remove(0))
    }
}

/// Returns the item at the head of a queue without removing it.
pub fn host_queue_peek(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    Ok(array.borrow().first().cloned().unwrap_or(Value::Null))
}

/// Returns the number of items in a queue.
pub fn host_queue_count(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Int(as_array(arg(args, 0)?)?.borrow().len() as i32))
}

/// Returns whether a queue is empty.
pub fn host_queue_is_empty(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(as_array(arg(args, 0)?)?.borrow().is_empty()))
}

// ---- Stack ----

/// No-op constructor for `Stack<T>`.
pub fn host_stack_init(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    noop()
}

/// Pushes an item onto a stack.
pub fn host_stack_push(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    array.borrow_mut().push(arg(args, 1)?.clone());
    noop()
}

/// Removes and returns the item at the top of a stack, or null when empty.
pub fn host_stack_pop(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    Ok(array.borrow_mut().pop().unwrap_or(Value::Null))
}

/// Returns the item at the top of a stack without removing it.
pub fn host_stack_peek(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let array = as_array(arg(args, 0)?)?;
    Ok(array.borrow().last().cloned().unwrap_or(Value::Null))
}

/// Returns the number of items in a stack.
pub fn host_stack_count(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Int(as_array(arg(args, 0)?)?.borrow().len() as i32))
}

/// Returns whether a stack is empty.
pub fn host_stack_is_empty(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Bool(as_array(arg(args, 0)?)?.borrow().is_empty()))
}
