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
