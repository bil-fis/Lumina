//! Compiler for Lumina `.lumi` locale files into the compact `.i18n` format.
//!
//! This crate is a build-time tool; it is not shipped with `lumina.exe`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

/// Magic bytes of the compiled `.i18n` blob.
pub const MAGIC: &[u8; 5] = b"LI18N";
/// Version of the `.i18n` binary format.
pub const FORMAT_VERSION: u16 = 1;

/// One parsed locale file.
#[derive(Debug, Clone)]
pub struct Locale {
    /// Language tag from `[metadata].language`.
    pub language: String,
    /// Human-readable native name.
    pub name: String,
    /// Human-readable English name.
    pub english_name: String,
    /// Flattened dotted key -> translation pairs.
    pub messages: BTreeMap<String, String>,
}

/// Loads all `*.lumi` files in `dir`, sorted by file name.
pub fn load_locales(dir: &Path) -> Result<Vec<Locale>, String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|error| format!("cannot read {}: {error}", dir.display()))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("lumi"))
        .collect();
    entries.sort();
    if entries.is_empty() {
        return Err(format!("no .lumi files in {}", dir.display()));
    }
    entries.iter().map(|path| load_locale(path)).collect()
}

/// Parses a single `.lumi` file into a [`Locale`].
pub fn load_locale_file(path: &Path) -> Result<Locale, String> {
    load_locale(path)
}

fn load_locale(path: &Path) -> Result<Locale, String> {
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let table: toml::Value = toml::from_str(&text)
        .map_err(|error| format!("invalid TOML in {}: {error}", path.display()))?;
    let root = table
        .as_table()
        .ok_or_else(|| format!("{} must be a TOML table", path.display()))?;
    let metadata = root
        .get("metadata")
        .and_then(|value| value.as_table())
        .ok_or_else(|| format!("{} missing [metadata]", path.display()))?;
    let language = metadata
        .get("language")
        .and_then(|value| value.as_str())
        .ok_or_else(|| format!("{} missing metadata.language", path.display()))?
        .to_owned();
    let name = metadata
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or(&language)
        .to_owned();
    let english_name = metadata
        .get("english_name")
        .and_then(|value| value.as_str())
        .unwrap_or(&name)
        .to_owned();
    let mut messages = BTreeMap::new();
    for (section, value) in root {
        if section == "metadata" {
            continue;
        }
        // `[messages.LUM0304]` flattens to `LUM0304.<field>` (the runtime
        // lookup keys are `LUM0304.message`, `LUM0304.label`, ...).
        if section == "messages" {
            flatten("", value, &mut messages);
        } else {
            flatten(section, value, &mut messages);
        }
    }
    Ok(Locale {
        language,
        name,
        english_name,
        messages,
    })
}

fn flatten(prefix: &str, value: &toml::Value, out: &mut BTreeMap<String, String>) {
    match value {
        toml::Value::Table(table) => {
            for (key, child) in table {
                let key = key.trim_matches('"');
                let full = if prefix.is_empty() {
                    key.to_owned()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&full, child, out);
            }
        }
        toml::Value::String(text) => {
            out.insert(prefix.to_owned(), text.clone());
        }
        _ => {}
    }
}

/// Extracts `{placeholder}` names from a translation template.
pub fn placeholders(text: &str) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let tail = &rest[open + 1..];
        let Some(close) = tail.find('}') else {
            break;
        };
        let name = &tail[..close];
        if !name.is_empty()
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            result.insert(name.to_owned());
        }
        rest = &tail[close + 1..];
    }
    result
}

/// Result of a locale-directory check.
#[derive(Debug, Clone)]
pub struct CheckReport {
    /// Number of (locale, key) translations verified against the reference.
    pub translations: usize,
    /// Non-fatal problems: keys present in a locale but missing from the
    /// reference locale (`en`).
    pub warnings: Vec<String>,
}

