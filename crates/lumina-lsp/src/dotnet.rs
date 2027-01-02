//! Static knowledge base for the `DotNet` CLR interop namespace.
//!
//! CLR types live outside Lumina's symbol table: `lumina-sema` intentionally
//! resolves `DotNet.*` paths to `SemTy::Error` and lowers them to `Op::CallClr`.
//! This module supplies hover and completion information for the LSP without
//! altering compiler semantics or code generation.

use lumina_diag::{FileId, SourceMap, Span};
use tower_lsp::lsp_types::{
    CompletionItem, CompletionItemKind, Documentation, Hover, HoverContents, MarkupContent,
    MarkupKind,
};

/// Bilingual documentation string for a `DotNet` symbol.
pub(crate) struct Doc {
    pub en: &'static str,
    pub zh: &'static str,
}

impl Doc {
    fn pick(&self, lang: &str) -> &'static str {
        if lang.to_ascii_lowercase().starts_with("zh") {
            self.zh
        } else {
            self.en
        }
    }
}

/// One node in the `DotNet` namespace tree.
pub(crate) enum DotNetNode {
    Namespace {
        signature: &'static str,
        doc: Doc,
        children: &'static [(&'static str, DotNetNode)],
    },
    Type {
        signature: &'static str,
        doc: Doc,
        members: &'static [(&'static str, &'static str, Doc)],
    },
}

impl DotNetNode {
    fn signature(&self) -> &'static str {
        match self {
            Self::Namespace { signature, .. } | Self::Type { signature, .. } => signature,
        }
    }

    fn doc(&self) -> &Doc {
        match self {
            Self::Namespace { doc, .. } | Self::Type { doc, .. } => doc,
        }
    }

    fn child_names(&self) -> Vec<&'static str> {
        match self {
            Self::Namespace { children, .. } => children.iter().map(|(name, _)| *name).collect(),
            Self::Type { members, .. } => members.iter().map(|(name, ..)| *name).collect(),
        }
    }

    fn child(&self, name: &str) -> Option<&'static DotNetNode> {
        match self {
            Self::Namespace { children, .. } => children
                .iter()
                .find(|(child_name, _)| *child_name == name)
                .map(|(_, node)| node),
            Self::Type { .. } => None,
        }
    }

    fn member(&self, name: &str) -> Option<(&'static str, &'static Doc)> {
        match self {
            Self::Type { members, .. } => members
                .iter()
                .find(|(member_name, ..)| *member_name == name)
                .map(|(_, signature, doc)| (*signature, doc)),
            Self::Namespace { .. } => None,
        }
    }
}

