use std::collections::{HashMap, HashSet};

use lumina_ast::{
    Annotation, AnnotationArg, ClassDecl, ClassMember, DocComment, EnumDecl, Expr, Ident, Item,
    MethodName, SourceFile, StructDecl, TypeRef, Visibility, WhereClause, WhereConstraint,
};
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::resolve::{resolve_type_ref, ResolveCtx};
use crate::table::{
    FlatMethod, MemberTable, NamespaceNode, ResolvedExtend, SemWhereClause, SemWhereConstraint,
    SymbolTable, TypeInfo, TypeKind,
};
use crate::ty::{SemTy, TypeId};

/// Returns whether `annotations` contains `@LuminaStd`.
pub fn has_lumina_std(annotations: &[Annotation]) -> bool {
    annotations.iter().any(|annotation| {
        annotation
            .name
            .segments
            .last()
            .is_some_and(|segment| segment.name == "LuminaStd")
    })
}

/// Pass 1: registers type names and assigns type identifiers.
///
/// With `skip_lumina_std`, declarations annotated `@LuminaStd` are ignored, so
/// user code cannot displace or duplicate the standard-library version.
pub fn collect_type_names(
    file: &SourceFile,
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
    skip_lumina_std: bool,
) {
    let file_ns = file_namespaces(file);
    collect_names_in_items(
        &file.items,
        &file_ns,
        &file_ns,
        table,
        diags,
        skip_lumina_std,
    );
}

/// Pass 2: collects members and resolves their type references.
///
/// Declarations annotated `@LuminaStd` are skipped when `skip_lumina_std` is
/// set, mirroring [`collect_type_names`].
pub fn collect_members(
    file: &SourceFile,
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
    skip_lumina_std: bool,
) {
    let file_ns = file_namespaces(file);
    let mut seen = HashSet::new();
    let mut field_counter = 0u32;
    let mut const_exprs = HashMap::new();
    collect_members_in_items(
        &file.items,
        &file_ns,
        &file_ns,
        table,
        diags,
        &mut seen,
        &mut field_counter,
        &mut const_exprs,
        skip_lumina_std,
    );
    evaluate_collected_consts(table, const_exprs);
}

