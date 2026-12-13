use std::collections::HashMap;

use lumina_ast::{Ident, Visibility};
use lumina_diag::{Diagnostic, FileId, Severity, SourceMap, Span};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{
    analyze, AnalysisResult, BuiltinInjector, FlatMethod, MemberTable, NamespaceNode, SemTy,
    TypeId, TypeInfo, TypeKind,
};

fn dummy_span() -> Span {
    Span {
        file: FileId(0),
        start: 0,
        end: 0,
    }
}

fn inject_fake(
    types: &mut Vec<TypeInfo>,
    name_to_ty: &mut HashMap<String, SemTy>,
    _root_ns: &mut NamespaceNode,
    _flat_methods: &mut Vec<FlatMethod>,
    _diags: &mut Vec<Diagnostic>,
) {
    let id = TypeId(types.len() as u32);
    types.push(TypeInfo {
        id,
        name: Ident::new("Fake", dummy_span()),
        full_name: "Fake".to_owned(),
        kind: TypeKind::Class,
        parent_ns: Vec::new(),
        visibility: Visibility::Public,
        generics: Vec::new(),
        extends: Vec::new(),
        members: MemberTable::default(),
        doc: None,
        span: dummy_span(),
        extends_resolved: Vec::new(),
        where_constraints: Vec::new(),
    });
    name_to_ty.insert("Fake".to_owned(), SemTy::Class(id));
}

fn analyze_source(src: &str, inject: Option<BuiltinInjector>) -> AnalysisResult {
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
    analyze(&ast, &sm, inject)
}

#[test]
fn test_inject_builtins_empty() {
    let result = analyze_source("class C { var x: Fake; }", None);
    assert!(result.diags.iter().any(|d| d.code == "LUM0501"));
}

#[test]
fn test_inject_builtins_simple() {
    let result = analyze_source(
        "class C { var x: Fake; }",
        Some(inject_fake as BuiltinInjector),
    );
    assert!(
        result.diags.iter().all(|d| d.code != "LUM0501"),
        "unexpected undefined type: {:#?}",
        result.diags
    );
    assert_eq!(result.table.types.len(), 2);
    assert_eq!(result.table.types[1].full_name, "C");
}
