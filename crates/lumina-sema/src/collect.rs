use std::collections::{HashMap, HashSet};

use lumina_ast::{
    ClassDecl, ClassMember, DocComment, EnumDecl, Ident, Item, MethodName, SourceFile, StructDecl,
    TypeRef, Visibility, WhereClause, WhereConstraint,
};
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::resolve::{resolve_type_ref, ResolveCtx};
use crate::table::{
    MemberTable, NamespaceNode, ResolvedExtend, SemWhereClause, SemWhereConstraint, SymbolTable,
    TypeInfo, TypeKind,
};
use crate::ty::{SemTy, TypeId};

/// Pass 1: registers type names and assigns type identifiers.
pub fn collect_type_names(file: &SourceFile, table: &mut SymbolTable, diags: &mut Vec<Diagnostic>) {
    let file_ns = file_namespaces(file);
    collect_names_in_items(&file.items, &file_ns, &file_ns, table, diags);
}

/// Pass 2: collects members and resolves their type references.
pub fn collect_members(file: &SourceFile, table: &mut SymbolTable, diags: &mut Vec<Diagnostic>) {
    let file_ns = file_namespaces(file);
    let mut seen = HashSet::new();
    collect_members_in_items(&file.items, &file_ns, &file_ns, table, diags, &mut seen);
}

/// Resolves base types and generic where clauses collected in Phase 1.
pub fn resolve_extends_and_constraints(
    file: &SourceFile,
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
) {
    let file_ns = file_namespaces(file);
    let mut where_map = HashMap::new();
    collect_where_clauses_in_items(&file.items, &file_ns, &file_ns, &mut where_map);

    for index in 0..table.types.len() {
        let mut info = table.types[index].clone();
        let parent_ns = info.parent_ns.clone();
        let generics = info.generics.clone();
        let ctx = ResolveCtx {
            current_ns: &parent_ns,
            current_generics: &generics,
        };

        for extend in &info.extends {
            let ty = resolve_type_ref(extend, &ctx, table, diags);
            info.extends_resolved.push(ResolvedExtend {
                ty,
                span: extend.span,
            });
        }

        if let Some(clauses) = where_map.get(&info.full_name) {
            for clause in clauses {
                if !generics.iter().any(|param| param.name == clause.param.name) {
                    error(
                        diags,
                        "LUM0522",
                        format!(
                            "where clause references unknown generic `{}`",
                            clause.param.name
                        ),
                        clause.span,
                    );
                    continue;
                }
                let constraints = clause
                    .constraints
                    .iter()
                    .map(|constraint| match constraint {
                        WhereConstraint::Type(ty) => {
                            SemWhereConstraint::Type(resolve_type_ref(ty, &ctx, table, diags))
                        }
                        WhereConstraint::New => SemWhereConstraint::New,
                        WhereConstraint::Struct => SemWhereConstraint::Struct,
                        WhereConstraint::Class => SemWhereConstraint::Class,
                    })
                    .collect();
                info.where_constraints.push(SemWhereClause {
                    param: clause.param.clone(),
                    constraints,
                    span: clause.span,
                });
            }
        }

        table.types[index] = info;
    }
}

fn collect_where_clauses_in_items(
    items: &[Item],
    current_ns: &[Ident],
    file_ns: &[Ident],
    map: &mut HashMap<String, Vec<WhereClause>>,
) {
    for item in items {
        match item {
            Item::Class(class) => {
                map.insert(
                    full_name(current_ns, &class.name.name),
                    class.where_clauses.clone(),
                );
            }
            Item::Struct(value) => {
                map.insert(
                    full_name(current_ns, &value.name.name),
                    value.where_clauses.clone(),
                );
            }
            Item::Namespace(block) => {
                let ns = effective_namespace(&block.path, current_ns, file_ns);
                collect_where_clauses_in_items(&block.items, &ns, file_ns, map);
            }
            Item::Enum(_) | Item::Import(_) => {}
        }
    }
}

fn file_namespaces(file: &SourceFile) -> Vec<Ident> {
    file.namespaces
        .iter()
        .flat_map(|decl| decl.path.iter().cloned())
        .collect()
}

fn effective_namespace(path: &[Ident], current_ns: &[Ident], file_ns: &[Ident]) -> Vec<Ident> {
    let is_absolute = !file_ns.is_empty()
        && path
            .first()
            .is_some_and(|first| first.name == file_ns[0].name);
    if is_absolute {
        return path.to_vec();
    }
    let mut result = current_ns.to_vec();
    result.extend(path.iter().cloned());
    result
}

fn full_name(ns: &[Ident], name: &str) -> String {
    if ns.is_empty() {
        name.to_owned()
    } else {
        format!("{}.{}", joined(ns), name)
    }
}

fn joined(parts: &[Ident]) -> String {
    parts
        .iter()
        .map(|part| part.name.as_str())
        .collect::<Vec<_>>()
        .join(".")
}

