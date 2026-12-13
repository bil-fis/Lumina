use lumina_ast::{
    Annotation, AnnotationArg, ClassMember, ConstDecl, DocComment, Expr, FieldDecl, MethodDecl,
    MethodName, OperatorKind, Param, Path, PathExpr, PropertyDecl, SetterDecl, Visibility,
};
use lumina_diag::Diagnostic;
use lumina_lexer::TokenKind::*;

use crate::parser::join;
use crate::Parser;

impl Parser<'_> {
    pub(crate) fn parse_class_member(&mut self) -> Result<ClassMember, Diagnostic> {
        let (doc, annotations, visibility) = self.parse_header();
        let mut is_static = false;
        let mut is_extern = false;
        let mut is_async = false;

        loop {
            match (self.peek_kind(), self.peek_nth(1).kind.clone()) {
                (KwStatic, KwVar | KwFn | KwExtern | KwAsync | KwProp) => {
                    self.advance();
                    is_static = true;
                }
                (KwExtern, KwFn) => {
                    self.advance();
                    is_extern = true;
                }
                (KwAsync, KwFn) => {
                    self.advance();
                    is_async = true;
                }
                _ => break,
            }
        }

        if self.at(&KwVar) {
            return Ok(ClassMember::Field(self.parse_field(
                doc,
                annotations,
                visibility,
                is_static,
            )?));
        }
        if self.at(&KwConst) {
            return Ok(ClassMember::Const(self.parse_const(
                doc,
                annotations,
                visibility,
            )?));
        }
        if self.at(&KwFn) {
            return Ok(ClassMember::Method(self.parse_method(
                doc,
                annotations,
                visibility,
                is_static,
                is_extern,
                is_async,
            )?));
        }
        if self.at(&KwProp) {
            return Ok(ClassMember::Property(self.parse_property(
                doc,
                annotations,
                visibility,
                is_static,
            )?));
        }

        let span = self.peek().span;
        Err(self.error(span, "LUM0411", "unexpected class member"))
    }

    fn parse_field(
        &mut self,
        doc: Option<DocComment>,
        annotations: Vec<Annotation>,
        visibility: Visibility,
        is_static: bool,
    ) -> Result<FieldDecl, Diagnostic> {
        let keyword = self.advance().span;
        let name = self.expect_ident()?;
        self.expect(Colon, "':'")?;
        let ty = self.parse_type_ref()?;
        let initializer = if self.eat(&Eq).is_some() {
            Some(self.parse_expr(0)?)
        } else {
            None
        };
        let semicolon = self.expect(Semicolon, "';'")?.span;
        Ok(FieldDecl {
            doc,
            annotations,
            visibility,
            is_static,
            name,
            ty,
            initializer,
            span: join(keyword, semicolon),
        })
    }

    fn parse_const(
        &mut self,
        doc: Option<DocComment>,
        annotations: Vec<Annotation>,
        visibility: Visibility,
    ) -> Result<ConstDecl, Diagnostic> {
        let keyword = self.advance().span;
        let name = self.expect_ident()?;
        let ty = if self.eat(&Colon).is_some() {
            Some(self.parse_type_ref()?)
        } else {
            None
        };
        self.expect(Eq, "'='")?;
        let value = self.parse_expr(0)?;
        let semicolon = self.expect(Semicolon, "';'")?.span;
        Ok(ConstDecl {
            doc,
            annotations,
            visibility,
            name,
            ty,
            value,
            span: join(keyword, semicolon),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn parse_method(
        &mut self,
        doc: Option<DocComment>,
        annotations: Vec<Annotation>,
        visibility: Visibility,
        is_static: bool,
        is_extern: bool,
        is_async: bool,
    ) -> Result<MethodDecl, Diagnostic> {
        let keyword = self.advance().span;
        let (mut name, explicit_interface) = self.parse_method_name()?;
        let generics = if self.at(&Lt) {
            self.parse_generic_params()?
        } else {
            Vec::new()
        };
        let params = self.parse_params()?;
        if matches!(name, MethodName::Operator(OperatorKind::Minus)) && params.len() == 1 {
            name = MethodName::Operator(OperatorKind::UnaryMinus);
        }
        let return_type = if self.eat(&Arrow).is_some() {
            Some(self.parse_type_ref()?)
        } else {
            None
        };
        let where_clauses = self.parse_where_clauses()?;
        let body = if self.at(&LBrace) {
            Some(self.parse_block()?)
        } else {
            self.expect(Semicolon, "';'")?;
            None
        };
        let end = self.previous_span();
        Ok(MethodDecl {
            doc,
            annotations,
            visibility,
            is_static,
            is_async,
            is_extern,
            name,
            explicit_interface,
            generics,
            where_clauses,
            params,
            return_type,
            body,
            span: join(keyword, end),
        })
    }

    fn parse_method_name(
        &mut self,
    ) -> Result<(MethodName, Option<lumina_ast::TypeRef>), Diagnostic> {
        if self.at(&LParen) {
            self.advance();
            let ty = self.parse_type_ref()?;
            self.expect(RParen, "')'")?;
            self.expect(Dot, "'.'")?;
            let ident = self.expect_ident()?;
            return Ok((MethodName::Named(ident), Some(ty)));
        }

        if self.at(&LBracket) && self.peek_nth(1).kind == RBracket {
            self.advance();
            self.advance();
            return Ok((MethodName::Operator(OperatorKind::Index), None));
        }

        let operator = match self.peek_kind() {
            Plus => Some(OperatorKind::Plus),
            Star => Some(OperatorKind::Star),
            Slash => Some(OperatorKind::Slash),
            Percent => Some(OperatorKind::Percent),
            EqEq => Some(OperatorKind::EqEq),
            NotEq => Some(OperatorKind::NotEq),
            Le => Some(OperatorKind::Le),
            Ge => Some(OperatorKind::Ge),
            Lt => Some(OperatorKind::Lt),
            Gt => Some(OperatorKind::Gt),
            Minus => Some(OperatorKind::Minus),
            _ => None,
        };
        if let Some(kind) = operator {
            self.advance();
            return Ok((MethodName::Operator(kind), None));
        }

        let ident = self.expect_ident()?;
        let name = match ident.name.as_str() {
            "_init" => MethodName::Constructor,
            "_destroy" => MethodName::Destructor,
            _ => MethodName::Named(ident),
        };
        Ok((name, None))
    }

    fn parse_params(&mut self) -> Result<Vec<Param>, Diagnostic> {
        self.expect(LParen, "'('")?;
        let mut params = Vec::new();
        if !self.at(&RParen) {
            loop {
                let name = self.expect_ident()?;
                self.expect(Colon, "':'")?;
                let ty = self.parse_type_ref()?;
                let span = join(name.span, ty.span);
                params.push(Param { name, ty, span });
                if self.eat(&Comma).is_some() {
                    continue;
                }
                break;
            }
        }
        self.expect(RParen, "')'")?;
        Ok(params)
    }

    fn parse_property(
        &mut self,
        doc: Option<DocComment>,
        annotations: Vec<Annotation>,
        visibility: Visibility,
        is_static: bool,
    ) -> Result<PropertyDecl, Diagnostic> {
        let keyword = self.advance().span;
        let name = self.expect_ident()?;
        self.expect(Colon, "':'")?;
        let ty = self.parse_type_ref()?;
        let mut getter = None;
        let mut setter = None;
        let mut initializer = None;

        if self.eat(&Eq).is_some() {
            initializer = Some(self.parse_expr(0)?);
            self.expect(Semicolon, "';'")?;
        } else {
            self.expect(LBrace, "'{'")?;
            while !self.at_eof() && !self.at(&RBrace) {
                let accessor = self.expect_ident()?;
                match accessor.name.as_str() {
                    "get" => getter = Some(self.parse_block()?),
                    "set" => {
                        let mut param = None;
                        if self.eat(&LParen).is_some() {
                            if self.at(&Identifier) {
                                param = Some(self.expect_ident()?);
                            }
                            self.expect(RParen, "')'")?;
                        }
                        let body_start = self.peek().span;
                        let body = self.parse_block()?;
                        setter = Some(SetterDecl {
                            param,
                            body: body.clone(),
                            span: join(body_start, body.span),
                        });
                    }
                    _ => {
                        let span = accessor.span;
                        self.error(span, "LUM0411", "unexpected property accessor");
                        self.recover_to(&[RBrace]);
                    }
                }
            }
            self.expect(RBrace, "'}'")?;
        }

        Ok(PropertyDecl {
            doc,
            annotations,
            visibility,
            name,
            ty,
            getter,
            setter,
            is_static,
            initializer,
            span: join(keyword, self.previous_span()),
        })
    }

    pub(crate) fn parse_annotation(&mut self) -> Result<Annotation, Diagnostic> {
        let at = self.advance().span;
        let ident = if self.at(&Identifier) {
            self.expect_ident()?
        } else {
            let debug = format!("{:?}", self.peek_kind());
            match debug.strip_prefix("Kw") {
                Some(name) => {
                    let token = self.advance();
                    lumina_ast::Ident::new(name.to_ascii_lowercase(), token.span)
                }
                None => return Err(self.expect(Identifier, "identifier").err().unwrap()),
            }
        };
        let mut args = Vec::new();
        if self.at(&LParen) {
            self.advance();
            if !self.at(&RParen) {
                loop {
                    if self.at(&Identifier) && self.peek_nth(1).kind == Colon {
                        let name = self.expect_ident()?;
                        self.advance();
                        let value = self.parse_expr(0)?;
                        args.push(AnnotationArg::Named { name, value });
                    } else {
                        args.push(AnnotationArg::Positional(self.parse_annotation_expr()?));
                    }
                    if self.eat(&Comma).is_some() {
                        continue;
                    }
                    break;
                }
            }
            self.expect(RParen, "')'")?;
        }
        let end = self.previous_span();
        Ok(Annotation {
            name: Path::single(ident),
            args,
            span: join(at, end),
        })
    }

    /// Parses an annotation argument expression, preserving dotted symbol
    /// paths (e.g. `Base._init`) as `Expr::Path` rather than member chains.
    fn parse_annotation_expr(&mut self) -> Result<Expr, Diagnostic> {
        if self.at(&Identifier) {
            let saved = self.pos;
            let mut segments = vec![self.expect_ident()?];
            while self.at(&Dot) && self.peek_nth(1).kind == Identifier {
                self.advance();
                segments.push(self.expect_ident()?);
            }
            if !self.at(&LParen) && segments.len() > 1 {
                let start = segments[0].span;
                let end = segments.last().map_or(start, |part| part.span);
                return Ok(Expr::Path(PathExpr {
                    path: Path {
                        segments,
                        span: join(start, end),
                    },
                    span: join(start, end),
                }));
            }
            self.pos = saved;
        }
        self.parse_expr(0)
    }
}
