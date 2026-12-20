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
    Command::new(env!("CARGO_BIN_EXE_lumina"))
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
    let cli = u32::from_le_bytes(bytes[optional + 112 + 14 * 8..optional + 112 + 14 * 8 + 4].try_into().unwrap());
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
    assert_eq!(result.status.code(), Some(5), "missing app.dll should exit 5");
}

#[test]
fn test_build_with_version_info() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let exe = std::fs::read(output.join("HelloApp.exe")).expect("read HelloApp.exe");
    for needle in ["VS_VERSION_INFO", "1.2.3.4", "My Company", "My App"] {
        let encoded: Vec<u8> = needle.encode_utf16().flat_map(|unit| unit.to_le_bytes()).collect();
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
    let reader = windows_metadata::reader::File::new(bytes).expect("reader should open HelloApp.dll");
    assert_eq!(reader.assembly_name(), Some("HelloApp"));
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
    let result = lumina().arg("build").arg(&source).arg("--output").arg(root.join("o1")).output().unwrap();
    assert_eq!(result.status.code(), Some(0));
    assert!(root.join("o1/Me.exe").exists(), "namespace last segment should win");

    // 2. [package] name overrides namespace
    std::fs::write(root.join("lumina.toml"), "[package]\nname = \"PkgApp\"\n").unwrap();
    let result = lumina().arg("build").arg(&source).arg("--output").arg(root.join("o2")).output().unwrap();
    assert_eq!(result.status.code(), Some(0));
    assert!(root.join("o2/PkgApp.exe").exists());

    // 3. [assembly] name wins over [package]
    std::fs::write(root.join("lumina.toml"), "[package]\nname = \"PkgApp\"\n[assembly]\nname = \"AsmApp\"\n").unwrap();
    let result = lumina().arg("build").arg(&source).arg("--output").arg(root.join("o3")).output().unwrap();
    assert_eq!(result.status.code(), Some(0));
    assert!(root.join("o3/AsmApp.exe").exists());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_build_missing_main() {
    let path = repo_path("tests/no_main.lu");
    std::fs::write(&path, "class Empty {}").expect("write source");
    let result = lumina().arg("build").arg(&path).output().expect("run build");
    let _ = std::fs::remove_file(&path);
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("LUM0702"));
}