fn collect_names_in_items(
    items: &[Item],
    current_ns: &[Ident],
    file_ns: &[Ident],
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
) {
    for item in items {
        match item {
            Item::Class(class) => {
                register_type(TypeDecl::Class(class), current_ns, file_ns, table, diags)
            }
            Item::Struct(value) => {
                register_type(TypeDecl::Struct(value), current_ns, file_ns, table, diags)
            }
            Item::Enum(value) => {
                register_type(TypeDecl::Enum(value), current_ns, file_ns, table, diags)
            }
            Item::Namespace(block) => {
                let ns = effective_namespace(&block.path, current_ns, file_ns);
                collect_names_in_items(&block.items, &ns, file_ns, table, diags);
            }
            Item::Import(_) => {}
        }
    }
}

fn collect_members_in_items(
    items: &[Item],
    current_ns: &[Ident],
    file_ns: &[Ident],
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
    seen: &mut HashSet<String>,
) {
    for item in items {
        match item {
            Item::Class(class) => {
                collect_decl_members(TypeDecl::Class(class), current_ns, table, diags, seen)
            }
            Item::Struct(value) => {
                collect_decl_members(TypeDecl::Struct(value), current_ns, table, diags, seen)
            }
            Item::Enum(value) => {
                collect_decl_members(TypeDecl::Enum(value), current_ns, table, diags, seen)
            }
            Item::Namespace(block) => {
                let ns = effective_namespace(&block.path, current_ns, file_ns);
                collect_members_in_items(&block.items, &ns, file_ns, table, diags, seen);
            }
            Item::Import(_) => {}
        }
    }
}

