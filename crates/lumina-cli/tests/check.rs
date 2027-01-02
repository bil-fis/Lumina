use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
}

fn example_lu_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("example.lu")
}

fn output_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn test_check_example_lu_ok() {
    let output = lumina()
        .arg("check")
        .arg(example_lu_path())
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert!(!output_text(&output.stderr).contains("error["));
}

#[test]
fn test_check_example_lu_dump_ast() {
    let output = lumina()
        .arg("check")
        .arg(example_lu_path())
        .arg("--dump-ast")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    let stdout = output_text(&output.stdout);
    assert!(stdout.contains("SourceFile"));
    assert!(stdout.contains("namespaces"));
}

#[test]
fn test_cli_check_lumina_std_warning() {
    let path =
        std::env::temp_dir().join(format!("lumina_lumina_std_check_{}.lu", std::process::id()));
    fs::write(
        &path,
        "@LuminaStd\nclass Foo {}\nclass P { static fn Main() -> int { return 0; } }",
    )
    .unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    let stderr = output_text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "stderr: {stderr}");
    assert!(stderr.contains("LUM0705"), "stderr: {stderr}");
    assert!(stderr.contains("1 warning(s) emitted"), "stderr: {stderr}");
}

#[test]
fn test_check_syntax_error() {
    let path = std::env::temp_dir().join(format!("lumina_bad_{}.lu", std::process::id()));
    fs::write(&path, "fn broken(").unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("error[LUM"));
}

#[test]
fn test_check_unknown_subcommand() {
    let output = lumina().arg("bogus").arg("a.lu").output().unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(output_text(&output.stderr).contains("unknown subcommand"));
}

#[test]
fn test_help() {
    let output = lumina().arg("--help").output().unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert!(output_text(&output.stdout).contains("USAGE"));
}

#[test]
fn test_version() {
    let output = lumina().arg("--version").output().unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert!(output_text(&output.stdout).contains("lumina "));
}

#[test]
fn test_check_with_sema_error() {
    let path = std::env::temp_dir().join(format!("lumina_sema_bad_{}.lu", std::process::id()));
    fs::write(&path, "class C {} class C {}").unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0503"));
}

#[test]
fn test_check_example_lu_exit_0() {
    let output = lumina()
        .arg("check")
        .arg(example_lu_path())
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_check_cycle_error() {
    let path = std::env::temp_dir().join(format!("lumina_cycle_{}.lu", std::process::id()));
    fs::write(&path, "class A extends B {} class B extends A {}").unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0510"));
}

#[test]
fn test_check_missing_impl() {
    let path = std::env::temp_dir().join(format!("lumina_missing_impl_{}.lu", std::process::id()));
    fs::write(&path, "class I: Interface { fn F(); } class C extends I {}").unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0520"));
}

#[test]
fn test_check_example_lu_still_ok() {
    let output = lumina()
        .arg("check")
        .arg(example_lu_path())
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_check_body_type_error() {
    let path = std::env::temp_dir().join(format!("lumina_body_{}.lu", std::process::id()));
    fs::write(&path, "class C { fn F() -> int { return \"s\"; } }").unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0307"));
}

#[test]
fn test_check_inaccessible() {
    let path = std::env::temp_dir().join(format!("lumina_inaccessible_{}.lu", std::process::id()));
    fs::write(
        &path,
        "class A { private fn F(); } class B { fn G(a: A) { a.F(); } }",
    )
    .unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0530"));
}

#[test]
fn test_check_ambiguous() {
    let path = std::env::temp_dir().join(format!("lumina_ambiguous_{}.lu", std::process::id()));
    fs::write(
        &path,
        "class C { fn F(a: long); fn F(a: double); fn G() { this.F(1); } }",
    )
    .unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0316"));
}

#[test]
fn test_check_missing_return() {
    let path =
        std::env::temp_dir().join(format!("lumina_missing_return_{}.lu", std::process::id()));
    fs::write(&path, "class C { fn F() -> int { } }").unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0321"));
}

#[test]
fn test_check_unreachable_warning() {
    let path = std::env::temp_dir().join(format!("lumina_unreachable_{}.lu", std::process::id()));
    fs::write(
        &path,
        "class C { fn F() -> int { return 1; var int x = 2; } }",
    )
    .unwrap();

    let output = lumina().arg("check").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(0));
    assert!(output_text(&output.stderr).contains("LUM0320"));
}

#[test]
fn test_check_unreachable_deny_warnings() {
    let path =
        std::env::temp_dir().join(format!("lumina_unreachable_deny_{}.lu", std::process::id()));
    fs::write(
        &path,
        "class C { fn F() -> int { return 1; var int x = 2; } }",
    )
    .unwrap();

    let output = lumina()
        .arg("check")
        .arg(&path)
        .arg("--deny-warnings")
        .output()
        .unwrap();
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0320"));
}

#[test]
fn test_check_dump_doc() {
    let output = lumina()
        .arg("check")
        .arg(example_lu_path())
        .arg("--dump-doc")
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    let stdout = output_text(&output.stdout);
    assert!(stdout.contains("Type: Lumina.Example.Me.IShape"));
    assert!(stdout.contains("summary: 形状契约"));
}
