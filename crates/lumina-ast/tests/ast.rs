use lumina_ast::*;
use lumina_diag::{FileId, Span};

fn sp() -> Span {
    Span {
        file: FileId(0),
        start: 0,
        end: 0,
    }
}

fn id(name: &str) -> Ident {
    Ident::new(name, sp())
}

fn ty(name: &str) -> TypeRef {
    TypeRef::named_simple(id(name), sp())
}

fn path(parts: &[&str]) -> Path {
    let mut segments: Vec<Ident> = parts.iter().map(|part| id(part)).collect();
    let first = segments.remove(0);
    let mut result = Path::single(first);
    result.segments.extend(segments);
    result.span = sp();
    result
}

fn int(raw: &str) -> Expr {
    Expr::Int(IntLit {
        raw: raw.to_owned(),
        suffix: None,
        span: sp(),
    })
}

fn float(raw: &str) -> Expr {
    Expr::Float(FloatLit {
        raw: raw.to_owned(),
        suffix: Some(NumericSuffix::Float),
        span: sp(),
    })
}

fn string(raw: &str, kind: StringLitKind) -> Expr {
    Expr::String(StringLit {
        kind,
        raw: raw.to_owned(),
        span: sp(),
    })
}

fn name(value: &str) -> Expr {
    Expr::Path(PathExpr {
        path: path(&[value]),
        span: sp(),
    })
}

fn block(stmts: Vec<Stmt>) -> BlockStmt {
    BlockStmt { stmts, span: sp() }
}

fn empty_block() -> BlockStmt {
    block(Vec::new())
}

fn method(name: MethodName, body: Option<BlockStmt>) -> ClassMember {
    ClassMember::Method(MethodDecl {
        doc: None,
        annotations: Vec::new(),
        visibility: Visibility::Public,
        is_static: false,
        is_async: false,
        is_extern: false,
        name,
        explicit_interface: None,
        generics: Vec::new(),
        where_clauses: Vec::new(),
        params: Vec::new(),
        return_type: None,
        body,
        span: sp(),
    })
}

#[test]
fn test_class_with_all_members() {
    let mut operator = match method(
        MethodName::Operator(OperatorKind::Plus),
        Some(empty_block()),
    ) {
        ClassMember::Method(value) => value,
        _ => unreachable!(),
    };
    operator.params = vec![
        Param {
            name: id("a"),
            ty: ty("Vector2"),
            span: sp(),
        },
        Param {
            name: id("b"),
            ty: ty("Vector2"),
            span: sp(),
        },
    ];
    operator.return_type = Some(ty("Vector2"));

    let mut explicit_impl = match method(MethodName::Named(id("Area")), Some(empty_block())) {
        ClassMember::Method(value) => value,
        _ => unreachable!(),
    };
    explicit_impl.explicit_interface = Some(ty("IShape"));
    explicit_impl.return_type = Some(ty("float"));

    let mut extern_method = match method(MethodName::Named(id("GetCurrentProcessId")), None) {
        ClassMember::Method(value) => value,
        _ => unreachable!(),
    };
    extern_method.is_extern = true;
    extern_method.return_type = Some(ty("int"));

    let mut static_field = FieldDecl {
        doc: None,
        annotations: Vec::new(),
        visibility: Visibility::Private,
        is_static: true,
        name: id("created"),
        ty: ty("int"),
        initializer: Some(int("0")),
        span: sp(),
    };
    static_field.is_static = true;

    let class = ClassDecl {
        doc: None,
        annotations: Vec::new(),
        visibility: Visibility::Public,
        name: id("Rect"),
        is_interface: false,
        generics: Vec::new(),
        extends: vec![ty("BaseShape"), ty("IShape")],
        where_clauses: Vec::new(),
        members: vec![
            ClassMember::Field(FieldDecl {
                doc: None,
                annotations: Vec::new(),
                visibility: Visibility::Private,
                is_static: false,
                name: id("width"),
                ty: ty("float"),
                initializer: None,
                span: sp(),
            }),
            ClassMember::Const(ConstDecl {
                doc: None,
                annotations: Vec::new(),
                visibility: Visibility::Private,
                name: id("MIN_SIZE"),
                ty: Some(ty("float")),
                value: float("1.0f"),
                span: sp(),
            }),
            method(MethodName::Constructor, Some(empty_block())),
            method(MethodName::Destructor, Some(empty_block())),
            method(MethodName::Named(id("Area")), Some(empty_block())),
            ClassMember::Method(operator),
            ClassMember::Field(static_field),
            ClassMember::Method(explicit_impl),
            ClassMember::Method(extern_method),
            ClassMember::Property(PropertyDecl {
                doc: None,
                annotations: Vec::new(),
                visibility: Visibility::Public,
                name: id("Width"),
                ty: ty("float"),
                getter: Some(empty_block()),
                setter: Some(SetterDecl {
                    param: Some(id("v")),
                    body: empty_block(),
                    span: sp(),
                }),
                is_static: false,
                initializer: None,
                span: sp(),
            }),
        ],
        span: sp(),
    };

    assert!(!format!("{class:?}").is_empty());
    assert!(matches!(
        &class.members[2],
        ClassMember::Method(MethodDecl {
            name: MethodName::Constructor,
            ..
        })
    ));
    assert!(matches!(
        &class.members[5],
        ClassMember::Method(MethodDecl {
            name: MethodName::Operator(OperatorKind::Plus),
            ..
        })
    ));
    assert!(matches!(
        &class.members[7],
        ClassMember::Method(MethodDecl {
            explicit_interface: Some(_),
            ..
        })
    ));
    assert!(matches!(
        &class.members[8],
        ClassMember::Method(MethodDecl {
            is_extern: true,
            ..
        })
    ));
}

