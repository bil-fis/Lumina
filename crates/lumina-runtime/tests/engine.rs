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
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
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
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        method_handles: Vec::new(),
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

#[test]
fn test_method_handle_call_count() {
    use lumina_lir::{LirMethod, LirTypeInfo, LirTypeKind, MethodHandle, ReturnKind};

    let callee = Chunk {
        id: 1,
        name: "callee".to_owned(),
        ops: vec![Op::PushInt(5), Op::RetValue],
        constants: Vec::new(),
        locals: Vec::new(),
        arg_count: 0,
        return_kind: ReturnKind::Value,
        kind: ChunkKind::Method,
        max_stack: 0,
        is_static: true,
        exception_table: Vec::new(),
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
    };
    let entry = Chunk {
        id: 0,
        name: "entry".to_owned(),
        ops: vec![
            Op::PushInt(0),
            Op::Call(0),
            Op::Pop,
            Op::PushInt(0),
            Op::Call(0),
            Op::Pop,
            Op::PushInt(9),
            Op::RetValue,
        ],
        constants: Vec::new(),
        locals: Vec::new(),
        arg_count: 0,
        return_kind: ReturnKind::Value,
        kind: ChunkKind::Method,
        max_stack: 0,
        is_static: true,
        exception_table: Vec::new(),
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
    };
    let program = Program {
        chunks: vec![entry, callee],
        entry: Some(0),
        types: vec![LirTypeInfo {
            name: "Callee".to_owned(),
            short_name: "Callee".to_owned(),
            parent: None,
            local_fields: Vec::new(),
            total_field_count: 0,
            vtable: Vec::new(),
            local_methods: vec![0],
            kind: LirTypeKind::Class,
            builtin_kind: None,
        }],
        fields: Vec::new(),
        methods: vec![LirMethod {
            name: "Callee".to_owned(),
            declaring_type: 0,
            chunk_idx: 1,
            is_static: true,
            is_ctor: false,
            is_dtor: false,
            arg_count: 0,
            slot: None,
            param_tys: Vec::new(),
            return_ty: Some(ValueType::Int),
            host_fn_idx: None,
        }],
        method_handles: vec![MethodHandle {
            chunk_idx: 1,
            jit_fn_ptr: 0,
            tier: 0,
            call_count: 0,
        }],
        host_functions: Vec::new(),
        extern_functions: Vec::new(),
        clr_methods: Vec::new(),
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        type_init_chunks: Vec::new(),
    };
    let verified = verify(&program).expect("program should verify");
    let mut interp = Interpreter::new();
    let result = interp
        .execute_program(&program, &verified, 0, Vec::new())
        .expect("program should execute");
    assert_eq!(result, Value::Int(9));
    // Two `Op::Call` invocations recorded for flat method index 0 (JIT-2).
    assert_eq!(interp.call_count(0), 2);
    assert_eq!(program.method_handles[0].tier, 0);
    assert_eq!(program.method_handles[0].jit_fn(), None);
    // Reserved hook runs without changing interpreter state.
    interp.tier_up(0);
    assert_eq!(interp.call_count(0), 2);
}

#[test]
fn test_jit_abi_doc() {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let doc = std::path::Path::new(manifest_dir)
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("docs/jit-abi.md");
    let text = std::fs::read_to_string(&doc).expect("docs/jit-abi.md should exist");
    for section in [
        "## Calling Convention",
        "## Method Signature",
        "## Safepoints",
        "## Tiered Compilation",
    ] {
        assert!(text.contains(section), "missing `{section}` in jit-abi.md");
    }
}
