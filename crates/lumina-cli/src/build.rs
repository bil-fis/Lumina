//! Native build command implementation (single-file and `.mproj` project mode).

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use lumina_ast::{ClassMember, Item, MethodName, SourceFile};
use lumina_diag::{render, Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;

use crate::mproj::{parse_mproj, OutputType, ProjectManifest};

/// Resolved metadata used to emit a native executable.
struct BuildSettings {
    assembly_name: String,
    assembly_version: [u16; 4],
    manifest: lumina_codegen::ExecutableManifest,
    dotnet_enabled: bool,
    target_framework: String,
    dotnet_references: Vec<String>,
}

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

/// Compiles `files` together into a LIR program.
///
/// Returns the program and the number of injected standard-library types that
/// occupy its leading `types` entries.
fn compile_sources(
    files: &[PathBuf],
    allow_dotnet: bool,
) -> Result<(lumina_lir::Program, usize), i32> {
    let mut sm = SourceMap::new();
    let mut asts: Vec<SourceFile> = Vec::new();
    let mut diags: Vec<Diagnostic> = Vec::new();
    for file in files {
        let src = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) => {
                eprintln!("error: cannot read '{}': {}", file.display(), error);
                return Err(1);
            }
        };
        let pre = match Preprocessor::run(&src, &[]) {
            Ok(value) => value,
            Err(pre_diags) => {
                print_diags(&pre_diags, &sm);
                return Err(1);
            }
        };
        let fid = sm.add(file.display().to_string(), pre.text.clone());
        let mut lexer = Lexer::new(&pre.text, fid);
        let (tokens, lex_diags) = lexer.tokenize();
        if !allow_dotnet {
            if let Some(token) = tokens
                .iter()
                .find(|token| token.kind == lumina_lexer::TokenKind::KwDotNet)
            {
                diags.push(Diagnostic {
                    code: "LUM0710",
                    severity: Severity::Error,
                    message: "CLR usage requires `<EnableDotNet>true</EnableDotNet>`".to_owned(),
                    message_key: None,
                    message_args: Default::default(),
                    span: token.span,
                    labels: vec![lumina_diag::Label {
                        span: token.span,
                        message: "CLR usage requires `<EnableDotNet>true</EnableDotNet>`"
                            .to_owned(),
                        message_key: None,
                        message_args: Default::default(),
                    }],
                    notes: Vec::new(),
                    suggestions: Vec::new(),
                });
            }
        }
        let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
        diags.extend(lex_diags);
        diags.extend(parse_diags);
        asts.push(ast);
    }
    if has_errors(&diags) {
        print_diags(&diags, &sm);
        return Err(1);
    }
    // `analyze_files` only type-checks bodies in its main file, so pick the
    // entry file (`@EntryMain`, else `Main`) before running semantic analysis.
    let main_index = (0..asts.len())
        .find(|&index| ast_has_entry(&asts[index], true))
        .or_else(|| (0..asts.len()).find(|&index| ast_has_entry(&asts[index], false)))
        .unwrap_or(0);
    asts.swap(0, main_index);
    let refs: Vec<&SourceFile> = asts.iter().collect();
    let analyzed = lumina_sema::analyze_files(
        refs[0],
        &refs[1..],
        &mut sm,
        Some(lumina_stdlib::inject_builtins),
    );
    diags.extend(analyzed.diags.iter().cloned());
    if has_errors(&diags) {
        print_diags(&diags, &sm);
        return Err(1);
    }
    // Warnings such as `LUM0705` are reported without blocking the build.
    print_warnings(&diags, &sm);
    let (program, lower_diags) = lumina_lowering::lower_program_files(
        &refs,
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

/// Whether `items` declare an entry method (`@EntryMain`, or `Main` when
/// `entry_main_only` is false).
fn items_have_entry(items: &[Item], entry_main_only: bool) -> bool {
    for item in items {
        match item {
            Item::Class(class) => {
                for member in &class.members {
                    if let ClassMember::Method(method) = member {
                        let entry_main = method.annotations.iter().any(|annotation| {
                            annotation
                                .name
                                .segments
                                .last()
                                .is_some_and(|segment| segment.name == "EntryMain")
                        });
                        if entry_main {
                            return true;
                        }
                        if !entry_main_only
                            && matches!(&method.name, MethodName::Named(ident) if ident.name == "Main")
                        {
                            return true;
                        }
                    }
                }
            }
            Item::Namespace(block) if items_have_entry(&block.items, entry_main_only) => {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn ast_has_entry(ast: &SourceFile, entry_main_only: bool) -> bool {
    items_have_entry(&ast.items, entry_main_only)
}

/// Collects `.lu` source files from project-relative file or directory entries.
fn collect_sources(project_dir: &Path, entries: &[String]) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut files = Vec::new();
    for entry in entries {
        let path = project_dir.join(entry);
        if path.is_file() {
            if path.extension().is_some_and(|ext| ext == "lu") && seen.insert(path.clone()) {
                files.push(path);
            }
        } else if path.is_dir() {
            collect_lu_dir(&path, &mut seen, &mut files);
        }
    }
    files.sort();
    files
}

fn collect_lu_dir(dir: &Path, seen: &mut BTreeSet<PathBuf>, out: &mut Vec<PathBuf>) {
    let Ok(read_dir) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read_dir
        .filter_map(|entry| entry.ok())
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_lu_dir(&path, seen, out);
        } else if path.extension().is_some_and(|ext| ext == "lu") && seen.insert(path.clone()) {
            out.push(path);
        }
    }
}

/// Locates the bootstrap template and runtime DLL near the compiler binary.
fn toolchain_paths() -> (PathBuf, PathBuf) {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    let candidates = [
        exe_dir.clone(),
        exe_dir
            .parent()
            .map_or(exe_dir.clone(), |parent| parent.join("release")),
        exe_dir
            .parent()
            .map_or(exe_dir.clone(), |parent| parent.join("debug")),
    ];
    let template_name = if cfg!(windows) {
        "luminabase.dll"
    } else {
        "libluminabase.so"
    };
    let runtime_name = if cfg!(windows) {
        "luminart.dll"
    } else {
        "libluminart.so"
    };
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
    let manifest = with_default_metadata(manifest.clone(), assembly_name, [0, 2, 1, 0]);
    match lumina_codegen::build_resource_section(&manifest) {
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
    // Inject before `append_blob` so the trailing LUMI payload stays intact.
    if let Err(error) = lumina_codegen::add_pe_section(
        &mut exe,
        lumina_codegen::COMPILER_INFO_SECTION,
        &compiler_info_bytes(),
    ) {
        eprintln!("error: cannot embed compiler info in single-file exe: {error}");
        return 1;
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

/// Project configuration discovered for a source file.
enum ProjectFile {
    Mproj(PathBuf),
    Toml(PathBuf),
}

/// Finds `.mproj` (preferred) or `lumina.toml` from `file`'s directory upward.
fn find_project_file(file: &Path) -> Option<ProjectFile> {
    let mut dir = file.parent().unwrap_or(Path::new(".")).to_path_buf();
    loop {
        let candidates: Vec<PathBuf> = fs::read_dir(&dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "mproj"))
            .collect();
        if let Some(path) = candidates.into_iter().next() {
            return Some(ProjectFile::Mproj(path));
        }
        let toml = dir.join("lumina.toml");
        if toml.exists() {
            return Some(ProjectFile::Toml(toml));
        }
        if !dir.pop() {
            break;
        }
    }
    let toml = PathBuf::from("lumina.toml");
    toml.exists().then_some(ProjectFile::Toml(toml))
}

/// Resolves build settings from a parsed `.mproj` manifest.
fn settings_from_mproj(
    manifest: &ProjectManifest,
    base: &Path,
    fallback_name: &str,
) -> Result<BuildSettings, crate::mproj::ManifestError> {
    let assembly_name = if manifest.assembly_name().is_empty() {
        fallback_name.to_owned()
    } else {
        manifest.assembly_name().to_owned()
    };
    let version_text = manifest
        .executable
        .version
        .as_deref()
        .unwrap_or(&manifest.package.version);
    let assembly_version = lumina_codegen::parse_version(version_text)
        .map_err(|error| crate::mproj::ManifestError::InvalidValue(error.to_string()))?;
    Ok(BuildSettings {
        assembly_name,
        assembly_version,
        manifest: manifest.to_executable_manifest(base)?,
        dotnet_enabled: manifest.dotnet.enabled,
        target_framework: manifest.dotnet.version.clone(),
        dotnet_references: manifest.dotnet.references.clone(),
    })
}

/// Finds the single `.mproj` file in `dir`.
fn find_mproj_in_dir(dir: &Path) -> Result<Option<PathBuf>, String> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|error| error.to_string())?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "mproj"))
        .collect();
    found.sort();
    match found.len() {
        0 => Ok(None),
        1 => Ok(Some(found.remove(0))),
        _ => {
            let list = found
                .iter()
                .map(|path| format!("  - {}", path.display()))
                .collect::<Vec<_>>()
                .join("\n");
            Err(format!(
                "multiple .mproj files found in {}: [{list}]",
                dir.display()
            ))
        }
    }
}

