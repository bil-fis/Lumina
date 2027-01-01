//! Compile-and-run command implementation.

use std::fs;
use std::path::Path;

use lumina_diag::{render, Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::verify;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, RuntimeError, Value};
use lumina_stdlib::{host_fns, inject_builtins};

use crate::args::Tier;

fn print_diags(diags: &[Diagnostic], sm: &SourceMap) {
    for diagnostic in diags {
        eprintln!("{}", render(diagnostic, sm));
        eprintln!();
    }
}

fn has_errors(diags: &[Diagnostic]) -> bool {
    diags
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

fn print_warnings(diags: &[Diagnostic], sm: &SourceMap) {
    for diagnostic in diags {
        if diagnostic.severity == Severity::Warning {
            eprintln!("{}", render(diagnostic, sm));
            eprintln!();
        }
    }
}

/// Formats a thrown value for the uncaught-exception diagnostic.
fn format_exception_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.to_string(),
        Value::Int(number) => number.to_string(),
        Value::Null => "null".to_owned(),
        other => format!("{other:?}"),
    }
}

/// Compiles and runs `file` with the given program arguments, returning an exit code.
pub fn run_file(file: &Path, tier: Tier, program_args: &[String]) -> i32 {
    if tier == Tier::Jit {
        eprintln!("error: JIT is not implemented in this version");
        return 2;
    }

    let src = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("error: cannot read '{}': {}", file.display(), error);
            return 1;
        }
    };

    let mut sm = SourceMap::new();
    let pre = match Preprocessor::run(&src, &[]) {
        Ok(value) => value,
        Err(diags) => {
            print_diags(&diags, &sm);
            return 1;
        }
    };
    let fid = sm.add(file.display().to_string(), pre.text.clone());

    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, lex_diags) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    let mut diags = lex_diags;
    diags.extend(parse_diags);
    if has_errors(&diags) {
        print_diags(&diags, &sm);
        return 1;
    }

    let analyzed = lumina_sema::analyze(&ast, &mut sm, Some(inject_builtins));
    diags.extend(analyzed.diags.iter().cloned());
    if has_errors(&diags) {
        print_diags(&diags, &sm);
        return 1;
    }
    // Warnings such as `LUM0705` are reported without blocking execution.
    print_warnings(&diags, &sm);

    let (program, lower_diags) = lumina_lowering::lower_program(
        &ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    diags.extend(lower_diags);
    if has_errors(&diags) {
        print_diags(&diags, &sm);
        return 1;
    }

    let verified = match verify(&program) {
        Ok(value) => value,
        Err(diags) => {
            print_diags(&diags, &sm);
            return 1;
        }
    };

    let Some(entry) = program.entry else {
        if let Err(diags) = lumina_lowering::find_entry(&program, &analyzed.table) {
            print_diags(&diags, &sm);
        }
        return 1;
    };

    let mut interp = Interpreter::new();
    interp.register_host_fns(host_fns());
    interp.set_program_args(program_args.to_vec());
    match interp.execute_program(&program, &verified, entry, Vec::new()) {
        Ok(Value::Int(code)) => code,
        Ok(_) => 0,
        Err(RuntimeError::Exception { value, trace }) => {
            eprintln!(
                "error: uncaught exception: {}",
                format_exception_value(&value)
            );
            for frame in trace.iter().rev() {
                eprintln!("  at {}", frame.method_name);
            }
            1
        }
        Err(RuntimeError::ProcessExit(code)) => code,
        Err(error) => {
            eprintln!("error: runtime error: {error}");
            1
        }
    }
}
