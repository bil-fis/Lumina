use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, RuntimeError, Value};
use lumina_sema::analyze;
use lumina_stdlib::{host_fns, inject_builtins};

fn compile(src: &str) -> (Program, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("exceptions.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(parse_diags.iter().all(|d| d.severity != Severity::Error));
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
    (program, lower_diags)
}

fn run_entry(src: &str, entry: &str) -> Result<Value, RuntimeError> {
    let (program, diags) = compile(src);
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "lowering diags: {diags:#?}"
    );
    let chunks: Vec<VerifiedChunk> =
        verify(&program).unwrap_or_else(|errors| panic!("verify failed: {errors:#?}"));
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == entry)
        .unwrap_or_else(|| panic!("missing chunk {entry}"));
    let mut interp = Interpreter::new();
    interp.register_host_fns(host_fns());
    interp.execute_program(&program, &chunks, index as u32, vec![])
}

#[test]
fn test_throw_catch_message() {
    let src = "class P { static fn F() -> string { try { throw new LuminaException(\"custom error\"); } catch (e: LuminaException) { return e.Message; } return \"\"; } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("custom error".into()));
}

#[test]
fn test_exception_default_message() {
    let src = "class P { static fn F() -> string { try { throw new Exception(); } catch (e: Exception) { return e.Message; } return \"\"; } }";
    match run_entry(src, "P.F").unwrap() {
        Value::String(text) => assert!(!text.is_empty()),
        other => panic!("expected string, got {other:?}"),
    }
}

#[test]
fn test_catch_base_exception() {
    let src = "class P { static fn F() -> string { try { throw new LuminaException(\"sub\"); } catch (e: Exception) { return e.Message; } return \"\"; } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("sub".into()));
}

#[test]
fn test_divide_by_zero_exception() {
    let src = "class P { static fn F() -> string { try { throw new DivideByZeroException(\"div0\"); } catch (e: DivideByZeroException) { return e.Message; } return \"\"; } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("div0".into()));
}

#[test]
fn test_null_reference_exception() {
    let src = "class P { static fn F() -> string { try { throw new NullReferenceException(\"nullref\"); } catch (e: NullReferenceException) { return e.Message; } return \"\"; } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("nullref".into()));
}

#[test]
fn test_assertion_error() {
    let src = "class P { static fn F() -> string { try { throw new AssertionError(\"assert\"); } catch (e: AssertionError) { return e.Message; } return \"\"; } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("assert".into()));
}
