//! Tests for the `ExecutionEngine` trait (JIT-1 interface reservation).

use lumina_lir::{verify, Chunk, ChunkKind, Op, Program, ReturnKind, ValueType};
use lumina_runtime::{ExecutionEngine, Interpreter, Value};

fn simple_program(entry_ops: Vec<Op>) -> lumina_lir::Program {
    let chunk = Chunk {
        id: 0,
        name: "entry".to_owned(),
        ops: entry_ops,
        constants: Vec::new(),
        locals: Vec::new(),
        arg_count: 0,
        return_kind: ReturnKind::Value,
        kind: ChunkKind::Method,
        max_stack: 0,
        is_static: true,
        exception_table: Vec::new(),
    };
    Program {
        chunks: vec![chunk],
        entry: Some(0),
        types: Vec::new(),
        fields: Vec::new(),
        methods: Vec::new(),
        host_functions: Vec::new(),
        extern_functions: Vec::new(),
        clr_methods: Vec::new(),
        type_init_chunks: Vec::new(),
    }
}

#[test]
fn test_engine_trait_interpreter() {
    let program = simple_program(vec![Op::PushInt(7), Op::RetValue]);
    let verified = verify(&program).expect("program should verify");
    let mut interp = Interpreter::new();
    interp
        .load_program(&program, &verified)
        .expect("program should load");
    // Through the trait object, as a future JIT engine would be invoked.
    let engine: &mut dyn ExecutionEngine = &mut interp;
    let result = engine
        .execute_chunk(0, Vec::new())
        .expect("chunk should execute");
    assert_eq!(result, Value::Int(7));

    // And again through `execute_program`, which now routes via the trait.
    let result = interp
        .execute_program(&program, &verified, 0, Vec::new())
        .expect("program should execute");
    assert_eq!(result, Value::Int(7));
}

#[test]
fn test_engine_chunk_without_program() {
    let mut interp = Interpreter::new();
    let error = interp
        .execute_chunk(0, Vec::new())
        .expect_err("no program loaded");
    assert!(matches!(
        error,
        lumina_runtime::RuntimeError::ProgramNotLoaded
    ));
    let _ = ValueType::Int;
}
