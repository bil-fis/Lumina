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
    let fid = sm.add("operators.lu", src);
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

const V_SRC: &str = r#"
class V {
    var n: int;
    fn _init(n: int) { this.n = n; }
    static fn +(a: V, b: V) -> V { return new V(a.n + b.n); }
    static fn -(a: V) -> V { return new V(0 - a.n); }
    static fn ==(a: V, b: V) -> bool { return a.n == b.n; }
    static fn !=(a: V, b: V) -> bool { return !(a == b); }
}
"#;

#[test]
fn test_binary_op_overload_add() {
    let src = format!("{V_SRC} class P {{ static fn F() -> int {{ var V a = new V(2); var V b = new V(3); var V c = a + b; return c.n; }} }}");
    assert_eq!(run_entry(&src, "P.F").unwrap(), Value::Int(5));
}

#[test]
fn test_unary_op_overload_neg() {
    let src = format!("{V_SRC} class P {{ static fn F() -> int {{ var V a = new V(7); var V c = -a; return c.n; }} }}");
    assert_eq!(run_entry(&src, "P.F").unwrap(), Value::Int(-7));
}

#[test]
fn test_eq_op_overload() {
    let src = format!("{V_SRC} class P {{ static fn F() -> bool {{ var V a = new V(4); var V b = new V(4); return a == b; }} }}");
    assert_eq!(run_entry(&src, "P.F").unwrap(), Value::Bool(true));
}

#[test]
fn test_ne_op_overload() {
    let src = format!("{V_SRC} class P {{ static fn F() -> bool {{ var V a = new V(4); var V b = new V(5); return a != b; }} }}");
    assert_eq!(run_entry(&src, "P.F").unwrap(), Value::Bool(true));
}
