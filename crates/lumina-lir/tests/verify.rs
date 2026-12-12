use lumina_diag::Diagnostic;
use lumina_lir::{verify, Chunk, ChunkKind, Constant, Op, Program, ReturnKind, ValueType};

fn program(ops: Vec<Op>) -> Program {
    Program {
        chunks: vec![chunk(ops, Vec::new(), 0, Vec::new())],
        entry: Some(0),
    }
}

fn chunk(ops: Vec<Op>, locals: Vec<ValueType>, arg_count: u16, constants: Vec<Constant>) -> Chunk {
    Chunk {
        id: 0,
        name: "test".to_owned(),
        ops,
        constants,
        locals: locals
            .into_iter()
            .enumerate()
            .map(|(index, ty)| lumina_lir::LocalSlot {
                name: format!("local{index}"),
                ty,
            })
            .collect(),
        arg_count,
        return_kind: ReturnKind::Value,
        kind: ChunkKind::Method,
        max_stack: 0,
    }
}

fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|diagnostic| diagnostic.code == code)
}

#[test]
fn test_verify_simple_chunk() {
    let verified = verify(&program(vec![
        Op::PushInt(1),
        Op::PushInt(2),
        Op::Add,
        Op::RetValue,
    ]))
    .expect("chunk should verify");
    assert_eq!(verified[0].max_stack, 2);
}

#[test]
fn test_verify_stack_underflow() {
    let diags = verify(&program(vec![Op::Add, Op::RetValue])).unwrap_err();
    assert!(has_code(&diags, "LUM0602"));
}

#[test]
fn test_verify_jump_out_of_bounds() {
    let diags = verify(&program(vec![Op::Jump(100)])).unwrap_err();
    assert!(has_code(&diags, "LUM0600"));
}

#[test]
fn test_verify_local_index() {
    let mut program = program(vec![Op::LoadLocal(5), Op::RetValue]);
    program.chunks[0].locals = Vec::new();
    let diags = verify(&program).unwrap_err();
    assert!(has_code(&diags, "LUM0603"));
}

#[test]
fn test_verify_arg_index() {
    let mut program = program(vec![Op::LoadArg(5), Op::RetValue]);
    program.chunks[0].arg_count = 2;
    let diags = verify(&program).unwrap_err();
    assert!(has_code(&diags, "LUM0604"));
}

#[test]
fn test_verify_constant_index() {
    let diags = verify(&program(vec![Op::PushString(5), Op::RetValue])).unwrap_err();
    assert!(has_code(&diags, "LUM0605"));
}

#[test]
fn test_verify_branch_depth_consistency() {
    let diags = verify(&program(vec![
        Op::PushBool(true),
        Op::JumpIfFalse(4),
        Op::PushInt(1),
        Op::Jump(5),
        Op::Nop,
        Op::PushInt(2),
        Op::Add,
        Op::RetValue,
    ]))
    .unwrap_err();
    assert!(has_code(&diags, "LUM0601"));
}

#[test]
fn test_verify_switch() {
    let verified = verify(&program(vec![
        Op::PushInt(0),
        Op::Switch(vec![2, 4]),
        Op::PushInt(10),
        Op::RetValue,
        Op::PushInt(20),
        Op::RetValue,
    ]))
    .expect("switch chunk should verify");
    assert_eq!(verified[0].max_stack, 1);
}

#[test]
fn test_max_stack_computed() {
    let verified = verify(&program(vec![
        Op::PushInt(1),
        Op::PushInt(2),
        Op::PushInt(3),
        Op::Add,
        Op::Add,
        Op::RetValue,
    ]))
    .expect("chunk should verify");
    assert_eq!(verified[0].max_stack, 3);
}
