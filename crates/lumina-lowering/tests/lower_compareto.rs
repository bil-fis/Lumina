use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, Value};
use lumina_sema::analyze;
use lumina_stdlib::{host_fns, inject_builtins};

fn run_entry(src: &str, entry: &str) -> Result<Value, lumina_runtime::RuntimeError> {
    let mut sm = SourceMap::new();
    let fid = sm.add("compareto.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(parse_diags.iter().all(|d| d.severity != Severity::Error));
    let analyzed = analyze(&ast, &mut sm, Some(inject_builtins));
    let (program, diags): (Program, Vec<Diagnostic>) = lower_program(
        &ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    assert!(diags.iter().all(|d| d.severity != Severity::Error), "diags: {diags:#?}");
    let chunks: Vec<VerifiedChunk> = verify(&program).unwrap();
    let index = chunks.iter().position(|c| c.name == entry).unwrap();
    let mut interp = Interpreter::new();
    interp.register_host_fns(host_fns());
    interp.execute_program(&program, &chunks, index as u32, vec![])
}

#[test]
fn test_int_compareto() {
    let src = "class P { static fn F() -> int { return 42.CompareTo(30); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::Int(1));
}

#[test]
fn test_int_compareto_equal() {
    let src = "class P { static fn F() -> int { return 42.CompareTo(42); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::Int(0));
}

#[test]
fn test_int_compareto_less() {
    let src = "class P { static fn F() -> int { return 30.CompareTo(42); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::Int(-1));
}

#[test]
fn test_string_compareto() {
    let src = "class P { static fn F() -> int { return \"a\".CompareTo(\"b\"); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::Int(-1));
}

#[test]
fn test_compareto_on_variable() {
    let src = "class P { static fn F() -> int { var int x = 7; return x.CompareTo(10); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::Int(-1));
}
