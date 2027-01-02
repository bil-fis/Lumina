//! Runtime internationalization for diagnostics, help text and hover docs.

use std::collections::HashMap;
use std::sync::RwLock;

/// Static embedded translation table used before an external `.i18n` section
/// is registered (Part B replaces this with the compiled locale bundle).
static BUILTIN: &[(&str, &str, &str)] = &[
    ("en", "LUM0304.message", "type mismatch"),
    ("en", "LUM0304.label", "expected {expected}, found {got}"),
    (
        "en",
        "LUM0304.note",
        "expected {expected}, found {got}",
    ),
    (
        "en",
        "LUM0304.note.0",
        "expected {expected}, found {got}",
    ),
    ("en", "LUM0304.hint", "use `as` or explicit cast `(T)x`"),
    (
        "en",
        "LUM0000.hint",
        "run `lumina --explain {code}` for details",
    ),
    ("en", "LUM0305.message", "Undefined identifier."),
    ("en", "LUM0305.label", "undefined identifier `{name}`"),
    ("en", "help.title", "Lumina compiler"),
    ("en", "help.usage", "USAGE:"),
    ("en", "help.subcommands_title", "SUBCOMMANDS:"),
    ("en", "help.options_title", "OPTIONS:"),
    ("en", "help.examples", "EXAMPLES:"),
    (
        "en",
        "help.subcommands.check",
        "Type-check source files without generating output",
    ),
    (
        "en",
        "help.subcommands.run",
        "Compile and run a Lumina source file",
    ),
    (
        "en",
        "help.subcommands.build",
        "Compile to a native executable",
    ),
    (
        "en",
        "help.subcommands.explain",
        "Show details for an error code",
    ),
    ("en", "help.options.dump_ast", "Print parsed AST to stdout"),
    (
        "en",
        "help.options.explain",
        "Show details for an error code",
    ),
    ("en", "help.options.help", "Print this help"),
    ("en", "help.options.version", "Print version"),
    ("zh-CN", "LUM0304.message", "类型不匹配"),
    ("zh-CN", "LUM0304.label", "期望 {expected}，实际 {got}"),
    (
        "zh-CN",
        "LUM0304.note",
        "期望 {expected}，实际 {got}",
    ),
    (
        "zh-CN",
        "LUM0304.note.0",
        "期望 {expected}，实际 {got}",
    ),
    ("zh-CN", "LUM0304.hint", "使用 `as` 或显式转换 `(T)x`"),
    (
        "zh-CN",
        "LUM0000.hint",
        "运行 `lumina --explain {code}` 查看详情",
    ),
    ("zh-CN", "LUM0305.message", "未定义的标识符"),
    ("zh-CN", "LUM0305.label", "未定义的标识符 `{name}`"),
    ("zh-CN", "help.title", "Lumina 编译器"),
    ("zh-CN", "help.usage", "用法："),
    ("zh-CN", "help.subcommands_title", "子命令："),
    ("zh-CN", "help.options_title", "选项："),
    ("zh-CN", "help.examples", "示例："),
    ("zh-CN", "help.subcommands.check", "类型检查"),
    ("zh-CN", "help.subcommands.run", "编译并运行 Lumina 源文件"),
    ("zh-CN", "help.subcommands.build", "编译到原生可执行文件"),
    ("zh-CN", "help.subcommands.explain", "显示错误码的详细信息"),
    ("zh-CN", "help.options.dump_ast", "输出解析后的 AST"),
    ("zh-CN", "help.options.explain", "显示错误码的详细信息"),
    ("zh-CN", "help.options.help", "输出帮助信息"),
    ("zh-CN", "help.options.version", "输出版本"),
    (
        "zh-CN",
        "hover.System.Console.WriteLine.summary",
        "向标准输出写入一行文本。",
    ),
    (
        "zh-CN",
        "hover.System.Console.WriteLine.params.msg",
        "要写入的字符串",
    ),
    ("en", "severity.error", "error"),
    ("en", "severity.warning", "warning"),
    ("en", "severity.info", "info"),
    ("en", "severity.hint", "hint"),
    ("en", "label.note", "note"),
    ("en", "label.hint", "hint"),
    ("en", "label.suggestion", "suggestion"),
    ("zh-CN", "severity.error", "错误"),
    ("zh-CN", "severity.warning", "警告"),
    ("zh-CN", "severity.info", "信息"),
    ("zh-CN", "severity.hint", "提示"),
    ("zh-CN", "label.note", "附注"),
    ("zh-CN", "label.hint", "提示"),
    ("zh-CN", "label.suggestion", "建议"),
    (
        "en",
        "cli.compile_failed",
        "could not compile due to {count} error(s)",
    ),
    ("en", "cli.warnings_emitted", "{count} warning(s) emitted"),
    (
        "en",
        "help.options.tier",
        "Execution tier for run: interp|jit|auto (default auto)",
    ),
    (
        "en",
        "help.options.lang",
        "Language for diagnostics and help (e.g. zh-CN)",
    ),
    (
        "en",
        "help.options.dump_doc",
        "Print extracted documentation to stdout",
    ),
    ("en", "help.options.deny_warnings", "Treat warnings as errors"),
    (
        "en",
        "help.subcommands.explain_suffix",
        "(e.g. `lumina --explain LUM0304`)",
    ),
    (
        "zh-CN",
        "help.subcommands.explain_suffix",
        "（例如 `lumina --explain LUM0304`）",
    ),
    ("zh-CN", "cli.compile_failed", "编译失败，共 {count} 个错误"),
    ("zh-CN", "cli.warnings_emitted", "共 {count} 个警告"),
    ("en", "LUM0201.message", "Invalid number literal"),
    ("en", "LUM0201.label", "Invalid number literal"),
    ("zh-CN", "LUM0201.message", "无效的数字字面量"),
    ("zh-CN", "LUM0201.label", "无效的数字字面量"),
    (
        "en",
        "LUM0201.separator.message",
        "Invalid numeric separator",
    ),
    ("en", "LUM0201.separator.label", "Invalid numeric separator"),
    ("zh-CN", "LUM0201.separator.message", "无效的数字分隔符"),
    ("zh-CN", "LUM0201.separator.label", "无效的数字分隔符"),
    ("en", "LUM0202.message", "Invalid numeric suffix"),
    ("en", "LUM0202.label", "Invalid numeric suffix"),
    ("zh-CN", "LUM0202.message", "无效的数字后缀"),
    ("zh-CN", "LUM0202.label", "无效的数字后缀"),
    (
        "en",
        "LUM0201.explain",
        "Invalid number literal. Check digit separators and suffixes (`f`, `d`, `L`).\nExample: `1__000` or `0xGG`.",
    ),
    (
        "zh-CN",
        "LUM0201.explain",
        "无效的数字字面量。请检查数字分隔符与后缀（`f`、`d`、`L`）。\n示例：`1__000` 或 `0xGG`。",
    ),
    (
        "en",
        "LUM0201.separator.explain",
        "Invalid numeric separator.\n\nA `_` cannot appear at the start or end of a numeric literal.",
    ),
    (
        "zh-CN",
        "LUM0201.separator.explain",
        "无效的数字分隔符。\n\n`_` 不能出现在数字字面量的开头或结尾。",
    ),
    (
        "en",
        "LUM0202.explain",
        "Invalid numeric suffix.\n\nA numeric literal has an unrecognized suffix (e.g. 0xGG). Check the suffix after a numeric literal.",
    ),
    (
        "zh-CN",
        "LUM0202.explain",
        "无效的数字后缀。\n\n数字字面量带有无法识别的后缀（例如 0xGG）。请检查数字字面量后面的后缀。",
    ),
    (
        "en",
        "LUM0305.explain",
        "Undefined identifier.\n\nA name is used before it is declared, is misspelled, or is not in scope.\nCommon causes:\n  - Typo in a variable or type name\n  - Missing `import` for the namespace that defines it\n  - Using a local outside its block\n\nExample:\n  Console.WriteLine(missing);   // LUM0305: undefined identifier\n\nSee also: LUM0501 (undefined type), LUM0303 (undefined member).",
    ),
    (
        "zh-CN",
        "LUM0305.explain",
        "未定义的标识符。\n\n名称在使用前未声明、拼写错误或不在作用域内。\n常见原因：\n  - 变量名或类型名拼写错误\n  - 缺少定义该名称的命名空间的 `import`\n  - 在代码块之外使用局部变量\n\n示例：\n  Console.WriteLine(missing);   // LUM0305: 未定义的标识符\n\n参见：LUM0501（未定义的类型）、LUM0303（未定义的成员）。",
    ),
    ("en", "LUM0307.message", "return type mismatch"),
    (
        "en",
        "LUM0307.label",
        "return type mismatch: expected {expected}, found {got}",
    ),
    (
        "en",
        "LUM0307.explain",
        "Return type mismatch.\n\nThe returned expression's type does not match the function's declared return type.",
    ),
    ("zh-CN", "LUM0307.message", "返回类型不匹配"),
    (
        "zh-CN",
        "LUM0307.label",
        "返回类型不匹配：期望 {expected}，实际 {got}",
    ),
    (
        "zh-CN",
        "LUM0307.explain",
        "返回类型不匹配。\n\n返回表达式的类型与函数声明的返回类型不一致。",
    ),
    (
        "en",
        "LUM0402.explain",
        "Unexpected token.\n\nThe parser found a token where the grammar expected something else. Common causes:\n  - Missing semicolon, comma, or closing bracket\n  - Unbalanced parentheses or braces\n  - Misspelled keyword\n\nExample:\n  var int x = 1   // LUM0402: expected ';'",
    ),
    (
        "zh-CN",
        "LUM0402.explain",
        "意外的标记。\n\n解析器在此处遇到了语法不期望的标记。常见原因：\n  - 缺少分号、逗号或右括号\n  - 圆括号或花括号不配对\n  - 关键字拼写错误\n\n示例：\n  var int x = 1   // LUM0402: 期望 ';'",
    ),
    ("en", "LUM0510.message", "Inheritance cycle. A type directly or indirectly inherits from itself."),
    ("en", "LUM0510.label", "Inheritance cycle. A type directly or indirectly inherits from itself."),
    (
        "en",
        "LUM0510.explain",
        "Inheritance cycle.\n\nA type directly or indirectly inherits from itself.",
    ),
    ("zh-CN", "LUM0510.message", "继承环"),
    ("zh-CN", "LUM0510.label", "继承环"),
    (
        "zh-CN",
        "LUM0510.explain",
        "继承环。\n\n某个类型直接或间接继承自身。",
    ),
    (
        "en",
        "LUM0705.explain",
        "Standard-library mark misuse.\n\n@LuminaStd marks a type as part of the Lumina standard library. It is reserved for stdlib source files.",
    ),
    (
        "zh-CN",
        "LUM0705.explain",
        "标准库标记误用。\n\n@LuminaStd 用于将类型标记为 Lumina 标准库的一部分，仅保留给标准库源文件使用。",
    ),
    (
        "en",
        "packager.read_failed",
        "error: cannot read '{input}': {error}",
    ),
    ("en", "packager.not_pe", "error: '{input}' is not a PE image"),
    ("en", "packager.build_failed", "error: cannot build DLL: {error}"),
    (
        "en",
        "packager.write_failed",
        "error: cannot write '{output}': {error}",
    ),
    (
        "en",
        "packager.packed",
        "packed {input} ({input_bytes} bytes) -> {output} ({output_bytes} bytes)",
    ),
    (
        "en",
        "bootstrap.only_windows",
        "luminabase: only Windows is supported in L3e; Linux ELF bootstrap is L3h",
    ),
    (
        "en",
        "bootstrap.no_static_runtime",
        "luminabase: built without the static runtime",
    ),
    (
        "zh-CN",
        "packager.read_failed",
        "错误：无法读取 '{input}'：{error}",
    ),
    ("zh-CN", "packager.not_pe", "错误：'{input}' 不是 PE 镜像"),
    ("zh-CN", "packager.build_failed", "错误：无法构建 DLL：{error}"),
    (
        "zh-CN",
        "packager.write_failed",
        "错误：无法写入 '{output}'：{error}",
    ),
    (
        "zh-CN",
        "packager.packed",
        "打包 {input}（{input_bytes} 字节）→ {output}（{output_bytes} 字节）",
    ),
    (
        "zh-CN",
        "bootstrap.only_windows",
        "luminabase：L3e 仅支持 Windows；Linux ELF 引导器见 L3h",
    ),
    (
        "zh-CN",
        "bootstrap.no_static_runtime",
        "luminabase：构建时未链接静态运行时",
    ),
];

