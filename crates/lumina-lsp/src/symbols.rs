use lumina_ast::{
    ClassDecl, ClassMember, EnumDecl, Item, MethodDecl, MethodName, NamespaceBlock, SourceFile,
    StructDecl,
};
use lumina_diag::{SourceMap, Span};
use tower_lsp::lsp_types::{DocumentSymbol, SymbolKind};

use crate::backend::span_to_range;
use crate::navigation::method_name;

pub(crate) fn document_symbols(ast: &SourceFile, sm: &SourceMap) -> Vec<DocumentSymbol> {
    item_symbols(&ast.items, sm)
}

fn item_symbols(items: &[Item], sm: &SourceMap) -> Vec<DocumentSymbol> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Class(class) => Some(class_symbol(class, sm)),
            Item::Struct(value) => Some(struct_symbol(value, sm)),
            Item::Enum(value) => Some(enum_symbol(value, sm)),
            Item::Namespace(namespace) => Some(namespace_symbol(namespace, sm)),
            Item::Import(_) => None,
        })
        .collect()
}

fn class_symbol(class: &ClassDecl, sm: &SourceMap) -> DocumentSymbol {
    let kind = if class.is_interface {
        SymbolKind::INTERFACE
    } else {
        SymbolKind::CLASS
    };
    symbol(
        class.name.name.clone(),
        kind,
        class.span,
        class.name.span,
        member_symbols(&class.members, sm),
        sm,
    )
}

fn struct_symbol(value: &StructDecl, sm: &SourceMap) -> DocumentSymbol {
    symbol(
        value.name.name.clone(),
        SymbolKind::STRUCT,
        value.span,
        value.name.span,
        member_symbols(&value.members, sm),
        sm,
    )
}

fn enum_symbol(value: &EnumDecl, sm: &SourceMap) -> DocumentSymbol {
    let variants = value
        .variants
        .iter()
        .map(|variant| {
            symbol(
                variant.name.clone(),
                SymbolKind::ENUM_MEMBER,
                variant.span,
                variant.span,
                Vec::new(),
                sm,
            )
        })
        .collect();
    symbol(
        value.name.name.clone(),
        SymbolKind::ENUM,
        value.span,
        value.name.span,
        variants,
        sm,
    )
}

fn namespace_symbol(value: &NamespaceBlock, sm: &SourceMap) -> DocumentSymbol {
    let name = value
        .path
        .iter()
        .map(|part| part.name.as_str())
        .collect::<Vec<_>>()
        .join(".");
    let selection = value.path.last().map_or(value.span, |part| part.span);
    symbol(
        name,
        SymbolKind::NAMESPACE,
        value.span,
        selection,
        item_symbols(&value.items, sm),
        sm,
    )
}

fn member_symbols(members: &[ClassMember], sm: &SourceMap) -> Vec<DocumentSymbol> {
    members
        .iter()
        .map(|member| match member {
            ClassMember::Field(field) => symbol(
                field.name.name.clone(),
                SymbolKind::FIELD,
                field.span,
                field.name.span,
                Vec::new(),
                sm,
            ),
            ClassMember::Const(constant) => symbol(
                constant.name.name.clone(),
                SymbolKind::CONSTANT,
                constant.span,
                constant.name.span,
                Vec::new(),
                sm,
            ),
            ClassMember::Method(method) => method_symbol(method, sm),
            ClassMember::Property(property) => symbol(
                property.name.name.clone(),
                SymbolKind::PROPERTY,
                property.span,
                property.name.span,
                Vec::new(),
                sm,
            ),
        })
        .collect()
}

fn method_symbol(method: &MethodDecl, sm: &SourceMap) -> DocumentSymbol {
    let (kind, selection) = match &method.name {
        MethodName::Constructor => (SymbolKind::CONSTRUCTOR, method.span),
        MethodName::Destructor => (SymbolKind::METHOD, method.span),
        MethodName::Named(name) => (SymbolKind::METHOD, name.span),
        MethodName::Operator(_) => (SymbolKind::OPERATOR, method.span),
    };
    symbol(
        method_name(&method.name),
        kind,
        method.span,
        selection,
        Vec::new(),
        sm,
    )
}

#[allow(deprecated)]
fn symbol(
    name: String,
    kind: SymbolKind,
    span: Span,
    selection: Span,
    children: Vec<DocumentSymbol>,
    sm: &SourceMap,
) -> DocumentSymbol {
    DocumentSymbol {
        name,
        detail: None,
        kind,
        tags: None,
        deprecated: None,
        range: span_to_range(span, sm),
        selection_range: span_to_range(selection, sm),
        children: (!children.is_empty()).then_some(children),
    }
}
