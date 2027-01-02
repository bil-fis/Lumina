use lumina_codegen::{
    build_resource_section, fill_resource_section, parse_version, ExecutableManifest,
};
use object::{Object, ObjectSection};

fn manifest(version: [u16; 4]) -> ExecutableManifest {
    ExecutableManifest {
        version,
        company: "My Company".to_owned(),
        product: "My App".to_owned(),
        description: "My application".to_owned(),
        copyright: "Copyright 2026".to_owned(),
        internal_name: "MyApp".to_owned(),
        original_filename: "MyApp.exe".to_owned(),
        comments: String::new(),
        legal_trademarks: String::new(),
        product_version: String::new(),
        compiler_info: Vec::new(),
        icon_ico: None,
        manifest_xml: None,
    }
}

fn utf16_contains(haystack: &[u8], needle: &str) -> bool {
    let encoded: Vec<u8> = needle
        .encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect();
    haystack
        .windows(encoded.len())
        .any(|window| window == encoded)
}

/// Walks the 3-level resource tree and returns the payload offset for `type_id`.
fn resource_data_offset(tree: &[u8], type_id: u32) -> usize {
    let u16at = |at: usize| u16::from_le_bytes(tree[at..at + 2].try_into().unwrap()) as usize;
    let u32at = |at: usize| u32::from_le_bytes(tree[at..at + 4].try_into().unwrap());
    // Root directory: find the entry whose Name == type_id.
    let root_entries = u16at(14);
    let mut type_dir = 0usize;
    for index in 0..root_entries {
        let entry = 16 + index * 8;
        if u32at(entry) == type_id {
            type_dir = (u32at(entry + 4) & 0x7fff_ffff) as usize;
            break;
        }
    }
    assert_ne!(type_dir, 0, "type {type_id} not found");
    // Type directory -> Name entry -> Lang directory (high bit set).
    let name_entry = type_dir + 16;
    let lang_dir = (u32at(name_entry + 4) & 0x7fff_ffff) as usize;
    // Lang directory -> Lang entry -> data entry (high bit clear).
    let lang_entry = lang_dir + 16;
    let data_entry = (u32at(lang_entry + 4) & 0x7fff_ffff) as usize;
    // Data entry -> payload offset.
    u32at(data_entry) as usize
}

#[test]
fn test_parse_version() {
    assert_eq!(parse_version("1.2.3.4").unwrap(), [1, 2, 3, 4]);
    assert_eq!(parse_version("1.2.3").unwrap(), [1, 2, 3, 0]);
    assert_eq!(parse_version("5").unwrap(), [5, 0, 0, 0]);
    assert!(parse_version("1.2.3.4.5").is_err());
}

#[test]
fn test_version_info_structure() {
    let data = build_resource_section(&manifest([1, 2, 3, 4])).unwrap();
    let version = &data[resource_data_offset(&data, 16)..];
    let w_length = u16::from_le_bytes(version[0..2].try_into().unwrap());
    let w_value_length = u16::from_le_bytes(version[2..4].try_into().unwrap());
    let w_type = u16::from_le_bytes(version[4..6].try_into().unwrap());
    assert_eq!(w_value_length, 52);
    assert_eq!(w_type, 0);
    assert!(w_length as usize >= 6);
    assert!(utf16_contains(version, "VS_VERSION_INFO"));
}

#[test]
fn test_version_info_fixed() {
    let data = build_resource_section(&manifest([1, 2, 3, 4])).unwrap();
    // VS_FIXEDFILEINFO starts after 6 + 32 (key) = 38, padded to 40.
    let version_offset = resource_data_offset(&data, 16);
    let fixed = &data[version_offset + 40..];
    let signature = u32::from_le_bytes(fixed[0..4].try_into().unwrap());
    assert_eq!(signature, 0xfeef_04bd);
    let file_version_ms = u32::from_le_bytes(fixed[8..12].try_into().unwrap());
    let file_version_ls = u32::from_le_bytes(fixed[12..16].try_into().unwrap());
    assert_eq!(file_version_ms, 0x0001_0002);
    assert_eq!(file_version_ls, 0x0003_0004);
}