static EXPLICIT_LANG: RwLock<Option<String>> = RwLock::new(None);

/// Registers a compiled `.i18n` section blob (Part B).
static SECTION: RwLock<Option<&'static [u8]>> = RwLock::new(None);

/// Initializes locale selection from the environment and registers the
/// embedded `.i18n` section when present.
pub fn init() {
    register_section_bytes(section_bytes());
}

/// Registers a `.i18n` section payload for runtime lookups.
pub fn register_section_bytes(bytes: Option<&'static [u8]>) {
    if let Ok(mut guard) = SECTION.write() {
        *guard = bytes;
    }
}

/// Returns the `.i18n` section embedded in the executable, if any.
fn section_bytes() -> Option<&'static [u8]> {
    #[cfg(all(target_os = "windows", feature = "i18n-section"))]
    {
        extern "C" {
            #[link_name = "__lumina_i18n_start"]
            static START: u8;
            #[link_name = "__lumina_i18n_end"]
            static END: u8;
        }
        let start = &raw const START as *const u8;
        let end = &raw const END as *const u8;
        if end > start {
            // SAFETY: linker symbols bound a contiguous static byte range.
            return Some(unsafe {
                std::slice::from_raw_parts(start, end.offset_from(start) as usize)
            });
        }
    }
    None
}