/// Dispatches `lumina build [path]`.
pub fn build_dispatch(files: &[PathBuf], output: Option<&Path>, single_file: bool) -> i32 {
    let project = match files.len() {
        0 => match find_mproj_in_dir(Path::new(".")) {
            Ok(Some(path)) => Some(path),
            Ok(None) => {
                eprintln!("error: no .mproj found in current directory");
                return 2;
            }
            Err(message) => {
                eprintln!("error: {message}");
                return 2;
            }
        },
        1 => {
            let path = &files[0];
            if path.is_dir() {
                match find_mproj_in_dir(path) {
                    Ok(Some(mproj)) => Some(mproj),
                    Ok(None) => {
                        eprintln!("error: no .mproj found in {}", path.display());
                        return 2;
                    }
                    Err(message) => {
                        eprintln!("error: {message}");
                        return 2;
                    }
                }
            } else if path.extension().is_some_and(|ext| ext == "mproj") {
                Some(path.clone())
            } else {
                return build_file(path, output, single_file);
            }
        }
        _ => {
            eprintln!("error: build accepts at most one path");
            return 2;
        }
    };
    build_project(
        project.as_deref().expect("project path"),
        output,
        single_file,
    )
}

/// Builds an `.mproj` project, returning an exit code.
fn build_project(mproj_path: &Path, output: Option<&Path>, single_file: bool) -> i32 {
    let manifest = match parse_mproj(mproj_path) {
        Ok(manifest) => manifest,
        Err(error) => {
            eprintln!("{error}");
            return 1;
        }
    };
    if manifest.project.output_type == OutputType::Library {
        eprintln!("error: Library output type is not supported yet");
        return 1;
    }
    let project_dir = mproj_path.parent().unwrap_or(Path::new("."));
    let sources = collect_sources(project_dir, &manifest.project.sources);
    if sources.is_empty() {
        eprintln!(
            "error: no .lu sources found for project {}",
            mproj_path.display()
        );
        return 1;
    }
    let (program, stdlib_count) = match compile_sources(&sources, manifest.dotnet.enabled) {
        Ok(compiled) => compiled,
        Err(code) => return code,
    };
    let fallback_name = sources[0]
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let settings = match settings_from_mproj(&manifest, project_dir, &fallback_name) {
        Ok(settings) => settings,
        Err(error) => {
            eprintln!("error: {error}");
            return 1;
        }
    };
    let output_dir = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| project_dir.join("target"));
    emit_build(
        &program,
        stdlib_count,
        settings,
        Some(&output_dir),
        single_file || manifest.build.single_file,
    )
}

