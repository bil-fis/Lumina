use std::rc::Rc;

use lumina_lir::{
    verify, Chunk, ChunkKind, Constant, LirField, LirMethod, LirTypeInfo, LirTypeKind, Op, Program,
    ReturnKind, ValueType,
};
use lumina_runtime::{Interpreter, RuntimeError, Value};

fn run(
    ops: Vec<Op>,
    locals: usize,
    arg_count: u16,
    constants: Vec<Constant>,
    args: Vec<Value>,
) -> Result<Value, RuntimeError> {
    let chunk = Chunk {
        id: 0,
        name: "test".to_owned(),
        ops,
        constants,
        locals: (0..locals)
            .map(|index| lumina_lir::LocalSlot {
                name: format!("local{index}"),
                ty: ValueType::Int,
            })
            .collect(),
        arg_count,
        return_kind: ReturnKind::Value,
        kind: ChunkKind::Method,
        max_stack: 0,
        is_static: true,
        exception_table: Vec::new(),
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
    };
    let program = Program {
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
    };
    let verified = verify(&program).expect("chunk should verify");
    Interpreter::new().execute(&verified[0], args)
}

#[test]
fn test_execute_simple_return() {
    assert_eq!(
        run(vec![Op::PushInt(42), Op::RetValue], 0, 0, vec![], vec![]).unwrap(),
        Value::Int(42)
    );
}

#[test]
fn test_execute_add() {
    assert_eq!(
        run(
            vec![Op::PushInt(1), Op::PushInt(2), Op::Add, Op::RetValue],
            0,
            0,
            vec![],
            vec![]
        )
        .unwrap(),
        Value::Int(3)
    );
}

#[test]
fn test_execute_sub_mul_div() {
    let sub = run(
        vec![Op::PushInt(10), Op::PushInt(3), Op::Sub, Op::RetValue],
        0,
        0,
        vec![],
        vec![],
    )
    .unwrap();
    let mul = run(
        vec![Op::PushInt(10), Op::PushInt(3), Op::Mul, Op::RetValue],
        0,
        0,
        vec![],
        vec![],
    )
    .unwrap();
    let div = run(
        vec![Op::PushInt(10), Op::PushInt(3), Op::Div, Op::RetValue],
        0,
        0,
        vec![],
        vec![],
    )
    .unwrap();
    assert_eq!(
        (sub, mul, div),
        (Value::Int(7), Value::Int(30), Value::Int(3))
    );
}

#[test]
fn test_execute_div_by_zero() {
    let error = run(
        vec![Op::PushInt(10), Op::PushInt(0), Op::Div, Op::RetValue],
        0,
        0,
        vec![],
        vec![],
    )
    .unwrap_err();
    assert!(matches!(error, RuntimeError::DivisionByZero));
}

#[test]
fn test_execute_compare() {
    assert_eq!(
        run(
            vec![Op::PushInt(1), Op::PushInt(2), Op::Lt, Op::RetValue],
            0,
            0,
            vec![],
            vec![]
        )
        .unwrap(),
        Value::Bool(true)
    );
}

#[test]
fn test_execute_branch_taken() {
    let ops = vec![
        Op::PushBool(true),
        Op::JumpIfFalse(4),
        Op::PushInt(1),
        Op::Jump(5),
        Op::PushInt(2),
        Op::RetValue,
    ];
    assert_eq!(run(ops, 0, 0, vec![], vec![]).unwrap(), Value::Int(1));
}

#[test]
fn test_execute_branch_not_taken() {
    let ops = vec![
        Op::PushBool(false),
        Op::JumpIfFalse(4),
        Op::PushInt(1),
        Op::Jump(5),
        Op::PushInt(2),
        Op::RetValue,
    ];
    assert_eq!(run(ops, 0, 0, vec![], vec![]).unwrap(), Value::Int(2));
}

