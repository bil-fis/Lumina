use lumina_diag::{render, Diagnostic, FileId, Label, Severity, SourceMap, Span, Suggestion};
use std::sync::Once;

static ENGLISH_LOCALE: Once = Once::new();

/// Rendering tests assert English diagnostic text; pin the locale so they are
/// independent of the host OS language.
fn use_english() {
    ENGLISH_LOCALE.call_once(|| lumina_diag::i18n::set_lang(Some("en".to_owned())));
}

#[test]
fn add_stores_text_and_assigns_incrementing_file_ids() {
    let mut sm = SourceMap::new();
    let first = sm.add("first.lu", "hello");
    let second = sm.add("second.lu", "world");

    assert_eq!(first.0, 0);
    assert_eq!(second.0, 1);
    assert_eq!(sm.text(first), "hello");
    assert_eq!(sm.text(second), "world");
    assert_eq!(sm.file(first).name, "first.lu");
    assert_eq!(sm.file(second).name, "second.lu");
}

#[test]
fn line_col_counts_unicode_characters_not_bytes() {
    let mut sm = SourceMap::new();
    let file = sm.add("unicode.lu", "中文abc");

    let (start, end) = sm.line_col(Span {
        file,
        start: 6,
        end: 7,
    });

    assert_eq!((start.line, start.col), (1, 3));
    assert_eq!((end.line, end.col), (1, 4));
}

#[test]
fn line_col_handles_spans_crossing_multiple_lines() {
    let mut sm = SourceMap::new();
    let file = sm.add("multi.lu", "abc\ndef\nghi\n");

    let (start, end) = sm.line_col(Span {
        file,
        start: 1,
        end: 10,
    });

    assert_eq!((start.line, start.col), (1, 2));
    assert_eq!((end.line, end.col), (3, 3));
}

#[test]
fn line_text_returns_the_requested_line_without_line_endings() {
    let mut sm = SourceMap::new();
    let file = sm.add("lines.lu", "abc\ndef\nghi\n");
    let crlf = sm.add("crlf.lu", "one\r\ntwo");

    assert_eq!(sm.line_text(file, 1), "abc");
    assert_eq!(sm.line_text(file, 2), "def");
    assert_eq!(sm.line_text(file, 3), "ghi");
    assert_eq!(sm.line_text(file, 4), "");
    assert_eq!(sm.line_text(file, 0), "");
    assert_eq!(sm.line_text(crlf, 1), "one");
    assert_eq!(sm.line_text(crlf, 2), "two");
}

#[test]
fn render_full_diagnostic_matches_expected_text() {
    use_english();
    let mut sm = SourceMap::new();
    let file = sm.add("example.lu", "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\nfn Foo(\n");
    let span = Span {
        file,
        start: 28,
        end: 29,
    };
    let diagnostic = Diagnostic {
        code: "LUM0001",
        severity: Severity::Error,
        message: "unexpected token".to_owned(),
        message_key: None,
        message_args: Default::default(),
        span,
        labels: vec![Label {
            span,
            message: "expected ')'".to_owned(),
            message_key: None,
            message_args: Default::default(),
        }],
        notes: vec!["第一条 note".to_owned(), "第二条 note".to_owned()],
        suggestions: vec![Suggestion {
            span: Span {
                file,
                start: 24,
                end: 31,
            },
            replacement: "fn Foo()".to_owned(),
            message: "插入 ')'".to_owned(),
        }],
    };

    let expected = concat!(
        "error[LUM0001]: unexpected token\n",
        " --> example.lu:12:5\n",
        "   |\n",
        "12 | fn Foo(\n",
        "   |     ^ expected ')'\n",
        "   = note: 第一条 note\n",
        "   = note: 第二条 note\n",
        "   = suggestion: 插入 ')'\n",
        "   | - fn Foo(\n",
        "   | + fn Foo()\n",
        "   = hint: run `lumina --explain LUM0001` for details\n",
    );

    assert_eq!(render(&diagnostic, &sm), expected);
}

