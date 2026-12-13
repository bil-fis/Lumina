// crates/lumina-cli/build.rs
fn main() {
    // Cargo.toml 里版本/作者变了要重新嵌入资源
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=assets/lumina.ico");

    #[cfg(windows)]
    windows_metadata();
}

#[cfg(windows)]
fn windows_metadata() {
    use winresource::WindowsResource;

    let mut res = WindowsResource::new();

    let pkg_version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let pkg_name    = std::env::var("CARGO_PKG_NAME").unwrap();      // "lumina-cli"
    let authors     = std::env::var("CARGO_PKG_AUTHORS").unwrap_or_default();
    let repo        = std::env::var("CARGO_PKG_REPOSITORY").unwrap_or_default();

    // PE 的 FileVersion 要求 4 段（a.b.c.d），Cargo 的 semver 通常只有 3 段
    let file_version = {
        let dots = pkg_version.matches('.').count();
        match dots {
            0 | 1 => format!("{pkg_version}.0.0"),
            2     => format!("{pkg_version}.0"),
            _     => pkg_version.clone(),
        }
    };

    res.set("FileDescription",   "Lumina Language CLI");
    res.set("ProductName",       "Lumina");
    res.set("ProductVersion",    &pkg_version);
    res.set("FileVersion",       &file_version);
    res.set("OriginalFilename",  "lumina.exe");   // 与 [[bin]] name 保持一致
    res.set("InternalName",      "lumina.exe");
    res.set("CompanyName",       "CaraLiwa.");
    res.set("LegalCopyright",    "Copyright © 2026 Caraliwa.");
    if !authors.is_empty() {
        // authors 是逗号分隔的，Windows 的 Author 通常只放一个，取第一个
        res.set("Author", authors.split(',').next().unwrap().trim());
    }
    if !repo.is_empty() {
        res.set("Comments", &format!("{pkg_name} — {repo}"));
    }

    // 可选：图标（放 crates/lumina-cli/assets/lumina.ico）
    // res.set_icon("assets/lumina.ico");

    // 可选：自定义 manifest（UAC、DPI 感知、长路径等）
    // res.set_manifest_file("lumina.manifest");

    res.compile().expect("failed to compile Windows resources");
}