/// Builds a native executable for a single `file`, returning an exit code.
///
/// With `single_file` the runtime is linked into the executable and the program
/// is appended to it, so no companion DLLs are produced.
pub fn build_file(file: &Path, output: Option<&Path>, single_file: bool) -> i32 {
    let (program, stdlib_count) = match compile_sources(&[file.to_path_buf()], false) {
        Ok(compiled) => compiled,
        Err(code) => return code,
    };
    let settings = match find_project_file(file) {
        Some(ProjectFile::Mproj(path)) => {
            let manifest = match parse_mproj(&path) {
                Ok(manifest) => manifest,
                Err(error) => {
                    eprintln!("error: {error}");
                    return 1;
                }
            };
            let base = path.parent().unwrap_or(Path::new("."));
            match settings_from_mproj(&manifest, base, "") {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!("error: {error}");
                    return 1;
                }
            }
        }
        Some(ProjectFile::Toml(toml_path)) => {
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
            let name = compute_assembly_name(file, &assembly_config);
            BuildSettings {
                assembly_name: name,
                assembly_version: assembly_config.version,
                manifest,
                dotnet_enabled: false,
                target_framework: "net8.0".to_owned(),
                dotnet_references: Vec::new(),
            }
        }
        None => {
            let name = compute_assembly_name(file, &Default::default());
            BuildSettings {
                assembly_name: name,
                assembly_version: [0, 0, 0, 0],
                manifest: lumina_codegen::ExecutableManifest::default(),
                dotnet_enabled: false,
                target_framework: "net8.0".to_owned(),
                dotnet_references: Vec::new(),
            }
        }
    };
    emit_build(&program, stdlib_count, settings, output, single_file)
}

