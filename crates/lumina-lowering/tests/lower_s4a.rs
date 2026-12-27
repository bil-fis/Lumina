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

fn run_with(program: &Program, chunks: &[VerifiedChunk], name: &str, args: Vec<Value>) -> Value {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    let mut interp = Interpreter::new();
    interp.register_host_fns(host_fns());
    interp
        .execute_program(program, chunks, index as u32, args)
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn assert_no_errors(diags: &[Diagnostic]) {
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "diagnostics: {diags:#?}"
    );
}

#[test]
fn test_lower_typeof_user_class() {
    let src = "
        namespace Demo;
        class Rect {}
        class P { static fn F() -> bool { var Type t = typeof(Rect); return t.Name == \"Rect\"; } }
    ";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run_with(&program, &chunks, "P.F", vec![]),
        Value::Bool(true)
    );
}

#[test]
fn test_lower_typeof_fullname() {
    let src = "
        namespace Demo;
        class Rect {}
        class P { static fn F() -> bool { return typeof(Rect).FullName == \"Demo.Rect\"; } }
    ";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run_with(&program, &chunks, "P.F", vec![]),
        Value::Bool(true)
    );
}

#[test]
fn test_lower_pattern_type_int() {
    let src = "class P { static fn F(o: Object) -> int { switch (o) { case int n: return 1; default: return 0; } } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run_with(&program, &chunks, "P.F", vec![Value::Int(5)]),
        Value::Int(1)
    );
}

#[test]
fn test_lower_pattern_type_guard() {
    let src = "class P { static fn F(o: Object) -> int { switch (o) { case int n when n > 10: return 1; default: return 0; } } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run_with(&program, &chunks, "P.F", vec![Value::Int(20)]),
        Value::Int(1)
    );
    assert_eq!(
        run_with(&program, &chunks, "P.F", vec![Value::Int(5)]),
        Value::Int(0)
    );
}

#[test]
fn test_lower_pattern_type_string_no_match() {
    let src = "class P { static fn F(o: Object) -> int { switch (o) { case string s: return 1; default: return 0; } } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run_with(&program, &chunks, "P.F", vec![Value::Int(5)]),
        Value::Int(0)
    );
}

#[test]
fn test_lower_text_parseint() {
    let src = "import Text; class P { static fn F() -> int { return Text.ParseInt(\"42\"); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run_with(&program, &chunks, "P.F", vec![]),
        Value::Int(42)
    );
}

#[test]
fn test_example_lu_describe_value_chunk() {
    let src = include_str!("../../../example.lu");
    let mut sm = SourceMap::new();
    let fid = sm.add("example.lu", src);
    let pre = Preprocessor::run(src, &["DEBUG"]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, _) = parse_source_file(tokens, fid, &sm);
    let analyzed = analyze(&ast, &mut sm, Some(inject_builtins));
    let (program, _) = lower_program(
        &ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    assert!(
        program
            .chunks
            .iter()
            .any(|chunk| chunk.name == "Program.DescribeValue"),
        "Program.DescribeValue chunk should exist"
    );
    assert!(verify(&program).is_ok(), "example.lu should verify");
}

#[test]
fn test_lower_gettype_primitive_fallback() {
    // GetType on a primitive-valued Object falls back to String's Type handle.
    let src = "class P { static fn F(o: Object) -> bool { var Type t = o.GetType(); return t.Name == \"String\"; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run_with(&program, &chunks, "P.F", vec![Value::Int(7)]),
        Value::Bool(true)
    );
}

#[test]
fn test_lower_typeof_loadtype_op() {
    let src = "namespace Demo; class Rect {} class P { static fn F() -> Type { return typeof(Rect); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let main = program
        .chunks
        .iter()
        .find(|chunk| chunk.name == "P.F")
        .expect("P.F chunk");
    assert!(main.ops.iter().any(|op| matches!(op, Op::LoadType(_))));
}
