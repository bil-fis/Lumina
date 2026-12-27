use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::analyze;

fn analyze_source(src: &str) -> lumina_sema::AnalysisResult {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(
        parse_diags.iter().all(|d| d.severity != Severity::Error),
        "parse errors: {parse_diags:#?}"
    );
    analyze(&ast, &mut sm, None)
}

fn has_error(diags: &[Diagnostic], code: &str) -> bool {
    diags
        .iter()
        .any(|d| d.code == code && d.severity == Severity::Error)
}

#[test]
fn test_cycle_two_classes() {
    let result = analyze_source("class A extends B {} class B extends A {}");
    assert!(has_error(&result.diags, "LUM0510"));
    assert_eq!(
        result.diags.iter().filter(|d| d.code == "LUM0510").count(),
        1
    );
}

#[test]
fn test_cycle_three_classes() {
    let result = analyze_source("class A extends B {} class B extends C {} class C extends A {}");
    assert!(has_error(&result.diags, "LUM0510"));
    assert_eq!(
        result.diags.iter().filter(|d| d.code == "LUM0510").count(),
        1
    );
}

#[test]
fn test_self_inherit() {
    let result = analyze_source("class A extends A {}");
    assert!(has_error(&result.diags, "LUM0510") || has_error(&result.diags, "LUM0514"));
}

#[test]
#[ignore = "Phase 1 parser/AST do not support extends on structs"]
fn test_struct_extends() {
    let result = analyze_source("struct S extends B {}");
    assert!(has_error(&result.diags, "LUM0511"));
}

#[test]
fn test_class_extends_two_classes() {
    let result = analyze_source("class A {} class B {} class C extends A, B {}");
    assert!(has_error(&result.diags, "LUM0512"));
}

#[test]
fn test_class_extends_struct() {
    let result = analyze_source("struct S {} class C extends S {}");
    assert!(has_error(&result.diags, "LUM0515"));
}

#[test]
fn test_interface_extends_class() {
    let result = analyze_source("class C {} class I extends C: Interface {}");
    assert!(has_error(&result.diags, "LUM0513"));
}

#[test]
fn test_interface_fully_implemented() {
    let result = analyze_source(concat!(
        "class IShape: Interface { fn Area() -> float; fn Perim() -> float; } ",
        "class Rect extends IShape { fn Area() -> float { } fn Perim() -> float { } }"
    ));
    assert!(!has_error(&result.diags, "LUM0520"));
}

#[test]
fn test_interface_missing_method() {
    let result = analyze_source(concat!(
        "class IShape: Interface { fn Area() -> float; fn Perim() -> float; } ",
        "class Rect extends IShape { fn Area() -> float { } }"
    ));
    assert!(has_error(&result.diags, "LUM0520"));
}

#[test]
fn test_interface_via_parent() {
    let result = analyze_source(concat!(
        "class IShape: Interface { fn Area() -> float; } ",
        "class Base { fn Area() -> float { } } ",
        "class Rect extends Base, IShape { }"
    ));
    assert!(!has_error(&result.diags, "LUM0520"));
}

#[test]
fn test_interface_inheritance_chain() {
    let result = analyze_source(concat!(
        "class IBase: Interface { fn A(); } ",
        "class IChild extends IBase: Interface { fn B(); } ",
        "class C extends IChild { fn A() {} fn B() {} }"
    ));
    assert!(!has_error(&result.diags, "LUM0520"));
}

#[test]
fn test_interface_missing_from_parent_chain() {
    let result = analyze_source(concat!(
        "class IBase: Interface { fn A(); } ",
        "class IChild extends IBase: Interface { fn B(); } ",
        "class C extends IChild { fn B() {} }"
    ));
    assert!(has_error(&result.diags, "LUM0520"));
}

#[test]
fn test_interface_explicit_implementation() {
    let result = analyze_source(concat!(
        "class IShape: Interface { fn Area() -> float; } ",
        "class R extends IShape { fn (IShape).Area() -> float { } }"
    ));
    assert!(!has_error(&result.diags, "LUM0520"));
}

#[test]
fn test_interface_with_error_types_skipped() {
    let result = analyze_source(concat!(
        "class I: Interface { fn F(x: Undefined); } ",
        "class C extends I {}"
    ));
    assert!(!has_error(&result.diags, "LUM0520"));
}

#[test]
fn test_constraint_interface_ok() {
    let result = analyze_source("class I: Interface {} class Box<T> where T: I {}");
    assert!(!has_error(&result.diags, "LUM0521"));
}

#[test]
fn test_constraint_primitive_error() {
    let result = analyze_source("class Box<T> where T: int {}");
    assert!(has_error(&result.diags, "LUM0521"));
}

#[test]
fn test_constraint_class_error() {
    let result = analyze_source("class A {} class Box<T> where T: A {}");
    assert!(has_error(&result.diags, "LUM0521"));
}

#[test]
fn test_constraint_struct_error() {
    let result = analyze_source("struct S {} class Box<T> where T: S {}");
    assert!(has_error(&result.diags, "LUM0521"));
}

#[test]
fn test_where_param_undefined() {
    let result = analyze_source("class Box<T> where U: I {}");
    assert!(has_error(&result.diags, "LUM0522"));
}

#[test]
fn test_new_constraint_ok() {
    let result = analyze_source("class Box<T> where T: new() {}");
    let errors: Vec<_> = result
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}

#[test]
fn test_example_lu_phase2_no_errors() {
    let result = analyze_source(include_str!("../../../example.lu"));
    let errors: Vec<_> = result
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}
