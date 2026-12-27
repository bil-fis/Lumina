use lumina_ast::*;
use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::{parse_source_file, Parser};

fn parse(source: &str) -> (SourceFile, Vec<lumina_diag::Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", source);
    let pre = Preprocessor::run(source, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    parse_source_file(tokens, fid, &sm)
}

fn parse_with_defines(
    source: &str,
    defines: &[&str],
) -> (SourceFile, Vec<lumina_diag::Diagnostic>) {
    let mut sm = SourceMap::new();
    let fid = sm.add("test.lu", source);
    let pre = Preprocessor::run(source, defines).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    parse_source_file(tokens, fid, &sm)
}

fn assert_no_errors(diags: &[lumina_diag::Diagnostic]) {
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "unexpected errors: {errors:#?}");
}

fn parse_expr_src(source: &str) -> Expr {
    let mut sm = SourceMap::new();
    let fid = sm.add("expr.lu", source);
    let pre = Preprocessor::run(source, &[]).unwrap();
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let mut parser = Parser::new(tokens, fid, &sm);
    parser.parse_expr(0).unwrap_or_else(|d| panic!("{d:?}"))
}

fn first_class(source: &str) -> ClassDecl {
    let (file, diags) = parse(source);
    assert_no_errors(&diags);
    match &file.items[0] {
        Item::Class(class) => class.clone(),
        other => panic!("expected class, got {other:?}"),
    }
}

fn first_member(class: &ClassDecl) -> &ClassMember {
    &class.members[0]
}

fn method_of(member: &ClassMember) -> &MethodDecl {
    match member {
        ClassMember::Method(method) => method,
        other => panic!("expected method, got {other:?}"),
    }
}

fn field_of(member: &ClassMember) -> &FieldDecl {
    match member {
        ClassMember::Field(field) => field,
        other => panic!("expected field, got {other:?}"),
    }
}

fn const_of(member: &ClassMember) -> &ConstDecl {
    match member {
        ClassMember::Const(value) => value,
        other => panic!("expected const, got {other:?}"),
    }
}

fn property_of(member: &ClassMember) -> &PropertyDecl {
    match member {
        ClassMember::Property(property) => property,
        other => panic!("expected property, got {other:?}"),
    }
}

#[test]
fn test_empty_file() {
    let (file, diags) = parse("");
    assert_no_errors(&diags);
    assert!(file.namespaces.is_empty());
    assert!(file.imports.is_empty());
    assert!(file.items.is_empty());
}

#[test]
fn test_top_namespace() {
    let (file, diags) = parse("namespace Foo.Bar;");
    assert_no_errors(&diags);
    assert_eq!(file.namespaces.len(), 1);
    let names: Vec<&str> = file.namespaces[0]
        .path
        .iter()
        .map(|part| part.name.as_str())
        .collect();
    assert_eq!(names, vec!["Foo", "Bar"]);
}

#[test]
fn test_top_namespace_accumulate() {
    let (file, diags) = parse("namespace A.B;\nnamespace C;");
    assert_no_errors(&diags);
    assert_eq!(file.namespaces.len(), 2);
    assert_eq!(file.namespaces[0].path.len(), 2);
    assert_eq!(file.namespaces[1].path[0].name, "C");
}

#[test]
fn test_import_absolute() {
    let (file, diags) = parse("import System.IO;");
    assert_no_errors(&diags);
    match &file.imports[0] {
        ImportDecl::Import { path, .. } => {
            assert_eq!(path[0].name, "System");
            assert_eq!(path[1].name, "IO");
        }
        other => panic!("expected import, got {other:?}"),
    }
}

#[test]
fn test_from_import() {
    let (file, diags) = parse("from System.Drawing import Rectangle;");
    assert_no_errors(&diags);
    match &file.imports[0] {
        ImportDecl::From { module, names, .. } => {
            assert_eq!(module[0].name, "System");
            assert_eq!(module[1].name, "Drawing");
            assert_eq!(names[0].name.name, "Rectangle");
        }
        other => panic!("expected from import, got {other:?}"),
    }
}

