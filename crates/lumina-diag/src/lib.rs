//! Structured diagnostics, source positions and plain-text rendering shared by
//! every stage of the Lumina compiler.

pub mod explain;

use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Identifier of a source file registered in a [`SourceMap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileId(
    /// Zero-based numeric identifier assigned by [`SourceMap::add`].
    pub u32,
);

/// A half-open byte range inside a source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    /// The file containing this range.
    pub file: FileId,
    /// Byte offset of the first byte, inclusive.
    pub start: u32,
    /// Byte offset one past the last byte, exclusive.
    pub end: u32,
}

/// A 1-based line and Unicode-character column pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineCol {
    /// One-based line number.
    pub line: u32,
    /// One-based column number counted in Unicode characters.
    pub col: u32,
}

/// Importance of a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// A problem that prevents compilation.
    Error,
    /// A problem that does not prevent compilation.
    Warning,
    /// Informational output.
    Info,
    /// A hint for the user.
    Hint,
}

/// A short message attached to a specific [`Span`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    /// Source range the message points at.
    pub span: Span,
    /// Message shown next to the carets.
    pub message: String,
}

/// A machine-applicable edit suggested to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    /// Source range that should be replaced.
    pub span: Span,
    /// Replacement text.
    pub replacement: String,
    /// Message explaining the suggestion.
    pub message: String,
}

/// A structured diagnostic produced by a compiler stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Stable diagnostic code, for example `LUM0001`.
    pub code: &'static str,
    /// Importance of this diagnostic.
    pub severity: Severity,
    /// Top-level message.
    pub message: String,
    /// Primary source range.
    pub span: Span,
    /// Additional messages attached to source ranges.
    pub labels: Vec<Label>,
    /// Free-form notes printed after the snippet.
    pub notes: Vec<String>,
    /// Suggested edits printed after the notes.
    pub suggestions: Vec<Suggestion>,
}

/// The name and full text of one registered source file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Display name, for example `example.lu`.
    pub name: String,
    /// Complete source text.
    pub text: String,
}

/// Owns source files and maps byte offsets to source locations.
#[derive(Debug, Default)]
pub struct SourceMap {
    files: Vec<SourceFile>,
    line_starts: Vec<Vec<u32>>,
}

impl SourceMap {
    /// Creates an empty source map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a source file and returns its assigned [`FileId`].
    pub fn add(&mut self, name: impl Into<String>, text: impl Into<String>) -> FileId {
        let text = text.into();
        let mut starts = vec![0];
        for (index, byte) in text.bytes().enumerate() {
            if byte == b'\n' {
                starts.push(index as u32 + 1);
            }
        }

        let id = FileId(self.files.len() as u32);
        self.files.push(SourceFile {
            name: name.into(),
            text,
        });
        self.line_starts.push(starts);
        id
    }

    /// Returns the id of the file registered under `name`, when present.
    pub fn find_by_name(&self, name: &str) -> Option<FileId> {
        self.files
            .iter()
            .position(|file| file.name == name)
            .map(|index| FileId(index as u32))
    }

    /// Returns the registered file, or an empty file for an unknown id.
    pub fn file(&self, id: FileId) -> &SourceFile {
        match self.files.get(id.0 as usize) {
            Some(file) => file,
            None => empty_file(),
        }
    }

    /// Returns the text of a registered file, or an empty string.
    pub fn text(&self, id: FileId) -> &str {
        &self.file(id).text
    }

    /// Converts both ends of `span` into one-based line and character columns.
    pub fn line_col(&self, span: Span) -> (LineCol, LineCol) {
        let text = self.text(span.file);
        let starts = self
            .line_starts
            .get(span.file.0 as usize)
            .map(Vec::as_slice)
            .unwrap_or_default();
        (
            line_col_at(text, starts, span.start),
            line_col_at(text, starts, span.end),
        )
    }

    /// Returns the text of `line`, excluding its line terminator.
    pub fn line_text(&self, file: FileId, line: u32) -> &str {
        let text = self.text(file);
        let starts = match self.line_starts.get(file.0 as usize) {
            Some(starts) => starts,
            None => return "",
        };
        let index = match line.checked_sub(1) {
            Some(index) => index as usize,
            None => return "",
        };
        if index >= starts.len() {
            return "";
        }

        let start = starts[index] as usize;
        let end = if index + 1 < starts.len() {
            starts[index + 1] as usize - 1
        } else {
            text.len()
        };
        let content = text.get(start..end).unwrap_or("");
        content.strip_suffix('\r').unwrap_or(content)
    }
}

fn empty_file() -> &'static SourceFile {
    static EMPTY: OnceLock<SourceFile> = OnceLock::new();
    EMPTY.get_or_init(|| SourceFile {
        name: String::new(),
        text: String::new(),
    })
}

fn line_col_at(text: &str, starts: &[u32], offset: u32) -> LineCol {
    if starts.is_empty() {
        return LineCol { line: 1, col: 1 };
    }

    let clamped = (offset as usize).min(text.len()) as u32;
    let line_index = starts.partition_point(|&start| start <= clamped);
    let line_start = starts[line_index - 1] as usize;

    let mut col = 1;
    for (relative, _) in text[line_start..].char_indices() {
        if line_start + relative >= clamped as usize {
            break;
        }
        col += 1;
    }

    LineCol {
        line: line_index as u32,
        col,
    }
}

fn severity_name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "info",
        Severity::Hint => "hint",
    }
}

fn digit_count(value: u32) -> usize {
    value.to_string().len()
}

fn line_char_len(sm: &SourceMap, file: FileId, line: u32) -> u32 {
    sm.line_text(file, line).chars().count() as u32
}

#[derive(Debug)]
struct Annotation<'a> {
    start_col: u32,
    width: usize,
    message: &'a str,
}

/// Renders `diagnostic` as plain text using source information from `sm`.
pub fn render(diagnostic: &Diagnostic, sm: &SourceMap) -> String {
    let mut out = String::new();
    let start = sm.line_col(diagnostic.span);

    out.push_str(&format!(
        "{}[{}]: {}\n",
        severity_name(diagnostic.severity),
        diagnostic.code,
        diagnostic.message
    ));
    out.push_str(&format!(
        " --> {}:{}:{}\n",
        sm.file(diagnostic.span.file).name,
        start.0.line,
        start.0.col
    ));

    let mut annotations: BTreeMap<(u32, u32), Vec<Annotation<'_>>> = BTreeMap::new();
    let mut labels: Vec<&Label> = diagnostic.labels.iter().collect();
    labels.sort_by_key(|label| (label.span.file.0, label.span.start, label.span.end));

    for label in labels {
        let (from, to) = sm.line_col(label.span);
        let mut first_segment = true;
        let mut emitted = false;

        for line in from.line..=to.line {
            let line_start_col = if line == from.line { from.col } else { 1 };
            let line_end_col = if line == to.line {
                to.col
            } else {
                line_char_len(sm, label.span.file, line) + 1
            };
            let width = line_end_col.saturating_sub(line_start_col) as usize;
            if width == 0 {
                continue;
            }

            let message = if first_segment {
                label.message.as_str()
            } else {
                ""
            };
            first_segment = false;
            emitted = true;
            annotations
                .entry((label.span.file.0, line))
                .or_default()
                .push(Annotation {
                    start_col: line_start_col,
                    width,
                    message,
                });
        }

        if !emitted {
            annotations
                .entry((label.span.file.0, from.line))
                .or_default()
                .push(Annotation {
                    start_col: from.col,
                    width: 1,
                    message: label.message.as_str(),
                });
        }
    }

    let mut gutter_width = digit_count(start.0.line);
    for ((_, line), segment) in &annotations {
        gutter_width = gutter_width.max(digit_count(*line));
        if let Some(first) = segment.first() {
            gutter_width = gutter_width.max(digit_count(first.start_col));
        }
    }
    for suggestion in &diagnostic.suggestions {
        let (from, to) = sm.line_col(suggestion.span);
        gutter_width = gutter_width
            .max(digit_count(from.line))
            .max(digit_count(to.line));
    }
    let pad = " ".repeat(gutter_width + 1);

    out.push_str(&format!("{}|\n", pad));
    for ((file_id, line), mut segment) in annotations {
        out.push_str(&format!(
            "{:>width$} | {}\n",
            line,
            sm.line_text(FileId(file_id), line),
            width = gutter_width
        ));
        segment.sort_by_key(|annotation| annotation.start_col);
        for annotation in segment {
            let spaces = " ".repeat(annotation.start_col.saturating_sub(1) as usize);
            let carets = "^".repeat(annotation.width);
            if annotation.message.is_empty() {
                out.push_str(&format!("{}| {}{}\n", pad, spaces, carets));
            } else {
                out.push_str(&format!(
                    "{}| {}{} {}\n",
                    pad, spaces, carets, annotation.message
                ));
            }
        }
    }

    for note in &diagnostic.notes {
        out.push_str(&format!("   = note: {}\n", note));
    }

    for suggestion in &diagnostic.suggestions {
        out.push_str(&format!("   = 建议: {}\n", suggestion.message));
        let (from, to) = sm.line_col(suggestion.span);
        for line in from.line..=to.line {
            out.push_str(&format!(
                "{}| - {}\n",
                pad,
                sm.line_text(FileId(suggestion.span.file.0), line)
            ));
        }
        for replacement in suggestion.replacement.split('\n') {
            let replacement = replacement.strip_suffix('\r').unwrap_or(replacement);
            out.push_str(&format!("{}| + {}\n", pad, replacement));
        }
    }

    if explain::lookup(diagnostic.code).is_some() {
        out.push_str(&format!(
            "   = hint: run `lumina --explain {}` for details\n",
            diagnostic.code
        ));
    }

    out
}

/// Renders a diagnostic with colors when the output supports them.
///
/// Color output is not implemented yet; this version delegates to [`render`].
pub fn render_with_color(diagnostic: &Diagnostic, sm: &SourceMap) -> String {
    render(diagnostic, sm)
}
