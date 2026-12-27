use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{analyze, AnalysisResult, ConstValue, TypeInfo};
use lumina_stdlib::inject_builtins;

fn analyze_source(src: &str) -> AnalysisResult {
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
    analyze(&ast, &mut sm, Some(inject_builtins))
}

fn find_type<'a>(result: &'a AnalysisResult, full_name: &str) -> &'a TypeInfo {
    result
        .table
        .types
        .iter()
        .find(|info| info.full_name == full_name)
        .unwrap_or_else(|| panic!("missing built-in type {full_name}"))
}

#[test]
fn test_inject_registers_types() {
    let result = analyze_source("class P {}");
    for full_name in [
        "System.Object",
        "System.String",
        "System.Console",
        "System.Math",
    ] {
        assert!(
            result
                .table
                .name_to_ty
                .contains_key(full_name),
            "missing {full_name}"
        );
    }
    assert!(result.table.name_to_ty.contains_key("Console"));
    assert!(result.table.name_to_ty.contains_key("Math"));
    let system = result.table.root.children.get("System").expect("System namespace");
    assert_eq!(system.types.len(), 20);
}

#[test]
fn test_inject_registers_methods() {
    let result = analyze_source("class P {}");
    assert_eq!(result.table.flat_methods.len(), 147);
    let console = find_type(&result, "System.Console");
    assert_eq!(
        console
            .members
            .methods
            .get("Named(WriteLine)")
            .map_or(0, Vec::len),
        4
    );
    let string = find_type(&result, "System.String");
    assert!(string.members.properties.contains_key("Length"));
    assert!(result
        .table
        .flat_methods
        .iter()
        .all(|method| method.declaring_ty.0 < 34));
}

#[test]
fn test_inject_registers_consts() {
    let result = analyze_source("class P {}");
    let math = find_type(&result, "System.Math");
    assert_eq!(
        math.members.consts.get("PI").and_then(|c| c.value.clone()),
        Some(ConstValue::Double(std::f64::consts::PI))
    );
    assert_eq!(
        math.members.consts.get("E").and_then(|c| c.value.clone()),
        Some(ConstValue::Double(std::f64::consts::E))
    );
}

#[test]
fn test_user_program_uses_console() {
    let result = analyze_source(
        "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }",
    );
    assert!(
        result.diags.iter().all(|d| d.code != "LUM0501"),
        "unexpected diagnostics: {:#?}",
        result.diags
    );
    assert!(
        result.diags.iter().all(|d| d.severity != Severity::Error),
        "analysis errors: {:#?}",
        result.diags
    );
}

#[test]
fn test_string_length_property() {
    let result = analyze_source(
        "class P { static fn F() -> int { var string s = \"abc\"; var int n = s.Length; return n; } }",
    );
    assert!(
        result.diags.iter().all(|d| d.severity != Severity::Error),
        "analysis errors: {:#?}",
        result.diags
    );
}
