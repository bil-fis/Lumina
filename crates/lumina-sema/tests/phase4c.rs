use lumina_ast::{ClassMember, Expr, InterpolatedPart, Item, Stmt};
use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::{analyze, AnalysisResult, SemTy};

fn analyze_source(src: &str) -> (AnalysisResult, Expr) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, diags) = parse_source_file(tokens, fid, &sm);
    assert!(diags.iter().all(|d| d.severity != Severity::Error));
    let Item::Class(class) = &ast.items[0] else {
        panic!("expected class");
    };
    let ClassMember::Method(method) = &class.members[0] else {
        panic!("expected method");
    };
    let Stmt::Return(ret) = &method.body.as_ref().unwrap().stmts[0] else {
        panic!("expected return");
    };
    (analyze(&ast, &mut sm, None), ret.expr.clone().unwrap())
}

#[test]
fn test_expr_types_recorded() {
    let (result, expr) = analyze_source("class C { fn F() -> int { return 1 + 2; } }");
    assert_eq!(result.expr_types[&expr.span()], SemTy::Int);
    let Expr::Binary(binary) = &expr else {
        panic!("expected binary");
    };
    assert_eq!(result.expr_types[&binary.lhs.span()], SemTy::Int);
    assert_eq!(result.expr_types[&binary.rhs.span()], SemTy::Int);
}

#[test]
fn test_expr_types_interpolated() {
    let (result, expr) =
        analyze_source("class C { fn F(x: int) -> string { return $\"v={x}\"; } }");
    assert_eq!(result.expr_types[&expr.span()], SemTy::String);
    let Expr::Interpolated(value) = &expr else {
        panic!("expected interpolated string");
    };
    let InterpolatedPart::Expr(inner) = &value.parts[1] else {
        panic!("expected expression part");
    };
    assert_eq!(result.expr_types[&inner.span()], SemTy::Int);
}
