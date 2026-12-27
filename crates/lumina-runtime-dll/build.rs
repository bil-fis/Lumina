// Build script for luminart.dll.
//
// Embeds Windows version resources and generates the `Lumina.Runtime` .NET
// metadata image that ships in the DLL's `.meta` section.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Parses `CARGO_PKG_VERSION` into a four-part assembly version.
fn assembly_version() -> [u16; 4] {
    let mut version = [0u16; 4];
    let raw = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    for (index, part) in raw.split('.').take(4).enumerate() {
        version[index] = part.parse().unwrap_or(0);
    }
    version
}

/// Builds the standard-library symbol table from the embedded declarations.
fn stdlib_table() -> lumina_sema::SymbolTable {
    let mut table = lumina_sema::SymbolTable::new();
    let mut sm = lumina_diag::SourceMap::new();
    let mut diags = Vec::new();
    lumina_stdlib::inject_builtins(&mut table, &mut sm, &mut diags);
    let errors: Vec<_> = diags
        .iter()
        .filter(|diag| diag.severity == lumina_diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "stdlib injection failed: {errors:?}");
    table
}

/// Generates the metadata image and the Rust source that embeds it.
fn write_runtime_metadata(out_dir: &Path) {
    let asm = lumina_codegen::AssemblyInfo {
        name: "Lumina.Runtime".to_owned(),
        version: assembly_version(),
    };
    let metadata = lumina_codegen::build_runtime_dll_metadata(&stdlib_table(), &asm)
        .expect("cannot build Lumina.Runtime metadata");

    let bin_path = out_dir.join("runtime_metadata.bin");
    fs::write(&bin_path, &metadata).expect("cannot write runtime metadata image");

    // The generated statics live in their own sections so the linker keeps the
    // images at fixed, addressable locations inside the DLL (and inside any
    // executable that links the runtime for `--single-file`).
    let mut source = format!(
        "#[used]\n#[link_section = \".meta\"]\npub static RUNTIME_METADATA: [u8; {}] = *include_bytes!({:?});\n",
        metadata.len(),
        bin_path.display().to_string()
    );
    if let Some(hostmap) = lumina_codegen::pe_section(&metadata, ".hostmap") {
        let hostmap_path = out_dir.join("runtime_hostmap.bin");
        fs::write(&hostmap_path, &hostmap).expect("cannot write hostmap payload");
        source.push_str(&format!(
            "#[used]\n#[link_section = \".hostmap\"]\npub static RUNTIME_HOSTMAP: [u8; {}] = *include_bytes!({:?});\n",
            hostmap.len(),
            hostmap_path.display().to_string()
        ));
    }
    fs::write(out_dir.join("runtime_metadata.rs"), source)
        .expect("cannot write runtime metadata section source");
}

fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../stdlib");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    write_runtime_metadata(&out_dir);

    #[cfg(windows)]
    windows_metadata();
}

#[cfg(windows)]
fn windows_metadata() {
    use winresource::WindowsResource;

    let mut res = WindowsResource::new();

    let pkg_version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let pkg_name = std::env::var("CARGO_PKG_NAME").unwrap(); // "lumina-runtime-dll"
    let authors = std::env::var("CARGO_PKG_AUTHORS").unwrap_or_default();
    let repo = std::env::var("CARGO_PKG_REPOSITORY").unwrap_or_default();

    // PE FileVersion requires four parts; Cargo versions usually have three.
    let file_version = {
        let dots = pkg_version.matches('.').count();
        match dots {
            0 | 1 => format!("{pkg_version}.0.0"),
            2 => format!("{pkg_version}.0"),
            _ => pkg_version.clone(),
        }
    };

    res.set("FileDescription", "Lumina Runtime");
    res.set("ProductName", "Lumina");
    res.set("ProductVersion", &pkg_version);
    res.set("FileVersion", &file_version);
    res.set("OriginalFilename", "luminart.dll"); // matches [lib] name
    res.set("InternalName", "luminart.dll");
    res.set("CompanyName", "CaraLiwa.");
    res.set("LegalCopyright", "Copyright © 2026 Caraliwa.");
    if !authors.is_empty() {
        res.set("Author", authors.split(',').next().unwrap().trim());
    }
    if !repo.is_empty() {
        res.set("Comments", &format!("{pkg_name} — {repo}"));
    }

    res.compile().expect("failed to compile Windows resources");
}
