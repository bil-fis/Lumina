//! Reads the `Lumina.Runtime` metadata image embedded in `luminart.dll`.
//!
//! The image is a managed PE whose `.text` section holds a CLI header followed
//! by the BSJB metadata root, and whose `.hostmap` section maps `@host` method
//! tokens to host function names. Only the tables needed to recover the
//! standard-library declarations (TypeDef and MethodDef) are decoded.

use std::fmt;

/// Failure while reading a metadata image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataError {
    /// Human-readable description of the malformed image.
    pub message: String,
}

impl MetadataError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for MetadataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for MetadataError {}

/// One method declared by a standard-library type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeMethod {
    /// Declared method name, for example `WriteLine`.
    pub name: String,
    /// ECMA-335 MethodDef token, for example `0x06000005`.
    pub token: u32,
    /// Host function bound through `@host`, when the method is native.
    pub host: Option<String>,
}

/// One standard-library type declared in the metadata image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeType {
    /// Fully qualified name, for example `System.Console`.
    pub full_name: String,
    /// Methods in declaration order.
    pub methods: Vec<RuntimeMethod>,
}

/// Standard-library declarations read from a `Lumina.Runtime` image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeMetadata {
    /// Declared types in metadata order.
    pub types: Vec<RuntimeType>,
    /// `(method_token, host_name)` bindings from the `.hostmap` section.
    pub host_bindings: Vec<(u32, String)>,
}

impl RuntimeMetadata {
    /// Returns the declaration of `full_name`.
    pub fn type_named(&self, full_name: &str) -> Option<&RuntimeType> {
        self.types.iter().find(|info| info.full_name == full_name)
    }
}

fn u16le(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32le(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Returns the data of the named section of a PE image.
fn pe_section<'a>(pe: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    if pe.get(..2)? != b"MZ" {
        return None;
    }
    let nt = u32le(pe, 0x3c)? as usize;
    if pe.get(nt..nt + 4)? != b"PE\0\0" {
        return None;
    }
    let count = u16le(pe, nt + 6)? as usize;
    let optional_size = u16le(pe, nt + 20)? as usize;
    let sections = nt + 24 + optional_size;
    for index in 0..count {
        let header = sections + index * 40;
        let raw_name = pe.get(header..header + 8)?;
        let name_len = raw_name.iter().position(|byte| *byte == 0).unwrap_or(8);
        if &raw_name[..name_len] != name {
            continue;
        }
        // VirtualSize is the exact payload; SizeOfRawData is padded.
        let virtual_size = u32le(pe, header + 8)? as usize;
        let raw_size = u32le(pe, header + 16)? as usize;
        let offset = u32le(pe, header + 20)? as usize;
        let size = if virtual_size == 0 {
            raw_size
        } else {
            virtual_size.min(raw_size)
        };
        return pe.get(offset..offset.checked_add(size)?);
    }
    None
}

/// Reads the `(method_token, host_name)` entries of a `.hostmap` payload.
fn parse_hostmap(payload: &[u8]) -> Result<Vec<(u32, String)>, MetadataError> {
    if payload.get(..5) != Some(b"LHOST") {
        return Err(MetadataError::new("hostmap magic is not LHOST"));
    }
    let count = u32le(payload, 5).ok_or_else(|| MetadataError::new("hostmap count missing"))?;
    let mut at = 9;
    let mut entries = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let token = u32le(payload, at).ok_or_else(|| MetadataError::new("hostmap token"))?;
        let len = u32le(payload, at + 4).ok_or_else(|| MetadataError::new("hostmap length"))?;
        let start = at + 8;
        let end = start + len as usize;
        let name = payload
            .get(start..end)
            .ok_or_else(|| MetadataError::new("hostmap name"))?;
        entries.push((
            token,
            String::from_utf8(name.to_vec())
                .map_err(|_| MetadataError::new("hostmap name is not UTF-8"))?,
        ));
        at = end;
    }
    Ok(entries)
}

/// Layout of the `#~` table stream.
struct Tables<'a> {
    data: &'a [u8],
    strings: &'a [u8],
    rows: [u32; 0x40],
    offsets: [usize; 0x40],
    widths: [usize; 0x40],
    string_width: usize,
    blob_width: usize,
    guid_width: usize,
}

const MODULE: usize = 0x00;
const TYPE_REF: usize = 0x01;
const TYPE_DEF: usize = 0x02;
const FIELD_PTR: usize = 0x03;
const FIELD: usize = 0x04;
const METHOD_PTR: usize = 0x05;
const METHOD_DEF: usize = 0x06;
const PARAM: usize = 0x08;
const MODULE_REF: usize = 0x1a;
const TYPE_SPEC: usize = 0x1b;
const ASSEMBLY_REF: usize = 0x23;

fn index_width(rows: u32) -> usize {
    if rows < 0x1_0000 {
        2
    } else {
        4
    }
}

