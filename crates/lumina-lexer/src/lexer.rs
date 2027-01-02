use lumina_diag::{Diagnostic, FileId, Label, Severity, Span};

use crate::token::{Token, TokenKind};
use crate::TokenKind::*;

/// Converts preprocessed source text into a token stream.
pub struct Lexer<'a> {
    text: &'a str,
    file: FileId,
    pos: usize,
    start_offset: u32,
}

impl<'a> Lexer<'a> {
    /// Creates a lexer over `text`, attributing tokens to `file`.
    pub fn new(text: &'a str, file: FileId) -> Self {
        Self {
            text,
            file,
            pos: 0,
            start_offset: 0,
        }
    }

    /// Creates a lexer whose token spans are shifted by `start_offset`.
    pub fn new_with_offset(text: &'a str, file: FileId, start_offset: u32) -> Self {
        Self {
            text,
            file,
            pos: 0,
            start_offset,
        }
    }

    /// Returns all tokens, including the final [`TokenKind::Eof`], and diagnostics.
    pub fn tokenize(&mut self) -> (Vec<Token>, Vec<Diagnostic>) {
        self.pos = 0;
        let mut tokens = Vec::new();
        let mut diagnostics = Vec::new();

        while self.pos < self.text.len() {
            let start = self.pos;
            let byte = self.bytes()[start];

            if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
                continue;
            }
            if self.at(b"///") {
                if let Some(token) = self.lex_doc_comment(start, &mut diagnostics) {
                    tokens.push(token);
                    continue;
                }
            }
            if self.at(b"//") {
                self.skip_line_comment();
                continue;
            }
            if self.at(b"/*") {
                self.skip_block_comment();
                continue;
            }
            if self.at(b"\"\"\"") {
                tokens.push(self.lex_multiline_string(start, &mut diagnostics));
                continue;
            }
            if self.at(b"@\"") {
                tokens.push(self.lex_verbatim_string(start, &mut diagnostics));
                continue;
            }
            if self.at(b"$\"") {
                tokens.push(self.lex_quoted(start, 2, InterpolatedString, &mut diagnostics));
                continue;
            }
            if byte == b'"' {
                tokens.push(self.lex_quoted(start, 1, StringLiteral, &mut diagnostics));
                continue;
            }
            if byte == b'\'' {
                tokens.push(self.lex_char_literal(start, &mut diagnostics));
                continue;
            }
            if byte.is_ascii_digit() {
                tokens.push(self.lex_number(start, &mut diagnostics));
                continue;
            }
            if byte.is_ascii_alphabetic() || byte == b'_' {
                tokens.push(self.lex_identifier(start));
                continue;
            }
            if let Some(token) = self.lex_operator() {
                tokens.push(token);
                continue;
            }

            self.advance_char();
            self.push_diag(
                &mut diagnostics,
                "LUM0200",
                "unknown character",
                start,
                self.pos,
            );
        }

