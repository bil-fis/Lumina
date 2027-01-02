//! End-to-end tests for GC collection of cyclic and short-lived allocations.

use std::fs;
use std::process::Command;

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
}

fn run_source(name: &str, source: &str) -> std::process::Output {
    let path = std::env::temp_dir().join(format!("lumina_gc_{name}_{}.lu", std::process::id()));
    fs::write(&path, source).unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    output
}

#[test]
fn test_cli_gc_cycle_program() {
    let output = run_source(
        "cycle",
        r#"
class Node {
    public var next: Node?;
}
public class Program {
    public static fn Main() -> int {
        var Node a = new Node();
        var Node b = new Node();
        a.next = b;
        b.next = a;
        return 0;
    }
}
"#,
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn test_cli_gc_many_allocations() {
    let output = run_source(
        "many",
        r#"
class C {
    public var x: int;
}
public class Program {
    public static fn Main() -> int {
        var int i = 0;
        while (i < 100000) {
            var C c = new C();
            i = i + 1;
        }
        return 0;
    }
}
"#,
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}