fn coded_width(rows: &[u32; 0x40], tables: &[usize], tag_bits: u32) -> usize {
    let max = tables.iter().map(|table| rows[*table]).max().unwrap_or(0);
    if u64::from(max) < (1u64 << (16 - tag_bits)) {
        2
    } else {
        4
    }
}

impl<'a> Tables<'a> {
    /// Locates the table stream inside a metadata root beginning with `BSJB`.
    fn new(metadata: &'a [u8], strings: &'a [u8]) -> Result<Self, MetadataError> {
        let version_len = u32le(metadata, 12)
            .ok_or_else(|| MetadataError::new("metadata version length missing"))?
            as usize;
        let base = 16 + (version_len.div_ceil(4)) * 4;
        let stream_count = u16le(metadata, base + 2)
            .ok_or_else(|| MetadataError::new("metadata stream count missing"))?
            as usize;
        let mut at = base + 4;
        let mut tilde = None;
        for _ in 0..stream_count {
            let offset = u32le(metadata, at)
                .ok_or_else(|| MetadataError::new("metadata stream offset missing"))?
                as usize;
            let name_end = metadata[at + 8..]
                .iter()
                .position(|byte| *byte == 0)
                .map(|position| at + 8 + position)
                .ok_or_else(|| MetadataError::new("metadata stream name"))?;
            if &metadata[at + 8..name_end] == b"#~" {
                tilde = Some(offset);
            }
            at = (name_end + 1).div_ceil(4) * 4;
        }
        let tilde = tilde.ok_or_else(|| MetadataError::new("#~ stream missing"))?;
        let data = metadata
            .get(tilde..)
            .ok_or_else(|| MetadataError::new("#~ stream out of range"))?;

        let heap_sizes = *data
            .get(6)
            .ok_or_else(|| MetadataError::new("#~ header truncated"))?;
        let valid = u64::from_le_bytes(
            data.get(8..16)
                .ok_or_else(|| MetadataError::new("#~ valid mask missing"))?
                .try_into()
                .map_err(|_| MetadataError::new("#~ valid mask truncated"))?,
        );
        let mut tables = Self {
            data,
            strings,
            rows: [0; 0x40],
            offsets: [0; 0x40],
            widths: [0; 0x40],
            string_width: if heap_sizes & 0x01 != 0 { 4 } else { 2 },
            blob_width: if heap_sizes & 0x04 != 0 { 4 } else { 2 },
            guid_width: if heap_sizes & 0x02 != 0 { 4 } else { 2 },
        };

        let mut count_at = 24;
        for (table, row) in tables.rows.iter_mut().enumerate() {
            if valid & (1u64 << table) == 0 {
                continue;
            }
            *row = u32le(data, count_at)
                .ok_or_else(|| MetadataError::new("#~ row counts truncated"))?;
            count_at += 4;
        }

        // Table payloads follow the row counts in ascending table order, so the
        // offset of TypeDef/MethodDef needs the width of every earlier table.
        // Later tables are never read, which keeps the schema support minimal.
        let mut offset = count_at;
        for table in 0..=METHOD_DEF {
            if valid & (1u64 << table) == 0 {
                continue;
            }
            let width = tables.width_of(table)?;
            tables.widths[table] = width;
            tables.offsets[table] = offset;
            offset += tables.rows[table] as usize * width;
        }
        // TypeDef/MethodDef must be present for the image to be usable.
        for table in [TYPE_DEF, METHOD_DEF] {
            if valid & (1u64 << table) == 0 {
                return Err(MetadataError::new(format!(
                    "metadata table {table:#04x} missing"
                )));
            }
        }
        Ok(tables)
    }

    /// Byte width of one row of `table`.
    fn width_of(&self, table: usize) -> Result<usize, MetadataError> {
        let string = self.string_width;
        let blob = self.blob_width;
        let guid = self.guid_width;
        let rows = &self.rows;
        let simple = |table: usize| index_width(rows[table]);
        Ok(match table {
            MODULE => 2 + string + 3 * guid,
            TYPE_REF => {
                coded_width(rows, &[MODULE, MODULE_REF, ASSEMBLY_REF, TYPE_REF], 2) + 2 * string
            }
            TYPE_DEF => {
                4 + 2 * string
                    + coded_width(rows, &[TYPE_DEF, TYPE_REF, TYPE_SPEC], 2)
                    + simple(FIELD)
                    + simple(METHOD_DEF)
            }
            FIELD_PTR => simple(FIELD),
            FIELD => 2 + string + blob,
            METHOD_PTR => simple(METHOD_DEF),
            METHOD_DEF => 8 + string + blob + simple(PARAM),
            _ => {
                return Err(MetadataError::new(format!(
                    "table {table:#04x} is not supported before MethodDef"
                )));
            }
        })
    }

    fn string(&self, index: usize) -> String {
        let bytes = &self.strings[index.min(self.strings.len())..];
        let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(0);
        String::from_utf8_lossy(&bytes[..end]).into_owned()
    }

