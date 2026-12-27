use lumina_ast::{Ident, Visibility};
use lumina_diag::{Diagnostic, FileId, SourceMap, Span};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{
    analyze, AnalysisResult, BuiltinInjector, MemberTable, SemTy, SymbolTable, TypeId, TypeInfo,
    TypeKind,
};

fn dummy_span() -> Span {
    Span {
        file: FileId(0),
        start: 0,
        end: 0,
    }
}

fn injector(table: &mut SymbolTable, _sm: &mut SourceMap, _diags: &mut Vec<Diagnostic>) {
    for (name, generics) in [("List", vec!["T"]), ("Map", vec!["K", "V"])] {
        let id = TypeId(table.types.len() as u32);
        table.types.push(TypeInfo {
            id,
            name: Ident::new(name, dummy_span()),
            full_name: format!("Lumina.Generic.{name}"),
            kind: TypeKind::Class,
            parent_ns: vec![Ident::new("Lumina", dummy_span()), Ident::new("Generic", dummy_span())],
            visibility: Visibility::Public,
            generics: generics.iter().map(|g| Ident::new(*g, dummy_span())).collect(),
            extends: Vec::new(),
            members: MemberTable::default(),
            doc: None,
            span: dummy_span(),
            extends_resolved: Vec::new(),
            where_constraints: Vec::new(),
        });
        table
            .name_to_ty
            .insert(format!("Lumina.Generic.{name}"), SemTy::Class(id));
    }
}

fn analyze_source(src: &str) -> AnalysisResult {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).expect("preprocess should succeed");
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, _) = parse_source_file(tokens, fid, &sm);
    analyze(&ast, &mut sm, Some(injector as BuiltinInjector))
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

#[test]
fn test_import_list_shortname() {
    let result = analyze_source("import List; class C { var x: List<int>; }");
    assert!(result.table.name_to_ty.contains_key("List"));
    assert!(
        result.diags.iter().all(|d| d.code != "LUM0501"),
        "List<int> should resolve after `import List;`"
    );
}

#[test]
fn test_import_map_shortname() {
    let result = analyze_source("import Map; class C { var x: Map<string, int>; }");
    assert!(result.table.name_to_ty.contains_key("Map"));
    assert!(result.diags.iter().all(|d| d.code != "LUM0501"));
}

#[test]
fn test_import_dictionary_alias() {
    let result = analyze_source("import Dictionary; class C { var x: Dictionary<string, int>; }");
    let dict = result.table.name_to_ty.get("Dictionary").cloned();
    let map = result.table.name_to_ty.get("Lumina.Generic.Map").cloned();
    assert!(dict.is_some(), "Dictionary should be registered");
    assert_eq!(dict, map, "Dictionary should alias Map");
}

#[test]
fn test_import_unrelated_shortname() {
    let result = analyze_source("import Foo; class C {}");
    assert!(!result.table.name_to_ty.contains_key("Foo"));
}