#[test]
fn test_interface_decl() {
    let mut area = match method(MethodName::Named(id("Area")), None) {
        ClassMember::Method(value) => value,
        _ => unreachable!(),
    };
    area.return_type = Some(ty("float"));

    let shape = ClassDecl {
        doc: None,
        annotations: Vec::new(),
        visibility: Visibility::Public,
        name: id("IShape"),
        is_interface: true,
        generics: Vec::new(),
        extends: Vec::new(),
        where_clauses: Vec::new(),
        members: vec![ClassMember::Method(area)],
        span: sp(),
    };

    assert!(shape.is_interface);
    assert!(matches!(
        &shape.members[0],
        ClassMember::Method(MethodDecl { body: None, .. })
    ));
}

#[test]
fn test_struct_with_static_and_operator() {
    let mut create = match method(MethodName::Named(id("Create")), Some(empty_block())) {
        ClassMember::Method(value) => value,
        _ => unreachable!(),
    };
    create.is_static = true;
    create.return_type = Some(ty("Vector2"));

    let vector = StructDecl {
        doc: None,
        annotations: Vec::new(),
        visibility: Visibility::Public,
        name: id("Vector2"),
        generics: Vec::new(),
        where_clauses: Vec::new(),
        members: vec![
            ClassMember::Field(FieldDecl {
                doc: None,
                annotations: Vec::new(),
                visibility: Visibility::Private,
                is_static: true,
                name: id("unitCount"),
                ty: ty("int"),
                initializer: Some(int("0")),
                span: sp(),
            }),
            ClassMember::Method(create),
            method(
                MethodName::Operator(OperatorKind::Plus),
                Some(empty_block()),
            ),
            ClassMember::Property(PropertyDecl {
                doc: None,
                annotations: Vec::new(),
                visibility: Visibility::Public,
                name: id("LengthSquared"),
                ty: ty("float"),
                getter: Some(empty_block()),
                setter: None,
                is_static: false,
                initializer: None,
                span: sp(),
            }),
        ],
        span: sp(),
    };

    assert!(!format!("{vector:?}").is_empty());
    assert!(matches!(
        &vector.members[1],
        ClassMember::Method(MethodDecl {
            is_static: true,
            ..
        })
    ));
}

