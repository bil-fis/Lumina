//! End-to-end tests for the .NET CLR PoC.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn lumina() -> Command {
    Command::new(env!("CARGO_BIN_EXE_lumina"))
}

fn repo_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join(name)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lumina_clr_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn dotnet_runtime_available() -> bool {
    Command::new("dotnet")
        .args(["--list-runtimes"])
        .output()
        .is_ok_and(|output| output.status.success())
}

#[test]
fn test_clr_runtime_config_generated() {
    let out = temp_dir("config");
    let build = lumina()
        .arg("build")
        .arg(repo_path("tests/clr_hello"))
        .arg("--output")
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(
        build.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(out.join("runtime_config.json").exists());
    assert!(out.join("LuminaClrBridge.dll").exists());
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn test_clr_console_writeline() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    let out = temp_dir("writeline");
    let build = lumina()
        .arg("build")
        .arg(repo_path("tests/clr_hello"))
        .arg("--output")
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(
        build.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(out.join("ClrHello.exe")).output().unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    let _ = fs::remove_dir_all(&out);
    assert_eq!(
        run.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(stdout.trim(), "Hello from .NET");
}

#[test]
fn test_clr_hello_runs() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    let build = lumina()
        .arg("build")
        .arg(repo_path("tests/clr_hello"))
        .output()
        .unwrap();
    assert_eq!(
        build.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let run = Command::new(repo_path("tests/clr_hello/target/ClrHello.exe"))
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout).trim(),
        "Hello from .NET"
    );
}
