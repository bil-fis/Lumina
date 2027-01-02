use std::collections::HashMap;
use std::path::Path;

use lumina_ast::{ImportDecl, SourceFile};
use lumina_diag::{Diagnostic, FileId, Severity, SourceMap, Span};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_parser::parse_source_file;
use lumina_sema::AnalysisResult;
use tokio::sync::RwLock;
use tower_lsp::jsonrpc::Result;
use tower_lsp::lsp_types::{
    CompletionOptions, CompletionParams, CompletionResponse, Diagnostic as LspDiagnostic,
    DiagnosticSeverity, DidChangeTextDocumentParams, DidCloseTextDocumentParams,
    DidOpenTextDocumentParams, DocumentSymbolParams, DocumentSymbolResponse, GotoDefinitionParams,
    GotoDefinitionResponse, Hover, HoverParams, HoverProviderCapability, InitializeParams,
    InitializeResult, InitializedParams, Location, MessageType, NumberOrString, OneOf, Position,
    Range, ServerCapabilities, ServerInfo, TextDocumentSyncCapability, TextDocumentSyncKind, Url,
};
use tower_lsp::{Client, LanguageServer};

/// Lumina's single-file language server backend.
pub struct Backend {
    client: Client,
    cache: RwLock<HashMap<Url, AnalysisCache>>,
}

struct AnalysisCache {
    ast: Option<SourceFile>,
    sm: SourceMap,
    analysis: Option<AnalysisResult>,
}

struct DocumentAnalysis {
    cache: AnalysisCache,
    diagnostics: Vec<LspDiagnostic>,
}

impl Backend {
    /// Creates a backend connected to an LSP client.
    pub fn new(client: Client) -> Self {
        Self {
            client,
            cache: RwLock::new(HashMap::new()),
        }
    }

    async fn update_document(&self, uri: Url, text: String, version: i32) {
        let name = uri
            .to_file_path()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| uri.path().to_owned());
        let analyzed = analyze_document(&name, &text);
        self.cache.write().await.insert(uri.clone(), analyzed.cache);
        self.client
            .publish_diagnostics(uri, analyzed.diagnostics, Some(version))
            .await;
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, _: InitializeParams) -> Result<InitializeResult> {
        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                definition_provider: Some(OneOf::Left(true)),
                document_symbol_provider: Some(OneOf::Left(true)),
                completion_provider: Some(CompletionOptions {
                    trigger_characters: Some(vec![".".to_owned()]),
                    resolve_provider: Some(false),
                    ..Default::default()
                }),
                ..Default::default()
            },
            server_info: Some(ServerInfo {
                name: "lumina-lsp".to_owned(),
                version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            }),
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "lumina-lsp initialized")
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        let document = params.text_document;
        self.update_document(document.uri, document.text, document.version)
            .await;
    }

    async fn did_change(&self, params: DidChangeTextDocumentParams) {
        let uri = params.text_document.uri;
        let version = params.text_document.version;
        if let Some(change) = params.content_changes.into_iter().next() {
            self.update_document(uri, change.text, version).await;
        }
    }

    async fn did_close(&self, params: DidCloseTextDocumentParams) {
        let uri = params.text_document.uri;
        self.cache.write().await.remove(&uri);
        self.client.publish_diagnostics(uri, Vec::new(), None).await;
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        let position = params.text_document_position_params;
        let uri = position.text_document.uri;
        let cache = self.cache.read().await;
        let Some(cache) = cache.get(&uri) else {
            return Ok(None);
        };
        let (Some(ast), Some(analysis)) = (&cache.ast, &cache.analysis) else {
            return Ok(None);
        };
        let Some(offset) = position_to_offset(cache.sm.text(FileId(0)), position.position) else {
            return Ok(None);
        };
        Ok(crate::navigation::hover_at(
            ast, analysis, &cache.sm, offset,
        ))
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        let position = params.text_document_position_params;
        let uri = position.text_document.uri;
        let cache = self.cache.read().await;
        let Some(cache) = cache.get(&uri) else {
            return Ok(None);
        };
        let Some(analysis) = &cache.analysis else {
            return Ok(None);
        };
        let Some(offset) = position_to_offset(cache.sm.text(FileId(0)), position.position) else {
            return Ok(None);
        };
        let definition = crate::navigation::definition_at(analysis, &cache.sm, offset)
            .and_then(|span| span_to_location(span, &cache.sm, &uri))
            .map(GotoDefinitionResponse::Scalar);
        Ok(definition)
    }

    async fn document_symbol(
        &self,
        params: DocumentSymbolParams,
    ) -> Result<Option<DocumentSymbolResponse>> {
        let cache = self.cache.read().await;
        let Some(cache) = cache.get(&params.text_document.uri) else {
            return Ok(None);
        };
        let Some(ast) = &cache.ast else {
            return Ok(None);
        };
        Ok(Some(DocumentSymbolResponse::Nested(
            crate::symbols::document_symbols(ast, &cache.sm),
        )))
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        let position = params.text_document_position;
        let cache = self.cache.read().await;
        let Some(cache) = cache.get(&position.text_document.uri) else {
            return Ok(None);
        };
        let (Some(ast), Some(analysis)) = (&cache.ast, &cache.analysis) else {
            return Ok(None);
        };
        let Some(offset) = position_to_offset(cache.sm.text(FileId(0)), position.position) else {
            return Ok(None);
        };
        Ok(Some(CompletionResponse::Array(
            crate::navigation::completion_at(ast, analysis, &cache.sm, offset),
        )))
    }
}

