//! End-to-end tests for `.mproj` project mode.

use std::fs;
use std::path::{Path, PathBuf};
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
    let dir = std::env::temp_dir().join(format!("lumina_mproj_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn output_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn test_build_no_mproj() {
    let dir = temp_dir("none");
    let output = lumina().arg("build").current_dir(&dir).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        output_text(&output.stderr).contains("no .mproj found"),
        "stderr: {}",
        output_text(&output.stderr)
    );
}

#[test]
fn test_build_multiple_mproj() {
    let dir = temp_dir("multiple");
    fs::write(dir.join("A.mproj"), "<Project />").unwrap();
    fs::write(dir.join("B.mproj"), "<Project />").unwrap();
    let output = lumina().arg("build").current_dir(&dir).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(output.status.code(), Some(2));
    let stderr = output_text(&output.stderr);
    assert!(
        stderr.contains("multiple .mproj files found"),
        "stderr: {stderr}"
    );
    assert!(
        stderr.contains("A.mproj") && stderr.contains("B.mproj"),
        "stderr: {stderr}"
    );
}

#[test]
fn test_build_project_mode() {
    let out = temp_dir("project_out");
    let output = lumina()
        .arg("build")
        .arg(repo_path("tests/hello"))
        .arg("--output")
        .arg(&out)
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        output_text(&output.stdout),
        output_text(&output.stderr)
    );
    let exe = out.join("HelloApp.exe");
    assert!(exe.exists(), "expected HelloApp.exe in {}", out.display());
    let run = Command::new(&exe).output().unwrap();
    let _ = fs::remove_dir_all(&out);
    assert_eq!(run.status.code(), Some(0));
    assert!(output_text(&run.stdout).contains("Hello, Lumina!"));
}

#[test]
fn test_build_explicit_mproj() {
    let out = temp_dir("explicit_out");
    let output = lumina()
        .arg("build")
        .arg(repo_path("tests/hello/Hello.mproj"))
        .arg("--output")
        .arg(&out)
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&out);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        output_text(&output.stderr)
    );
}

#[test]
fn test_build_project_entry_main() {
    let dir = temp_dir("entry_main");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/main.lu"),
        r#"
namespace Demo;
public class Program {
    @EntryMain
    public static fn Run() -> int {
        Console.WriteLine("entry main");
        return 0;
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.join("Demo.mproj"),
        "<Project><PropertyGroup><Name>Demo</Name><Sources>src</Sources></PropertyGroup></Project>",
    )
    .unwrap();
    let output = lumina().arg("build").arg(&dir).output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        output_text(&output.stderr)
    );
    let exe = dir.join("target/Demo.exe");
    assert!(exe.exists(), "expected Demo.exe");
    let run = Command::new(&exe).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(output_text(&run.stdout).trim(), "entry main");
}

#[test]
fn test_build_project_multi_file() {
    let dir = temp_dir("multifile");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/main.lu"),
        r#"
namespace Demo;
public class Program {
    public static fn Main() -> int {
        Console.WriteLine(Helper.Greet());
        return 0;
    }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.join("src/helper.lu"),
        r#"
namespace Demo;
public class Helper {
    public static fn Greet() -> string { return "hello from helper"; }
}
"#,
    )
    .unwrap();
    fs::write(
        dir.join("Demo.mproj"),
        "<Project><PropertyGroup><Name>Demo</Name><Sources>src</Sources></PropertyGroup></Project>",
    )
    .unwrap();
    let output = lumina().arg("build").arg(&dir).output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        output_text(&output.stderr)
    );
    let exe = dir.join("target/Demo.exe");
    assert!(exe.exists(), "expected Demo.exe");
    let run = Command::new(&exe).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(run.status.code(), Some(0));
    assert_eq!(output_text(&run.stdout).trim(), "hello from helper");
}

#[test]
fn test_build_project_package_reference_error() {
    let dir = temp_dir("pkgref");
    fs::write(
        dir.join("src.lu"),
        "public class Program { public static fn Main() -> int { return 0; } }",
    )
    .unwrap();
    fs::write(
        dir.join("App.mproj"),
        r#"
<Project>
  <PropertyGroup><Name>App</Name><Sources>src.lu</Sources></PropertyGroup>
  <ItemGroup><PackageReference Include="SomePkg" Version="1.0.0" /></ItemGroup>
</Project>
"#,
    )
    .unwrap();
    let output = lumina().arg("build").arg(&dir).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        output_text(&output.stderr).contains("LUM0709"),
        "stderr: {}",
        output_text(&output.stderr)
    );
}

#[test]
fn test_build_single_file_still_works() {
    let output = lumina()
        .arg("build")
        .arg(repo_path("example.lu"))
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        output_text(&output.stderr)
    );
    assert!(Path::new("target/Example.exe").exists());
}

#[test]
fn test_build_dotnet_disabled_error() {
    let dir = temp_dir("dotnet_disabled");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("src/main.lu"),
        "public class Program { public static fn Main() -> int { DotNet.System.Console.WriteLine(\"Hi\"); return 0; } }",
    )
    .unwrap();
    fs::write(
        dir.join("App.mproj"),
        "<Project><PropertyGroup><Name>App</Name><Sources>src</Sources><EnableDotNet>false</EnableDotNet></PropertyGroup></Project>",
    )
    .unwrap();
    let output = lumina().arg("build").arg(&dir).output().unwrap();
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        output_text(&output.stderr).contains("LUM0710"),
        "stderr: {}",
        output_text(&output.stderr)
    );
}