enum TypeDecl<'a> {
    Class(&'a ClassDecl),
    Struct(&'a StructDecl),
    Enum(&'a EnumDecl),
}

impl TypeDecl<'_> {
    fn name(&self) -> &Ident {
        match self {
            TypeDecl::Class(value) => &value.name,
            TypeDecl::Struct(value) => &value.name,
            TypeDecl::Enum(value) => &value.name,
        }
    }

    fn kind(&self) -> TypeKind {
        match self {
            TypeDecl::Class(value) if value.is_interface => TypeKind::Interface,
            TypeDecl::Class(_) => TypeKind::Class,
            TypeDecl::Struct(_) => TypeKind::Struct,
            TypeDecl::Enum(_) => TypeKind::Enum,
        }
    }

    fn generics(&self) -> Vec<Ident> {
        match self {
            TypeDecl::Class(value) => value.generics.iter().map(|p| p.name.clone()).collect(),
            TypeDecl::Struct(value) => value.generics.iter().map(|p| p.name.clone()).collect(),
            TypeDecl::Enum(_) => Vec::new(),
        }
    }

    fn extends(&self) -> Vec<TypeRef> {
        match self {
            TypeDecl::Class(value) => value.extends.clone(),
            TypeDecl::Struct(_) | TypeDecl::Enum(_) => Vec::new(),
        }
    }

    fn doc(&self) -> Option<DocComment> {
        match self {
            TypeDecl::Class(value) => value.doc.clone(),
            TypeDecl::Struct(value) => value.doc.clone(),
            TypeDecl::Enum(value) => value.doc.clone(),
        }
    }

    fn visibility(&self) -> Visibility {
        match self {
            TypeDecl::Class(value) => value.visibility.clone(),
            TypeDecl::Struct(value) => value.visibility.clone(),
            TypeDecl::Enum(value) => value.visibility.clone(),
        }
    }

    fn span(&self) -> Span {
        match self {
            TypeDecl::Class(value) => value.span,
            TypeDecl::Struct(value) => value.span,
            TypeDecl::Enum(value) => value.span,
        }
    }

    fn members(&self) -> &[ClassMember] {
        match self {
            TypeDecl::Class(value) => &value.members,
            TypeDecl::Struct(value) => &value.members,
            TypeDecl::Enum(_) => &[],
        }
    }

    fn variants(&self) -> Vec<Ident> {
        match self {
            TypeDecl::Enum(value) => value.variants.clone(),
            _ => Vec::new(),
        }
    }

    fn sem_ty(&self, id: TypeId) -> SemTy {
        match self.kind() {
            TypeKind::Class => SemTy::Class(id),
            TypeKind::Struct => SemTy::Struct(id),
            TypeKind::Enum => SemTy::Enum(id),
            TypeKind::Interface => SemTy::Interface(id),
        }
    }
}

fn register_type(
    decl: TypeDecl,
    current_ns: &[Ident],
    file_ns: &[Ident],
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
) {
    let _ = file_ns;
    let full = full_name(current_ns, &decl.name().name);
    if table.name_to_ty.contains_key(&full) {
        error(
            diags,
            "LUM0503",
            format!("duplicate type `{full}`"),
            decl.span(),
        );
        return;
    }

    let id = TypeId(table.types.len() as u32);
    let info = TypeInfo {
        id,
        name: decl.name().clone(),
        full_name: full.clone(),
        kind: decl.kind(),
        parent_ns: current_ns.to_vec(),
        visibility: decl.visibility(),
        generics: decl.generics(),
        extends: decl.extends(),
        members: MemberTable::default(),
        doc: decl.doc(),
        span: decl.span(),
        extends_resolved: Vec::new(),
        where_constraints: Vec::new(),
    };
    insert_namespace_type(&mut table.root, current_ns, id);
    table.types.push(info);
    table.name_to_ty.insert(full, decl.sem_ty(id));
}

fn insert_namespace_type(root: &mut NamespaceNode, ns: &[Ident], id: TypeId) {
    let mut node = root;
    for part in ns {
        node = node
            .children
            .entry(part.name.clone())
            .or_insert_with(|| NamespaceNode::new(part.name.clone()));
    }
    node.types.push(id);
}

fn collect_decl_members(
    decl: TypeDecl,
    current_ns: &[Ident],
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
    seen: &mut HashSet<String>,
) {
    let full = full_name(current_ns, &decl.name().name);
    if !seen.insert(full.clone()) {
        return;
    }
    let Some(id) = table.user_type_id(&full) else {
        return;
    };
    let mut info = table.types[id.0 as usize].clone();
    let generics: Vec<Ident> = info.generics.clone();
    let ctx = ResolveCtx {
        current_ns: &info.parent_ns,
        current_generics: &generics,
    };

    for member in decl.members() {
        match member {
            ClassMember::Field(field) => {
                let ty = resolve_type_ref(&field.ty, &ctx, table, diags);
                info.members
                    .fields
                    .entry(field.name.name.clone())
                    .or_insert_with(|| crate::table::FieldInfo {
                        declaring_ty: id,
                        name: field.name.clone(),
                        ty,
                        is_static: field.is_static,
                        visibility: field.visibility.clone(),
                        span: field.span,
                    });
            }
            ClassMember::Const(value) => {
                let ty = value
                    .ty
                    .as_ref()
                    .map(|ty| resolve_type_ref(ty, &ctx, table, diags));
                info.members
                    .consts
                    .entry(value.name.name.clone())
                    .or_insert_with(|| crate::table::ConstInfo {
                        declaring_ty: id,
                        name: value.name.clone(),
                        ty,
                        visibility: value.visibility.clone(),
                        span: value.span,
                    });
            }
            ClassMember::Method(method) => {
                let params = method
                    .params
                    .iter()
                    .map(|param| {
                        (
                            param.name.clone(),
                            resolve_type_ref(&param.ty, &ctx, table, diags),
                        )
                    })
                    .collect::<Vec<_>>();
                let ret = method
                    .return_type
                    .as_ref()
                    .map(|ty| resolve_type_ref(ty, &ctx, table, diags))
                    .unwrap_or(SemTy::Void);
                let explicit_interface = method
                    .explicit_interface
                    .as_ref()
                    .map(|ty| resolve_type_ref(ty, &ctx, table, diags));
                let key = method_key(&method.name);
                let bucket = info.members.methods.entry(key).or_default();
                let param_types: Vec<SemTy> = params.iter().map(|(_, ty)| ty.clone()).collect();
                let has_error = param_types.iter().any(|ty| ty.is_error());
                if !has_error
                    && bucket.iter().any(|existing| {
                        existing
                            .params
                            .iter()
                            .map(|(_, ty)| ty.clone())
                            .collect::<Vec<_>>()
                            == param_types
                    })
                {
                    error(
                        diags,
                        "LUM0504",
                        format!("duplicate method overload `{}`", method.name_debug()),
                        method.span,
                    );
                }
                bucket.push(crate::table::MethodInfo {
                    declaring_ty: id,
                    name: method.name.clone(),
                    is_static: method.is_static,
                    is_extern: method.is_extern,
                    is_async: method.is_async,
                    params,
                    ret,
                    generics: method.generics.iter().map(|p| p.name.clone()).collect(),
                    visibility: method.visibility.clone(),
                    explicit_interface,
                    has_body: method.body.is_some(),
                    span: method.span,
                });
            }
            ClassMember::Property(property) => {
                let ty = resolve_type_ref(&property.ty, &ctx, table, diags);
                info.members
                    .properties
                    .entry(property.name.name.clone())
                    .or_insert_with(|| crate::table::PropertyInfo {
                        declaring_ty: id,
                        name: property.name.clone(),
                        ty,
                        has_getter: property.getter.is_some(),
                        has_setter: property.setter.is_some(),
                        visibility: property.visibility.clone(),
                        span: property.span,
                    });
            }
        }
    }

    let variants = decl.variants();
    if !variants.is_empty() {
        info.members.enums = variants;
    }
    table.types[id.0 as usize] = info;
}

trait MethodDebug {
    fn name_debug(&self) -> String;
}

impl MethodDebug for lumina_ast::MethodDecl {
    fn name_debug(&self) -> String {
        method_key(&self.name)
    }
}

fn method_key(name: &MethodName) -> String {
    match name {
        MethodName::Named(ident) => format!("Named({})", ident.name),
        other => format!("{other:?}"),
    }
}

fn error(diags: &mut Vec<Diagnostic>, code: &'static str, message: impl Into<String>, span: Span) {
    let message = message.into();
    diags.push(Diagnostic {
        code,
        severity: Severity::Error,
        message: message.clone(),
        span,
        labels: vec![Label { span, message }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    });
}