fn analyze_document(name: &str, text: &str) -> DocumentAnalysis {
    let mut sm = SourceMap::new();
    let pre = match Preprocessor::run(text, &[]) {
        Ok(pre) => pre,
        Err(diagnostics) => {
            sm.add(name.to_owned(), text.to_owned());
            let lsp_diagnostics = to_lsp_diagnostics(&diagnostics, &sm);
            return DocumentAnalysis {
                cache: AnalysisCache {
                    ast: None,
                    sm,
                    analysis: None,
                },
                diagnostics: lsp_diagnostics,
            };
        }
    };

    let fid = sm.add(name.to_owned(), pre.text.clone());
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, lex_diagnostics) = lexer.tokenize();
    let (ast, parse_diagnostics) = parse_source_file(tokens, fid, &sm);
    let mut diagnostics = lex_diagnostics;
    diagnostics.extend(parse_diagnostics);

    let parse_has_error = diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error);
    let analysis = if parse_has_error {
        None
    } else {
        let dependencies = load_imports(&ast, name, &mut sm);
        let dependency_refs: Vec<&SourceFile> = dependencies.iter().collect();
        let analyzed = lumina_sema::analyze_files(
            &ast,
            &dependency_refs,
            &mut sm,
            Some(lumina_stdlib::inject_builtins),
        );
        diagnostics.extend(
            analyzed
                .diags
                .iter()
                .filter(|diagnostic| diagnostic.span.file == fid)
                // `@LuminaStd` is how the stdlib sources are written; opening
                // one of them in the editor must not raise a warning.
                .filter(|diagnostic| diagnostic.code != "LUM0705")
                .cloned(),
        );
        Some(analyzed)
    };
    let lsp_diagnostics = to_lsp_diagnostics(&diagnostics, &sm);
    DocumentAnalysis {
        cache: AnalysisCache {
            ast: Some(ast),
            sm,
            analysis,
        },
        diagnostics: lsp_diagnostics,
    }
}

/// Parses the `import`ed files that live next to `main_path`.
///
/// Each import `Foo` maps to `<dir>/Foo.lu` and `Foo.Bar` to
/// `<dir>/Foo/Bar.lu`. Stdlib imports are skipped because `inject_builtins`
/// already registers them, and unreadable or unparsable files are ignored so a
/// broken dependency never hides the main document's diagnostics.
fn load_imports(ast: &SourceFile, main_path: &str, sm: &mut SourceMap) -> Vec<SourceFile> {
    let Some(directory) = Path::new(main_path).parent() else {
        return Vec::new();
    };
    let mut loaded: Vec<(String, SourceFile)> = Vec::new();
    for segments in user_imports(ast) {
        let mut path = directory.to_path_buf();
        for segment in &segments {
            path.push(segment);
        }
        path.set_extension("lu");
        let name = path.to_string_lossy().into_owned();
        if name == main_path || loaded.iter().any(|(existing, _)| *existing == name) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(pre) = Preprocessor::run(&text, &[]) else {
            continue;
        };
        let fid = sm.add(name.clone(), pre.text.clone());
        let mut lexer = Lexer::new(&pre.text, fid);
        let (tokens, _) = lexer.tokenize();
        let (dependency, _) = parse_source_file(tokens, fid, sm);
        loaded.push((name, dependency));
    }
    loaded.into_iter().map(|(_, ast)| ast).collect()
}

/// Returns the module paths of `import` declarations that name user files.
fn user_imports(ast: &SourceFile) -> Vec<Vec<String>> {
    let mut imports = Vec::new();
    for import in &ast.imports {
        let module = match import {
            ImportDecl::Import { path, .. } => path,
            ImportDecl::From { module, .. } => module,
        };
        let segments: Vec<String> = module.iter().map(|ident| ident.name.clone()).collect();
        if segments.is_empty() || is_stdlib_import(&segments) {
            continue;
        }
        imports.push(segments);
    }
    imports
}