/// Emits the managed assembly, bootstrap executable and runtime DLL.
fn emit_build(
    program: &lumina_lir::Program,
    stdlib_count: usize,
    settings: BuildSettings,
    output: Option<&Path>,
    single_file: bool,
) -> i32 {
    let BuildSettings {
        assembly_name,
        assembly_version,
        manifest,
        dotnet_enabled,
        target_framework,
        dotnet_references,
    } = settings;
    let needs_clr = dotnet_enabled || !program.clr_methods.is_empty();
    if needs_clr {
        let config_dir = output.map_or_else(|| PathBuf::from("target"), Path::to_path_buf);
        if let Err(error) = fs::create_dir_all(&config_dir) {
            eprintln!("error: cannot create output directory: {error}");
            return 1;
        }
        let version = target_framework
            .split('-')
            .next()
            .unwrap_or("net8.0")
            .strip_prefix("net")
            .unwrap_or("8.0");
        // `<DotNetReference>` pulls in desktop framework assemblies (CLR-9);
        // those live in `Microsoft.WindowsDesktop.App`, not the base runtime.
        let uses_desktop = !dotnet_references.is_empty();
        let framework = if uses_desktop {
            "Microsoft.WindowsDesktop.App"
        } else {
            "Microsoft.NETCore.App"
        };
        let references = dotnet_references
            .iter()
            .map(|name| format!("    \"{name}\""))
            .collect::<Vec<_>>()
            .join(",\n");
        let references_section = if uses_desktop {
            format!(",\n  \"luminart\": {{\n    \"dotnetReferences\": [\n{references}\n    ]\n  }}")
        } else {
            String::new()
        };
        let config = format!(
            "{{\n  \"runtimeOptions\": {{\n    \"tfm\": \"{target_framework}\",\n    \"rollForward\": \"Major\",\n    \"framework\": {{ \"name\": \"{framework}\", \"version\": \"{version}.0\" }}\n  }}{references_section}\n}}\n"
        );
        if let Err(error) = fs::write(config_dir.join("runtime_config.json"), config) {
            eprintln!("error: cannot write runtime_config.json: {error}");
            return 1;
        }
        if let Err(error) = build_clr_bridge(&config_dir) {
            eprintln!("error: cannot build CLR bridge: {error}");
            return 1;
        }
    }
    let asm = lumina_codegen::AssemblyInfo {
        name: assembly_name.clone(),
        version: assembly_version,
    };

    if single_file {
        return write_single_file(output, &assembly_name, &manifest, program);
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
    let mut app_dll = match lumina_codegen::PeImageBuilder::build(program, &asm, binding.as_ref()) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("error: cannot build app dll: {error}");
            return 1;
        }
    };
    let compiler_info = compiler_info_bytes();
    if let Err(error) = lumina_codegen::add_pe_section(
        &mut app_dll,
        lumina_codegen::COMPILER_INFO_SECTION,
        &compiler_info,
    ) {
        eprintln!("error: cannot embed compiler info in app dll: {error}");
        return 1;
    }

    // app.exe: bootstrap template with resources filled (no appended blob).
    let template_bytes = match fs::read(&template) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!(
                "error: cannot read bootstrap template '{:?}': {}",
                template, error
            );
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
    if let Err(error) = lumina_codegen::add_pe_section(
        &mut exe_bytes,
        lumina_codegen::COMPILER_INFO_SECTION,
        &compiler_info,
    ) {
        eprintln!("error: cannot embed compiler info in app exe: {error}");
        return 1;
    }

    let manifest = with_default_metadata(manifest, &assembly_name, assembly_version);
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
    let runtime_path = output_dir.join(if cfg!(windows) {
        "luminart.dll"
    } else {
        "libluminart.so"
    });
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

