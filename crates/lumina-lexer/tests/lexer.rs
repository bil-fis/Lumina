use lumina_diag::FileId;
use lumina_lexer::TokenKind::*;
use lumina_lexer::{Lexer, Preprocessor, TokenKind};

fn non_eof(text: &str) -> Vec<lumina_lexer::Token> {
    let mut lexer = Lexer::new(text, FileId(0));
    let (tokens, diagnostics) = lexer.tokenize();
    assert!(
        diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        diagnostics
    );
    tokens
        .into_iter()
        .filter(|token| token.kind != Eof)
        .collect()
}

fn kinds(text: &str) -> Vec<TokenKind> {
    non_eof(text).into_iter().map(|token| token.kind).collect()
}

#[test]
fn test_int_literals() {
    let tokens = non_eof("0 42 0xFF 0b1010 0o755 1_000_000 9_000_000_000L");
    let values: Vec<&str> = tokens
        .iter()
        .map(|token| token.value.as_deref().unwrap())
        .collect();

    assert!(tokens.iter().all(|token| token.kind == IntLiteral));
    assert_eq!(
        values,
        vec![
            "0",
            "42",
            "0xFF",
            "0b1010",
            "0o755",
            "1_000_000",
            "9_000_000_000L"
        ]
    );
}

#[test]
fn test_float_literals() {
    let tokens = non_eof("3.14 1.5f 2.0d 2.0e10");

    assert!(tokens.iter().all(|token| token.kind == FloatLiteral));
    assert_eq!(
        tokens
            .iter()
            .map(|token| token.value.as_deref().unwrap())
            .collect::<Vec<_>>(),
        vec!["3.14", "1.5f", "2.0d", "2.0e10"]
    );
}

#[test]
fn test_invalid_number() {
    let mut lexer = Lexer::new("0x_FF", FileId(0));
    let (_, diagnostics) = lexer.tokenize();
    assert_eq!(diagnostics[0].code, "LUM0201");

    let mut lexer = Lexer::new("123abc", FileId(0));
    let (_, diagnostics) = lexer.tokenize();
    assert_eq!(diagnostics[0].code, "LUM0202");
}

#[test]
fn test_char_literals() {
    let tokens = non_eof(r#"'A' '\n' '\'' '\u4F60'"#);
    let values: Vec<&str> = tokens
        .iter()
        .map(|token| token.value.as_deref().unwrap())
        .collect();

    assert!(tokens.iter().all(|token| token.kind == CharLiteral));
    assert_eq!(values, vec!["'A'", r"'\n'", r"'\''", r"'\u4F60'"]);
}

#[test]
fn test_string_normal() {
    let tokens = non_eof(r#""hi" "a\nb""#);
    let values: Vec<&str> = tokens
        .iter()
        .map(|token| token.value.as_deref().unwrap())
        .collect();

    assert!(tokens.iter().all(|token| token.kind == StringLiteral));
    assert_eq!(values, vec!["hi", r"a\nb"]);
}

#[test]
fn test_string_verbatim() {
    let tokens = non_eof(r#"@"C:\path""#);

    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, VerbatimString);
    assert_eq!(tokens[0].value.as_deref(), Some(r"C:\path"));
}

#[test]
fn test_string_interpolated() {
    let tokens = non_eof(r#"$"x={a}""#);

    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, InterpolatedString);
    assert_eq!(tokens[0].value.as_deref(), Some("x={a}"));
}

#[test]
fn test_string_multiline() {
    let tokens = non_eof("\"\"\"\nline\n\"\"\"");

    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, MultilineString);
    assert_eq!(tokens[0].value.as_deref(), Some("\nline\n"));
}

#[test]
fn test_doc_comment() {
    let tokens = non_eof("/// *docs\n/// 形状契约\n/// docs*");

    assert_eq!(tokens.len(), 1);
    assert_eq!(tokens[0].kind, DocComment);
    assert!(tokens[0].value.as_deref().unwrap().contains("形状契约"));
}

#[test]
fn test_operators_longest_match() {
    let cases = [
        ("a..=b", vec![Identifier, DotDotEq, Identifier]),
        ("a?.b", vec![Identifier, QuestionDot, Identifier]),
        ("x??=y", vec![Identifier, QuestionQuestionEq, Identifier]),
        ("a->b", vec![Identifier, Arrow, Identifier]),
    ];

    for (text, expected) in cases {
        assert_eq!(kinds(text), expected, "failed on {text}");
    }
}

#[test]
fn test_keywords() {
    assert_eq!(
        kinds("fn class int string bool"),
        vec![KwFn, KwClass, KwInt, KwString, KwBool]
    );
}

#[test]
fn test_at_dispatch() {
    assert_eq!(kinds("@import"), vec![At, KwImport]);
    assert_eq!(kinds("@\"x\""), vec![VerbatimString]);
}

#[test]
fn test_spans() {
    let tokens = non_eof("a + 12");

    assert_eq!((tokens[0].span.start, tokens[0].span.end), (0, 1));
    assert_eq!((tokens[1].span.start, tokens[1].span.end), (2, 3));
    assert_eq!((tokens[2].span.start, tokens[2].span.end), (4, 6));

    let mut lexer = Lexer::new("a + 12", FileId(0));
    let (tokens, _) = lexer.tokenize();
    assert_eq!(
        (
            tokens.last().unwrap().span.start,
            tokens.last().unwrap().span.end
        ),
        (6, 6)
    );
}

#[test]
fn test_example_lu_tokenizes_without_error() {
    let source = include_str!("../../../example.lu");
    let preprocessed = Preprocessor::run(source, &["DEBUG"]).expect("example.lu should preprocess");
    let mut lexer = Lexer::new(&preprocessed.text, FileId(0));
    let (tokens, diagnostics) = lexer.tokenize();

    assert!(
        diagnostics.is_empty(),
        "unexpected diagnostics: {diagnostics:#?}"
    );
    assert_eq!(tokens.last().unwrap().kind, Eof);
}