/// Sets an explicit language (e.g. `--lang=zh-CN`), overriding the environment.
pub fn set_lang(lang: Option<String>) {
    if let Ok(mut guard) = EXPLICIT_LANG.write() {
        *guard = lang;
    }
}

/// Returns the active language tag, normalized to its base form when needed.
///
/// Priority (highest first):
/// 1. `--lang` (set via [`set_lang`])
/// 2. `LUMINA_CLI_LOCALE` environment variable
/// 3. `locale` in `lumina.cfg` next to the running executable
/// 4. `LUMINA_LANG` environment variable
/// 5. Operating system UI locale (Win32 `GetUserDefaultLocaleName` on Windows)
/// 6. `LC_ALL` / `LC_MESSAGES` / `LANG` / built-in `"en"`
pub fn current_lang() -> &'static str {
    if let Ok(guard) = EXPLICIT_LANG.read() {
        if let Some(lang) = guard.as_ref() {
            return leak_lang(lang);
        }
    }
    if let Ok(value) = std::env::var("LUMINA_CLI_LOCALE") {
        if !value.trim().is_empty() {
            return leak_lang(value.trim());
        }
    }
    if let Some(lang) = cfg_locale() {
        return leak_lang(&lang);
    }
    if let Ok(value) = std::env::var("LUMINA_LANG") {
        if !value.trim().is_empty() {
            return leak_lang(value.trim());
        }
    }
    if let Some(lang) = os_locale() {
        return leak_lang(&lang);
    }
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(value) = std::env::var(key) {
            if !value.trim().is_empty() {
                return leak_lang(value.trim());
            }
        }
    }
    "en"
}