#[test]
fn test_namespace_block_with_import() {
    let (file, diags) = parse("namespace A { import B; class C { } }");
    assert_no_errors(&diags);
    match &file.items[0] {
        Item::Namespace(block) => {
            assert_eq!(block.items.len(), 2);
            assert!(matches!(&block.items[0], Item::Import(_)));
            assert!(matches!(&block.items[1], Item::Class(_)));
        }
        other => panic!("expected namespace block, got {other:?}"),
    }
}

#[test]
fn test_simple_class() {
    let class = first_class("public class C { }");
    assert!(matches!(class.visibility, Visibility::Public));
    assert_eq!(class.name.name, "C");
    assert!(!class.is_interface);
    assert!(class.members.is_empty());
}

#[test]
fn test_interface_class() {
    let class = first_class("public class IShape: Interface { fn Area() -> float; }");
    assert!(class.is_interface);
    let method = method_of(first_member(&class));
    assert!(method.body.is_none());
    assert!(method.return_type.is_some());
}

#[test]
fn test_class_extends_single() {
    let class = first_class("class D extends B { }");
    assert_eq!(class.extends.len(), 1);
    assert!(
        matches!(&class.extends[0].kind, TypeRefKind::Named { path, .. } if path[0].name == "B")
    );
}

#[test]
fn test_class_extends_multi() {
    let class = first_class("class D extends A, B, C { }");
    assert_eq!(class.extends.len(), 3);
}

#[test]
fn test_class_extends_with_interface() {
    let class = first_class("class D extends A, I: Interface { }");
    assert_eq!(class.extends.len(), 2);
    assert!(class.is_interface);
}

#[test]
fn test_generic_class_where() {
    let class = first_class("class Box<T> where T: IComparable<T>, new() { }");
    assert_eq!(class.generics.len(), 1);
    assert_eq!(class.generics[0].name.name, "T");
    assert_eq!(class.where_clauses.len(), 1);
    let constraints = &class.where_clauses[0].constraints;
    assert_eq!(constraints.len(), 2);
    assert!(
        matches!(&constraints[0], WhereConstraint::Type(ty) if matches!(&ty.kind, TypeRefKind::Named { generic_args, .. } if generic_args.len() == 1))
    );
    assert!(matches!(&constraints[1], WhereConstraint::New));
}

#[test]
fn test_struct() {
    let (file, diags) = parse("struct V { var x: float; }");
    assert_no_errors(&diags);
    match &file.items[0] {
        Item::Struct(value) => {
            assert!(matches!(&value.members[0], ClassMember::Field(_)));
        }
        other => panic!("expected struct, got {other:?}"),
    }
}

#[test]
fn test_enum() {
    let (file, diags) = parse("enum Color { Red, Green, Blue }");
    assert_no_errors(&diags);
    match &file.items[0] {
        Item::Enum(value) => {
            let names: Vec<&str> = value.variants.iter().map(|v| v.name.as_str()).collect();
            assert_eq!(names, vec!["Red", "Green", "Blue"]);
        }
        other => panic!("expected enum, got {other:?}"),
    }
}

#[test]
fn test_field_with_init() {
    let class = first_class("class C { private var x: int = 0; }");
    let field = field_of(first_member(&class));
    assert!(matches!(field.visibility, Visibility::Private));
    assert!(matches!(&field.initializer, Some(Expr::Int(lit)) if lit.raw == "0"));
}

#[test]
fn test_field_static() {
    let class = first_class("class C { private static var c: int = 0; }");
    assert!(field_of(first_member(&class)).is_static);
}

#[test]
fn test_const() {
    let class = first_class("class C { const MAX = 100; }");
    let value = const_of(first_member(&class));
    assert!(value.ty.is_none());
    assert!(matches!(&value.value, Expr::Int(lit) if lit.raw == "100"));
}

