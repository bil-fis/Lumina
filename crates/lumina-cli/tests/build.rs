use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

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

/// Ensures `target/build-tests/hello.exe` is freshly built with the current pipeline.
fn ensure_built() -> PathBuf {
    let output = repo_path("target/build-tests");
    let _ = std::fs::remove_dir_all(&output);
    let result = lumina()
        .arg("build")
        .arg(repo_path("tests/hello/hello.lu"))
        .arg("--output")
        .arg(&output)
        .output()
        .expect("run lumina build");
    assert_eq!(result.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&result.stderr));
    output
}

#[test]
fn test_build_produces_exe_and_runtime() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    assert!(output.join("hello.exe").exists(), "hello.exe missing");
    assert!(output.join("lumina.dll").exists(), "lumina.dll missing");
}

#[test]
fn test_build_exe_characteristics() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let bytes = std::fs::read(output.join("hello.exe")).expect("read hello.exe");
    let pe = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
    let characteristics = u16::from_le_bytes(bytes[pe + 22..pe + 24].try_into().unwrap());
    assert_eq!(characteristics & 0x2000, 0, "IMAGE_FILE_DLL must be cleared");
    assert_ne!(characteristics & 0x0002, 0, "EXECUTABLE_IMAGE must be set");
}

#[test]
fn test_build_dll_runtime_not_emitted() {
    // The new architecture embeds .lumina in the EXE; no app.dll is produced.
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    assert!(!output.join("hello.dll").exists(), "app.dll should not be emitted");
}

#[test]
fn test_build_missing_main() {
    let path = repo_path("target/no_main.lu");
    std::fs::write(&path, "class Empty {}").expect("write source");
    let result = lumina().arg("build").arg(&path).output().expect("run build");
    let _ = std::fs::remove_file(&path);
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("LUM0702"));
}

#[test]
fn test_build_exe_has_lumi_magic() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let bytes = std::fs::read(output.join("hello.exe")).expect("read hello.exe");
    // Blob is appended as [LUMI][u64 len][blob]; find the last valid header.
    let mut found = None;
    if bytes.len() >= 12 {
        for index in (0..=bytes.len() - 12).rev() {
            if &bytes[index..index + 4] == b"LUMI" {
                let len = u64::from_le_bytes(
                    bytes[index + 4..index + 12].try_into().unwrap(),
                ) as usize;
                if index + 12 + len == bytes.len() {
                    found = Some(len);
                    break;
                }
            }
        }
    }
    assert!(found.unwrap_or(0) > 0, "no trailing LUMI blob header found");
}

#[test]
#[cfg(target_os = "windows")]
fn test_build_with_version_info() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let root = repo_path("target/version-test");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let source = root.join("app.lu");
    std::fs::write(&source, "class Program { public static fn Main() -> int { Console.WriteLine(\"v\"); return 0; } }").unwrap();
    std::fs::write(
        root.join("lumina.toml"),
        "[executable]\nversion = \"1.2.3.4\"\ncompany = \"My Company\"\nproduct = \"My App\"\ndescription = \"My application\"\n",
    )
    .unwrap();
    let result = lumina()
        .arg("build")
        .arg(&source)
        .arg("--output")
        .arg(root.join("out"))
        .output()
        .expect("run build");
    assert_eq!(result.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&result.stderr));
    let exe = std::fs::read(root.join("out/app.exe")).expect("read app.exe");
    for needle in ["VS_VERSION_INFO", "1.2.3.4", "My Company", "My App"] {
        let encoded: Vec<u8> = needle.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert!(
            exe.windows(encoded.len()).any(|w| w == encoded),
            "missing version string: {needle}"
        );
    }
}

#[test]
#[cfg(target_os = "windows")]
fn test_build_exe_runs() {
    let _guard = BUILD_LOCK.lock().unwrap();
    let output = ensure_built();
    let result = Command::new(output.join("hello.exe"))
        .output()
        .expect("launch hello.exe");
    assert_eq!(result.status.code(), Some(0), "stderr: {}", String::from_utf8_lossy(&result.stderr));
    assert!(
        String::from_utf8_lossy(&result.stdout).contains("Hello, Lumina!"),
        "stdout: {}",
        String::from_utf8_lossy(&result.stdout)
    );
}