/// Parses `locale = <tag>` (or `locale: <tag>`) from a `lumina.cfg` text.
fn parse_cfg_locale(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, value)) = line.split_once('=').or_else(|| line.split_once(':')) else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("locale") {
            let value = value
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

/// Reads the `locale` setting from `lumina.cfg` next to the current executable.
fn cfg_locale() -> Option<String> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let text = std::fs::read_to_string(dir.join("lumina.cfg")).ok()?;
    parse_cfg_locale(&text)
}

/// Detects the user's OS UI locale as a BCP-47 tag on Windows.
#[cfg(windows)]
fn os_locale() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    const LOCALE_NAME_MAX_LENGTH: usize = 85;
    let mut buffer = [0u16; LOCALE_NAME_MAX_LENGTH];
    let len = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
    if len <= 0 {
        return None;
    }
    let name = String::from_utf16_lossy(&buffer[..len as usize]);
    (!name.is_empty()).then_some(name)
}

/// On non-Windows platforms the `LC_*` / `LANG` environment variables already
/// carry the OS locale; no extra API call is needed.
#[cfg(not(windows))]
fn os_locale() -> Option<String> {
    None
}

/// Normalizes `_` to `-` and maps common base tags to the shipped locale
/// names, while preserving explicit variants such as `zh-CN-kawaii`.
fn normalize_lang(lang: &str) -> String {
    let normalized = lang.replace('_', "-");
    let lower = normalized.to_ascii_lowercase();
    if normalized.split('-').count() <= 2 {
        if lower.starts_with("zh") {
            return "zh-CN".to_owned();
        }
        if lower.starts_with("en") {
            return "en".to_owned();
        }
    }
    normalized
}

fn leak_lang(lang: &str) -> &'static str {
    Box::leak(normalize_lang(lang).into_boxed_str())
}

