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

fn print_warnings(diags: &[Diagnostic], sm: &SourceMap) {
    for diagnostic in diags {
        if diagnostic.severity == Severity::Warning {
            eprintln!("{}", render(diagnostic, sm));
            eprintln!();
        }
    }
}

/// Computes the assembly name by priority: `[assembly]` name, `[package]` name,
/// last segment of the top-level namespace, then the source file stem.
fn compute_assembly_name(file: &Path, config: &lumina_codegen::AssemblyConfig) -> String {
    if let Some(name) = &config.name {
        return name.clone();
    }
    if let Some(name) = &config.package_name {
        return name.clone();
    }
    // Re-parse the source purely to inspect its namespace declaration.
    if let Ok(source) = fs::read_to_string(file) {
        if let Ok(pre) = Preprocessor::run(&source, &[]) {
            let mut sm = SourceMap::new();
            let fid = sm.add(file.display().to_string(), pre.text.clone());
            let mut lexer = Lexer::new(&pre.text, fid);
            let (tokens, _) = lexer.tokenize();
            let (ast, _) = parse_source_file(tokens, fid, &sm);
            if let Some(namespace) = ast.namespaces.last() {
                if let Some(segment) = namespace.path.last() {
                    return segment.name.clone();
                }
            }
        }
    }
    file.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Compiles `file` into a LIR program, reusing the `run` pipeline.
///
/// Returns the program and the number of injected standard-library types that
/// occupy its leading `types` entries.
fn compile_file(file: &Path) -> Result<(lumina_lir::Program, usize), i32> {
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
    let analyzed = lumina_sema::analyze(&ast, &mut sm, Some(lumina_stdlib::inject_builtins));
    diags.extend(analyzed.diags.iter().cloned());
    if has_errors(&diags) {
        print_diags(&diags, &sm);
        return Err(1);
    }
    // Warnings such as `LUM0705` are reported without blocking the build.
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
    let stdlib_count = analyzed.stdlib.as_ref().map_or(0, |info| info.type_count);
    Ok((program, stdlib_count))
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
    let runtime_name = if cfg!(windows) { "luminart.dll" } else { "libluminart.so" };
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

/// Locates a toolchain file next to `lumina.exe` (or in a sibling profile dir).
fn toolchain_file(name: &str) -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let mut candidates = vec![exe_dir.clone()];
    if let Some(parent) = exe_dir.parent() {
        candidates.push(parent.join("release"));
        candidates.push(parent.join("debug"));
    }
    candidates
        .into_iter()
        .map(|dir| dir.join(name))
        .find(|path| path.exists())
}

/// Writes a single self-contained executable.
///
/// The static bootstrap already links the runtime; this fills its resources and
/// appends the serialized program, so the result needs no companion files.
fn write_single_file(
    output: Option<&Path>,
    assembly_name: &str,
    manifest: &lumina_codegen::ExecutableManifest,
    program: &lumina_lir::Program,
) -> i32 {
    let template_name = if cfg!(windows) {
        "luminabase-static.exe"
    } else {
        "luminabase-static"
    };
    let Some(template) = toolchain_file(template_name) else {
        eprintln!("error: single-file template `{template_name}` not found");
        eprintln!(
            "hint: cargo build -p lumina-bootstrap --features static-runtime --bin luminabase-static"
        );
        return 1;
    };
    let mut exe = match fs::read(&template) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot read '{}': {}", template.display(), error);
            return 1;
        }
    };
    match lumina_codegen::build_resource_section(manifest) {
        Ok(resource) => {
            if let Err(error) = lumina_codegen::fill_resource_section(&mut exe, &resource) {
                eprintln!("error: cannot fill resource section: {error}");
                return 1;
            }
        }
        Err(error) => {
            eprintln!("error: cannot build resource section: {error}");
            return 1;
        }
    }
    let blob = match lumina_codegen::program_blob(program) {
        Ok(blob) => blob,
        Err(error) => {
            eprintln!("error: cannot serialize program: {error}");
            return 1;
        }
    };
    lumina_codegen::append_blob(&mut exe, &blob);

    let output_dir = output.map_or_else(|| PathBuf::from("target"), Path::to_path_buf);
    if let Err(error) = fs::create_dir_all(&output_dir) {
        eprintln!("error: cannot create output directory: {error}");
        return 1;
    }
    let exe_path = output_dir.join(format!("{assembly_name}.exe"));
    if let Err(error) = fs::write(&exe_path, &exe) {
        eprintln!("error: cannot write '{}': {}", exe_path.display(), error);
        return 1;
    }
    println!("built: {} (single file)", exe_path.display());
    0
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
///
/// With `single_file` the runtime is linked into the executable and the program
/// is appended to it, so no companion DLLs are produced.
pub fn build_file(file: &Path, output: Option<&Path>, single_file: bool) -> i32 {
    let (program, stdlib_count) = match compile_file(file) {
        Ok(compiled) => compiled,
        Err(code) => return code,
    };
    let toml_path = find_project_toml(file);
    let manifest = match lumina_codegen::parse_manifest(&toml_path) {
        Ok(manifest) => manifest,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    let assembly_config = match lumina_codegen::parse_assembly_config(&toml_path) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    let assembly_name = compute_assembly_name(file, &assembly_config);
    let asm = lumina_codegen::AssemblyInfo {
        name: assembly_name.clone(),
        version: assembly_config.version,
    };

    if single_file {
        return write_single_file(output, &assembly_name, &manifest, &program);
    }

    // app.dll: managed assembly with ECMA-335 metadata and .lumina section.
    // Standard-library types are referenced through `Lumina.Runtime` when the
    // runtime DLL ships its metadata image.
    let (template, runtime) = toolchain_paths();
    let runtime_metadata = fs::read(&runtime)
        .ok()
        .and_then(|bytes| lumina_codegen::pe_section(&bytes, ".meta"));
    let binding = runtime_metadata
        .as_deref()
        .map(|metadata| lumina_codegen::RuntimeBinding {
            stdlib_count,
            metadata,
        });
    let app_dll = match lumina_codegen::PeImageBuilder::build(&program, &asm, binding.as_ref()) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot build app dll: {error}");
            return 1;
        }
    };

    // app.exe: bootstrap template with resources filled (no appended blob).
    let template_bytes = match fs::read(&template) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot read bootstrap template '{:?}': {}", template, error);
            return 1;
        }
    };
    let mut exe_bytes = match lumina_codegen::extract_base_exe(&template_bytes) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot extract base executable: {error}");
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

    let output_dir = output.map_or_else(|| PathBuf::from("target"), Path::to_path_buf);
    if let Err(error) = fs::create_dir_all(&output_dir) {
        eprintln!("error: cannot create output directory: {error}");
        return 1;
    }
    let exe_path = output_dir.join(format!("{assembly_name}.exe"));
    let dll_path = output_dir.join(format!("{assembly_name}.dll"));
    if let Err(error) = fs::write(&exe_path, &exe_bytes) {
        eprintln!("error: cannot write '{}': {}", exe_path.display(), error);
        return 1;
    }
    if let Err(error) = fs::write(&dll_path, &app_dll) {
        eprintln!("error: cannot write '{}': {}", dll_path.display(), error);
        return 1;
    }
    let runtime_path = output_dir.join(if cfg!(windows) { "luminart.dll" } else { "libluminart.so" });
    if runtime.exists() {
        if let Err(error) = fs::copy(&runtime, &runtime_path) {
            eprintln!("error: cannot copy runtime DLL: {error}");
            return 1;
        }
    } else {
        let fallback = PathBuf::from("target/debug/luminart.dll");
        if fallback.exists() {
            let _ = fs::copy(&fallback, &runtime_path);
        }
    }
    println!("built: {}", exe_path.display());
    println!("built: {}", dll_path.display());
    println!("runtime: {}", runtime_path.display());
    0
}
