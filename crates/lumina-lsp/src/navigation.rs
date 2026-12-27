use std::collections::HashMap;

use lumina_ast::{MethodName, OperatorKind, SourceFile, Visibility};
use lumina_diag::{FileId, SourceMap, Span};
use lumina_sema::{
    extract_docs, parse_doc_comment, AnalysisResult, ConstInfo, DocParsed, FieldInfo, FileDoc,
    MemberHandle, MemberKind, MethodHandle, MethodInfo, PropertyInfo, SemTy, SymbolTable, TypeId,
    TypeInfo, TypeKind,
};
use tower_lsp::lsp_types::{Hover, HoverContents, MarkupContent, MarkupKind};

use crate::backend::span_to_range;

pub(crate) fn hover_at(
    ast: &SourceFile,
    analysis: &AnalysisResult,
    sm: &SourceMap,
    offset: u32,
) -> Option<Hover> {
    let table = &analysis.table;
    let docs = extract_docs(ast, table);

    if let Some((signature, span, doc)) = declaration_hover(table, &docs, FileId(0), offset) {
        return Some(make_hover(signature, doc, span, sm));
    }

    if let Some((name, span)) = identifier_at(sm, offset) {
        if let Some(ty) = table.name_to_ty.get(&name) {
            let signature = type_reference_signature(ty, table);
            let doc = type_id(ty)
                .and_then(|id| table.types.get(id.0 as usize))
                .and_then(|info| {
                    type_doc(&docs, &info.full_name)
                        .cloned()
                        .or_else(|| info.doc.as_ref().map(parse_doc_comment))
                });
            return Some(make_hover(signature, doc.as_ref(), span, sm));
        }
    }

    if let Some((method, span)) = method_at(analysis, sm, offset) {
        let doc = member_doc(&docs, method.span)
            .cloned()
            .or_else(|| method.doc.as_ref().map(parse_doc_comment));
        return Some(make_hover(
            method_signature(method, table),
            doc.as_ref(),
            span,
            sm,
        ));
    }

    if let Some((span, handle)) = smallest_entry(&analysis.resolved_members, offset) {
        if let Some(member) = member_for_handle(table, handle, span, sm, offset) {
            let (signature, definition_span, own_doc) = match member {
                ResolvedMember::Field(field) => (field_signature(field, table), field.span, None),
                ResolvedMember::Property(property) => (
                    property_signature(property, table),
                    property.span,
                    property.doc.as_ref(),
                ),
            };
            let doc = member_doc(&docs, definition_span)
                .cloned()
                .or_else(|| own_doc.map(parse_doc_comment));
            return Some(make_hover(signature, doc.as_ref(), span, sm));
        }
    }

    if let Some((span, _)) = smallest_entry(&analysis.resolved_consts, offset) {
        if let Some(constant) = constant_at(table, span, sm, offset) {
            let doc = member_doc(&docs, constant.span);
            return Some(make_hover(const_signature(constant, table), doc, span, sm));
        }
    }

    let (span, ty) = smallest_entry(&analysis.expr_types, offset)?;
    if ty.is_error() {
        return None;
    }
    Some(make_hover(ty.display(table), None, span, sm))
}

pub(crate) fn definition_at(
    analysis: &AnalysisResult,
    sm: &SourceMap,
    offset: u32,
) -> Option<Span> {
    let table = &analysis.table;
    let file = FileId(0);

    if let Some((name, _)) = identifier_at(sm, offset) {
        if let Some(ty) = table.name_to_ty.get(&name) {
            if let Some(info) = type_id(ty).and_then(|id| table.types.get(id.0 as usize)) {
                if local_definition(info.span, file) {
                    return Some(info.span);
                }
            }
        }
    }

    if let Some((method, _)) = method_at(analysis, sm, offset) {
        if local_definition(method.span, file) {
            return Some(method.span);
        }
    }

    if let Some((span, handle)) = smallest_entry(&analysis.resolved_members, offset) {
        let definition = match member_for_handle(table, handle, span, sm, offset) {
            Some(ResolvedMember::Field(field)) => Some(field.span),
            Some(ResolvedMember::Property(property)) => Some(property.span),
            None => None,
        };
        if let Some(span) = definition.filter(|span| local_definition(*span, file)) {
            return Some(span);
        }
    }

    let (span, _) = smallest_entry(&analysis.resolved_consts, offset)?;
    constant_at(table, span, sm, offset)
        .map(|constant| constant.span)
        .filter(|span| local_definition(*span, file))
}