/// Resolves base types and generic where clauses collected in Phase 1.
///
/// Every source file that contributed types to `table` must be passed, so
/// `where` clauses of imported files are applied too.
pub fn resolve_extends_and_constraints(
    files: &[&SourceFile],
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
) {
    let mut where_map = HashMap::new();
    for file in files {
        let file_ns = file_namespaces(file);
        collect_where_clauses_in_items(&file.items, &file_ns, &file_ns, &mut where_map);
    }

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

/// Returns the name passed to the member's `@host("...")` annotation, if any.
fn host_fn_name(annotations: &[Annotation]) -> Option<String> {
    annotations
        .iter()
        .find(|annotation| {
            annotation
                .name
                .segments
                .last()
                .is_some_and(|segment| segment.name == "host")
        })
        .and_then(|annotation| annotation.args.first())
        .and_then(|arg| match arg {
            AnnotationArg::Positional(Expr::String(value)) => Some(value.raw.clone()),
            _ => None,
        })
}

/// Returns the library name passed to an `@import("...")` annotation.
fn import_dll(annotations: &[Annotation]) -> Option<String> {
    annotations
        .iter()
        .find(|annotation| {
            annotation
                .name
                .segments
                .last()
                .is_some_and(|segment| segment.name == "import")
        })
        .and_then(|annotation| annotation.args.first())
        .and_then(|arg| match arg {
            AnnotationArg::Positional(Expr::String(value)) => Some(value.raw.clone()),
            _ => None,
        })
}

/// Returns whether `ty` can be marshalled by the dynamic FFI runtime.
fn is_ffi_supported_type(ty: &SemTy, table: &SymbolTable) -> bool {
    match ty {
        SemTy::Bool
        | SemTy::Int
        | SemTy::Long
        | SemTy::Float
        | SemTy::Double
        | SemTy::Char
        | SemTy::String
        // Resolution errors are already reported by `resolve_type_ref`.
        | SemTy::Error => true,
        SemTy::Class(id) | SemTy::Struct(id) => table
            .types
            .get(id.0 as usize)
            .is_some_and(|info| info.full_name == "System.IntPtr" || info.name.name == "IntPtr"),
        _ => false,
    }
}

/// Returns the encoding passed to `@marshal(encoding: "...")`.
fn marshal_encoding(annotations: &[Annotation]) -> Option<String> {
    annotations
        .iter()
        .find(|annotation| {
            annotation
                .name
                .segments
                .last()
                .is_some_and(|segment| segment.name == "marshal")
        })
        .and_then(|annotation| {
            annotation.args.iter().find_map(|arg| match arg {
                AnnotationArg::Named {
                    name,
                    value: Expr::String(text),
                } if name.name == "encoding" => Some(text.raw.clone()),
                _ => None,
            })
        })
}

fn collect_names_in_items(
    items: &[Item],
    current_ns: &[Ident],
    file_ns: &[Ident],
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
    skip_lumina_std: bool,
) {
    for item in items {
        let decl = match item {
            Item::Class(class) => TypeDecl::Class(class),
            Item::Struct(value) => TypeDecl::Struct(value),
            Item::Enum(value) => TypeDecl::Enum(value),
            Item::Namespace(block) => {
                let ns = effective_namespace(&block.path, current_ns, file_ns);
                collect_names_in_items(&block.items, &ns, file_ns, table, diags, skip_lumina_std);
                continue;
            }
            Item::Import(_) => continue,
        };
        if skip_lumina_std && has_lumina_std(decl.annotations()) {
            continue;
        }
        register_type(decl, current_ns, file_ns, table, diags);
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_members_in_items(
    items: &[Item],
    current_ns: &[Ident],
    file_ns: &[Ident],
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
    seen: &mut HashSet<String>,
    field_counter: &mut u32,
    const_exprs: &mut HashMap<String, Expr>,
    skip_lumina_std: bool,
) {
    for item in items {
        let decl = match item {
            Item::Class(class) => TypeDecl::Class(class),
            Item::Struct(value) => TypeDecl::Struct(value),
            Item::Enum(value) => TypeDecl::Enum(value),
            Item::Namespace(block) => {
                let ns = effective_namespace(&block.path, current_ns, file_ns);
                collect_members_in_items(
                    &block.items,
                    &ns,
                    file_ns,
                    table,
                    diags,
                    seen,
                    field_counter,
                    const_exprs,
                    skip_lumina_std,
                );
                continue;
            }
            Item::Import(_) => continue,
        };
        if skip_lumina_std && has_lumina_std(decl.annotations()) {
            continue;
        }
        collect_decl_members(
            decl,
            current_ns,
            table,
            diags,
            seen,
            field_counter,
            const_exprs,
        );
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

    fn annotations(&self) -> &[Annotation] {
        match self {
            TypeDecl::Class(value) => &value.annotations,
            TypeDecl::Struct(value) => &value.annotations,
            TypeDecl::Enum(value) => &value.annotations,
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
    let sem_ty = decl.sem_ty(id);
    // Register both the fully qualified name and the short name. Code inside
    // a namespace refers to sibling types by short name (`P.counter`), so the
    // short alias must resolve for `expr_as_ty_id` / `check_path_expr`.
    // Never overwrite an existing binding (e.g. a built-in or another type).
    table
        .name_to_ty
        .entry(decl.name().name.clone())
        .or_insert_with(|| sem_ty.clone());
    table.name_to_ty.insert(full, sem_ty);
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

fn evaluate_collected_consts(table: &mut SymbolTable, exprs: HashMap<String, Expr>) {
    let mut pending = Vec::new();
    for (key, expr) in exprs {
        let Some((full_name, const_name)) = key.split_once("::") else {
            continue;
        };
        let Some(id) = table.user_type_id(full_name) else {
            continue;
        };
        pending.push((id, const_name.to_owned(), expr));
    }

    while !pending.is_empty() {
        let mut remaining = Vec::new();
        let mut progressed = false;
        for (id, name, expr) in pending {
            let value = crate::const_eval::eval_const_expr(&expr, table, id);
            if value.is_some() {
                progressed = true;
            }
            if let Some(info) = table.types.get_mut(id.0 as usize) {
                if let Some(constant) = info.members.consts.get_mut(&name) {
                    constant.value = value.clone();
                }
            }
            if value.is_none() {
                remaining.push((id, name, expr));
            }
        }
        pending = remaining;
        if !progressed {
            break;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_decl_members(
    decl: TypeDecl,
    current_ns: &[Ident],
    table: &mut SymbolTable,
    diags: &mut Vec<Diagnostic>,
    seen: &mut HashSet<String>,
    field_counter: &mut u32,
    const_exprs: &mut HashMap<String, Expr>,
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
                let field_idx = info
                    .members
                    .fields
                    .get(&field.name.name)
                    .map(|item| item.global_field_idx)
                    .unwrap_or_else(|| {
                        let index = *field_counter;
                        *field_counter += 1;
                        index
                    });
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
                        global_field_idx: field_idx,
                    });
            }
            ClassMember::Const(value) => {
                let ty = value
                    .ty
                    .as_ref()
                    .map(|ty| resolve_type_ref(ty, &ctx, table, diags));
                const_exprs.insert(format!("{full}::{}", value.name.name), value.value.clone());
                info.members
                    .consts
                    .entry(value.name.name.clone())
                    .or_insert_with(|| crate::table::ConstInfo {
                        declaring_ty: id,
                        name: value.name.clone(),
                        ty,
                        visibility: value.visibility.clone(),
                        span: value.span,
                        value: None,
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
                let dll_name = import_dll(&method.annotations);
                let host_name = host_fn_name(&method.annotations);
                // `@import` extern functions are C functions with no `this`;
                // `@host` extern methods may still be instance methods.
                let is_static = method.is_static || dll_name.is_some();
                if method.is_extern && dll_name.is_none() && host_name.is_none() {
                    error(
                        diags,
                        "LUM0706",
                        "extern fn requires an @import(\"library.dll\") annotation",
                        method.span,
                    );
                }
                let extern_name = if method.is_extern {
                    match &method.name {
                        MethodName::Named(ident) => Some(ident.name.clone()),
                        _ => None,
                    }
                } else {
                    None
                };
                if dll_name.is_some() {
                    for (_, ty) in &params {
                        if !is_ffi_supported_type(ty, table) {
                            error(
                                diags,
                                "LUM0707",
                                format!("unsupported extern fn parameter type `{ty:?}`"),
                                method.span,
                            );
                        }
                    }
                    if ret != SemTy::Void && !is_ffi_supported_type(&ret, table) {
                        error(
                            diags,
                            "LUM0707",
                            format!("unsupported extern fn return type `{ret:?}`"),
                            method.span,
                        );
                    }
                }
                let index_in_type = bucket.len();
                let flat_index = table.flat_methods.len() as u32;
                table.flat_methods.push(FlatMethod {
                    declaring_ty: id,
                    name: method_flat_name(&method.name),
                    index_in_type,
                });
                // `@implicit static fn FromX(v: X) -> Target` registers a
                // user-defined conversion from X to Target.
                if method.annotations.iter().any(|annotation| {
                    annotation
                        .name
                        .segments
                        .first()
                        .is_some_and(|segment| segment.name == "implicit")
                }) && param_types.len() == 1
                    && !has_error
                    && !ret.is_error()
                {
                    table
                        .implicit_conversions
                        .insert((param_types[0].clone(), ret.clone()), flat_index);
                }
                bucket.push(crate::table::MethodInfo {
                    declaring_ty: id,
                    flat_index,
                    name: method.name.clone(),
                    is_static,
                    is_extern: method.is_extern,
                    is_async: method.is_async,
                    params,
                    ret,
                    generics: method.generics.iter().map(|p| p.name.clone()).collect(),
                    visibility: method.visibility.clone(),
                    explicit_interface,
                    has_body: method.body.is_some(),
                    span: method.span,
                    host_fn_idx: None,
                    host_fn_name: host_name,
                    import_dll: dll_name,
                    extern_name,
                    marshal_encoding: marshal_encoding(&method.annotations),
                    doc: method.doc.clone(),
                });
            }
            ClassMember::Property(property) => {
                let ty = resolve_type_ref(&property.ty, &ctx, table, diags);
                let auto = property.initializer.is_some()
                    || (property.getter.is_none() && property.setter.is_none());
                let mut getter_flat_index = None;
                let mut setter_flat_index = None;
                let mut backing_field_idx = None;

                if auto {
                    let field_idx = *field_counter;
                    *field_counter += 1;
                    backing_field_idx = Some(field_idx);
                    let backing_name = format!("__prop_{}_backing", property.name.name);
                    info.members.fields.insert(
                        backing_name.clone(),
                        crate::table::FieldInfo {
                            declaring_ty: id,
                            name: Ident {
                                name: backing_name,
                                span: property.span,
                            },
                            ty: ty.clone(),
                            is_static: property.is_static,
                            visibility: lumina_ast::Visibility::Private,
                            span: property.span,
                            global_field_idx: field_idx,
                        },
                    );
                }

                if property.getter.is_some() || auto {
                    let ident = Ident {
                        name: format!("get_{}", property.name.name),
                        span: property.span,
                    };
                    let flat = table.flat_methods.len() as u32;
                    let index_in_type = info
                        .members
                        .methods
                        .entry(method_key(&MethodName::Named(ident.clone())))
                        .or_default()
                        .len();
                    table.flat_methods.push(FlatMethod {
                        declaring_ty: id,
                        name: ident.name.clone(),
                        index_in_type,
                    });
                    info.members
                        .methods
                        .get_mut(&method_key(&MethodName::Named(ident.clone())))
                        .unwrap()
                        .push(crate::table::MethodInfo {
                            declaring_ty: id,
                            flat_index: flat,
                            name: MethodName::Named(ident),
                            is_static: property.is_static,
                            is_extern: false,
                            is_async: false,
                            params: Vec::new(),
                            ret: ty.clone(),
                            generics: Vec::new(),
                            visibility: property.visibility.clone(),
                            explicit_interface: None,
                            has_body: true,
                            span: property.span,
                            host_fn_idx: None,
                            host_fn_name: host_fn_name(&property.annotations),
                            import_dll: None,
                            extern_name: None,
                            marshal_encoding: None,
                            doc: property.doc.clone(),
                        });
                    getter_flat_index = Some(flat);
                }

                if property.setter.is_some() || auto {
                    let ident = Ident {
                        name: format!("set_{}", property.name.name),
                        span: property.span,
                    };
                    let flat = table.flat_methods.len() as u32;
                    let index_in_type = info
                        .members
                        .methods
                        .entry(method_key(&MethodName::Named(ident.clone())))
                        .or_default()
                        .len();
                    table.flat_methods.push(FlatMethod {
                        declaring_ty: id,
                        name: ident.name.clone(),
                        index_in_type,
                    });
                    let param = lumina_ast::Param {
                        name: Ident {
                            name: "value".to_owned(),
                            span: property.span,
                        },
                        ty: property.ty.clone(),
                        span: property.span,
                    };
                    info.members
                        .methods
                        .get_mut(&method_key(&MethodName::Named(ident.clone())))
                        .unwrap()
                        .push(crate::table::MethodInfo {
                            declaring_ty: id,
                            flat_index: flat,
                            name: MethodName::Named(ident),
                            is_static: property.is_static,
                            is_extern: false,
                            is_async: false,
                            params: vec![(param.name, ty.clone())],
                            ret: SemTy::Void,
                            generics: Vec::new(),
                            visibility: property.visibility.clone(),
                            explicit_interface: None,
                            has_body: true,
                            span: property.span,
                            host_fn_idx: None,
                            host_fn_name: host_fn_name(&property.annotations),
                            import_dll: None,
                            extern_name: None,
                            marshal_encoding: None,
                            doc: property.doc.clone(),
                        });
                    setter_flat_index = Some(flat);
                }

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
                        getter_flat_index,
                        setter_flat_index,
                        backing_field_idx,
                        is_static: property.is_static,
                        doc: property.doc.clone(),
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

fn method_flat_name(name: &MethodName) -> String {
    match name {
        MethodName::Named(ident) => ident.name.clone(),
        MethodName::Constructor => "_init".to_owned(),
        MethodName::Destructor => "_destroy".to_owned(),
        MethodName::Operator(op) => format!("{op:?}"),
    }
}

fn error(diags: &mut Vec<Diagnostic>, code: &'static str, message: impl Into<String>, span: Span) {
    let message = message.into();
    diags.push(Diagnostic {
        code,
        severity: Severity::Error,
        message: message.clone(),
        message_key: Some(format!("{code}.message")),
        message_args: Default::default(),
        span,
        labels: vec![Label { span, message, message_key: Some(format!("{code}.message")), message_args: Default::default() }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    });
}
