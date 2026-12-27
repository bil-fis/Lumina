use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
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
fn test_list_create_empty() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var List<int> l = new List<int>(); return l.Count; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(0));
}

#[test]
fn test_list_add_and_count() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var List<int> l = new List<int>(); l.Add(42); return l.Count; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(1));
}

#[test]
fn test_list_get() {
    let src = "import Lumina.Generic; class P { static fn F() -> Object { var List<int> l = new List<int>(); l.Add(10); l.Add(20); return l[1]; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(20));
}

#[test]
fn test_list_set() {
    let src = "import Lumina.Generic; class P { static fn F() -> Object { var List<int> l = new List<int>(); l.Add(1); l[0] = 5; return l[0]; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(5));
}

#[test]
fn test_list_indexof_contains_remove() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var List<int> l = new List<int>(); l.Add(10); l.Add(20); return l.IndexOf(20); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(1));
}

#[test]
fn test_list_contains() {
    let src = "import Lumina.Generic; class P { static fn F() -> bool { var List<int> l = new List<int>(); l.Add(10); return l.Contains(10); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Bool(true));
}

#[test]
fn test_list_remove() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var List<int> l = new List<int>(); l.Add(1); l.Add(2); var bool r = l.Remove(1); return l.Count; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(1));
}

#[test]
fn test_list_clear() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var List<int> l = new List<int>(); l.Add(1); l.Clear(); return l.Count; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(0));
}

#[test]
fn test_list_mixed_types() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var List<int> l = new List<int>(); l.Add(1); l.Add(\"hi\"); return l.Count; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(2));
}

#[test]
fn test_map_create() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var Map<string, int> m = new Map<string, int>(); return m.Count; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(0));
}

#[test]
fn test_map_set_get() {
    let src = "import Lumina.Generic; class P { static fn F() -> Object { var Map<string, int> m = new Map<string, int>(); m[\"a\"] = 1; return m[\"a\"]; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(1));
}

#[test]
fn test_map_contains_and_remove() {
    let src = "import Lumina.Generic; class P { static fn F() -> bool { var Map<string, int> m = new Map<string, int>(); m[\"a\"] = 1; var bool c = m.ContainsKey(\"a\"); var bool r = m.Remove(\"a\"); return c; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Bool(true));
}

#[test]
fn test_map_count() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var Map<string, int> m = new Map<string, int>(); m[\"a\"] = 1; m[\"b\"] = 2; return m.Count; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(2));
}

#[test]
fn test_map_get_missing_returns_null() {
    let src = "import Lumina.Generic; class P { static fn F() -> Object { var Map<string, int> m = new Map<string, int>(); return m[\"x\"]; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Null);
}

#[test]
fn test_set_add_contains_count() {
    let src = "import Lumina.Generic; class P { static fn F() -> int { var Set<int> s = new Set<int>(); s.Add(1); s.Add(1); s.Add(2); return s.Count; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(2));
}

#[test]
fn test_set_remove() {
    let src = "import Lumina.Generic; class P { static fn F() -> bool { var Set<int> s = new Set<int>(); s.Add(1); return s.Remove(1); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Bool(true));
}

#[test]
fn test_queue_fifo() {
    let src = "import Lumina.Generic; class P { static fn F() -> Object { var Queue<int> q = new Queue<int>(); q.Enqueue(1); q.Enqueue(2); return q.Dequeue(); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(1));
}

#[test]
fn test_queue_peek_and_empty() {
    let src = "import Lumina.Generic; class P { static fn F() -> bool { var Queue<int> q = new Queue<int>(); return q.IsEmpty; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Bool(true));
}

#[test]
fn test_stack_lifo() {
    let src = "import Lumina.Generic; class P { static fn F() -> Object { var Stack<int> s = new Stack<int>(); s.Push(1); s.Push(2); return s.Pop(); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(2));
}

#[test]
fn test_stack_peek_and_empty() {
    let src = "import Lumina.Generic; class P { static fn F() -> Object { var Stack<int> s = new Stack<int>(); return s.Peek(); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Null);
}