enum ResolvedMember<'a> {
    Field(&'a FieldInfo),
    Property(&'a PropertyInfo),
}

fn declaration_hover<'a>(
    table: &'a SymbolTable,
    docs: &'a FileDoc,
    file: FileId,
    offset: u32,
) -> Option<(String, Span, Option<&'a DocParsed>)> {
    for info in &table.types {
        if info.span.file == file && contains(info.name.span, offset) {
            return Some((
                type_signature(info),
                info.name.span,
                type_doc(docs, &info.full_name),
            ));
        }
        for method in info.members.methods.values().flatten() {
            if let MethodName::Named(name) = &method.name {
                if method.span.file == file && contains(name.span, offset) {
                    return Some((
                        method_signature(method, table),
                        name.span,
                        member_doc(docs, method.span),
                    ));
                }
            }
        }
        for field in info.members.fields.values() {
            if field.span.file == file && contains(field.name.span, offset) {
                return Some((
                    field_signature(field, table),
                    field.name.span,
                    member_doc(docs, field.span),
                ));
            }
        }
        for property in info.members.properties.values() {
            if property.span.file == file && contains(property.name.span, offset) {
                return Some((
                    property_signature(property, table),
                    property.name.span,
                    member_doc(docs, property.span),
                ));
            }
        }
        for constant in info.members.consts.values() {
            if constant.span.file == file && contains(constant.name.span, offset) {
                return Some((
                    const_signature(constant, table),
                    constant.name.span,
                    member_doc(docs, constant.span),
                ));
            }
        }
    }
    None
}

fn method_at<'a>(
    analysis: &'a AnalysisResult,
    sm: &SourceMap,
    offset: u32,
) -> Option<(&'a MethodInfo, Span)> {
    let calls = analysis
        .resolved_calls
        .iter()
        .filter(|(span, _)| contains(**span, offset))
        .filter_map(|(span, handle)| {
            method_for_reference(sm, *span, offset, true)
                .map(|name_span| (span_len(*span), handle, name_span))
        });
    let references = analysis
        .resolved_method_refs
        .iter()
        .filter(|(span, _)| contains(**span, offset))
        .filter_map(|(span, handle)| {
            method_for_reference(sm, *span, offset, false)
                .map(|name_span| (span_len(*span), handle, name_span))
        });
    let (_, handle, name_span) = calls.chain(references).min_by_key(|(len, _, _)| *len)?;
    let method = method_info(&analysis.table, *handle)?;
    Some((method, name_span))
}

fn method_for_reference(sm: &SourceMap, span: Span, offset: u32, call: bool) -> Option<Span> {
    let text = span_text(sm, span)?;
    let before_args = if call {
        text.split_once('(').map_or(text, |(prefix, _)| prefix)
    } else {
        text
    };
    let (name_start, name_end) = identifier_tokens(before_args).last().copied()?;
    let absolute = Span {
        file: span.file,
        start: span.start + name_start as u32,
        end: span.start + name_end as u32,
    };
    contains(absolute, offset).then_some(absolute)
}

fn member_for_handle<'a>(
    table: &'a SymbolTable,
    handle: &MemberHandle,
    reference_span: Span,
    sm: &SourceMap,
    offset: u32,
) -> Option<ResolvedMember<'a>> {
    let (name_start, name_end) = identifier_tokens(span_text(sm, reference_span)?)
        .last()
        .copied()?;
    let name_span = Span {
        file: reference_span.file,
        start: reference_span.start + name_start as u32,
        end: reference_span.start + name_end as u32,
    };
    if !contains(name_span, offset) {
        return None;
    }
    let name = sm
        .text(reference_span.file)
        .get(name_span.start as usize..name_span.end as usize)?;
    match handle.kind {
        MemberKind::InstanceField | MemberKind::StaticField => table
            .types
            .iter()
            .flat_map(|info| info.members.fields.values())
            .find(|field| {
                field.global_field_idx == handle.global_field_idx && field.name.name == name
            })
            .map(ResolvedMember::Field),
        MemberKind::InstanceProperty { getter, setter }
        | MemberKind::StaticProperty { getter, setter } => table
            .types
            .iter()
            .flat_map(|info| info.members.properties.values())
            .find(|property| {
                property.name.name == name
                    && (property.getter_flat_index == getter
                        || property.setter_flat_index == setter)
            })
            .map(ResolvedMember::Property),
    }
}