pub(crate) const DOTNET_ROOT: DotNetNode = DotNetNode::Namespace {
    signature: "namespace DotNet",
    doc: Doc {
        en: "CLR interoperability namespace. Call .NET types with `DotNet.System.Console.WriteLine(...)` or `DotNet::System.Console.WriteLine(...)`. Member bodies are resolved by the host runtime, not by Lumina's symbol table.",
        zh: "CLR 互操作命名空间。使用 `DotNet.System.Console.WriteLine(...)` 或 `DotNet::System.Console.WriteLine(...)` 调用 .NET 类型；成员由宿主运行时解析，不在 Lumina 符号表中。",
    },
    children: &[
        (
            "System",
            DotNetNode::Namespace {
                signature: "namespace DotNet.System",
                doc: Doc {
                    en: "Core .NET system types.",
                    zh: ".NET 核心系统类型。",
                },
                children: &[
                    (
                        "Console",
                        DotNetNode::Type {
                            signature: "class System.Console",
                            doc: Doc {
                                en: "Standard input/output console access.",
                                zh: "标准输入/输出控制台。",
                            },
                            members: &[
                                (
                                    "WriteLine",
                                    "WriteLine(msg: string) -> void",
                                    Doc {
                                        en: "Writes a line to standard output.",
                                        zh: "向标准输出写入一行文本。",
                                    },
                                ),
                                (
                                    "Write",
                                    "Write(msg: string) -> void",
                                    Doc {
                                        en: "Writes text to standard output without a newline.",
                                        zh: "向标准输出写入文本，不换行。",
                                    },
                                ),
                                (
                                    "ReadLine",
                                    "ReadLine() -> string",
                                    Doc {
                                        en: "Reads a line from standard input.",
                                        zh: "从标准输入读取一行文本。",
                                    },
                                ),
                                (
                                    "ReadKey",
                                    "ReadKey() -> void",
                                    Doc {
                                        en: "Reads a single key press from the console.",
                                        zh: "从控制台读取单次按键。",
                                    },
                                ),
                            ],
                        },
                    ),
                    (
                        "Math",
                        DotNetNode::Type {
                            signature: "class System.Math",
                            doc: Doc {
                                en: "Mathematical constants and functions.",
                                zh: "数学常数与函数。",
                            },
                            members: &[
                                (
                                    "Sqrt",
                                    "Sqrt(value: double) -> double",
                                    Doc {
                                        en: "Returns the square root of a number.",
                                        zh: "返回指定数字的平方根。",
                                    },
                                ),
                                (
                                    "Abs",
                                    "Abs(value: double) -> double",
                                    Doc {
                                        en: "Returns the absolute value of a number.",
                                        zh: "返回指定数字的绝对值。",
                                    },
                                ),
                                (
                                    "Max",
                                    "Max(a: double, b: double) -> double",
                                    Doc {
                                        en: "Returns the larger of two numbers.",
                                        zh: "返回两个数中较大的一个。",
                                    },
                                ),
                                (
                                    "Min",
                                    "Min(a: double, b: double) -> double",
                                    Doc {
                                        en: "Returns the smaller of two numbers.",
                                        zh: "返回两个数中较小的一个。",
                                    },
                                ),
                            ],
                        },
                    ),
                    (
                        "String",
                        DotNetNode::Type {
                            signature: "class System.String",
                            doc: Doc {
                                en: "Immutable sequence of Unicode characters.",
                                zh: "不可变的 Unicode 字符序列。",
                            },
                            members: &[
                                (
                                    "Length",
                                    "Length: int",
                                    Doc {
                                        en: "Number of characters in the string.",
                                        zh: "字符串中的字符数。",
                                    },
                                ),
                                (
                                    "ToUpper",
                                    "ToUpper() -> string",
                                    Doc {
                                        en: "Returns an uppercase copy of the string.",
                                        zh: "返回转换为大写的新字符串。",
                                    },
                                ),
                                (
                                    "ToLower",
                                    "ToLower() -> string",
                                    Doc {
                                        en: "Returns a lowercase copy of the string.",
                                        zh: "返回转换为小写的新字符串。",
                                    },
                                ),
                            ],
                        },
                    ),
                    (
                        "Object",
                        DotNetNode::Type {
                            signature: "class System.Object",
                            doc: Doc {
                                en: "Root type of the .NET type hierarchy.",
                                zh: ".NET 类型层次结构的根类型。",
                            },
                            members: &[(
                                "ToString",
                                "ToString() -> string",
                                Doc {
                                    en: "Returns a string representation of the object.",
                                    zh: "返回对象的字符串表示。",
                                },
                            )],
                        },
                    ),
                    (
                        "Environment",
                        DotNetNode::Type {
                            signature: "class System.Environment",
                            doc: Doc {
                                en: "Provides information about the current environment and process.",
                                zh: "提供当前环境与进程的信息。",
                            },
                            members: &[
                                (
                                    "Args",
                                    "Args: string[]",
                                    Doc {
                                        en: "Command-line arguments passed to the process.",
                                        zh: "传递给进程的命令行参数。",
                                    },
                                ),
                                (
                                    "Exit",
                                    "Exit(code: int) -> void",
                                    Doc {
                                        en: "Terminates the process with an exit code.",
                                        zh: "以指定退出码终止进程。",
                                    },
                                ),
                            ],
                        },
                    ),
                    (
                        "DateTime",
                        DotNetNode::Type {
                            signature: "struct System.DateTime",
                            doc: Doc {
                                en: "Represents a date and time.",
                                zh: "表示日期和时间。",
                            },
                            members: &[
                                (
                                    "Now",
                                    "Now: DateTime",
                                    Doc {
                                        en: "Current local date and time.",
                                        zh: "当前本地日期与时间。",
                                    },
                                ),
                                (
                                    "UtcNow",
                                    "UtcNow: DateTime",
                                    Doc {
                                        en: "Current UTC date and time.",
                                        zh: "当前 UTC 日期与时间。",
                                    },
                                ),
                            ],
                        },
                    ),
                    (
                        "Exception",
                        DotNetNode::Type {
                            signature: "class System.Exception",
                            doc: Doc {
                                en: "Base class for .NET exceptions.",
                                zh: ".NET 异常的基类。",
                            },
                            members: &[(
                                "Message",
                                "Message: string",
                                Doc {
                                    en: "Description of the exception.",
                                    zh: "异常的描述信息。",
                                },
                            )],
                        },
                    ),
                    (
                        "IO",
                        DotNetNode::Namespace {
                            signature: "namespace DotNet.System.IO",
                            doc: Doc {
                                en: "Input/output types.",
                                zh: "输入/输出类型。",
                            },
                            children: &[(
                                "File",
                                DotNetNode::Type {
                                    signature: "class System.IO.File",
                                    doc: Doc {
                                        en: "Static helpers for file operations.",
                                        zh: "文件操作的静态辅助类。",
                                    },
                                    members: &[
                                        (
                                            "ReadAllText",
                                            "ReadAllText(path: string) -> string",
                                            Doc {
                                                en: "Reads the entire contents of a file.",
                                                zh: "读取文件的全部内容。",
                                            },
                                        ),
                                        (
                                            "WriteAllText",
                                            "WriteAllText(path: string, contents: string) -> void",
                                            Doc {
                                                en: "Writes text to a file, replacing its contents.",
                                                zh: "将文本写入文件并覆盖原内容。",
                                            },
                                        ),
                                        (
                                            "Exists",
                                            "Exists(path: string) -> bool",
                                            Doc {
                                                en: "Checks whether a file exists.",
                                                zh: "检查文件是否存在。",
                                            },
                                        ),
                                    ],
                                },
                            )],
                        },
                    ),
                    (
                        "Threading",
                        DotNetNode::Namespace {
                            signature: "namespace DotNet.System.Threading",
                            doc: Doc {
                                en: "Threading and synchronization types.",
                                zh: "线程与同步类型。",
                            },
                            children: &[(
                                "Thread",
                                DotNetNode::Type {
                                    signature: "class System.Threading.Thread",
                                    doc: Doc {
                                        en: "Represents a managed thread.",
                                        zh: "表示托管线程。",
                                    },
                                    members: &[
                                        (
                                            "Start",
                                            "Start() -> void",
                                            Doc {
                                                en: "Starts the thread.",
                                                zh: "启动线程。",
                                            },
                                        ),
                                        (
                                            "Join",
                                            "Join() -> void",
                                            Doc {
                                                en: "Blocks until the thread finishes.",
                                                zh: "阻塞等待线程结束。",
                                            },
                                        ),
                                        (
                                            "Sleep",
                                            "Sleep(milliseconds: int) -> void",
                                            Doc {
                                                en: "Suspends the current thread.",
                                                zh: "挂起当前线程。",
                                            },
                                        ),
                                    ],
                                },
                            )],
                        },
                    ),
                    (
                        "Windows",
                        DotNetNode::Namespace {
                            signature: "namespace DotNet.System.Windows",
                            doc: Doc {
                                en: "Windows desktop UI types (WPF / WinForms).",
                                zh: "Windows 桌面 UI 类型（WPF / WinForms）。",
                            },
                            children: &[
                                (
                                    "Window",
                                    DotNetNode::Type {
                                        signature: "class System.Windows.Window",
                                        doc: Doc {
                                            en: "A WPF top-level window.",
                                            zh: "WPF 顶层窗口。",
                                        },
                                        members: &[
                                            (
                                                "Title",
                                                "Title: string",
                                                Doc {
                                                    en: "Window title.",
                                                    zh: "窗口标题。",
                                                },
                                            ),
                                            (
                                                "Show",
                                                "Show() -> void",
                                                Doc {
                                                    en: "Shows the window.",
                                                    zh: "显示窗口。",
                                                },
                                            ),
                                        ],
                                    },
                                ),
                                (
                                    "Forms",
                                    DotNetNode::Namespace {
                                        signature: "namespace DotNet.System.Windows.Forms",
                                        doc: Doc {
                                            en: "Windows Forms UI types.",
                                            zh: "Windows Forms UI 类型。",
                                        },
                                        children: &[(
                                            "MessageBox",
                                            DotNetNode::Type {
                                                signature: "class System.Windows.Forms.MessageBox",
                                                doc: Doc {
                                                    en: "Displays a modal message dialog.",
                                                    zh: "显示模态消息对话框。",
                                                },
                                                members: &[(
                                                    "Show",
                                                    "Show(text: string) -> void",
                                                    Doc {
                                                        en: "Displays a message box with the given text.",
                                                        zh: "显示包含指定文本的消息框。",
                                                    },
                                                )],
                                            },
                                        )],
                                    },
                                ),
                            ],
                        },
                    ),
                    (
                        "Drawing",
                        DotNetNode::Namespace {
                            signature: "namespace DotNet.System.Drawing",
                            doc: Doc {
                                en: "GDI+ drawing types.",
                                zh: "GDI+ 绘图类型。",
                            },
                            children: &[
                                (
                                    "Rectangle",
                                    DotNetNode::Type {
                                        signature: "struct System.Drawing.Rectangle",
                                        doc: Doc {
                                            en: "Represents a rectangle (X, Y, Width, Height).",
                                            zh: "表示矩形（X、Y、Width、Height）。",
                                        },
                                        members: &[
                                            (
                                                "Width",
                                                "Width: int",
                                                Doc {
                                                    en: "Rectangle width.",
                                                    zh: "矩形宽度。",
                                                },
                                            ),
                                            (
                                                "Height",
                                                "Height: int",
                                                Doc {
                                                    en: "Rectangle height.",
                                                    zh: "矩形高度。",
                                                },
                                            ),
                                        ],
                                    },
                                ),
                                (
                                    "Point",
                                    DotNetNode::Type {
                                        signature: "struct System.Drawing.Point",
                                        doc: Doc {
                                            en: "Represents an (X, Y) coordinate pair.",
                                            zh: "表示 (X, Y) 坐标点。",
                                        },
                                        members: &[],
                                    },
                                ),
                            ],
                        },
                    ),
                ],
            },
        ),
    ],
};