#[test]
fn test_method_simple() {
    let class = first_class("class C { fn F(a: int) -> int { } }");
    let method = method_of(first_member(&class));
    assert!(matches!(&method.name, MethodName::Named(name) if name.name == "F"));
    assert_eq!(method.params.len(), 1);
    assert_eq!(method.params[0].name.name, "a");
    assert!(method.return_type.is_some());
    assert!(method.body.is_some());
}

#[test]
fn test_method_constructor() {
    let class = first_class("class C { fn _init(x: int) { } }");
    assert!(matches!(
        &method_of(first_member(&class)).name,
        MethodName::Constructor
    ));
}

#[test]
fn test_method_destructor() {
    let class = first_class("class C { fn _destroy() { } }");
    assert!(matches!(
        &method_of(first_member(&class)).name,
        MethodName::Destructor
    ));
}

#[test]
fn test_method_static() {
    let class = first_class("class C { static fn F() { } }");
    assert!(method_of(first_member(&class)).is_static);
}

#[test]
fn test_method_extern() {
    let class = first_class("class C { @import(\"x.dll\") extern fn F() -> int; }");
    let method = method_of(first_member(&class));
    assert!(method.is_extern);
    assert!(method.body.is_none());
    assert_eq!(method.annotations.len(), 1);
}

#[test]
fn test_method_operator_plus() {
    let class = first_class("class C { static fn +(a: V, b: V) -> V { } }");
    let method = method_of(first_member(&class));
    assert!(matches!(
        &method.name,
        MethodName::Operator(OperatorKind::Plus)
    ));
    assert_eq!(method.params.len(), 2);
}

#[test]
fn test_method_operator_minus_binary() {
    let class = first_class("class C { static fn -(a: V, b: V) -> V { } }");
    let method = method_of(first_member(&class));
    assert!(matches!(
        &method.name,
        MethodName::Operator(OperatorKind::Minus)
    ));
    assert_eq!(method.params.len(), 2);
}

#[test]
fn test_method_operator_minus_unary() {
    let class = first_class("class C { static fn -(a: V) -> V { } }");
    let method = method_of(first_member(&class));
    assert!(matches!(
        &method.name,
        MethodName::Operator(OperatorKind::UnaryMinus)
    ));
    assert_eq!(method.params.len(), 1);
}

#[test]
fn test_method_operator_eq() {
    let class = first_class("class C { static fn ==(a: V, b: V) -> bool { } }");
    assert!(matches!(
        &method_of(first_member(&class)).name,
        MethodName::Operator(OperatorKind::EqEq)
    ));
}

#[test]
fn test_method_explicit_interface() {
    let class = first_class("class C { fn (IShape).Area() -> float { } }");
    let method = method_of(first_member(&class));
    assert!(matches!(&method.name, MethodName::Named(name) if name.name == "Area"));
    assert!(method.explicit_interface.is_some());
}

#[test]
fn test_method_no_body() {
    let class = first_class("class C { fn F() -> int; }");
    assert!(method_of(first_member(&class)).body.is_none());
}

#[test]
fn test_property_auto() {
    let class = first_class("class C { prop Name: string = \"default\"; }");
    let property = property_of(first_member(&class));
    assert!(property.getter.is_none());
    assert!(property.setter.is_none());
    assert!(property.initializer.is_some());
}

#[test]
fn test_property_full() {
    let class = first_class("class C { prop W: float { get { } set(v) { } } }");
    let property = property_of(first_member(&class));
    assert!(property.getter.is_some());
    let setter = property.setter.as_ref().unwrap();
    assert_eq!(setter.param.as_ref().unwrap().name, "v");
}

#[test]
fn test_annotation_simple() {
    let class = first_class("class C { @test fn F() { } }");
    let method = method_of(first_member(&class));
    assert_eq!(method.annotations.len(), 1);
    assert_eq!(method.annotations[0].name.segments[0].name, "test");
    assert!(method.annotations[0].args.is_empty());
}