    fn offset_of(&self, table: usize, row: usize) -> Option<usize> {
        Some(self.offsets[table] + row * self.widths[table])
    }

    /// Reads a heap or table index column of the given width.
    fn index(&self, at: usize, width: usize) -> Option<usize> {
        match width {
            2 => Some(u16le(self.data, at)? as usize),
            4 => Some(u32le(self.data, at)? as usize),
            _ => None,
        }
    }
}

/// Reads the standard-library declarations from a `Lumina.Runtime` image.
///
/// `bytes` must be the embedded image returned by `luminart.dll` (a managed PE).
pub fn load_runtime_metadata(bytes: &[u8]) -> Result<RuntimeMetadata, MetadataError> {
    let host_bindings = match pe_section(bytes, b".hostmap") {
        Some(payload) => parse_hostmap(payload)?,
        None => Vec::new(),
    };
    let root = bytes
        .windows(4)
        .position(|window| window == b"BSJB")
        .ok_or_else(|| MetadataError::new("metadata root (BSJB) missing"))?;
    let metadata = &bytes[root..];
    let strings_offset = stream_offset(metadata, b"#Strings")?;
    let strings = metadata
        .get(strings_offset..)
        .ok_or_else(|| MetadataError::new("#Strings out of range"))?;
    let tables = Tables::new(metadata, strings)?;

    let string_width = tables.string_width;
    let method_index_width = index_width(tables.rows[METHOD_DEF]);
    let type_def_width = tables.widths[TYPE_DEF];
    let mut declarations = Vec::with_capacity(tables.rows[TYPE_DEF] as usize);
    for row in 0..tables.rows[TYPE_DEF] as usize {
        let at = tables
            .offset_of(TYPE_DEF, row)
            .ok_or_else(|| MetadataError::new("TypeDef row out of range"))?;
        let name = tables
            .index(at + 4, string_width)
            .ok_or_else(|| MetadataError::new("TypeDef name"))?;
        let namespace = tables
            .index(at + 4 + string_width, string_width)
            .ok_or_else(|| MetadataError::new("TypeDef namespace"))?;
        // `MethodList` is the final TypeDef column and is 1-based.
        let method_list = tables
            .index(at + type_def_width - method_index_width, method_index_width)
            .ok_or_else(|| MetadataError::new("TypeDef method list"))?;
        declarations.push((tables.string(name), tables.string(namespace), method_list));
    }

    let mut names = Vec::with_capacity(tables.rows[METHOD_DEF] as usize);
    for row in 0..tables.rows[METHOD_DEF] as usize {
        let at = tables
            .offset_of(METHOD_DEF, row)
            .ok_or_else(|| MetadataError::new("MethodDef row out of range"))?;
        let name = tables
            .index(at + 8, string_width)
            .ok_or_else(|| MetadataError::new("MethodDef name"))?;
        names.push(tables.string(name));
    }

    let mut types = Vec::with_capacity(declarations.len());
    for (position, (name, namespace, method_list)) in declarations.iter().enumerate() {
        if name.starts_with('<') {
            // Skip `<Module>`, which is not a standard-library declaration.
            continue;
        }
        let start = (*method_list).max(1);
        let end = declarations
            .get(position + 1)
            .map_or(names.len() + 1, |next| next.2.max(1))
            .min(names.len() + 1);
        let mut methods = Vec::new();
        for row in start..end {
            let token = 0x0600_0000 | row as u32;
            let host = host_bindings
                .iter()
                .find(|(bound, _)| *bound == token)
                .map(|(_, host)| host.clone());
            methods.push(RuntimeMethod {
                name: names[row - 1].clone(),
                token,
                host,
            });
        }
        types.push(RuntimeType {
            full_name: if namespace.is_empty() {
                name.clone()
            } else {
                format!("{namespace}.{name}")
            },
            methods,
        });
    }

    Ok(RuntimeMetadata {
        types,
        host_bindings,
    })
}

/// Returns the offset of a metadata stream by name.
fn stream_offset(metadata: &[u8], name: &[u8]) -> Result<usize, MetadataError> {
    let version_len = u32le(metadata, 12)
        .ok_or_else(|| MetadataError::new("metadata version length missing"))?
        as usize;
    let base = 16 + (version_len.div_ceil(4)) * 4;
    let stream_count = u16le(metadata, base + 2)
        .ok_or_else(|| MetadataError::new("metadata stream count missing"))?
        as usize;
    let mut at = base + 4;
    for _ in 0..stream_count {
        let offset = u32le(metadata, at)
            .ok_or_else(|| MetadataError::new("metadata stream offset missing"))?
            as usize;
        let name_end = metadata[at + 8..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| at + 8 + position)
            .ok_or_else(|| MetadataError::new("metadata stream name"))?;
        if &metadata[at + 8..name_end] == name {
            return Ok(offset);
        }
        at = (name_end + 1).div_ceil(4) * 4;
    }
    Err(MetadataError::new(format!(
        "metadata stream {} missing",
        String::from_utf8_lossy(name)
    )))
}
