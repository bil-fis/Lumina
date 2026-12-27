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
    let fid = sm.add("nullcond.lu", src);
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
fn test_null_cond_member_null() {
    let src = "class C { static fn F() -> int? { var string? s = null; return s?.Length; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Null);
}

#[test]
fn test_null_cond_member_non_null() {
    let src = "class C { static fn F() -> int? { var string? s = \"abc\"; return s?.Length; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(3));
}

#[test]
fn test_null_cond_member_on_reference() {
    let src = "class C { static var n: int = 0; static fn F() -> int? { C.n = 0; var C? c = new C(); return c?.n; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(0));
}

#[test]
fn test_null_cond_member_instance_field() {
    let src = "class C { var x: int; fn _init() { this.x = 5; } static fn F() -> int? { var C? c = new C(); return c?.x; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(5));
}
