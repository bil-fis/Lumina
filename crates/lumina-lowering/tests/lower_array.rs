use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, RuntimeError, Value};
use lumina_sema::analyze;

fn compile(src: &str) -> (Program, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(parse_diags.iter().all(|d| d.severity != Severity::Error));
    let analyzed = analyze(&ast, &mut sm, None);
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

fn run_source(src: &str) -> Result<Value, RuntimeError> {
    let (program, _) = compile(src);
    let chunks = verify(&program).unwrap_or_else(|diags| panic!("verify failed: {diags:#?}"));
    execute(&program, &chunks, "C.F")
}

fn execute(program: &Program, chunks: &[VerifiedChunk], name: &str) -> Result<Value, RuntimeError> {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    Interpreter::new().execute_program(program, chunks, index as u32, vec![])
}

fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|d| d.code == code)
}

#[test]
fn test_lower_array_lit() {
    let src = "class C { static fn F() -> int { var Array<int> a = [1, 2, 3]; return a.Length; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(3));
}

#[test]
fn test_lower_array_lit_empty() {
    let src = "class C { static fn F() -> int { var Array<int> a = []; return a.Length; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(0));
}

#[test]
fn test_lower_array_index_get() {
    let src = "class C { static fn F() -> int { var Array<int> a = [10, 20, 30]; return a[1]; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(20));
}

#[test]
fn test_lower_array_index_put() {
    let src =
        "class C { static fn F() -> int { var Array<int> a = [1, 2, 3]; a[1] = 5; return a[1]; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(5));
}

#[test]
fn test_lower_array_index_out_of_bounds() {
    let src = "class C { static fn F() -> int { var Array<int> a = [1, 2, 3]; return a[10]; } }";
    assert!(matches!(
        run_source(src),
        Err(RuntimeError::IndexOutOfRange { .. })
    ));
}

#[test]
fn test_lower_new_array_sized() {
    let src =
        "class C { static fn F() -> int { var Array<int> a = new int[5]; return a.Length; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(5));
}

#[test]
fn test_lower_forin_range() {
    let src = "class C { static fn F() -> int { var int sum = 0; for (var int i in 0..5) { sum += i; } return sum; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(10));
}

#[test]
fn test_lower_forin_range_inclusive() {
    let src = "class C { static fn F() -> int { var int sum = 0; for (var int i in 0..=4) { sum += i; } return sum; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(10));
}

#[test]
fn test_lower_forin_array() {
    let src = "class C { static fn F() -> int { var Array<int> a = [10, 20, 30]; var int sum = 0; for (var int x in a) { sum += x; } return sum; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(60));
}

#[test]
fn test_lower_forin_break() {
    let src = "class C { static fn F() -> int { var int last = 0; for (var int i in 0..10) { if (i == 3) { break; } last = i; } return last; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(2));
}

#[test]
fn test_lower_forin_continue() {
    let src = "class C { static fn F() -> int { var int sum = 0; for (var int i in 0..5) { if (i == 2) { continue; } sum += i; } return sum; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(8));
}

#[test]
fn test_lower_nested_forin() {
    let src = "class C { static fn F() -> int { var int sum = 0; for (var int i in 0..3) { for (var int j in 0..2) { sum += 1; } } return sum; } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(6));
}

#[test]
fn test_lower_forin_unsupported() {
    let src =
        "class C { static fn F() -> int { for (var int x in someIEnumerable) { } return 0; } }";
    let (_, diags) = compile(src);
    assert!(has_code(&diags, "LUM0700"));
}
