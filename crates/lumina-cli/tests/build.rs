use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use object::{Object, ObjectSection};

static BUILD_LOCK: Mutex<()> = Mutex::new(());

fn repo_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(name)
}

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
}

/// Ensures `tests/hello/out/HelloApp.{exe,dll}` are freshly built.
fn ensure_built() -> PathBuf {
    let output = repo_path("tests/hello/out");
    let _ = std::fs::remove_dir_all(&output);
    let result = lumina()
        .arg("build")
        .arg(repo_path("tests/hello/hello.lu"))
        .arg("--output")
        .arg(&output)
        .output()
        .expect("run lumina build");
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    output
}

/// Builds the static bootstrap used by `--single-file`.
fn ensure_static_bootstrap() {
    static BUILD: std::sync::Once = std::sync::Once::new();
    BUILD.call_once(|| {
        let status = Command::new("cargo")
            .args([
                "build",
                "-p",
                "lumina-bootstrap",
                "--features",
                "static-runtime",
                "--bin",
                "luminabase-static",
            ])
            .current_dir(repo_path(""))
            .status()
            .expect("spawn cargo build should succeed");
        assert!(status.success(), "static bootstrap build failed");
    });
}

/// Builds `hello.lu` as a single file into `tests/hello/single`.
fn ensure_single_built() -> PathBuf {
    let output = repo_path("tests/hello/single");
    let _ = std::fs::remove_dir_all(&output);
    let result = lumina()
        .arg("build")
        .arg(repo_path("tests/hello/hello.lu"))
        .arg("--single-file")
        .arg("--output")
        .arg(&output)
        .output()
        .expect("run lumina build --single-file");
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    output
}

#[test]
fn test_build_single_file_one_exe() {
    let _guard = BUILD_LOCK.lock().unwrap();
    ensure_static_bootstrap();
    let output = ensure_single_built();
    let entries: Vec<String> = std::fs::read_dir(&output)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["HelloApp.exe".to_owned()]);
}

#[test]
fn test_build_single_file_sections() {
    let _guard = BUILD_LOCK.lock().unwrap();
    ensure_static_bootstrap();
    let output = ensure_single_built();
    let bytes = std::fs::read(output.join("HelloApp.exe")).unwrap();
    let file = object::File::parse(&bytes[..]).expect("parse HelloApp.exe");
    // The runtime image and its host bindings ship in dedicated sections, so the
    // executable carries the same metadata as `luminart.dll` did.
    assert!(file.section_by_name(".meta").is_some(), ".meta missing");
    assert!(
        file.section_by_name(".hostmap").is_some(),
        ".hostmap missing"
    );
}

#[test]
fn test_build_single_file_runs_alone() {
    let _guard = BUILD_LOCK.lock().unwrap();
    ensure_static_bootstrap();
    let output = ensure_single_built();
    let isolated = repo_path("tests/hello/single-run");
    let _ = std::fs::remove_dir_all(&isolated);
    std::fs::create_dir_all(&isolated).unwrap();
    std::fs::copy(output.join("HelloApp.exe"), isolated.join("HelloApp.exe")).unwrap();
    let result = Command::new(isolated.join("HelloApp.exe"))
        .current_dir(&isolated)
        .output()
        .expect("run single-file executable");
    let _ = std::fs::remove_dir_all(&isolated);
    assert_eq!(result.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(stdout.contains("Hello"), "unexpected output: {stdout}");
}

#[test]
fn test_build_produces_exe_dll_runtime() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    assert!(output.join("HelloApp.exe").exists(), "HelloApp.exe missing");
    assert!(output.join("HelloApp.dll").exists(), "HelloApp.dll missing");
    assert!(output.join("luminart.dll").exists(), "luminart.dll missing");
}

#[test]
fn test_build_dll_has_lumina_section() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let bytes = std::fs::read(output.join("HelloApp.dll")).unwrap();
    let file = object::File::parse(&bytes[..]).expect("parse HelloApp.dll");
    let section = file
        .section_by_name(".lumina")
        .expect(".lumina section missing");
    let data = section.data().unwrap();
    assert_eq!(&data[..4], b"LUMI");
}

#[test]
fn test_build_dll_has_cli_header() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let bytes = std::fs::read(output.join("HelloApp.dll")).unwrap();
    let pe = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
    let optional = pe + 24;
    let cli = u32::from_le_bytes(
        bytes[optional + 112 + 14 * 8..optional + 112 + 14 * 8 + 4]
            .try_into()
            .unwrap(),
    );
    assert_ne!(cli, 0, "CLI header data directory must be non-zero");
}