#[test]
fn test_annotation_positional() {
    let class = first_class("class C { @import(\"x.dll\") extern fn F(); }");
    let annotation = &method_of(first_member(&class)).annotations[0];
    assert!(matches!(
        &annotation.args[0],
        AnnotationArg::Positional(Expr::String(lit)) if lit.raw == "x.dll"
    ));
}

#[test]
fn test_annotation_named() {
    let class = first_class("class C { @marshal(encoding: \"utf16\") extern fn F(); }");
    let annotation = &method_of(first_member(&class)).annotations[0];
    assert!(matches!(
        &annotation.args[0],
        AnnotationArg::Named { name, .. } if name.name == "encoding"
    ));
}

#[test]
fn test_annotation_construct() {
    let class = first_class("class C { @construct(Base._init) fn _init() { } }");
    let annotation = &method_of(first_member(&class)).annotations[0];
    assert!(matches!(
        &annotation.args[0],
        AnnotationArg::Positional(Expr::Path(expr))
            if expr.path.segments.len() == 2 && expr.path.segments[1].name == "_init"
    ));
}

#[test]
fn test_type_ref_simple() {
    let class = first_class("class C { var x: int; }");
    let ty = &field_of(first_member(&class)).ty;
    assert!(matches!(&ty.kind, TypeRefKind::Named { path, .. } if path[0].name == "int"));
}

#[test]
fn test_type_ref_generic() {
    let class = first_class("class C { var x: Array<int>; }");
    let ty = &field_of(first_member(&class)).ty;
    assert!(matches!(
        &ty.kind,
        TypeRefKind::Named { path, generic_args }
            if path[0].name == "Array" && generic_args.len() == 1
    ));
}

#[test]
fn test_type_ref_nullable() {
    let class = first_class("class C { var x: int?; }");
    let ty = &field_of(first_member(&class)).ty;
    assert!(matches!(&ty.kind, TypeRefKind::Nullable(_)));
}

#[test]
fn test_type_ref_function() {
    let class = first_class("class C { var f: (int, int) => int; }");
    let ty = &field_of(first_member(&class)).ty;
    assert!(matches!(
        &ty.kind,
        TypeRefKind::Function { params, .. } if params.len() == 2
    ));
}

#[test]
fn test_expr_literal_int() {
    let class = first_class("class C { var x: int = 42; }");
    assert!(matches!(
        &field_of(first_member(&class)).initializer,
        Some(Expr::Int(lit)) if lit.raw == "42" && lit.suffix.is_none()
    ));
}

#[test]
fn test_expr_literal_int_suffix() {
    let class = first_class("class C { var x: long = 42L; }");
    assert!(matches!(
        &field_of(first_member(&class)).initializer,
        Some(Expr::Int(lit)) if lit.raw == "42L" && matches!(lit.suffix, Some(NumericSuffix::Long))
    ));
}

#[test]
fn test_expr_binary_precedence() {
    let expr = parse_expr_src("1 + 2 * 3");
    match &expr {
        Expr::Binary(binary) => {
            assert!(matches!(binary.op, BinaryOp::Add));
            assert!(matches!(&*binary.lhs, Expr::Int(lit) if lit.raw == "1"));
            assert!(matches!(&*binary.rhs, Expr::Binary(rhs) if matches!(rhs.op, BinaryOp::Mul)));
        }
        other => panic!("expected binary, got {other:?}"),
    }
}

#[test]
fn test_expr_assignment_right_assoc() {
    let expr = parse_expr_src("a = b = 5");
    match &expr {
        Expr::Assign(outer) => {
            assert!(matches!(outer.op, AssignOp::Assign));
            assert!(matches!(&*outer.target, Expr::Path(p) if p.path.segments[0].name == "a"));
            assert!(matches!(&*outer.value, Expr::Assign(inner)
                if matches!(&*inner.target, Expr::Path(p) if p.path.segments[0].name == "b")));
        }
        other => panic!("expected assign, got {other:?}"),
    }
}

