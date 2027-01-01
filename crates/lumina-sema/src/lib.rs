//! Semantic analysis: declarations, inheritance, interfaces, generics, bodies and reachability.

mod collect;
mod const_eval;
mod convert;
mod doc;
mod generics_check;
mod inheritance;
mod interface_check;
mod overload;
mod reachability;
mod resolve;
mod scope;
mod table;
mod termination;
mod ty;
mod ty_check;
mod visibility;

// Kept as a workspace dependency for the lexer-based test helpers.
use lumina_lexer as _;

pub use collect::{
    collect_members, collect_type_names, has_lumina_std, resolve_extends_and_constraints,
};
pub use const_eval::eval_const_expr;
pub use convert::{is_implicitly_convertible, numeric_promote};
pub use doc::{
    extract_docs, extract_docs_with_diags, parse_doc_comment, DocParsed, FileDoc, MemberDoc,
    MemberKind as DocMemberKind, TypeDoc,
};
pub use generics_check::check_generic_constraints;
pub use inheritance::{
    check_extends_wellformedness, check_inheritance_cycles, is_ancestor_or_self,
};
pub use interface_check::{
    check_interface_implementation, collect_class_methods, collect_class_properties,
};
pub use overload::{conversion_cost, resolve_overload, OverloadResolution};
pub use reachability::check_reachability;
pub use resolve::{resolve_type_ref, ResolveCtx};
pub use scope::ScopeStack;
pub use table::{
    ConstInfo, ConstValue, FieldInfo, FlatMethod, MemberHandle, MemberKind, MemberTable,
    MethodHandle, MethodInfo, NamespaceNode, PropertyInfo, ResolvedExtend, SemWhereClause,
    SemWhereConstraint, SymbolTable, TypeInfo, TypeKind,
};
pub use termination::{block_terminates, stmt_terminates};
pub use ty::{SemTy, TypeId};
pub use ty_check::{check_all_bodies, FnCtx};
pub use visibility::{is_member_visible, report_inaccessible};

use std::collections::HashMap;

use lumina_ast::{Annotation, Item, SourceFile};
use lumina_diag::{Diagnostic, Severity, SourceMap, Span};

/// Metadata for one host function, expressed without LIR types.
#[derive(Debug, Clone)]
pub struct HostFnInfo {
    /// Diagnostic name such as `Console.WriteLine`.
    pub name: String,
    /// Number of consumed stack arguments, including `this` for instance methods.
    pub arg_count: u16,
    /// Whether a return value is pushed onto the operand stack.
    pub returns_value: bool,
}

/// Runtime representation hint for an injected built-in collection type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinKind {
    /// Backed by a boxed value array.
    List,
    /// Backed by a linear key-value vector.
    Map,
    /// Backed by a key-value vector with null values.
    Set,
    /// FIFO queue backed by an array.
    Queue,
    /// LIFO stack backed by an array.
    Stack,
}

/// Metadata describing an injected standard library for the lowering stage.
#[derive(Debug, Clone)]
pub struct StdlibInfo {
    /// Host function metadata indexed by `host_fn_idx`.
    pub host_fns: Vec<HostFnInfo>,
    /// Mapping from semantic flat method index to `host_fn_idx`.
    pub method_host_idx: HashMap<u32, u32>,
    /// Mapping from injected type id to its built-in collection kind.
    pub type_builtin_kind: HashMap<u32, BuiltinKind>,
    /// Number of injected types; they occupy `table.types[..type_count]`.
    pub type_count: usize,
}

