//! Tests for mark-sweep collection of cyclic runtime values.

use std::cell::RefCell;

use lumina_lir::{Chunk, ChunkKind, LirTypeInfo, LirTypeKind, Op, Program, ReturnKind};
use lumina_runtime::{value_eq, Gc, Heap, Interpreter, ObjectInstance, Value};

fn object(heap: &mut Heap, type_idx: u32, fields: Vec<Value>) -> Value {
    Value::Object(Gc::new(
        heap,
        ObjectInstance {
            type_idx,
            fields: RefCell::new(fields),
        },
    ))
}

fn array(heap: &mut Heap, elements: Vec<Value>) -> Value {
    Value::Array(heap.alloc(RefCell::new(elements)))
}

fn map(heap: &mut Heap, entries: Vec<(Value, Value)>) -> Value {
    Value::Map(heap.alloc(RefCell::new(entries)))
}

fn alloc_program(allocations: usize) -> Program {
    let mut ops = Vec::with_capacity(allocations * 2 + 1);
    for _ in 0..allocations {
        ops.push(Op::NewObj(0));
        ops.push(Op::Pop);
    }
    ops.push(Op::RetVoid);
    Program {
        chunks: vec![Chunk {
            id: 0,
            name: "alloc".to_owned(),
            ops,
            constants: Vec::new(),
            locals: Vec::new(),
            arg_count: 0,
            return_kind: ReturnKind::Void,
            kind: ChunkKind::Entry,
            max_stack: 4,
            is_static: true,
            exception_table: Vec::new(),
            safepoints: Vec::new(),
            stack_maps: Vec::new(),
        }],
        entry: Some(0),
        types: vec![LirTypeInfo {
            name: "C".to_owned(),
            short_name: "C".to_owned(),
            parent: None,
            local_fields: Vec::new(),
            total_field_count: 1,
            vtable: Vec::new(),
            local_methods: Vec::new(),
            kind: LirTypeKind::Class,
            builtin_kind: None,
        }],
        fields: Vec::new(),
        methods: Vec::new(),
        host_functions: Vec::new(),
        extern_functions: Vec::new(),
        clr_methods: Vec::new(),
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        method_handles: Vec::new(),
        type_init_chunks: Vec::new(),
    }
}

#[test]
fn test_gc_alloc_and_collect() {
    let mut heap = Heap::with_threshold(4096);
    let live = object(&mut heap, 0, vec![Value::Null]);
    let dead = object(&mut heap, 0, vec![Value::Null]);
    assert_eq!(heap.object_count(), 2);
    heap.collect(std::slice::from_ref(&live));
    assert_eq!(heap.object_count(), 1);
    assert!(value_eq(&live, &live));
    assert!(!value_eq(&live, &dead));
    heap.collect::<Value>(&[]);
    assert_eq!(heap.object_count(), 0);
    assert_eq!(heap.bytes_allocated(), 0);
}

#[test]
fn test_gc_cycle_collected() {
    let mut heap = Heap::with_threshold(4096);
    let a = object(&mut heap, 0, vec![Value::Null]);
    let b = object(&mut heap, 0, vec![Value::Null]);
    let Value::Object(a_obj) = &a else {
        unreachable!()
    };
    let Value::Object(b_obj) = &b else {
        unreachable!()
    };
    a_obj.fields.borrow_mut()[0] = b.clone();
    b_obj.fields.borrow_mut()[0] = a.clone();
    assert_eq!(heap.object_count(), 2);
    heap.collect::<Value>(&[]);
    assert_eq!(heap.object_count(), 0);
    assert_eq!(heap.bytes_allocated(), 0);
}

#[test]
fn test_gc_cycle_retained() {
    let mut heap = Heap::with_threshold(4096);
    let a = object(&mut heap, 0, vec![Value::Null]);
    let b = object(&mut heap, 0, vec![Value::Null]);
    let Value::Object(a_obj) = &a else {
        unreachable!()
    };
    let Value::Object(b_obj) = &b else {
        unreachable!()
    };
    a_obj.fields.borrow_mut()[0] = b.clone();
    b_obj.fields.borrow_mut()[0] = a.clone();
    heap.collect(std::slice::from_ref(&a));
    assert_eq!(heap.object_count(), 2);
    assert!(value_eq(&a_obj.fields.borrow()[0], &b));
    assert!(value_eq(&b_obj.fields.borrow()[0], &a));
}

#[test]
fn test_gc_array_cycle() {
    let mut heap = Heap::with_threshold(4096);
    let arr = array(&mut heap, vec![Value::Null]);
    let Value::Array(items) = &arr else {
        unreachable!()
    };
    items.borrow_mut()[0] = arr.clone();
    assert_eq!(heap.object_count(), 1);
    heap.collect::<Value>(&[]);
    assert_eq!(heap.object_count(), 0);
}

#[test]
fn test_gc_map_cycle() {
    let mut heap = Heap::with_threshold(4096);
    let entry = map(&mut heap, Vec::new());
    let Value::Map(entries) = &entry else {
        unreachable!()
    };
    entries.borrow_mut().push((Value::Int(1), entry.clone()));
    assert_eq!(heap.object_count(), 1);
    heap.collect::<Value>(&[]);
    assert_eq!(heap.object_count(), 0);
}

#[test]
fn test_gc_threshold_triggers() {
    let mut interp = Interpreter::with_gc_threshold(64);
    let program = alloc_program(100);
    let verified = lumina_lir::verify(&program).expect("program should verify");
    let result = interp
        .execute_program(&program, &verified, 0, Vec::new())
        .expect("program should run");
    assert_eq!(result, Value::Null);
    assert!(interp.heap().collection_count() > 0, "GC should have run");
    assert!(
        interp.heap().bytes_allocated() < 100 * 64,
        "unreachable allocations should be collected"
    );
}

#[test]
fn test_gc_manual_collect() {
    let mut interp = Interpreter::new();
    let live = interp.alloc_object(0, vec![Value::Int(7)]);
    let dead = interp.alloc_array(vec![Value::Int(9)]);
    interp.collect_garbage(std::slice::from_ref(&live));
    assert_eq!(interp.heap().object_count(), 1);
    assert_eq!(interp.heap().collection_count(), 1);
    assert!(value_eq(&live, &live));
    assert!(matches!(dead, Value::Array(_)));
}
