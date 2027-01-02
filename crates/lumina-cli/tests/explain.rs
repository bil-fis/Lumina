use std::process::Command;

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
}

#[test]
fn test_cli_explain_known_code() {
    let output = lumina()
        .arg("--explain")
        .arg("LUM0304")
        .output()
        .expect("run lumina --explain");
    assert_eq!(output.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("LUM0304"), "stdout: {stdout}");
    assert!(stdout.contains("Type mismatch"), "stdout: {stdout}");
}

#[test]
fn test_cli_explain_unknown_code() {
    let output = lumina()
        .arg("--explain")
        .arg("LUM9999")
        .output()
        .expect("run lumina --explain");
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unknown error code"), "stderr: {stderr}");
}
