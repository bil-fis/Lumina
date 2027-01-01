use lumina_lir::{verify, Chunk, ChunkKind, HostFnMeta, Op, Program, ReturnKind};
use lumina_runtime::{value_eq, HostFn, Interpreter, RuntimeError, Value};

fn chunk(ops: Vec<Op>, return_kind: ReturnKind) -> Chunk {
    Chunk {
        id: 0,
        name: "test".to_owned(),
        ops,
        constants: Vec::new(),
        locals: Vec::new(),
        arg_count: 0,
        return_kind,
        kind: ChunkKind::Method,
        max_stack: 0,
        is_static: true,
        exception_table: Vec::new(),
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
    }
}

fn program(ops: Vec<Op>, metas: Vec<HostFnMeta>, return_kind: ReturnKind) -> Program {
    Program {
        chunks: vec![chunk(ops, return_kind)],
        entry: Some(0),
        types: Vec::new(),
        fields: Vec::new(),
        methods: Vec::new(),
        host_functions: metas,
        extern_functions: Vec::new(),
        clr_methods: Vec::new(),
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        method_handles: Vec::new(),
        type_init_chunks: Vec::new(),
    }
}

fn const_42(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Int(42))
}

fn void_host(_: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    Ok(Value::Null)
}

#[test]
fn test_callhost_basic() {
    let program = program(
        vec![Op::PushInt(0), Op::CallHost(0), Op::RetValue],
        vec![HostFnMeta {
            name: "Test.F".to_owned(),
            arg_count: 1,
            returns_value: true,
        }],
        ReturnKind::Value,
    );
    let verified = verify(&program).expect("chunk should verify");
    let mut interp = Interpreter::new();
    interp.register_host_fn(const_42 as HostFn);
    assert_eq!(
        interp
            .execute_program(&program, &verified, 0, vec![])
            .expect("host call should succeed"),
        Value::Int(42)
    );
}

#[test]
fn test_callhost_void() {
    let program = program(
        vec![Op::CallHost(0), Op::RetVoid],
        vec![HostFnMeta {
            name: "Test.Void".to_owned(),
            arg_count: 0,
            returns_value: false,
        }],
        ReturnKind::Void,
    );
    let verified = verify(&program).expect("chunk should verify");
    let mut interp = Interpreter::new();
    interp.register_host_fn(void_host as HostFn);
    assert_eq!(
        interp
            .execute_program(&program, &verified, 0, vec![])
            .expect("void host call should succeed"),
        Value::Null
    );
}

#[test]
fn test_runtime_datetime_value_eq() {
    assert!(value_eq(&Value::DateTime(1234), &Value::DateTime(1234)));
    assert!(!value_eq(&Value::DateTime(1234), &Value::DateTime(5678)));
    assert!(value_eq(&Value::TimeSpan(100), &Value::TimeSpan(100)));
    assert_eq!(Value::DateTime(1).type_name(), "DateTime");
    assert_eq!(Value::TimeSpan(1).type_name(), "TimeSpan");
}

#[test]
fn test_host_fns_mismatch() {
    let program = program(
        vec![Op::PushNull, Op::RetValue],
        vec![HostFnMeta {
            name: "Test.F".to_owned(),
            arg_count: 0,
            returns_value: false,
        }],
        ReturnKind::Value,
    );
    let verified = verify(&program).expect("chunk should verify");
    let mut interp = Interpreter::new();
    let error = interp
        .execute_program(&program, &verified, 0, vec![])
        .expect_err("missing host function should fail");
    assert!(matches!(
        error,
        RuntimeError::HostFnsMismatch { expected: 1, got: 0 }
    ));
}