/// Looks up a translation for `key` in `lang`, falling back to English and
/// then to the built-in table.
pub fn lookup(key: &str, lang: &str) -> Option<&'static str> {
    if let Ok(guard) = SECTION.read() {
        if let Some(blob) = *guard {
            if let Some(text) = lookup_section(blob, key, lang) {
                return Some(text);
            }
            if let Some(text) = lookup_section(blob, key, "en") {
                return Some(text);
            }
        }
    }
    // Prefer the requested language, then English.
    for target in [lang, "en"] {
        if let Some((_, _, text)) = BUILTIN
            .iter()
            .find(|(entry_lang, entry_key, _)| *entry_lang == target && *entry_key == key)
        {
            return Some(text);
        }
    }
    None
}

/// Reads a compiled `.i18n` section blob without allocating.
fn lookup_section(blob: &'static [u8], key: &str, lang: &str) -> Option<&'static str> {
    if blob.len() < 12 || &blob[0..5] != b"LI18N" {
        return None;
    }
    let version = u16::from_le_bytes(blob[5..7].try_into().ok()?);
    if version != 1 {
        return None;
    }
    let lang_count = u16::from_le_bytes(blob[7..9].try_into().ok()?) as usize;
    let default_lang_id = u32::from_le_bytes(blob[9..13].try_into().ok()?) as usize;
    let mut pos = 13usize;
    let mut entries = Vec::with_capacity(lang_count);
    for _ in 0..lang_count {
        let id = read_u32(blob, pos)? as usize;
        let name_off = read_u32(blob, pos + 4)? as usize;
        let name_len = read_u32(blob, pos + 8)? as usize;
        let _english_off = read_u32(blob, pos + 12)? as usize;
        let _english_len = read_u32(blob, pos + 16)? as usize;
        let msg_count = read_u32(blob, pos + 20)? as usize;
        let msg_table_off = read_u32(blob, pos + 24)? as usize;
        pos += 28;
        entries.push((id, name_off, name_len, msg_count, msg_table_off));
    }
    let pool_start = pos + entries.iter().map(|entry| entry.3 * 16).sum::<usize>();
    let chosen = entries
        .iter()
        .find(|(_, off, len, _, _)| read_str(blob, pool_start + *off, *len) == Some(lang))
        .or_else(|| {
            entries
                .iter()
                .find(|(id, _, _, _, _)| *id == default_lang_id)
        })?;
    let mut table_pos = pos + chosen.4;
    for _ in 0..chosen.3 {
        let key_off = read_u32(blob, table_pos)? as usize;
        let key_len = read_u32(blob, table_pos + 4)? as usize;
        let value_off = read_u32(blob, table_pos + 8)? as usize;
        let value_len = read_u32(blob, table_pos + 12)? as usize;
        table_pos += 16;
        if read_str(blob, pool_start + key_off, key_len) == Some(key) {
            return read_str(blob, pool_start + value_off, value_len);
        }
    }
    None
}

fn read_u32(blob: &[u8], pos: usize) -> Option<u32> {
    let slice = blob.get(pos..pos + 4)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn read_str(blob: &'static [u8], off: usize, len: usize) -> Option<&'static str> {
    let bytes = blob.get(off..off.checked_add(len)?)?;
    std::str::from_utf8(bytes).ok()
}

/// Replaces `{name}` placeholders in a translation template with `args`.
pub fn fill_template(tpl: &str, args: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(tpl.len());
    let mut rest = tpl;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        let Some(close) = tail.find('}') else {
            out.push('{');
            rest = tail;
            continue;
        };
        let key = &tail[..close];
        if let Some(value) = args.get(key) {
            out.push_str(value);
        } else {
            out.push('{');
            out.push_str(key);
            out.push('}');
        }
        rest = &tail[close + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::{normalize_lang, parse_cfg_locale};

    #[test]
    fn normalize_preserves_variants() {
        assert_eq!(normalize_lang("zh_CN"), "zh-CN");
        assert_eq!(normalize_lang("zh-TW"), "zh-CN");
        assert_eq!(normalize_lang("en_US"), "en");
        assert_eq!(normalize_lang("zh-CN-kawaii"), "zh-CN-kawaii");
        assert_eq!(normalize_lang("ja-JP"), "ja-JP");
    }

    #[test]
    fn parse_cfg_locale_reads_simple_key_value() {
        assert_eq!(
            parse_cfg_locale("# comment\nlocale = zh-CN-kawaii\nother = 1\n"),
            Some("zh-CN-kawaii".to_owned())
        );
        assert_eq!(
            parse_cfg_locale("locale: \"en\"\n"),
            Some("en".to_owned())
        );
        assert_eq!(parse_cfg_locale("; no locale here\n"), None);
        assert_eq!(parse_cfg_locale("locale =\n"), None);
    }
}
