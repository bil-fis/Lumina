//! End-to-end tests for the .NET CLR PoC.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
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

    // 3s timeout: the MessageBox must stay open until killed.
    assert_ui_shown("tests/wpf_hello", "WpfHello.exe", "wpf_run");
}

#[test]
fn test_wpf_window() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    assert_ui_shown("tests/wpf_window", "WpfWindow.exe", "wpf_window");
}

/// Spawns `cmd` and kills it after `timeout`, returning `(exited, exit_code)`.
fn run_with_timeout(timeout: std::time::Duration, cmd: &mut Command) -> (bool, Option<i32>) {
    let mut child = cmd.spawn().expect("spawn failed");
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("try_wait failed") {
            return (true, status.code());
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            return (false, None);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Builds a UI sample and asserts that its dialog blocks for at least 3s.
fn assert_ui_shown(project: &str, exe_name: &str, output_dir: &str) {
    let out = temp_dir(output_dir);
    let build = lumina()
        .arg("build")
        .arg(repo_path(project))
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
    let mut cmd = Command::new(out.join(exe_name));
    cmd.stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    match run_with_timeout(std::time::Duration::from_secs(3), &mut cmd) {
        (false, _) => {}
        (true, Some(0)) => panic!("exited too fast, UI may not have shown"),
        (true, Some(code)) => panic!("failed with exit code {code}"),
        (true, None) => panic!("terminated by signal"),
    }
    let _ = fs::remove_dir_all(&out);
}

#[test]
fn test_wpf_message_box() {
    if !dotnet_runtime_available() {
        eprintln!("skipping CLR PoC test: .NET runtime not installed");
        return;
    }
    assert_ui_shown("tests/wpf_hello", "WpfHello.exe", "timeout_message_box");
}
