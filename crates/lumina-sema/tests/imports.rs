use std::collections::HashMap;

use lumina_ast::{Ident, Visibility};
use lumina_diag::{Diagnostic, FileId, SourceMap, Span};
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

fn inject_generic(types: &mut Vec<TypeInfo>, name_to_ty: &mut HashMap<String, SemTy>) {
    let id = TypeId(types.len() as u32);
    types.push(TypeInfo {
        id,
        name: Ident::new("List", dummy_span()),
        full_name: "Lumina.Generic.List".to_owned(),
        kind: TypeKind::Class,
        parent_ns: vec![Ident::new("Lumina", dummy_span()), Ident::new("Generic", dummy_span())],
        visibility: Visibility::Public,
        generics: vec![Ident::new("T", dummy_span())],
        extends: Vec::new(),
        members: MemberTable::default(),
        doc: None,
        span: dummy_span(),
        extends_resolved: Vec::new(),
        where_constraints: Vec::new(),
    });
    name_to_ty.insert("Lumina.Generic.List".to_owned(), SemTy::Class(id));
}

fn injector(
    types: &mut Vec<TypeInfo>,
    name_to_ty: &mut HashMap<String, SemTy>,
    _root: &mut NamespaceNode,
    _methods: &mut Vec<FlatMethod>,
    _diags: &mut Vec<Diagnostic>,
) {
    inject_generic(types, name_to_ty);
}

fn analyze_source(src: &str) -> AnalysisResult {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).expect("preprocess should succeed");
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, _) = parse_source_file(tokens, fid, &sm);
    analyze(&ast, &sm, Some(injector as BuiltinInjector))
}

#[test]
fn test_import_lumina_generic() {
    let result = analyze_source("import Lumina.Generic; class C {}");
    assert!(result.table.name_to_ty.contains_key("List"));
}

#[test]
fn test_no_import_no_list() {
    let result = analyze_source("class C { var x: List<int>; }");
    assert!(
        result.diags.iter().any(|d| d.code == "LUM0501"),
        "expected LUM0501 for unimported List"
    );
}