#[test]
fn test_execute_while_loop() {
    let ops = vec![
        Op::PushInt(0),
        Op::StoreLocal(0),
        Op::LoadLocal(0),
        Op::PushInt(5),
        Op::Lt,
        Op::JumpIfFalse(13),
        Op::LoadLocal(0),
        Op::PushInt(1),
        Op::Add,
        Op::StoreLocal(0),
        Op::Jump(2),
        Op::PushInt(5),
        Op::PushInt(7),
        Op::LoadLocal(0),
        Op::RetValue,
    ];
    assert_eq!(run(ops, 1, 0, vec![], vec![]).unwrap(), Value::Int(5));
}

#[test]
fn test_execute_arg_passing() {
    let ops = vec![Op::LoadArg(0), Op::LoadArg(1), Op::Add, Op::RetValue];
    assert_eq!(
        run(ops, 0, 2, vec![], vec![Value::Int(3), Value::Int(4)]).unwrap(),
        Value::Int(7)
    );
}

#[test]
fn test_execute_type_mismatch() {
    let error = run(
        vec![Op::PushInt(1), Op::PushBool(true), Op::Add, Op::RetValue],
        0,
        0,
        vec![],
        vec![],
    )
    .unwrap_err();
    assert!(matches!(error, RuntimeError::TypeMismatch { .. }));
}

#[test]
fn test_execute_string_concat() {
    let ops = vec![Op::PushString(0), Op::PushString(1), Op::Add, Op::RetValue];
    let constants = vec![
        Constant::String("hello".to_owned()),
        Constant::String(" world".to_owned()),
    ];
    assert_eq!(
        run(ops, 0, 0, constants, vec![]).unwrap(),
        Value::String(Rc::<str>::from("hello world"))
    );
}

#[test]
fn test_execute_ret_void() {
    assert_eq!(
        run(vec![Op::RetVoid], 0, 0, vec![], vec![]).unwrap(),
        Value::Null
    );
}

#[test]
fn test_execute_nop() {
    assert_eq!(
        run(
            vec![Op::Nop, Op::PushInt(1), Op::RetValue],
            0,
            0,
            vec![],
            vec![]
        )
        .unwrap(),
        Value::Int(1)
    );
}

#[test]
fn test_execute_dup() {
    assert_eq!(
        run(
            vec![Op::PushInt(7), Op::Dup, Op::Add, Op::RetValue],
            0,
            0,
            vec![],
            vec![]
        )
        .unwrap(),
        Value::Int(14)
    );
}

#[test]
fn test_execute_pop() {
    assert_eq!(
        run(
            vec![Op::PushInt(1), Op::PushInt(2), Op::Pop, Op::RetValue],
            0,
            0,
            vec![],
            vec![]
        )
        .unwrap(),
        Value::Int(1)
    );
}

fn make_chunk(name: &str, ops: Vec<Op>, arg_count: u16, return_kind: ReturnKind) -> Chunk {
    Chunk {
        id: 0,
        name: name.to_owned(),
        ops,
        constants: Vec::new(),
        locals: Vec::new(),
        arg_count,
        return_kind,
        kind: ChunkKind::Method,
        max_stack: 0,
        is_static: true,
        exception_table: Vec::new(),
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
    }
}

fn make_program(
    chunks: Vec<Chunk>,
    mut types: Vec<LirTypeInfo>,
    fields: Vec<LirField>,
    methods: Vec<LirMethod>,
) -> Program {
    if types.is_empty() && (!fields.is_empty() || !methods.is_empty()) {
        types.push(LirTypeInfo {
            name: "Test".to_owned(),
            short_name: "Test".to_owned(),
            parent: None,
            local_fields: Vec::new(),
            total_field_count: 0,
            vtable: Vec::new(),
            local_methods: Vec::new(),
            kind: LirTypeKind::Class,
            builtin_kind: None,
        });
    }
    Program {
        chunks,
        entry: None,
        types,
        fields,
        methods,
        host_functions: Vec::new(),
        extern_functions: Vec::new(),
        clr_methods: Vec::new(),
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        method_handles: Vec::new(),
        type_init_chunks: Vec::new(),
    }
}

fn run_program(program: &Program, entry: u32, args: Vec<Value>) -> Result<Value, RuntimeError> {
    let verified =
        verify(program).unwrap_or_else(|diags| panic!("verification failed: {diags:#?}"));
    Interpreter::new().execute_program(program, &verified, entry, args)
}