/// Checks placeholder syntax, key coverage against `en`, empty `message`
/// values and placeholder parity across locales.
///
/// The reference locale is `en` (falling back to the first file when absent).
/// A key missing from a locale is an **error**; a key not present in the
/// reference is a **warning**. `*.explain` entries hold long-form
/// documentation (which may include code snippets with `{}`), so placeholder
/// validation is skipped for them.
pub fn check_locales_detailed(dir: &Path) -> Result<CheckReport, String> {
    let locales = load_locales(dir)?;
    let reference = locales
        .iter()
        .find(|locale| locale.language == "en")
        .unwrap_or(&locales[0]);
    for locale in &locales {
        for (key, value) in &locale.messages {
            if key.ends_with(".message") && value.trim().is_empty() {
                return Err(format!("{}: empty `message` for `{key}`", locale.language));
            }
            if key.ends_with(".explain") {
                continue;
            }
            let mut rest = value.as_str();
            while let Some(open) = rest.find('{') {
                let tail = &rest[open + 1..];
                let close = tail.find('}').ok_or_else(|| {
                    format!("{}: invalid placeholder in `{key}`", locale.language)
                })?;
                let name = &tail[..close];
                // `{...}` is documentation text (e.g. `\u{...}` escape
                // examples), not a template placeholder.
                if name != "..."
                    && (name.is_empty()
                        || !name
                            .chars()
                            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
                {
                    return Err(format!(
                        "{}: invalid placeholder `{{{name}}}` in `{key}`",
                        locale.language
                    ));
                }
                rest = &tail[close + 1..];
            }
        }
    }
    let mut warnings = Vec::new();
    let mut translations = 0usize;
    for locale in &locales {
        for key in locale.messages.keys() {
            if reference.messages.contains_key(key) {
                translations += 1;
            } else if locale.language != reference.language {
                warnings.push(format!(
                    "{}: extra key `{key}` (not in {})",
                    locale.language, reference.language
                ));
            }
        }
        for (key, reference_value) in &reference.messages {
            let Some(value) = locale.messages.get(key) else {
                return Err(format!("{}: missing key `{key}`", locale.language));
            };
            if key.ends_with(".explain") {
                continue;
            }
            if placeholders(value) != placeholders(reference_value) {
                return Err(format!(
                    "{}: placeholder mismatch for `{key}`: expected {:?}, found {:?}",
                    locale.language,
                    placeholders(reference_value),
                    placeholders(value)
                ));
            }
        }
    }
    Ok(CheckReport {
        translations,
        warnings,
    })
}

/// Runs [`check_locales_detailed`] and returns only the translation count,
/// ignoring warnings; any error still fails.
pub fn check_locales(dir: &Path) -> Result<usize, String> {
    check_locales_detailed(dir).map(|report| report.translations)
}

/// Compiles all `.lumi` files in `dir` into the compact `.i18n` binary blob.
pub fn build_locales(dir: &Path) -> Result<Vec<u8>, String> {
    check_locales(dir)?;
    let locales = load_locales(dir)?;
    let default_id = locales
        .iter()
        .position(|locale| locale.language == "en")
        .unwrap_or(0) as u32;
    let mut pool: Vec<u8> = Vec::new();
    let mut lang_records: Vec<(u32, u32, u32, u32, u32, u32, u32)> = Vec::new();
    let mut msg_tables: Vec<Vec<(u32, u32, u32, u32)>> = Vec::new();
    for (index, locale) in locales.iter().enumerate() {
        // `name` holds the language tag used for runtime lookup (`zh-CN`, `en`),
        // while `english_name` holds the human-readable native name.
        let name_off = pool.len() as u32;
        pool.extend_from_slice(locale.language.as_bytes());
        let english_off = pool.len() as u32;
        pool.extend_from_slice(locale.name.as_bytes());
        let mut table = Vec::new();
        for (key, value) in &locale.messages {
            let key_off = pool.len() as u32;
            pool.extend_from_slice(key.as_bytes());
            let value_off = pool.len() as u32;
            pool.extend_from_slice(value.as_bytes());
            table.push((key_off, key.len() as u32, value_off, value.len() as u32));
        }
        let msg_count = table.len() as u32;
        let msg_table_off = 0u32; // patched below once lang table size is known
        lang_records.push((
            index as u32,
            name_off,
            locale.language.len() as u32,
            english_off,
            locale.name.len() as u32,
            msg_count,
            msg_table_off,
        ));
        msg_tables.push(table);
    }
    let mut blob = Vec::new();
    blob.extend_from_slice(MAGIC);
    blob.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    blob.extend_from_slice(&(locales.len() as u16).to_le_bytes());
    blob.extend_from_slice(&default_id.to_le_bytes());
    let lang_table_end = 13 + locales.len() * 28;
    let mut table_off = lang_table_end;
    for (record, table) in lang_records.iter_mut().zip(&msg_tables) {
        record.6 = (table_off - lang_table_end) as u32;
        table_off += table.len() * 16;
        let (id, name_off, name_len, english_off, english_len, msg_count, msg_table_off) = *record;
        for field in [
            id,
            name_off,
            name_len,
            english_off,
            english_len,
            msg_count,
            msg_table_off,
        ] {
            blob.extend_from_slice(&field.to_le_bytes());
        }
    }
    for table in &msg_tables {
        for (key_off, key_len, value_off, value_len) in table {
            blob.extend_from_slice(&key_off.to_le_bytes());
            blob.extend_from_slice(&key_len.to_le_bytes());
            blob.extend_from_slice(&value_off.to_le_bytes());
            blob.extend_from_slice(&value_len.to_le_bytes());
        }
    }
    blob.extend_from_slice(&pool);
    Ok(blob)
}

/// Writes the compiled `.i18n` file to `output`.
pub fn build_locales_to(dir: &Path, output: &Path) -> Result<usize, String> {
    let blob = build_locales(dir)?;
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    fs::write(output, &blob)
        .map_err(|error| format!("cannot write {}: {error}", output.display()))?;
    Ok(blob.len())
}

/// Generates a template `.lumi` file from documented diagnostic codes.
pub fn extract_template(output: &Path) -> Result<usize, String> {
    let mut out = String::from(
        "[metadata]\nlanguage = \"en\"\nname = \"English\"\nenglish_name = \"English\"\n\n",
    );
    for code in documented_codes() {
        if let Some(description) = lumina_diag::explain::lookup(code) {
            let message = description.lines().next().unwrap_or(description).trim();
            out.push_str(&format!("[messages.{code}]\nmessage = \"{message}\"\n\n"));
        }
    }
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    // Extract stdlib `/// *docs` documentation via `lumina-sema::extract_docs`.
    for (name, source) in lumina_stdlib::embedded::STDLIB_FILES {
        let mut sm = lumina_diag::SourceMap::new();
        let fid = sm.add(*name, *source);
        let pre = lumina_lexer::Preprocessor::run(source, &[])
            .map_err(|error| format!("preprocess {name}: {error:?}"))?;
        let (tokens, _) = lumina_lexer::Lexer::new(&pre.text, fid).tokenize();
        let (ast, _) = lumina_parser::parse_source_file(tokens, fid, &sm);
        let table = lumina_sema::SymbolTable::default();
        let file_doc = lumina_sema::extract_docs(&ast, &table);
        for ty_doc in &file_doc.types {
            if let Some(doc) = &ty_doc.doc {
                if !doc.summary.is_empty() {
                    out.push_str(&format!(
                        "[hover.\"{}\"]\nsummary = \"{}\"\n\n",
                        ty_doc.full_name,
                        esc(&doc.summary)
                    ));
                }
            }
            for member in &ty_doc.members {
                if let Some(doc) = &member.doc {
                    if !doc.summary.is_empty() {
                        out.push_str(&format!(
                            "[hover.\"{}.{}\"]\nsummary = \"{}\"\n\n",
                            ty_doc.full_name,
                            member.name,
                            esc(&doc.summary)
                        ));
                    }
                    if !doc.params.is_empty() {
                        out.push_str(&format!(
                            "[hover.\"{}.{}\".params]\n",
                            ty_doc.full_name, member.name
                        ));
                        for (param, text) in &doc.params {
                            out.push_str(&format!("{param} = \"{}\"\n", esc(text)));
                        }
                        out.push('\n');
                    }
                }
            }
        }
    }
    fs::write(output, &out)
        .map_err(|error| format!("cannot write {}: {error}", output.display()))?;
    Ok(out.len())
}

fn documented_codes() -> Vec<&'static str> {
    let mut codes = Vec::new();
    for number in 0..=9999 {
        let code = format!("LUM{number:04}");
        if let Some(static_code) = lumina_diag::explain::KNOWN_CODES
            .iter()
            .copied()
            .find(|candidate| *candidate == code)
        {
            codes.push(static_code);
        }
    }
    codes
}