#[test]
fn render_places_two_labels_on_the_same_line_on_separate_rows() {
    use_english();
    let mut sm = SourceMap::new();
    let file = sm.add("t.lu", "let x = 1;");
    let diagnostic = Diagnostic {
        code: "LUM0002",
        severity: Severity::Error,
        message: "two labels".to_owned(),
        message_key: None,
        message_args: Default::default(),
        span: Span {
            file,
            start: 0,
            end: 1,
        },
        labels: vec![
            Label {
                span: Span {
                    file,
                    start: 8,
                    end: 9,
                },
                message: "second".to_owned(),
                message_key: None,
                message_args: Default::default(),
            },
            Label {
                span: Span {
                    file,
                    start: 0,
                    end: 1,
                },
                message: "first".to_owned(),
                message_key: None,
                message_args: Default::default(),
            },
        ],
        notes: Vec::new(),
        suggestions: Vec::new(),
    };

    let expected = concat!(
        "error[LUM0002]: two labels\n",
        " --> t.lu:1:1\n",
        "  |\n",
        "1 | let x = 1;\n",
        "  | ^ first\n",
        "  |         ^ second\n",
        "   = hint: run `lumina --explain LUM0002` for details\n",
    );

    assert_eq!(render(&diagnostic, &sm), expected);
}

