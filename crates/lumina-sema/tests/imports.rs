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
    let entries: [(&str, &str, Vec<&str>, &str); 3] = [
        ("List", "Lumina.Generic.List", vec!["T"], "Lumina.Generic"),
        (
            "Map",
            "Lumina.Generic.Map",
            vec!["K", "V"],
            "Lumina.Generic",
        ),
        ("File", "IO.File", Vec::new(), "IO"),
    ];
    for (name, full_name, generics, namespace) in entries {
        let id = TypeId(table.types.len() as u32);
        table.types.push(TypeInfo {
            id,
            name: Ident::new(name, dummy_span()),
            full_name: full_name.to_owned(),
            kind: TypeKind::Class,
            parent_ns: namespace
                .split('.')
                .map(|part| Ident::new(part, dummy_span()))
                .collect(),
            visibility: Visibility::Public,
            generics: generics
                .iter()
                .map(|param| Ident::new(*param, dummy_span()))
                .collect(),
            extends: Vec::new(),
            members: MemberTable::default(),
            doc: None,
            span: dummy_span(),
            extends_resolved: Vec::new(),
            where_constraints: Vec::new(),
        });
        table
            .name_to_ty
            .insert(full_name.to_owned(), SemTy::Class(id));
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

#[test]
fn test_var_undefined_type_in_body() {
    let result = analyze_source("class P { static fn F() { var Zzz<int> l; } }");
    assert!(
        result.diags.iter().any(|d| d.code == "LUM0501"),
        "expected LUM0501 for `var Zzz<int> l;` inside a body, got {:?}",
        result.diags.iter().map(|d| d.code).collect::<Vec<_>>()
    );
}

#[test]
fn test_expr_undefined_type_in_body() {
    let result = analyze_source("class P { static fn F() { File.Exists(\"a\"); } }");
    assert!(
        result.diags.iter().any(|d| d.code == "LUM0501"),
        "expected LUM0501 for `File.Exists` without `import IO;`, got {:?}",
        result.diags.iter().map(|d| d.code).collect::<Vec<_>>()
    );
}

#[test]
fn test_var_defined_type_in_body() {
    let result = analyze_source("class P { static fn F() { var Array<int> a = []; } }");
    assert!(
        result.diags.iter().all(|d| d.code != "LUM0501"),
        "`Array<int>` is builtin and must resolve"
    );
}

#[test]
fn test_import_gates_types() {
    let result = analyze_source("import IO; class P { static fn F() { File.Exists(\"a\"); } }");
    assert!(
        result.diags.iter().all(|d| d.code != "LUM0501"),
        "`File` must resolve after `import IO;`, got {:?}",
        result.diags.iter().map(|d| d.code).collect::<Vec<_>>()
    );
}
