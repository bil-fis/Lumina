use std::collections::HashSet;

use lumina_diag::{Diagnostic, FileId, Label, Severity, Span};

/// Source text after conditional compilation, with line information intact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreprocessedSource {
    /// Source text with directive lines removed and inactive lines blanked out.
    pub text: String,
    /// Mapping from output line index (0-based) to the original 1-based line.
    pub line_map: Vec<LineMapping>,
    /// All symbols defined by initial flags and by `#define` directives.
    pub defined_symbols: HashSet<String>,
}

/// One entry of [`PreprocessedSource::line_map`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineMapping {
    /// One-based line number in the original source.
    pub original_line: u32,
    /// Whether this line came from macro expansion; always `false` in v1.
    pub from_macro: bool,
}

/// Expands conditional compilation directives before lexing.
#[derive(Debug, Clone, Copy)]
pub struct Preprocessor;

#[derive(Debug)]
struct ConditionalFrame {
    parent_active: bool,
    branch_taken: bool,
    current_active: bool,
    else_seen: bool,
}

impl Preprocessor {
    /// Preprocesses `source`, returning all structural or expression errors.
    pub fn run(
        source: &str,
        initial_defines: &[&str],
    ) -> Result<PreprocessedSource, Vec<Diagnostic>> {
        let mut defined: HashSet<String> = initial_defines
            .iter()
            .map(|name| (*name).to_owned())
            .collect();
        let mut frames: Vec<ConditionalFrame> = Vec::new();
        let mut diagnostics = Vec::new();
        let mut text = String::new();
        let mut line_map = Vec::new();
        let mut line_offset = 0usize;

        for (index, segment) in source.split_inclusive('\n').enumerate() {
            let raw = segment.strip_suffix('\n').unwrap_or(segment);
            let content = raw.strip_suffix('\r').unwrap_or(raw);
            let original_line = index as u32 + 1;
            line_map.push(LineMapping {
                original_line,
                from_macro: false,
            });

            let active = frames.last().is_none_or(|frame| frame.current_active);
            let directive = parse_directive(content);

            if let Some((name, argument)) = directive {
                match name {
                    "define" => {
                        if active {
                            if let Some(symbol) = valid_identifier(argument) {
                                defined.insert(symbol.to_owned());
                            } else {
                                diagnostics.push(error(
                                    "LUM0101",
                                    "invalid #define symbol",
                                    line_offset,
                                    line_offset + content.len(),
                                ));
                            }
                        }
                    }
                    "if" => {
                        let parent_active = active;
                        let mut current_active = false;
                        if parent_active {
                            match evaluate(argument, &defined) {
                                Ok(value) => current_active = value,
                                Err(()) => diagnostics.push(error(
                                    "LUM0101",
                                    "unsupported preprocessor expression",
                                    line_offset,
                                    line_offset + content.len(),
                                )),
                            }
                        }
                        frames.push(ConditionalFrame {
                            parent_active,
                            branch_taken: current_active,
                            current_active,
                            else_seen: false,
                        });
                    }
                    "elif" => match frames.last_mut() {
                        Some(frame) if !frame.else_seen => {
                            let mut current_active = false;
                            if frame.parent_active && !frame.branch_taken {
                                match evaluate(argument, &defined) {
                                    Ok(value) => current_active = value,
                                    Err(()) => diagnostics.push(error(
                                        "LUM0101",
                                        "unsupported preprocessor expression",
                                        line_offset,
                                        line_offset + content.len(),
                                    )),
                                }
                            }
                            frame.current_active = current_active;
                            frame.branch_taken |= current_active;
                        }
                        _ => diagnostics.push(error(
                            "LUM0102",
                            "unexpected #elif",
                            line_offset,
                            line_offset + content.len(),
                        )),
                    },
                    "else" => match frames.last_mut() {
                        Some(frame) if !frame.else_seen => {
                            frame.current_active = frame.parent_active && !frame.branch_taken;
                            frame.branch_taken = true;
                            frame.else_seen = true;
                        }
                        _ => diagnostics.push(error(
                            "LUM0102",
                            "unexpected #else",
                            line_offset,
                            line_offset + content.len(),
                        )),
                    },
                    "endif" => {
                        let unmatched = frames.pop().is_none();
                        if unmatched {
                            diagnostics.push(error(
                                "LUM0102",
                                "unmatched #endif",
                                line_offset,
                                line_offset + content.len(),
                            ));
                        }
                    }
                    _ => {}
                }
                if segment.ends_with('\n') {
                    text.push('\n');
                }
            } else {
                if active {
                    text.push_str(content);
                }
                if segment.ends_with('\n') {
                    text.push('\n');
                }
            }

            line_offset += segment.len();
        }

        if !frames.is_empty() {
            diagnostics.push(error(
                "LUM0102",
                "unterminated #if",
                source.len(),
                source.len(),
            ));
        }

        if diagnostics.is_empty() {
            Ok(PreprocessedSource {
                text,
                line_map,
                defined_symbols: defined,
            })
        } else {
            Err(diagnostics)
        }
    }
}

