use lumina_lir::{Chunk, ChunkKind, LirTypeInfo, LirTypeKind, Op, Program, ReturnKind};
use lumina_runtime::{Interpreter, Value};

fn chunk(ops: Vec<Op>) -> Chunk {
    Chunk {
        id: 0,
        name: "test".to_owned(),
        ops,
        constants: Vec::new(),
        locals: Vec::new(),
        arg_count: 0,
        return_kind: ReturnKind::Value,
        kind: ChunkKind::Method,
        max_stack: 8,
        is_static: true,
        exception_table: Vec::new(),
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
    }
}

fn program(ops: Vec<Op>) -> Program {
    Program {
        chunks: vec![chunk(ops)],
        entry: Some(0),
        types: vec![LirTypeInfo {
            name: "Test".to_owned(),
            short_name: "Test".to_owned(),
            parent: None,
            local_fields: Vec::new(),
            total_field_count: 0,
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

fn run(ops: Vec<Op>) -> Value {
    let program = program(ops);
    let verified = lumina_lir::verify(&program).expect("verify should succeed");
    let mut interp = Interpreter::new();
    interp
        .execute_program(&program, &verified, 0, vec![])
        .expect("execution should succeed")
}

#[test]
fn test_loadtype_pushes_type_value() {
    let result = run(vec![Op::LoadType(0), Op::RetValue]);
    match result {
        Value::Type(ty) => {
            assert_eq!(ty.type_id, 0);
            assert_eq!(ty.name, "Test");
            assert_eq!(ty.full_name, "Test");
        }
        other => panic!("expected Type, got {other:?}"),
    }
}

#[test]
fn test_isprimitive_int_matches() {
    assert_eq!(
        run(vec![
            Op::PushInt(1),
            Op::IsPrimitive(lumina_lir::ValueType::Int),
            Op::RetValue,
        ]),
        Value::Bool(true)
    );
}

#[test]
fn test_isprimitive_string_on_int() {
    assert_eq!(
        run(vec![
            Op::PushInt(1),
            Op::IsPrimitive(lumina_lir::ValueType::String),
            Op::RetValue,
        ]),
        Value::Bool(false)
    );
}
