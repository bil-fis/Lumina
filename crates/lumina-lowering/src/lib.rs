//! AST-to-LIR lowering for expression-level programs.

// The public mapping API returns diagnostics by value by design.
#![allow(clippy::result_large_err)]

mod lowerer;
mod map;

pub use lowerer::MethodLowerer;
pub use map::{sem_ty_to_value_type, type_ref_to_value_type};

use lumina_ast::{ClassDecl, Ident, Item, SourceFile, StructDecl};
use lumina_diag::{Diagnostic, Label, Severity, Span};
use lumina_lir::Program;
use lumina_sema::{SemTy, SymbolTable, TypeId};

/// Lowers all supported method bodies in `file` into LIR chunks.
pub fn lower_program(file: &SourceFile, table: &SymbolTable) -> (Program, Vec<Diagnostic>) {
    let mut program = Program {
        chunks: Vec::new(),
        entry: None,
    };
    let mut diags = Vec::new();
    let mut ns_path: Vec<Ident> = file
        .namespaces
        .iter()
        .flat_map(|decl| decl.path.iter().cloned())
        .collect();
    let file_ns = ns_path.clone();
    lower_items(
        &file.items,
        &mut ns_path,
        &file_ns,
        table,
        &mut program,
        &mut diags,
    );
    (program, diags)
}

fn lower_items(
    items: &[Item],
    ns_path: &mut Vec<Ident>,
    file_ns: &[Ident],
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
) {
    for item in items {
        match item {
            Item::Class(class) => lower_class(class, ns_path, table, program, diags),
            Item::Struct(value) => lower_struct(value, ns_path, table, program, diags),
            Item::Namespace(block) => {
                let is_absolute = !file_ns.is_empty()
                    && block
                        .path
                        .first()
                        .is_some_and(|first| first.name == file_ns[0].name);
                let saved_len = ns_path.len();
                if is_absolute {
                    *ns_path = block.path.clone();
                } else {
                    ns_path.extend(block.path.iter().cloned());
                }
                lower_items(&block.items, ns_path, file_ns, table, program, diags);
                ns_path.truncate(saved_len);
            }
            Item::Enum(_) | Item::Import(_) => {}
        }
    }
}

fn lower_class(
    class: &ClassDecl,
    ns_path: &[Ident],
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
) {
    let full_name = full_type_name(ns_path, &class.name.name);
    let class_id = type_id_for(table, &full_name);
    for member in &class.members {
        match member {
            lumina_ast::ClassMember::Method(method) if method.body.is_some() => {
                lower_one(
                    &class.name.name,
                    method,
                    class_id,
                    ns_path,
                    table,
                    program,
                    diags,
                );
            }
            lumina_ast::ClassMember::Property(property) => {
                if let Some(getter) = &property.getter {
                    let _ = getter;
                    unsupported(diags, property.span, "property getter");
                }
                if let Some(setter) = &property.setter {
                    let _ = setter;
                    unsupported(diags, property.span, "property setter");
                }
            }
            _ => {}
        }
    }
}

fn lower_struct(
    value: &StructDecl,
    ns_path: &[Ident],
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
) {
    let full_name = full_type_name(ns_path, &value.name.name);
    let class_id = type_id_for(table, &full_name);
    for member in &value.members {
        match member {
            lumina_ast::ClassMember::Method(method) if method.body.is_some() => {
                lower_one(
                    &value.name.name,
                    method,
                    class_id,
                    ns_path,
                    table,
                    program,
                    diags,
                );
            }
            lumina_ast::ClassMember::Property(property) => {
                if property.getter.is_some() {
                    unsupported(diags, property.span, "property getter");
                }
                if property.setter.is_some() {
                    unsupported(diags, property.span, "property setter");
                }
            }
            _ => {}
        }
    }
}

fn lower_one(
    class_name: &str,
    method: &lumina_ast::MethodDecl,
    class_id: Option<TypeId>,
    ns_path: &[Ident],
    table: &SymbolTable,
    program: &mut Program,
    diags: &mut Vec<Diagnostic>,
) {
    let mut lowerer = MethodLowerer::new(table, diags);
    if lowerer.lower_method(class_name, method, class_id, ns_path) {
        lowerer.chunk.id = program.chunks.len() as u32;
        program.chunks.push(lowerer.chunk);
    }
}

fn full_type_name(ns_path: &[Ident], name: &str) -> String {
    if ns_path.is_empty() {
        name.to_owned()
    } else {
        format!(
            "{}.{}",
            ns_path
                .iter()
                .map(|part| part.name.as_str())
                .collect::<Vec<_>>()
                .join("."),
            name
        )
    }
}

fn type_id_for(table: &SymbolTable, full_name: &str) -> Option<TypeId> {
    match table.name_to_ty.get(full_name)? {
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => Some(*id),
        _ => None,
    }
}

fn unsupported(diags: &mut Vec<Diagnostic>, span: Span, what: &str) {
    let message = format!("lowering not implemented: {what}");
    diags.push(Diagnostic {
        code: "LUM0700",
        severity: Severity::Error,
        message: message.clone(),
        span,
        labels: vec![Label { span, message }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    });
}