        let eof = self.token(Eof, self.pos, self.pos, None);
        tokens.push(eof);
        (tokens, diagnostics)
    }

    fn bytes(&self) -> &'a [u8] {
        self.text.as_bytes()
    }

    fn at(&self, needle: &[u8]) -> bool {
        self.at_from(self.pos, needle)
    }

    fn at_from(&self, pos: usize, needle: &[u8]) -> bool {
        self.bytes().get(pos..pos.saturating_add(needle.len())) == Some(needle)
    }

    fn peek(&self, offset: usize) -> Option<u8> {
        self.bytes().get(self.pos + offset).copied()
    }

    fn slice(&self, start: usize, end: usize) -> &'a str {
        debug_assert!(self.text.is_char_boundary(start));
        debug_assert!(self.text.is_char_boundary(end));
        &self.text[start..end]
    }

    fn token(&self, kind: TokenKind, start: usize, end: usize, value: Option<String>) -> Token {
        Token {
            kind,
            span: Span {
                file: self.file,
                start: self.start_offset + start as u32,
                end: self.start_offset + end as u32,
            },
            value,
        }
    }

    fn push_diag(
        &self,
        diagnostics: &mut Vec<Diagnostic>,
        code: &'static str,
        message: &str,
        start: usize,
        end: usize,
    ) {
        let span = Span {
            file: self.file,
            start: self.start_offset + start as u32,
            end: self.start_offset + end as u32,
        };
        let message_key = match (code, message) {
            ("LUM0201", "invalid number literal") => Some(format!("{code}.message")),
            ("LUM0201", "invalid numeric separator") => Some(format!("{code}.separator.message")),
            ("LUM0202", "invalid numeric suffix") => Some(format!("{code}.message")),
            _ => None,
        };
        let label_key = message_key
            .as_ref()
            .map(|key| key.replace(".message", ".label"));
        diagnostics.push(Diagnostic {
            code,
            severity: Severity::Error,
            message: message.to_owned(),
            message_key,
            message_args: Default::default(),
            span,
            labels: vec![Label {
                span,
                message: message.to_owned(),
                message_key: label_key,
                message_args: Default::default(),
            }],
            notes: Vec::new(),
            suggestions: Vec::new(),
        });
    }

    fn advance_char(&mut self) -> usize {
        let start = self.pos;
        let first = self.bytes()[start];
        let width = if first < 0x80 {
            1
        } else if first < 0xe0 {
            2
        } else if first < 0xf0 {
            3
        } else {
            4
        };
        self.pos = (start + width).min(self.text.len());
        start
    }

    fn skip_line_comment(&mut self) {
        while self.pos < self.text.len() && self.bytes()[self.pos] != b'\n' {
            self.advance_char();
        }
    }

    fn skip_block_comment(&mut self) {
        self.pos += 2;
        while self.pos < self.text.len() {
            if self.at(b"*/") {
                self.pos += 2;
                return;
            }
            self.advance_char();
        }
    }

    fn lex_operator(&mut self) -> Option<Token> {
        for (operator, kind) in OPERATORS {
            if self.at(operator) {
                let start = self.pos;
                self.pos += operator.len();
                return Some(self.token(kind.clone(), start, self.pos, None));
            }
        }
        None
    }

    fn lex_identifier(&mut self, start: usize) -> Token {
        while let Some(byte) = self.peek(0) {
            if byte.is_ascii_alphanumeric() || byte == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let end = self.pos;
        let word = self.slice(start, end).to_owned();
        let kind = keyword(&word).unwrap_or(Identifier);
        self.token(kind, start, end, Some(word))
    }

    fn lex_number(&mut self, start: usize, diagnostics: &mut Vec<Diagnostic>) -> Token {
        let mut is_float = false;
        let base = self.peek(1).filter(|_| self.bytes()[start] == b'0');

        if let Some(prefix @ (b'x' | b'X' | b'b' | b'B' | b'o' | b'O')) = base {
            let valid_digit = |byte: u8| match prefix {
                b'x' | b'X' => byte.is_ascii_hexdigit(),
                b'b' | b'B' => matches!(byte, b'0' | b'1'),
                _ => (b'0'..=b'7').contains(&byte),
            };
            self.pos += 2;
            if self.peek(0) == Some(b'_') {
                self.push_diag(
                    diagnostics,
                    "LUM0201",
                    "invalid numeric separator",
                    self.pos,
                    self.pos + 1,
                );
            }

            let mut saw_digit = false;
            let mut trailing_separator = false;
            while let Some(byte) = self.peek(0) {
                if valid_digit(byte) {
                    saw_digit = true;
                    trailing_separator = false;
                    self.pos += 1;
                } else if byte == b'_' {
                    trailing_separator = true;
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if !saw_digit || trailing_separator {
                let end = self.pos;
                self.push_diag(diagnostics, "LUM0201", "invalid number literal", start, end);
            }
            if self.peek(0).is_some_and(|b| matches!(b, b'L' | b'l')) {
                self.pos += 1;
            } else if self.peek(0).is_some_and(|b| b.is_ascii_alphabetic()) {
                let suffix_start = self.pos;
                self.consume_alphabetic_run();
                self.push_diag(
                    diagnostics,
                    "LUM0202",
                    "invalid numeric suffix",
                    suffix_start,
                    self.pos,
                );
            }
        } else {
            let mut trailing_separator = consume_digits(self);
            if trailing_separator {
                self.push_diag(
                    diagnostics,
                    "LUM0201",
                    "invalid numeric separator",
                    start,
                    self.pos,
                );
            }

            if self.peek(0) == Some(b'.') && self.peek(1).is_some_and(|byte| byte.is_ascii_digit())
            {
                is_float = true;
                self.pos += 1;
                trailing_separator = consume_digits(self);
                if trailing_separator {
                    self.push_diag(
                        diagnostics,
                        "LUM0201",
                        "invalid numeric separator",
                        start,
                        self.pos,
                    );
                }
            }

            if matches!(self.peek(0), Some(b'e' | b'E')) {
                let mut probe = self.pos + 1;
                if matches!(self.bytes().get(probe), Some(b'+' | b'-')) {
                    probe += 1;
                }
                if self.bytes().get(probe).is_some_and(u8::is_ascii_digit) {
                    is_float = true;
                    self.pos = probe;
                    trailing_separator = consume_digits(self);
                    if trailing_separator {
                        self.push_diag(
                            diagnostics,
                            "LUM0201",
                            "invalid numeric separator",
                            start,
                            self.pos,
                        );
                    }
                }
            }

            match self.peek(0) {
                Some(b'f' | b'F' | b'd' | b'D') => {
                    is_float = true;
                    self.pos += 1;
                }
                Some(b'L' | b'l') => self.pos += 1,
                Some(b) if b.is_ascii_alphabetic() => {
                    let suffix_start = self.pos;
                    self.consume_alphabetic_run();
                    self.push_diag(
                        diagnostics,
                        "LUM0202",
                        "invalid numeric suffix",
                        suffix_start,
                        self.pos,
                    );
                }
                _ => {}
            }
        }

        let end = self.pos;
        let value = self.slice(start, end).to_owned();
        let kind = if is_float { FloatLiteral } else { IntLiteral };
        self.token(kind, start, end, Some(value))
    }

    fn consume_alphabetic_run(&mut self) {
        while self.peek(0).is_some_and(|b| b.is_ascii_alphabetic()) {
            self.pos += 1;
        }
    }

    fn lex_char_literal(&mut self, start: usize, diagnostics: &mut Vec<Diagnostic>) -> Token {
        self.pos += 1;
        let mut count = 0usize;
        let mut closed = false;

        while self.pos < self.text.len() {
            match self.bytes()[self.pos] {
                b'\'' => {
                    closed = true;
                    break;
                }
                b'\\' => {
                    self.scan_escape(diagnostics);
                    count += 1;
                }
                _ => {
                    self.advance_char();
                    count += 1;
                }
            }
        }

        if closed {
            self.pos += 1;
            if count != 1 {
                self.push_diag(
                    diagnostics,
                    "LUM0203",
                    "character literal must contain exactly one character",
                    start,
                    self.pos,
                );
            }
        } else {
            self.push_diag(
                diagnostics,
                "LUM0204",
                "unterminated character literal",
                start,
                self.pos,
            );
        }

        let end = self.pos;
        let value = self.slice(start, end).to_owned();
        self.token(CharLiteral, start, end, Some(value))
    }

    fn lex_quoted(
        &mut self,
        start: usize,
        prefix_len: usize,
        kind: TokenKind,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Token {
        self.pos += prefix_len;
        let content_start = self.pos;
        let mut closed = false;

        while self.pos < self.text.len() {
            match self.bytes()[self.pos] {
                b'"' => {
                    closed = true;
                    break;
                }
                b'\\' => self.scan_escape(diagnostics),
                _ => {
                    self.advance_char();
                }
            }
        }

        let content_end = self.pos;
        if closed {
            self.pos += 1;
        } else {
            self.push_diag(
                diagnostics,
                "LUM0205",
                "unterminated string literal",
                start,
                self.pos,
            );
        }

        let value = self.slice(content_start, content_end).to_owned();
        let end = self.pos;
        self.token(kind, start, end, Some(value))
    }

    fn lex_verbatim_string(&mut self, start: usize, diagnostics: &mut Vec<Diagnostic>) -> Token {
        self.pos += 2;
        let content_start = self.pos;
        let mut closed = false;

        while self.pos < self.text.len() {
            if self.bytes()[self.pos] == b'"' {
                if self.peek(1) == Some(b'"') {
                    self.pos += 2;
                    continue;
                }
                closed = true;
                break;
            }
            self.advance_char();
        }

        let content_end = self.pos;
        if closed {
            self.pos += 1;
        } else {
            self.push_diag(
                diagnostics,
                "LUM0205",
                "unterminated verbatim string",
                start,
                self.pos,
            );
        }

        let value = self.slice(content_start, content_end).to_owned();
        let end = self.pos;
        self.token(VerbatimString, start, end, Some(value))
    }

    fn lex_multiline_string(&mut self, start: usize, diagnostics: &mut Vec<Diagnostic>) -> Token {
        self.pos += 3;
        let content_start = self.pos;
        let mut closing = None;

        while self.pos + 3 <= self.text.len() {
            if self.at(b"\"\"\"") {
                closing = Some(self.pos);
                break;
            }
            self.advance_char();
        }

        let content_end = closing.unwrap_or(self.pos);
        let value = self.slice(content_start, content_end).to_owned();
        match closing {
            Some(marker) => self.pos = marker + 3,
            None => {
                self.push_diag(
                    diagnostics,
                    "LUM0207",
                    "unterminated multiline string",
                    start,
                    self.pos,
                );
            }
        }
        let end = self.pos;
        self.token(MultilineString, start, end, Some(value))
    }

    fn lex_doc_comment(
        &mut self,
        start: usize,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Token> {
        let mut probe = start + 3;
        while self
            .bytes()
            .get(probe)
            .is_some_and(|byte| matches!(byte, b' ' | b'\t'))
        {
            probe += 1;
        }
        if !self.at_from(probe, b"*docs") {
            return None;
        }

        let content_start = probe + 5;
        let marker = find_subslice(&self.bytes()[content_start..], b"docs*")
            .map(|index| content_start + index);
        let value = match marker {
            Some(position) => {
                let raw = self.slice(content_start, position);
                self.pos = position + 5;
                clean_doc(raw)
            }
            None => {
                let raw = self.slice(content_start, self.text.len());
                self.pos = self.text.len();
                self.push_diag(
                    diagnostics,
                    "LUM0208",
                    "unterminated documentation comment",
                    start,
                    self.pos,
                );
                clean_doc(raw)
            }
        };
        let end = self.pos;
        Some(self.token(DocComment, start, end, Some(value)))
    }

    fn scan_escape(&mut self, diagnostics: &mut Vec<Diagnostic>) {
        let start = self.pos;
        self.pos += 1;
        let Some(byte) = self.peek(0) else {
            self.push_diag(
                diagnostics,
                "LUM0206",
                "invalid escape sequence",
                start,
                self.pos,
            );
            return;
        };

        match byte {
            b'n' | b't' | b'r' | b'"' | b'\'' | b'\\' | b'0' => self.pos += 1,
            b'u' => {
                self.pos += 1;
                for _ in 0..4 {
                    if self.peek(0).is_some_and(|byte| byte.is_ascii_hexdigit()) {
                        self.pos += 1;
                    } else {
                        self.push_diag(
                            diagnostics,
                            "LUM0206",
                            "invalid unicode escape",
                            start,
                            self.pos,
                        );
                        return;
                    }
                }
            }
            b'x' => {
                self.pos += 1;
                for _ in 0..2 {
                    if self.peek(0).is_some_and(|byte| byte.is_ascii_hexdigit()) {
                        self.pos += 1;
                    } else {
                        self.push_diag(
                            diagnostics,
                            "LUM0206",
                            "invalid hex escape",
                            start,
                            self.pos,
                        );
                        return;
                    }
                }
            }
            _ => {
                self.pos += 1;
                self.push_diag(
                    diagnostics,
                    "LUM0206",
                    "unknown escape sequence",
                    start,
                    self.pos,
                );
            }
        }
    }
}

fn consume_digits(lexer: &mut Lexer<'_>) -> bool {
    let mut trailing_separator = false;
    while let Some(byte) = lexer.peek(0) {
        if byte.is_ascii_digit() {
            trailing_separator = false;
            lexer.pos += 1;
        } else if byte == b'_' {
            trailing_separator = true;
            lexer.pos += 1;
        } else {
            break;
        }
    }
    trailing_separator
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|part| part == needle)
}

fn clean_doc(raw: &str) -> String {
    raw.split('\n')
        .map(|line| {
            let line = line.strip_suffix('\r').unwrap_or(line);
            let line = line.trim_start_matches([' ', '\t']);
            let line = line.strip_prefix("///").unwrap_or(line);
            line.trim_start_matches([' ', '\t']).to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn keyword(text: &str) -> Option<TokenKind> {
    Some(match text {
        "fn" => KwFn,
        "class" => KwClass,
        "struct" => KwStruct,
        "enum" => KwEnum,
        "extends" => KwExtends,
        "interface" => KwInterface,
        "prop" => KwProp,
        "const" => KwConst,
        "var" => KwVar,
        "if" => KwIf,
        "else" => KwElse,
        "while" => KwWhile,
        "for" => KwFor,
        "in" => KwIn,
        "switch" => KwSwitch,
        "case" => KwCase,
        "default" => KwDefault,
        "break" => KwBreak,
        "continue" => KwContinue,
        "return" => KwReturn,
        "try" => KwTry,
        "catch" => KwCatch,
        "finally" => KwFinally,
        "throw" => KwThrow,
        "assert" => KwAssert,
        "new" => KwNew,
        "this" => KwThis,
        "null" => KwNull,
        "DotNet" => KwDotNet,
        "true" => KwTrue,
        "false" => KwFalse,
        "async" => KwAsync,
        "await" => KwAwait,
        "import" => KwImport,
        "from" => KwFrom,
        "namespace" => KwNamespace,
        "public" => KwPublic,
        "private" => KwPrivate,
        "protected" => KwProtected,
        "extern" => KwExtern,
        "static" => KwStatic,
        "is" => KwIs,
        "as" => KwAs,
        "typeof" => KwTypeof,
        "sizeof" => KwSizeof,
        "nameof" => KwNameof,
        "when" => KwWhen,
        "where" => KwWhere,
        "bool" => KwBool,
        "int" => KwInt,
        "float" => KwFloat,
        "double" => KwDouble,
        "long" => KwLong,
        "char" => KwChar,
        "string" => KwString,
        "object" => KwObject,
        "void" => KwVoid,
        _ => return None,
    })
}

const OPERATORS: &[(&[u8], TokenKind)] = &[
    (b"??=", QuestionQuestionEq),
    (b"?.", QuestionDot),
    (b"??", QuestionQuestion),
    (b"=>", FatArrow),
    (b"..=", DotDotEq),
    (b"..", DotDot),
    (b"->", Arrow),
    (b"<<=", ShlEq),
    (b">>=", ShrEq),
    (b"<<", Shl),
    (b">>", Shr),
    (b"<=", Le),
    (b">=", Ge),
    (b"==", EqEq),
    (b"!=", NotEq),
    (b"&&", AmpAmp),
    (b"||", PipePipe),
    (b"+=", PlusEq),
    (b"-=", MinusEq),
    (b"*=", StarEq),
    (b"/=", SlashEq),
    (b"%=", PercentEq),
    (b"&=", AmpEq),
    (b"|=", PipeEq),
    (b"^=", CaretEq),
    (b"++", PlusPlus),
    (b"--", MinusMinus),
    (b"+", Plus),
    (b"-", Minus),
    (b"*", Star),
    (b"/", Slash),
    (b"%", Percent),
    (b"=", Eq),
    (b"!", Not),
    (b"<", Lt),
    (b">", Gt),
    (b"&", Amp),
    (b"|", Pipe),
    (b"^", Caret),
    (b"~", Tilde),
    (b"?", Question),
    (b".", Dot),
    (b"::", ColonColon),
    (b":", Colon),
    (b";", Semicolon),
    (b",", Comma),
    (b"(", LParen),
    (b")", RParen),
    (b"{", LBrace),
    (b"}", RBrace),
    (b"[", LBracket),
    (b"]", RBracket),
    (b"@", At),
];
