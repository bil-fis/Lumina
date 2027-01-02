use std::fs;
use std::path::PathBuf;

use lumina_diag::{render, Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{extract_docs_with_diags, FileDoc};

/// Syntax- and semantics-checks `files` and returns a process exit code.
pub fn run_check(files: &[PathBuf], dump_ast: bool, dump_doc: bool, deny_warnings: bool) -> i32 {
    let mut sm = SourceMap::new();
    let mut all_diags: Vec<Diagnostic> = Vec::new();
    let mut has_error = false;

    for path in files {
        let src = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("error: cannot read '{}': {}", path.display(), error);
                has_error = true;
                continue;
            }
        };

        let pre = match Preprocessor::run(&src, &[]) {
            Ok(value) => value,
            Err(diagnostics) => {
                all_diags.extend(diagnostics);
                has_error = true;
                continue;
            }
        };
        let fid = sm.add(path.display().to_string(), pre.text.clone());

        let mut lexer = Lexer::new(&pre.text, fid);
        let (tokens, lex_diags) = lexer.tokenize();
        let lex_has_error = lex_diags
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error);
        all_diags.extend(lex_diags);

        let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
        all_diags.extend(parse_diags);

        let parse_has_error = all_diags.iter().any(|diagnostic| {
            diagnostic.severity == Severity::Error && diagnostic.span.file == fid
        });
        let result = if parse_has_error {
            None
        } else {
            let analyzed =
                lumina_sema::analyze(&ast, &mut sm, Some(lumina_stdlib::inject_builtins));
            all_diags.extend(analyzed.diags.iter().cloned());
            Some(analyzed)
        };

        let mut file_doc = None;
        if dump_doc {
            if let Some(analyzed) = &result {
                let (doc, doc_diags) = extract_docs_with_diags(&ast, &analyzed.table);
                all_diags.extend(doc_diags);
                file_doc = Some(doc);
            }
        }

        let file_has_error = lex_has_error
            || all_diags
                .iter()
                .filter(|diagnostic| diagnostic.span.file == fid)
                .any(|diagnostic| diagnostic.severity == Severity::Error);
        if file_has_error {
            has_error = true;
            continue;
        }

        if dump_ast {
            println!("// ==== AST for {} ====", path.display());
            println!("{ast:#?}");
        }
        if dump_doc {
            if let Some(doc) = &file_doc {
                print_file_doc(doc, &path.display().to_string());
            }
        }
    }

    for diagnostic in &all_diags {
        eprintln!("{}", render(diagnostic, &sm));
        eprintln!();
    }

    let errors = all_diags
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .count();
    let warnings = all_diags
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Warning)
        .count();

    let lang = lumina_diag::i18n::current_lang();
    let error_prefix = lumina_diag::i18n::lookup("severity.error", lang).unwrap_or("error");
    let warning_prefix = lumina_diag::i18n::lookup("severity.warning", lang).unwrap_or("warning");

    if has_error || errors > 0 || (deny_warnings && warnings > 0) {
        let template = lumina_diag::i18n::lookup("cli.compile_failed", lang)
            .unwrap_or("could not compile due to {count} error(s)");
        let args = std::collections::HashMap::from([("count".to_owned(), errors.to_string())]);
        eprintln!(
            "{error_prefix}: {}",
            lumina_diag::i18n::fill_template(template, &args)
        );
        if warnings > 0 {
            print_warning_summary(warning_prefix, warnings, lang);
        }
        return 1;
    }

    if warnings > 0 {
        print_warning_summary(warning_prefix, warnings, lang);
    }
    0
}

fn print_warning_summary(prefix: &str, warnings: usize, lang: &str) {
    let template = lumina_diag::i18n::lookup("cli.warnings_emitted", lang)
        .unwrap_or("{count} warning(s) emitted");
    let args = std::collections::HashMap::from([("count".to_owned(), warnings.to_string())]);
    eprintln!(
        "{prefix}: {}",
        lumina_diag::i18n::fill_template(template, &args)
    );
}

fn print_file_doc(doc: &FileDoc, file_name: &str) {
    println!("// ==== DOC for {file_name} ====");
    for type_doc in &doc.types {
        println!("Type: {}", type_doc.full_name);
        if let Some(parsed) = &type_doc.doc {
            print_doc_lines(parsed, "  ");
        }
        for member in &type_doc.members {
            println!("  member: {} [{:?}]", member.name, member.kind);
            if let Some(parsed) = &member.doc {
                print_doc_lines(parsed, "    ");
            }
        }
        println!();
    }
}

fn print_doc_lines(parsed: &lumina_sema::DocParsed, indent: &str) {
    if !parsed.summary.is_empty() {
        println!("{indent}summary: {}", parsed.summary);
    }
    for (name, text) in &parsed.params {
        println!("{indent}param[{name}]: {text}");
    }
    if let Some(text) = &parsed.returns {
        println!("{indent}returns: {text}");
    }
    for (name, text) in &parsed.throws {
        println!("{indent}throws[{name}]: {text}");
    }
    for text in &parsed.examples {
        println!("{indent}example: {text}");
    }
    if let Some(text) = &parsed.deprecated {
        println!("{indent}deprecated: {text}");
    }
}