impl StdlibInfo {
    /// Builds host metadata by scanning the injected prefix of `table`.
    pub fn from_table(table: &SymbolTable, builtin_count: usize) -> Self {
        let mut host_fns: Vec<HostFnInfo> = Vec::new();
        let mut method_host_idx = HashMap::new();
        let mut type_builtin_kind = HashMap::new();
        for info in table.types.iter().take(builtin_count) {
            let kind = match info.full_name.as_str() {
                "Lumina.Generic.List" => Some(BuiltinKind::List),
                "Lumina.Generic.Map" => Some(BuiltinKind::Map),
                "Lumina.Generic.Set" => Some(BuiltinKind::Set),
                "Lumina.Generic.Queue" => Some(BuiltinKind::Queue),
                "Lumina.Generic.Stack" => Some(BuiltinKind::Stack),
                _ => None,
            };
            if let Some(kind) = kind {
                type_builtin_kind.insert(info.id.0, kind);
            }
            for methods in info.members.methods.values() {
                for method in methods {
                    let Some(host_idx) = method.host_fn_idx else {
                        continue;
                    };
                    let slot = host_idx as usize;
                    if host_fns.len() <= slot {
                        host_fns.resize_with(slot + 1, || HostFnInfo {
                            name: String::new(),
                            arg_count: 0,
                            returns_value: false,
                        });
                    }
                    let label = match &method.name {
                        lumina_ast::MethodName::Named(ident) => ident.name.clone(),
                        other => format!("{other:?}"),
                    };
                    let short = info
                        .full_name
                        .strip_prefix("System.")
                        .unwrap_or(&info.full_name);
                    host_fns[slot] = HostFnInfo {
                        name: format!("{short}.{label}"),
                        arg_count: method.params.len() as u16 + u16::from(!method.is_static),
                        returns_value: method.ret != SemTy::Void,
                    };
                    method_host_idx.insert(method.flat_index, host_idx);
                }
            }
        }
        Self {
            host_fns,
            method_host_idx,
            type_builtin_kind,
            type_count: builtin_count,
        }
    }
}

/// Result of Phase 1 semantic analysis.
#[derive(Debug, Clone)]
pub struct AnalysisResult {
    /// Collected symbol table.
    pub table: SymbolTable,
    /// All diagnostics produced during analysis.
    pub diags: Vec<Diagnostic>,
    /// Method selected at each successfully resolved call site.
    pub resolved_calls: HashMap<Span, MethodHandle>,
    /// Field selected at each successfully resolved field access.
    pub resolved_members: HashMap<Span, MemberHandle>,
    /// Constant value at each successfully resolved constant reference.
    pub resolved_consts: HashMap<Span, ConstValue>,
    /// Inferred type of each checked expression.
    pub expr_types: HashMap<Span, SemTy>,
    /// Method selected at each method-reference expression.
    pub resolved_method_refs: HashMap<Span, MethodHandle>,
    /// Injected standard library metadata, when builtins were supplied.
    pub stdlib: Option<StdlibInfo>,
}

/// Callback that injects built-in types and methods into an analysis table.
///
/// Implementations (such as `lumina-stdlib`) register the injected symbols in
/// `table` and may add their declaration sources to `sm` so diagnostics and
/// editors can refer to them. Pass one to [`analyze`] to make built-ins visible
/// to user code.
pub type BuiltinInjector = fn(&mut SymbolTable, &mut SourceMap, &mut Vec<Diagnostic>);