#[test]
fn test_build_exe_has_no_lumi_magic() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let bytes = std::fs::read(output.join("HelloApp.exe")).unwrap();
    // The EXE no longer carries the blob; it lives in HelloApp.dll.
    assert!(
        !bytes.windows(4).any(|window| window == b"LUMI"),
        "EXE should not embed the LUMI blob"
    );
}

#[test]
#[cfg(target_os = "windows")]
fn test_build_exe_runs() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let result = Command::new(output.join("HelloApp.exe"))
        .output()
        .expect("launch HelloApp.exe");
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        String::from_utf8_lossy(&result.stdout).contains("Hello, Lumina!"),
        "stdout: {}",
        String::from_utf8_lossy(&result.stdout)
    );
}

#[test]
#[cfg(target_os = "windows")]
fn test_build_exe_without_dll() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let dll = output.join("HelloApp.dll");
    let backup = output.join("HelloApp.dll.bak");
    std::fs::rename(&dll, &backup).unwrap();
    let result = Command::new(output.join("HelloApp.exe"))
        .output()
        .expect("launch HelloApp.exe");
    std::fs::rename(&backup, &dll).unwrap();
    assert_eq!(
        result.status.code(),
        Some(5),
        "missing app.dll should exit 5"
    );
}

#[test]
#[cfg(target_os = "windows")]
fn test_runtime_found_via_lumina_root() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let app_dir = repo_path("tests/hello/no-runtime");
    let root_dir = repo_path("tests/hello/runtime-root");
    for dir in [&app_dir, &root_dir] {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::copy(output.join("HelloApp.exe"), app_dir.join("HelloApp.exe")).unwrap();
    std::fs::copy(output.join("HelloApp.dll"), app_dir.join("HelloApp.dll")).unwrap();
    std::fs::copy(output.join("luminart.dll"), root_dir.join("luminart.dll")).unwrap();

    let result = Command::new(app_dir.join("HelloApp.exe"))
        .env("LUMINA_ROOT", &root_dir)
        .output()
        .expect("launch HelloApp.exe");
    let _ = std::fs::remove_dir_all(&app_dir);
    let _ = std::fs::remove_dir_all(&root_dir);
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
#[cfg(target_os = "windows")]
fn test_runtime_missing_exits_seven() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let app_dir = repo_path("tests/hello/no-runtime-anywhere");
    let _ = std::fs::remove_dir_all(&app_dir);
    std::fs::create_dir_all(&app_dir).unwrap();
    std::fs::copy(output.join("HelloApp.exe"), app_dir.join("HelloApp.exe")).unwrap();
    std::fs::copy(output.join("HelloApp.dll"), app_dir.join("HelloApp.dll")).unwrap();
    let result = Command::new(app_dir.join("HelloApp.exe"))
        .env_remove("LUMINA_ROOT")
        .output()
        .expect("launch HelloApp.exe");
    let _ = std::fs::remove_dir_all(&app_dir);
    assert_eq!(
        result.status.code(),
        Some(7),
        "missing runtime should exit 7"
    );
}

#[test]
fn test_build_with_version_info() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let exe = std::fs::read(output.join("HelloApp.exe")).expect("read HelloApp.exe");
    for needle in ["VS_VERSION_INFO", "1.2.3.4", "My Company", "My App"] {
        let encoded: Vec<u8> = needle
            .encode_utf16()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        assert!(
            exe.windows(encoded.len()).any(|window| window == encoded),
            "missing version string: {needle}"
        );
    }
}

#[test]
fn test_build_dll_assembly_name() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let bytes = std::fs::read(output.join("HelloApp.dll")).unwrap();
    let reader =
        windows_metadata::reader::File::new(bytes).expect("reader should open HelloApp.dll");
    assert_eq!(reader.assembly_name(), Some("HelloApp"));
}

/// Builds the runtime DLL so `.meta` is present for the managed assembly.
fn ensure_runtime_dll() {
    static BUILD: std::sync::Once = std::sync::Once::new();
    BUILD.call_once(|| {
        let status = Command::new("cargo")
            .args(["build", "-p", "lumina-runtime-dll"])
            .current_dir(repo_path(""))
            .status()
            .expect("spawn cargo build should succeed");
        assert!(status.success(), "cargo build -p lumina-runtime-dll failed");
    });
}