#[test]
fn test_expr_ternary() {
    let expr = parse_expr_src("a ? b : c ? d : e");
    match &expr {
        Expr::Ternary(outer) => {
            assert!(matches!(&*outer.cond, Expr::Path(p) if p.path.segments[0].name == "a"));
            assert!(matches!(&*outer.then_expr, Expr::Path(p) if p.path.segments[0].name == "b"));
            assert!(matches!(&*outer.else_expr, Expr::Ternary(_)));
        }
        other => panic!("expected ternary, got {other:?}"),
    }
}

#[test]
fn test_expr_null_coalesce_right_assoc() {
    let expr = parse_expr_src("a ?? b ?? c");
    match &expr {
        Expr::Binary(outer) => {
            assert!(matches!(outer.op, BinaryOp::NullCoalesce));
            assert!(
                matches!(&*outer.rhs, Expr::Binary(inner) if matches!(inner.op, BinaryOp::NullCoalesce))
            );
        }
        other => panic!("expected binary, got {other:?}"),
    }
}

#[test]
fn test_expr_call() {
    let expr = parse_expr_src("f(1, 2)");
    match &expr {
        Expr::Call(call) => {
            assert!(matches!(&*call.callee, Expr::Path(p) if p.path.segments[0].name == "f"));
            assert_eq!(call.args.len(), 2);
        }
        other => panic!("expected call, got {other:?}"),
    }
}

#[test]
fn test_expr_member_call_chain() {
    let expr = parse_expr_src("a.b.c()");
    match &expr {
        Expr::Call(call) => match &*call.callee {
            Expr::Member(outer) => {
                assert_eq!(outer.name.name, "c");
                match &*outer.obj {
                    Expr::Member(inner) => {
                        assert_eq!(inner.name.name, "b");
                        assert!(
                            matches!(&*inner.obj, Expr::Path(p) if p.path.segments[0].name == "a")
                        );
                    }
                    other => panic!("expected member, got {other:?}"),
                }
            }
            other => panic!("expected member, got {other:?}"),
        },
        other => panic!("expected call, got {other:?}"),
    }
}

#[test]
fn test_expr_new() {
    let expr = parse_expr_src("new Rect(1.0f, 2.0f)");
    match &expr {
        Expr::New(value) => {
            assert!(
                matches!(&value.ty.kind, TypeRefKind::Named { path, .. } if path[0].name == "Rect")
            );
            assert_eq!(value.args.len(), 2);
        }
        other => panic!("expected new, got {other:?}"),
    }
}

#[test]
fn test_expr_new_array() {
    let expr = parse_expr_src("new int[5]");
    match &expr {
        Expr::NewArray(value) => {
            assert!(matches!(&value.size.as_ref(), Expr::Int(lit) if lit.raw == "5"));
        }
        other => panic!("expected new array, got {other:?}"),
    }
}

#[test]
fn test_expr_cast() {
    let expr = parse_expr_src("(int)3.14");
    match &expr {
        Expr::Cast(value) => {
            assert!(
                matches!(&value.ty.kind, TypeRefKind::Named { path, .. } if path[0].name == "int")
            );
            assert!(matches!(&*value.expr, Expr::Float(_)));
        }
        other => panic!("expected cast, got {other:?}"),
    }
}

#[test]
fn test_expr_is() {
    let expr = parse_expr_src("a is Rect");
    match &expr {
        Expr::Is(value) => {
            assert!(matches!(&*value.expr, Expr::Path(p) if p.path.segments[0].name == "a"));
            assert!(
                matches!(&value.ty.kind, TypeRefKind::Named { path, .. } if path[0].name == "Rect")
            );
        }
        other => panic!("expected is, got {other:?}"),
    }
}

#[test]
fn test_expr_null_cond_member() {
    let expr = parse_expr_src("a?.b");
    match &expr {
        Expr::NullCondMember(value) => {
            assert_eq!(value.name.name, "b");
            assert!(matches!(&*value.obj, Expr::Path(p) if p.path.segments[0].name == "a"));
        }
        other => panic!("expected null-conditional member, got {other:?}"),
    }
}