/// Returns human-readable statistics for the locale directory: key count,
/// number of covered `LUMxxxx` codes and the keys missing relative to `en`.
pub fn locale_stats(dir: &Path) -> Result<String, String> {
    let locales = load_locales(dir)?;
    let en = locales
        .iter()
        .find(|locale| locale.language == "en")
        .unwrap_or(&locales[0]);
    let lum_prefix = |key: &str| key.starts_with("LUM0");
    let mut lines = Vec::new();
    for locale in &locales {
        let translated = locale
            .messages
            .keys()
            .filter(|key| locale.messages.get(*key) != en.messages.get(*key))
            .count();
        let mut lum_codes: BTreeSet<&str> = BTreeSet::new();
        for key in locale.messages.keys().filter(|key| lum_prefix(key)) {
            if let Some(code) = key.split('.').next() {
                lum_codes.insert(code);
            }
        }
        let missing: Vec<&String> = en
            .messages
            .keys()
            .filter(|key| !locale.messages.contains_key(*key))
            .collect();
        let mut line = format!(
            "{} ({}): {} keys, {} LUM codes covered, {} translated from en",
            locale.language,
            locale.name,
            locale.messages.len(),
            lum_codes.len(),
            translated
        );
        if !missing.is_empty() {
            let shown: Vec<&String> = missing.iter().take(8).copied().collect();
            line.push_str(&format!(
                ", missing {} key(s): {}{}",
                missing.len(),
                shown
                    .iter()
                    .map(|key| key.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
                if missing.len() > shown.len() {
                    ", ..."
                } else {
                    ""
                }
            ));
        }
        lines.push(line);
    }
    Ok(lines.join("\n"))
}

/// Pretty-prints a compiled `.i18n` blob for inspection.
pub fn dump_blob(path: &Path) -> Result<String, String> {
    let blob =
        fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    if blob.len() < 13 || &blob[0..5] != MAGIC {
        return Err("invalid .i18n blob: bad magic".into());
    }
    let version = u16::from_le_bytes(blob[5..7].try_into().unwrap());
    if version != FORMAT_VERSION {
        return Err(format!("unsupported .i18n version {version}"));
    }
    let lang_count = u16::from_le_bytes(blob[7..9].try_into().unwrap()) as usize;
    let default_id = u32::from_le_bytes(blob[9..13].try_into().unwrap()) as usize;
    let mut pos = 13usize;
    let mut langs = Vec::new();
    let mut msg_entries = 0usize;
    for _ in 0..lang_count {
        let id = read_u32(&blob, pos)? as usize;
        let name_off = read_u32(&blob, pos + 4)? as usize;
        let name_len = read_u32(&blob, pos + 8)? as usize;
        let english_off = read_u32(&blob, pos + 12)? as usize;
        let english_len = read_u32(&blob, pos + 16)? as usize;
        let msg_count = read_u32(&blob, pos + 20)? as usize;
        let msg_table_off = read_u32(&blob, pos + 24)? as usize;
        pos += 28;
        msg_entries += msg_count * 16;
        langs.push((
            id,
            (name_off, name_len),
            (english_off, english_len),
            msg_count,
            msg_table_off,
        ));
    }
    let pool_start = pos + msg_entries;
    let mut resolved = Vec::with_capacity(langs.len());
    for (id, (name_off, name_len), (english_off, english_len), msg_count, msg_table_off) in langs {
        let name = read_pool_str(&blob, pool_start, name_off, name_len)?;
        let english = read_pool_str(&blob, pool_start, english_off, english_len)?;
        resolved.push((id, name, english, msg_count, msg_table_off));
    }
    let langs = resolved;
    let mut out = format!(
        "LI18N v{version}, {} language(s), default={default_id}\n",
        langs.len()
    );
    for (id, name, english, msg_count, msg_table_off) in langs {
        out.push_str(&format!(
            "\n[{id}] {name} ({english}) — {msg_count} messages\n"
        ));
        let mut entry_pos = pos + msg_table_off;
        for _ in 0..msg_count {
            let key = read_str(&blob, pool_start, entry_pos)?;
            let value = read_str(&blob, pool_start, entry_pos + 8)?;
            entry_pos += 16;
            out.push_str(&format!("  {key} = {value}\n"));
        }
    }
    Ok(out)
}

fn read_u32(blob: &[u8], pos: usize) -> Result<u32, String> {
    let slice = blob
        .get(pos..pos + 4)
        .ok_or_else(|| "truncated .i18n blob".to_owned())?;
    Ok(u32::from_le_bytes(slice.try_into().unwrap()))
}

fn read_str(blob: &[u8], pool_start: usize, pos: usize) -> Result<String, String> {
    let off = read_u32(blob, pos)? as usize;
    let len = read_u32(blob, pos + 4)? as usize;
    let start = off.checked_add(pool_start).ok_or("invalid offset")?;
    let bytes = blob
        .get(start..start + len)
        .ok_or_else(|| "truncated string pool".to_owned())?;
    std::str::from_utf8(bytes)
        .map(ToOwned::to_owned)
        .map_err(|_| "invalid UTF-8 in string pool".into())
}

fn read_pool_str(blob: &[u8], pool_start: usize, off: usize, len: usize) -> Result<String, String> {
    let start = off.checked_add(pool_start).ok_or("invalid offset")?;
    let bytes = blob
        .get(start..start + len)
        .ok_or_else(|| "truncated string pool".to_owned())?;
    std::str::from_utf8(bytes)
        .map(ToOwned::to_owned)
        .map_err(|_| "invalid UTF-8 in string pool".into())
}

fn esc(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
}