#[test]
fn render_marks_every_line_covered_by_a_multiline_span() {
    use_english();
    let mut sm = SourceMap::new();
    let file = sm.add("t.lu", "abc\ndef\nghi\n");
    let span = Span {
        file,
        start: 1,
        end: 10,
    };
    let diagnostic = Diagnostic {
        code: "LUM0003",
        severity: Severity::Warning,
        message: "cross line".to_owned(),
        message_key: None,
        message_args: Default::default(),
        span,
        labels: vec![Label {
            span,
            message: "crosses lines".to_owned(),
            message_key: None,
            message_args: Default::default(),
        }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    };

    let expected = concat!(
        "warning[LUM0003]: cross line\n",
        " --> t.lu:1:2\n",
        "  |\n",
        "1 | abc\n",
        "  |  ^^ crosses lines\n",
        "2 | def\n",
        "  | ^^^\n",
        "3 | ghi\n",
        "  | ^^\n",
        "   = hint: run `lumina --explain LUM0003` for details\n",
    );

    assert_eq!(render(&diagnostic, &sm), expected);
}

#[test]
fn test_render_has_hint() {
    use_english();
    let mut sm = SourceMap::new();
    let file = sm.add("t.lu", "var int x = 1;");
    let diagnostic = Diagnostic {
        code: "LUM0304",
        severity: Severity::Error,
        message: "type mismatch".to_owned(),
        message_key: None,
        message_args: Default::default(),
        span: Span {
            file,
            start: 0,
            end: 1,
        },
        labels: Vec::new(),
        notes: Vec::new(),
        suggestions: Vec::new(),
    };
    let rendered = render(&diagnostic, &sm);
    assert!(
        rendered.contains("= hint: run `lumina --explain LUM0304` for details"),
        "rendered: {rendered}"
    );
}

fn i18n_diagnostic() -> Diagnostic {
    use std::collections::HashMap;
    let mut sm = SourceMap::new();
    let file = sm.add("example.lu", "var int x = \"hello\";");
    let _ = file;
    Diagnostic {
        code: "LUM0304",
        severity: Severity::Error,
        message: "type mismatch".to_owned(),
        message_key: Some("LUM0304.message".into()),
        message_args: HashMap::from([
            ("expected".to_owned(), "int".to_owned()),
            ("got".to_owned(), "string".to_owned()),
            ("context".to_owned(), "Main".to_owned()),
            ("type_a".to_owned(), "string".to_owned()),
            ("type_b".to_owned(), "int".to_owned()),
        ]),
        span: Span {
            file: FileId(0),
            start: 12,
            end: 19,
        },
        labels: vec![Label {
            span: Span {
                file: FileId(0),
                start: 12,
                end: 19,
            },
            message: "expected int, found string".to_owned(),
            message_key: Some("LUM0304.label".into()),
            message_args: HashMap::from([
                ("expected".to_owned(), "int".to_owned()),
                ("got".to_owned(), "string".to_owned()),
            ]),
        }],
        notes: vec!["in function Main, string cannot be converted to int".to_owned()],
        suggestions: Vec::new(),
    }
}

#[test]
fn test_render_with_lang_zh_cn() {
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_lang(&i18n_diagnostic(), &sm, "zh-CN");
    assert!(rendered.contains("类型不匹配"), "{rendered}");
    assert!(rendered.contains("期望 int，实际 string"), "{rendered}");
    assert!(rendered.contains("= 附注:"), "{rendered}");
}

#[test]
fn test_render_with_lang_en() {
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_lang(&i18n_diagnostic(), &sm, "en");
    assert!(rendered.contains("type mismatch"), "{rendered}");
    assert!(
        rendered.contains("expected int, found string"),
        "{rendered}"
    );
}

#[test]
fn test_render_fallback_english() {
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_lang(&i18n_diagnostic(), &sm, "ja");
    assert!(rendered.contains("type mismatch"), "{rendered}");
}

#[test]
fn test_render_color_on() {
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_options(&i18n_diagnostic(), &sm, "en", true);
    assert!(rendered.contains("\x1b["), "{rendered:?}");
    assert!(
        rendered.contains(lumina_diag::color::error()),
        "{rendered:?}"
    );
    assert!(
        rendered.contains(lumina_diag::color::muted()),
        "{rendered:?}"
    );
}

#[test]
fn test_render_color_off() {
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_options(&i18n_diagnostic(), &sm, "en", false);
    assert!(!rendered.contains("\x1b["), "{rendered:?}");
}

#[test]
fn test_render_i18n_message_args() {
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_lang(&i18n_diagnostic(), &sm, "zh-CN");
    assert!(rendered.contains("期望 int，实际 string"), "{rendered}");
    assert!(!rendered.contains("{expected}"), "{rendered}");
}

#[test]
fn test_render_i18n_label() {
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_lang(&i18n_diagnostic(), &sm, "zh-CN");
    assert!(rendered.contains("期望 int，实际 string"), "{rendered}");
}

#[test]
fn test_render_i18n_note() {
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_lang(&i18n_diagnostic(), &sm, "zh-CN");
    assert!(
        rendered.contains("= 附注: 期望 int，实际 string"),
        "{rendered}"
    );
}

#[test]
fn test_render_i18n_hint() {
    let mut d = i18n_diagnostic();
    d.code = "LUM0304";
    let mut sm = SourceMap::new();
    sm.add("example.lu", "var int x = \"hello\";");
    let rendered = lumina_diag::render_with_lang(&d, &sm, "zh-CN");
    assert!(rendered.contains("= 提示:"), "{rendered}");
    assert!(rendered.contains("LUM0304"), "{rendered}");
}

fn lexer_style_diagnostic(code: &'static str, message: &str) -> Diagnostic {
    let mut sm = SourceMap::new();
    let file = sm.add("t.lu", "var int x = 0xGG;");
    let _ = sm;
    Diagnostic {
        code,
        severity: Severity::Error,
        message: message.to_owned(),
        message_key: Some(format!("{code}.message")),
        message_args: Default::default(),
        span: Span {
            file,
            start: 12,
            end: 14,
        },
        labels: vec![Label {
            span: Span {
                file,
                start: 12,
                end: 14,
            },
            message: message.to_owned(),
            message_key: Some(format!("{code}.label")),
            message_args: Default::default(),
        }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    }
}

#[test]
fn test_render_error_zh_cn() {
    let mut sm = SourceMap::new();
    sm.add("t.lu", "var int x = 0xGG;");
    let diagnostic = lexer_style_diagnostic("LUM0201", "invalid number literal");
    let rendered = lumina_diag::render_with_lang(&diagnostic, &sm, "zh-CN");
    assert!(
        rendered.contains("错误[LUM0201]: 无效的数字字面量"),
        "{rendered}"
    );
    assert!(rendered.contains("^^ 无效的数字字面量"), "{rendered}");
}

#[test]
fn test_render_hint_label_zh_cn() {
    let mut sm = SourceMap::new();
    sm.add("t.lu", "var int x = 0xGG;");
    let diagnostic = lexer_style_diagnostic("LUM0201", "invalid number literal");
    let rendered = lumina_diag::render_with_lang(&diagnostic, &sm, "zh-CN");
    assert!(rendered.contains("= 提示:"), "{rendered}");
    assert!(!rendered.contains("= hint:"), "{rendered}");
}

#[test]
fn test_render_error_en() {
    let mut sm = SourceMap::new();
    sm.add("t.lu", "var int x = 0xGG;");
    let diagnostic = lexer_style_diagnostic("LUM0201", "invalid number literal");
    let rendered = lumina_diag::render_with_lang(&diagnostic, &sm, "en");
    assert!(
        rendered.contains("error[LUM0201]: Invalid number literal"),
        "{rendered}"
    );
    assert!(rendered.contains("= hint:"), "{rendered}");
}
