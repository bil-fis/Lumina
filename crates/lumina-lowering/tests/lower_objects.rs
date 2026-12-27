use std::cell::RefCell;
use std::rc::Rc;

use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Gc, Interpreter, ObjectInstance, RuntimeError, Value};
use lumina_sema::analyze;

fn compile(src: &str) -> (Program, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, lex_diags) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(
        parse_diags
            .iter()
            .chain(lex_diags.iter())
            .all(|d| d.severity != Severity::Error),
        "parse errors: {parse_diags:#?} {lex_diags:#?}"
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
    let mut diags = lex_diags;
    diags.extend(parse_diags);
    diags.extend(analyzed.diags);
    diags.extend(lower_diags);
    (program, diags)
}

fn verify_program(program: &Program) -> Vec<VerifiedChunk> {
    verify(program).unwrap_or_else(|diags| panic!("verification failed: {diags:#?}"))
}

fn run_chunk(
    program: &Program,
    chunks: &[VerifiedChunk],
    name: &str,
    args: Vec<Value>,
) -> Result<Value, RuntimeError> {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    let chunk = &chunks[index];
    let args = if !chunk.is_static && args.len() == chunk.arg_count as usize {
        let mut with_this = vec![Value::Null];
        with_this.extend(args);
        with_this
    } else {
        args
    };
    Interpreter::new().execute_program(program, chunks, index as u32, args)
}

fn run_chunk_with_arity(
    program: &Program,
    chunks: &[VerifiedChunk],
    name: &str,
    arity: u16,
    args: Vec<Value>,
) -> Result<Value, RuntimeError> {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name && chunk.arg_count == arity)
        .unwrap_or_else(|| panic!("missing chunk {name}/{arity}"));
    Interpreter::new().execute_program(program, chunks, index as u32, args)
}

fn run_source(src: &str, chunk: &str, args: Vec<Value>) -> Result<Value, RuntimeError> {
    let (program, _) = compile(src);
    let chunks = verify_program(&program);
    run_chunk(&program, &chunks, chunk, args)
}

fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|diagnostic| diagnostic.code == code)
}

fn object(program: &Program, type_name: &str, values: &[(&str, Value)]) -> Value {
    let type_idx = program
        .types
        .iter()
        .position(|ty| ty.name == type_name)
        .unwrap_or_else(|| panic!("missing type {type_name}"));
    let mut fields = vec![Value::Null; program.types[type_idx].total_field_count as usize];
    for (name, value) in values {
        let field = program
            .fields
            .iter()
            .find(|field| field.name == *name && field.declaring_type as usize <= type_idx)
            .unwrap_or_else(|| panic!("missing field {name}"));
        fields[field.local_slot as usize] = value.clone();
    }
    Value::Object(Gc::new_static(ObjectInstance {
        type_idx: type_idx as u32,
        fields: RefCell::new(fields),
    }))
}

#[test]
fn test_lower_this_field_read() {
    let src = "class C { var x: int; fn _init(v: int) { this.x = v; } fn F() -> int { return this.x; } fn Test() -> int { var C c = new C(42); return c.F(); } }";
    assert_eq!(run_source(src, "C.Test", vec![]).unwrap(), Value::Int(42));
}

#[test]
fn test_lower_this_field_write() {
    let src = "class C { var x: int; fn _init(v: int) { this.x = v; } fn F() -> int { this.x = 100; return this.x; } fn Test() -> int { var C c = new C(1); return c.F(); } }";
    assert_eq!(run_source(src, "C.Test", vec![]).unwrap(), Value::Int(100));
}

#[test]
fn test_lower_instance_method_call() {
    let src = "class C { fn _init() { } fn Helper() -> int { return 7; } fn Test() -> int { var C c = new C(); return c.Helper(); } }";
    assert_eq!(run_source(src, "C.Test", vec![]).unwrap(), Value::Int(7));
}

#[test]
fn test_lower_instance_method_call_with_args() {
    let src = "class C { fn _init() { } fn Add(a: int, b: int) -> int { return a + b; } fn Test() -> int { var C c = new C(); return c.Add(3, 4); } }";
    assert_eq!(run_source(src, "C.Test", vec![]).unwrap(), Value::Int(7));
}

#[test]
fn test_lower_static_field() {
    let src = "class C { static var s: int; static fn Set(v: int) { C.s = v; } static fn Get() -> int { return C.s; } fn Test() -> int { C.Set(42); return C.Get(); } }";
    assert_eq!(run_source(src, "C.Test", vec![]).unwrap(), Value::Int(42));
}

#[test]
fn test_lower_static_method_call() {
    let src =
        "class C { static fn F() -> int { return 42; } static fn G() -> int { return C.F(); } }";
    assert_eq!(run_source(src, "C.G", vec![]).unwrap(), Value::Int(42));
}

#[test]
fn test_lower_new() {
    let src = "class C { var x: int; fn _init(v: int) { this.x = v; } fn Test() -> int { var C c = new C(5); return c.x; } }";
    assert_eq!(run_source(src, "C.Test", vec![]).unwrap(), Value::Int(5));
}

#[test]
fn test_lower_auto_parent_ctor() {
    let src = "class A { var a: int; fn _init() { this.a = 1; } } class B extends A { var b: int; fn _init() { this.b = 2; } fn Test() -> int { var B x = new B(); return x.a; } }";
    assert_eq!(run_source(src, "B.Test", vec![]).unwrap(), Value::Int(1));
}

