use lumina_ast::Visibility;
use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{analyze, AnalysisResult, ConstValue, MethodInfo, SemTy, SymbolTable, TypeInfo};
use lumina_stdlib::inject_builtins;

fn injected_table() -> (SymbolTable, Vec<Diagnostic>) {
    let mut table = SymbolTable::new();
    let mut sm = SourceMap::new();
    let mut diags = Vec::new();
    inject_builtins(&mut table, &mut sm, &mut diags);
    (table, diags)
}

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

fn method_bucket<'a>(result: &'a AnalysisResult, full_name: &str, key: &str) -> &'a [MethodInfo] {
    find_type(result, full_name)
        .members
        .methods
        .get(key)
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("missing method bucket {full_name}.{key}"))
}

fn has_error(result: &AnalysisResult) -> bool {
    result
        .diags
        .iter()
        .any(|diag| diag.severity == Severity::Error)
}

#[test]
fn test_injected_type_and_method_counts() {
    let (table, diags) = injected_table();
    assert!(
        diags.iter().all(|diag| diag.severity != Severity::Error),
        "injection errors: {diags:#?}"
    );
    assert_eq!(table.types.len(), 34);
    assert_eq!(table.flat_methods.len(), 147);
}

#[test]
fn test_legacy_aliases_are_registered() {
    let (table, _) = injected_table();
    assert!(table.name_to_ty.contains_key("System.Text"));
    assert_eq!(table.name_to_ty["System.Text"], table.name_to_ty["Text"]);
    assert!(table.name_to_ty.contains_key("System.IO.Console"));
    assert_eq!(
        table.name_to_ty["System.IO.Console"],
        table.name_to_ty["System.Console"]
    );
    assert_eq!(
        table.name_to_ty["System.Collections.Generic.List"],
        table.name_to_ty["Lumina.Generic.List"]
    );
    assert_eq!(
        table.name_to_ty["System.Collections.Generic.Dictionary"],
        table.name_to_ty["Lumina.Generic.Map"]
    );
    assert_eq!(
        table.name_to_ty["System.General.DateTime"],
        table.name_to_ty["System.DateTime"]
    );
    assert_eq!(
        table.name_to_ty["System.Windows.Types.IntPtr"],
        table.name_to_ty["System.IntPtr"]
    );
}

#[test]
fn test_host_fn_idx_is_filled() {
    let result = analyze_source("class P {}");

    let writeline = method_bucket(&result, "System.Console", "Named(WriteLine)");
    let string_overload = writeline
        .iter()
        .find(|method| method.params.len() == 1 && method.params[0].1 == SemTy::String)
        .expect("WriteLine(string)");
    assert_eq!(string_overload.host_fn_idx, Some(5));

    let add = &method_bucket(&result, "Lumina.Generic.List", "Named(Add)")[0];
    assert_eq!(add.host_fn_idx, Some(15));

    let exception_ctors = method_bucket(&result, "Exception", "Constructor");
    let default_ctor = exception_ctors
        .iter()
        .find(|method| method.params.is_empty())
        .expect("Exception()");
    assert_eq!(default_ctor.host_fn_idx, Some(125));

    let divide_ctors = method_bucket(&result, "System.DivideByZeroException", "Constructor");
    let divide_default = divide_ctors
        .iter()
        .find(|method| method.params.is_empty())
        .expect("DivideByZeroException()");
    assert_eq!(divide_default.host_fn_idx, Some(125));
}

#[test]
fn test_exception_is_root_namespace_with_alias() {
    let result = analyze_source("class P {}");
    let exception = find_type(&result, "Exception");
    assert!(exception.parent_ns.is_empty());
    assert_eq!(exception.full_name, "Exception");
    assert!(result.table.name_to_ty.contains_key("System.Exception"));
    assert!(result.table.name_to_ty.contains_key("Exception"));

    let divide = find_type(&result, "System.DivideByZeroException");
    assert!(divide
        .extends_resolved
        .iter()
        .any(|extend| extend.ty == SemTy::Class(exception.id)));
}

#[test]
fn test_host_constructors_are_public() {
    let result = analyze_source(
        "class P { static fn F() { var Exception e = new Exception(\"x\"); var List<int> l = new List<int>(); } }",
    );
    assert!(!has_error(&result), "errors: {:#?}", result.diags);
    for ctor in method_bucket(&result, "Exception", "Constructor") {
        assert!(matches!(ctor.visibility, Visibility::Public));
    }
    for ctor in method_bucket(&result, "Lumina.Generic.List", "Constructor") {
        assert!(matches!(ctor.visibility, Visibility::Public));
    }
}

#[test]
fn test_collections_require_import() {
    let result = analyze_source("class P { var first: List<int>; }");
    assert!(
        result.diags.iter().any(|diag| diag.code == "LUM0501"),
        "expected LUM0501 without import, got {:#?}",
        result.diags
    );
}

#[test]
fn test_collections_available_after_import() {
    let result = analyze_source(
        "import List; class P { var first: List<int>; static fn F() { var List<int> l = new List<int>(); l.Add(1); } }",
    );
    assert!(
        result.diags.iter().all(|diag| diag.code != "LUM0501"),
        "unexpected LUM0501: {:#?}",
        result.diags
    );
    assert!(!has_error(&result), "errors: {:#?}", result.diags);
}

#[test]
fn test_io_types_require_import() {
    let gated = analyze_source("class P { static fn F(f: File) {} }");
    assert!(
        gated.diags.iter().any(|diag| diag.code == "LUM0501"),
        "expected LUM0501 for unimported File, got {:#?}",
        gated.diags
    );

    let imported = analyze_source("import IO; class P { static fn F(f: File) {} }");
    assert!(
        imported.diags.iter().all(|diag| diag.code != "LUM0501"),
        "unexpected LUM0501 after import: {:#?}",
        imported.diags
    );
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
