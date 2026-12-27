use lumina_ast::*;
use lumina_diag::{Diagnostic, Span};
use lumina_lexer::TokenKind::*;
use lumina_lexer::{Lexer, TokenKind};

use crate::parser::{join, token_desc};
use crate::Parser;

impl Parser<'_> {
    /// Parses an expression using Pratt precedence climbing.
    pub fn parse_expr(&mut self, min_bp: u8) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_prefix()?;

        loop {
            if self.at(&Question) && 15 >= min_bp {
                self.advance();
                let then_expr = self.parse_expr(0)?;
                self.expect(Colon, "':'")?;
                let else_expr = self.parse_expr(0)?;
                let span = join(lhs.span(), else_expr.span());
                lhs = Expr::Ternary(TernaryExpr {
                    cond: Box::new(lhs),
                    then_expr: Box::new(then_expr),
                    else_expr: Box::new(else_expr),
                    span,
                });
                continue;
            }

            if self.at(&KwIs) {
                self.advance();
                let ty = self.parse_type_ref()?;
                let span = join(lhs.span(), ty.span);
                lhs = Expr::Is(IsExpr {
                    expr: Box::new(lhs),
                    ty,
                    span,
                });
                continue;
            }

            if self.at(&KwAs) {
                self.advance();
                let ty = self.parse_type_ref()?;
                let span = join(lhs.span(), ty.span);
                lhs = Expr::As(AsExpr {
                    expr: Box::new(lhs),
                    ty,
                    span,
                });
                continue;
            }

            let (left_bp, right_bp) = match binary_bp(self.peek_kind()) {
                Some(binding_power) => binding_power,
                None => break,
            };
            if left_bp < min_bp {
                break;
            }

            let op = self.advance();
            let rhs = self.parse_expr(right_bp)?;
            let span = join(lhs.span(), rhs.span());
            lhs = if let Some(assign_op) = assign_op(&op.kind) {
                Expr::Assign(AssignExpr {
                    op: assign_op,
                    target: Box::new(lhs),
                    value: Box::new(rhs),
                    span,
                })
            } else if matches!(op.kind, DotDot | DotDotEq) {
                Expr::Range(RangeExpr {
                    start: Some(Box::new(lhs)),
                    end: Some(Box::new(rhs)),
                    inclusive: op.kind == DotDotEq,
                    span,
                })
            } else {
                Expr::Binary(BinaryExpr {
                    op: binary_op(&op.kind).unwrap_or(BinaryOp::Add),
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                    span,
                })
            };
        }
        Ok(lhs)
    }

    fn parse_prefix(&mut self) -> Result<Expr, Diagnostic> {
        if let Some(op) = unary_prefix_op(self.peek_kind()) {
            let op_span = self.advance().span;
            let operand = self.parse_expr(2)?;
            let span = join(op_span, operand.span());
            return Ok(Expr::Unary(UnaryExpr {
                op,
                operand: Box::new(operand),
                span,
            }));
        }

        if self.at(&Plus) {
            return Err(self.expr_error(self.peek().span, "LUM0420", "unary '+' is not supported"));
        }

        if self.at(&LParen) {
            if let Some(cast) = self.try_parse_cast()? {
                return Ok(cast);
            }
            if let Some(lambda) = self.try_parse_lambda()? {
                return Ok(lambda);
            }
            let open = self.advance().span;
            let inner = self.parse_expr(0)?;
            let close = self.expect(RParen, "')'")?.span;
            return Ok(Expr::Paren(ParenExpr {
                inner: Box::new(inner),
                span: join(open, close),
            }));
        }

        let mut expr = self.parse_primary()?;
        self.parse_postfix(&mut expr)?;
        Ok(expr)
    }

    fn try_parse_cast(&mut self) -> Result<Option<Expr>, Diagnostic> {
        let saved_pos = self.pos;
        let saved_diags = self.diags.len();
        self.advance();

        let ty = match self.parse_type_ref() {
            Ok(value) => value,
            Err(_) => {
                self.pos = saved_pos;
                self.diags.truncate(saved_diags);
                return Ok(None);
            }
        };
        if self.expect(RParen, "')'").is_err() || !self.is_primary_start(self.peek_kind()) {
            self.pos = saved_pos;
            self.diags.truncate(saved_diags);
            return Ok(None);
        }

        let expr = self.parse_expr(2)?;
        let span = join(ty.span, expr.span());
        Ok(Some(Expr::Cast(CastExpr {
            ty,
            expr: Box::new(expr),
            span,
        })))
    }

    fn try_parse_lambda(&mut self) -> Result<Option<Expr>, Diagnostic> {
        if !self.at(&LParen) {
            return Ok(None);
        }
        let typed = self.peek_nth(1).kind == Identifier && self.peek_nth(2).kind == Colon;
        let empty = self.peek_nth(1).kind == RParen;
        if !typed && !empty {
            return Ok(None);
        }

        let saved = self.pos;
        let saved_diags = self.diags.len();
        self.advance();

        let mut params = Vec::new();
        if !empty {
            loop {
                let name = match self.expect_ident() {
                    Ok(value) => value,
                    Err(_) => {
                        self.rollback(saved, saved_diags);
                        return Ok(None);
                    }
                };
                if self.expect(Colon, "':'").is_err() {
                    self.rollback(saved, saved_diags);
                    return Ok(None);
                }
                let ty = match self.parse_type_ref() {
                    Ok(value) => value,
                    Err(_) => {
                        self.rollback(saved, saved_diags);
                        return Ok(None);
                    }
                };
                let span = join(name.span, ty.span);
                params.push(Param { name, ty, span });
                if self.eat(&Comma).is_none() {
                    break;
                }
            }
        }

        if self.expect(RParen, "')'").is_err() {
            self.rollback(saved, saved_diags);
            return Ok(None);
        }

        let return_type = if self.at(&Arrow) {
            self.advance();
            match self.parse_type_ref() {
                Ok(value) => Some(value),
                Err(_) => {
                    self.rollback(saved, saved_diags);
                    return Ok(None);
                }
            }
        } else {
            None
        };

        if self.expect(FatArrow, "'=>'").is_err() {
            self.rollback(saved, saved_diags);
            return Ok(None);
        }
        let body = match self.parse_block() {
            Ok(value) => value,
            Err(_) => {
                self.rollback(saved, saved_diags);
                return Ok(None);
            }
        };

        let body_span = body.span;
        let start = params.first().map_or(body_span, |param| param.span);
        Ok(Some(Expr::Lambda(LambdaExpr {
            params,
            return_type,
            body,
            span: join(start, body_span),
        })))
    }

    fn parse_interpolated_parts(
        &mut self,
        raw: &str,
        raw_start: u32,
    ) -> Result<Vec<InterpolatedPart>, Diagnostic> {
        let bytes = raw.as_bytes();
        let mut parts = Vec::new();
        let mut pos = 0usize;
        let mut literal_start = 0usize;

        while pos < bytes.len() {
            if bytes[pos] != b'{' {
                pos += 1;
                continue;
            }

            let brace_start = pos;
            pos += 1;
            let mut depth = 1usize;
            while pos < bytes.len() && depth > 0 {
                match bytes[pos] {
                    b'{' => depth += 1,
                    b'}' => depth -= 1,
                    _ => {}
                }
                pos += 1;
            }
            if depth != 0 {
                return Err(self.error(
                    Span {
                        file: self.file(),
                        start: raw_start + brace_start as u32,
                        end: raw_start + pos as u32,
                    },
                    "LUM0402",
                    "unbalanced braces in interpolated string",
                ));
            }
            if brace_start > literal_start {
                parts.push(InterpolatedPart::Literal(
                    raw[literal_start..brace_start].to_owned(),
                ));
            }

            let inner = &raw[brace_start + 1..pos - 1];
            let inner_start = raw_start + brace_start as u32 + 1;
            let mut lexer = Lexer::new_with_offset(inner, self.file(), inner_start);
            let (tokens, lex_diags) = lexer.tokenize();
            if let Some(diagnostic) = lex_diags.first().cloned() {
                self.diags.extend(lex_diags);
                return Err(diagnostic);
            }
            let mut parser = Parser::new(tokens, self.file(), self.source_map());
            let expr = match parser.parse_expr(0) {
                Ok(expr) => expr,
                Err(diagnostic) => {
                    self.diags.extend(parser.diags);
                    return Err(diagnostic);
                }
            };
            if !parser.at_eof() {
                let span = parser.peek().span;
                let diagnostic = parser.error(span, "LUM0402", "unexpected token in interpolation");
                self.diags.extend(parser.diags);
                return Err(diagnostic);
            }
            self.diags.extend(parser.diags);
            parts.push(InterpolatedPart::Expr(Box::new(expr)));
            literal_start = pos;
        }

        if literal_start < bytes.len() {
            parts.push(InterpolatedPart::Literal(raw[literal_start..].to_owned()));
        }
        Ok(parts)
    }

    pub(crate) fn parse_primary(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.peek().clone();
        let span = token.span;
        let raw = token.value.clone().unwrap_or_default();

        match token.kind {
            IntLiteral => {
                self.advance();
                let suffix = int_suffix(&raw);
                Ok(Expr::Int(IntLit { raw, suffix, span }))
            }
            FloatLiteral => {
                self.advance();
                let suffix = float_suffix(&raw);
                Ok(Expr::Float(FloatLit { raw, suffix, span }))
            }
            CharLiteral => {
                self.advance();
                // Remove exactly one quote at each end. `trim_matches` would
                // also strip the escaped quote in `'\''`, leaving a bare `\`.
                let inner = raw
                    .strip_prefix('\'')
                    .and_then(|text| text.strip_suffix('\''))
                    .unwrap_or(raw.as_str());
                Ok(Expr::Char(CharLit {
                    raw: inner.to_owned(),
                    span,
                }))
            }
            StringLiteral | VerbatimString | MultilineString => {
                self.advance();
                let kind = match token.kind {
                    VerbatimString => StringLitKind::Verbatim,
                    MultilineString => StringLitKind::Multiline,
                    _ => StringLitKind::Normal,
                };
                Ok(Expr::String(StringLit { kind, raw, span }))
            }
            InterpolatedString => {
                self.advance();
                let raw_start = span.start + 2;
                let parts = self.parse_interpolated_parts(&raw, raw_start)?;
                Ok(Expr::Interpolated(lumina_ast::InterpolatedString {
                    parts,
                    span,
                }))
            }
            KwTrue | KwFalse => {
                self.advance();
                Ok(Expr::Bool(BoolLit {
                    value: token.kind == KwTrue,
                    span,
                }))
            }
            KwNull => {
                self.advance();
                Ok(Expr::Null(NullLit { span }))
            }
            KwThis => {
                self.advance();
                let path = Path::single(Ident::new("this", span));
                Ok(Expr::Path(PathExpr {
                    path: path.clone(),
                    span: path.span,
                }))
            }
            KwTypeof | KwSizeof => {
                self.advance();
                self.expect(LParen, "'('")?;
                let ty = self.parse_type_ref()?;
                let close = self.expect(RParen, "')'")?.span;
                let whole = join(span, close);
                if token.kind == KwTypeof {
                    Ok(Expr::Typeof(TypeofExpr { ty, span: whole }))
                } else {
                    Ok(Expr::Sizeof(SizeofExpr { ty, span: whole }))
                }
            }
            KwNameof => {
                self.advance();
                self.expect(LParen, "'('")?;
                let segments = self.parse_ident_path()?;
                let close = self.expect(RParen, "')'")?.span;
                let start = segments.first().map_or(span, |part| part.span);
                let end = segments.last().map_or(span, |part| part.span);
                Ok(Expr::Nameof(NameofExpr {
                    path: Path {
                        segments,
                        span: join(start, end),
                    },
                    span: join(span, close),
                }))
            }
            KwDotNet => {
                let dotnet_span = self.advance().span;
                if !self.at(&Dot) && !self.at(&ColonColon) {
                    return Err(self.error(
                        span,
                        "LUM0402",
                        "expected '.' or '::' after DotNet",
                    ));
                }
                self.advance();
                let mut segments = vec![Ident::new("DotNet", dotnet_span)];
                segments.push(self.expect_ident()?);
                while self.at(&Dot) && self.peek_nth(1).kind == Identifier {
                    self.advance();
                    segments.push(self.expect_ident()?);
                }
                let end = segments.last().map_or(dotnet_span, |part| part.span);
                let full = join(dotnet_span, end);
                Ok(Expr::Path(PathExpr {
                    path: Path {
                        segments,
                        span: full,
                    },
                    span: full,
                }))
            }
            KwNew => self.parse_new(),
            Identifier => {
                let mut segments = vec![self.expect_ident()?];
                while self.at(&Dot) && self.peek_nth(1).kind == Identifier {
                    self.advance();
                    segments.push(self.expect_ident()?);
                }
                let start = segments[0].span;
                let end = segments.last().map_or(start, |part| part.span);
                if segments.len() > 1 {
                    // Dotted identifiers are always represented as nested Member
                    // chains so static properties, instance members and calls all
                    // flow through the same lowering path.
                    let mut expr = Expr::Path(PathExpr {
                        path: Path::single(segments[0].clone()),
                        span: start,
                    });
                    for segment in segments.iter().skip(1) {
                        let obj_span = expr.span();
                        expr = Expr::Member(MemberExpr {
                            obj: Box::new(expr),
                            name: segment.clone(),
                            span: join(obj_span, segment.span),
                        });
                    }
                    return Ok(expr);
                }
                Ok(Expr::Path(PathExpr {
                    path: Path {
                        segments,
                        span: join(start, end),
                    },
                    span: join(start, end),
                }))
            }
            LBracket => {
                self.advance();
                let mut elements = Vec::new();
                if !self.at(&RBracket) {
                    loop {
                        elements.push(self.parse_expr(0)?);
                        if self.eat(&Comma).is_none() {
                            break;
                        }
                    }
                }
                let close = self.expect(RBracket, "']'")?.span;
                Ok(Expr::ArrayLit(ArrayLitExpr {
                    elements,
                    span: join(span, close),
                }))
            }
            _ => Err(self.expr_error(
                span,
                "LUM0402",
                format!("expected expression, found {}", token_desc(&token.kind)),
            )),
        }
    }

    fn parse_new(&mut self) -> Result<Expr, Diagnostic> {
        let keyword = self.advance().span;
        let ty = self.parse_type_ref()?;
        if self.at(&LBracket) {
            self.advance();
            let size = self.parse_expr(0)?;
            let close = self.expect(RBracket, "']'")?.span;
            return Ok(Expr::NewArray(NewArrayExpr {
                elem_ty: ty,
                size: Box::new(size),
                span: join(keyword, close),
            }));
        }
        self.expect(LParen, "'('")?;
        let mut args = Vec::new();
        if !self.at(&RParen) {
            loop {
                args.push(self.parse_expr(0)?);
                if self.eat(&Comma).is_some() {
                    continue;
                }
                break;
            }
        }
        let close = self.expect(RParen, "')'")?.span;
        Ok(Expr::New(NewExpr {
            ty,
            args,
            span: join(keyword, close),
        }))
    }

    fn parse_postfix(&mut self, expr: &mut Expr) -> Result<(), Diagnostic> {
        loop {
            match self.peek_kind() {
                LParen => {
                    self.advance();
                    let mut args = Vec::new();
                    if !self.at(&RParen) {
                        loop {
                            args.push(self.parse_expr(0)?);
                            if self.eat(&Comma).is_some() {
                                continue;
                            }
                            break;
                        }
                    }
                    let close = self.expect(RParen, "')'")?.span;
                    let span = join(expr.span(), close);
                    *expr = Expr::Call(CallExpr {
                        callee: Box::new(expr.clone()),
                        args,
                        span,
                    });
                }
                LBracket => {
                    self.advance();
                    let index = self.parse_expr(0)?;
                    let close = self.expect(RBracket, "']'")?.span;
                    let span = join(expr.span(), close);
                    *expr = Expr::Index(IndexExpr {
                        obj: Box::new(expr.clone()),
                        index: Box::new(index),
                        span,
                    });
                }
                Dot => {
                    self.advance();
                    let name = self.expect_ident()?;
                    let span = join(expr.span(), name.span);
                    *expr = Expr::Member(MemberExpr {
                        obj: Box::new(expr.clone()),
                        name,
                        span,
                    });
                }
                QuestionDot => {
                    self.advance();
                    let name = self.expect_ident()?;
                    let span = join(expr.span(), name.span);
                    *expr = Expr::NullCondMember(NullCondMemberExpr {
                        obj: Box::new(expr.clone()),
                        name,
                        span,
                    });
                }
                PlusPlus | MinusMinus => {
                    let op = if self.at(&PlusPlus) {
                        UnaryOp::PostIncrement
                    } else {
                        UnaryOp::PostDecrement
                    };
                    let op_span = self.advance().span;
                    let span = join(expr.span(), op_span);
                    *expr = Expr::Unary(UnaryExpr {
                        op,
                        operand: Box::new(expr.clone()),
                        span,
                    });
                }
                _ => break,
            }
        }
        Ok(())
    }

    fn is_primary_start(&self, kind: &TokenKind) -> bool {
        matches!(
            kind,
            Identifier
                | IntLiteral
                | FloatLiteral
                | CharLiteral
                | StringLiteral
                | VerbatimString
                | MultilineString
                | InterpolatedString
                | KwTrue
                | KwFalse
                | KwNull
                | KwThis
                | KwNew
                | KwTypeof
                | KwSizeof
                | KwNameof
                | KwBool
                | KwInt
                | KwLong
                | KwFloat
                | KwDouble
                | KwChar
                | KwString
                | KwObject
                | LParen
        )
    }

    fn expr_error(
        &mut self,
        span: Span,
        code: &'static str,
        message: impl Into<String>,
    ) -> Diagnostic {
        self.error(span, code, message)
    }
}