fn error(code: &'static str, message: &str, start: usize, end: usize) -> Diagnostic {
    let span = Span {
        file: FileId(0),
        start: start as u32,
        end: end as u32,
    };
    Diagnostic {
        code,
        severity: Severity::Error,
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
    }
}

fn parse_directive(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start_matches([' ', '\t']);
    let rest = trimmed.strip_prefix('#')?;
    let rest = rest.trim_start();
    let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
    let (name, argument) = rest.split_at(end);
    Some((name, argument.trim()))
}

fn valid_identifier(text: &str) -> Option<&str> {
    let mut bytes = text.bytes();
    match bytes.next()? {
        b if b.is_ascii_alphabetic() || b == b'_' => {}
        _ => return None,
    }
    if bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        Some(text)
    } else {
        None
    }
}

fn evaluate(expression: &str, defined: &HashSet<String>) -> Result<bool, ()> {
    let mut parser = ExprParser {
        bytes: expression.as_bytes(),
        defined,
        pos: 0,
    };
    let value = parser.parse_or()?;
    parser.skip_space();
    if parser.pos == parser.bytes.len() {
        Ok(value)
    } else {
        Err(())
    }
}

struct ExprParser<'a> {
    bytes: &'a [u8],
    defined: &'a HashSet<String>,
    pos: usize,
}

impl ExprParser<'_> {
    fn skip_space(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn starts_with(&self, text: &[u8]) -> bool {
        self.bytes[self.pos..].starts_with(text)
    }

    fn parse_or(&mut self) -> Result<bool, ()> {
        let mut value = self.parse_and()?;
        loop {
            self.skip_space();
            if !self.starts_with(b"||") {
                return Ok(value);
            }
            self.pos += 2;
            let rhs = self.parse_and()?;
            value |= rhs;
        }
    }

    fn parse_and(&mut self) -> Result<bool, ()> {
        let mut value = self.parse_unary()?;
        loop {
            self.skip_space();
            if !self.starts_with(b"&&") {
                return Ok(value);
            }
            self.pos += 2;
            let rhs = self.parse_unary()?;
            value &= rhs;
        }
    }

    fn parse_unary(&mut self) -> Result<bool, ()> {
        self.skip_space();
        if self.starts_with(b"!") {
            self.pos += 1;
            return Ok(!self.parse_unary()?);
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<bool, ()> {
        self.skip_space();
        if self.starts_with(b"(") {
            self.pos += 1;
            let value = self.parse_or()?;
            self.skip_space();
            if !self.starts_with(b")") {
                return Err(());
            }
            self.pos += 1;
            return Ok(value);
        }

        let start = self.pos;
        let first = *self.bytes.get(start).ok_or(())?;
        if !(first.is_ascii_alphabetic() || first == b'_') {
            return Err(());
        }
        while let Some(&byte) = self.bytes.get(self.pos) {
            if byte.is_ascii_alphanumeric() || byte == b'_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let name = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
        match name {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Ok(self.defined.contains(name)),
        }
    }
}
