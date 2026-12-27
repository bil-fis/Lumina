use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{analyze, AnalysisResult, ConstValue, MemberKind};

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

fn const_value(result: &AnalysisResult, type_name: &str, name: &str) -> Option<ConstValue> {
    result
        .table
        .types
        .iter()
        .find(|info| info.full_name == type_name)
        .and_then(|info| info.members.consts.get(name))
        .and_then(|item| item.value.clone())
}

#[test]
fn test_const_value_literal() {
    let result = analyze_source("class C { const A = 42; }");
    assert_eq!(const_value(&result, "C", "A"), Some(ConstValue::Int(42)));
}

#[test]
fn test_const_value_folded() {
    let result = analyze_source("class C { const A = 10; const B = A * 2; }");
    assert_eq!(const_value(&result, "C", "B"), Some(ConstValue::Int(20)));
}

#[test]
fn test_const_value_unsupported() {
    let result = analyze_source("class C { const A = foo(); }");
    assert_eq!(const_value(&result, "C", "A"), None);
}

#[test]
fn test_resolved_member_instance_field() {
    let result = analyze_source("class C { var x: int; fn F() -> int { return this.x; } }");
    assert_eq!(result.resolved_members.len(), 1);
    let handle = result.resolved_members.values().next().unwrap();
    assert_eq!(handle.kind, MemberKind::InstanceField);
}

#[test]
fn test_resolved_member_static_field() {
    let result = analyze_source("class C { static var s: int; fn F() -> int { return C.s; } }");
    assert_eq!(result.resolved_members.len(), 1);
    let handle = result.resolved_members.values().next().unwrap();
    assert_eq!(handle.kind, MemberKind::StaticField);
}

#[test]
fn test_resolved_const() {
    let result = analyze_source("class C { const X = 5; fn F() -> int { return X; } }");
    assert_eq!(result.resolved_consts.len(), 1);
    assert_eq!(
        result.resolved_consts.values().next().unwrap(),
        &ConstValue::Int(5)
    );
}
