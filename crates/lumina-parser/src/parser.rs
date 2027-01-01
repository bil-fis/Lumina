use std::sync::OnceLock;

use lumina_ast::Ident;
use lumina_diag::{Diagnostic, FileId, Label, Severity, Span};
use lumina_lexer::{Token, TokenKind};

use lumina_lexer::TokenKind::*;

/// Recursive-descent parser with a Pratt expression parser.
pub struct Parser<'a> {
    tokens: Vec<Token>,
    pub(crate) pos: usize,
    file: FileId,
    sm: &'a lumina_diag::SourceMap,
    pub(crate) diags: Vec<Diagnostic>,
}

impl<'a> Parser<'a> {
    /// Creates a parser over a token stream.
    pub fn new(tokens: Vec<Token>, file: FileId, sm: &'a lumina_diag::SourceMap) -> Self {
        Self {
            tokens,
            pos: 0,
            file,
            sm,
            diags: Vec::new(),
        }
    }

    /// Returns the token at the current position, or EOF.
    pub fn peek(&self) -> &Token {
        match self.tokens.get(self.pos) {
            Some(token) => token,
            None => eof_token(),
        }
    }

    /// Returns the kind of the current token.
    pub fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    /// Returns the token `n` positions after the current one, or EOF.
    pub fn peek_nth(&self, n: usize) -> &Token {
        match self.tokens.get(self.pos.saturating_add(n)) {
            Some(token) => token,
            None => eof_token(),
        }
    }

    /// Whether the current token has kind `kind`.
    pub fn at(&self, kind: &TokenKind) -> bool {
        self.peek_kind() == kind
    }

    /// Whether the current token is EOF.
    pub fn at_eof(&self) -> bool {
        self.at(&Eof)
    }

    /// Consumes and returns the current token.
    pub fn advance(&mut self) -> Token {
        let token = self.peek().clone();
        if !self.at_eof() {
            self.pos += 1;
        }
        token
    }

    /// Consumes the current token when it has kind `kind`.
    pub fn eat(&mut self, kind: &TokenKind) -> Option<Token> {
        if self.at(kind) {
            Some(self.advance())
        } else {
            None
        }
    }

    /// Consumes a token of kind `kind` or reports `LUM0402` without advancing.
    pub fn expect(&mut self, kind: TokenKind, desc: &str) -> Result<Token, Diagnostic> {
        if self.at(&kind) {
            return Ok(self.advance());
        }
        let found = token_desc(self.peek_kind());
        let span = self.peek().span;
        Err(self.error(span, "LUM0402", format!("expected {desc}, found {found}")))
    }

    /// Consumes an identifier or reports `LUM0402` without advancing.
    pub fn expect_ident(&mut self) -> Result<Ident, Diagnostic> {
        let token = self.expect(Identifier, "identifier")?;
        let value = token.value.clone().unwrap_or_default();
        Ok(Ident::new(value, token.span))
    }

    /// Records an error diagnostic without advancing the parser.
    pub fn error(
        &mut self,
        span: Span,
        code: &'static str,
        message: impl Into<String>,
    ) -> Diagnostic {
        let message = message.into();
        let diagnostic = Diagnostic {
            code,
            severity: Severity::Error,
            message: message.clone(),
            message_key: None,
            message_args: Default::default(),
            span,
            labels: vec![Label { span, message, message_key: None, message_args: Default::default() }],
            notes: Vec::new(),
            suggestions: Vec::new(),
        };
        self.diags.push(diagnostic.clone());
        diagnostic
    }

    /// Skips tokens until a recovery point is found.
    pub fn recover_to(&mut self, stops: &[TokenKind]) {
        let start = self.pos;
        while !self.at_eof() {
            if self.at(&Semicolon) {
                self.advance();
                return;
            }
            if stops.iter().any(|kind| self.at(kind)) || self.at(&RBrace) {
                return;
            }
            self.advance();
        }
        if self.pos == start {
            self.advance();
        }
    }

