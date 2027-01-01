//! Tests for lowering `DotNet.` / `DotNet::` calls to `Op::CallClr`.

use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::Op;
use lumina_parser::parse_source_file;
use lumina_sema::analyze;

fn compile(src: &str) -> (lumina_lir::Program, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, lex_diags) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    let mut diags = lex_diags;
    diags.extend(parse_diags);
    if diags.iter().any(|d| d.severity == Severity::Error) {
        return (
            lumina_lir::Program {
                chunks: Vec::new(),
                entry: None,
                types: Vec::new(),
                fields: Vec::new(),
                methods: Vec::new(),
                host_functions: Vec::new(),
                extern_functions: Vec::new(),
                clr_methods: Vec::new(),
                clr_object_types: Vec::new(),
                clr_properties: Vec::new(),
                method_handles: Vec::new(),
                type_init_chunks: Vec::new(),
            },
            diags,
        );
    }
    let analyzed = analyze(&ast, &mut sm, Some(lumina_stdlib::inject_builtins));
    diags.extend(analyzed.diags.iter().cloned());
    let (program, lower_diags) = lumina_lowering::lower_program(
        &ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    diags.extend(lower_diags);
    (program, diags)
}

fn assert_clr_call(src: &str) {
    let (program, diags) = compile(src);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "errors: {errors:#?}");
    assert_eq!(program.clr_methods.len(), 1);
    let clr = &program.clr_methods[0];
    assert_eq!(clr.type_name, "System.Console");
    assert_eq!(clr.method_name, "WriteLine");
    assert_eq!(clr.param_tys, vec![lumina_lir::ValueType::String]);
    assert_eq!(clr.return_ty, None);
    let entry = program.chunks[program.entry.unwrap() as usize].clone();
    assert!(entry.ops.contains(&Op::CallClr(0)), "ops: {:?}", entry.ops);
}

#[test]
fn test_lower_dotnet_call() {
    assert_clr_call(
        "public class Program { @EntryMain public static fn Main() -> int { DotNet.System.Console.WriteLine(\"Hi\"); return 0; } }",
    );
}

#[test]
fn test_lower_dotnet_colon_call() {
    assert_clr_call(
        "public class Program { @EntryMain public static fn Main() -> int { DotNet::System.Console.WriteLine(\"Hi\"); return 0; } }",
    );
}

#[test]
fn test_lower_dotnet_non_void_return() {
    // `System.String.Concat` is outside the v0.1 CLR return allow-list, so
    // using its (unknown) result as a value reports `LUM0711`.
    let (_, diags) = compile(
        "public class Program { public static fn Main() -> int { var string s = DotNet.System.String.Concat(\"a\", \"b\"); return 0; } }",
    );
    assert!(
        diags
            .iter()
            .any(|d| d.code == "LUM0711" && d.severity == Severity::Error),
        "diags: {diags:#?}"
    );
}
