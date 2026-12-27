use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, ObjectInstance, Value};
use lumina_sema::analyze;
use std::cell::RefCell;
use std::rc::Rc;

fn compile(src: &str) -> (Program, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(
        parse_diags.iter().all(|d| d.severity != Severity::Error),
        "parse: {parse_diags:#?}"
    );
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

fn chunks(program: &Program) -> Vec<VerifiedChunk> {
    verify(program).unwrap_or_else(|diags| panic!("verify failed: {diags:#?}"))
}

fn run(program: &Program, chunks: &[VerifiedChunk], name: &str, args: Vec<Value>) -> Value {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    Interpreter::new()
        .execute_program(program, chunks, index as u32, args)
        .unwrap()
}

fn object(program: &Program) -> Value {
    let (index, info) = program
        .types
        .iter()
        .enumerate()
        .find(|(_, ty)| ty.name == "C")
        .unwrap();
    Value::Object(Rc::new(ObjectInstance {
        type_idx: index as u32,
        fields: RefCell::new(vec![Value::Null; info.total_field_count as usize]),
    }))
}

fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|d| d.code == code)
}

#[test]
fn test_lower_auto_property_get_set() {
    let src = "class C { public prop X: int = 0; }";
    let (program, _) = compile(src);
    let chunks = chunks(&program);
    let value = object(&program);
    run(
        &program,
        &chunks,
        "C.set_X",
        vec![value.clone(), Value::Int(5)],
    );
    assert_eq!(
        run(&program, &chunks, "C.get_X", vec![value]),
        Value::Int(5)
    );
}

#[test]
fn test_lower_full_property() {
    let src = "class C { private var _v: int; public prop X: int { get { return this._v; } set(v) { this._v = v; } } }";
    let (program, _) = compile(src);
    let chunks = chunks(&program);
    let value = object(&program);
    run(
        &program,
        &chunks,
        "C.set_X",
        vec![value.clone(), Value::Int(5)],
    );
    assert_eq!(
        run(&program, &chunks, "C.get_X", vec![value]),
        Value::Int(5)
    );
}

#[test]
fn test_lower_property_initializer() {
    let src = "class C { public prop X: int = 42; fn _init() { } }";
    let (program, _) = compile(src);
    let chunks = chunks(&program);
    let value = object(&program);
    run(&program, &chunks, "C._init", vec![value.clone()]);
    assert_eq!(
        run(&program, &chunks, "C.get_X", vec![value]),
        Value::Int(42)
    );
}

#[test]
fn test_lower_static_property() {
    let src = "class C { public static prop X: int = 0; }";
    let (program, _) = compile(src);
    let chunks = chunks(&program);
    let set_idx = chunks
        .iter()
        .position(|chunk| chunk.name == "C.set_X")
        .unwrap();
    let get_idx = chunks
        .iter()
        .position(|chunk| chunk.name == "C.get_X")
        .unwrap();
    let mut interpreter = Interpreter::new();
    interpreter
        .execute_program(&program, &chunks, set_idx as u32, vec![Value::Int(5)])
        .unwrap();
    assert_eq!(
        interpreter
            .execute_program(&program, &chunks, get_idx as u32, vec![])
            .unwrap(),
        Value::Int(5)
    );
}

#[test]
fn test_lower_property_in_init() {
    let src = "class C { public prop X: int = 7; fn _init() { } }";
    let (program, _) = compile(src);
    let chunks = chunks(&program);
    let value = object(&program);
    run(&program, &chunks, "C._init", vec![value.clone()]);
    assert_eq!(
        run(&program, &chunks, "C.get_X", vec![value]),
        Value::Int(7)
    );
}

#[test]
fn test_lower_property_as_subexpr_unsupported() {
    let src = "class C { public prop X: int = 0; fn F() -> int { var C c = new C(); var int y = (c.X = 5); return y; } }";
    let (program, diags) = compile(src);
    assert!(has_code(&diags, "LUM0700") || !program.chunks.iter().any(|c| c.name == "C.F"));
}