#[test]
fn test_version_info_strings() {
    let data = build_resource_section(&manifest([1, 2, 3, 4])).unwrap();
    for text in [
        "CompanyName",
        "My Company",
        "FileDescription",
        "My application",
        "ProductName",
        "My App",
    ] {
        assert!(utf16_contains(&data, text), "missing string: {text}");
    }
}

#[test]
fn test_version_info_compiler_strings() {
    let data = build_resource_section(&manifest([1, 2, 3, 4])).unwrap();
    for text in [
        "CompilerName",
        "Lumina",
        "CompilerVersion",
        "TargetFramework",
        "Lumina.Runtime/0.1",
    ] {
        assert!(
            utf16_contains(&data, text),
            "missing compiler string: {text}"
        );
    }
}

fn template_exe() -> Vec<u8> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target/release/luminabase.exe");
    if !path.exists() {
        let status = std::process::Command::new("cargo")
            .args(["build", "--release", "-p", "lumina-bootstrap"])
            .status()
            .expect("spawn cargo");
        assert!(status.success());
    }
    std::fs::read(path).unwrap()
}

/// Builds a minimal 16x16 32bpp ICO with one image.
fn minimal_ico() -> Vec<u8> {
    // BITMAPINFOHEADER: 40 bytes, 16x16, 32bpp, XOR + AND masks.
    let mut dib = Vec::new();
    for value in [40u32, 16, 32, 1, 32, 0, 16 * 16 * 4, 0, 0, 0, 0] {
        dib.extend_from_slice(&value.to_le_bytes());
    }
    dib.resize(dib.len() + 16 * 16 * 4, 0); // XOR bitmap
    dib.resize(dib.len() + 16 * 16 / 8, 0); // AND mask

    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes()); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // type = icon
    ico.extend_from_slice(&1u16.to_le_bytes()); // count
    ico.push(16); // width
    ico.push(16); // height
    ico.push(0); // colors
    ico.push(0); // reserved
    ico.extend_from_slice(&1u16.to_le_bytes()); // planes
    ico.extend_from_slice(&32u16.to_le_bytes()); // bpp
    ico.extend_from_slice(&(dib.len() as u32).to_le_bytes());
    ico.extend_from_slice(&22u32.to_le_bytes()); // image offset
    ico.extend_from_slice(&dib);
    ico
}

#[test]
fn test_icon_group() {
    let mut m = manifest([1, 0, 0, 0]);
    m.icon_ico = Some(minimal_ico());
    let data = build_resource_section(&m).expect("build resource with icon");
    // Root has 3 type entries (RT_VERSION, RT_ICON, RT_GROUP_ICON).
    let num_id_entries = u16::from_le_bytes(data[14..16].try_into().unwrap());
    assert_eq!(num_id_entries, 3);
    // GRPICONDIR magic: reserved=0, type=1, count=1 — located in a data blob.
    assert!(
        data.windows(6).any(|window| window == [0, 0, 1, 0, 1, 0]),
        "GRPICONDIR header not found"
    );
}

