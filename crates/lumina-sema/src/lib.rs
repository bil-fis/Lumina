//! Semantic analysis: declarations, inheritance, interfaces, generics, bodies and reachability.

mod collect;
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

pub use collect::{collect_members, collect_type_names, resolve_extends_and_constraints};
pub use convert::{is_implicitly_convertible, numeric_promote};
pub use doc::{
    extract_docs, extract_docs_with_diags, DocParsed, FileDoc, MemberDoc, MemberKind, TypeDoc,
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
    ConstInfo, FieldInfo, MemberTable, MethodInfo, NamespaceNode, PropertyInfo, ResolvedExtend,
    SemWhereClause, SemWhereConstraint, SymbolTable, TypeInfo, TypeKind,
};
pub use termination::{block_terminates, stmt_terminates};
pub use ty::{SemTy, TypeId};
pub use ty_check::{check_all_bodies, FnCtx};
pub use visibility::{is_member_visible, report_inaccessible};

use lumina_ast::SourceFile;
use lumina_diag::{Diagnostic, SourceMap};

/// Result of Phase 1 semantic analysis.
#[derive(Debug, Clone)]
pub struct AnalysisResult {
    /// Collected symbol table.
    pub table: SymbolTable,
    /// All diagnostics produced during analysis.
    pub diags: Vec<Diagnostic>,
}

/// Analyzes declaration-level semantics of `file`.
pub fn analyze(file: &SourceFile, sm: &SourceMap) -> AnalysisResult {
    let _ = sm;
    let mut table = SymbolTable::new();
    let mut diags = Vec::new();

    collect_type_names(file, &mut table, &mut diags);
    collect_members(file, &mut table, &mut diags);
    resolve_extends_and_constraints(file, &mut table, &mut diags);
    check_inheritance_cycles(&table, &mut diags);
    check_extends_wellformedness(&table, &mut diags);
    check_interface_implementation(&table, &mut diags);
    check_generic_constraints(&table, &mut diags);
    check_all_bodies(file, &table, &mut diags);
    check_reachability(file, &table, &mut diags);

    AnalysisResult { table, diags }
}