/// Looks up a `DotNet.*` path (normalized with `.` separators).
fn lookup(segments: &[String]) -> Option<&'static DotNetNode> {
    if segments.first().map(String::as_str) != Some("DotNet") {
        return None;
    }
    let mut node = &DOTNET_ROOT;
    for segment in &segments[1..] {
        node = node.child(segment.as_str())?;
    }
    Some(node)
}

/// Splits a dotted (`DotNet.System.Console`) or `::`-qualified
/// (`DotNet::System.Console`) path into segments.
fn split_path(raw: &str) -> Vec<String> {
    raw.replace("::", ".")
        .split('.')
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Extracts the dotted path immediately before `offset`, when it starts with
/// `DotNet`. `trailing_dot` requires the text before the cursor to end in `.`.
fn path_before(sm: &SourceMap, offset: u32, trailing_dot: bool) -> Option<Vec<String>> {
    let text = sm.text(FileId(0)).get(..offset as usize)?;
    let head = if trailing_dot {
        text.trim_end().strip_suffix('.')?
    } else {
        text
    };
    let start = head
        .rfind(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_' && ch != ':' && ch != '.')
        .map_or(0, |pos| pos + 1);
    let segments = split_path(&head[start..]);
    (segments.first().map(String::as_str) == Some("DotNet")).then_some(segments)
}

/// Returns the global `DotNet` namespace completion item.
pub(crate) fn root_completion_item(lang: &str) -> CompletionItem {
    let doc = match &DOTNET_ROOT {
        DotNetNode::Namespace { doc, .. } => doc.pick(lang),
        DotNetNode::Type { .. } => "",
    };
    CompletionItem {
        label: "DotNet".to_owned(),
        kind: Some(CompletionItemKind::MODULE),
        detail: Some("namespace DotNet".to_owned()),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: doc.to_owned(),
        })),
        ..Default::default()
    }
}

