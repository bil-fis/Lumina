//! `@LuminaStd` handling: annotated declarations are skipped in user code.

use lumina_ast::SourceFile;
use lumina_diag::SourceMap;
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{
    analyze_files, collect_members, collect_type_names, has_lumina_std, SymbolTable,
};

fn parse(src: &str) -> (SourceFile, SourceMap) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).expect("preprocess should succeed");
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, diags) = parse_source_file(tokens, fid, &sm);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != lumina_diag::Severity::Error),
        "unexpected parse errors: {diags:?}"
    );
    (ast, sm)
}

fn collect(src: &str, skip_lumina_std: bool) -> SymbolTable {
    let (ast, _) = parse(src);
    let mut table = SymbolTable::new();
    let mut diags = Vec::new();
    collect_type_names(&ast, &mut table, &mut diags, skip_lumina_std);
    collect_members(&ast, &mut table, &mut diags, skip_lumina_std);
    table
}

#[test]
fn test_has_lumina_std_helper() {
    let (ast, _) = parse("@LuminaStd class Foo {}");
    let lumina_ast::Item::Class(class) = &ast.items[0] else {
        panic!("expected a class declaration");
    };
    assert!(has_lumina_std(&class.annotations));
    let (ast, _) = parse("class Bar {}");
    let lumina_ast::Item::Class(class) = &ast.items[0] else {
        panic!("expected a class declaration");
    };
    assert!(!has_lumina_std(&class.annotations));
}

#[test]
fn test_collect_type_names_skips_lumina_std() {
    let table = collect("@LuminaStd class Foo {}", true);
    assert!(
        !table.name_to_ty.contains_key("Foo"),
        "`@LuminaStd` class must not be collected"
    );
}

#[test]
fn test_collect_type_names_includes_lumina_std() {
    let table = collect("@LuminaStd class Foo {}", false);
    assert!(
        table.name_to_ty.contains_key("Foo"),
        "stdlib injection must collect `@LuminaStd` classes"
    );
}

#[test]
fn test_analyze_files_lumina_std_skipped() {
    let src = "class Console {} \n@LuminaStd class Foo {}";
    let (ast, mut sm) = parse(src);
    let result = analyze_files(&ast, &[], &mut sm, None);
    assert!(!result.table.name_to_ty.contains_key("Foo"));
    assert!(result.table.name_to_ty.contains_key("Console"));
    assert!(
        result.diags.iter().all(|d| d.code != "LUM0503"),
        "skipped declarations must not raise duplicate-type errors: {:?}",
        result
            .diags
            .iter()
            .map(|d| (d.code, d.message.as_str()))
            .collect::<Vec<_>>()
    );
}

#[test]
fn test_analyze_files_lumina_std_warning() {
    let (ast, mut sm) = parse("@LuminaStd class Foo {}");
    let result = analyze_files(&ast, &[], &mut sm, None);
    let warning = result
        .diags
        .iter()
        .find(|d| d.code == "LUM0705")
        .unwrap_or_else(|| panic!("expected LUM0705, got {:?}", codes(&result.diags)));
    assert_eq!(warning.severity, lumina_diag::Severity::Warning);
    assert!(warning.message.contains("standard library"));
    assert_eq!(warning.span.file, lumina_diag::FileId(0));
    assert_eq!(warning.span.start, 0, "span must cover `@LuminaStd`");
    assert!(warning.span.end > warning.span.start);
}

fn codes(diags: &[lumina_diag::Diagnostic]) -> Vec<&str> {
    diags.iter().map(|d| d.code).collect()
}