fn is_stdlib_import(segments: &[String]) -> bool {
    if matches!(
        segments[0].as_str(),
        "System" | "Lumina" | "IO" | "Text" | "Time" | "Json"
    ) {
        return true;
    }
    matches!(
        segments,
        [only] if matches!(
            only.as_str(),
            "List" | "Map" | "Set" | "Queue" | "Stack" | "Dictionary"
        )
    )
}

fn to_lsp_diagnostics(diagnostics: &[Diagnostic], sm: &SourceMap) -> Vec<LspDiagnostic> {
    diagnostics
        .iter()
        .map(|diagnostic| to_lsp_diagnostic(diagnostic, sm))
        .collect()
}

fn to_lsp_diagnostic(diagnostic: &Diagnostic, sm: &SourceMap) -> LspDiagnostic {
    LspDiagnostic {
        range: span_to_range(diagnostic.span, sm),
        severity: Some(match diagnostic.severity {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Warning => DiagnosticSeverity::WARNING,
            Severity::Info => DiagnosticSeverity::INFORMATION,
            Severity::Hint => DiagnosticSeverity::HINT,
        }),
        code: Some(NumberOrString::String(diagnostic.code.to_owned())),
        source: Some("lumina".to_owned()),
        message: diagnostic.message.clone(),
        ..Default::default()
    }
}

/// Converts a declaration span into an LSP location.
///
/// Spans inside injected stdlib sources are exposed through the virtual
/// `lumina-stdlib:///` scheme, `import`ed file spans through their absolute
/// path, and every other span points at `document`.
fn span_to_location(span: Span, sm: &SourceMap, document: &Url) -> Option<Location> {
    let file = sm.file(span.file);
    let uri = match file.name.strip_prefix("stdlib/") {
        Some(path) => Url::parse(&format!("lumina-stdlib:///{path}")).ok()?,
        None if span.file == FileId(0) => document.clone(),
        None => Url::from_file_path(&file.name).ok()?,
    };
    Some(Location {
        uri,
        range: span_to_range(span, sm),
    })
}

pub(crate) fn span_to_range(span: Span, sm: &SourceMap) -> Range {
    let (start, end) = sm.line_col(span);
    Range {
        start: Position {
            line: start.line.saturating_sub(1),
            character: start.col.saturating_sub(1),
        },
        end: Position {
            line: end.line.saturating_sub(1),
            character: end.col.saturating_sub(1),
        },
    }
}

