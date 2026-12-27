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

fn body_errors(src: &str) -> Vec<Diagnostic> {
    analyze_source(src)
        .diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

fn in_class(body: &str) -> String {
    format!("class C {{ {body} }}")
}

#[test]
fn test_var_init_type_ok() {
    assert!(body_errors(&in_class("fn F() { var int x = 1; }")).is_empty());
}

#[test]
fn test_var_init_type_mismatch() {
    let src = in_class("fn F() { var int x = \"s\"; }");
    assert!(has_error(&body_errors(&src), "LUM0304"));
}

#[test]
fn test_var_undefined_in_expr() {
    let src = in_class("fn F() { x = 1; }");
    assert!(has_error(&body_errors(&src), "LUM0305"));
}

#[test]
fn test_var_shadowing() {
    let src = in_class("fn F() { var int x = 1; { var int x = 2; x = 3; } }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_binary_add_int() {
    let src = in_class("fn F() -> int { return 1 + 2; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_binary_add_string_concat() {
    let src = in_class("fn F() -> string { return \"a\" + \"b\"; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_binary_add_mixed_error() {
    // With ToString sugar, `1 + "s"` yields string and mismatches an int return.
    let src = in_class("fn F() -> int { return 1 + \"s\"; }");
    assert!(has_error(&body_errors(&src), "LUM0307"));
}

#[test]
fn test_binary_numeric_promotion() {
    let src = in_class("fn F() -> long { return 1 + 2L; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_comparison() {
    let src = in_class("fn F() -> bool { return 1 < 2; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_logic_requires_bool() {
    let src = in_class("fn F() -> bool { return 1 && 2; }");
    assert!(has_error(&body_errors(&src), "LUM0304"));
}

#[test]
fn test_ternary_type_ok() {
    let src = in_class("fn F() -> int { return (true) ? 1 : 2; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_ternary_type_mismatch() {
    // Int converts to string, so the ternary yields string, not int.
    let src = in_class("fn F() -> int { return (true) ? 1 : \"s\"; }");
    assert!(has_error(&body_errors(&src), "LUM0307"));
}

#[test]
fn test_assign_type_mismatch() {
    let src = in_class("fn F() { var int x = 1; x = \"s\"; }");
    assert!(has_error(&body_errors(&src), "LUM0304"));
}

#[test]
fn test_null_coalesce() {
    let src = in_class("fn F() { var int? x = null; var int y = x ?? 0; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_if_cond_must_be_bool() {
    let src = in_class("fn F() { if (1) { } }");
    assert!(has_error(&body_errors(&src), "LUM0306"));
}

#[test]
fn test_while_cond_must_be_bool() {
    let src = in_class("fn F() { while (1) { } }");
    assert!(has_error(&body_errors(&src), "LUM0306"));
}

#[test]
fn test_return_type_mismatch() {
    let src = in_class("fn F() -> int { return \"s\"; }");
    assert!(has_error(&body_errors(&src), "LUM0307"));
}

#[test]
fn test_return_missing() {
    let src = in_class("fn F() -> int { }");
    assert!(has_error(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_void_return_value() {
    let src = in_class("fn F() { return 1; }");
    assert!(has_error(&body_errors(&src), "LUM0308"));
}

#[test]
fn test_for_in_range() {
    let src = in_class("fn F() { for (var int n in 0..10) { } }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_for_in_array() {
    let src = in_class("fn F() { var Array<int> xs = [1, 2]; for (var int n in xs) { } }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_method_call_ok() {
    let src = in_class("fn F(x: int) -> int { return x; } fn G() -> int { return this.F(1); }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_method_call_undefined() {
    let src = in_class("fn F() { this.NonExistent(); }");
    assert!(has_error(&body_errors(&src), "LUM0302"));
}

#[test]
fn test_method_call_wrong_arg_count() {
    let src = in_class("fn F(a: int); fn G() { this.F(); }");
    assert!(has_error(&body_errors(&src), "LUM0311"));
}

#[test]
fn test_field_access() {
    let src = in_class("var x: int; fn F() -> int { return this.x; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_field_undefined() {
    let src = in_class("fn F() -> int { return this.nonExistent; }");
    assert!(has_error(&body_errors(&src), "LUM0303"));
}

#[test]
fn test_throw_unknown_skipped() {
    let src = in_class("fn F() { throw new UnknownException(\"x\"); }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_throw_non_exception() {
    let src = "class Foo {} class C { fn F() { throw new Foo(); } }";
    assert!(has_error(&body_errors(src), "LUM0309"));
}

#[test]
fn test_lambda_body_checked() {
    let src = in_class("fn F() { var (int) -> int f = (x: int) -> int => { return x + 1; }; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_lambda_body_error() {
    let src = in_class("fn F() { var (int) -> int f = (x: int) -> int => { return \"s\"; }; }");
    assert!(has_error(&body_errors(&src), "LUM0307"));
}

#[test]
fn test_array_length() {
    let src = in_class("fn F() { var Array<int> a = []; var int n = a.Length; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_array_index() {
    let src = in_class("fn F() { var Array<int> a = [1]; var int x = a[0]; }");
    assert!(body_errors(&src).is_empty());
}

#[test]
fn test_index_non_array() {
    let src = in_class("fn F() { var int x = 1; var int y = x[0]; }");
    assert!(has_error(&body_errors(&src), "LUM0313"));
}

#[test]
fn test_new_object() {
    let src = "class C { fn _init() { } } class D { fn F() { var C c = new C(); } }";
    assert!(body_errors(src).is_empty());
}

#[test]
fn test_cast_related_types() {
    let src = "class A {} class B extends A {} class C { fn F(a: A) { var B b = (B)a; } }";
    assert!(body_errors(src).is_empty());
}

#[test]
fn test_is_as() {
    let src = "class A {} class B extends A {} class C { fn F(a: A) -> bool { return a is B; } }";
    assert!(body_errors(src).is_empty());
}

#[test]
fn test_static_this_error() {
    let src = in_class("static fn F() -> int { return this.x; } var x: int;");
    assert!(has_error(&body_errors(&src), "LUM0314"));
}

#[test]
fn test_example_lu_phase3_no_errors() {
    let result = analyze_source(include_str!("../../../example.lu"));
    let errors: Vec<_> = result
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}