fn object_type(name: &str, total_field_count: u32) -> LirTypeInfo {
    LirTypeInfo {
        name: name.to_owned(),
        short_name: name.to_owned(),
        parent: None,
        local_fields: Vec::new(),
        total_field_count,
        vtable: Vec::new(),
        local_methods: Vec::new(),
        kind: LirTypeKind::Class,
        builtin_kind: None,
    }
}

fn lir_method(name: &str, chunk_idx: u32, arg_count: u16) -> LirMethod {
    LirMethod {
        name: name.to_owned(),
        declaring_type: 0,
        chunk_idx,
        is_static: true,
        is_ctor: false,
        is_dtor: false,
        arg_count,
        slot: None,
        param_tys: Vec::new(),
        return_ty: Some(ValueType::Int),
        host_fn_idx: None,
    }
}

#[test]
fn test_execute_newobj() {
    let program = make_program(
        vec![make_chunk(
            "C.New",
            vec![Op::NewObj(0), Op::RetValue],
            0,
            ReturnKind::Value,
        )],
        vec![object_type("C", 2)],
        Vec::new(),
        Vec::new(),
    );
    let value = run_program(&program, 0, vec![]).unwrap();
    let Value::Object(object) = value else {
        panic!("expected object");
    };
    assert_eq!(object.type_idx, 0);
    assert_eq!(object.fields.borrow().len(), 2);
    assert!(object.fields.borrow().iter().all(Value::is_null));
}

#[test]
fn test_execute_loadfield() {
    let fields = vec![LirField {
        name: "x".to_owned(),
        ty: ValueType::Int,
        declaring_type: 0,
        is_static: false,
        local_slot: 0,
    }];
    let program = make_program(
        vec![make_chunk(
            "C.F",
            vec![
                Op::NewObj(0),
                Op::Dup,
                Op::PushInt(42),
                Op::StoreField(0),
                Op::RetValue,
            ],
            0,
            ReturnKind::Value,
        )],
        vec![object_type("C", 1)],
        fields,
        Vec::new(),
    );
    let Value::Object(object) = run_program(&program, 0, vec![]).unwrap() else {
        panic!("expected object");
    };
    assert_eq!(object.fields.borrow()[0], Value::Int(42));
}

#[test]
fn test_execute_storefield_loadfield() {
    let fields = (0..2)
        .map(|index| LirField {
            name: format!("f{index}"),
            ty: ValueType::Int,
            declaring_type: 0,
            is_static: false,
            local_slot: index,
        })
        .collect();
    let program = make_program(
        vec![make_chunk(
            "C.F",
            vec![
                Op::NewObj(0),
                Op::Dup,
                Op::PushInt(7),
                Op::StoreField(1),
                Op::LoadField(1),
                Op::RetValue,
            ],
            0,
            ReturnKind::Value,
        )],
        vec![object_type("C", 2)],
        fields,
        Vec::new(),
    );
    assert_eq!(run_program(&program, 0, vec![]).unwrap(), Value::Int(7));
}

#[test]
fn test_execute_call_static() {
    let program = make_program(
        vec![
            make_chunk(
                "C.F",
                vec![Op::PushInt(42), Op::RetValue],
                0,
                ReturnKind::Value,
            ),
            make_chunk("C.G", vec![Op::Call(0), Op::RetValue], 0, ReturnKind::Value),
        ],
        Vec::new(),
        Vec::new(),
        vec![lir_method("C.F", 0, 0)],
    );
    assert_eq!(run_program(&program, 1, vec![]).unwrap(), Value::Int(42));
}

#[test]
fn test_execute_call_with_args() {
    let program = make_program(
        vec![
            make_chunk(
                "C.Add",
                vec![Op::LoadArg(0), Op::LoadArg(1), Op::Add, Op::RetValue],
                2,
                ReturnKind::Value,
            ),
            make_chunk(
                "C.G",
                vec![Op::PushInt(3), Op::PushInt(4), Op::Call(0), Op::RetValue],
                0,
                ReturnKind::Value,
            ),
        ],
        Vec::new(),
        Vec::new(),
        vec![lir_method("C.Add", 0, 2)],
    );
    assert_eq!(run_program(&program, 1, vec![]).unwrap(), Value::Int(7));
}

