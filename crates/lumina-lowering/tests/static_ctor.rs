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
    let fid = sm.add("static_ctor.lu", src);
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
fn test_static_ctor_called_on_static_access() {
    let src = "class C { static var x: int = 0; static fn C() { C.x = 42; } static fn F() -> int { return C.x; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(42));
}

#[test]
fn test_static_ctor_called_once() {
    let src = "class C { static var x: int = 0; static fn C() { C.x = C.x + 1; } static fn F() -> int { var int a = C.x; var int b = C.x; return a + b; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(2));
}

#[test]
fn test_static_ctor_called_on_new() {
    let src = "class C { static var x: int = 0; static fn C() { C.x = 7; } fn _init() {} fn Read() -> int { return C.x; } static fn F() -> int { return new C().Read(); } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(7));
}

#[test]
fn test_static_ctor_after_field_init() {
    // Field initializer (x = 5) runs before the static ctor body (x = x + 1).
    let src = "class C { static var x: int = 5; static fn C() { C.x = C.x + 1; } static fn F() -> int { return C.x; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(6));
}