#[test]
fn test_expr_range() {
    let half = parse_expr_src("0..10");
    match &half {
        Expr::Range(value) => {
            assert!(!value.inclusive);
            assert!(value.start.is_some());
            assert!(value.end.is_some());
        }
        other => panic!("expected range, got {other:?}"),
    }
    let inclusive = parse_expr_src("0..=10");
    assert!(matches!(&inclusive, Expr::Range(value) if value.inclusive));
}

#[test]
fn test_expr_paren() {
    let expr = parse_expr_src("(1 + 2) * 3");
    match &expr {
        Expr::Binary(binary) => {
            assert!(matches!(binary.op, BinaryOp::Mul));
            assert!(matches!(&*binary.lhs, Expr::Paren(_)));
        }
        other => panic!("expected binary, got {other:?}"),
    }
}

#[test]
fn test_expr_typeof() {
    let expr = parse_expr_src("typeof(Rect)");
    match &expr {
        Expr::Typeof(value) => {
            assert!(
                matches!(&value.ty.kind, TypeRefKind::Named { path, .. } if path[0].name == "Rect")
            );
        }
        other => panic!("expected typeof, got {other:?}"),
    }
}

#[test]
fn test_parse_example_lu_declaration() {
    let source = include_str!("../../../example.lu");
    let (_file, diags) = parse_with_defines(source, &["DEBUG"]);
    assert_no_errors(&diags);
}

fn method_body(source: &str) -> Vec<Stmt> {
    let class = first_class(source);
    let method = method_of(first_member(&class));
    method.body.clone().unwrap().stmts
}

fn var_initializer(stmts: &[Stmt]) -> &Expr {
    match &stmts[0] {
        Stmt::Var(value) => value.initializer.as_ref().unwrap(),
        other => panic!("expected var statement, got {other:?}"),
    }
}

fn first_switch(stmts: &[Stmt]) -> &SwitchStmt {
    match &stmts[0] {
        Stmt::Switch(value) => value,
        other => panic!("expected switch statement, got {other:?}"),
    }
}

#[test]
fn test_stmt_var() {
    let stmts = method_body("class C { fn F() { var int x = 1; } }");
    assert!(matches!(&stmts[0], Stmt::Var(_)));
}

#[test]
fn test_stmt_expr() {
    let stmts = method_body("class C { fn F() { x = 1; } }");
    assert!(matches!(
        &stmts[0],
        Stmt::Expr(ExprStmt {
            expr: Expr::Assign(_),
            ..
        })
    ));
}

#[test]
fn test_stmt_if_else() {
    let stmts = method_body("class C { fn F() { if (a) { } else if (b) { } else { } } }");
    match &stmts[0] {
        Stmt::If(value) => assert!(matches!(value.else_branch, Some(ElseBranch::ElseIf(_)))),
        other => panic!("expected if, got {other:?}"),
    }
}

#[test]
fn test_stmt_while() {
    let stmts = method_body("class C { fn F() { while (a) { } } }");
    assert!(matches!(&stmts[0], Stmt::While(_)));
}

#[test]
fn test_stmt_for_c_style() {
    let stmts = method_body("class C { fn F() { for (var int i = 0; i < 3; i = i + 1) { } } }");
    assert!(matches!(&stmts[0], Stmt::For(_)));
}

#[test]
fn test_stmt_for_in_range() {
    let stmts = method_body("class C { fn F() { for (var int n in 0..5) { } } }");
    match &stmts[0] {
        Stmt::ForIn(value) => assert!(value.var_ty.is_some()),
        other => panic!("expected for-in, got {other:?}"),
    }
}

#[test]
fn test_stmt_for_in_collection() {
    let stmts = method_body("class C { fn F() { for (var int n in xs) { } } }");
    assert!(matches!(&stmts[0], Stmt::ForIn(_)));
}

