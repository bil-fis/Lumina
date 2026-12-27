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
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(parse_diags.iter().all(|d| d.severity != Severity::Error));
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
    (program, lower_diags)
}

fn run_source(src: &str) -> Result<Value, RuntimeError> {
    let (program, _) = compile(src);
    let chunks = verify(&program).unwrap_or_else(|diags| panic!("verify failed: {diags:#?}"));
    execute(&program, &chunks, "C.F")
}

fn execute(program: &Program, chunks: &[VerifiedChunk], name: &str) -> Result<Value, RuntimeError> {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    Interpreter::new().execute_program(program, chunks, index as u32, vec![])
}

fn run_entry(src: &str, entry: &str) -> Result<Value, RuntimeError> {
    let (program, _) = compile(src);
    let chunks = verify(&program).unwrap_or_else(|diags| panic!("verify failed: {diags:#?}"));
    execute(&program, &chunks, entry)
}

fn trace_names(error: &RuntimeError) -> Vec<String> {
    match error {
        RuntimeError::Exception { trace, .. } => {
            trace.iter().map(|frame| frame.method_name.clone()).collect()
        }
        other => panic!("expected exception, got {other:?}"),
    }
}

#[test]
fn test_exception_trace_depth_1() {
    let error = run_entry("class P { static fn F() { throw \"x\"; } }", "P.F")
        .expect_err("should throw");
    assert_eq!(trace_names(&error), vec!["P.F"]);
}

#[test]
fn test_exception_trace_depth_4() {
    let src = "class P { static fn F() { A(); } static fn A() { B(); } static fn B() { C(); } static fn C() { throw \"x\"; } }";
    let error = run_entry(src, "P.F").expect_err("should throw");
    assert_eq!(trace_names(&error), vec!["P.F", "P.A", "P.B", "P.C"]);
}

#[test]
fn test_exception_trace_caught_drops_trace() {
    let src = "class P { static fn A() { throw \"x\"; } static fn F() -> int { try { A(); } catch (e: string) { return 1; } return 0; } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::Int(1));
}

#[test]
fn test_lower_throw_string() {
    assert!(matches!(
        run_source("class C { static fn F() { throw \"boom\"; } }"),
        Err(RuntimeError::Exception { value: Value::String(message), .. }) if message.as_ref() == "boom"
    ));
}

#[test]
fn test_lower_try_catch_string() {
    let src = "class C { static fn F() -> string { try { throw \"x\"; } catch (e: string) { return e; } } }";
    assert_eq!(run_source(src).unwrap(), Value::String("x".into()));
}

#[test]
fn test_lower_try_catch_class() {
    let src = "class E { } class C { static fn F() -> int { try { throw new E(); } catch (e: E) { return 1; } return 0; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(1));
}

#[test]
fn test_lower_try_catch_no_match() {
    let src = "class E { } class F2 { } class C { static fn F() -> int { try { throw new E(); } catch (e: F2) { return 1; } return 0; } }";
    assert!(matches!(
        run_source(src),
        Err(RuntimeError::Exception { value: Value::Object(_), .. })
    ));
}

#[test]
fn test_lower_try_finally_normal() {
    let src = "class C { static fn F() -> int { try { return 1; } finally { } } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(1));
}

#[test]
fn test_lower_try_finally_after_catch() {
    let src = "class C { static fn F() -> string { try { throw \"x\"; } catch (e: string) { return e; } finally { } } }";
    assert_eq!(run_source(src).unwrap(), Value::String("x".into()));
}

#[test]
fn test_lower_try_multiple_catches() {
    let src = "class E1 { } class E2 { } class C { static fn F() -> int { try { throw new E2(); } catch (e: E1) { return 1; } catch (e: E2) { return 2; } return 0; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(2));
}

#[test]
fn test_lower_nested_try() {
    let src = "class C { static fn F() -> string { try { try { throw \"a\"; } catch (e: string) { throw \"b\"; } } catch (e: string) { return e; } } }";
    assert_eq!(run_source(src).unwrap(), Value::String("b".into()));
}