#[test]
fn test_generic_class_with_where() {
    let comparable = TypeRef {
        kind: TypeRefKind::Named {
            path: vec![id("IComparable")],
            generic_args: vec![ty("T")],
        },
        span: sp(),
    };
    let constraints = vec![WhereConstraint::Type(comparable), WhereConstraint::New];
    let class = ClassDecl {
        doc: None,
        annotations: Vec::new(),
        visibility: Visibility::Public,
        name: id("Box"),
        is_interface: false,
        generics: vec![GenericParam {
            name: id("T"),
            constraints: Vec::new(),
            span: sp(),
        }],
        extends: Vec::new(),
        where_clauses: vec![WhereClause {
            param: id("T"),
            constraints,
            span: sp(),
        }],
        members: Vec::new(),
        span: sp(),
    };

    assert!(matches!(
        &class.where_clauses[0].constraints[0],
        WhereConstraint::Type(_)
    ));
    assert!(matches!(
        &class.where_clauses[0].constraints[1],
        WhereConstraint::New
    ));
}

#[test]
fn test_switch_with_all_patterns() {
    let patterns = vec![
        Pattern::Const(int("0")),
        Pattern::Or(vec![Pattern::Const(int("1")), Pattern::Const(int("2"))]),
        Pattern::Type {
            ty: ty("int"),
            bind: Some(id("n")),
        },
        Pattern::Type {
            ty: ty("string"),
            bind: Some(id("s")),
        },
        Pattern::Const(Expr::Null(NullLit { span: sp() })),
    ];
    let guard = Expr::Binary(BinaryExpr {
        op: BinaryOp::Gt,
        lhs: Box::new(name("n")),
        rhs: Box::new(int("100")),
        span: sp(),
    });
    let switch = SwitchStmt {
        value: name("value"),
        cases: vec![
            SwitchCase {
                patterns,
                guard: None,
                body: vec![Stmt::Return(ReturnStmt {
                    expr: Some(int("1")),
                    span: sp(),
                })],
                span: sp(),
            },
            SwitchCase {
                patterns: Vec::new(),
                guard: Some(guard),
                body: Vec::new(),
                span: sp(),
            },
        ],
        default: Some(vec![Stmt::Break(sp())]),
        span: sp(),
    };

    assert_eq!(switch.cases.len(), 2);
    assert_eq!(switch.cases[0].patterns.len(), 5);
    assert!(switch.cases[1].guard.is_some());
    assert!(matches!(
        &switch.cases[0].patterns[4],
        Pattern::Const(Expr::Null(_))
    ));
}

#[test]
fn test_lambda() {
    let lambda = LambdaExpr {
        params: vec![
            Param {
                name: id("x"),
                ty: ty("int"),
                span: sp(),
            },
            Param {
                name: id("y"),
                ty: ty("int"),
                span: sp(),
            },
        ],
        return_type: Some(ty("int")),
        body: block(vec![Stmt::Return(ReturnStmt {
            expr: Some(Expr::Binary(BinaryExpr {
                op: BinaryOp::Add,
                lhs: Box::new(name("x")),
                rhs: Box::new(name("y")),
                span: sp(),
            })),
            span: sp(),
        })]),
        span: sp(),
    };

    assert_eq!(lambda.params.len(), 2);
    assert!(lambda.return_type.is_some());
    assert_eq!(lambda.body.stmts.len(), 1);
}

#[test]
fn test_foreach_variants() {
    let make = |iterable: Expr| ForInStmt {
        var_ty: Some(ty("int")),
        var_name: id("n"),
        iterable,
        body: empty_block(),
        span: sp(),
    };

    let half_open = make(Expr::Range(RangeExpr {
        start: Some(Box::new(int("0"))),
        end: Some(Box::new(int("5"))),
        inclusive: false,
        span: sp(),
    }));
    let inclusive = make(Expr::Range(RangeExpr {
        start: Some(Box::new(int("0"))),
        end: Some(Box::new(int("4"))),
        inclusive: true,
        span: sp(),
    }));
    let collection = make(name("numbers"));

    assert!(matches!(half_open.iterable, Expr::Range(_)));
    assert!(matches!(inclusive.iterable, Expr::Range(_)));
    assert!(matches!(collection.iterable, Expr::Path(_)));
}