#[test]
fn test_stmt_for_in_without_type() {
    let stmts = method_body("class C { fn F() { for (n in xs) { } } }");
    match &stmts[0] {
        Stmt::ForIn(value) => assert!(value.var_ty.is_none()),
        other => panic!("expected for-in, got {other:?}"),
    }
}

#[test]
fn test_stmt_break_continue() {
    let stmts = method_body("class C { fn F() { break; continue; } }");
    assert!(matches!(&stmts[0], Stmt::Break(_)));
    assert!(matches!(&stmts[1], Stmt::Continue(_)));
}

#[test]
fn test_stmt_return() {
    let stmts = method_body("class C { fn F() { return; return 1; } }");
    assert!(matches!(&stmts[0], Stmt::Return(value) if value.expr.is_none()));
    assert!(matches!(&stmts[1], Stmt::Return(value) if value.expr.is_some()));
}

#[test]
fn test_stmt_throw() {
    let stmts = method_body("class C { fn F() { throw new E(\"x\"); } }");
    assert!(matches!(&stmts[0], Stmt::Throw(_)));
}

#[test]
fn test_stmt_try_catch_finally() {
    let stmts = method_body("class C { fn F() { try { } catch (e: E) { } finally { } } }");
    match &stmts[0] {
        Stmt::Try(value) => {
            assert_eq!(value.catches.len(), 1);
            assert!(value.finally.is_some());
        }
        other => panic!("expected try, got {other:?}"),
    }
}

#[test]
fn test_stmt_assert_if() {
    let stmts = method_body("class C { fn F() { assert if (a == null), \"msg\"; } }");
    assert!(matches!(&stmts[0], Stmt::AssertIf(_)));
}

#[test]
fn test_stmt_assert_msg() {
    let stmts = method_body("class C { fn F() { assert \"unreachable\"; } }");
    assert!(matches!(&stmts[0], Stmt::AssertMsg(_)));
}

#[test]
fn test_stmt_block() {
    let stmts = method_body("class C { fn F() { { var int x = 1; } } }");
    assert!(matches!(&stmts[0], Stmt::Block(_)));
}

#[test]
fn test_switch_const() {
    let stmts = method_body("class C { fn F() { switch (x) { case 0: return; } } }");
    let switch = first_switch(&stmts);
    assert!(matches!(
        &switch.cases[0].patterns[0],
        Pattern::Const(Expr::Int(_))
    ));
}

#[test]
fn test_switch_or_pattern() {
    let stmts = method_body("class C { fn F() { switch (x) { case 1 | 2 | 3: return; } } }");
    let switch = first_switch(&stmts);
    assert!(matches!(&switch.cases[0].patterns[0], Pattern::Or(pats) if pats.len() == 3));
}

#[test]
fn test_switch_type_bind_guard() {
    let stmts =
        method_body("class C { fn F() { switch (x) { case int n when n > 10: return; } } }");
    let case = &first_switch(&stmts).cases[0];
    assert!(matches!(
        &case.patterns[0],
        Pattern::Type { bind: Some(bind), .. } if bind.name == "n"
    ));
    assert!(case.guard.is_some());
}

#[test]
fn test_switch_type_ident() {
    let stmts = method_body("class C { fn F() { switch (x) { case Rect rr: return; } } }");
    let case = &first_switch(&stmts).cases[0];
    assert!(matches!(
        &case.patterns[0],
        Pattern::Type { bind: Some(bind), .. } if bind.name == "rr"
    ));
}

#[test]
fn test_switch_null() {
    let stmts = method_body("class C { fn F() { switch (x) { case null: return; } } }");
    let case = &first_switch(&stmts).cases[0];
    assert!(matches!(&case.patterns[0], Pattern::Const(Expr::Null(_))));
}

#[test]
fn test_switch_default() {
    let stmts = method_body("class C { fn F() { switch (x) { default: return; } } }");
    assert!(first_switch(&stmts).default.is_some());
}

