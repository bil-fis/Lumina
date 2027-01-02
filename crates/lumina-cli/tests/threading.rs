//! End-to-end tests for `System.Threading.Thread` and `System.GC`.

use std::fs;
use std::process::Command;

fn lumina() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_lumina"));
    cmd.env("LUMINA_CLI_LOCALE", "en");
    cmd
}

fn run_source(name: &str, source: &str) -> String {
    let path = std::env::temp_dir().join(format!("lumina_thread_{name}_{}.lu", std::process::id()));
    fs::write(&path, source).unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn test_thread_start_join() {
    let stdout = run_source(
        "start_join",
        r#"
import System.Threading;
public class Program {
    public static fn Main() -> int {
        var Thread t = Thread.Start(() => { });
        t.Join();
        return 0;
    }
}
"#,
    );
    assert_eq!(stdout.trim(), "");
}

#[test]
fn test_thread_sleep() {
    let stdout = run_source(
        "sleep",
        r#"
import System.Threading;
public class Program {
    public static fn Main() -> int {
        Thread.Sleep(1);
        Console.WriteLine("awake");
        return 0;
    }
}
"#,
    );
    assert_eq!(stdout.trim(), "awake");
}

#[test]
fn test_thread_current_id() {
    let stdout = run_source(
        "current_id",
        r#"
import System.Threading;
public class Program {
    public static fn Main() -> int {
        Console.WriteLine(Thread.CurrentId());
        return 0;
    }
}
"#,
    );
    let id: i32 = stdout
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("expected thread id, got: {stdout}"));
    assert!(id > 0);
}

#[test]
fn test_thread_two_threads() {
    let stdout = run_source(
        "two_threads",
        r#"
import System.Threading;
public class Program {
    public static fn Main() -> int {
        var Thread a = Thread.Start(() => { Thread.Sleep(1); });
        var Thread b = Thread.Start(() => { Thread.Sleep(1); });
        a.Join();
        b.Join();
        Console.WriteLine("done");
        return 0;
    }
}
"#,
    );
    assert_eq!(stdout.trim(), "done");
}

#[test]
fn test_thread_output() {
    let stdout = run_source(
        "output",
        r#"
import System.Threading;
public class Program {
    public static fn Main() -> int {
        var Thread t = Thread.Start(() => { Console.WriteLine("from thread"); });
        t.Join();
        return 0;
    }
}
"#,
    );
    assert!(stdout.contains("from thread"), "stdout: {stdout}");
}

#[test]
fn test_gc_collect_callable() {
    let stdout = run_source(
        "gc_collect",
        r#"
public class Program {
    public static fn Main() -> int {
        GC.Collect();
        Console.WriteLine("collected");
        return 0;
    }
}
"#,
    );
    assert_eq!(stdout.trim(), "collected");
}

#[test]
fn test_gc_collection_count() {
    let stdout = run_source(
        "gc_count",
        r#"
public class Program {
    public static fn Main() -> int {
        var int before = GC.CollectionCount();
        GC.Collect();
        var int after = GC.CollectionCount();
        Console.WriteLine(after - before);
        return 0;
    }
}
"#,
    );
    assert_eq!(stdout.trim(), "1");
}

#[test]
fn test_gc_cycle_with_collect() {
    let stdout = run_source(
        "gc_cycle_collect",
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
        var int before = GC.CollectionCount();
        GC.Collect();
        Console.WriteLine(GC.CollectionCount() - before);
        return 0;
    }
}
"#,
    );
    assert_eq!(stdout.trim(), "1");
}

#[test]
fn test_gc_collect_counts() {
    let stdout = run_source(
        "gc_counts",
        r#"
public class Program {
    public static fn Main() -> int {
        var int before = GC.CollectionCount();
        GC.Collect();
        GC.Collect();
        GC.Collect();
        Console.WriteLine(GC.CollectionCount() - before);
        return 0;
    }
}
"#,
    );
    assert_eq!(stdout.trim(), "3");
}
