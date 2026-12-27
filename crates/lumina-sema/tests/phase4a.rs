use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{analyze, AnalysisResult, MethodHandle};

fn analyze_source(src: &str) -> AnalysisResult {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, diags) = parse_source_file(tokens, fid, &sm);
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "parse errors: {diags:#?}"
    );
    analyze(&ast, &mut sm, None)
}

fn sole_handle(result: &AnalysisResult) -> MethodHandle {
    assert_eq!(result.resolved_calls.len(), 1);
    *result.resolved_calls.values().next().unwrap()
}

fn flat_name(result: &AnalysisResult, handle: MethodHandle) -> String {
    result.table.flat_methods[handle.flat_index as usize]
        .name
        .clone()
}

#[test]
fn test_resolved_call_static_recorded() {
    let result = analyze_source("class C { static fn F() { } static fn G() { C.F(); } }");
    assert_eq!(flat_name(&result, sole_handle(&result)), "F");
}

#[test]
fn test_resolved_call_instance_recorded() {
    let result = analyze_source("class C { fn F() { } fn G() { this.F(); } }");
    assert_eq!(flat_name(&result, sole_handle(&result)), "F");
}

#[test]
fn test_resolved_call_ctor_recorded() {
    let result = analyze_source("class C { fn _init() { } fn F() { var C c = new C(); } }");
    assert_eq!(flat_name(&result, sole_handle(&result)), "_init");
}

#[test]
fn test_resolved_call_overload_picks_correct() {
    let result = analyze_source("class C { fn F(a: int); fn F(a: string); fn G() { this.F(1); } }");
    let handle = sole_handle(&result);
    let method = &result.table.flat_methods[handle.flat_index as usize];
    assert_eq!(method.name, "F");
    assert_eq!(method.index_in_type, 0);
}