#[test]
fn test_lambda_block_body() {
    let stmts = method_body(
        "class C { fn F() { var (int) -> int add = (x: int) -> int => { return x; }; } }",
    );
    assert!(matches!(var_initializer(&stmts), Expr::Lambda(_)));
}

#[test]
fn test_lambda_no_return_type() {
    let stmts = method_body("class C { fn F() { var (int) -> void f = (x: int) => { }; } }");
    match var_initializer(&stmts) {
        Expr::Lambda(value) => assert!(value.return_type.is_none()),
        other => panic!("expected lambda, got {other:?}"),
    }
}

#[test]
fn test_lambda_call() {
    let expr = parse_expr_src("add(1, 2)");
    assert!(matches!(&expr, Expr::Call(call) if matches!(&*call.callee, Expr::Path(_))));
}

#[test]
fn test_array_literal_nonempty() {
    let stmts = method_body("class C { fn F() { var Array<int> a = [1, 2, 3]; } }");
    match var_initializer(&stmts) {
        Expr::ArrayLit(value) => assert_eq!(value.elements.len(), 3),
        other => panic!("expected array literal, got {other:?}"),
    }
}

#[test]
fn test_array_literal_empty() {
    let stmts = method_body("class C { fn F() { var Array<int> a = []; } }");
    match var_initializer(&stmts) {
        Expr::ArrayLit(value) => assert!(value.elements.is_empty()),
        other => panic!("expected array literal, got {other:?}"),
    }
}

#[test]
fn test_array_literal_nested() {
    let stmts = method_body("class C { fn F() { var Array<Array<int>> a = [[1], [2]]; } }");
    match var_initializer(&stmts) {
        Expr::ArrayLit(value) => {
            assert_eq!(value.elements.len(), 2);
            assert!(value
                .elements
                .iter()
                .all(|item| matches!(item, Expr::ArrayLit(_))));
        }
        other => panic!("expected array literal, got {other:?}"),
    }
}

#[test]
fn test_parse_example_lu_full() {
    let source = include_str!("../../../example.lu");
    let preprocessed = Preprocessor::run(source, &["DEBUG"]).unwrap();
    let mut sm = SourceMap::new();
    let fid = sm.add("example.lu", preprocessed.text.clone());
    let mut lexer = Lexer::new(&preprocessed.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (_file, diags) = parse_source_file(tokens, fid, &sm);

    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        let rendered: Vec<String> = errors
            .iter()
            .take(5)
            .map(|d| lumina_diag::render(d, &sm))
            .collect();
        panic!("unexpected errors:\n{}", rendered.join("\n"));
    }
}

#[test]
fn test_parse_dotnet_dot_path() {
    let expr = parse_expr_src("DotNet.System.Console.WriteLine");
    let Expr::Path(path) = expr else {
        panic!("expected path, got {expr:?}");
    };
    let names: Vec<&str> = path.path.segments.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["DotNet", "System", "Console", "WriteLine"]);
}

#[test]
fn test_parse_dotnet_colon_path() {
    let expr = parse_expr_src("DotNet::System.Console.WriteLine");
    let Expr::Path(path) = expr else {
        panic!("expected path, got {expr:?}");
    };
    let names: Vec<&str> = path.path.segments.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["DotNet", "System", "Console", "WriteLine"]);
}

#[test]
fn test_parse_dotnet_type_ref() {
    let (file, diags) = parse("class C { var f: DotNet.System.String; }");
    assert_no_errors(&diags);
    let Item::Class(class) = &file.items[0] else {
        panic!("expected class");
    };
    let ClassMember::Field(field) = &class.members[0] else {
        panic!("expected field");
    };
    let TypeRefKind::Named { path, .. } = &field.ty.kind else {
        panic!("expected named type");
    };
    let names: Vec<&str> = path.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["DotNet", "System", "String"]);
}

#[test]
fn test_dotnet_is_keyword() {
    let (_, diags) = parse("class C { var DotNet = 1; }");
    assert!(diags
        .iter()
        .any(|d| d.severity == Severity::Error && d.code == "LUM0402"));
}
