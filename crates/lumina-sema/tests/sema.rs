use lumina_ast::MethodName;
use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{analyze, AnalysisResult, SemTy, TypeId, TypeInfo, TypeKind};

fn analyze_source(src: &str) -> AnalysisResult {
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
    analyze(&ast, &mut sm, None)
}

fn has_error(diags: &[Diagnostic], code: &str) -> bool {
    diags
        .iter()
        .any(|d| d.code == code && d.severity == Severity::Error)
}

fn has_warning(diags: &[Diagnostic], code: &str) -> bool {
    diags
        .iter()
        .any(|d| d.code == code && d.severity == Severity::Warning)
}

fn type_info<'a>(result: &'a AnalysisResult, full_name: &str) -> &'a TypeInfo {
    result
        .table
        .types
        .iter()
        .find(|info| info.full_name == full_name)
        .unwrap_or_else(|| panic!("missing type {full_name}"))
}

fn class_id(result: &AnalysisResult, name: &str) -> TypeId {
    match result.table.name_to_ty[name] {
        SemTy::Class(id) => id,
        _ => panic!("expected class {name}"),
    }
}

#[test]
fn test_empty_file() {
    let result = analyze_source("");
    assert!(result.table.types.is_empty());
    assert!(result.diags.is_empty());
}

#[test]
fn test_simple_class() {
    let result = analyze_source("class C { }");
    assert!(result.table.name_to_ty.contains_key("C"));
    assert_eq!(type_info(&result, "C").kind, TypeKind::Class);
}

#[test]
fn test_namespace_path() {
    let result = analyze_source("namespace A.B; class C { }");
    assert_eq!(type_info(&result, "A.B.C").full_name, "A.B.C");
}

#[test]
fn test_namespace_block() {
    let result = analyze_source("namespace A { class C { } }");
    assert_eq!(type_info(&result, "A.C").full_name, "A.C");
}

#[test]
fn test_nested_namespace() {
    let result = analyze_source("namespace A { namespace B { class C { } } }");
    assert_eq!(type_info(&result, "A.B.C").full_name, "A.B.C");
}

#[test]
fn test_type_duplicate() {
    let result = analyze_source("class C { } class C { }");
    assert!(has_error(&result.diags, "LUM0503"));
    assert_eq!(result.table.types.len(), 1);
}

#[test]
fn test_type_duplicate_across_namespaces() {
    let result = analyze_source("namespace A { class C {} } namespace B { class C {} }");
    assert!(!has_error(&result.diags, "LUM0503"));
    assert_eq!(result.table.types.len(), 2);
}

#[test]
fn test_interface_kind() {
    let result = analyze_source("class IFoo: Interface { }");
    assert_eq!(type_info(&result, "IFoo").kind, TypeKind::Interface);
}

#[test]
fn test_struct_kind() {
    let result = analyze_source("struct S { }");
    assert_eq!(type_info(&result, "S").kind, TypeKind::Struct);
}

#[test]
fn test_enum_variants() {
    let result = analyze_source("enum E { A, B, C }");
    let names: Vec<&str> = type_info(&result, "E")
        .members
        .enums
        .iter()
        .map(|variant| variant.name.as_str())
        .collect();
    assert_eq!(names, vec!["A", "B", "C"]);
}

fn field_ty<'a>(result: &'a AnalysisResult, type_name: &str, field: &str) -> &'a SemTy {
    &type_info(result, type_name).members.fields[field].ty
}

#[test]
fn test_field_type_primitive() {
    let result = analyze_source("class C { var x: int; }");
    assert_eq!(field_ty(&result, "C", "x"), &SemTy::Int);
}

#[test]
fn test_field_type_user() {
    let result = analyze_source("class A { } class B { var a: A; }");
    let id = class_id(&result, "A");
    assert_eq!(field_ty(&result, "B", "a"), &SemTy::Class(id));
}

#[test]
fn test_field_type_undefined() {
    let result = analyze_source("class C { var x: Unknown; }");
    assert_eq!(field_ty(&result, "C", "x"), &SemTy::Error);
    assert!(has_warning(&result.diags, "LUM0501"));
}

#[test]
fn test_field_type_forward_ref() {
    let result = analyze_source("class B { var a: A; } class A { }");
    let id = class_id(&result, "A");
    assert_eq!(field_ty(&result, "B", "a"), &SemTy::Class(id));
}