fn unary_prefix_op(kind: &TokenKind) -> Option<UnaryOp> {
    match kind {
        Not => Some(UnaryOp::Not),
        Tilde => Some(UnaryOp::BitNot),
        Minus => Some(UnaryOp::Neg),
        PlusPlus => Some(UnaryOp::PreIncrement),
        MinusMinus => Some(UnaryOp::PreDecrement),
        _ => None,
    }
}

fn binary_bp(kind: &TokenKind) -> Option<(u8, u8)> {
    Some(match kind {
        Star | Slash | Percent => (14, 15),
        Plus | Minus => (13, 14),
        Shl | Shr => (12, 13),
        Lt | Gt | Le | Ge => (11, 12),
        EqEq | NotEq => (10, 11),
        Amp => (9, 10),
        Caret => (8, 9),
        Pipe => (7, 8),
        AmpAmp => (6, 7),
        PipePipe => (5, 6),
        QuestionQuestion => (4, 4),
        DotDot | DotDotEq => (3, 4),
        Eq | PlusEq | MinusEq | StarEq | SlashEq | PercentEq | AmpEq | PipeEq | CaretEq | ShlEq
        | ShrEq | QuestionQuestionEq => (1, 1),
        _ => return None,
    })
}

fn assign_op(kind: &TokenKind) -> Option<AssignOp> {
    Some(match kind {
        Eq => AssignOp::Assign,
        PlusEq => AssignOp::AddAssign,
        MinusEq => AssignOp::SubAssign,
        StarEq => AssignOp::MulAssign,
        SlashEq => AssignOp::DivAssign,
        PercentEq => AssignOp::RemAssign,
        AmpEq => AssignOp::BitAndAssign,
        PipeEq => AssignOp::BitOrAssign,
        CaretEq => AssignOp::BitXorAssign,
        ShlEq => AssignOp::ShlAssign,
        ShrEq => AssignOp::ShrAssign,
        QuestionQuestionEq => AssignOp::NullCoalesceAssign,
        _ => return None,
    })
}