/// Returns the metadata streams (without the CLI header) of a managed assembly.
fn managed_metadata(bytes: &[u8]) -> Vec<u8> {
    let file = object::File::parse(bytes).expect("parse managed PE");
    let text = file
        .section_by_name(".text")
        .expect(".text section missing")
        .data()
        .unwrap();
    assert_eq!(u32::from_le_bytes(text[0..4].try_into().unwrap()), 72);
    text[72..].to_vec()
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}

/// Reads the number of rows in a metadata table from the `#~` stream.
fn table_rows(metadata: &[u8], table: u32) -> usize {
    assert_eq!(&metadata[..4], b"BSJB");
    let version_len = u32::from_le_bytes(metadata[12..16].try_into().unwrap()) as usize;
    let stream_count_offset = 16 + version_len.div_ceil(4) * 4 + 2;
    let stream_count = u16::from_le_bytes(
        metadata[stream_count_offset..stream_count_offset + 2]
            .try_into()
            .unwrap(),
    ) as usize;
    let mut offset = stream_count_offset + 2;
    let mut tilde = None;
    for _ in 0..stream_count {
        let stream_offset =
            u32::from_le_bytes(metadata[offset..offset + 4].try_into().unwrap()) as usize;
        let name_end = metadata[offset + 8..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| offset + 8 + position)
            .unwrap();
        if std::str::from_utf8(&metadata[offset + 8..name_end]).unwrap() == "#~" {
            tilde = Some(stream_offset);
        }
        offset = name_end + 1;
        while !offset.is_multiple_of(4) {
            offset += 1;
        }
    }
    let tables = &metadata[tilde.expect("#~ stream missing")..];
    let valid = u64::from_le_bytes(tables[8..16].try_into().unwrap());
    assert_eq!(
        valid & (1 << table),
        1 << table,
        "table {table} not present"
    );
    let prior = (0..table).filter(|bit| valid & (1 << bit) != 0).count();
    let rows_offset = 24 + prior * 4;
    u32::from_le_bytes(tables[rows_offset..rows_offset + 4].try_into().unwrap()) as usize
}

#[test]
fn test_build_dll_typedef_only_user() {
    let _guard = BUILD_LOCK.lock().unwrap();
    ensure_runtime_dll();
    let output = ensure_built();
    let metadata = managed_metadata(&std::fs::read(output.join("HelloApp.dll")).unwrap());
    // `<Module>` plus `Program`, the only type declared by hello.lu.
    assert_eq!(table_rows(&metadata, 2), 2);
}

#[test]
fn test_build_dll_assemblyref_lumina_runtime() {
    let _guard = BUILD_LOCK.lock().unwrap();
    ensure_runtime_dll();
    let output = ensure_built();
    let metadata = managed_metadata(&std::fs::read(output.join("HelloApp.dll")).unwrap());
    // `mscorlib` (written by the metadata writer) plus `Lumina.Runtime`.
    assert_eq!(table_rows(&metadata, 0x23), 2);
    assert!(contains(&metadata, b"Lumina.Runtime\0"));
}

#[test]
fn test_build_dll_typeref_methodref_stdlib() {
    let _guard = BUILD_LOCK.lock().unwrap();
    ensure_runtime_dll();
    let output = ensure_built();
    let metadata = managed_metadata(&std::fs::read(output.join("HelloApp.dll")).unwrap());
    // `System.Object` (base TypeDef) and `System.Console` (WriteLine target).
    assert!(table_rows(&metadata, 1) >= 2, "TypeRef rows");
    // `Console.WriteLine` and `Console.WriteLine(int)`.
    assert!(table_rows(&metadata, 0x0A) >= 2, "MemberRef rows");
    assert!(contains(&metadata, b"WriteLine\0"));
}