#[test]
fn test_field_type_generic_array() {
    let result = analyze_source("class C { var xs: Array<int>; }");
    assert_eq!(
        field_ty(&result, "C", "xs"),
        &SemTy::Array(Box::new(SemTy::Int))
    );
}

#[test]
fn test_field_type_nested_array() {
    let result = analyze_source("class C { var xs: Array<Array<int>>; }");
    assert_eq!(
        field_ty(&result, "C", "xs"),
        &SemTy::Array(Box::new(SemTy::Array(Box::new(SemTy::Int))))
    );
}

#[test]
fn test_field_type_nullable() {
    let result = analyze_source("class C { var x: int?; }");
    assert_eq!(
        field_ty(&result, "C", "x"),
        &SemTy::Nullable(Box::new(SemTy::Int))
    );
}

#[test]
fn test_field_type_function() {
    let result = analyze_source("class C { var f: (int, int) => int; }");
    assert_eq!(
        field_ty(&result, "C", "f"),
        &SemTy::Function {
            params: vec![SemTy::Int, SemTy::Int],
            ret: Box::new(SemTy::Int),
        }
    );
}

#[test]
fn test_method_params_and_ret() {
    let result = analyze_source("class C { fn F(a: int) -> string; }");
    let methods = &type_info(&result, "C").members.methods["Named(F)"];
    assert_eq!(methods.len(), 1);
    assert_eq!(methods[0].params[0].1, SemTy::Int);
    assert_eq!(methods[0].ret, SemTy::String);
}

#[test]
fn test_method_construct() {
    let result = analyze_source("class C { fn _init() { } }");
    let methods = &type_info(&result, "C").members.methods["Constructor"];
    assert!(matches!(methods[0].name, MethodName::Constructor));
}

#[test]
fn test_method_overload_ok() {
    let result = analyze_source("class C { fn F(a: int); fn F(a: string); }");
    assert!(!has_error(&result.diags, "LUM0504"));
    assert_eq!(type_info(&result, "C").members.methods["Named(F)"].len(), 2);
}

#[test]
fn test_method_overload_conflict() {
    let result = analyze_source("class C { fn F(a: int); fn F(a: int); }");
    assert!(has_error(&result.diags, "LUM0504"));
}

#[test]
fn test_method_static() {
    let result = analyze_source("class C { static fn F(); }");
    assert!(type_info(&result, "C").members.methods["Named(F)"][0].is_static);
}

#[test]
fn test_property() {
    let result = analyze_source("class C { prop X: int { get { } set(v) { } } }");
    let property = &type_info(&result, "C").members.properties["X"];
    assert!(property.has_getter && property.has_setter);
}

#[test]
fn test_property_auto() {
    let result = analyze_source("class C { prop X: int = 0; }");
    let property = &type_info(&result, "C").members.properties["X"];
    assert!(!property.has_getter && !property.has_setter);
}

#[test]
fn test_extends_preserved() {
    let result = analyze_source("class D extends B { }");
    let info = type_info(&result, "D");
    assert_eq!(info.extends.len(), 1);
}

#[test]
fn test_example_lu_collects_types() {
    let result = analyze_source(include_str!("../../../example.lu"));
    for name in [
        "Lumina.Example.Me.IShape",
        "Lumina.Example.Me.Rect",
        "Lumina.Example.Me.Vector2",
        "Lumina.Example.Me.Box",
        "Lumina.Example.Me.Color",
        "Lumina.Example.Me.Program",
        "Lumina.Example.Util.Helper",
    ] {
        let _ = type_info(&result, name);
    }
}

#[test]
fn test_example_lu_no_errors() {
    let result = analyze_source(include_str!("../../../example.lu"));
    let errors: Vec<_> = result
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}

#[test]
fn test_sema_dotnet_type_no_lum0501() {
    let result = analyze_source(
        "class C { public fn F() -> int { var DotNet.System.String s; return 0; } }",
    );
    assert!(
        !has_warning(&result.diags, "LUM0501") && !has_error(&result.diags, "LUM0501"),
        "diags: {:#?}",
        result.diags
    );
}

#[test]
fn test_sema_dotnet_call_no_lum0302() {
    let result = analyze_source(
        "class C { public static fn Main() -> int { DotNet.System.Console.WriteLine(\"Hi\"); return 0; } }",
    );
    assert!(
        !has_error(&result.diags, "LUM0302") && !has_warning(&result.diags, "LUM0501"),
        "diags: {:#?}",
        result.diags
    );
}
