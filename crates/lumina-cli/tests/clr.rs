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

#[test]
fn test_clr_write_line_int() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    let dir = temp_dir("write_int");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("App.mproj"),
        "<Project><PropertyGroup><Name>ClrInt</Name><Sources>src</Sources><EnableDotNet>true</EnableDotNet></PropertyGroup></Project>",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.lu"),
        "public class Program { @EntryMain public static fn Main() -> int { DotNet.System.Console.WriteLine(42); return 0; } }",
    )
    .unwrap();
    let out = dir.join("out");
    let build = lumina()
        .arg("build")
        .arg(&dir)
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
    let run = Command::new(out.join("ClrInt.exe")).output().unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(
        run.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(stdout.trim(), "42");
}

#[test]
fn test_clr_read_line() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    let dir = temp_dir("read_line");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("App.mproj"),
        "<Project><PropertyGroup><Name>ClrEcho</Name><Sources>src</Sources><EnableDotNet>true</EnableDotNet></PropertyGroup></Project>",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.lu"),
        "public class Program { @EntryMain public static fn Main() -> int { var string s = DotNet.System.Console.ReadLine(); Console.WriteLine(s); return 0; } }",
    )
    .unwrap();
    let out = dir.join("out");
    let build = lumina()
        .arg("build")
        .arg(&dir)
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
    let mut child = Command::new(out.join("ClrEcho.exe"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write as _;
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"hello clr\n")
        .unwrap();
    let run = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(
        run.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(stdout.trim(), "hello clr");
}

#[test]
fn test_clr_invoke_reflection() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    let dir = temp_dir("invoke");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("App.mproj"),
        "<Project><PropertyGroup><Name>ClrMath</Name><Sources>src</Sources><EnableDotNet>true</EnableDotNet></PropertyGroup></Project>",
    )
    .unwrap();
    fs::write(
        dir.join("src/main.lu"),
        "public class Program { @EntryMain public static fn Main() -> int { var double d = DotNet.System.Math.Sqrt(16.0); Console.WriteLine(d); return 0; } }",
    )
    .unwrap();
    let out = dir.join("out");
    let build = lumina()
        .arg("build")
        .arg(&dir)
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
    let run = Command::new(out.join("ClrMath.exe")).output().unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(
        run.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(stdout.trim(), "4");
}

#[test]
fn test_clr_dotnet_reference() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    let build = lumina()
        .arg("build")
        .arg(repo_path("tests/wpf_hello"))
        .arg("--output")
        .arg(temp_dir("wpf_config"))
        .output()
        .unwrap();
    assert_eq!(
        build.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&build.stderr)
    );
    let _ = fs::remove_dir_all(temp_dir("wpf_config"));

    // Smoke run: `MessageBox.Show` blocks until the dialog is dismissed, so
    // the child is killed when still alive after a short grace period.
    let out = temp_dir("wpf_run");
    let build = lumina()
        .arg("build")
        .arg(repo_path("tests/wpf_hello"))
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
    let mut child = Command::new(out.join("WpfHello.exe"))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let mut dismissed = false;
    while std::time::Instant::now() < deadline {
        match child.try_wait().unwrap() {
            Some(status) => {
                dismissed = status.code() == Some(0);
                break;
            }
            None => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&out);
    assert!(
        dismissed,
        "WpfHello should display the MessageBox and exit cleanly"
    );
}

#[test]
fn test_wpf_window() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    let out = temp_dir("wpf_window");
    let build = lumina()
        .arg("build")
        .arg(repo_path("tests/wpf_window"))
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
    // Instantiation, three property writes and `ShowDialog` must all succeed;
    // the dialog may be dismissed immediately, so exit code 0 is the signal.
    let run = Command::new(out.join("WpfWindow.exe")).output().unwrap();
    let _ = fs::remove_dir_all(&out);
    assert_eq!(
        run.status.code(),
        Some(0),
        "stdout: {}, stderr: {}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert!(!String::from_utf8_lossy(&run.stderr).contains("runtime error"));
}
