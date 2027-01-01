//! Tests for lowering `@import` / `extern fn` declarations into `CallExtern`.

use lumina_ast::MethodName;
use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{deserialize_program, serialize_program, Op, ValueType, CURRENT_FORMAT_VERSION};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_sema::analyze;
use lumina_stdlib::inject_builtins;

fn compile(src: &str) -> (lumina_lir::Program, Vec<lumina_diag::Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).expect("preprocess should succeed");
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, _) = parse_source_file(tokens, fid, &sm);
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
    let mut diags = analyzed.diags;
    diags.extend(lower_diags);
    (program, diags)
}

const SRC: &str = r#"
public class Program {
    @import("kernel32.dll")
    extern fn GetCurrentProcessId() -> int;

    @import("mylib.dll")
    @marshal(encoding: "utf16")
    extern fn MyFunc(s: string) -> int;

    public static fn Main() -> int {
        return GetCurrentProcessId() + MyFunc("hi");
    }
}
"#;

#[test]
fn test_lowers_extern_calls() {
    let (program, diags) = compile(SRC);
    let errors: Vec<_> = diags
        .iter()
        .filter(|diag| diag.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");

    assert_eq!(program.extern_functions.len(), 2);
    assert_eq!(program.extern_functions[0].dll_name, "kernel32.dll");
    assert_eq!(program.extern_functions[0].fn_name, "GetCurrentProcessId");
    assert!(program.extern_functions[0].param_tys.is_empty());
    assert_eq!(program.extern_functions[0].return_ty, Some(ValueType::Int));
    assert_eq!(program.extern_functions[1].dll_name, "mylib.dll");
    assert_eq!(program.extern_functions[1].fn_name, "MyFunc");
    assert_eq!(
        program.extern_functions[1].param_tys,
        vec![ValueType::String]
    );

    let main = program
        .chunks
        .iter()
        .find(|chunk| chunk.name == "Program.Main")
        .expect("Main chunk");
    assert_eq!(
        main.ops
            .iter()
            .filter(|op| matches!(op, Op::CallExtern(_)))
            .count(),
        2,
        "ops: {:?}",
        main.ops
    );
    assert!(!main.ops.iter().any(|op| matches!(op, Op::Call(_))));

    let verified = lumina_lir::verify(&program).expect("program should verify");
    assert_eq!(verified.len(), program.chunks.len());
    let blob = serialize_program(&program).expect("serialize");
    assert_eq!(CURRENT_FORMAT_VERSION, 5);
    let decoded = deserialize_program(&blob).expect("deserialize");
    assert_eq!(decoded.extern_functions.len(), 2);
}

#[test]
fn test_extern_fn_metadata_captures_annotations() {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", SRC);
    let pre = Preprocessor::run(SRC, &[]).expect("preprocess should succeed");
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, _) = parse_source_file(tokens, fid, &sm);
    let analyzed = analyze(&ast, &mut sm, Some(inject_builtins));
    let my_func = analyzed
        .table
        .types
        .iter()
        .flat_map(|ty| ty.members.methods.values().flatten())
        .find(|method| matches!(&method.name, MethodName::Named(ident) if ident.name == "MyFunc"))
        .expect("MyFunc");
    assert_eq!(my_func.import_dll.as_deref(), Some("mylib.dll"));
    assert_eq!(my_func.extern_name.as_deref(), Some("MyFunc"));
    assert_eq!(my_func.marshal_encoding.as_deref(), Some("utf16"));
    assert!(my_func.is_static);
}

#[test]
fn test_extern_fn_intptr_maps_to_type_id() {
    let (program, diags) = compile(
        r#"
public class Program {
    @import("kernel32.dll")
    extern fn GetCurrentProcess() -> IntPtr;
    public static fn Main() -> int {
        var IntPtr handle = GetCurrentProcess();
        return 0;
    }
}
"#,
    );
    let errors: Vec<_> = diags
        .iter()
        .filter(|diag| diag.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:?}");
    assert_eq!(program.extern_functions.len(), 1);
    let Some(ValueType::Type(id)) = program.extern_functions[0].return_ty else {
        panic!("expected ValueType::Type for IntPtr");
    };
    assert_eq!(program.types[id as usize].name, "System.IntPtr");
}

#[test]
fn test_extern_fn_struct_param_reports_lum0707() {
    let (_, diags) = compile(
        r#"
public struct Pair { public int X; }
public class Program {
    @import("mylib.dll")
    extern fn TakePair(p: Pair) -> int;
    public static fn Main() -> int { return 0; }
}
"#,
    );
    assert!(
        diags.iter().any(|diag| diag.code == "LUM0707"),
        "diags: {diags:?}"
    );
}

#[test]
fn test_extern_fn_without_import_reports_lum0706() {
    let (_, diags) = compile(
        "public class Program { extern fn Foo() -> int; public static fn Main() -> int { return Foo(); } }",
    );
    assert!(
        diags.iter().any(|diag| diag.code == "LUM0706"),
        "diags: {diags:?}"
    );
}
