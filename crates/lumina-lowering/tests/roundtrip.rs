use lumina_diag::SourceMap;
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{deserialize_program, serialize_program};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{value_eq, Interpreter, Value};
use lumina_sema::analyze;
use lumina_stdlib::{host_fns, inject_builtins};

fn compile(src: &str) -> lumina_lir::Program {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).expect("preprocess should succeed");
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, _) = parse_source_file(tokens, fid, &sm);
    let analyzed = analyze(&ast, &mut sm, Some(inject_builtins));
    let (program, _) = lower_program(
        &ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    program
}

fn roundtrip(program: &lumina_lir::Program) -> lumina_lir::Program {
    let blob = serialize_program(program).expect("serialize should succeed");
    deserialize_program(&blob).expect("deserialize should succeed")
}

fn run(program: &lumina_lir::Program, chunk_name: &str, args: Vec<Value>) -> Value {
    let verified = lumina_lir::verify(program).unwrap_or_else(|d| panic!("verify failed: {d:#?}"));
    let index = verified
        .iter()
        .position(|c| c.name == chunk_name)
        .unwrap_or_else(|| panic!("missing chunk {chunk_name}"));
    let mut interp = Interpreter::new();
    interp.register_host_fns(host_fns());
    interp
        .execute_program(program, &verified, index as u32, args)
        .unwrap_or_else(|e| panic!("{chunk_name}: {e}"))
}

fn assert_same(src: &str, chunk: &str, args: Vec<Value>) {
    let original = compile(src);
    let decoded = roundtrip(&original);
    let a = run(&original, chunk, args.clone());
    let b = run(&decoded, chunk, args);
    assert!(value_eq(&a, &b), "result mismatch: {a:?} vs {b:?}");
}

#[test]
fn test_roundtrip_hello() {
    assert_same(
        "class P { static fn F() -> int { return 42; } }",
        "P.F",
        vec![],
    );
}

#[test]
fn test_roundtrip_arithmetic() {
    assert_same(
        "class P { static fn F() -> int { var int x = 3 + 4 * 2; return x - 1; } }",
        "P.F",
        vec![],
    );
}

#[test]
fn test_roundtrip_collections() {
    assert_same(
        "import Lumina.Generic; class P { static fn F() -> int { var List<int> l = new List<int>(); l.Add(10); l.Add(20); return l[1]; } }",
        "P.F",
        vec![],
    );
}

#[test]
fn test_roundtrip_switch() {
    assert_same(
        "class P { static fn F(o: Object) -> int { switch (o) { case int n when n > 10: return 1; case int n: return 2; default: return 0; } } }",
        "P.F",
        vec![Value::Int(20)],
    );
}

#[test]
fn test_roundtrip_host_call() {
    assert_same(
        "import Text; class P { static fn F() -> string { return Text.Upper(\"hi\"); } }",
        "P.F",
        vec![],
    );
}

#[test]
fn test_roundtrip_example_lu_chunks() {
    let src = include_str!("../../../example.lu");
    let original = compile(src);
    let decoded = roundtrip(&original);
    let a = run(&original, "Program.StaticAdd", vec![Value::Int(3), Value::Int(4)]);
    let b = run(&decoded, "Program.StaticAdd", vec![Value::Int(3), Value::Int(4)]);
    assert!(value_eq(&a, &b), "StaticAdd mismatch: {a:?} vs {b:?}");
    // All chunks survive serialization with identical metadata.
    assert_eq!(original.chunks.len(), decoded.chunks.len());
    for (before, after) in original.chunks.iter().zip(decoded.chunks.iter()) {
        assert_eq!(before.name, after.name);
        assert_eq!(before.ops, after.ops);
    }
}