/// Returns completion items for `DotNet.` / `DotNet.System.` / member access.
pub(crate) fn completions(sm: &SourceMap, offset: u32, lang: &str) -> Option<Vec<CompletionItem>> {
    let segments = path_before(sm, offset, true)?;
    let node = lookup(&segments)?;
    let items = node
        .child_names()
        .into_iter()
        .map(|name| {
            let detail = node
                .child(name)
                .map(|child| child.signature().to_owned())
                .or_else(|| node.member(name).map(|(signature, _)| signature.to_owned()));
            let documentation = node
                .child(name)
                .map(|child| child.doc().pick(lang))
                .or_else(|| node.member(name).map(|(_, doc)| doc.pick(lang)));
            let kind = if node.child(name).is_some() {
                match node {
                    DotNetNode::Namespace { .. } => CompletionItemKind::MODULE,
                    DotNetNode::Type { .. } => CompletionItemKind::CLASS,
                }
            } else {
                CompletionItemKind::METHOD
            };
            CompletionItem {
                label: name.to_owned(),
                kind: Some(kind),
                detail,
                documentation: documentation.map(|value| {
                    Documentation::MarkupContent(MarkupContent {
                        kind: MarkupKind::Markdown,
                        value: value.to_owned(),
                    })
                }),
                ..Default::default()
            }
        })
        .collect();
    Some(items)
}

