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
    let fid = sm.add("json_test.lu", src);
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
fn test_lower_json_parse_get_string() {
    let src = "class P { static fn F() -> string { var Object obj = Json.Parse(\"{\\\"name\\\":\\\"Alice\\\"}\"); return Json.GetString(obj, \"name\"); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("Alice".into()));
}

#[test]
fn test_lower_json_parse_get_int() {
    let src = "class P { static fn F() -> int { var Object obj = Json.Parse(\"{\\\"age\\\":30}\"); return Json.GetInt(obj, \"age\"); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::Int(30));
}

#[test]
fn test_lower_json_serialize() {
    let src = "class P { static fn F() -> string { var Object obj = Json.Parse(\"{\\\"a\\\":1}\"); return Json.Serialize(obj); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("{\"a\":1}".into()));
}

#[test]
fn test_lower_json_typeof() {
    let src = "class P { static fn F() -> string { var Object obj = Json.Parse(\"{\\\"a\\\":1}\"); return Json.TypeOf(obj); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("object".into()));
}

#[test]
fn test_lower_json_set() {
    let src = "class P { static fn F() -> string { var Object obj = Json.Parse(\"{}\"); Json.Set(obj, \"newkey\", \"newval\"); return Json.GetString(obj, \"newkey\"); } }";
    assert_eq!(run_entry(src, "P.F").unwrap(), Value::String("newval".into()));
}

#[test]
fn test_lower_json_missing_key_error() {
    let src = "class P { static fn F() -> string { var Object obj = Json.Parse(\"{}\"); return Json.GetString(obj, \"nope\"); } }";
    assert!(matches!(run_entry(src, "P.F"), Err(RuntimeError::Exception { .. })));
}