#[test]
fn test_lower_parent_ctor_with_params_unsupported() {
    let src = "class A { fn _init(x: int) { } } class B extends A { fn _init() { } }";
    let (_, diags) = compile(src);
    assert!(has_code(&diags, "LUM0700"));
}

fn example_program() -> (Program, Vec<VerifiedChunk>) {
    let source = include_str!("../../../example.lu");
    let (program, diags) = compile(source);
    let _ = diags;
    let chunks = verify_program(&program);
    (program, chunks)
}

fn run_example(program: &Program, chunks: &[VerifiedChunk], name: &str, args: Vec<Value>) -> Value {
    run_chunk(program, chunks, name, args).unwrap_or_else(|error| panic!("{name}: {error}"))
}

#[test]
fn test_example_lu_lowers_rect_area() {
    let (program, chunks) = example_program();
    let rect = object(
        &program,
        "Lumina.Example.Me.Rect",
        &[("width", Value::Float(5.0)), ("height", Value::Float(10.0))],
    );
    assert_eq!(
        run_example(&program, &chunks, "Rect.Area", vec![rect]),
        Value::Float(50.0)
    );
}

#[test]
fn test_example_lu_lowers_rect_perimeter() {
    let (program, chunks) = example_program();
    let rect = object(
        &program,
        "Lumina.Example.Me.Rect",
        &[("width", Value::Float(5.0)), ("height", Value::Float(10.0))],
    );
    assert_eq!(
        run_example(&program, &chunks, "Rect.Perimeter", vec![rect]),
        Value::Float(30.0)
    );
}

#[test]
fn test_example_lu_lowers_rect_scale() {
    let (program, chunks) = example_program();
    let rect = object(
        &program,
        "Lumina.Example.Me.Rect",
        &[("width", Value::Float(5.0)), ("height", Value::Float(10.0))],
    );
    run_example(
        &program,
        &chunks,
        "Rect.Scale",
        vec![rect.clone(), Value::Float(2.0)],
    );
    let Value::Object(instance) = rect else {
        panic!("expected object");
    };
    let fields = instance.fields.borrow();
    assert!(fields.contains(&Value::Float(10.0)));
    assert!(fields.contains(&Value::Float(20.0)));
}

#[test]
fn test_example_lu_lowers_rect_describe() {
    let (program, chunks) = example_program();
    let rect = object(&program, "Lumina.Example.Me.Rect", &[]);
    assert_eq!(
        run_example(&program, &chunks, "Rect.Describe", vec![rect]),
        Value::String(Rc::<str>::from("Rect"))
    );
}

#[test]
fn test_example_lu_lowers_meters_init() {
    let (program, chunks) = example_program();
    let meters = object(&program, "Lumina.Example.Me.Meters", &[]);
    run_example(
        &program,
        &chunks,
        "Meters._init",
        vec![meters.clone(), Value::Float(2.5)],
    );
    let Value::Object(instance) = meters else {
        panic!("expected object");
    };
    assert!(instance.fields.borrow().contains(&Value::Float(2.5)));
}

#[test]
fn test_example_lu_lowers_meters_fromfloat() {
    let (program, chunks) = example_program();
    let result = run_example(
        &program,
        &chunks,
        "Meters.FromFloat",
        vec![Value::Float(2.5)],
    );
    let Value::Object(instance) = result else {
        panic!("expected object");
    };
    assert!(instance.fields.borrow().contains(&Value::Float(2.5)));
}

#[test]
fn test_example_lu_lowers_vector2_add_op() {
    let (program, chunks) = example_program();
    let a = object(
        &program,
        "Lumina.Example.Me.Vector2",
        &[("x", Value::Float(1.0)), ("y", Value::Float(2.0))],
    );
    let b = object(
        &program,
        "Lumina.Example.Me.Vector2",
        &[("x", Value::Float(3.0)), ("y", Value::Float(4.0))],
    );
    let result = run_example(&program, &chunks, "Vector2.+", vec![a, b]);
    let Value::Object(instance) = result else {
        panic!("expected object");
    };
    let fields = instance.fields.borrow();
    assert!(fields.contains(&Value::Float(4.0)));
    assert!(fields.contains(&Value::Float(6.0)));
}

#[test]
fn test_example_lu_lowers_rect_init_no_arg() {
    let (program, chunks) = example_program();
    let rect = object(&program, "Lumina.Example.Me.Rect", &[]);
    run_chunk_with_arity(&program, &chunks, "Rect._init", 0, vec![rect.clone()]).unwrap();
    let Value::Object(instance) = rect else {
        panic!("expected object");
    };
    let fields = instance.fields.borrow();
    assert!(fields.contains(&Value::Float(10.0)));
    assert!(fields.contains(&Value::Float(20.0)));
}

#[test]
fn test_example_lu_lowers_rect_init_with_arg() {
    let (program, chunks) = example_program();
    let rect = object(&program, "Lumina.Example.Me.Rect", &[]);
    run_chunk_with_arity(
        &program,
        &chunks,
        "Rect._init",
        2,
        vec![rect.clone(), Value::Float(5.0), Value::Float(10.0)],
    )
    .unwrap();
    let Value::Object(instance) = rect else {
        panic!("expected object");
    };
    let fields = instance.fields.borrow();
    assert!(fields.contains(&Value::Float(5.0)));
    assert!(fields.contains(&Value::Float(10.0)));
}

#[test]
fn test_example_lu_still_fails_unsupported() {
    let (program, _) = example_program();
    assert!(!program
        .chunks
        .iter()
        .any(|chunk| chunk.name == "Program.Main"));
    assert!(!program
        .chunks
        .iter()
        .any(|chunk| chunk.name == "Vector2.Length"));
}