    /// Restores the parser position and diagnostic count after a failed lookahead.
    pub(crate) fn rollback(&mut self, pos: usize, diagnostic_count: usize) {
        self.pos = pos;
        self.diags.truncate(diagnostic_count);
    }

    /// Inserts a token at an absolute index, used when splitting `>>` into `>` `>`.
    pub(crate) fn insert_token(&mut self, index: usize, token: Token) {
        let position = index.min(self.tokens.len());
        self.tokens.insert(position, token);
    }

    /// Returns the file id supplied to the parser.
    pub(crate) fn file(&self) -> FileId {
        self.file
    }

    /// Returns the source map supplied to the parser.
    pub(crate) fn source_map(&self) -> &'a lumina_diag::SourceMap {
        self.sm
    }

    /// Returns the first token span, used for whole-file spans.
    pub(crate) fn first_span(&self) -> Span {
        self.tokens.first().map(|t| t.span).unwrap_or_else(|| Span {
            file: self.file(),
            start: 0,
            end: 0,
        })
    }

    /// Returns the last token span, used for whole-file spans.
    pub(crate) fn last_span(&self) -> Span {
        self.tokens.last().map(|t| t.span).unwrap_or_else(|| Span {
            file: self.file(),
            start: 0,
            end: 0,
        })
    }

    /// Returns a token by absolute index, or `None` when out of range.
    pub(crate) fn token_at(&self, index: usize) -> Option<&Token> {
        self.tokens.get(index)
    }

    /// Returns the span of the most recently consumed token.
    pub(crate) fn previous_span(&self) -> Span {
        self.token_at(self.pos.saturating_sub(1))
            .map(|token| token.span)
            .unwrap_or_else(|| self.peek().span)
    }
}

/// Joins two spans into the smallest span covering both.
pub(crate) fn join(start: Span, end: Span) -> Span {
    Span {
        file: start.file,
        start: start.start.min(end.start),
        end: start.end.max(end.end),
    }
}

/// Renders a token kind in a human-readable form for diagnostics.
pub(crate) fn token_desc(kind: &TokenKind) -> String {
    let debug = format!("{kind:?}");
    if let Some(keyword) = debug.strip_prefix("Kw") {
        return format!("'{}'", keyword.to_ascii_lowercase());
    }
    match kind {
        Identifier => "identifier".to_owned(),
        IntLiteral => "integer literal".to_owned(),
        FloatLiteral => "float literal".to_owned(),
        CharLiteral => "character literal".to_owned(),
        StringLiteral | VerbatimString | InterpolatedString | MultilineString => {
            "string literal".to_owned()
        }
        DocComment => "documentation comment".to_owned(),
        LParen => "'('".to_owned(),
        RParen => "')'".to_owned(),
        LBrace => "'{'".to_owned(),
        RBrace => "'}'".to_owned(),
        LBracket => "'['".to_owned(),
        RBracket => "']'".to_owned(),
        Semicolon => "';'".to_owned(),
        Comma => "','".to_owned(),
        Colon => "':'".to_owned(),
        Dot => "'.'".to_owned(),
        Eq => "'='".to_owned(),
        Plus => "'+'".to_owned(),
        Minus => "'-'".to_owned(),
        Star => "'*'".to_owned(),
        Slash => "'/'".to_owned(),
        Percent => "'%'".to_owned(),
        Lt => "'<'".to_owned(),
        Gt => "'>'".to_owned(),
        Question => "'?'".to_owned(),
        At => "'@'".to_owned(),
        Eof => "end of file".to_owned(),
        _ => format!("'{debug}'"),
    }
}

fn eof_token() -> &'static Token {
    static EOF: OnceLock<Token> = OnceLock::new();
    EOF.get_or_init(|| Token {
        kind: Eof,
        span: Span {
            file: FileId(0),
            start: 0,
            end: 0,
        },
        value: None,
    })
}
