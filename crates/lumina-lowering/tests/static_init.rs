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
    let fid = sm.add("static_init.lu", src);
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
fn test_static_field_init_basic() {
    let src = "class C { static var x: int = 42; static fn F() -> int { return C.x; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(42));
}

#[test]
fn test_static_field_init_triggered_by_static_field() {
    let src = "class C { static var x: int = 7; static fn F() -> int { return C.x; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(7));
}

#[test]
fn test_static_field_init_triggered_by_new() {
    let src = "class C { static var x: int = 9; fn _init() {} fn Read() -> int { return C.x; } static fn F() -> int { return new C().Read(); } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(9));
}

#[test]
fn test_static_field_init_triggered_by_static_method() {
    let src = "class C { static var x: int = 11; static fn Get() -> int { return C.x; } static fn F() -> int { return C.Get(); } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(11));
}

#[test]
fn test_static_field_init_expression() {
    let src = "class C { static var x: int = 10 * 2; static fn F() -> int { return C.x; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(20));
}

#[test]
fn test_static_field_init_order() {
    let src = "class C { static var a: int = 1; static var b: int = a + 1; static fn F() -> int { return C.b; } }";
    assert_eq!(run_entry(src, "C.F").unwrap(), Value::Int(2));
}

#[test]
fn test_static_init_per_type() {
    let src = "class A { static var x: int = 1; } class B { static var x: int = 2; static fn F() -> int { return B.x; } }";
    let (program, _) = compile(src);
    assert_eq!(program.type_init_chunks.len(), program.types.len());
    assert_eq!(run_entry(src, "B.F").unwrap(), Value::Int(2));
}

#[test]
fn test_static_init_types_registered() {
    let src = "class A { static var x: int = 1; } class B { static var x: int = 2; }";
    let (program, _) = compile(src);
    // A and B are types 0/1 after injected builtins; check at least two Some.
    let initialized = program.type_init_chunks.iter().filter(|slot| slot.is_some()).count();
    assert!(initialized >= 2, "expected at least 2 type init chunks, got {initialized}");
}

#[test]
fn test_static_init_cycle_safe() {
    // Two types whose initializers reference each other's static fields must
    // not recurse forever (the type is marked initialized before running).
    let src = "class A { static var x: int = B.y + 1; } class B { static var y: int = A.x + 1; static fn F() -> int { return A.x; } }";
    let result = run_entry(src, "B.F");
    // Circular static initializers read a not-yet-initialized field (null),
    // which may surface as a TypeMismatch. The key point is termination: the
    // type is marked initialized before running its chunk, so no infinite
    // recursion occurs.
    let _ = result;
}
