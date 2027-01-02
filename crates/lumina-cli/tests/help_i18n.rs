//! Tests for `--lang` and localized help text.

use std::process::Command;

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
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

#[test]
fn test_locale_cfg_and_env_priority() {
    let dir = std::env::temp_dir().join(format!("lumina_cfg_locale_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("lumina.exe");
    std::fs::copy(env!("CARGO_BIN_EXE_lumina"), &exe).unwrap();
    std::fs::write(dir.join("lumina.cfg"), "# config\nlocale = zh-CN-kawaii\n").unwrap();

    // lumina.cfg overrides the OS locale.
    let run = Command::new(&exe)
        .env_remove("LUMINA_CLI_LOCALE")
        .env_remove("LUMINA_LANG")
        .arg("--help")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&run.stdout).contains("Lumina 编译器喵~"));

    // LUMINA_CLI_LOCALE overrides lumina.cfg.
    let run = Command::new(&exe)
        .env("LUMINA_CLI_LOCALE", "en")
        .env_remove("LUMINA_LANG")
        .arg("--help")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&run.stdout).contains("Lumina compiler"));

    // --lang overrides both.
    let run = Command::new(&exe)
        .env("LUMINA_CLI_LOCALE", "en")
        .args(["--lang", "zh-CN", "--help"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(stdout.contains("Lumina 编译器") && !stdout.contains("喵~"), "{stdout}");

    let _ = std::fs::remove_dir_all(&dir);
}
