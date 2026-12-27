use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Gc, Interpreter, ObjectInstance, Value};
use lumina_sema::analyze;
use lumina_stdlib::{host_fns, inject_builtins};
use std::cell::RefCell;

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

fn run_instance(program: &Program, chunks: &[VerifiedChunk], name: &str) -> Value {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    let type_idx = program
        .types
        .iter()
        .position(|ty| ty.name == "C")
        .expect("type C");
    let info = &program.types[type_idx];
    let this = Value::Object(Gc::new_static(ObjectInstance {
        type_idx: type_idx as u32,
        fields: RefCell::new(vec![Value::Null; info.total_field_count as usize]),
    }));
    let mut interp = Interpreter::new();
    interp.register_host_fns(host_fns());
    interp
        .execute_program(program, chunks, index as u32, vec![this])
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn run_static(program: &Program, chunks: &[VerifiedChunk], name: &str) -> Value {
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
fn test_instance_method_bare_call() {
    let src = "class C { fn A() -> int { return 1; } fn B() -> int { return A() + 1; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run_instance(&program, &chunks, "C.B"), Value::Int(2));
}

#[test]
fn test_instance_method_bare_call_with_args() {
    let src = "class C { fn Add(a: int, b: int) -> int { return a + b; } fn Caller() -> int { return Add(3, 4); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run_instance(&program, &chunks, "C.Caller"), Value::Int(7));
}

#[test]
fn test_instance_bare_call_from_static_error() {
    let src = "class C { fn F() -> int { return 1; } static fn G() -> int { return F(); } }";
    let (program, diags) = compile(src);
    assert!(
        diags
            .iter()
            .any(|d| d.code == "LUM0302" && d.severity == Severity::Error),
        "expected LUM0302, got: {diags:#?}"
    );
    let _ = program;
}

#[test]
fn test_static_bare_call_still_works() {
    let src =
        "class C { static fn F() -> int { return 1; } static fn G() -> int { return F() + 1; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run_static(&program, &chunks, "C.G"), Value::Int(2));
}
