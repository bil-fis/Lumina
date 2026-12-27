use std::cell::RefCell;
use std::rc::Rc;

use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, ObjectInstance, RuntimeError, Value};
use lumina_sema::analyze;

fn compile(src: &str) -> (Program, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, lex_diags) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    let parse_errors: Vec<_> = parse_diags
        .iter()
        .chain(lex_diags.iter())
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(parse_errors.is_empty(), "parse errors: {parse_errors:#?}");

    let analyzed = analyze(&ast, &mut sm, None);
    let (program, lower_diags) = lower_program(
        &ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    let mut diags = lex_diags;
    diags.extend(parse_diags);
    diags.extend(analyzed.diags);
    diags.extend(lower_diags);
    (program, diags)
}

fn verified(program: &Program) -> Vec<VerifiedChunk> {
    verify(program).unwrap_or_else(|diags| panic!("verification failed: {diags:#?}"))
}

fn run(
    program: &Program,
    chunks: &[VerifiedChunk],
    name: &str,
    args: Vec<Value>,
) -> Result<Value, RuntimeError> {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    Interpreter::new().execute_program(program, chunks, index as u32, args)
}

fn run_source(body: &str) -> Result<Value, RuntimeError> {
    let src = format!("class C {{ static fn F() {{ {body} }} }}");
    let (program, _) = compile(&src);
    let chunks = verified(&program);
    run(&program, &chunks, "C.F", vec![])
}

fn object(program: &Program, suffix: &str) -> Value {
    let (index, info) = program
        .types
        .iter()
        .enumerate()
        .find(|(_, ty)| ty.name.ends_with(suffix))
        .unwrap_or_else(|| panic!("missing type {suffix}"));
    Value::Object(Rc::new(ObjectInstance {
        type_idx: index as u32,
        fields: RefCell::new(vec![Value::Null; info.total_field_count as usize]),
    }))
}

fn example_program() -> (Program, Vec<VerifiedChunk>) {
    let source = include_str!("../../../example.lu");
    let (program, _) = compile(source);
    let chunks = verified(&program);
    (program, chunks)
}

fn run_arity(
    program: &Program,
    chunks: &[VerifiedChunk],
    name: &str,
    arity: u16,
    args: Vec<Value>,
) -> Result<Value, RuntimeError> {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name && chunk.arg_count == arity)
        .unwrap_or_else(|| panic!("missing chunk {name}/{arity}"));
    Interpreter::new().execute_program(program, chunks, index as u32, args)
}

#[test]
fn test_lower_interpolated_simple() {
    assert_eq!(
        run_source("return $\"hello\";").unwrap(),
        Value::String("hello".into())
    );
}

#[test]
fn test_lower_interpolated_with_var() {
    assert_eq!(
        run_source("var int x = 42; return $\"x={x}\";").unwrap(),
        Value::String("x=42".into())
    );
}

#[test]
fn test_lower_interpolated_two_vars() {
    assert_eq!(
        run_source("var int a = 1; var int b = 2; return $\"{a}+{b}\";").unwrap(),
        Value::String("1+2".into())
    );
}

#[test]
fn test_lower_interpolated_bool() {
    assert_eq!(
        run_source("var bool b = true; return $\"{b}\";").unwrap(),
        Value::String("True".into())
    );
}

#[test]
fn test_lower_cast_int_to_long() {
    assert_eq!(
        run_source("var long x = (long)42; return x;").unwrap(),
        Value::Long(42)
    );
}

#[test]
fn test_lower_cast_int_to_double() {
    assert_eq!(
        run_source("var double d = (double)5; return d;").unwrap(),
        Value::Double(5.0)
    );
}

#[test]
fn test_lower_cast_float_to_int() {
    assert_eq!(
        run_source("var int i = (int)3.14f; return i;").unwrap(),
        Value::Int(3)
    );
}

#[test]
fn test_lower_is_instance() {
    let src = "class C { fn _init() { } static fn F() -> bool { var object o = new C(); return o is C; } }";
    let (program, _) = compile(src);
    let chunks = verified(&program);
    assert_eq!(
        run(&program, &chunks, "C.F", vec![]).unwrap(),
        Value::Bool(true)
    );
}

#[test]
fn test_lower_as_instance() {
    let src = "class C { fn _init() { } static fn F() -> object { var object o = new C(); var C c = o as C; return c; } }";
    let (program, _) = compile(src);
    let chunks = verified(&program);
    assert!(matches!(
        run(&program, &chunks, "C.F", vec![]).unwrap(),
        Value::Object(_)
    ));
}

#[test]
fn test_lower_sizeof() {
    assert_eq!(run_source("return sizeof(int);").unwrap(), Value::Int(4));
}

#[test]
fn test_lower_nameof() {
    assert_eq!(
        run_source("return nameof(SomePath);").unwrap(),
        Value::String("SomePath".into())
    );
}

#[test]
fn test_lower_assert_if_pass() {
    assert_eq!(
        run_source("assert if (1 == 2), \"never\"; return 1;").unwrap(),
        Value::Int(1)
    );
}

#[test]
fn test_lower_assert_if_fail() {
    assert!(matches!(
        run_source("assert if (1 == 1), \"fail\"; return 1;"),
        Err(RuntimeError::Exception { value: Value::String(message), .. }) if message.as_ref() == "fail"
    ));
}

#[test]
fn test_lower_assert_msg() {
    assert!(matches!(
        run_source("assert \"boom\"; return 1;"),
        Err(RuntimeError::Exception { value: Value::String(message), .. }) if message.as_ref() == "boom"
    ));
}

#[test]
fn test_example_lu_lowers_rect_serialize() {
    let (program, chunks) = example_program();
    let rect = object(&program, ".Rect");
    run_arity(
        &program,
        &chunks,
        "Rect._init",
        2,
        vec![rect.clone(), Value::Float(5.0), Value::Float(10.0)],
    )
    .unwrap();
    assert_eq!(
        run(&program, &chunks, "Rect.Serialize", vec![rect]).unwrap(),
        Value::String("Rect(5x10)".into())
    );
}

#[test]
fn test_example_lu_lowers_math_tests() {
    let (program, chunks) = example_program();
    let tests = object(&program, ".MathTests");
    run(&program, &chunks, "MathTests.TestAdd", vec![tests.clone()]).unwrap();
    run(&program, &chunks, "MathTests.TestMultiply", vec![tests]).unwrap();
}

#[test]
fn test_example_lu_phase4c_unsupported_unchanged() {
    let (_, chunks) = example_program();
    let names: Vec<_> = chunks.iter().map(|chunk| chunk.name.as_str()).collect();
    assert!(!names.contains(&"Program.Main"));
    assert!(!names.contains(&"Vector2.Length"));
    assert!(!names.contains(&"Helper.Use"));
}
