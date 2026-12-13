//! Native build command implementation.

use std::fs;
use std::path::{Path, PathBuf};

use lumina_diag::{render, Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;

fn print_diags(diags: &[Diagnostic], sm: &SourceMap) {
    for diagnostic in diags {
        eprintln!("{}", render(diagnostic, sm));
        eprintln!();
    }
}

fn has_errors(diags: &[Diagnostic]) -> bool {
    diags.iter().any(|diagnostic| diagnostic.severity == Severity::Error)
}

/// Compiles `file` into a LIR program, reusing the `run` pipeline.
fn compile_file(file: &Path) -> Result<lumina_lir::Program, i32> {
    let src = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("error: cannot read '{}': {}", file.display(), error);
            return Err(1);
        }
    };
    let mut sm = SourceMap::new();
    let pre = match Preprocessor::run(&src, &[]) {
        Ok(value) => value,
        Err(diags) => {
            print_diags(&diags, &sm);
            return Err(1);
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
        return Err(1);
    }
    let analyzed = lumina_sema::analyze(&ast, &sm, Some(lumina_stdlib::inject_builtins));
    diags.extend(analyzed.diags.iter().cloned());
    if has_errors(&diags) {
        print_diags(&diags, &sm);
        return Err(1);
    }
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
        return Err(1);
    }
    if lumina_lir::verify(&program).is_err() {
        eprintln!("error: generated program failed verification");
        return Err(1);
    }
    if program.entry.is_none() {
        if let Err(diags) = lumina_lowering::find_entry(&program, &analyzed.table) {
            print_diags(&diags, &sm);
        }
        return Err(1);
    }
    Ok(program)
}

/// Locates the bootstrap template and runtime DLL near the compiler binary.
fn toolchain_paths() -> (PathBuf, PathBuf) {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let candidates = [
        exe_dir.clone(),
        exe_dir.parent().map_or(exe_dir.clone(), |parent| parent.join("release")),
        exe_dir.parent().map_or(exe_dir.clone(), |parent| parent.join("debug")),
    ];
    let template_name = if cfg!(windows) { "luminabase.dll" } else { "libluminabase.so" };
    let runtime_name = if cfg!(windows) { "lumina.dll" } else { "liblumina.so" };
    let template = candidates
        .iter()
        .map(|dir| dir.join(template_name))
        .find(|path| {
            path.exists()
                && std::fs::read(path)
                    .ok()
                    .and_then(|bytes| lumina_codegen::extract_base_exe(&bytes).ok())
                    .is_some()
        })
        .unwrap_or_else(|| candidates[0].join(template_name));
    let runtime = candidates
        .iter()
        .map(|dir| dir.join(runtime_name))
        .find(|path| path.exists())
        .unwrap_or_else(|| candidates[0].join(runtime_name));
    (template, runtime)
}

/// Finds `lumina.toml` from the source directory upward, falling back to CWD.
fn find_project_toml(file: &Path) -> PathBuf {
    let mut dir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
    loop {
        let candidate = dir.join("lumina.toml");
        if candidate.exists() {
            return candidate;
        }
        if !dir.pop() {
            break;
        }
    }
    PathBuf::from("lumina.toml")
}

/// Builds a native executable for `file`, returning an exit code.
pub fn build_file(file: &Path, output: Option<&Path>) -> i32 {
    let program = match compile_file(file) {
        Ok(program) => program,
        Err(code) => return code,
    };
    let blob = match lumina_lir::serialize_program(&program) {
        Ok(blob) => blob,
        Err(error) => {
            eprintln!("error: cannot serialize program: {error}");
            return 1;
        }
    };
    let (template, runtime) = toolchain_paths();
    let dll_bytes = match fs::read(&template) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot read bootstrap template '{:?}': {}", template, error);
            return 1;
        }
    };
    let mut exe_bytes = match lumina_codegen::extract_base_exe(&dll_bytes) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot extract base executable: {error}");
            return 1;
        }
    };
    // Fill the reserved .rsrc section from lumina.toml's [executable] section.
    let toml_path = find_project_toml(file);
    let manifest = match lumina_codegen::parse_manifest(&toml_path) {
        Ok(manifest) => manifest,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    match lumina_codegen::build_resource_section(&manifest) {
        Ok(resource) => {
            if let Err(error) = lumina_codegen::fill_resource_section(&mut exe_bytes, &resource) {
                eprintln!("error: cannot fill resource section: {error}");
                return 1;
            }
        }
        Err(error) => {
            eprintln!("error: cannot build resource section: {error}");
            return 1;
        }
    }

    lumina_codegen::append_blob(&mut exe_bytes, &blob);
    let output_dir = output.map_or_else(|| PathBuf::from("target"), Path::to_path_buf);
    if let Err(error) = fs::create_dir_all(&output_dir) {
        eprintln!("error: cannot create output directory: {error}");
        return 1;
    }
    let stem = file.file_stem().unwrap_or_default();
    let mut exe_path = output_dir.join(stem);
    exe_path.set_extension(if cfg!(windows) { "exe" } else { "bin" });
    if let Err(error) = fs::write(&exe_path, &exe_bytes) {
        eprintln!("error: cannot write '{}': {}", exe_path.display(), error);
        return 1;
    }
    let mut runtime_path = output_dir.join(if cfg!(windows) { "lumina.dll" } else { "liblumina.so" });
    if runtime.exists() {
        if let Err(error) = fs::copy(&runtime, &runtime_path) {
            eprintln!("error: cannot copy runtime DLL: {error}");
            return 1;
        }
    } else {
        // Fall back to the workspace build output.
        let fallback = PathBuf::from("target/debug/lumina.dll");
        if fallback.exists() {
            let _ = fs::copy(&fallback, &runtime_path);
        } else {
            runtime_path = PathBuf::new();
        }
    }
    println!("built: {}", exe_path.display());
    if !runtime_path.as_os_str().is_empty() {
        println!("runtime: {}", runtime_path.display());
    }
    0
}