#[test]
#[cfg(target_os = "windows")]
fn test_assembly_name_priority() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let root = repo_path("tests/name-test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("hello.lu");
    std::fs::write(&source, "namespace Lumina.Example.Me; class Program { public static fn Main() -> int { return 0; } }").unwrap();

    // 1. filename fallback (no namespace parsed via file? namespace present -> "Me")
    let result = lumina()
        .arg("build")
        .arg(&source)
        .arg("--output")
        .arg(root.join("o1"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(0));
    assert!(
        root.join("o1/Me.exe").exists(),
        "namespace last segment should win"
    );

    // 2. [package] name overrides namespace
    std::fs::write(root.join("lumina.toml"), "[package]\nname = \"PkgApp\"\n").unwrap();
    let result = lumina()
        .arg("build")
        .arg(&source)
        .arg("--output")
        .arg(root.join("o2"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(0));
    assert!(root.join("o2/PkgApp.exe").exists());

    // 3. [assembly] name wins over [package]
    std::fs::write(
        root.join("lumina.toml"),
        "[package]\nname = \"PkgApp\"\n[assembly]\nname = \"AsmApp\"\n",
    )
    .unwrap();
    let result = lumina()
        .arg("build")
        .arg(&source)
        .arg("--output")
        .arg(root.join("o3"))
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(0));
    assert!(root.join("o3/AsmApp.exe").exists());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_build_missing_main() {
    let path = repo_path("tests/no_main.lu");
    std::fs::write(&path, "class Empty {}").expect("write source");
    let result = lumina()
        .arg("build")
        .arg(&path)
        .output()
        .expect("run build");
    let _ = std::fs::remove_file(&path);
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("LUM0702"));
}

fn utf16_contains(haystack: &[u8], needle: &str) -> bool {
    let encoded: Vec<u8> = needle
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    haystack
        .windows(encoded.len())
        .any(|window| window == encoded)
}

#[test]
fn test_build_exe_has_explorer_version_info() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let bytes = std::fs::read(output.join("HelloApp.exe")).unwrap();
    // Windows Explorer's Details pane reads VS_VERSIONINFO from RT_VERSION.
    for text in [
        "VarFileInfo",
        "Translation",
        "StringFileInfo",
        "CompanyName",
        "My Company",
        "FileDescription",
        "Test application",
        "FileVersion",
        "InternalName",
        "OriginalFilename",
        "HelloApp.exe",
        "ProductName",
        "ProductVersion",
        "1.2.3.4",
    ] {
        assert!(
            utf16_contains(&bytes, text),
            "HelloApp.exe version resource missing {text}"
        );
    }
    // The native bootstrap must not carry a CLR header data directory;
    // otherwise Windows tries to load .NET Framework before launching it.
    let pe = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
    let cli = u32::from_le_bytes(
        bytes[pe + 24 + 112 + 14 * 8..pe + 24 + 112 + 14 * 8 + 4]
            .try_into()
            .unwrap(),
    );
    assert_eq!(cli, 0, "EXE must remain native (no CLR header)");
}

#[test]
fn test_build_single_file_has_default_version_info() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = std::env::temp_dir().join("lumina_default_version_info");
    let _ = std::fs::remove_dir_all(&output);
    let result = lumina()
        .arg("build")
        .arg(repo_path("example.lu"))
        .arg("--output")
        .arg(&output)
        .output()
        .expect("run lumina build example.lu");
    assert_eq!(
        result.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    let bytes = std::fs::read(output.join("Example.exe")).unwrap();
    for text in [
        "Lumina Project",
        "Example application",
        "Example.exe",
        "0.2.1.0",
        "Apache-2.0",
    ] {
        assert!(
            utf16_contains(&bytes, text),
            "Example.exe version resource missing default {text}"
        );
    }
    let _ = std::fs::remove_dir_all(&output);
}

#[test]
fn test_build_exe_and_dll_have_compiler_info() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    for name in ["HelloApp.exe", "HelloApp.dll"] {
        let bytes = std::fs::read(output.join(name)).unwrap();
        let file = object::File::parse(&bytes[..]).expect("parse built PE");
        assert!(
            file.section_by_name(".luminac").is_none(),
            "{name}: compiler metadata must live in .rsrc, not a separate section"
        );
        assert!(
            file.section_by_name(".rsrc").is_some(),
            "{name}: missing .rsrc resource section"
        );
        let start = bytes
            .windows(4)
            .position(|window| window == lumina_codegen::COMPILER_INFO_MAGIC)
            .unwrap_or_else(|| panic!("{name}: missing RT_LUMINAC payload"));
        let info =
            lumina_codegen::parse_compiler_info(&bytes[start..]).expect("parse RT_LUMINAC payload");
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert!(info.marker.contains("Lumina Compiler"));
        assert!(info.marker.contains("LuminaCompilerMetadata"));
        assert!(!info.locales.is_empty(), "{name}: no locales recorded");
    }
}