/// Builds the `UnmanagedCallersOnly` CLR bridge assembly into `output_dir`.
fn build_clr_bridge(output_dir: &Path) -> Result<(), String> {
    let output_dir = if output_dir.is_absolute() {
        output_dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| error.to_string())?
            .join(output_dir)
    };
    let bridge_dir = output_dir.join("clr_bridge");
    fs::create_dir_all(&bridge_dir).map_err(|error| error.to_string())?;
    fs::write(
        bridge_dir.join("LuminaClrBridge.cs"),
        include_str!("../../lumina-runtime/src/clr/bridge/LuminaClrBridge.cs"),
    )
    .map_err(|error| error.to_string())?;
    fs::write(
        bridge_dir.join("LuminaClrBridge.csproj"),
        include_str!("../../lumina-runtime/src/clr/bridge/LuminaClrBridge.csproj"),
    )
    .map_err(|error| error.to_string())?;
    let status = Command::new("dotnet")
        .args(["build", "-c", "Release", "--nologo", "-v", "q", "-o"])
        .arg(output_dir)
        .current_dir(&bridge_dir)
        .status()
        .map_err(|error| format!("dotnet is required to build the CLR bridge: {error}"))?;
    if !status.success() {
        return Err("dotnet build failed".to_owned());
    }
    Ok(())
}

/// Fills in sensible defaults so every built executable carries Explorer
/// Details metadata, even without `lumina.toml` or a `.mproj` project.
fn with_default_metadata(
    mut manifest: lumina_codegen::ExecutableManifest,
    assembly_name: &str,
    assembly_version: [u16; 4],
) -> lumina_codegen::ExecutableManifest {
    if manifest.version == [0; 4] {
        manifest.version = if assembly_version == [0; 4] {
            [0, 2, 1, 0]
        } else {
            assembly_version
        };
    }
    if manifest.company.is_empty() {
        manifest.company = "Lumina Project".to_owned();
    }
    if manifest.product.is_empty() {
        manifest.product = assembly_name.to_owned();
    }
    if manifest.description.is_empty() {
        manifest.description = format!("{assembly_name} application");
    }
    if manifest.copyright.is_empty() {
        manifest.copyright = "Apache-2.0".to_owned();
    }
    if manifest.internal_name.is_empty() {
        manifest.internal_name = assembly_name.to_owned();
    }
    if manifest.original_filename.is_empty() {
        manifest.original_filename = format!("{assembly_name}.exe");
    }
    manifest
}

/// Returns `(short_commit, dirty)` for the compiler's own git checkout.
fn compiler_git_info() -> (String, bool) {
    let commit = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    let dirty = std::process::Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .map(|output| !output.stdout.is_empty())
        .unwrap_or(false);
    (commit, dirty)
}

/// Builds the `.luminac` section payload describing this compiler.
fn compiler_info_bytes() -> Vec<u8> {
    let (commit, dirty) = compiler_git_info();
    let host = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let timestamp = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or(0)
        });
    let source_files: Vec<String> = std::env::args()
        .filter(|arg| arg.ends_with(".lu") || arg.ends_with(".mproj"))
        .collect();
    let info = lumina_codegen::CompilerInfo {
        version: env!("CARGO_PKG_VERSION"),
        commit: &commit,
        dirty,
        host: &host,
        timestamp,
        tier: 2, // auto (build has no execution tier)
        lir_format_version: lumina_lir::CURRENT_FORMAT_VERSION as u8,
        locales: env!("LUMINA_I18N_LOCALES"),
        source_files: &source_files,
    };
    lumina_codegen::build_compiler_info_section(&info).unwrap_or_default()
}
