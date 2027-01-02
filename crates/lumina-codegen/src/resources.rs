//! Windows resource section (`VS_VERSIONINFO`, icons, manifest) generation and PE filling.

use std::path::Path;

use crate::CodegenError;

/// Assembly identity from `[assembly]` / `[package]` in `lumina.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AssemblyConfig {
    /// `[assembly] name` override.
    pub name: Option<String>,
    /// `[package] name` fallback.
    pub package_name: Option<String>,
    /// `[assembly] version` (defaults to 0.0.0.0).
    pub version: [u16; 4],
    /// `[assembly] informational_version` (optional).
    pub informational_version: Option<String>,
}

/// Parses assembly identity from a `lumina.toml` file.
pub fn parse_assembly_config(toml_path: &Path) -> Result<AssemblyConfig, ManifestError> {
    if !toml_path.exists() {
        return Ok(AssemblyConfig::default());
    }
    let text =
        std::fs::read_to_string(toml_path).map_err(|e| ManifestError::Read(e.to_string()))?;
    let value: toml::Value =
        toml::from_str(&text).map_err(|e| ManifestError::Parse(e.to_string()))?;
    let assembly = value.get("assembly");
    let package = value.get("package");
    let name = assembly
        .and_then(|section| section.get("name"))
        .and_then(|value| value.as_str())
        .map(str::to_owned);
    let package_name = package
        .and_then(|section| section.get("name"))
        .and_then(|value| value.as_str())
        .map(str::to_owned);
    let version = match assembly
        .and_then(|section| section.get("version"))
        .and_then(|value| value.as_str())
    {
        Some(raw) => parse_version(raw)?,
        None => [0, 0, 0, 0],
    };
    let informational_version = assembly
        .and_then(|section| section.get("informational_version"))
        .and_then(|value| value.as_str())
        .map(str::to_owned);
    Ok(AssemblyConfig {
        name,
        package_name,
        version,
        informational_version,
    })
}

/// Errors produced while parsing a project manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestError {
    /// The TOML file could not be read.
    Read(String),
    /// The TOML syntax was invalid.
    Parse(String),
    /// The version string is malformed.
    Version(String),
    /// The icon file could not be read.
    Icon(String),
    /// The manifest file could not be read.
    ManifestFile(String),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(message) => write!(f, "cannot read lumina.toml: {message}"),
            Self::Parse(message) => write!(f, "invalid lumina.toml: {message}"),
            Self::Version(message) => write!(f, "invalid version: {message}"),
            Self::Icon(message) => write!(f, "cannot read icon: {message}"),
            Self::ManifestFile(message) => write!(f, "cannot read manifest: {message}"),
        }
    }
}

impl std::error::Error for ManifestError {}

impl From<ManifestError> for CodegenError {
    fn from(error: ManifestError) -> Self {
        Self::Container(error.to_string())
    }
}

/// Project executable metadata from `[executable]` in `lumina.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExecutableManifest {
    /// Four-part version `[major, minor, patch, build]`.
    pub version: [u16; 4],
    /// Company name.
    pub company: String,
    /// Product name.
    pub product: String,
    /// File description.
    pub description: String,
    /// Copyright string.
    pub copyright: String,
    /// Internal name shown in Explorer's Details pane.
    pub internal_name: String,
    /// Original filename shown in Explorer's Details pane.
    pub original_filename: String,
    /// Comments shown in Explorer's Details pane.
    pub comments: String,
    /// Legal trademarks shown in Explorer's Details pane.
    pub legal_trademarks: String,
    /// Product version override (defaults to `version`).
    pub product_version: String,
    /// Serialized `RT_LUMINAC` compiler metadata payload (empty when absent).
    pub compiler_info: Vec<u8>,
    /// Raw bytes of an `.ico` file, when configured.
    pub icon_ico: Option<Vec<u8>>,
    /// Manifest XML, when configured.
    pub manifest_xml: Option<String>,
}

