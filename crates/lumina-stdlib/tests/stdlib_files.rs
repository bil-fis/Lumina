//! Validates every embedded standard-library `.lu` declaration file.
//!
//! B1 checkpoints: each file must parse cleanly, declare the expected type
//! names, and reference only `@host` names that exist in `host_fn_table()`.

use lumina_ast::{Annotation, ClassDecl, ClassMember, Expr, Item, SourceFile};
use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_stdlib::{host_fn_by_name, host_fn_table, STDLIB_FILES};

fn parse_file(path: &str, source: &str) -> SourceFile {
    let mut sm = SourceMap::new();
    let pre = Preprocessor::run(source, &[]).expect("preprocessing failed");
    let fid = sm.add(path.to_owned(), pre.text.clone());
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, lex_diags) = lexer.tokenize();
    assert!(
        lex_diags
            .iter()
            .all(|diagnostic| diagnostic.severity != Severity::Error),
        "lex errors in {path}: {lex_diags:?}"
    );
    let (ast, parse_diags) = parse_source_file(tokens, fid, &sm);
    assert!(
        parse_diags
            .iter()
            .all(|diagnostic| diagnostic.severity != Severity::Error),
        "parse errors in {path}: {parse_diags:?}"
    );
    ast
}

fn walk_classes(
    items: &[Item],
    ns: &[String],
    visit: &mut dyn FnMut(&[String], &ClassDecl),
) {
    for item in items {
        match item {
            Item::Class(class) => visit(ns, class),
            Item::Namespace(block) => {
                let mut inner = ns.to_vec();
                inner.extend(block.path.iter().map(|segment| segment.name.clone()));
                walk_classes(&block.items, &inner, visit);
            }
            _ => {}
        }
    }
}

fn host_annotation(annotations: &[Annotation]) -> Option<&Annotation> {
    annotations.iter().find(|annotation| {
        annotation
            .name
            .segments
            .last()
            .is_some_and(|segment| segment.name == "host")
    })
}

fn host_name(annotation: &Annotation) -> Option<&str> {
    match annotation.args.first() {
        Some(lumina_ast::AnnotationArg::Positional(Expr::String(literal))) => {
            Some(literal.raw.as_str())
        }
        _ => None,
    }
}

/// Every declared `@host("...")` name together with its declaring type.
fn declared_hosts() -> Vec<(String, String)> {
    let mut declared = Vec::new();
    for (path, source) in STDLIB_FILES {
        let ast = parse_file(path, source);
        let namespace: Vec<String> = ast
            .namespaces
            .iter()
            .flat_map(|decl| decl.path.iter().map(|segment| segment.name.clone()))
            .collect();
        walk_classes(&ast.items, &namespace, &mut |ns, class| {
            let mut full_name = String::new();
            for segment in ns {
                full_name.push_str(segment);
                full_name.push('.');
            }
            full_name.push_str(&class.name.name);
            for member in &class.members {
                let annotations = match member {
                    ClassMember::Method(method) => &method.annotations,
                    ClassMember::Property(property) => &property.annotations,
                    ClassMember::Field(field) => &field.annotations,
                    ClassMember::Const(_) => continue,
                };
                if let Some(annotation) = host_annotation(annotations) {
                    if let Some(name) = host_name(annotation) {
                        declared.push((name.to_owned(), full_name.clone()));
                    }
                }
            }
        });
    }
    declared
}

#[test]
fn test_stdlib_files_parse() {
    for (path, source) in STDLIB_FILES {
        let ast = parse_file(path, source);
        assert!(!ast.items.is_empty(), "{path} declares nothing");
    }
}

#[test]
fn test_all_stdlib_files_have_lumina_std() {
    for (path, source) in STDLIB_FILES {
        let ast = parse_file(path, source);
        let namespace: Vec<String> = ast
            .namespaces
            .iter()
            .flat_map(|decl| decl.path.iter().map(|segment| segment.name.clone()))
            .collect();
        let mut count = 0;
        walk_classes(&ast.items, &namespace, &mut |_, class| {
            count += 1;
            assert!(
                lumina_sema::has_lumina_std(&class.annotations),
                "{path}: `{}` is missing `@LuminaStd`",
                class.name.name
            );
        });
        assert!(count > 0, "{path} declares no type");
    }
}

#[test]
fn test_stdlib_host_names_resolve() {
    for (name, owner) in declared_hosts() {
        assert!(
            host_fn_by_name(&name).is_some(),
            "`{owner}` references unknown host function `{name}`"
        );
    }
}

#[test]
fn test_stdlib_host_names_unique() {
    // The exception hierarchy shares its three hosts across the base type and
    // every subclass, mirroring the per-type host indices in `registry.rs`.
    const SHARED: &[&str] = &[
        "exception_init_default",
        "exception_init_string",
        "exception_get_message",
    ];
    let declared = declared_hosts();
    for (index, (name, owner)) in declared.iter().enumerate() {
        if SHARED.contains(&name.as_str()) {
            continue;
        }
        if let Some((_, other)) = declared
            .iter()
            .take(index)
            .find(|(candidate, _)| candidate == name)
        {
            panic!("host function `{name}` is declared by both `{other}` and `{owner}`");
        }
    }
}

#[test]
fn test_stdlib_host_coverage() {
    let declared = declared_hosts();
    let mut missing: Vec<&str> = host_fn_table()
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !declared.iter().any(|(candidate, _)| candidate == name))
        .collect();
    missing.sort_unstable();
    println!(
        "declared {} of {} host functions",
        declared.len(),
        host_fn_table().len()
    );
    for (name, owner) in &declared {
        println!("  {name} <- {owner}");
    }
    assert!(
        missing.is_empty(),
        "undocumented host functions: {missing:?}"
    );
}