fn position_to_offset(text: &str, position: Position) -> Option<u32> {
    let mut line_start = 0usize;
    for _ in 0..position.line {
        let newline = text.get(line_start..)?.find('\n')?;
        line_start += newline + 1;
    }
    let line_end = text
        .get(line_start..)?
        .find('\n')
        .map_or(text.len(), |offset| line_start + offset);
    let line = text.get(line_start..line_end)?;
    let mut utf16_column = 0u32;
    for (index, ch) in line.char_indices() {
        if utf16_column == position.character {
            return Some((line_start + index) as u32);
        }
        utf16_column += ch.len_utf16() as u32;
        if utf16_column > position.character {
            return None;
        }
    }
    (utf16_column == position.character).then_some(line_end as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tower_lsp::lsp_types::{HoverContents, SymbolKind};

    #[test]
    fn analysis_cache_contains_semantic_result() {
        let analyzed = analyze_document(
            "test.lu",
            "public class Program { public static fn Main() -> int { return 0; } }",
        );

        assert!(analyzed.cache.ast.is_some());
        assert!(analyzed.cache.analysis.is_some());
        assert!(analyzed.diagnostics.is_empty());
    }

    #[test]
    fn diagnostics_use_zero_based_positions() {
        let analyzed = analyze_document(
            "test.lu",
            "public class Program {\n  public static fn Main() -> int {\n    var int x = \"hello\";\n    return 0;\n  }\n}",
        );
        let diagnostic = analyzed
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.code == Some(NumberOrString::String("LUM0304".to_owned()))
            })
            .expect("expected a type mismatch diagnostic");

        assert_eq!(diagnostic.range.start.line, 2);
        assert_eq!(diagnostic.severity, Some(DiagnosticSeverity::ERROR));
    }

    #[test]
    fn syntax_errors_skip_semantic_analysis() {
        let analyzed = analyze_document("test.lu", "public class Broken {");

        assert!(analyzed.cache.ast.is_some());
        assert!(analyzed.cache.analysis.is_none());
        assert!(!analyzed.diagnostics.is_empty());
    }

    #[test]
    fn hover_expression_returns_inferred_type() {
        let source = "public class Program { public static fn Main() -> int { return 42; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("42").unwrap() as u32;

        let hover = crate::navigation::hover_at(ast, analysis, &analyzed.cache.sm, offset).unwrap();

        assert!(hover_text(hover).contains("int"));
    }

    #[test]
    fn hover_type_reference_includes_documentation() {
        let source = navigation_source();
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Rect rect").unwrap() as u32;

        let hover = crate::navigation::hover_at(ast, analysis, &analyzed.cache.sm, offset).unwrap();
        let text = hover_text(hover);

        assert!(text.contains("class Demo.Rect"));
        assert!(text.contains("矩形"));
    }

    #[test]
    fn definition_type_ref_targets_type_declaration() {
        let source = navigation_source();
        let analyzed = analyze_document("test.lu", source);
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Rect rect").unwrap() as u32;
        let expected = analysis
            .table
            .types
            .iter()
            .find(|info| info.full_name == "Demo.Rect")
            .unwrap()
            .span;

        let definition = crate::navigation::definition_at(analysis, &analyzed.cache.sm, offset);

        assert_eq!(definition, Some(expected));
    }

    #[test]
    fn hover_and_definition_resolve_method_calls() {
        let source = navigation_source();
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Area();").unwrap() as u32 + 2;
        let rect = analysis
            .table
            .types
            .iter()
            .find(|info| info.full_name == "Demo.Rect")
            .unwrap();
        let expected = rect
            .members
            .methods
            .values()
            .flatten()
            .find(|method| {
                matches!(&method.name, lumina_ast::MethodName::Named(name) if name.name == "Area")
            })
            .unwrap()
            .span;

        let hover = crate::navigation::hover_at(ast, analysis, &analyzed.cache.sm, offset).unwrap();
        let text = hover_text(hover);
        let definition = crate::navigation::definition_at(analysis, &analyzed.cache.sm, offset);

        assert!(text.contains("fn Area() -> float"));
        assert!(text.contains("面积"));
        assert_eq!(definition, Some(expected));
    }

    #[test]
    fn definition_resolves_fields_and_constants() {
        let source = navigation_source();
        let analyzed = analyze_document("test.lu", source);
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let rect = analysis
            .table
            .types
            .iter()
            .find(|info| info.full_name == "Demo.Rect")
            .unwrap();
        let field_offset = source.find("width * MIN_SIZE").unwrap() as u32 + 1;
        let const_offset = source.find("MIN_SIZE;").unwrap() as u32 + 1;

        let field = crate::navigation::definition_at(analysis, &analyzed.cache.sm, field_offset);
        let constant = crate::navigation::definition_at(analysis, &analyzed.cache.sm, const_offset);

        assert_eq!(field, Some(rect.members.fields.get("width").unwrap().span));
        assert_eq!(
            constant,
            Some(rect.members.consts.get("MIN_SIZE").unwrap().span)
        );
    }

    #[test]
    fn stdlib_hover_has_signature_but_no_fake_local_definition() {
        let source = "public class Program { public static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("WriteLine").unwrap() as u32 + 2;

        let hover = crate::navigation::hover_at(ast, analysis, &analyzed.cache.sm, offset).unwrap();
        let definition = crate::navigation::definition_at(analysis, &analyzed.cache.sm, offset);

        assert!(hover_text(hover).contains("WriteLine"));
        let definition = definition.expect("stdlib definitions resolve through lumina-stdlib");
        assert_eq!(
            analyzed.cache.sm.file(definition.file).name,
            "stdlib/System/Console.lu"
        );
    }

    #[test]
    fn document_symbol_builds_type_and_member_tree() {
        let analyzed = analyze_document("test.lu", navigation_source());
        let ast = analyzed.cache.ast.as_ref().unwrap();

        let symbols = crate::symbols::document_symbols(ast, &analyzed.cache.sm);
        let rect = symbols.iter().find(|symbol| symbol.name == "Rect").unwrap();
        let children = rect.children.as_ref().unwrap();

        assert_eq!(symbols.len(), 2);
        assert_eq!(rect.kind, SymbolKind::CLASS);
        assert!(children
            .iter()
            .any(|symbol| { symbol.name == "width" && symbol.kind == SymbolKind::FIELD }));
        assert!(children
            .iter()
            .any(|symbol| { symbol.name == "Area" && symbol.kind == SymbolKind::METHOD }));
        assert!(rect.selection_range.start.line < rect.range.end.line);
    }

    #[test]
    fn position_conversion_uses_utf16_columns() {
        let offset = position_to_offset(
            "a😀b",
            Position {
                line: 0,
                character: 3,
            },
        );

        assert_eq!(offset, Some(5));
    }

    fn navigation_source() -> &'static str {
        r#"namespace Demo;
