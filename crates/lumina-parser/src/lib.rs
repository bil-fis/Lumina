//! Parser for the Lumina language (declaration layer and expressions).

// The public parser API returns diagnostics by value by design.
#![allow(clippy::result_large_err)]

mod decl;
mod expr;
mod file;
mod member;
mod parser;
mod stmt;
mod types;

pub use lumina_ast::SourceFile;
pub use parser::Parser;

use lumina_diag::{Diagnostic, FileId, SourceMap};
use lumina_lexer::Token;

/// Parses a token stream into a [`SourceFile`] and returns all diagnostics.
pub fn parse_source_file(
    tokens: Vec<Token>,
    file: FileId,
    sm: &SourceMap,
) -> (SourceFile, Vec<Diagnostic>) {
    let mut parser = Parser::new(tokens, file, sm);
    let source_file = parser.parse_file();
    (source_file, parser.diags)
}
