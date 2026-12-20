use lumina_diag::{render, Diagnostic, Label, Severity, SourceMap, Span, Suggestion};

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
        span,
        labels: vec![Label {
            span,
            message: "expected ')'".to_owned(),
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
        "   = 建议: 插入 ')'\n",
        "   | - fn Foo(\n",
        "   | + fn Foo()\n",
        "   = hint: run `lumina --explain LUM0001` for details\n",
    );

    assert_eq!(render(&diagnostic, &sm), expected);
}

#[test]
fn render_places_two_labels_on_the_same_line_on_separate_rows() {
    let mut sm = SourceMap::new();
    let file = sm.add("t.lu", "let x = 1;");
    let diagnostic = Diagnostic {
        code: "LUM0002",
        severity: Severity::Error,
        message: "two labels".to_owned(),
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
            },
            Label {
                span: Span {
                    file,
                    start: 0,
                    end: 1,
                },
                message: "first".to_owned(),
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
        span,
        labels: vec![Label {
            span,
            message: "crosses lines".to_owned(),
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
    let mut sm = SourceMap::new();
    let file = sm.add("t.lu", "var int x = 1;");
    let diagnostic = Diagnostic {
        code: "LUM0304",
        severity: Severity::Error,
        message: "type mismatch".to_owned(),
        span: Span { file, start: 0, end: 1 },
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