/// *docs
/// 矩形
/// docs*
public class Rect {
    private var width: float;
    private const MIN_SIZE = 1.0f;
    fn _init() { this.width = MIN_SIZE; }
    /// *docs
    /// 面积
    /// docs*
    public fn Area() -> float { return this.width * MIN_SIZE; }
}
public class Program {
    public static fn Main() -> int {
        var Rect rect = new Rect();
        var float area = rect.Area();
        return 0;
    }
}"#
    }

    #[test]
    fn test_hover_stdlib_console_writeline() {
        lumina_diag::i18n::set_lang(Some("en".to_owned()));
        let source = "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("WriteLine").unwrap() as u32 + 2;

        let hover = crate::navigation::hover_at(ast, analysis, &analyzed.cache.sm, offset).unwrap();
        let text = hover_text(hover);

        assert!(
            text.contains("fn WriteLine(msg: string) -> void"),
            "hover: {text}"
        );
        assert!(
            text.contains("Writes a string followed by a newline."),
            "hover: {text}"
        );
    }

    #[test]
    fn test_hover_stdlib_console_type_docs() {
        let source = "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Console").unwrap() as u32 + 1;

        let hover = crate::navigation::hover_at(ast, analysis, &analyzed.cache.sm, offset).unwrap();
        let text = hover_text(hover);

        assert!(text.contains("class System.Console"), "hover: {text}");
        assert!(
            text.contains("Access to the standard output stream."),
            "hover: {text}"
        );
    }

    #[test]
    fn test_hover_stdlib_rect_area() {
        let source = navigation_source();
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Area();").unwrap() as u32 + 2;

        let hover = crate::navigation::hover_at(ast, analysis, &analyzed.cache.sm, offset).unwrap();
        let text = hover_text(hover);

        assert!(text.contains("fn Area() -> float"), "hover: {text}");
        assert!(text.contains("面积"), "hover: {text}");
    }

    #[test]
    fn test_definition_stdlib_console_writeline() {
        let source = "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("WriteLine").unwrap() as u32 + 2;

        let span = crate::navigation::definition_at(analysis, &analyzed.cache.sm, offset)
            .expect("WriteLine resolves to the stdlib declaration");
        let file = analyzed.cache.sm.file(span.file);
        assert_eq!(file.name, "stdlib/System/Console.lu");
        let text = file
            .text
            .get(span.start as usize..span.end as usize)
            .unwrap();
        assert!(text.contains("WriteLine"), "span text: {text}");

        let document = Url::parse("file:///test.lu").unwrap();
        let location = span_to_location(span, &analyzed.cache.sm, &document).unwrap();
        assert_eq!(location.uri.as_str(), "lumina-stdlib:///System/Console.lu");
    }

    #[test]
    fn test_definition_stdlib_console_type() {
        let source = "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Console").unwrap() as u32 + 1;

        let span = crate::navigation::definition_at(analysis, &analyzed.cache.sm, offset)
            .expect("Console resolves to the stdlib type declaration");
        let file = analyzed.cache.sm.file(span.file);
        assert_eq!(file.name, "stdlib/System/Console.lu");
        let text = file
            .text
            .get(span.start as usize..span.end as usize)
            .unwrap();
        assert!(
            text.starts_with("class Console"),
            "the definition covers the type declaration, got: {text}"
        );

        let document = Url::parse("file:///test.lu").unwrap();
        let location = span_to_location(span, &analyzed.cache.sm, &document).unwrap();
        assert_eq!(location.uri.as_str(), "lumina-stdlib:///System/Console.lu");
    }

    #[test]
    fn test_completion_keywords() {
        let analyzed = analyze_document("test.lu", "");
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let labels = completion_labels(ast, analysis, &analyzed.cache.sm, 0);

        assert!(labels.contains(&"fn".to_owned()), "labels: {labels:?}");
        assert!(labels.contains(&"class".to_owned()), "labels: {labels:?}");
        assert!(labels.contains(&"if".to_owned()), "labels: {labels:?}");
    }

    #[test]
    fn test_completion_types() {
        let analyzed = analyze_document("test.lu", "");
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let labels = completion_labels(ast, analysis, &analyzed.cache.sm, 0);

        assert!(labels.contains(&"Console".to_owned()), "labels: {labels:?}");
        assert!(labels.contains(&"Math".to_owned()), "labels: {labels:?}");
        assert!(labels.contains(&"Text".to_owned()), "labels: {labels:?}");
    }

    #[test]
    fn test_completion_member_after_dot() {
        let source = "class Rect { fn Area() -> int { return 1; } }\n\
class P { static fn Main() -> int { var Rect r = new Rect(); return r.Area(); } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("r.Area").unwrap() as u32 + 2;
        let labels = completion_labels(ast, analysis, &analyzed.cache.sm, offset);

        assert!(labels.contains(&"Area".to_owned()), "labels: {labels:?}");
    }

    #[test]
    fn test_completion_string_member() {
        let source = "class P { static fn Main() -> int { var string s = \"abc\"; var int n = s.Length; return n; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("s.Length").unwrap() as u32 + 2;
        let labels = completion_labels(ast, analysis, &analyzed.cache.sm, offset);

        assert!(labels.contains(&"Length".to_owned()), "labels: {labels:?}");
        assert!(labels.contains(&"ToUpper".to_owned()), "labels: {labels:?}");
        assert!(
            labels.contains(&"CompareTo".to_owned()),
            "labels: {labels:?}"
        );
    }

    #[test]
    fn test_completion_stdlib_console() {
        let source = "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Console.").unwrap() as u32 + "Console.".len() as u32;
        let labels = completion_labels(ast, analysis, &analyzed.cache.sm, offset);

        assert!(
            labels.contains(&"WriteLine".to_owned()),
            "labels: {labels:?}"
        );
        assert!(labels.contains(&"Write".to_owned()), "labels: {labels:?}");
        assert!(
            labels.contains(&"ReadLine".to_owned()),
            "labels: {labels:?}"
        );
    }

    #[test]
    fn test_multifile_source_map() {
        let directory = write_files(
            "multifile",
            &[
                (
                    "a.lu",
                    "import b;\nclass A { static fn Main() -> int { var B b = new B(); return b.Hello(); } }",
                ),
                ("b.lu", "class B { public fn Hello() -> int { return 1; } }"),
            ],
        );
        let main = directory.join("a.lu");
        let source = std::fs::read_to_string(&main).unwrap();

        let analyzed = analyze_document(&main.to_string_lossy(), &source);

        let mut count = 0;
        while !analyzed.cache.sm.file(FileId(count)).name.is_empty() {
            count += 1;
        }
        assert!(count >= 3, "expected main + dependency + stdlib: {count}");
        let has_dependency =
            (0..count).any(|index| analyzed.cache.sm.file(FileId(index)).name.ends_with("b.lu"));
        assert!(has_dependency, "b.lu is registered in the source map");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn test_cross_file_definition() {
        let directory = write_files(
            "crossfile",
            &[
                (
                    "a.lu",
                    "import b;\nclass A { static fn Main() -> int { var B b = new B(); return b.Hello(); } }",
                ),
                ("b.lu", "class B { public fn Hello() -> int { return 1; } }"),
            ],
        );
        let main = directory.join("a.lu");
        let source = std::fs::read_to_string(&main).unwrap();
        let analyzed = analyze_document(&main.to_string_lossy(), &source);
        let analysis = analyzed.cache.analysis.as_ref().unwrap();

        let offset = source.find("new B()").unwrap() as u32 + 4;
        let span = crate::navigation::definition_at(analysis, &analyzed.cache.sm, offset)
            .expect("B resolves to the imported declaration");
        let file = analyzed.cache.sm.file(span.file);
        assert!(
            file.name.ends_with("b.lu"),
            "definition file: {}",
            file.name
        );
        let text = file
            .text
            .get(span.start as usize..span.end as usize)
            .unwrap();
        assert!(text.starts_with("class B"), "span text: {text}");

        let document = Url::from_file_path(&main).unwrap();
        let location = span_to_location(span, &analyzed.cache.sm, &document).unwrap();
        assert_eq!(
            location.uri,
            Url::from_file_path(directory.join("b.lu")).unwrap()
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn test_cross_file_method_definition() {
        let directory = write_files(
            "crossfile-method",
            &[
                (
                    "a.lu",
                    "import b;\nclass A { static fn Main() -> int { var B b = new B(); return b.Hello(); } }",
                ),
                ("b.lu", "class B { public fn Hello() -> int { return 1; } }"),
            ],
        );
        let main = directory.join("a.lu");
        let source = std::fs::read_to_string(&main).unwrap();
        let analyzed = analyze_document(&main.to_string_lossy(), &source);
        let analysis = analyzed.cache.analysis.as_ref().unwrap();

        let offset = source.find("b.Hello").unwrap() as u32 + 2;
        let span = crate::navigation::definition_at(analysis, &analyzed.cache.sm, offset)
            .expect("Hello resolves to the imported method");
        let file = analyzed.cache.sm.file(span.file);
        assert!(
            file.name.ends_with("b.lu"),
            "definition file: {}",
            file.name
        );
        let text = file
            .text
            .get(span.start as usize..span.end as usize)
            .unwrap();
        assert!(text.contains("Hello"), "span text: {text}");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn test_cross_file_import_not_found() {
        let directory = write_files(
            "missingimport",
            &[(
                "a.lu",
                "import missing;\nclass A { static fn Main() -> int { return 0; } }",
            )],
        );
        let main = directory.join("a.lu");
        let source = std::fs::read_to_string(&main).unwrap();

        let analyzed = analyze_document(&main.to_string_lossy(), &source);

        assert!(analyzed.cache.analysis.is_some());
        assert!(analyzed.diagnostics.is_empty());
        let offset = source.find("missing").unwrap() as u32 + 1;
        let definition = crate::navigation::definition_at(
            analyzed.cache.analysis.as_ref().unwrap(),
            &analyzed.cache.sm,
            offset,
        );
        assert_eq!(definition, None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    fn stdlib_source(path: &str) -> &'static str {
        lumina_stdlib::STDLIB_FILES
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, source)| *source)
            .unwrap_or_else(|| panic!("missing stdlib file {path}"))
    }

    /// Opening a standard-library source must neither repeat its declarations
    /// (the injector already registered them) nor warn about `@LuminaStd`.
    fn assert_no_stdlib_diagnostics(path: &str) {
        let analyzed = analyze_document(path, stdlib_source(path));

        assert!(
            analyzed.cache.analysis.is_some(),
            "{path} should analyze cleanly"
        );
        let codes: Vec<String> = analyzed
            .diagnostics
            .iter()
            .filter_map(|diagnostic| match &diagnostic.code {
                Some(NumberOrString::String(code)) => Some(code.clone()),
                _ => None,
            })
            .collect();
        assert!(
            !codes.contains(&"LUM0503".to_owned()),
            "{path}: duplicate declaration: {codes:?}"
        );
        assert!(
            !codes.contains(&"LUM0705".to_owned()),
            "{path}: `@LuminaStd` warning must be filtered: {codes:?}"
        );
    }

    #[test]
    fn test_open_stdlib_json_no_duplicate() {
        assert_no_stdlib_diagnostics("stdlib/Json.lu");
    }

    #[test]
    fn test_open_stdlib_console_no_duplicate() {
        assert_no_stdlib_diagnostics("stdlib/System/Console.lu");
    }

    #[test]
    fn test_open_stdlib_string_no_duplicate() {
        assert_no_stdlib_diagnostics("stdlib/System/String.lu");
    }

    #[test]
    fn test_open_stdlib_list_no_duplicate() {
        assert_no_stdlib_diagnostics("stdlib/Lumina/Generic/List.lu");
    }

    #[test]
    fn test_hover_stdlib_json_parse() {
        let source = "class P { static fn Main() -> int { Json.Parse(\"{}\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Parse").unwrap() as u32 + 2;

        let hover = crate::navigation::hover_at(ast, analysis, &analyzed.cache.sm, offset).unwrap();
        let text = hover_text(hover);

        assert!(
            text.contains("fn Parse(s: string) -> object"),
            "hover: {text}"
        );
        assert!(text.contains("Parses a JSON document."), "hover: {text}");
    }

    #[test]
    fn test_definition_stdlib_json_parse() {
        let source = "class P { static fn Main() -> int { Json.Parse(\"{}\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("Parse").unwrap() as u32 + 2;

        let span = crate::navigation::definition_at(analysis, &analyzed.cache.sm, offset)
            .expect("Json.Parse resolves to the stdlib declaration");
        assert_eq!(analyzed.cache.sm.file(span.file).name, "stdlib/Json.lu");

        let document = Url::parse("file:///test.lu").unwrap();
        let location = span_to_location(span, &analyzed.cache.sm, &document).unwrap();
        assert_eq!(location.uri.as_str(), "lumina-stdlib:///Json.lu");
    }

    #[test]
    fn test_user_file_lumina_std_warning_filtered() {
        let analyzed = analyze_document(
            "test.lu",
            "@LuminaStd\nclass Foo {}\nclass P { static fn Main() -> int { return 0; } }",
        );

        assert!(analyzed.cache.analysis.is_some());
        assert!(
            analyzed
                .diagnostics
                .iter()
                .all(|diagnostic| diagnostic.code
                    != Some(NumberOrString::String("LUM0705".to_owned()))),
            "LSP must not surface `@LuminaStd` warnings"
        );
    }

    fn write_files(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
        let directory =
            std::env::temp_dir().join(format!("lumina-lsp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        for (file, text) in files {
            std::fs::write(directory.join(file), text).unwrap();
        }
        directory
    }

    fn completion_labels(
        ast: &SourceFile,
        analysis: &AnalysisResult,
        sm: &SourceMap,
        offset: u32,
    ) -> Vec<String> {
        crate::navigation::completion_at(ast, analysis, sm, offset)
            .into_iter()
            .map(|item| item.label)
            .collect()
    }

    fn hover_text(hover: Hover) -> String {
        match hover.contents {
            HoverContents::Markup(content) => content.value,
            _ => panic!("expected markup hover"),
        }
    }
}

#[cfg(test)]
mod hover_i18n_tests {
    use super::analyze_document;
    use tower_lsp::lsp_types::HoverContents;

    fn hover_text(hover: tower_lsp::lsp_types::Hover) -> String {
        match hover.contents {
            HoverContents::Markup(content) => content.value,
            _ => String::new(),
        }
    }

    #[test]
    fn test_hover_stdlib_zh_cn() {
        let source = "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("WriteLine").unwrap() as u32 + 2;
        let hover = crate::navigation::hover_at_with_lang(
            ast,
            analysis,
            &analyzed.cache.sm,
            offset,
            "zh-CN",
        )
        .unwrap();
        let text = hover_text(hover);
        assert!(text.contains("向标准输出写入一行文本。"), "{text}");
        assert!(text.contains("要写入的字符串"), "{text}");
    }

    #[test]
    fn test_hover_stdlib_en() {
        let source = "class P { static fn Main() -> int { Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("WriteLine").unwrap() as u32 + 2;
        let hover =
            crate::navigation::hover_at_with_lang(ast, analysis, &analyzed.cache.sm, offset, "en")
                .unwrap();
        let text = hover_text(hover);
        assert!(
            text.contains("Writes a string followed by a newline."),
            "{text}"
        );
    }

    #[test]
    fn test_hover_fallback_source_doc() {
        let source = r#"namespace Demo;
/// *docs
/// 矩形
/// docs*
public class Rect {
    public fn Area() -> float { return 1.0; }
}
public class Program {
    public static fn Main() -> int {
        var Rect r = new Rect();
        return 0;
    }
}"#;
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("var Rect").unwrap() as u32 + 5;
        let hover =
            crate::navigation::hover_at_with_lang(ast, analysis, &analyzed.cache.sm, offset, "ja")
                .unwrap();
        let text = hover_text(hover);
        assert!(text.contains("矩形"), "{text}");
    }

    #[test]
    fn test_dotnet_hover_namespace_and_method() {
        let source = "class P { static fn Main() -> int { DotNet.System.Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();

        let offset = source.find("DotNet").unwrap() as u32 + 2;
        let hover =
            crate::navigation::hover_at_with_lang(ast, analysis, &analyzed.cache.sm, offset, "en")
                .expect("hover on DotNet namespace");
        assert!(hover_text(hover).contains("namespace DotNet"));

        let offset = source.find("Console").unwrap() as u32 + 2;
        let hover =
            crate::navigation::hover_at_with_lang(ast, analysis, &analyzed.cache.sm, offset, "en")
                .expect("hover on DotNet.System.Console");
        assert!(hover_text(hover).contains("class System.Console"));

        let offset = source.find("WriteLine").unwrap() as u32 + 3;
        let hover =
            crate::navigation::hover_at_with_lang(ast, analysis, &analyzed.cache.sm, offset, "en")
                .expect("hover on DotNet.System.Console.WriteLine");
        assert!(hover_text(hover).contains("WriteLine(msg: string) -> void"));
    }

    #[test]
    fn test_dotnet_hover_colon_colon_path() {
        let source = "class P { static fn Main() -> int { DotNet::System.Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();
        let offset = source.find("WriteLine").unwrap() as u32 + 2;
        let hover = crate::navigation::hover_at_with_lang(
            ast,
            analysis,
            &analyzed.cache.sm,
            offset,
            "zh-CN",
        )
        .expect("hover on ::-qualified DotNet method");
        assert!(hover_text(hover).contains("WriteLine(msg: string) -> void"));
    }

    #[test]
    fn test_dotnet_completions() {
        let source = "class P { static fn Main() -> int { DotNet.System.Console.WriteLine(\"hi\"); return 0; } }";
        let analyzed = analyze_document("test.lu", source);
        let ast = analyzed.cache.ast.as_ref().unwrap();
        let analysis = analyzed.cache.analysis.as_ref().unwrap();

        let labels_at = |offset: u32| {
            crate::navigation::completion_at(ast, analysis, &analyzed.cache.sm, offset)
                .into_iter()
                .map(|item| item.label)
                .collect::<Vec<_>>()
        };

        let global = labels_at(0);
        assert!(global.contains(&"DotNet".to_owned()), "{global:?}");

        let offset = source.find("DotNet.").unwrap() as u32 + "DotNet.".len() as u32;
        let labels = labels_at(offset);
        assert!(labels.contains(&"System".to_owned()), "{labels:?}");

        let offset = source.find("DotNet.System.").unwrap() as u32 + "DotNet.System.".len() as u32;
        let labels = labels_at(offset);
        assert!(labels.contains(&"Console".to_owned()), "{labels:?}");
        assert!(labels.contains(&"Math".to_owned()), "{labels:?}");

        let offset = source.find("DotNet.System.Console.").unwrap() as u32
            + "DotNet.System.Console.".len() as u32;
        let labels = labels_at(offset);
        assert!(labels.contains(&"WriteLine".to_owned()), "{labels:?}");
        assert!(labels.contains(&"ReadLine".to_owned()), "{labels:?}");
    }
}
