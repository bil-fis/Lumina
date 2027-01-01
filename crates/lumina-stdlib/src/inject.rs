//! Injection of the embedded standard-library declarations.
//!
//! The standard library is written in Lumina itself (`stdlib/**/*.lu`). This
//! module parses those sources and feeds them through the regular semantic
//! collection passes, so injected symbols behave exactly like user
//! declarations.

use lumina_ast::SourceFile as AstFile;
use lumina_diag::{Diagnostic, Label, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{collect_members, collect_type_names, SymbolTable};

use crate::embedded::STDLIB_FILES;
use crate::host::host_fn_by_name;

/// Short names that only become visible after the matching `import`.
///
/// Collection registers every declared short name. Collections, IO types and
/// `Time.Stopwatch` intentionally stay behind their namespace import, so their
/// short aliases are removed again.
const IMPORT_GATED_SHORT_NAMES: &[&str] = &[
    "File",
    "Dir",
    "Path",
    "Stopwatch",
    "List",
    "Map",
    "Set",
    "Queue",
    "Stack",
];

/// Parses every embedded declaration file and injects its symbols into `table`.
///
/// The declaration sources are registered in `sm` (idempotently by path) so
/// diagnostics and editor features can point at them.
pub fn inject_builtins(table: &mut SymbolTable, sm: &mut SourceMap, diags: &mut Vec<Diagnostic>) {
    let mut files: Vec<AstFile> = Vec::with_capacity(STDLIB_FILES.len());
    for &(path, source) in STDLIB_FILES {
        let pre = match Preprocessor::run(source, &[]) {
            Ok(pre) => pre,
            Err(errors) => {
                diags.extend(errors);
                continue;
            }
        };
        // The preprocessed text is what the spans refer to, so it is the text
        // stored in the source map (the raw source may still contain `\r`).
        let fid = match sm.find_by_name(path) {
            Some(fid) => fid,
            None => sm.add(path, &pre.text),
        };
        let mut lexer = Lexer::new(&pre.text, fid);
        let (tokens, lex_diags) = lexer.tokenize();
        diags.extend(lex_diags);
        let (ast, parse_diags) = parse_source_file(tokens, fid, sm);
        diags.extend(parse_diags);
        files.push(ast);
    }

    // Two passes over all files, so a declaration may refer to a type that is
    // declared in a different (also later) file. The embedded declarations are
    // all annotated `@LuminaStd`, so they must not be skipped here.
    for file in &files {
        collect_type_names(file, table, diags, false);
    }
    for file in &files {
        collect_members(file, table, diags, false);
    }

    hide_import_gated_short_names(table);
    register_aliases(table);
    fill_host_fn_idx(table, diags);
}

/// Removes short aliases that must stay behind an explicit `import`.
fn hide_import_gated_short_names(table: &mut SymbolTable) {
    for name in IMPORT_GATED_SHORT_NAMES {
        table.name_to_ty.remove(*name);
    }
}

/// Registers the legacy fully-qualified aliases that `.lu` files cannot express.
fn register_aliases(table: &mut SymbolTable) {
    // `Object` and `String` are primitive names in type position, yet the
    // primitive wrapper lookup needs their injected type classes.
    let base_types = [
        ("Object", "System.Object"),
        ("String", "System.String"),
        ("Console", "System.Console"),
        ("Math", "System.Math"),
    ];
    for (short, full) in base_types {
        if let Some(ty) = table.name_to_ty.get(full).cloned() {
            table.name_to_ty.insert(short.to_owned(), ty);
        }
    }

    let aliases = [
        ("System.Exception", "Exception"),
        ("System.IO.Console", "System.Console"),
        ("System.Collections.Generic.List", "Lumina.Generic.List"),
        (
            "System.Collections.Generic.Dictionary",
            "Lumina.Generic.Map",
        ),
        ("System.General.Math", "System.Math"),
        ("System.General.DateTime", "System.DateTime"),
        ("System.General.TimeSpan", "System.TimeSpan"),
        ("System.Windows.Types.IntPtr", "System.IntPtr"),
        ("System.Text", "Text"),
    ];
    for (alias, full) in aliases {
        if let Some(ty) = table.name_to_ty.get(full).cloned() {
            table.name_to_ty.insert(alias.to_owned(), ty);
        }
    }
}

/// Resolves every `@host("...")` name into its `host_fn_idx`.
fn fill_host_fn_idx(table: &mut SymbolTable, diags: &mut Vec<Diagnostic>) {
    for info in &mut table.types {
        for methods in info.members.methods.values_mut() {
            for method in methods {
                let Some(name) = method.host_fn_name.clone() else {
                    continue;
                };
                match host_fn_by_name(&name) {
                    Some(index) => {
                        method.host_fn_idx = Some(index);
                        method.is_extern = true;
                        method.has_body = false;
                        method.visibility = lumina_ast::Visibility::Public;
                    }
                    None => {
                        let message = format!("unknown host function `{name}`");
                        diags.push(Diagnostic {
                            code: "LUM0530",
                            severity: Severity::Error,
                            message: message.clone(),
                            message_key: None,
                            message_args: Default::default(),
                            span: method.span,
                            labels: vec![Label {
                                span: method.span,
                                message,
                                message_key: None,
                                message_args: Default::default(),
                            }],
                            notes: Vec::new(),
                            suggestions: Vec::new(),
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unknown_host_fn_reports_lum0530() {
        let mut table = SymbolTable::new();
        let mut sm = SourceMap::new();
        let mut diags = Vec::new();
        inject_builtins(&mut table, &mut sm, &mut diags);
        assert!(diags.is_empty(), "injection diagnostics: {diags:#?}");

        let console = table
            .types
            .iter_mut()
            .find(|info| info.full_name == "System.Console")
            .expect("System.Console");
        let method = console
            .members
            .methods
            .values_mut()
            .flatten()
            .next()
            .expect("at least one Console method");
        method.host_fn_name = Some("nope".to_owned());

        let mut diags = Vec::new();
        fill_host_fn_idx(&mut table, &mut diags);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code, "LUM0530");
        assert!(diags[0].message.contains("nope"));
    }
}