fn binary_op(kind: &TokenKind) -> Option<BinaryOp> {
    Some(match kind {
        Plus => BinaryOp::Add,
        Minus => BinaryOp::Sub,
        Star => BinaryOp::Mul,
        Slash => BinaryOp::Div,
        Percent => BinaryOp::Rem,
        EqEq => BinaryOp::Eq,
        NotEq => BinaryOp::Ne,
        Lt => BinaryOp::Lt,
        Gt => BinaryOp::Gt,
        Le => BinaryOp::Le,
        Ge => BinaryOp::Ge,
        Amp => BinaryOp::BitAnd,
        Pipe => BinaryOp::BitOr,
        Caret => BinaryOp::BitXor,
        Shl => BinaryOp::Shl,
        Shr => BinaryOp::Shr,
        AmpAmp => BinaryOp::LogAnd,
        PipePipe => BinaryOp::LogOr,
        QuestionQuestion => BinaryOp::NullCoalesce,
        DotDot => BinaryOp::Range,
        DotDotEq => BinaryOp::RangeInclusive,
        _ => return None,
    })
}

fn int_suffix(raw: &str) -> Option<NumericSuffix> {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("0x") || lower.starts_with("0b") || lower.starts_with("0o") {
        return lower.ends_with('l').then_some(NumericSuffix::Long);
    }
    match lower.chars().last()? {
        'l' => Some(NumericSuffix::Long),
        'f' => Some(NumericSuffix::Float),
        'd' => Some(NumericSuffix::Double),
        _ => None,
    }
}

fn float_suffix(raw: &str) -> Option<NumericSuffix> {
    match raw.to_ascii_lowercase().chars().last()? {
        'f' => Some(NumericSuffix::Float),
        'd' => Some(NumericSuffix::Double),
        _ => None,
    }
}