fn constant_at<'a>(
    table: &'a SymbolTable,
    reference_span: Span,
    sm: &SourceMap,
    offset: u32,
) -> Option<&'a ConstInfo> {
    let (name_start, name_end) = identifier_tokens(span_text(sm, reference_span)?)
        .last()
        .copied()?;
    let name_span = Span {
        file: reference_span.file,
        start: reference_span.start + name_start as u32,
        end: reference_span.start + name_end as u32,
    };
    if !contains(name_span, offset) {
        return None;
    }
    let name = sm
        .text(reference_span.file)
        .get(name_span.start as usize..name_span.end as usize)?;
    table
        .types
        .iter()
        .filter_map(|info| info.members.consts.get(name))
        .next()
}

fn method_info(table: &SymbolTable, handle: MethodHandle) -> Option<&MethodInfo> {
    table
        .types
        .iter()
        .flat_map(|info| info.members.methods.values().flatten())
        .find(|method| method.flat_index == handle.flat_index)
}

fn type_reference_signature(ty: &SemTy, table: &SymbolTable) -> String {
    type_id(ty)
        .and_then(|id| table.types.get(id.0 as usize))
        .map_or_else(|| ty.display(table), type_signature)
}

fn type_signature(info: &TypeInfo) -> String {
    let kind = match info.kind {
        TypeKind::Class | TypeKind::Interface => "class",
        TypeKind::Struct => "struct",
        TypeKind::Enum => "enum",
    };
    let generics = if info.generics.is_empty() {
        String::new()
    } else {
        format!(
            "<{}>",
            info.generics
                .iter()
                .map(|param| param.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let interface = if info.kind == TypeKind::Interface {
        ": Interface"
    } else {
        ""
    };
    format!(
        "{}{} {}{}{}",
        visibility_prefix(&info.visibility),
        kind,
        info.full_name,
        generics,
        interface
    )
}

fn method_signature(method: &MethodInfo, table: &SymbolTable) -> String {
    let params = method
        .params
        .iter()
        .map(|(name, ty)| format!("{}: {}", name.name, ty.display(table)))
        .collect::<Vec<_>>()
        .join(", ");
    let static_prefix = if method.is_static { "static " } else { "" };
    let async_prefix = if method.is_async { "async " } else { "" };
    let extern_prefix = if method.is_extern { "extern " } else { "" };
    format!(
        "{}{}{}{}fn {}({}) -> {}",
        visibility_prefix(&method.visibility),
        static_prefix,
        async_prefix,
        extern_prefix,
        method_name(&method.name),
        params,
        method.ret.display(table)
    )
}

pub(crate) fn method_name(name: &MethodName) -> String {
    match name {
        MethodName::Constructor => "_init".to_owned(),
        MethodName::Destructor => "_destroy".to_owned(),
        MethodName::Named(name) => name.name.clone(),
        MethodName::Operator(operator) => match operator {
            OperatorKind::Plus => "+",
            OperatorKind::Minus => "-",
            OperatorKind::Star => "*",
            OperatorKind::Slash => "/",
            OperatorKind::Percent => "%",
            OperatorKind::EqEq => "==",
            OperatorKind::NotEq => "!=",
            OperatorKind::Lt => "<",
            OperatorKind::Gt => ">",
            OperatorKind::Le => "<=",
            OperatorKind::Ge => ">=",
            OperatorKind::Index => "[]",
            OperatorKind::UnaryMinus => "-",
        }
        .to_owned(),
    }
}

fn field_signature(field: &FieldInfo, table: &SymbolTable) -> String {
    let static_prefix = if field.is_static { "static " } else { "" };
    format!(
        "{}{}var {}: {}",
        visibility_prefix(&field.visibility),
        static_prefix,
        field.name.name,
        field.ty.display(table)
    )
}

fn property_signature(property: &PropertyInfo, table: &SymbolTable) -> String {
    let static_prefix = if property.is_static { "static " } else { "" };
    format!(
        "{}{}prop {}: {}",
        visibility_prefix(&property.visibility),
        static_prefix,
        property.name.name,
        property.ty.display(table)
    )
}

fn const_signature(constant: &ConstInfo, table: &SymbolTable) -> String {
    let ty = constant
        .ty
        .as_ref()
        .map(|ty| format!(": {}", ty.display(table)))
        .unwrap_or_default();
    format!(
        "{}const {}{}",
        visibility_prefix(&constant.visibility),
        constant.name.name,
        ty
    )
}

fn visibility_prefix(visibility: &Visibility) -> &'static str {
    match visibility {
        Visibility::Inherit => "",
        Visibility::Public => "public ",
        Visibility::Private => "private ",
        Visibility::Protected => "protected ",
    }
}

fn make_hover(signature: String, doc: Option<&DocParsed>, span: Span, sm: &SourceMap) -> Hover {
    let mut value = format!("```lumina\n{signature}\n```");
    if let Some(doc) = doc {
        append_doc(&mut value, doc);
    }
    Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: Some(span_to_range(span, sm)),
    }
}

fn append_doc(target: &mut String, doc: &DocParsed) {
    if !doc.summary.is_empty() {
        target.push_str("\n\n");
        target.push_str(&doc.summary);
    }
    for (name, text) in &doc.params {
        target.push_str(&format!("\n\n- **{name}**: {text}"));
    }
    if let Some(text) = &doc.returns {
        target.push_str(&format!("\n\n**Returns:** {text}"));
    }
    for (name, text) in &doc.throws {
        target.push_str(&format!("\n\n- **Throws {name}:** {text}"));
    }
    for text in &doc.examples {
        target.push_str(&format!("\n\n**Example:** {text}"));
    }
    if let Some(text) = &doc.deprecated {
        target.push_str(&format!("\n\n**Deprecated:** {text}"));
    }
}

fn type_doc<'a>(docs: &'a FileDoc, full_name: &str) -> Option<&'a DocParsed> {
    docs.types
        .iter()
        .find(|info| info.full_name == full_name)?
        .doc
        .as_ref()
}

