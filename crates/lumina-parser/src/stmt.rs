use lumina_ast::{
    AssertIfStmt, AssertMsgStmt, BlockStmt, CatchClause, ElseBranch, Expr, ExprStmt, ForInStmt,
    ForStmt, IfStmt, PathExpr, Pattern, ReturnStmt, Stmt, SwitchCase, SwitchStmt, ThrowStmt,
    TryStmt, VarStmt, WhileStmt,
};
use lumina_diag::{Diagnostic, Span};
use lumina_lexer::TokenKind::*;

use crate::parser::join;
use crate::Parser;

impl Parser<'_> {
    /// Consumes a `{ ... }` block and parses its statements.
    pub fn parse_block(&mut self) -> Result<BlockStmt, Diagnostic> {
        let open = self.expect(LBrace, "'{'")?.span;
        let mut stmts = Vec::new();

        while !self.at(&RBrace) && !self.at_eof() {
            let before = self.pos;
            match self.parse_stmt() {
                Ok(Some(statement)) => stmts.push(statement),
                Ok(None) => {}
                Err(diagnostic) => {
                    self.diags.push(diagnostic);
                    self.recover_stmt();
                }
            }
            if self.pos == before {
                self.recover_stmt();
            }
        }

        let close = self.expect(RBrace, "'}'")?.span;
        Ok(BlockStmt {
            stmts,
            span: join(open, close),
        })
    }

    /// Parses one statement; `None` represents an empty statement.
    pub(crate) fn parse_stmt(&mut self) -> Result<Option<Stmt>, Diagnostic> {
        if self.at(&LBrace) {
            return Ok(Some(Stmt::Block(self.parse_block()?)));
        }
        if self.at(&Semicolon) {
            self.advance();
            return Ok(None);
        }
        if self.at(&KwVar) {
            return Ok(Some(self.parse_var_stmt()?));
        }
        if self.at(&KwIf) {
            return Ok(Some(self.parse_if_stmt()?));
        }
        if self.at(&KwWhile) {
            return Ok(Some(self.parse_while_stmt()?));
        }
        if self.at(&KwFor) {
            return Ok(Some(self.parse_for_stmt()?));
        }
        if self.at(&KwSwitch) {
            return Ok(Some(self.parse_switch_stmt()?));
        }
        if self.at(&KwBreak) || self.at(&KwContinue) {
            let token = self.advance();
            self.expect(Semicolon, "';'")?;
            return Ok(Some(if token.kind == KwBreak {
                Stmt::Break(token.span)
            } else {
                Stmt::Continue(token.span)
            }));
        }
        if self.at(&KwReturn) {
            let keyword = self.advance().span;
            let expr = if self.at(&Semicolon) {
                None
            } else {
                Some(self.parse_expr(0)?)
            };
            let close = self.expect(Semicolon, "';'")?.span;
            return Ok(Some(Stmt::Return(ReturnStmt {
                expr,
                span: join(keyword, close),
            })));
        }
        if self.at(&KwThrow) {
            let keyword = self.advance().span;
            let expr = self.parse_expr(0)?;
            let close = self.expect(Semicolon, "';'")?.span;
            return Ok(Some(Stmt::Throw(ThrowStmt {
                expr,
                span: join(keyword, close),
            })));
        }
        if self.at(&KwTry) {
            return Ok(Some(self.parse_try_stmt()?));
        }
        if self.at(&KwAssert) {
            let keyword = self.advance().span;
            let statement = if self.at(&KwIf) {
                self.parse_assert_if(keyword)?
            } else {
                self.parse_assert_msg(keyword)?
            };
            return Ok(Some(statement));
        }

        let expr = self.parse_expr(0)?;
        let close = self.expect(Semicolon, "';'")?.span;
        let span = join(expr.span(), close);
        Ok(Some(Stmt::Expr(ExprStmt { expr, span })))
    }

    fn recover_stmt(&mut self) {
        if self.at(&RBrace) || self.at_eof() {
            return;
        }
        self.advance();
        self.recover_to(&[Semicolon, RBrace]);
    }

    fn parse_var_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance().span;
        let ty = self.parse_type_ref()?;
        let name = self.expect_ident()?;
        let initializer = if self.eat(&Eq).is_some() {
            Some(self.parse_expr(0)?)
        } else {
            None
        };
        let close = self.expect(Semicolon, "';'")?.span;
        Ok(Stmt::Var(VarStmt {
            ty,
            name,
            initializer,
            span: join(keyword, close),
        }))
    }

    fn parse_if_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance().span;
        self.expect(LParen, "'('")?;
        let cond = self.parse_expr(0)?;
        self.expect(RParen, "')'")?;
        let then_branch = self.parse_block()?;
        let else_branch = if self.eat(&KwElse).is_some() {
            if self.at(&KwIf) {
                Some(ElseBranch::ElseIf(Box::new(
                    match self.parse_if_stmt()? {
                        Stmt::If(value) => value,
                        _ => unreachable!(),
                    },
                )))
            } else {
                Some(ElseBranch::Else(self.parse_block()?))
            }
        } else {
            None
        };
        Ok(Stmt::If(IfStmt {
            cond,
            then_branch,
            else_branch,
            span: join(keyword, self.previous_span()),
        }))
    }

    fn parse_while_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance().span;
        self.expect(LParen, "'('")?;
        let cond = self.parse_expr(0)?;
        self.expect(RParen, "')'")?;
        let body = self.parse_block()?;
        Ok(Stmt::While(WhileStmt {
            cond,
            body,
            span: join(keyword, self.previous_span()),
        }))
    }

    fn parse_for_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance().span;
        self.expect(LParen, "'('")?;

        if self.at(&KwVar) {
            let saved = self.pos;
            let saved_diags = self.diags.len();
            self.advance();
            let ty = match self.parse_type_ref() {
                Ok(value) => value,
                Err(_) => {
                    self.rollback(saved, saved_diags);
                    return self.parse_c_style_for(keyword);
                }
            };
            let name = match self.expect_ident() {
                Ok(value) => value,
                Err(_) => {
                    self.rollback(saved, saved_diags);
                    return self.parse_c_style_for(keyword);
                }
            };
            if self.at(&KwIn) {
                self.advance();
                let iterable = self.parse_expr(0)?;
                self.expect(RParen, "')'")?;
                let body = self.parse_block()?;
                return Ok(Stmt::ForIn(ForInStmt {
                    var_ty: Some(ty),
                    var_name: name,
                    iterable,
                    body,
                    span: join(keyword, self.previous_span()),
                }));
            }
            self.rollback(saved, saved_diags);
        }

        if self.at(&Identifier) && self.peek_nth(1).kind == KwIn {
            let name = self.expect_ident()?;
            self.advance();
            let iterable = self.parse_expr(0)?;
            self.expect(RParen, "')'")?;
            let body = self.parse_block()?;
            return Ok(Stmt::ForIn(ForInStmt {
                var_ty: None,
                var_name: name,
                iterable,
                body,
                span: join(keyword, self.previous_span()),
            }));
        }

        self.parse_c_style_for(keyword)
    }

    fn parse_c_style_for(&mut self, keyword: Span) -> Result<Stmt, Diagnostic> {
        let init = if self.at(&Semicolon) {
            None
        } else {
            Some(Box::new(self.parse_for_simple_stmt()?))
        };
        self.expect(Semicolon, "';'")?;
        let cond = if self.at(&Semicolon) {
            None
        } else {
            Some(self.parse_expr(0)?)
        };
        self.expect(Semicolon, "';'")?;
        let update = if self.at(&RParen) {
            None
        } else {
            Some(Box::new(self.parse_for_simple_stmt()?))
        };
        self.expect(RParen, "')'")?;
        let body = self.parse_block()?;
        Ok(Stmt::For(ForStmt {
            init,
            cond,
            update,
            body,
            span: join(keyword, self.previous_span()),
        }))
    }

    fn parse_for_simple_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        if self.at(&KwVar) {
            return self.parse_var_stmt_without_semicolon();
        }
        let expr = self.parse_expr(0)?;
        let span = expr.span();
        Ok(Stmt::Expr(ExprStmt { expr, span }))
    }

    fn parse_var_stmt_without_semicolon(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance().span;
        let ty = self.parse_type_ref()?;
        let name = self.expect_ident()?;
        let initializer = if self.eat(&Eq).is_some() {
            Some(self.parse_expr(0)?)
        } else {
            None
        };
        Ok(Stmt::Var(VarStmt {
            ty,
            name,
            initializer,
            span: join(keyword, self.previous_span()),
        }))
    }

    fn parse_try_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance().span;
        let body = self.parse_block()?;
        let mut catches = Vec::new();
        let mut finally = None;

        loop {
            if self.at(&KwCatch)
                || (self.at(&Identifier) && self.peek().value.as_deref() == Some("catch"))
            {
                self.advance();
                self.expect(LParen, "'('")?;
                let var = self.expect_ident()?;
                self.expect(Colon, "':'")?;
                let ty = self.parse_type_ref()?;
                self.expect(RParen, "')'")?;
                let handler = self.parse_block()?;
                let span = join(var.span, handler.span);
                catches.push(CatchClause {
                    var,
                    ty,
                    body: handler,
                    span,
                });
                continue;
            }
            if self.at(&KwFinally)
                || (self.at(&Identifier) && self.peek().value.as_deref() == Some("finally"))
            {
                self.advance();
                finally = Some(self.parse_block()?);
                continue;
            }
            break;
        }

        Ok(Stmt::Try(TryStmt {
            body,
            catches,
            finally,
            span: join(keyword, self.previous_span()),
        }))
    }

    fn parse_assert_if(&mut self, keyword: Span) -> Result<Stmt, Diagnostic> {
        self.advance();
        self.expect(LParen, "'('")?;
        let cond = self.parse_expr(0)?;
        self.expect(RParen, "')'")?;
        self.expect(Comma, "','")?;
        let message = self.parse_expr(0)?;
        let close = self.expect(Semicolon, "';'")?.span;
        Ok(Stmt::AssertIf(AssertIfStmt {
            cond,
            message,
            span: join(keyword, close),
        }))
    }

    fn parse_assert_msg(&mut self, keyword: Span) -> Result<Stmt, Diagnostic> {
        let message = self.parse_expr(0)?;
        let close = self.expect(Semicolon, "';'")?.span;
        Ok(Stmt::AssertMsg(AssertMsgStmt {
            message,
            span: join(keyword, close),
        }))
    }

    fn parse_switch_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance().span;
        self.expect(LParen, "'('")?;
        let value = self.parse_expr(0)?;
        self.expect(RParen, "')'")?;
        self.expect(LBrace, "'{'")?;

        let mut cases = Vec::new();
        let mut default = None;
        while !self.at_eof() && !self.at(&RBrace) {
            if self.at(&KwCase) {
                cases.push(self.parse_switch_case()?);
            } else if self.at(&KwDefault) {
                self.advance();
                self.expect(Colon, "':'")?;
                default = Some(self.parse_case_body()?);
            } else {
                return Err(self.make_error("LUM0411", "unexpected switch arm"));
            }
        }
        self.expect(RBrace, "'}'")?;
        Ok(Stmt::Switch(SwitchStmt {
            value,
            cases,
            default,
            span: join(keyword, self.previous_span()),
        }))
    }

    fn parse_switch_case(&mut self) -> Result<SwitchCase, Diagnostic> {
        let keyword = self.advance().span;
        let patterns = self.parse_pattern_list()?;
        let pattern = if patterns.len() == 1 {
            patterns.into_iter().next().unwrap()
        } else {
            Pattern::Or(patterns)
        };
        let guard = if self.eat(&KwWhen).is_some() {
            Some(self.parse_expr(0)?)
        } else {
            None
        };
        self.expect(Colon, "':'")?;
        let body = self.parse_case_body()?;
        Ok(SwitchCase {
            patterns: vec![pattern],
            guard,
            body,
            span: join(keyword, self.previous_span()),
        })
    }

    fn parse_case_body(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        let mut body = Vec::new();
        while !self.at_eof() && !self.at(&RBrace) && !self.at(&KwCase) && !self.at(&KwDefault) {
            let before = self.pos;
            match self.parse_stmt() {
                Ok(Some(statement)) => body.push(statement),
                Ok(None) => {}
                Err(diagnostic) => {
                    self.diags.push(diagnostic);
                    self.recover_stmt();
                }
            }
            if self.pos == before {
                self.recover_stmt();
            }
        }
        Ok(body)
    }

    fn parse_pattern_list(&mut self) -> Result<Vec<Pattern>, Diagnostic> {
        let mut patterns = vec![self.parse_one_pattern()?];
        while self.eat(&Pipe).is_some() {
            patterns.push(self.parse_one_pattern()?);
        }
        Ok(patterns)
    }

    fn parse_one_pattern(&mut self) -> Result<Pattern, Diagnostic> {
        match self.peek_kind() {
            IntLiteral | FloatLiteral | StringLiteral | CharLiteral | KwTrue | KwFalse | KwNull => {
                Ok(Pattern::Const(self.parse_primary()?))
            }
            KwInt | KwLong | KwFloat | KwDouble | KwChar | KwString | KwBool | KwObject => {
                let ty = self.parse_type_ref()?;
                let bind = if self.at(&Identifier) {
                    Some(self.expect_ident()?)
                } else {
                    None
                };
                Ok(Pattern::Type { ty, bind })
            }
            Identifier => {
                let saved = self.pos;
                let saved_diags = self.diags.len();
                match self.parse_type_ref() {
                    Ok(ty) => {
                        let bind = if self.at(&Identifier) {
                            Some(self.expect_ident()?)
                        } else {
                            None
                        };
                        Ok(Pattern::Type { ty, bind })
                    }
                    Err(_) => {
                        self.rollback(saved, saved_diags);
                        let segments = self.parse_ident_path()?;
                        let start = segments.first().map_or(self.peek().span, |part| part.span);
                        let end = segments.last().map_or(start, |part| part.span);
                        let span = join(start, end);
                        Ok(Pattern::Const(Expr::Path(PathExpr {
                            path: lumina_ast::Path { segments, span },
                            span,
                        })))
                    }
                }
            }
            _ => Err(self.make_error("LUM0430", "expected pattern")),
        }
    }

    fn make_error(&mut self, code: &'static str, message: &str) -> Diagnostic {
        let span = self.peek().span;
        self.error(span, code, message)
    }
}
