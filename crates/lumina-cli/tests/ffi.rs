//! End-to-end tests for `@import` / `extern fn` invocations.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
}

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lumina_ffi_{name}_{}.lu", std::process::id()))
}

fn output_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn run_source(name: &str, source: &str) -> String {
    let path = temp_path(name);
    fs::write(&path, source).unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        output_text(&output.stdout),
        output_text(&output.stderr)
    );
    output_text(&output.stdout)
}

#[cfg(windows)]
const GET_PID_SRC: &str = r#"
public class Program {
    @import("kernel32.dll")
    extern fn GetCurrentProcessId() -> int;

    @import("mylib.dll")
    @marshal(encoding: "utf16")
    extern fn MyFunc(s: string) -> int;

    public static fn Main() -> int {
        var int pid = GetCurrentProcessId();
        Console.WriteLine(pid);
        return 0;
    }
}
"#;

#[cfg(target_os = "linux")]
const GET_PID_SRC: &str = r#"
public class Program {
    @import("libc.so.6")
    extern fn getpid() -> int;

    public static fn Main() -> int {
        var int pid = getpid();
        Console.WriteLine(pid);
        return 0;
    }
}
"#;

#[test]
fn test_cli_ffi_getpid() {
    let stdout = run_source("getpid", GET_PID_SRC);
    let pid: i32 = stdout
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("expected process id, got: {stdout}"));
    assert!(pid > 0, "unexpected pid: {pid}");
}

#[test]
fn test_cli_ffi_build() {
    // `cargo test -p lumina-cli` does not rebuild the runtime cdylib, while
    // `lumina build` copies `luminart.dll` from `target/debug`.
    static BUILD: std::sync::Once = std::sync::Once::new();
    BUILD.call_once(|| {
        let status = Command::new("cargo")
            .args(["build", "-p", "lumina-runtime-dll"])
            .status()
            .expect("spawn cargo build should succeed");
        assert!(status.success(), "cargo build -p lumina-runtime-dll failed");
    });
    let path = temp_path("build_getpid");
    fs::write(&path, GET_PID_SRC).unwrap();
    let out_dir = std::env::temp_dir().join(format!("lumina_ffi_build_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    let build = lumina()
        .arg("build")
        .arg(&path)
        .arg("--output")
        .arg(&out_dir)
        .output()
        .unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(
        build.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        output_text(&build.stdout),
        output_text(&build.stderr)
    );

    let exe = fs::read_dir(&out_dir)
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .find(|path| {
            #[cfg(windows)]
            {
                path.extension().is_some_and(|ext| ext == "exe")
            }
            #[cfg(not(windows))]
            {
                path.extension().is_none()
                    && !path
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("lib")
            }
        })
        .expect("built executable");
    let output = Command::new(&exe).output().unwrap();
    let _ = fs::remove_dir_all(&out_dir);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        output_text(&output.stdout),
        output_text(&output.stderr)
    );
    let pid: i32 = output_text(&output.stdout)
        .trim()
        .parse()
        .expect("built program should print a process id");
    assert!(pid > 0);
}

#[cfg(windows)]
#[test]
fn test_cli_ffi_intptr() {
    let stdout = run_source(
        "intptr",
        r#"
public class Program {
    @import("kernel32.dll")
    extern fn GetCurrentProcess() -> IntPtr;
    @import("kernel32.dll")
    extern fn GetProcessId(handle: IntPtr) -> int;
    public static fn Main() -> int {
        var IntPtr handle = GetCurrentProcess();
        Console.WriteLine(GetProcessId(handle));
        return 0;
    }
}
"#,
    );
    let pid: i32 = stdout
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("expected process id, got: {stdout}"));
    assert!(pid > 0);
}

#[test]
fn test_cli_ffi_missing_import_diagnostic() {
    let path = temp_path("missing_import");
    fs::write(
        &path,
        "public class Program { extern fn Foo() -> int; public static fn Main() -> int { return Foo(); } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(1));
    let stderr = output_text(&output.stderr);
    assert!(stderr.contains("LUM0706"), "stderr: {stderr}");
}