#[test]
fn test_string_variants() {
    let expressions = [
        string("hi", StringLitKind::Normal),
        string(r"C:\path", StringLitKind::Verbatim),
        string("\nline\n", StringLitKind::Multiline),
        Expr::Interpolated(InterpolatedString {
            parts: vec![lumina_ast::InterpolatedPart::Literal("x={a}".to_owned())],
            span: sp(),
        }),
    ];

    assert!(matches!(
        &expressions[0],
        Expr::String(StringLit {
            kind: StringLitKind::Normal,
            ..
        })
    ));
    assert!(matches!(
        &expressions[1],
        Expr::String(StringLit {
            kind: StringLitKind::Verbatim,
            ..
        })
    ));
    assert!(matches!(
        &expressions[2],
        Expr::String(StringLit {
            kind: StringLitKind::Multiline,
            ..
        })
    ));
    assert!(matches!(&expressions[3], Expr::Interpolated(_)));
}

#[test]
fn test_annotations() {
    let import = Annotation {
        name: path(&["import"]),
        args: vec![AnnotationArg::Positional(string(
            "user32.dll",
            StringLitKind::Normal,
        ))],
        span: sp(),
    };
    let construct = Annotation {
        name: path(&["construct"]),
        args: vec![AnnotationArg::Positional(Expr::Path(PathExpr {
            path: path(&["BaseShape", "_init"]),
            span: sp(),
        }))],
        span: sp(),
    };
    let marshal = Annotation {
        name: path(&["marshal"]),
        args: vec![AnnotationArg::Named {
            name: id("encoding"),
            value: string("utf16", StringLitKind::Normal),
        }],
        span: sp(),
    };
    let test = Annotation {
        name: path(&["test"]),
        args: Vec::new(),
        span: sp(),
    };

    assert!(matches!(&import.args[0], AnnotationArg::Positional(_)));
    assert!(matches!(&construct.args[0], AnnotationArg::Positional(_)));
    assert!(matches!(&marshal.args[0], AnnotationArg::Named { .. }));
    assert!(test.args.is_empty());
}

#[test]
fn test_nullability_and_function_type() {
    let nullable = TypeRef {
        kind: TypeRefKind::Nullable(Box::new(ty("int"))),
        span: sp(),
    };
    let function = TypeRef {
        kind: TypeRefKind::Function {
            params: vec![ty("int"), ty("int")],
            return_type: Box::new(ty("int")),
        },
        span: sp(),
    };

    assert!(matches!(nullable.kind, TypeRefKind::Nullable(_)));
    assert!(matches!(
        function.kind,
        TypeRefKind::Function {
            ref params,
            ..
        } if params.len() == 2
    ));
}

#[test]
fn test_range_and_ternary() {
    let half_open = Expr::Range(RangeExpr {
        start: Some(Box::new(int("0"))),
        end: Some(Box::new(int("10"))),
        inclusive: false,
        span: sp(),
    });
    let inclusive = Expr::Range(RangeExpr {
        start: Some(Box::new(int("0"))),
        end: Some(Box::new(int("10"))),
        inclusive: true,
        span: sp(),
    });
    let ternary = Expr::Ternary(TernaryExpr {
        cond: Box::new(Expr::Binary(BinaryExpr {
            op: BinaryOp::Gt,
            lhs: Box::new(name("x")),
            rhs: Box::new(int("0")),
            span: sp(),
        })),
        then_expr: Box::new(string("a", StringLitKind::Normal)),
        else_expr: Box::new(string("b", StringLitKind::Normal)),
        span: sp(),
    });

    assert!(matches!(
        half_open,
        Expr::Range(RangeExpr {
            inclusive: false,
            ..
        })
    ));
    assert!(matches!(
        inclusive,
        Expr::Range(RangeExpr {
            inclusive: true,
            ..
        })
    ));
    assert_eq!(ternary.span().file, FileId(0));
}

