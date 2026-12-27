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

fn errors(src: &str) -> Vec<Diagnostic> {
    analyze_source(src)
        .diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

#[test]
fn test_overload_exact_match() {
    let src = "class C { fn F(a: int); fn F(a: string); fn G() { this.F(1); } }";
    assert!(errors(src).is_empty());
}

#[test]
fn test_overload_numeric_promotion() {
    let src = "class C { fn F(a: long); fn G() { this.F(1); } }";
    assert!(errors(src).is_empty());
}

#[test]
fn test_overload_ambiguous() {
    let src = "class C { fn F(a: long); fn F(a: double); fn G() { this.F(1); } }";
    assert!(has_error(&errors(src), "LUM0316"));
}

#[test]
fn test_overload_wrong_arg_count() {
    let src = "class C { fn F(a: int); fn G() { this.F(1, 2); } }";
    assert!(has_error(&errors(src), "LUM0311"));
}

#[test]
fn test_overload_no_match_type() {
    // Int converts to string via ToString sugar; an object argument does not.
    let src = "class C { fn F(a: string); fn G() { this.F(new C()); } }";
    assert!(has_error(&errors(src), "LUM0304"));
}

#[test]
fn test_overload_inherited() {
    let src = "class B { fn F(a: int); } class D extends B { fn G() { this.F(1); } }";
    assert!(errors(src).is_empty());
}

#[test]
fn test_private_same_class() {
    let src = "class C { private fn F(); fn G() { this.F(); } }";
    assert!(errors(src).is_empty());
}

#[test]
fn test_private_diff_class() {
    let src = "class A { private fn F(); } class B { fn G(a: A) { a.F(); } }";
    assert!(has_error(&errors(src), "LUM0530"));
}

#[test]
fn test_public_across_class() {
    let src = "class A { public fn F(); } class B { fn G(a: A) { a.F(); } }";
    assert!(errors(src).is_empty());
}

#[test]
fn test_protected_derived_access() {
    let src =
        "class B { protected var x: int; } class D extends B { fn F() -> int { return this.x; } }";
    assert!(errors(src).is_empty());
}

#[test]
fn test_protected_non_derived() {
    let src = "class B { protected var x: int; } class C { fn F(b: B) -> int { return b.x; } }";
    assert!(has_error(&errors(src), "LUM0530"));
}

#[test]
fn test_private_field_diff_class() {
    let src = "class A { private var x: int; } class B { fn G(a: A) -> int { return a.x; } }";
    assert!(has_error(&errors(src), "LUM0530"));
}

#[test]
fn test_private_ctor() {
    let src = "class C { private fn _init(); } class D { fn G() { var C c = new C(); } }";
    assert!(has_error(&errors(src), "LUM0530"));
}

#[test]
fn test_lambda_inherits_class_id() {
    let src = "class C { private static var x: int; fn F() { var (int) -> int g = (a: int) -> int => { return C.x; }; } }";
    assert!(errors(src).is_empty());
}

#[test]
fn test_overload_skips_inaccessible() {
    let src =
        "class C { private fn F(a: int); public fn F(a: string); public fn G() { this.F(1); } }";
    assert!(errors(src).is_empty());
}

#[test]
fn test_example_lu_phase4_no_errors() {
    let result = analyze_source(include_str!("../../../example.lu"));
    let found: Vec<_> = result
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(found.is_empty(), "unexpected errors: {found:#?}");
}
