use lumina_ast::{
    ClassDecl, ClassMember, DocComment, EnumDecl, Ident, Item, MethodName, SourceFile, StructDecl,
};
use lumina_diag::{Diagnostic, Label, Severity, Span};

use crate::table::SymbolTable;

/// Parsed contents of a documentation comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocParsed {
    /// Summary text.
    pub summary: String,
    /// Documented parameters.
    pub params: Vec<(String, String)>,
    /// Documented return value.
    pub returns: Option<String>,
    /// Documented exceptions.
    pub throws: Vec<(String, String)>,
    /// Documented examples.
    pub examples: Vec<String>,
    /// Deprecation note.
    pub deprecated: Option<String>,
    /// Source range of the original comment.
    pub span: Span,
}

/// Documentation extracted from one source file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDoc {
    /// Documented types in source order.
    pub types: Vec<TypeDoc>,
}

/// Documentation for one type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDoc {
    /// Fully qualified type name.
    pub full_name: String,
    /// Parsed type documentation.
    pub doc: Option<DocParsed>,
    /// Documented members.
    pub members: Vec<MemberDoc>,
}

/// Documentation for one member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberDoc {
    /// Member name.
    pub name: String,
    /// Member category.
    pub kind: MemberKind,
    /// Parsed member documentation.
    pub doc: Option<DocParsed>,
    /// Source range of the declaration.
    pub span: Span,
}

/// Category of a documented member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemberKind {
    /// Instance or static field.
    Field,
    /// Constant.
    Const,
    /// Ordinary method.
    Method,
    /// Constructor.
    Constructor,
    /// Destructor.
    Destructor,
    /// Property.
    Property,
    /// Static constructor.
    StaticCtor,
    /// Operator overload.
    Operator(String),
}

/// Extracts documentation from `file` without collecting malformed-tag warnings.
pub fn extract_docs(file: &SourceFile, table: &SymbolTable) -> FileDoc {
    extract_docs_with_diags(file, table).0
}

/// Extracts documentation from `file` and reports malformed tags as warnings.
pub fn extract_docs_with_diags(
    file: &SourceFile,
    table: &SymbolTable,
) -> (FileDoc, Vec<Diagnostic>) {
    let mut diags = Vec::new();
    let file_ns: Vec<Ident> = file
        .namespaces
        .iter()
        .flat_map(|decl| decl.path.iter().cloned())
        .collect();
    let mut types = Vec::new();
    collect_items_docs(
        &file.items,
        &file_ns,
        &file_ns,
        table,
        &mut types,
        &mut diags,
    );
    (FileDoc { types }, diags)
}

fn collect_items_docs(
    items: &[Item],
    current_ns: &[Ident],
    file_ns: &[Ident],
    table: &SymbolTable,
    types: &mut Vec<TypeDoc>,
    diags: &mut Vec<Diagnostic>,
) {
    for item in items {
        match item {
            Item::Class(class) => types.push(class_doc(class, current_ns, table, diags)),
            Item::Struct(value) => types.push(struct_doc(value, current_ns, table, diags)),
            Item::Enum(value) => types.push(enum_doc(value, current_ns, table, diags)),
            Item::Namespace(block) => {
                let is_absolute = !file_ns.is_empty()
                    && block
                        .path
                        .first()
                        .is_some_and(|first| first.name == file_ns[0].name);
                let ns = if is_absolute {
                    block.path.clone()
                } else {
                    let mut ns = current_ns.to_vec();
                    ns.extend(block.path.iter().cloned());
                    ns
                };
                collect_items_docs(&block.items, &ns, file_ns, table, types, diags);
            }
            Item::Import(_) => {}
        }
    }
}

fn full_type_name(ns: &[Ident], name: &str) -> String {
    if ns.is_empty() {
        name.to_owned()
    } else {
        format!(
            "{}.{}",
            ns.iter()
                .map(|part| part.name.as_str())
                .collect::<Vec<_>>()
                .join("."),
            name
        )
    }
}

fn class_doc(
    class: &ClassDecl,
    ns: &[Ident],
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) -> TypeDoc {
    let full_name = full_type_name(ns, &class.name.name);
    let mut members = Vec::new();
    for member in &class.members {
        collect_member_docs(member, &class.name.name, &mut members, diags);
    }
    TypeDoc {
        full_name: canonical_name(table, &full_name),
        doc: class.doc.as_ref().map(|doc| parse_doc(doc, diags)),
        members,
    }
}

fn struct_doc(
    value: &StructDecl,
    ns: &[Ident],
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) -> TypeDoc {
    let full_name = full_type_name(ns, &value.name.name);
    let mut members = Vec::new();
    for member in &value.members {
        collect_member_docs(member, &value.name.name, &mut members, diags);
    }
    TypeDoc {
        full_name: canonical_name(table, &full_name),
        doc: value.doc.as_ref().map(|doc| parse_doc(doc, diags)),
        members,
    }
}

fn enum_doc(
    value: &EnumDecl,
    ns: &[Ident],
    table: &SymbolTable,
    diags: &mut Vec<Diagnostic>,
) -> TypeDoc {
    let full_name = full_type_name(ns, &value.name.name);
    TypeDoc {
        full_name: canonical_name(table, &full_name),
        doc: value.doc.as_ref().map(|doc| parse_doc(doc, diags)),
        members: value
            .variants
            .iter()
            .map(|variant| MemberDoc {
                name: variant.name.clone(),
                kind: MemberKind::Const,
                doc: None,
                span: variant.span,
            })
            .collect(),
    }
}

fn canonical_name(table: &SymbolTable, full_name: &str) -> String {
    table
        .types
        .iter()
        .find(|info| info.full_name == full_name)
        .map(|info| info.full_name.clone())
        .unwrap_or_else(|| full_name.to_owned())
}

