use lumina_ast::{
    Annotation, ClassDecl, ClassMember, DocComment, EnumDecl, GenericParam, StructDecl, Visibility,
    WhereClause, WhereConstraint,
};
use lumina_diag::Diagnostic;
use lumina_lexer::TokenKind::*;

use crate::parser::join;
use crate::Parser;

impl Parser<'_> {
    pub(crate) fn parse_class(
        &mut self,
        doc: Option<DocComment>,
        annotations: Vec<Annotation>,
        visibility: Visibility,
    ) -> Result<ClassDecl, Diagnostic> {
        let keyword = self.advance().span;
        let name = self.expect_ident()?;
        let generics = if self.at(&Lt) {
            self.parse_generic_params()?
        } else {
            Vec::new()
        };

        let mut extends = Vec::new();
        if self.eat(&KwExtends).is_some() {
            loop {
                extends.push(self.parse_type_ref()?);
                if self.eat(&Comma).is_some() {
                    continue;
                }
                break;
            }
        }

        let mut is_interface = false;
        if self.at(&Colon) && self.is_interface_marker() {
            self.advance();
            self.advance();
            is_interface = true;
        }

        let where_clauses = self.parse_where_clauses()?;
        self.expect(LBrace, "'{'")?;
        let members = self.parse_member_list();
        let close = self.expect(RBrace, "'}'")?.span;

        Ok(ClassDecl {
            doc,
            annotations,
            visibility,
            name,
            is_interface,
            generics,
            extends,
            where_clauses,
            members,
            span: join(keyword, close),
        })
    }

    fn is_interface_marker(&self) -> bool {
        let token = self.peek_nth(1);
        token.kind == KwInterface
            || (token.kind == Identifier && token.value.as_deref() == Some("Interface"))
    }

    pub(crate) fn parse_struct(
        &mut self,
        doc: Option<DocComment>,
        annotations: Vec<Annotation>,
        visibility: Visibility,
    ) -> Result<StructDecl, Diagnostic> {
        let keyword = self.advance().span;
        let name = self.expect_ident()?;
        let generics = if self.at(&Lt) {
            self.parse_generic_params()?
        } else {
            Vec::new()
        };
        let where_clauses = self.parse_where_clauses()?;
        self.expect(LBrace, "'{'")?;
        let members = self.parse_member_list();
        let close = self.expect(RBrace, "'}'")?.span;

        Ok(StructDecl {
            doc,
            annotations,
            visibility,
            name,
            generics,
            where_clauses,
            members,
            span: join(keyword, close),
        })
    }

    pub(crate) fn parse_enum(
        &mut self,
        doc: Option<DocComment>,
        annotations: Vec<Annotation>,
        visibility: Visibility,
    ) -> Result<EnumDecl, Diagnostic> {
        let keyword = self.advance().span;
        let name = self.expect_ident()?;
        self.expect(LBrace, "'{'")?;
        let mut variants = Vec::new();
        while !self.at_eof() && !self.at(&RBrace) {
            variants.push(self.expect_ident()?);
            if self.eat(&Comma).is_some() {
                if self.at(&RBrace) {
                    break;
                }
                continue;
            }
            break;
        }
        let close = self.expect(RBrace, "'}'")?.span;
        Ok(EnumDecl {
            doc,
            annotations,
            visibility,
            name,
            variants,
            span: join(keyword, close),
        })
    }

    fn parse_member_list(&mut self) -> Vec<ClassMember> {
        let mut members = Vec::new();
        while !self.at_eof() && !self.at(&RBrace) {
            let before = self.pos;
            match self.parse_class_member() {
                Ok(member) => members.push(member),
                Err(_) => self.recover_to(&[Semicolon, LBrace]),
            }
            if self.pos == before {
                self.advance();
            }
        }
        members
    }

    pub(crate) fn parse_generic_params(&mut self) -> Result<Vec<GenericParam>, Diagnostic> {
        self.advance();
        let mut params = Vec::new();
        loop {
            let name = self.expect_ident()?;
            if self.at(&Colon) {
                let span = self.peek().span;
                self.error(
                    span,
                    "LUM0410",
                    "inline generic constraints are not supported",
                );
                while !self.at_eof() && !self.at(&Gt) && !self.at(&Comma) {
                    self.advance();
                }
            }
            let name_span = name.span;
            params.push(GenericParam {
                name,
                constraints: Vec::new(),
                span: join(name_span, self.previous_span()),
            });
            if self.eat(&Comma).is_some() {
                continue;
            }
            self.expect(Gt, "'>'")?;
            break;
        }
        Ok(params)
    }

    pub(crate) fn parse_where_clauses(&mut self) -> Result<Vec<WhereClause>, Diagnostic> {
        let mut clauses = Vec::new();
        while self.at(&KwWhere) {
            let keyword = self.advance().span;
            let param = self.expect_ident()?;
            self.expect(Colon, "':'")?;
            let mut constraints = Vec::new();
            loop {
                if self.eat(&KwNew).is_some() {
                    self.expect(LParen, "'('")?;
                    self.expect(RParen, "')'")?;
                    constraints.push(WhereConstraint::New);
                } else if self.eat(&KwStruct).is_some() {
                    constraints.push(WhereConstraint::Struct);
                } else if self.eat(&KwClass).is_some() {
                    constraints.push(WhereConstraint::Class);
                } else {
                    constraints.push(WhereConstraint::Type(self.parse_type_ref()?));
                }
                if self.eat(&Comma).is_some() {
                    continue;
                }
                break;
            }
            clauses.push(WhereClause {
                param,
                constraints,
                span: join(keyword, self.previous_span()),
            });
        }
        Ok(clauses)
    }
}