fn member_doc(docs: &FileDoc, span: Span) -> Option<&DocParsed> {
    docs.types
        .iter()
        .flat_map(|info| &info.members)
        .find(|member| member.span == span)?
        .doc
        .as_ref()
}

fn type_id(ty: &SemTy) -> Option<TypeId> {
    match ty {
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => Some(*id),
        SemTy::GenericInstance(id, _) => Some(*id),
        SemTy::Nullable(inner) | SemTy::Array(inner) => type_id(inner),
        _ => None,
    }
}

fn local_definition(span: Span, file: FileId) -> bool {
    span.file == file && span.end > span.start
}

fn smallest_entry<T>(entries: &HashMap<Span, T>, offset: u32) -> Option<(Span, &T)> {
    entries
        .iter()
        .filter(|(span, _)| contains(**span, offset))
        .min_by_key(|(span, _)| span_len(**span))
        .map(|(span, value)| (*span, value))
}

fn identifier_at(sm: &SourceMap, offset: u32) -> Option<(String, Span)> {
    let file = FileId(0);
    let text = sm.text(file);
    let (start, end) = identifier_tokens(text)
        .into_iter()
        .find(|(start, end)| *start as u32 <= offset && offset <= *end as u32)?;
    Some((
        text.get(start..end)?.to_owned(),
        Span {
            file,
            start: start as u32,
            end: end as u32,
        },
    ))
}

fn identifier_tokens(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut result = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if is_ident_start(bytes[index]) {
            let start = index;
            index += 1;
            while index < bytes.len() && is_ident_continue(bytes[index]) {
                index += 1;
            }
            result.push((start, index));
        } else {
            index += 1;
        }
    }
    result
}

fn is_ident_start(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte == b'_'
}

fn is_ident_continue(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn span_text(sm: &SourceMap, span: Span) -> Option<&str> {
    sm.text(span.file)
        .get(span.start as usize..span.end as usize)
}

fn contains(span: Span, offset: u32) -> bool {
    span.start <= offset && offset <= span.end
}

fn span_len(span: Span) -> u32 {
    span.end.saturating_sub(span.start)
}