/// Parses `[executable]` from a TOML file.
pub fn parse_manifest(toml_path: &Path) -> Result<ExecutableManifest, ManifestError> {
    if !toml_path.exists() {
        return Ok(ExecutableManifest::default());
    }
    let text =
        std::fs::read_to_string(toml_path).map_err(|e| ManifestError::Read(e.to_string()))?;
    let value: toml::Value =
        toml::from_str(&text).map_err(|e| ManifestError::Parse(e.to_string()))?;
    let Some(section) = value.get("executable") else {
        return Ok(ExecutableManifest::default());
    };
    let get_string = |key: &str| -> String {
        section
            .get(key)
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_owned()
    };

    let version = match section.get("version").and_then(|value| value.as_str()) {
        Some(raw) => parse_version(raw)?,
        None => [0, 0, 0, 0],
    };

    let base = toml_path.parent().unwrap_or(Path::new("."));
    let icon_ico = match section.get("icon").and_then(|value| value.as_str()) {
        Some(icon) => {
            Some(std::fs::read(base.join(icon)).map_err(|e| ManifestError::Icon(e.to_string()))?)
        }
        None => None,
    };
    let manifest_xml = match section.get("manifest").and_then(|value| value.as_str()) {
        Some(manifest) => Some(
            std::fs::read_to_string(base.join(manifest))
                .map_err(|e| ManifestError::ManifestFile(e.to_string()))?,
        ),
        None => None,
    };

    Ok(ExecutableManifest {
        version,
        company: get_string("company"),
        product: get_string("product"),
        description: get_string("description"),
        copyright: get_string("copyright"),
        internal_name: get_string("internal_name"),
        original_filename: get_string("original_filename"),
        comments: get_string("comments"),
        legal_trademarks: get_string("legal_trademarks"),
        product_version: get_string("product_version"),
        compiler_info: Vec::new(),
        icon_ico,
        manifest_xml,
    })
}

/// Parses a dotted version string into four u16 parts (missing parts become 0).
pub fn parse_version(raw: &str) -> Result<[u16; 4], ManifestError> {
    let parts: Vec<&str> = raw.split('.').collect();
    if parts.is_empty() || parts.len() > 4 {
        return Err(ManifestError::Version(format!(
            "expected 1-4 parts, got '{}'",
            raw
        )));
    }
    let mut result = [0u16; 4];
    for (index, part) in parts.iter().enumerate() {
        let value: u32 = part
            .parse()
            .map_err(|_| ManifestError::Version(format!("'{}' is not a number", part)))?;
        if value > u16::MAX as u32 {
            return Err(ManifestError::Version(format!("'{part}' exceeds u16")));
        }
        result[index] = value as u16;
    }
    Ok(result)
}

/// Errors produced while building or filling the resource section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceError {
    /// The section data exceeds the reserved capacity.
    TooLarge { got: usize, capacity: usize },
    /// The icon file is invalid.
    Icon(String),
    /// The PE image is malformed or lacks a `.rsrc` section.
    Malformed(String),
}

impl std::fmt::Display for ResourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { got, capacity } => {
                write!(f, "resource data {got} bytes exceeds {capacity}")
            }
            Self::Icon(message) => write!(f, "invalid icon: {message}"),
            Self::Malformed(message) => write!(f, "malformed PE: {message}"),
        }
    }
}

impl std::error::Error for ResourceError {}

impl From<ResourceError> for CodegenError {
    fn from(error: ResourceError) -> Self {
        Self::Container(error.to_string())
    }
}

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;
const RT_MANIFEST: u32 = 24;

