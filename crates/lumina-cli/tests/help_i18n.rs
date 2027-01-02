//! Tests for `--lang` and localized help text.

use std::process::Command;

fn lumina() -> Command {
    Command::new(env!("CARGO_BIN_EXE_lumina"))
}

#[test]
fn test_cli_help_zh_cn() {
    let run = lumina().args(["--lang=zh-CN", "--help"]).output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("Lumina 编译器"), "{stdout}");
    assert!(stdout.contains("子命令："), "{stdout}");
    assert!(stdout.contains("类型检查"), "{stdout}");
}

#[test]
fn test_cli_help_en() {
    let run = lumina().arg("--help").output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("Lumina compiler"), "{stdout}");
    assert!(stdout.contains("USAGE:"), "{stdout}");
    assert!(stdout.contains("Type-check source files"), "{stdout}");
}

#[test]
fn test_cli_lang_separate_arg() {
    let run = lumina()
        .args(["--lang", "zh-CN", "--help"])
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&run.stdout).contains("用法："));
}

fn repo_path(relative: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(relative)
}

#[test]
fn test_cli_compile_failed_zh_cn() {
    let run = lumina()
        .args([
            "--lang",
            "zh-CN",
            "check",
            repo_path("tests/compile_fail/lum0201_invalid_number.lu")
                .to_str()
                .unwrap(),
        ])
        .output()
        .unwrap();
    assert_ne!(run.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("错误[LUM0201]: 无效的数字字面量"),
        "{stderr}"
    );
    assert!(stderr.contains("错误[LUM0202]: 无效的数字后缀"), "{stderr}");
    assert!(stderr.contains("= 提示:"), "{stderr}");
    assert!(stderr.contains("错误: 编译失败，共 2 个错误"), "{stderr}");
}

#[test]
fn test_cli_compile_failed_en() {
    let run = lumina()
        .args([
            "check",
            repo_path("tests/compile_fail/lum0201_invalid_number.lu")
                .to_str()
                .unwrap(),
        ])
        .output()
        .unwrap();
    assert_ne!(run.status.code(), Some(0));
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        stderr.contains("error[LUM0201]: Invalid number literal"),
        "{stderr}"
    );
    assert!(stderr.contains("= hint:"), "{stderr}");
    assert!(
        stderr.contains("error: could not compile due to 2 error(s)"),
        "{stderr}"
    );
}

#[test]
fn test_explain_zh_cn() {
    let run = lumina()
        .args(["--lang", "zh-CN", "--explain", "LUM0201"])
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("无效的数字字面量"), "{stdout}");
    assert!(stdout.contains("数字分隔符"), "{stdout}");
}

#[test]
fn test_explain_en() {
    let run = lumina().args(["--explain", "LUM0201"]).output().unwrap();
    assert_eq!(run.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("Invalid number literal"), "{stdout}");
}
