//! Tests for safepoint annotation (JIT-3).

use lumina_diag::{Diagnostic, Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lir::{Op, SafepointKind};
use lumina_parser::parse_source_file;
use lumina_sema::analyze;

fn compile(src: &str) -> lumina_lir::Program {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, lex_diags) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    let mut diags: Vec<Diagnostic> = lex_diags;
    diags.extend(parse_diags);
    assert!(
        diags.iter().all(|d| d.severity != Severity::Error),
        "parse errors: {diags:#?}"
    );
    let analyzed = analyze(&ast, &mut sm, Some(lumina_stdlib::inject_builtins));
    let (program, lower_diags) = lumina_lowering::lower_program(
        &ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    let errors: Vec<_> = lower_diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "lowering errors: {errors:#?}");
    program
}

#[test]
fn test_safepoint_call() {
    let program = compile(
        "public class Program { @EntryMain public static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }",
    );
    let chunk = &program.chunks[program.entry.unwrap() as usize];
    let call_pc = chunk
        .ops
        .iter()
        .position(|op| {
            matches!(
                op,
                Op::Call(_) | Op::CallHost(_) | Op::CallExtern(_) | Op::CallClr(_)
            )
        })
        .expect("entry chunk with a call");
    assert!(
        chunk.safepoints.contains(&lumina_lir::Safepoint {
            pc: call_pc as u32,
            kind: SafepointKind::Call,
        }),
        "safepoints: {:?}",
        chunk.safepoints
    );
}

#[test]
fn test_safepoint_allocation_and_loop() {
    let program = compile(
        "public class Program { @EntryMain public static fn Main() -> int { var int total = 0; var int i = 0; while (i < 3) { total = total + i; i = i + 1; } return total; } }",
    );
    let chunk = &program.chunks[program.entry.unwrap() as usize];
    assert!(
        chunk
            .safepoints
            .iter()
            .any(|s| s.kind == SafepointKind::LoopBackEdge),
        "safepoints: {:?}",
        chunk.safepoints
    );
}

#[test]
fn test_stack_map_allocation() {
    let program = compile(
        "public class Point { public var x: int; } public class Program { @EntryMain public static fn Main() -> int { var Point p = new Point(); return 0; } }",
    );
    let chunk = &program.chunks[program.entry.unwrap() as usize];
    let alloc_pc = chunk
        .ops
        .iter()
        .position(|op| matches!(op, Op::NewObj(_)))
        .expect("entry chunk with NewObj");
    let index = chunk
        .safepoints
        .iter()
        .position(|s| s.pc == alloc_pc as u32 && s.kind == SafepointKind::Allocation)
        .expect("allocation safepoint");
    let stack_map = &chunk.stack_maps[index];
    assert_eq!(stack_map.pc, alloc_pc as u32);
    // One-to-one correspondence between safepoints and stack maps (JIT-4).
    assert_eq!(chunk.safepoints.len(), chunk.stack_maps.len());
}