fn collect_member_docs(
    member: &ClassMember,
    type_name: &str,
    members: &mut Vec<MemberDoc>,
    diags: &mut Vec<Diagnostic>,
) {
    let (name, kind, doc, span) = match member {
        ClassMember::Field(field) => (
            field.name.name.clone(),
            MemberKind::Field,
            field.doc.as_ref(),
            field.span,
        ),
        ClassMember::Const(value) => (
            value.name.name.clone(),
            MemberKind::Const,
            value.doc.as_ref(),
            value.span,
        ),
        ClassMember::Method(method) => {
            let kind = match &method.name {
                MethodName::Constructor => MemberKind::Constructor,
                MethodName::Destructor => MemberKind::Destructor,
                MethodName::Named(ident) if method.is_static && ident.name == type_name => {
                    MemberKind::StaticCtor
                }
                MethodName::Named(_) => MemberKind::Method,
                MethodName::Operator(_) => MemberKind::Operator(member_name(&method.name)),
            };
            (
                member_name(&method.name),
                kind,
                method.doc.as_ref(),
                method.span,
            )
        }
        ClassMember::Property(property) => (
            property.name.name.clone(),
            MemberKind::Property,
            property.doc.as_ref(),
            property.span,
        ),
    };
    members.push(MemberDoc {
        name,
        kind,
        doc: doc.map(|comment| parse_doc(comment, diags)),
        span,
    });
}

fn member_name(name: &MethodName) -> String {
    match name {
        MethodName::Constructor => "_init".to_owned(),
        MethodName::Destructor => "_destroy".to_owned(),
        MethodName::Named(ident) => ident.name.clone(),
        MethodName::Operator(op) => format!("operator{op:?}"),
    }
}

/// Parses a single documentation comment, ignoring malformed tags.
pub fn parse_doc_comment(comment: &DocComment) -> DocParsed {
    parse_doc(comment, &mut Vec::new())
}

fn parse_doc(comment: &DocComment, diags: &mut Vec<Diagnostic>) -> DocParsed {
    let mut text = comment.raw.trim().to_owned();
    if let Some(rest) = text.strip_prefix("*docs") {
        text = rest.trim().to_owned();
    }
    if let Some(rest) = text.strip_suffix("docs*") {
        text = rest.trim().to_owned();
    }

    let mut result = DocParsed {
        summary: String::new(),
        params: Vec::new(),
        returns: None,
        throws: Vec::new(),
        examples: Vec::new(),
        deprecated: None,
        span: comment.span,
    };
    #[derive(Clone, Copy)]
    enum Slot {
        Summary,
        Param(usize),
        Return,
        Throws(usize),
        Example(usize),
        Deprecated,
    }
    let mut slot = Slot::Summary;

    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(rest) = line.strip_prefix("param[") {
            if let Some(end) = rest.find(']') {
                if let Some(value) = rest[end + 1..].strip_prefix(':') {
                    result
                        .params
                        .push((rest[..end].trim().to_owned(), value.trim().to_owned()));
                    slot = Slot::Param(result.params.len() - 1);
                    continue;
                }
            }
            malformed(diags, comment.span, "malformed param tag");
            append_text(&mut result.summary, line);
            slot = Slot::Summary;
            continue;
        }
        if let Some(value) = line.strip_prefix("return:") {
            result.returns = Some(value.trim().to_owned());
            slot = Slot::Return;
            continue;
        }
        if let Some(rest) = line.strip_prefix("throws[") {
            if let Some(end) = rest.find(']') {
                if let Some(value) = rest[end + 1..].strip_prefix(':') {
                    result
                        .throws
                        .push((rest[..end].trim().to_owned(), value.trim().to_owned()));
                    slot = Slot::Throws(result.throws.len() - 1);
                    continue;
                }
            }
            malformed(diags, comment.span, "malformed throws tag");
            append_text(&mut result.summary, line);
            slot = Slot::Summary;
            continue;
        }
        if let Some(value) = line.strip_prefix("example:") {
            result.examples.push(value.trim().to_owned());
            slot = Slot::Example(result.examples.len() - 1);
            continue;
        }
        if let Some(value) = line.strip_prefix("deprecated:") {
            result.deprecated = Some(value.trim().to_owned());
            slot = Slot::Deprecated;
            continue;
        }
        if line == "return" || line == "example" || line == "deprecated" {
            malformed(diags, comment.span, "malformed documentation tag");
            append_text(&mut result.summary, line);
            slot = Slot::Summary;
            continue;
        }

        match slot {
            Slot::Summary => append_text(&mut result.summary, line),
            Slot::Param(index) => append_text(&mut result.params[index].1, line),
            Slot::Return => {
                let value = result.returns.get_or_insert_with(String::new);
                append_text(value, line);
            }
            Slot::Throws(index) => append_text(&mut result.throws[index].1, line),
            Slot::Example(index) => append_text(&mut result.examples[index], line),
            Slot::Deprecated => {
                let value = result.deprecated.get_or_insert_with(String::new);
                append_text(value, line);
            }
        }
    }
    result
}

fn append_text(target: &mut String, line: &str) {
    if target.is_empty() {
        target.push_str(line);
    } else {
        target.push(' ');
        target.push_str(line);
    }
}

fn malformed(diags: &mut Vec<Diagnostic>, span: Span, message: &str) {
    diags.push(Diagnostic {
        code: "LUM0322",
        // i18n key below
        severity: Severity::Warning,
        message: message.to_owned(),
        message_key: None,
        message_args: Default::default(),
        span,
        labels: vec![Label {
            span,
            message: message.to_owned(),
            message_key: None,
            message_args: Default::default(),
        }],
        notes: Vec::new(),
        suggestions: Vec::new(),
    });
}
