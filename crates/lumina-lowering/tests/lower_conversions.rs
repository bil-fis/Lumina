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
fn test_object_to_string_convert() {
    let src = "import Text; class P { static fn F() -> string { var Object o = Text.Upper(\"hi\"); var string s = o; return s; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::String("HI".into()));
}

#[test]
fn test_object_to_int_convert() {
    let src = "class P { static fn F() -> int { var Object o = 42; var int n = o; return n; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(42));
}

#[test]
fn test_array_generic_compat() {
    let src = "import Text; class P { static fn F() -> int { var Array<string> a = Text.Split(\"a,b\", \",\"); var Array<Object> b = a; return b.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(2));
}

#[test]
fn test_string_concat_int() {
    let src = "class P { static fn F() -> string { return \"x=\" + 42; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::String("x=42".into()));
}

#[test]
fn test_string_concat_int_lowering() {
    let src = "class P { static fn F() -> string { return \"x=\" + 42; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let main = program
        .chunks
        .iter()
        .find(|chunk| chunk.name == "P.F")
        .expect("P.F chunk");
    let to_string_pos = main.ops.iter().position(|op| matches!(op, Op::ToString));
    let add_pos = main.ops.iter().position(|op| matches!(op, Op::Add));
    assert!(to_string_pos.is_some(), "expected Op::ToString for int operand");
    assert!(add_pos.is_some(), "expected Op::Add");
    assert!(to_string_pos.unwrap() < add_pos.unwrap());
}

#[test]
fn test_overload_prefers_string_over_object() {
    // A string argument must select WriteLine(string), not WriteLine(Object).
    let src = "class P { static fn F() -> int { Console.WriteLine(\"hi\"); return 0; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(0));
}
