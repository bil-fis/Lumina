use lumina_ast::{Ident, TypeRef, TypeRefKind};
use lumina_diag::{Diagnostic, Span};
use lumina_lexer::{Token, TokenKind, TokenKind::*};

use crate::parser::join;
use crate::Parser;

impl Parser<'_> {
    /// Parses a type reference.
    pub(crate) fn parse_type_ref(&mut self) -> Result<TypeRef, Diagnostic> {
        if self.at(&KwVoid) {
            let token = self.advance();
            return Ok(TypeRef::void(token.span));
        }

        if self.at(&LParen) {
            return self.parse_parenthesized_type();
        }

        let mut path = vec![self.parse_type_segment()?];
        if self.eat(&ColonColon).is_some() {
            path.push(self.expect_ident()?);
        }
        while self.eat(&Dot).is_some() {
            path.push(self.parse_type_segment()?);
        }

        let mut end = path.last().map_or(path[0].span, |part| part.span);
        let mut generic_args = Vec::new();
        if self.at(&Lt) {
            let (args, close) = self.parse_generic_args()?;
            generic_args = args;
            end = close;
        }

        let start = path[0].span;
        let mut result = TypeRef {
            kind: TypeRefKind::Named { path, generic_args },
            span: join(start, end),
        };

        if let Some(question) = self.eat(&Question) {
            let inner_span = result.span;
            result = TypeRef {
                kind: TypeRefKind::Nullable(Box::new(result)),
                span: join(inner_span, question.span),
            };
        }
        Ok(result)
    }

    fn parse_parenthesized_type(&mut self) -> Result<TypeRef, Diagnostic> {
        let open = self.advance().span;
        let mut types = Vec::new();
        if !self.at(&RParen) {
            loop {
                types.push(self.parse_type_ref()?);
                if self.eat(&Comma).is_some() {
                    continue;
                }
                break;
            }
        }
        let close = self.expect(RParen, "')'")?.span;

        if self.eat(&FatArrow).is_some() || self.eat(&Arrow).is_some() {
            let return_type = self.parse_type_ref()?;
            let return_span = return_type.span;
            return Ok(TypeRef {
                kind: TypeRefKind::Function {
                    params: types,
                    return_type: Box::new(return_type),
                },
                span: join(open, return_span),
            });
        }

        if types.len() == 1 {
            return Ok(types.remove(0));
        }
        Ok(TypeRef {
            kind: TypeRefKind::Tuple(types),
            span: join(open, close),
        })
    }

    fn parse_type_segment(&mut self) -> Result<Ident, Diagnostic> {
        if let Some(name) = type_keyword_name(self.peek_kind()) {
            let token = self.advance();
            return Ok(Ident::new(name, token.span));
        }
        self.expect_ident()
    }

    fn parse_generic_args(&mut self) -> Result<(Vec<TypeRef>, lumina_diag::Span), Diagnostic> {
        self.advance();
        let mut args = Vec::new();
        loop {
            args.push(self.parse_type_ref()?);
            if self.eat(&Comma).is_some() {
                continue;
            }
            let close = self.consume_close_angle()?;
            return Ok((args, close));
        }
    }

    fn consume_close_angle(&mut self) -> Result<Span, Diagnostic> {
        if self.at(&Gt) {
            return Ok(self.advance().span);
        }
        if self.at(&Shr) {
            let token = self.advance();
            let first = Span {
                file: token.span.file,
                start: token.span.start,
                end: token.span.start + 1,
            };
            let second = Token {
                kind: Gt,
                span: Span {
                    file: token.span.file,
                    start: token.span.start + 1,
                    end: token.span.end,
                },
                value: None,
            };
            self.insert_token(self.pos, second);
            return Ok(first);
        }
        Ok(self.expect(Gt, "'>'")?.span)
    }
}

fn type_keyword_name(kind: &TokenKind) -> Option<&'static str> {
    match kind {
        KwBool => Some("bool"),
        KwInt => Some("int"),
        KwLong => Some("long"),
        KwFloat => Some("float"),
        KwDouble => Some("double"),
        KwChar => Some("char"),
        KwString => Some("string"),
        KwObject => Some("object"),
        KwDotNet => Some("DotNet"),
        _ => None,
    }
}
