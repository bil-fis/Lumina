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
    let (tokens, lex_diags) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    let errors = parse_diags
        .iter()
        .chain(lex_diags.iter())
        .filter(|d| d.severity == Severity::Error)
        .count();
    assert_eq!(errors, 0, "parse errors: {parse_diags:#?}");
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
    let mut diags = lex_diags;
    diags.extend(parse_diags);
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
fn test_lower_lambda_simple() {
    let src = "class C { static fn F() -> int { var (int, int) -> int add = (x: int, y: int) -> int => { return x + y; }; return add(1, 2); } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(3));
}

#[test]
fn test_lower_lambda_no_args() {
    let src = "class C { static fn F() -> int { var () -> int f = () -> int => { return 42; }; return f(); } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(42));
}

#[test]
fn test_lower_method_ref() {
    let src = "class C { static fn Add(a: int, b: int) -> int { return a + b; } static fn F() -> int { var (int, int) -> int f = C.Add; return f(3, 4); } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(7));
}

#[test]
fn test_lower_lambda_as_arg() {
    let src = "class C { static fn Apply(f: (int) -> int, x: int) -> int { return f(x); } static fn F() -> int { return C.Apply((x: int) -> int => { return x * 2; }, 5); } }";
    assert_eq!(run_source(src).unwrap(), Value::Int(10));
}

#[test]
fn test_lower_lambda_capture_forbidden() {
    let src = "class C { static fn F() -> int { var int x = 1; var () -> int f = () -> int => { return x; }; return f(); } }";
    let (_, diags) = compile(src);
    assert!(has_code(&diags, "LUM0305"));
}

#[test]
fn test_lower_nested_lambda_capture_forbidden() {
    let src = "class C { static fn F() -> int { var (int) -> (int) -> int f = (a: int) -> (int) -> int => { return (b: int) -> int => { return a + b; }; }; return 0; } }";
    let (_, diags) = compile(src);
    assert!(has_code(&diags, "LUM0305"));
}
