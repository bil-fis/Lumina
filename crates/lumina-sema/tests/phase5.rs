use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{analyze, extract_docs, extract_docs_with_diags};

type Analyzed = (lumina_sema::AnalysisResult, lumina_ast::SourceFile);

fn analyze_source(src: &str) -> Analyzed {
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
    let result = analyze(&ast, &mut sm, None);
    (result, ast)
}

fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|diagnostic| diagnostic.code == code)
}

fn code_count(diags: &[Diagnostic], code: &str) -> usize {
    diags
        .iter()
        .filter(|diagnostic| diagnostic.code == code)
        .count()
}

fn body_errors(src: &str) -> Vec<Diagnostic> {
    analyze_source(src)
        .0
        .diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

fn in_class(body: &str) -> String {
    format!("class C {{ {body} }}")
}

fn first_type_doc(analyzed: &Analyzed) -> lumina_sema::DocParsed {
    extract_docs(&analyzed.1, &analyzed.0.table).types[0]
        .doc
        .clone()
        .expect("missing doc")
}

#[test]
fn test_unreachable_after_return() {
    let src = in_class("fn F() -> int { return 1; var int x = 2; }");
    assert!(has_code(&analyze_source(&src).0.diags, "LUM0320"));
}

#[test]
fn test_unreachable_after_throw() {
    let src = in_class("fn F() { throw new E(\"x\"); var int y = 1; }");
    assert!(has_code(&analyze_source(&src).0.diags, "LUM0320"));
}

#[test]
fn test_unreachable_only_first() {
    let src = in_class("fn F() -> int { return 1; var int a = 2; var int b = 3; }");
    assert_eq!(code_count(&analyze_source(&src).0.diags, "LUM0320"), 1);
}

#[test]
fn test_missing_return_void() {
    let src = in_class("fn F() { }");
    assert!(!has_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_missing_return_int_empty() {
    let src = in_class("fn F() -> int { }");
    assert!(has_error_code(&body_errors(&src), "LUM0321"));
}

fn has_error_code(diags: &[Diagnostic], code: &str) -> bool {
    diags
        .iter()
        .any(|d| d.code == code && d.severity == Severity::Error)
}

#[test]
fn test_missing_return_int_with_return() {
    let src = in_class("fn F() -> int { return 1; }");
    assert!(!has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_missing_return_if_else_both() {
    let src = in_class("fn F(b: bool) -> int { if (b) { return 1; } else { return 2; } }");
    assert!(!has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_missing_return_if_only_then() {
    let src = in_class("fn F(b: bool) -> int { if (b) { return 1; } }");
    assert!(has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_missing_return_throw() {
    let src = in_class("fn F() -> int { throw new E(\"x\"); }");
    assert!(!has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_missing_return_while_true() {
    let src = in_class("fn F() -> int { while (true) { } }");
    assert!(!has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_missing_return_while_true_with_break() {
    let src = in_class("fn F() -> int { while (true) { break; } }");
    assert!(has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_switch_all_return_with_default() {
    let src =
        in_class("fn F(x: int) -> int { switch (x) { case 1: return 1; default: return 2; } }");
    assert!(!has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_switch_all_return_no_default() {
    let src =
        in_class("fn F(x: int) -> int { switch (x) { case 1: return 1; case 2: return 2; } }");
    assert!(has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_try_all_return() {
    let src = in_class("fn F() -> int { try { return 1; } catch (e: Exception) { return 2; } }");
    assert!(!has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_try_missing_catch_return() {
    let src = in_class("fn F() -> int { try { return 1; } catch (e: Exception) { } }");
    assert!(has_error_code(&body_errors(&src), "LUM0321"));
}

#[test]
fn test_doc_summary_only() {
    let analyzed = analyze_source("/// *docs\n/// desc\n/// docs*\nclass C { }");
    assert_eq!(first_type_doc(&analyzed).summary, "desc");
}

#[test]
fn test_doc_with_params() {
    let analyzed = analyze_source(
        "/// *docs\n/// desc\n/// param[a]: 参数a\n/// param[b]: 参数b\n/// docs*\nclass C { }",
    );
    let doc = first_type_doc(&analyzed);
    assert_eq!(doc.params.len(), 2);
    assert_eq!(doc.params[0].0, "a");
    assert_eq!(doc.params[1].1, "参数b");
}

#[test]
fn test_doc_with_return() {
    let analyzed = analyze_source(
        "class C { /// *docs\n/// desc\n/// return: result\n/// docs*\nfn F() -> int { return 1; } }",
    );
    let doc = extract_docs(&analyzed.1, &analyzed.0.table).types[0].members[0]
        .doc
        .clone()
        .unwrap();
    assert_eq!(doc.returns.as_deref(), Some("result"));
}

#[test]
fn test_doc_with_throws() {
    let analyzed = analyze_source("/// *docs\n/// throws[Exception]: 错误\n/// docs*\nclass C { }");
    let doc = first_type_doc(&analyzed);
    assert_eq!(doc.throws.len(), 1);
    assert_eq!(doc.throws[0].0, "Exception");
}

#[test]
fn test_doc_deprecated() {
    let analyzed = analyze_source("/// *docs\n/// deprecated: use F2\n/// docs*\nclass C { }");
    assert_eq!(
        first_type_doc(&analyzed).deprecated.as_deref(),
        Some("use F2")
    );
}

#[test]
fn test_doc_multiline_summary() {
    let analyzed = analyze_source("/// *docs\n/// first\n/// second\n/// docs*\nclass C { }");
    assert_eq!(first_type_doc(&analyzed).summary, "first second");
}

#[test]
fn test_doc_malformed_param() {
    let mut sm = SourceMap::new();
    let source = "/// *docs\n/// param[a] 缺冒号\n/// docs*\nclass C { }";
    let fid = sm.add("test.lu", source);
    let pre = Preprocessor::run(source, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, _) = parse_source_file(tokens, fid, &sm);
    let analyzed = analyze(&ast, &mut sm, None);
    let (_, diags) = extract_docs_with_diags(&ast, &analyzed.table);
    assert!(diags
        .iter()
        .any(|d| d.code == "LUM0322" && d.severity == Severity::Warning));
}

#[test]
fn test_doc_on_class() {
    let analyzed = analyze_source("/// *docs\n/// shape\n/// docs*\nclass C { }");
    assert_eq!(first_type_doc(&analyzed).summary, "shape");
}

#[test]
fn test_example_lu_phase5_no_errors() {
    let analyzed = analyze_source(include_str!("../../../example.lu"));
    let errors: Vec<_> = analyzed
        .0
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}

#[test]
fn test_example_lu_docs_extracted() {
    let analyzed = analyze_source(include_str!("../../../example.lu"));
    let docs = extract_docs(&analyzed.1, &analyzed.0.table);
    let ishape = docs
        .types
        .iter()
        .find(|item| item.full_name == "Lumina.Example.Me.IShape")
        .expect("IShape docs");
    assert_eq!(ishape.doc.as_ref().unwrap().summary, "形状契约");
    let rect = docs
        .types
        .iter()
        .find(|item| item.full_name == "Lumina.Example.Me.Rect")
        .expect("Rect docs");
    let rect_doc = rect.doc.as_ref().unwrap();
    assert_eq!(rect_doc.summary, "矩形");
    assert_eq!(rect_doc.params.len(), 2);
    assert_eq!(rect_doc.params[0].0, "w");
    assert_eq!(rect_doc.params[1].0, "h");
}