#[test]
fn test_execute_call_virtual_unimplemented() {
    let program = make_program(
        vec![make_chunk(
            "C.G",
            vec![Op::CallVirtual(0), Op::RetValue],
            0,
            ReturnKind::Value,
        )],
        Vec::new(),
        Vec::new(),
        vec![lir_method("C.F", 0, 0)],
    );
    assert!(matches!(
        run_program(&program, 0, vec![]),
        Err(RuntimeError::CallVirtualUnimplemented(_))
    ));
}

#[test]
fn test_execute_not_an_object() {
    let program = make_program(
        vec![make_chunk(
            "C.F",
            vec![Op::PushInt(1), Op::LoadField(0), Op::RetValue],
            0,
            ReturnKind::Value,
        )],
        vec![object_type("C", 1)],
        vec![LirField {
            name: "x".to_owned(),
            ty: ValueType::Int,
            declaring_type: 0,
            is_static: false,
            local_slot: 0,
        }],
        Vec::new(),
    );
    assert!(matches!(
        run_program(&program, 0, vec![]),
        Err(RuntimeError::NotAnObject { .. })
    ));
}

#[test]
fn test_execute_invalid_method_idx() {
    let mut program = make_program(
        vec![make_chunk(
            "C.G",
            vec![Op::Call(5), Op::RetValue],
            0,
            ReturnKind::Value,
        )],
        Vec::new(),
        Vec::new(),
        (0..6).map(|_| lir_method("C.F", 0, 0)).collect(),
    );
    let verified = verify(&program).unwrap();
    program.methods.clear();
    assert!(matches!(
        Interpreter::new().execute_program(&program, &verified, 0, vec![]),
        Err(RuntimeError::InvalidMethodIdx(5))
    ));
}

fn named_type(name: &str, parent: Option<u32>) -> LirTypeInfo {
    LirTypeInfo {
        name: name.to_owned(),
        short_name: name.to_owned(),
        parent,
        local_fields: Vec::new(),
        total_field_count: 0,
        vtable: Vec::new(),
        kind: LirTypeKind::Class,
        local_methods: Vec::new(),
        builtin_kind: None,
    }
}

fn cast_program(ops: Vec<Op>) -> Program {
    make_program(
        vec![make_chunk("C.F", ops, 0, ReturnKind::Value)],
        vec![named_type("A", None), named_type("B", Some(0))],
        Vec::new(),
        Vec::new(),
    )
}