#[test]
fn test_fill_resource_section() {
    let mut exe = template_exe();
    let resource = build_resource_section(&manifest([1, 2, 3, 4])).unwrap();
    fill_resource_section(&mut exe, &resource).expect("fill resource");

    let file = object::File::parse(&exe[..]).expect("parse filled exe");
    let section = file.section_by_name(".rsrc").expect(".rsrc exists");
    let data = section.data().unwrap();
    // Section keeps its reserved 256 KB size; only the leading bytes hold resources.
    assert!(data.len() >= 256 * 1024);

    // DataDirectory[2] should be non-zero and cover the generated tree.
    let pe = u32::from_le_bytes(exe[0x3c..0x40].try_into().unwrap()) as usize;
    let opt = pe + 24;
    let rsrc_rva = u32::from_le_bytes(exe[opt + 112 + 16..opt + 112 + 20].try_into().unwrap());
    let dir_size = u32::from_le_bytes(exe[opt + 112 + 20..opt + 112 + 24].try_into().unwrap());
    assert_ne!(rsrc_rva, 0);
    assert_eq!(dir_size as usize, resource.len());

    // Each resource data entry must store an RVA (section VA + relative offset),
    // otherwise Windows cannot locate RT_VERSION at all.
    let type_dir = u32::from_le_bytes(data[20..24].try_into().unwrap()) & 0x7fff_ffff;
    let lang_dir = u32::from_le_bytes(
        data[type_dir as usize + 20..type_dir as usize + 24]
            .try_into()
            .unwrap(),
    ) & 0x7fff_ffff;
    let data_entry = u32::from_le_bytes(
        data[lang_dir as usize + 20..lang_dir as usize + 24]
            .try_into()
            .unwrap(),
    ) as usize;
    let data_rva = u32::from_le_bytes(data[data_entry..data_entry + 4].try_into().unwrap());
    let original = u32::from_le_bytes(resource[data_entry..data_entry + 4].try_into().unwrap());
    assert_eq!(data_rva, rsrc_rva + original);
    let payload_offset = (data_rva - rsrc_rva) as usize;
    let version_len =
        u16::from_le_bytes(data[payload_offset..payload_offset + 2].try_into().unwrap());
    assert_eq!(
        version_len as usize,
        resource[data_entry + 4..data_entry + 8]
            .try_into()
            .map(u32::from_le_bytes)
            .unwrap() as usize
    );
}

#[test]
fn test_version_info_includes_explorer_fields() {
    let resource = build_resource_section(&manifest([1, 2, 3, 4])).unwrap();
    // The VS_VERSION_INFO payload is embedded in the resource tree; verify all
    // standard Explorer Details keys and the Translation var are present.
    for text in [
        "VarFileInfo",
        "Translation",
        "StringFileInfo",
        "040904B0",
        "Comments",
        "CompanyName",
        "FileDescription",
        "FileVersion",
        "InternalName",
        "LegalCopyright",
        "LegalTrademarks",
        "OriginalFilename",
        "ProductName",
        "ProductVersion",
        "MyApp",
        "MyApp.exe",
        "1.2.3.4",
    ] {
        assert!(
            utf16_contains(&resource, text),
            "version resource missing {text}"
        );
    }
}

#[test]
fn test_compiler_info_custom_resource() {
    let mut m = manifest([0, 2, 1, 0]);
    m.compiler_info = b"LUMC\x01payload".to_vec();
    let tree = build_resource_section(&m).expect("build resource with compiler info");
    // Root has 2 type entries: RT_VERSION and RT_LUMINAC (0x8001).
    let u16at = |at: usize| u16::from_le_bytes(tree[at..at + 2].try_into().unwrap()) as usize;
    let u32at = |at: usize| u32::from_le_bytes(tree[at..at + 4].try_into().unwrap());
    assert_eq!(u16at(14), 2);
    assert!(
        (0..2).any(|index| u32at(16 + index * 8) == lumina_codegen::COMPILER_INFO_RESOURCE_ID),
        "RT_LUMINAC type entry missing from root directory"
    );
    let mut exe = template_exe();
    fill_resource_section(&mut exe, &tree).expect("fill resource");
    let rsrc = object::File::parse(&exe[..])
        .expect("parse filled exe")
        .section_by_name(".rsrc")
        .expect(".rsrc exists")
        .data()
        .unwrap()
        .to_vec();
    let needle = b"LUMC\x01payload";
    assert!(
        rsrc.windows(needle.len()).any(|w| w == needle),
        "compiler info resource payload missing"
    );
}
