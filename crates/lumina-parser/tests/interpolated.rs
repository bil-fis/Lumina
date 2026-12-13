use lumina_ast::{Expr, InterpolatedPart, Stmt};
use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;

fn interpolated_expr(src: &str) -> (Expr, usize) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (file, diags) = parse_source_file(tokens, fid, &sm);
    assert!(diags.iter().all(|d| d.severity != Severity::Error));
    let class = match &file.items[0] {
        lumina_ast::Item::Class(value) => value,
        other => panic!("expected class, got {other:?}"),
    };
    let method = match &class.members[0] {
        lumina_ast::ClassMember::Method(value) => value,
        other => panic!("expected method, got {other:?}"),
    };
    match &method.body.as_ref().unwrap().stmts[0] {
        Stmt::Return(value) => (value.expr.clone().unwrap(), fid.0 as usize),
        other => panic!("expected return, got {other:?}"),
    }
}

fn parts(expr: &Expr) -> Vec<InterpolatedPart> {
    match expr {
        Expr::Interpolated(value) => value.parts.clone(),
        other => panic!("expected interpolated string, got {other:?}"),
    }
}

#[test]
fn test_interpolated_no_placeholder() {
    let (expr, _) = interpolated_expr("class C { fn F() -> string { return $\"hello\"; } }");
    let parts = parts(&expr);
    assert_eq!(parts.len(), 1);
    assert!(matches!(&parts[0], InterpolatedPart::Literal(text) if text == "hello"));
}

#[test]
fn test_interpolated_one_placeholder() {
    let (expr, _) = interpolated_expr("class C { fn F() -> string { return $\"x={y}\"; } }");
    let parts = parts(&expr);
    assert_eq!(parts.len(), 2);
    assert!(matches!(&parts[0], InterpolatedPart::Literal(text) if text == "x="));
    assert!(
        matches!(&parts[1], InterpolatedPart::Expr(path) if matches!(&**path, Expr::Path(p) if p.path.segments[0].name == "y"))
    );
}

#[test]
fn test_interpolated_two_placeholders() {
    let (expr, _) = interpolated_expr("class C { fn F() -> string { return $\"{a}+{b}\"; } }");
    let parts = parts(&expr);
    assert_eq!(parts.len(), 3);
    assert!(matches!(&parts[0], InterpolatedPart::Expr(_)));
    assert!(matches!(&parts[1], InterpolatedPart::Literal(text) if text == "+"));
    assert!(matches!(&parts[2], InterpolatedPart::Expr(_)));
}

#[test]
fn test_interpolated_span_correct() {
    let source = "class C { fn F(zz: int) -> string { return $\"{zz}\"; } }";
    let (expr, _) = interpolated_expr(source);
    let parts = parts(&expr);
    let InterpolatedPart::Expr(inner) = &parts[0] else {
        panic!("expected expression part");
    };
    let expected = source.rfind("zz").unwrap();
    assert_eq!(inner.span().start, expected as u32);
    assert_eq!(inner.span().end, expected as u32 + 2);
}