#[test]
fn test_new_and_new_array() {
    let object = Expr::New(NewExpr {
        ty: ty("Rect"),
        args: vec![float("1.0f"), float("2.0f")],
        span: sp(),
    });
    let array = Expr::NewArray(NewArrayExpr {
        elem_ty: ty("int"),
        size: Box::new(int("5")),
        span: sp(),
    });

    assert!(matches!(&object, Expr::New(NewExpr { args, .. }) if args.len() == 2));
    assert!(matches!(&array, Expr::NewArray(_)));
}

#[test]
fn test_cast_is_as() {
    let cast = Expr::Cast(CastExpr {
        ty: ty("double"),
        expr: Box::new(name("i")),
        span: sp(),
    });
    let is = Expr::Is(IsExpr {
        expr: Box::new(name("obj")),
        ty: ty("Rect"),
        span: sp(),
    });
    let as_expr = Expr::As(AsExpr {
        expr: Box::new(name("obj")),
        ty: ty("Rect"),
        span: sp(),
    });

    assert!(matches!(cast, Expr::Cast(_)));
    assert!(matches!(is, Expr::Is(_)));
    assert!(matches!(as_expr, Expr::As(_)));
}

#[test]
fn test_assert_two_forms() {
    let conditional = Stmt::AssertIf(AssertIfStmt {
        cond: Expr::Binary(BinaryExpr {
            op: BinaryOp::Eq,
            lhs: Box::new(int("1")),
            rhs: Box::new(int("2")),
            span: sp(),
        }),
        message: string("should fail", StringLitKind::Normal),
        span: sp(),
    });
    let message = Stmt::AssertMsg(AssertMsgStmt {
        message: string("unreachable", StringLitKind::Normal),
        span: sp(),
    });

    assert!(matches!(conditional, Stmt::AssertIf(_)));
    assert!(matches!(message, Stmt::AssertMsg(_)));
}

#[test]
fn test_import_variants() {
    let import = ImportDecl::Import {
        path: vec![id("System"), id("IO")],
        alias: None,
        span: sp(),
    };
    let from = ImportDecl::From {
        module: vec![id("System"), id("Drawing")],
        names: vec![ImportName {
            name: id("Rectangle"),
            alias: None,
            span: sp(),
        }],
        span: sp(),
    };

    assert!(matches!(import, ImportDecl::Import { .. }));
    assert!(matches!(from, ImportDecl::From { .. }));
}

#[test]
fn test_array_literal() {
    let non_empty = Expr::ArrayLit(ArrayLitExpr {
        elements: vec![int("1"), int("2"), int("3")],
        span: sp(),
    });
    let empty = Expr::ArrayLit(ArrayLitExpr {
        elements: Vec::new(),
        span: sp(),
    });

    assert!(matches!(
        &non_empty,
        Expr::ArrayLit(ArrayLitExpr { elements, .. }) if elements.len() == 3
    ));
    assert!(matches!(
        &empty,
        Expr::ArrayLit(ArrayLitExpr { elements, .. }) if elements.is_empty()
    ));
    assert_eq!(empty.span().file, FileId(0));
}

#[test]
fn test_namespace_block_multi_segment() {
    let block = NamespaceBlock {
        path: vec![id("Lumina"), id("Example"), id("Util")],
        items: Vec::new(),
        span: sp(),
    };

    assert_eq!(block.path.len(), 3);
    assert_eq!(block.path[2].name, "Util");
}

#[test]
fn test_item_import() {
    let block = NamespaceBlock {
        path: vec![id("A")],
        items: vec![Item::Import(ImportDecl::Import {
            path: vec![id("B"), id("C")],
            alias: None,
            span: sp(),
        })],
        span: sp(),
    };

    assert!(!format!("{block:?}").is_empty());
    assert!(matches!(
        &block.items[0],
        Item::Import(ImportDecl::Import { .. })
    ));
}
