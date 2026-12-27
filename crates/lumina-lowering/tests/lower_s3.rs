use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{verify, Program, VerifiedChunk};
use lumina_lowering::lower_program;
use lumina_parser::parse_source_file;
use lumina_runtime::{Interpreter, Value};
use lumina_sema::analyze;
use lumina_stdlib::{host_fns, inject_builtins};

fn compile(src: &str) -> (Program, Vec<Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).expect("preprocess should succeed");
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(
        parse_diags.iter().all(|d| d.severity != Severity::Error),
        "parse errors: {parse_diags:#?}"
    );
    let analyzed = analyze(&ast, &mut sm, Some(inject_builtins));
    let (program, lower_diags) = lower_program(
        &ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    let mut diags = parse_diags;
    diags.extend(analyzed.diags);
    diags.extend(lower_diags);
    (program, diags)
}

fn verify_program(program: &Program) -> Vec<VerifiedChunk> {
    verify(program).unwrap_or_else(|diags| panic!("verify failed: {diags:#?}"))
}

fn run(program: &Program, chunks: &[VerifiedChunk], name: &str) -> Value {
    let index = chunks
        .iter()
        .position(|chunk| chunk.name == name)
        .unwrap_or_else(|| panic!("missing chunk {name}"));
    let mut interp = Interpreter::new();
    interp.register_host_fns(host_fns());
    interp
        .execute_program(program, chunks, index as u32, vec![])
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn assert_no_errors(diags: &[Diagnostic]) {
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "diagnostics: {diags:#?}"
    );
}

#[test]
fn test_datetime_now_returns_value() {
    let src = "import Time; class P { static fn F() -> DateTime { return DateTime.Now; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert!(matches!(run(&program, &chunks, "P.F"), Value::DateTime(_)));
}

#[test]
fn test_datetime_tostring() {
    let src = "class P { static fn F() -> string { var DateTime t = DateTime.Now; return t.ToString(); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    let result = run(&program, &chunks, "P.F");
    assert!(result.as_string().unwrap().starts_with("<DateTime:"));
}

#[test]
fn test_datetime_sub() {
    let src = "class P { static fn F() -> TimeSpan { var DateTime a = DateTime.Now; var DateTime b = DateTime.Now; return a.Sub(b); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert!(matches!(run(&program, &chunks, "P.F"), Value::TimeSpan(_)));
}

#[test]
fn test_timespan_total_seconds() {
    let src = "class P { static fn F() -> double { var DateTime a = DateTime.Now; var DateTime b = DateTime.Now; var TimeSpan s = a.Sub(b); return s.TotalSeconds; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert!(matches!(run(&program, &chunks, "P.F"), Value::Double(_)));
}

#[test]
fn test_text_upper() {
    let src = "import Text; class P { static fn F() -> string { return Text.Upper(\"abc\"); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::String("ABC".into()));
}

#[test]
fn test_text_split() {
    let src = "import Text; class P { static fn F() -> int { var Array<Object> parts = Text.Split(\"a,b,c\", \",\"); return parts.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(3));
}

#[test]
fn test_text_join() {
    let src = "import Text; class P { static fn F() -> string { var Array<Object> parts = Text.Split(\"a-b\", \"-\"); return Text.Join(parts, \"+\"); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::String("a+b".into()));
}

#[test]
fn test_text_format() {
    let src = "import Text; class P { static fn F() -> string { var Array<Object> args = Text.Split(\"World\", \"|\"); return Text.Format(\"Hello, {0}!\", args); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(
        run(&program, &chunks, "P.F"),
        Value::String("Hello, World!".into())
    );
}

#[test]
fn test_text_is_empty_and_whitespace() {
    let src = "import Text; class P { static fn F() -> bool { return Text.IsWhitespace(\"  \"); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Bool(true));
}

#[test]
fn test_path_three_segments_static_method() {
    let src = "import IO; class P { static fn F() -> string { return IO.Path.GetExt(\"a.txt\"); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::String(".txt".into()));
}

#[test]
fn test_path_four_segments_console() {
    let src = "class P { static fn F() -> int { System.IO.Console.WriteLine(\"legacy\"); return 0; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(0));
}

#[test]
fn test_io_file_write_read() {
    let src = "import IO; class P { static fn F() -> string { var string path = IO.Path.Join(\".\", \"s3_io_tmp.txt\"); IO.File.WriteAllText(path, \"hello\"); return IO.File.ReadAllText(path); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::String("hello".into()));
    let _ = std::fs::remove_file("s3_io_tmp.txt");
}

#[test]
fn test_io_dir_current() {
    let src = "import IO; class P { static fn F() -> string { return IO.Dir.Current; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert!(matches!(run(&program, &chunks, "P.F"), Value::String(_)));
}

#[test]
fn test_text_split_lines_basic() {
    let src = "import Text; class P { static fn F() -> int { var Array<string> lines = Text.SplitLines(\"a\\nb\\nc\"); return lines.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(3));
}

#[test]
fn test_text_split_lines_trailing_newline() {
    let src = "import Text; class P { static fn F() -> int { var Array<string> lines = Text.SplitLines(\"a\\nb\\nc\\n\"); return lines.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(3));
}

#[test]
fn test_text_split_lines_empty_string() {
    let src = "import Text; class P { static fn F() -> int { var Array<string> lines = Text.SplitLines(\"\"); return lines.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(0));
}

#[test]
fn test_text_split_lines_crlf() {
    let src = "import Text; class P { static fn F() -> int { var Array<string> lines = Text.SplitLines(\"a\\r\\nb\\r\\nc\"); return lines.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(3));
}

#[test]
fn test_text_split_still_retains_trailing() {
    let src = "import Text; class P { static fn F() -> int { var Array<string> parts = Text.Split(\"a\\nb\\n\", \"\\n\"); return parts.Length; } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert_eq!(run(&program, &chunks, "P.F"), Value::Int(3));
}

#[test]
fn test_time_sleep_and_stopwatch() {
    let src = "import Time; class P { static fn F() -> TimeSpan { Time.Sleep(1); var Stopwatch sw = Stopwatch.StartNew(); sw.Reset(); return sw.Elapsed(); } }";
    let (program, diags) = compile(src);
    assert_no_errors(&diags);
    let chunks = verify_program(&program);
    assert!(matches!(run(&program, &chunks, "P.F"), Value::TimeSpan(_)));
}