fn push_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn align4(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn utf16_with_null(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for unit in text.encode_utf16() {
        push_u16(&mut out, unit);
    }
    push_u16(&mut out, 0);
    out
}

/// Builds a `VS_VERSIONINFO` value block.
fn build_version_info(manifest: &ExecutableManifest) -> Vec<u8> {
    let fixed = build_fixed_file_info(manifest.version);
    let strings = build_string_file_info(manifest);

    let mut key = utf16_with_null("VS_VERSION_INFO");
    let header_len = 6 + key.len();
    let pad_after_key = (4 - header_len % 4) % 4;
    let children_offset = 6 + key.len() + pad_after_key + fixed.len();
    let pad_after_value = (4 - children_offset % 4) % 4;
    let var_info = build_var_file_info();
    let total = children_offset + pad_after_value + strings.len() + var_info.len();

    let mut out = Vec::with_capacity(total);
    push_u16(&mut out, total as u16);
    push_u16(&mut out, 52); // wValueLength = sizeof(VS_FIXEDFILEINFO)
    push_u16(&mut out, 0); // wType = binary
    out.extend_from_slice(&key);
    key.clear();
    out.resize(out.len() + pad_after_key, 0);
    out.extend_from_slice(&fixed);
    out.resize(out.len() + pad_after_value, 0);
    out.extend_from_slice(&strings);
    out.extend_from_slice(&var_info);
    out
}

/// Builds the 52-byte `VS_FIXEDFILEINFO` value.
fn build_fixed_file_info(version: [u16; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(52);
    push_u32(&mut out, 0xfeef_04bd); // dwSignature
    push_u32(&mut out, 0x0001_0000); // dwStrucVersion
    push_u32(&mut out, ((version[0] as u32) << 16) | version[1] as u32);
    push_u32(&mut out, ((version[2] as u32) << 16) | version[3] as u32);
    push_u32(&mut out, ((version[0] as u32) << 16) | version[1] as u32);
    push_u32(&mut out, ((version[2] as u32) << 16) | version[3] as u32);
    push_u32(&mut out, 0x3f); // dwFileFlagsMask
    push_u32(&mut out, 0); // dwFileFlags
    push_u32(&mut out, 0x0004_0004); // dwFileOS = VOS_NT_WINDOWS32
    push_u32(&mut out, 1); // dwFileType = VFT_APP
    push_u32(&mut out, 0); // dwFileSubtype
    push_u32(&mut out, 0); // dwFileDateMS
    push_u32(&mut out, 0); // dwFileDateLS
    debug_assert_eq!(out.len(), 52);
    out
}

/// Builds one `String` resource block (`wLength/wValueLength/wType/szKey/Value`).
fn build_string(key: &str, value: &str) -> Vec<u8> {
    let key_bytes = utf16_with_null(key);
    let value_bytes = utf16_with_null(value);
    let header = 6 + key_bytes.len();
    let pad = (4 - header % 4) % 4;
    let value_offset = header + pad;
    let total =
        value_offset + value_bytes.len() + ((4 - (value_offset + value_bytes.len()) % 4) % 4);

    let mut out = Vec::with_capacity(total);
    push_u16(&mut out, total as u16);
    push_u16(&mut out, (value_bytes.len() / 2) as u16); // wValueLength in UTF-16 units
    push_u16(&mut out, 1); // wType = text
    out.extend_from_slice(&key_bytes);
    out.resize(out.len() + pad, 0);
    out.extend_from_slice(&value_bytes);
    align4(&mut out);
    out
}

/// Builds a `StringTable` block.
fn build_string_table(entries: Vec<Vec<u8>>) -> Vec<u8> {
    let key = utf16_with_null("040904B0");
    let header = 6 + key.len();
    let pad = (4 - header % 4) % 4;
    let mut body = Vec::new();
    for entry in entries {
        body.extend_from_slice(&entry);
    }
    let total = header + pad + body.len();
    let mut out = Vec::with_capacity(total);
    push_u16(&mut out, total as u16);
    push_u16(&mut out, 0);
    push_u16(&mut out, 1);
    out.extend_from_slice(&key);
    out.resize(out.len() + pad, 0);
    out.extend_from_slice(&body);
    out
}

/// Builds a `StringFileInfo` block with the standard Explorer Details fields.
fn build_string_file_info(manifest: &ExecutableManifest) -> Vec<u8> {
    let version_text = format!(
        "{}.{}.{}.{}",
        manifest.version[0], manifest.version[1], manifest.version[2], manifest.version[3]
    );
    let product_version = if manifest.product_version.is_empty() {
        version_text.as_str()
    } else {
        manifest.product_version.as_str()
    };
    let table = build_string_table(vec![
        build_string("Comments", &manifest.comments),
        build_string("CompanyName", &manifest.company),
        build_string("FileDescription", &manifest.description),
        build_string("FileVersion", &version_text),
        build_string("InternalName", &manifest.internal_name),
        build_string("LegalCopyright", &manifest.copyright),
        build_string("LegalTrademarks", &manifest.legal_trademarks),
        build_string("OriginalFilename", &manifest.original_filename),
        build_string("ProductName", &manifest.product),
        build_string("ProductVersion", product_version),
        build_string("CompilerName", "Lumina"),
        build_string("CompilerVersion", env!("CARGO_PKG_VERSION")),
        build_string("TargetFramework", "Lumina.Runtime/0.1"),
    ]);
    let key = utf16_with_null("StringFileInfo");
    let header = 6 + key.len();
    let pad = (4 - header % 4) % 4;
    let total = header + pad + table.len();
    let mut out = Vec::with_capacity(total);
    push_u16(&mut out, total as u16);
    push_u16(&mut out, 0);
    push_u16(&mut out, 1);
    out.extend_from_slice(&key);
    out.resize(out.len() + pad, 0);
    out.extend_from_slice(&table);
    out
}

/// Builds one binary `Var` block (`wType = 0`, `wValueLength` in bytes).
fn build_var(key: &str, value: &[u8]) -> Vec<u8> {
    let key_bytes = utf16_with_null(key);
    let header = 6 + key_bytes.len();
    let pad = (4 - header % 4) % 4;
    let value_offset = header + pad;
    let total = value_offset + value.len() + ((4 - (value_offset + value.len()) % 4) % 4);
    let mut out = Vec::with_capacity(total);
    push_u16(&mut out, total as u16);
    push_u16(&mut out, value.len() as u16);
    push_u16(&mut out, 0); // binary
    out.extend_from_slice(&key_bytes);
    out.resize(out.len() + pad, 0);
    out.extend_from_slice(value);
    align4(&mut out);
    out
}

/// Builds the `VarFileInfo` block declaring the `040904B0` (en-US, Unicode)
/// translation used by `StringFileInfo`.
///
/// Windows Explorer's Details pane relies on `VarFileInfo\Translation` to
/// locate the string table; without it `FileVersionRaw` is populated but all
/// descriptive strings appear blank.
fn build_var_file_info() -> Vec<u8> {
    let translation = build_var("Translation", &[0x09, 0x04, 0xB0, 0x04]);
    let key = utf16_with_null("VarFileInfo");
    let header = 6 + key.len();
    let pad = (4 - header % 4) % 4;
    let total = header + pad + translation.len();
    let mut out = Vec::with_capacity(total);
    push_u16(&mut out, total as u16);
    push_u16(&mut out, 0);
    push_u16(&mut out, 1);
    out.extend_from_slice(&key);
    out.resize(out.len() + pad, 0);
    out.extend_from_slice(&translation);
    out
}

/// One icon image extracted from an `.ico`: raw data, width, height.
type IconImage = (Vec<u8>, u8, u8);

/// Builds a `GRPICONDIR` from the raw `.ico` bytes.
fn build_icon_group(ico_bytes: &[u8]) -> Result<(Vec<u8>, Vec<IconImage>), ResourceError> {
    let dir = ico::IconDir::read(std::io::Cursor::new(ico_bytes))
        .map_err(|e| ResourceError::Icon(e.to_string()))?;
    let mut group = Vec::new();
    push_u16(&mut group, 0); // reserved
    push_u16(&mut group, 1); // type = icon
    push_u16(&mut group, dir.entries().len() as u16);

    let mut icons = Vec::new();
    for (index, entry) in dir.entries().iter().enumerate() {
        let width = if entry.width() >= 256 {
            0
        } else {
            entry.width() as u8
        };
        let height = if entry.height() >= 256 {
            0
        } else {
            entry.height() as u8
        };
        group.push(width);
        group.push(height);
        group.push(0); // color count
        group.push(0); // reserved
        push_u16(&mut group, 1); // planes
        push_u16(&mut group, 32); // bit count
        push_u32(&mut group, entry.data().len() as u32);
        push_u16(&mut group, (index + 1) as u16); // RT_ICON name id
        icons.push((entry.data().to_vec(), width, height));
    }
    Ok((group, icons))
}

#[derive(Clone)]
struct ResourceItem {
    type_id: u32,
    name_id: u32,
    data: Vec<u8>,
}

/// Generates a complete `.rsrc` section (resource directory tree + data).
pub fn build_resource_section(manifest: &ExecutableManifest) -> Result<Vec<u8>, ResourceError> {
    let mut items = Vec::new();

    // Version info (always present).
    items.push(ResourceItem {
        type_id: RT_VERSION,
        name_id: 1,
        data: build_version_info(manifest),
    });

    // Lumina compiler identity as a custom resource type; keeps the PE section
    // count unchanged while remaining readable by resource viewers and tools.
    if !manifest.compiler_info.is_empty() {
        items.push(ResourceItem {
            type_id: crate::COMPILER_INFO_RESOURCE_ID,
            name_id: 1,
            data: manifest.compiler_info.clone(),
        });
    }

    // Icons, when configured.
    if let Some(ico_bytes) = &manifest.icon_ico {
        let (group, icons) = build_icon_group(ico_bytes)?;
        for (index, (data, _, _)) in icons.iter().enumerate() {
            items.push(ResourceItem {
                type_id: RT_ICON,
                name_id: (index + 1) as u32,
                data: data.clone(),
            });
        }
        items.push(ResourceItem {
            type_id: RT_GROUP_ICON,
            name_id: 1,
            data: group,
        });
    }

    // Manifest XML, when configured.
    if let Some(xml) = &manifest.manifest_xml {
        items.push(ResourceItem {
            type_id: RT_MANIFEST,
            name_id: 1,
            data: xml.as_bytes().to_vec(),
        });
    }

    // Group items by type (preserving first-seen order).
    let mut types: Vec<u32> = Vec::new();
    for item in &items {
        if !types.contains(&item.type_id) {
            types.push(item.type_id);
        }
    }

    // Three-level resource tree: Type -> Name -> Lang -> Data entry -> data.
    // Every IMAGE_RESOURCE_DIRECTORY is 16 bytes (header) + 8 * rows.
    // A Lang directory holds exactly one row, so it is 24 bytes.

    // ---- Pass 1: compute every offset before writing anything ----
    let root_size = 16 + types.len() * 8;
    let mut type_dir_sizes = Vec::new();
    for type_id in &types {
        let count = items.iter().filter(|item| item.type_id == *type_id).count();
        type_dir_sizes.push(16 + count * 8);
    }
    let lang_dir_size = 24usize;
    let lang_dirs_size = items.len() * lang_dir_size;
    let data_entries_size = items.len() * 16;

    let mut type_dir_offsets = Vec::new();
    let mut cursor = root_size;
    for size in &type_dir_sizes {
        type_dir_offsets.push(cursor);
        cursor += *size;
    }
    let mut lang_cursor = cursor;
    let mut data_entry_cursor = lang_cursor + lang_dirs_size;
    let mut data_cursor = data_entry_cursor + data_entries_size;

    let mut lang_offsets = vec![0usize; items.len()];
    let mut data_entry_offsets = vec![0usize; items.len()];
    let mut data_offsets = vec![0usize; items.len()];
    for (index, item) in items.iter().enumerate() {
        lang_offsets[index] = lang_cursor;
        lang_cursor += lang_dir_size;
        data_entry_offsets[index] = data_entry_cursor;
        data_entry_cursor += 16;
        data_offsets[index] = data_cursor;
        data_cursor += item.data.len();
        data_cursor = (data_cursor + 3) & !3; // 4-byte align
    }
    let total_size = data_cursor;

    // ---- Pass 2: write the tree with precomputed offsets ----
    let mut out = vec![0u8; total_size];

    // Root directory (Type layer).
    push_u32_at(&mut out, 0, 0); // Characteristics
    push_u32_at(&mut out, 4, 0); // TimeDateStamp
    push_u16_at(&mut out, 8, 0); // MajorVersion
    push_u16_at(&mut out, 10, 0); // MinorVersion
    push_u16_at(&mut out, 12, 0); // NumberOfNamedEntries
    push_u16_at(&mut out, 14, types.len() as u16); // NumberOfIdEntries

    for (type_index, type_id) in types.iter().enumerate() {
        let type_dir = type_dir_offsets[type_index];
        // Root entry: Name=type id, OffsetToData=type dir (high bit set).
        push_u32_at(&mut out, 16 + type_index * 8, *type_id);
        push_u32_at(
            &mut out,
            16 + type_index * 8 + 4,
            (type_dir as u32) | 0x8000_0000,
        );

        // Type directory (Name layer).
        push_u32_at(&mut out, type_dir, 0);
        push_u32_at(&mut out, type_dir + 4, 0);
        push_u16_at(&mut out, type_dir + 8, 0);
        push_u16_at(&mut out, type_dir + 10, 0);
        push_u16_at(&mut out, type_dir + 12, 0);
        let type_items: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.type_id == *type_id)
            .map(|(index, _)| index)
            .collect();
        push_u16_at(&mut out, type_dir + 14, type_items.len() as u16);

        for (name_index, item_index) in type_items.iter().enumerate() {
            let item = &items[*item_index];
            // Name entry: OffsetToData = Lang directory (high bit set).
            let name_entry = type_dir + 16 + name_index * 8;
            push_u32_at(&mut out, name_entry, item.name_id);
            push_u32_at(
                &mut out,
                name_entry + 4,
                (lang_offsets[*item_index] as u32) | 0x8000_0000,
            );

            // Lang directory: one row with id 0x0409 (en-US).
            let lang = lang_offsets[*item_index];
            push_u32_at(&mut out, lang, 0);
            push_u32_at(&mut out, lang + 4, 0);
            push_u16_at(&mut out, lang + 8, 0);
            push_u16_at(&mut out, lang + 10, 0);
            push_u16_at(&mut out, lang + 12, 0); // NumberOfNamedEntries
            push_u16_at(&mut out, lang + 14, 1); // NumberOfIdEntries
            push_u32_at(&mut out, lang + 16, 0x0409); // Lang id
            push_u32_at(&mut out, lang + 20, data_entry_offsets[*item_index] as u32); // high bit clear -> data entry

            // IMAGE_RESOURCE_DATA_ENTRY.
            let data_entry = data_entry_offsets[*item_index];
            push_u32_at(&mut out, data_entry, data_offsets[*item_index] as u32);
            push_u32_at(&mut out, data_entry + 4, item.data.len() as u32);
            push_u32_at(&mut out, data_entry + 8, 0); // CodePage
            push_u32_at(&mut out, data_entry + 12, 0); // Reserved

            // Resource payload.
            let data_offset = data_offsets[*item_index];
            out[data_offset..data_offset + item.data.len()].copy_from_slice(&item.data);
        }
    }

    Ok(out)
}

fn push_u32_at(out: &mut [u8], offset: usize, value: u32) {
    out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn push_u16_at(out: &mut [u8], offset: usize, value: u16) {
    out[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn read_u16(bytes: &[u8], offset: usize) -> Result<u16, ResourceError> {
    let value: [u8; 2] = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| ResourceError::Malformed(format!("u16 at {offset:#x}")))?
        .try_into()
        .unwrap();
    Ok(u16::from_le_bytes(value))
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, ResourceError> {
    let value: [u8; 4] = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| ResourceError::Malformed(format!("u32 at {offset:#x}")))?
        .try_into()
        .unwrap();
    Ok(u32::from_le_bytes(value))
}

fn write_u32(bytes: &mut [u8], offset: usize, value: u32) -> Result<(), ResourceError> {
    let slot = bytes
        .get_mut(offset..offset + 4)
        .ok_or_else(|| ResourceError::Malformed(format!("write u32 at {offset:#x}")))?;
    slot.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Fills the reserved `.rsrc` section with generated resource data and updates
/// the PE resource data directory.
pub fn fill_resource_section(
    exe_bytes: &mut [u8],
    resource_data: &[u8],
) -> Result<(), ResourceError> {
    let pe = read_u32(exe_bytes, 0x3c)? as usize;
    if exe_bytes.get(pe..pe + 4) != Some(b"PE\0\0") {
        return Err(ResourceError::Malformed("PE signature".to_owned()));
    }
    let coff = pe + 4;
    let section_count = read_u16(exe_bytes, coff + 2)? as usize;
    let optional_size = read_u16(exe_bytes, coff + 16)? as usize;
    let optional = coff + 20;
    let section_table = optional + optional_size;
    let file_alignment = read_u32(exe_bytes, optional + 36)? as usize;

    let mut rsrc = None;
    for index in 0..section_count {
        let header = section_table + index * 40;
        let name = exe_bytes.get(header..header + 8).unwrap_or(&[]);
        let name_len = name.iter().position(|byte| *byte == 0).unwrap_or(8);
        if &name[..name_len] == b".rsrc" {
            rsrc = Some(header);
            break;
        }
    }
    let header = rsrc.ok_or_else(|| ResourceError::Malformed(".rsrc missing".to_owned()))?;
    let raw_offset = read_u32(exe_bytes, header + 20)? as usize;
    let capacity = read_u32(exe_bytes, header + 16)? as usize;
    let rva = read_u32(exe_bytes, header + 12)?;
    // `IMAGE_RESOURCE_DATA_ENTRY.OffsetToData` is an RVA into the image, not
    // an offset relative to `.rsrc`. Patch every leaf entry with the section's
    // virtual address so Windows (and Explorer's Details pane) can find the
    // `RT_VERSION` payload.
    let mut tree = resource_data.to_vec();
    patch_resource_data_rvas(&mut tree, rva)?;
    let aligned = tree.len().div_ceil(file_alignment) * file_alignment;
    if aligned > capacity {
        return Err(ResourceError::TooLarge {
            got: aligned,
            capacity,
        });
    }

    // Clear the reserved section, then write generated resources.
    exe_bytes[raw_offset..raw_offset + capacity].fill(0);
    exe_bytes[raw_offset..raw_offset + tree.len()].copy_from_slice(&tree);

    // Keep VirtualSize/SizeOfRawData at the reserved 256 KB. Shrinking them
    // makes Windows reject the image (same issue as the .lumina section).
    // Only the resource data directory size reflects the generated tree.
    write_u32(exe_bytes, optional + 112 + 2 * 8, rva)?;
    write_u32(exe_bytes, optional + 112 + 2 * 8 + 4, tree.len() as u32)?;

    Ok(())
}

/// Rewrites every `IMAGE_RESOURCE_DATA_ENTRY.OffsetToData` from a
/// section-relative offset into an image RVA.
fn patch_resource_data_rvas(tree: &mut [u8], rsrc_rva: u32) -> Result<(), ResourceError> {
    let mut directories = vec![0usize];
    while let Some(dir) = directories.pop() {
        let count = read_u16(tree, dir + 12)? as usize + read_u16(tree, dir + 14)? as usize;
        for index in 0..count {
            let entry = dir + 16 + index * 8;
            let target = read_u32(tree, entry + 4)?;
            if target & 0x8000_0000 != 0 {
                directories.push((target & 0x7fff_ffff) as usize);
            } else {
                let data_entry = target as usize;
                let offset = read_u32(tree, data_entry)?;
                write_u32(tree, data_entry, offset.wrapping_add(rsrc_rva))?;
            }
        }
    }
    Ok(())
}
