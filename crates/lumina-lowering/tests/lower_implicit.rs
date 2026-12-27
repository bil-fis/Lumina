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
    let fid = sm.add("implicit.lu", src);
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

const METERS_SRC: &str = r#"
class Meters {
    var value: float;
    fn _init(v: float) { this.value = v; }
    @implicit
    public static fn FromFloat(v: float) -> Meters { return new Meters(v); }
}
"#;

#[test]
fn test_implicit_conversion_sema_registered() {
    let (_, _) = compile(&format!("{METERS_SRC} class P {{ static fn F() -> int {{ var Meters m = 5.0f; return 0; }} }}"));
    // sema accepts `var Meters m = 5.0f` via @implicit (no LUM0304).
}

#[test]
fn test_lower_implicit_conversion() {
    let src = format!("{METERS_SRC} class P {{ static fn F() -> float {{ var Meters m = 5.0f; return m.value; }} }}");
    match run_entry(&src, "P.F").unwrap() {
        Value::Float(value) => assert!((value - 5.0).abs() < 0.001),
        other => panic!("expected float, got {other:?}"),
    }
}

#[test]
fn test_implicit_conversion_expression() {
    let src = format!("{METERS_SRC} class P {{ static fn F() -> float {{ var Meters m = 2.5f; return m.value + 1.0f; }} }}");
    match run_entry(&src, "P.F").unwrap() {
        Value::Float(value) => assert!((value - 3.5).abs() < 0.001),
        other => panic!("expected float, got {other:?}"),
    }
}
