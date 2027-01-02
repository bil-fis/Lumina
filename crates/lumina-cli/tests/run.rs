use std::fs;
use std::path::PathBuf;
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

fn temp_path(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("lumina_run_{name}_{}.lu", std::process::id()))
}

fn output_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn test_run_hello() {
    let output = lumina()
        .arg("run")
        .arg(repo_path("tests/hello/hello.lu"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let stdout = output_text(&output.stdout);
    assert!(stdout.contains("Hello, Lumina!"), "stdout: {stdout}");
    assert!(stdout.contains("42"), "stdout: {stdout}");
}

#[test]
fn test_hello_with_string_ops() {
    let path = temp_path("string_ops");
    fs::write(
        &path,
        "class P { static fn Main() -> int { var string s = \"hi\"; Console.WriteLine(s.ToUpper()); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "HI");
}

#[test]
fn test_run_string_ops_acceptance() {
    let path = temp_path("acceptance");
    fs::write(
        &path,
        "public class Program { public static fn Main() -> int { var string s = \"hello\"; Console.WriteLine(s.ToUpper()); Console.WriteLine(s.Length); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "HELLO\n5");
}

#[test]
fn test_run_list_program() {
    let path = temp_path("list");
    fs::write(
        &path,
        "import Lumina.Generic; public class Program { public static fn Main() -> int { var List<int> l = new List<int>(); l.Add(10); l.Add(20); l.Add(30); Console.WriteLine(l.Count); Console.WriteLine(l[1]); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "3\n20");
}

#[test]
fn test_run_map_program() {
    let path = temp_path("map");
    fs::write(
        &path,
        "import Lumina.Generic; public class Program { public static fn Main() -> int { var Map<string, int> m = new Map<string, int>(); m[\"a\"] = 1; m[\"b\"] = 2; Console.WriteLine(m[\"a\"]); Console.WriteLine(m.Count); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "1\n2");
}

#[test]
fn test_run_set_queue_stack() {
    let path = temp_path("sqs");
    fs::write(
        &path,
        "import Lumina.Generic; public class Program { public static fn Main() -> int { var Set<int> s = new Set<int>(); s.Add(1); s.Add(1); Console.WriteLine(s.Count); var Queue<int> q = new Queue<int>(); q.Enqueue(5); Console.WriteLine(q.Dequeue()); var Stack<int> st = new Stack<int>(); st.Push(7); Console.WriteLine(st.Pop()); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "1\n5\n7");
}

#[test]
fn test_run_datetime() {
    let path = temp_path("datetime");
    fs::write(
        &path,
        "import Time; class Program { static fn Main() -> int { var DateTime t = DateTime.Now; Console.WriteLine(t.ToString()); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert!(output_text(&output.stdout).trim().starts_with("<DateTime:"));
}

#[test]
fn test_run_text() {
    let path = temp_path("text");
    fs::write(
        &path,
        "import Text; class Program { static fn Main() -> int { Console.WriteLine(Text.Upper(\"hi\")); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "HI");
}

#[test]
fn test_run_io() {
    let path = temp_path("io");
    let file = std::env::temp_dir().join(format!("lumina_run_io_data_{}.txt", std::process::id()));
    let src = format!(
        "import IO; class Program {{ static fn Main() -> int {{ IO.File.WriteAllText(\"{}\", \"ok\"); Console.WriteLine(IO.File.ReadAllText(\"{}\")); return 0; }} }}",
        file.to_string_lossy().replace('\\', "/"),
        file.to_string_lossy().replace('\\', "/")
    );
    fs::write(&path, &src).unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    let _ = fs::remove_file(&file);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "ok");
}

#[test]
fn test_run_time_sleep() {
    let path = temp_path("sleep");
    fs::write(
        &path,
        "import Time; class Program { static fn Main() -> int { Time.Sleep(1); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_example_lu_stdlib_no_lum0501() {
    let output = lumina()
        .arg("check")
        .arg(repo_path("example.lu"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(
        !output_text(&output.stderr).contains("LUM0501"),
        "unexpected LUM0501: {}",
        output_text(&output.stderr)
    );
}

#[test]
fn test_example_lu_check_exit_0() {
    let output = lumina()
        .arg("check")
        .arg(repo_path("example.lu"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_environment_args_from_cli() {
    let path = temp_path("args_count");
    fs::write(
        &path,
        "class P { static fn Main() -> int { Console.WriteLine(Environment.Args.Length); return 0; } }",
    )
    .unwrap();
    let output = lumina()
        .arg("run")
        .arg(&path)
        .arg("a")
        .arg("b")
        .arg("c")
        .output()
        .unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "4");
}

#[test]
fn test_environment_args_contents() {
    let path = temp_path("args_contents");
    fs::write(
        &path,
        "class P { static fn Main() -> int { Console.WriteLine(Environment.Args[1]); return 0; } }",
    )
    .unwrap();
    let output = lumina()
        .arg("run")
        .arg(&path)
        .arg("first")
        .output()
        .unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "first");
}

#[test]
fn test_environment_exit() {
    let path = temp_path("exit");
    fs::write(
        &path,
        "class P { static fn Main() -> int { Environment.Exit(42); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(42));
}

#[test]
fn test_environment_current_dir() {
    let path = temp_path("curdir");
    fs::write(
        &path,
        "class P { static fn Main() -> int { var string d = Environment.CurrentDir; if (d.Length > 0) { return 0; } return 1; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_environment_platform() {
    let path = temp_path("platform");
    fs::write(
        &path,
        "class P { static fn Main() -> int { var bool w = Environment.IsWindows; var bool l = Environment.IsLinux; var bool m = Environment.IsMac; Console.WriteLine(Environment.PlatformName); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert!(!output_text(&output.stdout).trim().is_empty());
}

#[test]
fn test_run_io_test_tool() {
    let output = lumina()
        .arg("run")
        .arg(repo_path("tests/io_test.lu"))
        .output()
        .unwrap();
    let _ = fs::remove_file("test.txt");
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "line1\nline2\nline3\nTrue");
}

#[test]
fn test_run_wordcount_tool() {
    let output = lumina()
        .arg("run")
        .arg(repo_path("tests/word_count.lu"))
        .arg(repo_path("tests/sample.txt"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let stdout = output_text(&output.stdout);
    assert!(stdout.contains("lines:"), "stdout: {stdout}");
    assert!(stdout.contains("words:"), "stdout: {stdout}");
    assert!(stdout.contains("chars:"), "stdout: {stdout}");
}

#[test]
fn test_run_md2html_tool() {
    let output = lumina()
        .arg("run")
        .arg(repo_path("tests/md2html.lu"))
        .arg(repo_path("tests/sample.md"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let stdout = output_text(&output.stdout);
    assert!(stdout.contains("<h1>Hello</h1>"), "stdout: {stdout}");
    assert!(stdout.contains("<p>world</p>"), "stdout: {stdout}");
}

#[test]
fn test_example_lu_describe_value() {
    let path = temp_path("describe");
    let src = r#"
class Rect {}
class Program {
    static fn DescribeValue(v: Object) -> string {
        switch (v) {
            case null: return "null";
            case int n when n > 10: return "big int: " + n;
            case int n: return "small int: " + n;
            case string s: return "string: " + s;
            case Rect: return "rect";
            default: return "unknown";
        }
    }
    public static fn Main() -> int {
        Console.WriteLine(DescribeValue(5));
        Console.WriteLine(DescribeValue(20));
        Console.WriteLine(DescribeValue("hi"));
        Console.WriteLine(DescribeValue(new Rect()));
        Console.WriteLine(DescribeValue(null));
        return 0;
    }
}
"#;
    fs::write(&path, src).unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        output_text(&output.stdout).trim(),
        "small int: 5\nbig int: 20\nstring: hi\nrect\nnull"
    );
}

#[test]
fn test_example_lu_program_main_typeof() {
    let path = temp_path("typeof");
    fs::write(
        &path,
        "namespace Demo; class Rect {} class Program { public static fn Main() -> int { var Type t = typeof(Rect); Console.WriteLine(t.Name); return 0; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output_text(&output.stdout).trim(), "Rect");
}

#[test]
fn test_run_semantic_error() {
    let path = temp_path("semantic");
    fs::write(&path, "class C {} class C {}").unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0503"));
}

#[test]
fn test_cli_run_lumina_std_warning() {
    let path = temp_path("lumina_std");
    fs::write(
        &path,
        "@LuminaStd\nclass Foo {}\nclass P { static fn Main() -> int { return 0; } }",
    )
    .unwrap();

    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);

    let stderr = output_text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "stderr: {stderr}");
    assert!(stderr.contains("LUM0705"), "stderr: {stderr}");
}

#[test]
fn test_run_missing_main() {
    let path = temp_path("no_main");
    fs::write(&path, "class C { static fn F() -> int { return 0; } }").unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(1));
    assert!(output_text(&output.stderr).contains("LUM0702"));
}

#[test]
fn test_run_jit_unsupported() {
    let output = lumina()
        .arg("run")
        .arg(repo_path("tests/hello/hello.lu"))
        .arg("--tier")
        .arg("jit")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output_text(&output.stderr).contains("JIT"));
}

#[test]
fn test_check_example_lu_still_ok() {
    let output = lumina()
        .arg("check")
        .arg(repo_path("example.lu"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_check_example_lu_deny_warnings_passes() {
    let output = lumina()
        .arg("check")
        .arg(repo_path("example.lu"))
        .arg("--deny-warnings")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn test_cli_exception_trace_output() {
    let path = temp_path("trace");
    fs::write(
        &path,
        "public class P { public static fn Main() -> int { B(); return 0; } static fn B() -> int { throw \"boom\"; } }",
    )
    .unwrap();
    let output = lumina().arg("run").arg(&path).output().unwrap();
    let _ = fs::remove_file(&path);
    assert_eq!(output.status.code(), Some(1));
    let stderr = output_text(&output.stderr);
    assert!(stderr.contains("uncaught exception: boom"), "stderr: {stderr}");
    assert!(stderr.contains("  at P.B"), "stderr: {stderr}");
    assert!(stderr.contains("  at P.Main"), "stderr: {stderr}");
    // Innermost frame printed first.
    let b = stderr.find("  at P.B").unwrap();
    let main = stderr.find("  at P.Main").unwrap();
    assert!(b < main, "stderr: {stderr}");
}
