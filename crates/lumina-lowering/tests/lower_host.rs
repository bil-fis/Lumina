use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Op, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, Value};
use lumina_sema::analyze;
use lumina_stdlib::{host_fns, inject_builtins};

fn compile(src: &str) -> (Program, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).expect("preprocess should succeed");
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(
        parse_diags.iter().all(|d| d.severity != Severity::Error),
        "parse errors: {parse_diags:#?}"
    );
    let analyzed = analyze(&ast, &mut sm, Some(inject_builtins));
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
    let mut diags = parse_diags;
    diags.extend(analyzed.diags);
    diags.extend(lower_diags);
    (program, diags)
}

fn verify_program(program: &Program) -> Vec<VerifiedChunk> {
    verify(program).unwrap_or_else(|diags| panic!("verify failed: {diags:#?}"))
}

fn run(program: &Program, chunks: &[VerifiedChunk], name: &str) -> Value {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    let mut interp = Interpreter::new();
    interp.register_host_fns(host_fns());
    interp
        .execute_program(program, chunks, index as u32, vec![])
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn assert_no_errors(diags: &[Diagnostic]) {
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "diagnostics: {diags:#?}"
    );
}

#[test]
fn test_lower_host_call_console() {
    let src = "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let main = program
        .chunks
        .iter()
        .find(|chunk| chunk.name == "P.Main")
        .expect("P.Main chunk");
    assert!(
        main.ops.iter().any(|op| matches!(op, Op::CallHost(_))),
        "Console.WriteLine should lower to CallHost"
    );
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.Main"), Value::Int(0));
}

#[test]
fn test_lower_host_call_math() {
    let src = "class P { static fn Main() -> int { var double x = Math.Sqrt(16.0); return (int)x; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.Main"), Value::Int(4));
}

#[test]
fn test_lower_host_call_string() {
    let src = "class P { static fn Main() -> int { var string s = \"abc\"; return s.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.Main"), Value::Int(3));
}

#[test]
fn test_lower_string_toupper() {
    let src = "class P { static fn F() -> string { var string s = \"abc\"; return s.ToUpper(); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run(&program, &chunks, "P.F"),
        Value::String("ABC".into())
    );
}

#[test]
fn test_lower_string_tolower() {
    let src = "class P { static fn F() -> string { var string s = \"AbC\"; return s.ToLower(); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run(&program, &chunks, "P.F"),
        Value::String("abc".into())
    );
}

#[test]
fn test_lower_string_substring() {
    let src = "class P { static fn F() -> string { var string s = \"abcdef\"; return s.Substring(2, 3); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run(&program, &chunks, "P.F"),
        Value::String("cde".into())
    );
}

#[test]
fn test_lower_string_concat_static() {
    let src = "class P { static fn F() -> string { return String.Concat(\"a\", \"b\"); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run(&program, &chunks, "P.F"),
        Value::String("ab".into())
    );
}

#[test]
fn test_lower_string_length_unchanged() {
    let src = "class P { static fn F() -> int { var string s = \"héllo\"; return s.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(5));
}