/// Returns a hover for any identifier inside a `DotNet.*` path.
pub(crate) fn hover(sm: &SourceMap, offset: u32, lang: &str) -> Option<Hover> {
    let text = sm.text(FileId(0));
    let at = offset as usize;
    if at > text.len() || !text.is_char_boundary(at) {
        return None;
    }
    let is_part = |ch: char| ch.is_ascii_alphanumeric() || ch == '_' || ch == ':' || ch == '.';
    let mut start = at;
    while start > 0 {
        let prev = text[..start].chars().next_back()?;
        if !is_part(prev) {
            break;
        }
        start -= prev.len_utf8();
    }
    let mut end = at;
    while end < text.len() {
        let next = text[end..].chars().next()?;
        if !is_part(next) {
            break;
        }
        end += next.len_utf8();
    }
    let raw = &text[start..end];
    let segments = split_path(raw);
    if segments.first().map(String::as_str) != Some("DotNet") {
        return None;
    }

    // Locate which segment contains `offset` and look up that prefix.
    let mut cursor = start;
    let mut target = 0usize;
    for (index, segment) in segments.iter().enumerate() {
        let relative = raw[cursor - start..].find(segment)?;
        let seg_start = cursor + relative;
        let seg_end = seg_start + segment.len();
        if at >= seg_start && at <= seg_end {
            target = index;
            break;
        }
        cursor = seg_end;
    }
    let (signature, doc) = if let Some(node) = lookup(&segments[..=target]) {
        match node {
            DotNetNode::Namespace { signature, doc, .. }
            | DotNetNode::Type { signature, doc, .. } => (signature.to_string(), doc.pick(lang)),
        }
    } else {
        let parent = lookup(&segments[..target])?;
        let (signature, doc) = parent.member(segments[target].as_str())?;
        (signature.to_owned(), doc.pick(lang))
    };
    let seg_name = segments[target].as_str();
    let seg_start = start + raw.find(seg_name)?;
    let span = Span {
        file: FileId(0),
        start: seg_start as u32,
        end: (seg_start + seg_name.len()) as u32,
    };
    Some(Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: format!("```lumina\n{signature}\n```\n\n{doc}"),
        }),
        range: Some(span_to_range(span, sm)),
    })
}

use crate::backend::span_to_range;
