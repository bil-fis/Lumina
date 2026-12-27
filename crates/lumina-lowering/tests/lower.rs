use std::rc::Rc;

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
fn test_lower_int_literal() {
    let src = in_class("fn F() -> int { return 42; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(42));
}

#[test]
fn test_lower_arith_add() {
    let src = in_class("fn F() -> int { return 1 + 2; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(3));
}

#[test]
fn test_lower_arith_precedence() {
    let src = in_class("fn F() -> int { return 1 + 2 * 3; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(7));
}

#[test]
fn test_lower_arith_div() {
    let src = in_class("fn F() -> int { return 10 / 3; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(3));
}

#[test]
fn test_lower_arith_rem() {
    let src = in_class("fn F() -> int { return 10 % 3; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(1));
}

#[test]
fn test_lower_neg() {
    let src = in_class("fn F() -> int { return -5; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(-5));
}

#[test]
fn test_lower_comparison() {
    let src = in_class("fn F() -> bool { return 1 < 2; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Bool(true));
}

#[test]
fn test_lower_long_promotion() {
    let src = in_class("fn F() -> long { return 1 + 2L; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Long(3));
}

#[test]
fn test_lower_string_concat() {
    let src = in_class("fn F() -> string { return \"a\" + \"b\"; }");
    assert_eq!(
        run_source(&src, vec![]).unwrap(),
        Value::String(Rc::<str>::from("ab"))
    );
}

#[test]
fn test_lower_string_verbatim() {
    let src = in_class("fn F() -> string { return @\"C:\\x\"; }");
    assert_eq!(
        run_source(&src, vec![]).unwrap(),
        Value::String(Rc::<str>::from("C:\\x"))
    );
}

#[test]
fn test_lower_local_var() {
    let src = in_class("fn F() -> int { var int x = 5; return x; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(5));
}

#[test]
fn test_lower_local_assign() {
    let src = in_class("fn F() -> int { var int x = 0; x = 5; return x; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(5));
}

#[test]
fn test_lower_local_addassign() {
    let src = in_class("fn F() -> int { var int x = 1; x += 2; return x; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(3));
}

#[test]
fn test_lower_var_shadowing() {
    let src = in_class("fn F() -> int { var int x = 1; { var int x = 2; return x; } }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(2));
}

#[test]
fn test_lower_var_no_init_error() {
    let src = in_class("fn F() -> int { var int x; return x; }");
    let (_, diags) = compile(&src);
    assert!(has_code(&diags, "LUM0700"));
}

#[test]
fn test_lower_logand_true() {
    let src = in_class("fn F() -> bool { return true && false; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Bool(false));
}

#[test]
fn test_lower_logand_short_circuit() {
    let src = in_class("fn F() -> bool { return false && (1 / 0 == 0); }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Bool(false));
}

#[test]
fn test_lower_logor_short_circuit() {
    let src = in_class("fn F() -> bool { return true || (1 / 0 == 0); }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Bool(true));
}

#[test]
fn test_lower_ternary_taken() {
    let src = in_class("fn F() -> int { return (true) ? 1 : 2; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(1));
}

#[test]
fn test_lower_ternary_not_taken() {
    let src = in_class("fn F() -> int { return (false) ? 1 : 2; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(2));
}

#[test]
fn test_lower_ternary_short_circuit() {
    let src = in_class("fn F() -> int { return (true) ? 1 : 1 / 0; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(1));
}

#[test]
fn test_lower_null_coalesce_not_null() {
    let src = in_class("fn F(x: int?) -> int { return x ?? 0; }");
    assert_eq!(
        run_source(&src, vec![Value::Int(5)]).unwrap(),
        Value::Int(5)
    );
}

#[test]
fn test_lower_null_coalesce_null() {
    let src = in_class("fn F(x: int?) -> int { return x ?? 0; }");
    assert_eq!(run_source(&src, vec![Value::Null]).unwrap(), Value::Int(0));
}

#[test]
fn test_lower_null_coalesce_assign() {
    let src = in_class("fn F() -> int { var int? x = null; x ??= 7; return x ?? 0; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(7));
}

#[test]
fn test_lower_bitand() {
    let src = in_class("fn F() -> int { return 0xF0 & 0x0F; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(0));
}

#[test]
fn test_lower_shl() {
    let src = in_class("fn F() -> int { return 1 << 4; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(16));
}

#[test]
fn test_lower_preincrement() {
    let src = in_class("fn F() -> int { var int x = 5; var int y = ++x; return y; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(6));
}

#[test]
fn test_lower_postincrement() {
    let src = in_class("fn F() -> int { var int x = 5; var int y = x++; return y; }");
    assert_eq!(run_source(&src, vec![]).unwrap(), Value::Int(5));
}

#[test]
fn test_lower_args() {
    let src = in_class("fn Add(a: int, b: int) -> int { return a + b; }");
    let (program, _) = compile(&src);
    let chunks = verify_program(&program);
    assert_eq!(
        run_chunk(&chunks, "C.Add", vec![Value::Int(3), Value::Int(4)]).unwrap(),
        Value::Int(7)
    );
}

#[test]
fn test_lower_call_unsupported() {
    let src = in_class("fn F() -> int { return this.G(); }");
    let (program, diags) = compile(&src);
    assert!(has_code(&diags, "LUM0700"));
    assert!(!program.chunks.iter().any(|chunk| chunk.name == "C.F"));
}

#[test]
fn test_lower_interpolated_supported() {
    let src = in_class("fn F() -> string { return $\"x\"; }");
    let (program, diags) = compile(&src);
    assert!(!has_code(&diags, "LUM0700"));
    assert!(program.chunks.iter().any(|chunk| chunk.name == "C.F"));
}

#[test]
fn test_lower_if_supported() {
    let src = in_class("fn F() -> int { if (true) { return 1; } return 0; }");
    let (program, diags) = compile(&src);
    assert!(!has_code(&diags, "LUM0700"));
    assert!(program.chunks.iter().any(|chunk| chunk.name == "C.F"));
}

#[test]
fn test_lower_array_lit_supported() {
    let src = in_class("fn F() { var Array<int> a = [1, 2]; }");
    let (program, diags) = compile(&src);
    assert!(!has_code(&diags, "LUM0700"));
    assert!(program.chunks.iter().any(|chunk| chunk.name == "C.F"));
}

#[test]
fn test_lower_mixed_success() {
    let src = in_class("fn A() -> int { return 1; } fn B() -> int { return this.A(); }");
    let (program, diags) = compile(&src);
    assert!(!has_code(&diags, "LUM0700"));
    assert!(program.chunks.iter().any(|chunk| chunk.name == "C.A"));
    assert!(program.chunks.iter().any(|chunk| chunk.name == "C.B"));
}

#[test]
fn test_example_lu_lowers_static_add() {
    let source = include_str!("../../../example.lu");
    let (program, _) = compile(source);
    let chunks = verify_program(&program);
    assert!(chunks.iter().any(|chunk| chunk.name == "Program.StaticAdd"));
    assert_eq!(
        run_chunk(
            &chunks,
            "Program.StaticAdd",
            vec![Value::Int(3), Value::Int(4)]
        )
        .unwrap(),
        Value::Int(7)
    );
}