/// Applies import declarations that change type visibility.
///
/// Recognizes `Lumina.Generic`, `System.Collections.Generic` (collections),
/// `IO` (IO.File/Dir/Path short names), `Text` and `Time`. Repeated imports
/// are idempotent.
pub fn collect_imports(file: &SourceFile, table: &mut SymbolTable) {
    let expose = |table: &mut SymbolTable, short: &str, full: &str| {
        if !table.name_to_ty.contains_key(short) {
            if let Some(ty) = table.name_to_ty.get(full).cloned() {
                table.name_to_ty.insert(short.to_owned(), ty);
            }
        }
    };
    for import in &file.imports {
        let module = match import {
            lumina_ast::ImportDecl::Import { path, .. } => path,
            lumina_ast::ImportDecl::From { module, .. } => module,
        };
        let segments: Vec<&str> = module.iter().map(|ident| ident.name.as_str()).collect();
        match segments.as_slice() {
            ["Lumina", "Generic"] | ["System", "Collections", "Generic"] => {
                for short in ["List", "Map", "Set", "Queue", "Stack"] {
                    expose(table, short, &format!("Lumina.Generic.{short}"));
                }
                if segments.len() == 3 {
                    expose(table, "Dictionary", "Lumina.Generic.Map");
                }
            }
            ["IO"] => {
                for short in ["File", "Dir", "Path"] {
                    expose(table, short, &format!("IO.{short}"));
                }
            }
            ["Text"] => expose(table, "Text", "Text"),
            ["Time"] => {
                expose(table, "Time", "Time");
                expose(table, "Stopwatch", "Time.Stopwatch");
            }
            [short] => {
                // Ergonomic single-name imports: `import List;` etc. map to the
                // injected collection under its Lumina.Generic full name.
                match *short {
                    "List" | "Map" | "Set" | "Queue" | "Stack" => {
                        expose(table, short, &format!("Lumina.Generic.{short}"));
                    }
                    "Dictionary" => expose(table, "Dictionary", "Lumina.Generic.Map"),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// Emits one `LUM0705` warning per `@LuminaStd` type declared in `file`.
///
/// Annotated types are skipped during collection, so the annotation must be
/// reserved for standard-library sources; user code that writes it would
/// silently lose the declaration.
fn warn_lumina_std(file: &SourceFile, diags: &mut Vec<Diagnostic>) {
    for annotation in lumina_std_annotations(&file.items) {
        diags.push(Diagnostic {
            code: "LUM0705",
            severity: Severity::Warning,
            message: "@LuminaStd marks a type as part of the standard library; it is \
                      not compiled in user code. Use `lumina build --build-std` to \
                      compile stdlib sources."
                .to_owned(),
            message_key: None,
            message_args: Default::default(),
            span: annotation.span,
            labels: Vec::new(),
            notes: Vec::new(),
            suggestions: Vec::new(),
        });
    }
}

/// Collects the `@LuminaStd` annotations attached to type declarations.
fn lumina_std_annotations(items: &[Item]) -> Vec<&Annotation> {
    let mut found = Vec::new();
    for item in items {
        let annotations = match item {
            Item::Class(value) => &value.annotations,
            Item::Struct(value) => &value.annotations,
            Item::Enum(value) => &value.annotations,
            Item::Namespace(block) => {
                found.extend(lumina_std_annotations(&block.items));
                continue;
            }
            Item::Import(_) => continue,
        };
        found.extend(
            annotations
                .iter()
                .filter(|annotation| has_lumina_std(std::slice::from_ref(annotation))),
        );
    }
    found
}

/// Analyzes declaration-level semantics of `file`.
///
/// When `inject_builtins` is `Some`, built-in types are registered before user
/// types are collected, so user `TypeId`s start after the injected ones. The
/// injector may append the declaration sources it registers to `sm`.
pub fn analyze(
    file: &SourceFile,
    sm: &mut SourceMap,
    inject_builtins: Option<BuiltinInjector>,
) -> AnalysisResult {
    analyze_files(file, &[], sm, inject_builtins)
}

/// Analyzes `main_file` and makes the declarations of `dependencies` visible.
///
/// Dependencies are collected only: their types, members, base types and
/// `where` clauses enter the symbol table, but their bodies are not checked
/// and diagnostics are limited to `main_file`'s declarations. This is what the
/// language server needs to resolve symbols imported from other `.lu` files.
pub fn analyze_files(
    main_file: &SourceFile,
    dependencies: &[&SourceFile],
    sm: &mut SourceMap,
    inject_builtins: Option<BuiltinInjector>,
) -> AnalysisResult {
    let mut table = SymbolTable::new();
    let mut diags = Vec::new();

    let builtin_count = if let Some(inject) = inject_builtins {
        inject(&mut table, sm, &mut diags);
        table.types.len()
    } else {
        0
    };

    collect_imports(main_file, &mut table);
    collect_type_names(main_file, &mut table, &mut diags, true);
    for file in dependencies {
        collect_type_names(file, &mut table, &mut diags, true);
    }
    collect_members(main_file, &mut table, &mut diags, true);
    for file in dependencies {
        collect_members(file, &mut table, &mut diags, true);
    }
    warn_lumina_std(main_file, &mut diags);

    let mut sources: Vec<&SourceFile> = Vec::with_capacity(dependencies.len() + 1);
    sources.push(main_file);
    sources.extend(dependencies.iter().copied());
    resolve_extends_and_constraints(&sources, &mut table, &mut diags);

    check_inheritance_cycles(&table, &mut diags);
    check_extends_wellformedness(&table, &mut diags);
    check_interface_implementation(&table, &mut diags);
    check_generic_constraints(&table, &mut diags);
    let mut resolved_calls = HashMap::new();
    let mut resolved_members = HashMap::new();
    let mut resolved_consts = HashMap::new();
    let mut expr_types = HashMap::new();
    let mut resolved_method_refs = HashMap::new();
    check_all_bodies(
        main_file,
        &table,
        &mut diags,
        &mut resolved_calls,
        &mut resolved_members,
        &mut resolved_consts,
        &mut expr_types,
        &mut resolved_method_refs,
    );
    check_reachability(main_file, &table, &mut diags);

    let stdlib = (builtin_count > 0).then(|| StdlibInfo::from_table(&table, builtin_count));
    AnalysisResult {
        table,
        diags,
        resolved_calls,
        resolved_members,
        resolved_consts,
        expr_types,
        resolved_method_refs,
        stdlib,
    }
}
