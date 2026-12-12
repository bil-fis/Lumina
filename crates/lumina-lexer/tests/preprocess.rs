use lumina_lexer::Preprocessor;

#[test]
fn define_and_active_branch_keep_text_lines() {
    let source = "#define DEBUG\n#if DEBUG\nA\n#endif\nB\n";
    let result = Preprocessor::run(source, &[]).expect("preprocessing should succeed");

    assert_eq!(result.text, "\n\nA\n\nB\n");
    assert!(result.defined_symbols.contains("DEBUG"));
    assert_eq!(result.line_map.len(), 5);
    assert_eq!(result.line_map[2].original_line, 3);
    assert!(!result.line_map[2].from_macro);
}

#[test]
fn inactive_branch_outputs_blank_lines_and_keeps_mapping() {
    let source = "#if DEBUG\nA\n#endif\nB";
    let result = Preprocessor::run(source, &[]).expect("preprocessing should succeed");

    assert_eq!(result.text, "\n\n\nB");
    assert_eq!(result.line_map.len(), 4);
    assert_eq!(result.line_map[3].original_line, 4);
}

#[test]
fn else_branch_is_selected_when_condition_is_false() {
    let source = "#if FOO\nA\n#else\nB\n#endif";
    let result = Preprocessor::run(source, &[]).expect("preprocessing should succeed");

    assert_eq!(result.text, "\n\n\nB\n");
    assert!(!result.text.contains('A'));
}

#[test]
fn boolean_expression_uses_initial_defines_and_negation() {
    let source = "#if !DEBUG && (RELEASE || true)\nYES\n#else\nNO\n#endif\n";
    let result = Preprocessor::run(source, &["RELEASE"]).expect("preprocessing should succeed");

    assert!(result.text.contains("YES"));
    assert!(!result.text.contains("NO"));
}

#[test]
fn duplicate_define_is_idempotent() {
    let source = "#define A\n#define A\n#if A\nX\n#endif\n";
    let result = Preprocessor::run(source, &["B"]).expect("preprocessing should succeed");

    assert!(result.defined_symbols.contains("A"));
    assert!(result.defined_symbols.contains("B"));
    assert_eq!(result.text, "\n\n\nX\n\n");
}

#[test]
fn unsupported_expression_reports_lum0101() {
    let diagnostics = Preprocessor::run("#if VERSION >= 2\nA\n#endif\n", &[]).unwrap_err();

    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "LUM0101");
}

#[test]
fn unmatched_conditional_directives_report_lum0102() {
    let extra = Preprocessor::run("#endif\n", &[]).unwrap_err();
    let missing = Preprocessor::run("#if X\nA\n", &[]).unwrap_err();

    assert_eq!(extra[0].code, "LUM0102");
    assert_eq!(missing[0].code, "LUM0102");
}

#[test]
fn example_lu_keeps_original_line_count() {
    let source = include_str!("../../../example.lu");
    let result = Preprocessor::run(source, &["DEBUG"]).expect("example.lu should preprocess");

    assert_eq!(result.text.lines().count(), source.lines().count());
    assert_eq!(result.line_map.len(), source.lines().count());
}
