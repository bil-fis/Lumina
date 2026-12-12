use lumina_ast::{
    Annotation, DocComment, Ident, ImportDecl, ImportName, Item, NamespaceBlock, NamespaceDecl,
    SourceFile, Visibility,
};
use lumina_diag::Diagnostic;
use lumina_lexer::TokenKind::*;

use crate::parser::join;
use crate::Parser;

impl Parser<'_> {
    /// Parses the whole source file.
    pub fn parse_file(&mut self) -> SourceFile {
        let _ = self.source_map();
        let mut namespaces = Vec::new();
        let mut imports = Vec::new();
        let mut items = Vec::new();

        while !self.at_eof() {
            let before = self.pos;
            if self.at(&KwNamespace) && !self.namespace_has_brace() {
                match self.parse_namespace_decl() {
                    Ok(value) => namespaces.push(value),
                    Err(_) => self.recover_to(&[Semicolon, LBrace]),
                }
            } else if self.at(&KwImport) || self.at(&KwFrom) {
                match self.parse_import() {
                    Ok(value) => imports.push(value),
                    Err(_) => self.recover_to(&[Semicolon, LBrace]),
                }
            } else {
                match self.parse_item() {
                    Ok(value) => items.push(value),
                    Err(_) => self.recover_to(&[Semicolon, LBrace]),
                }
            }
            if self.pos == before {
                self.advance();
            }
        }

        SourceFile {
            namespaces,
            imports,
            items,
            span: join(self.first_span(), self.last_span()),
        }
    }

    fn namespace_has_brace(&self) -> bool {
        let mut index = self.pos + 1;
        if !self.is_ident_at(index) {
            return false;
        }
        index += 1;
        while self.kind_at(index) == Some(&Dot) {
            if !self.is_ident_at(index + 1) {
                return false;
            }
            index += 2;
        }
        self.kind_at(index) == Some(&LBrace)
    }

    fn is_ident_at(&self, index: usize) -> bool {
        self.kind_at(index) == Some(&Identifier)
    }

    fn kind_at(&self, index: usize) -> Option<&lumina_lexer::TokenKind> {
        self.token_at(index).map(|token| &token.kind)
    }

    fn parse_namespace_decl(&mut self) -> Result<NamespaceDecl, Diagnostic> {
        let keyword = self.advance().span;
        let path = self.parse_ident_path()?;
        let semicolon = self.expect(Semicolon, "';'")?.span;
        Ok(NamespaceDecl {
            path,
            span: join(keyword, semicolon),
        })
    }

    pub(crate) fn parse_namespace_block(&mut self) -> Result<NamespaceBlock, Diagnostic> {
        let keyword = self.advance().span;
        let path = self.parse_ident_path()?;
        self.expect(LBrace, "'{'")?;

        let mut items = Vec::new();
        while !self.at_eof() && !self.at(&RBrace) {
            let before = self.pos;
            match self.parse_item() {
                Ok(item) => items.push(item),
                Err(_) => self.recover_to(&[Semicolon, LBrace]),
            }
            if self.pos == before {
                self.advance();
            }
        }
        let close = self.expect(RBrace, "'}'")?.span;
        Ok(NamespaceBlock {
            path,
            items,
            span: join(keyword, close),
        })
    }

    pub(crate) fn parse_ident_path(&mut self) -> Result<Vec<Ident>, Diagnostic> {
        let mut parts = vec![self.expect_ident()?];
        while self.eat(&Dot).is_some() {
            parts.push(self.expect_ident()?);
        }
        Ok(parts)
    }

    pub(crate) fn parse_import(&mut self) -> Result<ImportDecl, Diagnostic> {
        if self.at(&KwFrom) {
            return self.parse_from_import();
        }
        let keyword = self.advance().span;
        let path = self.parse_ident_path()?;
        let alias = self.parse_optional_alias()?;
        let semicolon = self.expect(Semicolon, "';'")?.span;
        Ok(ImportDecl::Import {
            path,
            alias,
            span: join(keyword, semicolon),
        })
    }

    fn parse_from_import(&mut self) -> Result<ImportDecl, Diagnostic> {
        let keyword = self.advance().span;
        let module = self.parse_ident_path()?;
        self.expect(KwImport, "'import'")?;
        let mut names = Vec::new();
        loop {
            let name = self.expect_ident()?;
            let alias = self.parse_optional_alias()?;
            let span = join(name.span, alias.as_ref().map_or(name.span, |a| a.span));
            names.push(ImportName { name, alias, span });
            if self.eat(&Comma).is_some() {
                continue;
            }
            break;
        }
        let semicolon = self.expect(Semicolon, "';'")?.span;
        Ok(ImportDecl::From {
            module,
            names,
            span: join(keyword, semicolon),
        })
    }

    fn parse_optional_alias(&mut self) -> Result<Option<Ident>, Diagnostic> {
        if self.eat(&KwAs).is_some() {
            Ok(Some(self.expect_ident()?))
        } else {
            Ok(None)
        }
    }

    pub(crate) fn parse_item(&mut self) -> Result<Item, Diagnostic> {
        let (doc, annotations, visibility) = self.parse_header();
        if self.at(&KwClass) || self.at(&At) {
            return Ok(Item::Class(self.parse_class(
                doc,
                annotations,
                visibility,
            )?));
        }
        if self.at(&KwStruct) {
            return Ok(Item::Struct(self.parse_struct(
                doc,
                annotations,
                visibility,
            )?));
        }
        if self.at(&KwEnum) {
            return Ok(Item::Enum(self.parse_enum(doc, annotations, visibility)?));
        }
        if self.at(&KwNamespace) {
            return Ok(Item::Namespace(self.parse_namespace_block()?));
        }
        if self.at(&KwImport) || self.at(&KwFrom) {
            return Ok(Item::Import(self.parse_import()?));
        }
        let span = self.peek().span;
        Err(self.error(span, "LUM0411", "unexpected item"))
    }

    pub(crate) fn parse_header(&mut self) -> (Option<DocComment>, Vec<Annotation>, Visibility) {
        let doc = if self.at(&DocComment) {
            let token = self.advance();
            Some(DocComment {
                raw: token.value.unwrap_or_default(),
                span: token.span,
            })
        } else {
            None
        };
        let mut annotations = Vec::new();
        while self.at(&At) {
            match self.parse_annotation() {
                Ok(annotation) => annotations.push(annotation),
                Err(_) => break,
            }
        }
        let visibility = if self.eat(&KwPublic).is_some() {
            Visibility::Public
        } else if self.eat(&KwPrivate).is_some() {
            Visibility::Private
        } else if self.eat(&KwProtected).is_some() {
            Visibility::Protected
        } else {
            Visibility::Inherit
        };
        (doc, annotations, visibility)
    }
}
