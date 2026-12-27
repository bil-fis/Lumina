use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, RuntimeError, Value};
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

fn verify_program(program: &Program) -> Vec<VerifiedChunk> {
    verify(program).unwrap_or_else(|diags| panic!("verification failed: {diags:#?}"))
}

fn run_chunk(
    chunks: &[VerifiedChunk],
    chunk_name: &str,
    args: Vec<Value>,
) -> Result<Value, RuntimeError> {
    let chunk = chunks
        .iter()
        .find(|chunk| chunk.name == chunk_name)
        .unwrap_or_else(|| panic!("missing chunk {chunk_name}"));
    let args = if !chunk.is_static && args.len() == chunk.arg_count as usize {
        let mut with_this = vec![Value::Null];
        with_this.extend(args);
        with_this
    } else {
        args
    };
    Interpreter::new().execute(chunk, args)
}

fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|diagnostic| diagnostic.code == code)
}

fn in_class(body: &str) -> String {
    format!("class C {{ {body} }}")
}

fn run_source(src: &str, args: Vec<Value>) -> Result<Value, RuntimeError> {
    let (program, _) = compile(src);
    let chunks = verify_program(&program);
    run_chunk(&chunks, "C.F", args)
}

#[test]
fn test_if_then_taken() {
    let src = in_class("fn F(b: bool) -> int { if (b) { return 1; } return 2; }");
    assert_eq!(
        run_source(&src, vec![Value::Bool(true)]).unwrap(),
        Value::Int(1)
    );
}

#[test]
fn test_if_then_not_taken() {
    let src = in_class("fn F(b: bool) -> int { if (b) { return 1; } return 2; }");
    assert_eq!(
        run_source(&src, vec![Value::Bool(false)]).unwrap(),
        Value::Int(2)
    );
}

#[test]
fn test_if_else() {
    let src = in_class("fn F(b: bool) -> int { if (b) { return 1; } else { return 2; } }");
    assert_eq!(
        run_source(&src, vec![Value::Bool(true)]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(
        run_source(&src, vec![Value::Bool(false)]).unwrap(),
        Value::Int(2)
    );
}

#[test]
fn test_if_else_if_else() {
    let src = in_class(
        "fn F(n: int) -> int { if (n == 1) { return 10; } else if (n == 2) { return 20; } else { return 30; } }",
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(1)]).unwrap(),
        Value::Int(10)
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(2)]).unwrap(),
        Value::Int(20)
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(3)]).unwrap(),
        Value::Int(30)
    );
}

#[test]
fn test_while_basic() {
    let src = in_class("fn F() -> int { var int i = 0; while (i < 5) { i += 1; } return i; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(5));
}

#[test]
fn test_while_zero_iter() {
    let src = in_class("fn F() -> int { var int i = 0; while (i < 0) { i += 1; } return i; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(0));
}

#[test]
fn test_while_break() {
    let src = in_class(
        "fn F() -> int { var int i = 0; while (i < 10) { if (i == 3) { break; } i += 1; } return i; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(3));
}

#[test]
fn test_while_continue() {
    let src = in_class(
        "fn F() -> int { var int i = 0; var int sum = 0; while (i < 5) { i += 1; if (i == 3) { continue; } sum += i; } return sum; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(12));
}

#[test]
fn test_for_basic() {
    let src = in_class(
        "fn F() -> int { var int sum = 0; for (var int i = 0; i < 5; i += 1) { sum += i; } return sum; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(10));
}

#[test]
fn test_for_continue() {
    let src = in_class(
        "fn F() -> int { var int sum = 0; for (var int i = 0; i < 5; i += 1) { if (i == 2) { continue; } sum += i; } return sum; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(8));
}

#[test]
fn test_for_break() {
    let src = in_class(
        "fn F() -> int { var int sum = 0; for (var int i = 0; i < 10; i += 1) { if (i == 3) { break; } sum += i; } return sum; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(3));
}

#[test]
fn test_for_infinite_with_break() {
    let src = in_class(
        "fn F() -> int { var int i = 0; for (; ; ) { if (i >= 5) { break; } i += 1; } return i; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(5));
}

#[test]
fn test_nested_loops() {
    let src = in_class(
        "fn F() -> int { var int sum = 0; for (var int i = 0; i < 3; i += 1) { for (var int j = 0; j < 3; j += 1) { sum += 1; } } return sum; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(9));
}

#[test]
fn test_nested_loops_break_outer() {
    let src = in_class(
        "fn F() -> int { var int sum = 0; for (var int i = 0; i < 3; i += 1) { for (var int j = 0; j < 3; j += 1) { if (j == 1) { break; } sum += 1; } } return sum; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(3));
}

#[test]
fn test_switch_const_match() {
    let src = in_class(
        "fn F(n: int) -> int { switch (n) { case 0: return 100; case 1: return 200; default: return -1; } }",
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(0)]).unwrap(),
        Value::Int(100)
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(1)]).unwrap(),
        Value::Int(200)
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(5)]).unwrap(),
        Value::Int(-1)
    );
}

#[test]
fn test_switch_or_pattern() {
    let src = in_class(
        "fn F(n: int) -> int { switch (n) { case 1 | 2 | 3: return 10; default: return 0; } }",
    );
    for value in [1, 2, 3] {
        assert_eq!(
            run_source(&src, vec![Value::Int(value)]).unwrap(),
            Value::Int(10)
        );
    }
    assert_eq!(
        run_source(&src, vec![Value::Int(5)]).unwrap(),
        Value::Int(0)
    );
}

#[test]
fn test_switch_no_default() {
    let src = in_class(
        "fn F(n: int) -> int { switch (n) { case 0: return 1; case 1: return 2; } return 0; }",
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(0)]).unwrap(),
        Value::Int(1)
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(1)]).unwrap(),
        Value::Int(2)
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(5)]).unwrap(),
        Value::Int(0)
    );
}

