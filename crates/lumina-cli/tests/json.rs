use std::path::PathBuf;
use std::process::Command;

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
}

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lumina_json_{name}_{}.lu", std::process::id()))
}

#[test]
fn test_cli_json_program() {
    let path = temp_path("program");
    std::fs::write(
        &path,
        r#"public class Program {
    public static fn Main() -> int {
        var Object data = Json.Parse("{\"name\":\"Alice\",\"age\":30}");
        Console.WriteLine(Json.GetString(data, "name"));
        Console.WriteLine(Json.GetInt(data, "age"));
        Console.WriteLine(Json.Serialize(data));
        return 0;
    }
}"#,
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = std::fs::remove_file(&path);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.contains("Alice"), "stdout: {stdout}");
    assert!(stdout.contains("30"), "stdout: {stdout}");
    assert!(stdout.contains("{\"name\":\"Alice\",\"age\":30}"), "stdout: {stdout}");
}
