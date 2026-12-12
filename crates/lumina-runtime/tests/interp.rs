use std::rc::Rc;

use lumina_lir::{verify, Chunk, ChunkKind, Constant, Op, Program, ReturnKind, ValueType};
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
    };
    let program = Program {
        chunks: vec![chunk],
        entry: Some(0),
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