#[test]
fn test_switch_when_guard() {
    let src = in_class(
        "fn F(n: int) -> int { switch (n) { case 0 when false: return 1; case 0: return 2; default: return 0; } }",
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(0)]).unwrap(),
        Value::Int(2)
    );
}

#[test]
fn test_switch_break() {
    let src = in_class(
        "fn F(n: int) -> int { var int r = 0; switch (n) { case 0: r = 100; break; default: r = 200; } return r; }",
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(0)]).unwrap(),
        Value::Int(100)
    );
    assert_eq!(
        run_source(&src, vec![Value::Int(5)]).unwrap(),
        Value::Int(200)
    );
}

#[test]
fn test_switch_nested_in_loop_continue() {
    let src = in_class(
        "fn F() -> int { var int sum = 0; for (var int i = 0; i < 3; i += 1) { switch (i) { case 1: continue; default: sum += i; } } return sum; }",
    );
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(2));
}

#[test]
fn test_forin_supported() {
    let src =
        in_class("fn F() -> int { var Array<int> a = []; for (var int x in a) { } return 0; }");
    let (program, diags) = compile(&src);
    assert!(!has_code(&diags, "LUM0700"));
    assert!(program.chunks.iter().any(|chunk| chunk.name == "C.F"));
}

#[test]
fn test_switch_type_pattern_supported() {
    // S4a: primitive type patterns lower to IsPrimitive; chunks are generated.
    let src = in_class(
        "fn F(o: object) -> int { switch (o) { case int n: return 1; default: return 0; } }",
    );
    let (program, diags) = compile(&src);
    assert!(
        !has_code(&diags, "LUM0700"),
        "unexpected LUM0700: {diags:#?}"
    );
    assert!(!program.chunks.is_empty());
}

#[test]
fn test_example_lu_lowers_clamp() {
    let source = include_str!("../../../example.lu");
    let (program, _) = compile(source);
    let chunks = verify_program(&program);
    assert_eq!(
        run_chunk(
            &chunks,
            "Rect.Clamp",
            vec![Value::Float(0.5), Value::Float(1.0), Value::Float(2.0)]
        )
        .unwrap(),
        Value::Float(1.0)
    );
    assert_eq!(
        run_chunk(
            &chunks,
            "Rect.Clamp",
            vec![Value::Float(1.5), Value::Float(1.0), Value::Float(2.0)]
        )
        .unwrap(),
        Value::Float(1.5)
    );
    assert_eq!(
        run_chunk(
            &chunks,
            "Rect.Clamp",
            vec![Value::Float(3.0), Value::Float(1.0), Value::Float(2.0)]
        )
        .unwrap(),
        Value::Float(2.0)
    );
}