#[test]
fn test_execute_tostring_int() {
    let program = make_program(
        vec![make_chunk(
            "C.F",
            vec![Op::PushInt(42), Op::ToString, Op::RetValue],
            0,
            ReturnKind::Value,
        )],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    assert_eq!(
        run_program(&program, 0, vec![]).unwrap(),
        Value::String("42".into())
    );
}

#[test]
fn test_execute_tostring_bool() {
    let program = make_program(
        vec![make_chunk(
            "C.F",
            vec![Op::PushBool(true), Op::ToString, Op::RetValue],
            0,
            ReturnKind::Value,
        )],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    assert_eq!(
        run_program(&program, 0, vec![]).unwrap(),
        Value::String("True".into())
    );
}

#[test]
fn test_execute_convert_int_to_long() {
    let program = make_program(
        vec![make_chunk(
            "C.F",
            vec![
                Op::PushInt(42),
                Op::Convert {
                    from: ValueType::Int,
                    to: ValueType::Long,
                },
                Op::RetValue,
            ],
            0,
            ReturnKind::Value,
        )],
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    assert_eq!(run_program(&program, 0, vec![]).unwrap(), Value::Long(42));
}

#[test]
fn test_execute_castclass_ok() {
    let program = cast_program(vec![Op::NewObj(1), Op::CastClass(0), Op::RetValue]);
    match run_program(&program, 0, vec![]).unwrap() {
        Value::Object(object) => assert_eq!(object.type_idx, 1),
        other => panic!("expected object, got {other:?}"),
    }
}

#[test]
fn test_execute_castclass_fail() {
    let program = cast_program(vec![Op::NewObj(0), Op::CastClass(1), Op::RetValue]);
    assert!(matches!(
        run_program(&program, 0, vec![]),
        Err(RuntimeError::InvalidCast {
            target_type_idx: 1,
            ..
        })
    ));
}

#[test]
fn test_execute_isinstance_true() {
    let program = cast_program(vec![Op::NewObj(1), Op::IsInstance(0), Op::RetValue]);
    assert_eq!(run_program(&program, 0, vec![]).unwrap(), Value::Bool(true));
}

#[test]
fn test_execute_isinstance_false() {
    let program = cast_program(vec![Op::NewObj(0), Op::IsInstance(1), Op::RetValue]);
    assert_eq!(
        run_program(&program, 0, vec![]).unwrap(),
        Value::Bool(false)
    );
}

#[test]
fn test_execute_asinstance_ok() {
    let program = cast_program(vec![Op::NewObj(1), Op::AsInstance(0), Op::RetValue]);
    assert!(matches!(
        run_program(&program, 0, vec![]).unwrap(),
        Value::Object(_)
    ));
}

#[test]
fn test_execute_asinstance_fail() {
    let program = cast_program(vec![Op::NewObj(0), Op::AsInstance(1), Op::RetValue]);
    assert_eq!(run_program(&program, 0, vec![]).unwrap(), Value::Null);
}

#[test]
fn test_execute_assertmsg() {
    let mut chunk = make_chunk(
        "C.F",
        vec![Op::PushString(0), Op::AssertMsg, Op::RetValue],
        0,
        ReturnKind::Value,
    );
    chunk.constants = vec![Constant::String("fail".to_owned())];
    let program = make_program(vec![chunk], Vec::new(), Vec::new(), Vec::new());
    assert!(matches!(
        run_program(&program, 0, vec![]),
        Err(RuntimeError::Exception { value: Value::String(message), .. }) if message.as_ref() == "fail"
    ));
}

#[test]
fn test_execute_load_store_static() {
    let program = make_program(
        vec![make_chunk(
            "C.F",
            vec![
                Op::PushInt(42),
                Op::StoreStaticField(0),
                Op::LoadStaticField(0),
                Op::RetValue,
            ],
            0,
            ReturnKind::Value,
        )],
        vec![object_type("C", 0)],
        vec![LirField {
            name: "s".to_owned(),
            ty: ValueType::Int,
            declaring_type: 0,
            is_static: true,
            local_slot: u32::MAX,
        }],
        Vec::new(),
    );
    assert_eq!(run_program(&program, 0, vec![]).unwrap(), Value::Int(42));
}

fn virtual_program() -> Program {
    let mut a = object_type("A", 0);
    a.vtable = vec![0];
    let mut b = object_type("B", 0);
    b.parent = Some(0);
    b.vtable = vec![1];
    let mut method_a = lir_method("A.F", 0, 0);
    method_a.is_static = false;
    method_a.slot = Some(0);
    let mut method_b = lir_method("B.F", 1, 0);
    method_b.is_static = false;
    method_b.slot = Some(0);
    make_program(
        vec![
            make_chunk(
                "A.F",
                vec![Op::PushInt(1), Op::RetValue],
                0,
                ReturnKind::Value,
            ),
            make_chunk(
                "B.F",
                vec![Op::PushInt(2), Op::RetValue],
                0,
                ReturnKind::Value,
            ),
            make_chunk(
                "Main",
                vec![Op::NewObj(1), Op::CallVirtual(0), Op::RetValue],
                0,
                ReturnKind::Value,
            ),
        ],
        vec![a, b],
        Vec::new(),
        vec![method_a, method_b],
    )
}

#[test]
fn test_execute_callvirtual_basic() {
    let program = virtual_program();
    assert_eq!(run_program(&program, 2, vec![]).unwrap(), Value::Int(2));
}

#[test]
fn test_execute_callvirtual_no_override() {
    let mut program = virtual_program();
    program.types[1].vtable = vec![0];
    assert_eq!(run_program(&program, 2, vec![]).unwrap(), Value::Int(1));
}
