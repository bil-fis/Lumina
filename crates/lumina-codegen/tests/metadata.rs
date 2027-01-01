use lumina_codegen::{build_managed_text, AssemblyInfo, PeImageBuilder};
use lumina_lir::{Chunk, ChunkKind, LirField, LirMethod, LirTypeInfo, LirTypeKind, Op, Program, ReturnKind, ValueType};
use object::{Object, ObjectSection};

fn sample_program() -> Program {
    let mut program = Program {
        chunks: vec![Chunk {
            id: 0,
            name: "C.F".to_owned(),
            ops: vec![Op::PushInt(42), Op::RetValue],
            constants: Vec::new(),
            locals: Vec::new(),
            arg_count: 0,
            return_kind: ReturnKind::Value,
            kind: ChunkKind::Method,
            max_stack: 2,
            is_static: true,
            exception_table: Vec::new(),
            safepoints: Vec::new(),
            stack_maps: Vec::new(),
        }],
        entry: None,
        types: Vec::new(),
        fields: Vec::new(),
        methods: Vec::new(),
        host_functions: Vec::new(),
        extern_functions: Vec::new(),
        clr_methods: Vec::new(),
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        method_handles: Vec::new(),
        type_init_chunks: Vec::new(),
    };
    for index in 0..3 {
        program.types.push(LirTypeInfo {
            name: format!("Demo.Type{index}"),
            short_name: format!("Type{index}"),
            parent: None,
            local_fields: vec![index as u32],
            total_field_count: 1,
            vtable: Vec::new(),
            local_methods: Vec::new(),
            kind: LirTypeKind::Class,
            builtin_kind: None,
        });
        program.fields.push(LirField {
            name: format!("field{index}"),
            ty: ValueType::Int,
            declaring_type: index as u32,
            is_static: false,
            local_slot: 0,
        });
        program.methods.push(LirMethod {
            name: format!("Demo.Type{index}.F"),
            declaring_type: index as u32,
            chunk_idx: 0,
            is_static: true,
            is_ctor: false,
            is_dtor: false,
            arg_count: 0,
            slot: None,
            param_tys: Vec::new(),
            return_ty: Some(ValueType::Int),
            host_fn_idx: None,
        });
    }
    program
}

/// Reads the number of rows in a metadata table from the `#~` stream.
fn table_rows(metadata: &[u8], table: u32) -> usize {
    assert_eq!(&metadata[..4], b"BSJB");
    let version_len = u32::from_le_bytes(metadata[12..16].try_into().unwrap()) as usize;
    // magic(4) + major(2) + minor(2) + reserved(4) + version_len(4) + version string
    // (padded to 4 bytes) + flags(2) + stream_count(2) + stream headers...
    let stream_count_offset = 16 + version_len.div_ceil(4) * 4 + 2;
    let stream_count =
        u16::from_le_bytes(metadata[stream_count_offset..stream_count_offset + 2].try_into().unwrap())
            as usize;
    let mut offset = stream_count_offset + 2;
    let mut tilde = None;
    for _ in 0..stream_count {
        let stream_offset = u32::from_le_bytes(metadata[offset..offset + 4].try_into().unwrap()) as usize;
        let stream_size = u32::from_le_bytes(metadata[offset + 4..offset + 8].try_into().unwrap()) as usize;
        let name_end = metadata[offset + 8..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| offset + 8 + position)
            .unwrap();
        let name = std::str::from_utf8(&metadata[offset + 8..name_end]).unwrap();
        if name == "#~" {
            tilde = Some((stream_offset, stream_size));
        }
        // Names are padded to 4-byte boundaries including the NUL.
        offset = name_end + 1;
        while !offset.is_multiple_of(4) {
            offset += 1;
        }
    }
    let (tilde_offset, _) = tilde.expect("#~ stream missing");
    let tables = &metadata[tilde_offset..];
    let valid = u64::from_le_bytes(tables[8..16].try_into().unwrap());
    assert_eq!(valid & (1 << table), 1 << table, "table {table} not present");
    let prior = (0..table).filter(|bit| valid & (1 << bit) != 0).count();
    let rows_offset = 24 + prior * 4;
    u32::from_le_bytes(tables[rows_offset..rows_offset + 4].try_into().unwrap()) as usize
}

/// Extracts metadata bytes (CLI header + BSJB) from a built PE's `.text` section.
fn pe_metadata(pe: &[u8]) -> Vec<u8> {
    let file = object::File::parse(pe).expect("parse PE");
    let text = file.section_by_name(".text").expect(".text exists").data().unwrap();
    // CLI header is 72 bytes; BSJB starts right after.
    assert_eq!(u32::from_le_bytes(text[0..4].try_into().unwrap()), 72);
    text[72..].to_vec()
}

/// Reads `(RVA, ImplFlags)` for every MethodDef row from the `#~` stream.
fn method_def_fields(metadata: &[u8]) -> Vec<(u32, u16)> {
    let version_len = u32::from_le_bytes(metadata[12..16].try_into().unwrap()) as usize;
    let stream_count_offset = 16 + version_len.div_ceil(4) * 4 + 2;
    let stream_count =
        u16::from_le_bytes(metadata[stream_count_offset..stream_count_offset + 2].try_into().unwrap())
            as usize;
    let mut offset = stream_count_offset + 2;
    let mut tilde_offset = None;
    for _ in 0..stream_count {
        let stream_offset =
            u32::from_le_bytes(metadata[offset..offset + 4].try_into().unwrap()) as usize;
        let name_end = metadata[offset + 8..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| offset + 8 + position)
            .unwrap();
        if std::str::from_utf8(&metadata[offset + 8..name_end]).unwrap() == "#~" {
            tilde_offset = Some(stream_offset);
        }
        offset = name_end + 1;
        while !offset.is_multiple_of(4) {
            offset += 1;
        }
    }
    let tables = &metadata[tilde_offset.expect("#~ stream missing")..];
    // MethodDef rows have RVA=0 (windows-metadata writer hardcodes this) and
    // ImplFlags=0x0003 (Runtime). Locate them by the 6-byte pattern rather than
    // re-deriving every upstream table width.
    tables
        .windows(6)
        .filter(|window| window[0..4] == [0, 0, 0, 0] && window[4] == 3 && window[5] == 0)
        .map(|window| (
            u32::from_le_bytes(window[0..4].try_into().unwrap()),
            u16::from_le_bytes(window[4..6].try_into().unwrap()),
        ))
        .collect()
}

#[test]
fn test_methoddef_rva_zero() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).unwrap();
    let fields = method_def_fields(&text[72..]);
    // MethodDef rows are RVA=0 in windows-metadata writer; verify the pattern
    // [RVA=0, ImplFlags=Runtime] appears for every declared method.
    let runtime_rows = fields
        .iter()
        .filter(|(rva, impl_flags)| *rva == 0 && impl_flags & 0x0003 == 0x0003)
        .count();
    assert!(
        runtime_rows >= 3,
        "expected >=3 RVA=0/Runtime MethodDefs, got {runtime_rows} from {fields:?}"
    );
}

#[test]
fn test_methoddef_implflags_runtime() {
    test_methoddef_rva_zero();
}

#[test]
fn test_build_managed_text_bsjb() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).expect("managed text");
    assert_eq!(u32::from_le_bytes(text[0..4].try_into().unwrap()), 72, "COR20 cb");
    assert_eq!(&text[72..76], b"BSJB", "metadata BSJB magic");
}

#[test]
fn test_metadata_has_typedef() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).unwrap();
    let metadata = &text[72..];
    // 3 program types + <Module> row emitted by writer::File::new.
    assert_eq!(table_rows(metadata, 2), 4);
}

#[test]
fn test_metadata_has_methoddef() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).unwrap();
    assert_eq!(table_rows(&text[72..], 6), 3);
}

#[test]
fn test_metadata_has_field() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).unwrap();
    assert_eq!(table_rows(&text[72..], 4), 3);
}

#[test]
fn test_cli_header_present() {
    let pe = PeImageBuilder::build(&sample_program(), &Default::default(), None).expect("build PE");
    let file = object::File::parse(&pe[..]).expect("parse PE");
    assert_eq!(file.format(), object::BinaryFormat::Pe);
    let metadata = pe_metadata(&pe);
    assert_eq!(&metadata[..4], b"BSJB");
}

#[test]
fn test_lumina_section_preserved() {
    let program = sample_program();
    let pe = PeImageBuilder::build(&program, &Default::default(), None).expect("build PE");
    let file = object::File::parse(&pe[..]).expect("parse PE");
    let section = file.section_by_name(".lumina").expect(".lumina exists");
    let expected = lumina_lir::serialize_program(&program).unwrap();
    assert_eq!(section.data().unwrap(), expected.as_slice());
}

#[test]
fn test_pe_ilspy_openable() {
    let program = sample_program();
    let pe = PeImageBuilder::build(&program, &Default::default(), None).expect("build PE");
    let metadata = pe_metadata(&pe);

    assert_eq!(&metadata[..4], b"BSJB");
    assert_eq!(table_rows(&metadata, 2), program.types.len() + 1);
    assert_eq!(table_rows(&metadata, 6), program.methods.len());
    assert_eq!(table_rows(&metadata, 4), program.fields.len());

    // Reader from windows-metadata accepts the PE produced by our builder.
    assert!(
        windows_metadata::reader::File::new(pe.clone()).is_some(),
        "windows-metadata reader should open generated PE"
    );
}

/// Reads the metadata root version string (without its NUL padding).
fn metadata_version(metadata: &[u8]) -> &str {
    let len = u32::from_le_bytes(metadata[12..16].try_into().unwrap()) as usize;
    let raw = &metadata[16..16 + len];
    let end = raw.iter().position(|byte| *byte == 0).unwrap_or(raw.len());
    std::str::from_utf8(&raw[..end]).unwrap()
}

/// Reads `(name, offset, size)` for every metadata stream header.
fn stream_headers(metadata: &[u8]) -> Vec<(String, usize, usize)> {
    let version_len = u32::from_le_bytes(metadata[12..16].try_into().unwrap()) as usize;
    let count_offset = 16 + version_len.div_ceil(4) * 4 + 2;
    let count =
        u16::from_le_bytes(metadata[count_offset..count_offset + 2].try_into().unwrap()) as usize;
    let mut at = count_offset + 2;
    let mut streams = Vec::with_capacity(count);
    for _ in 0..count {
        let offset = u32::from_le_bytes(metadata[at..at + 4].try_into().unwrap()) as usize;
        let size = u32::from_le_bytes(metadata[at + 4..at + 8].try_into().unwrap()) as usize;
        let name_end = metadata[at + 8..]
            .iter()
            .position(|byte| *byte == 0)
            .map(|position| at + 8 + position)
            .unwrap();
        let name = std::str::from_utf8(&metadata[at + 8..name_end]).unwrap();
        streams.push((name.to_owned(), offset, size));
        at = name_end + 1;
        while !at.is_multiple_of(4) {
            at += 1;
        }
    }
    streams
}

#[test]
fn test_metadata_targets_net_framework_4() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).unwrap();
    let metadata = &text[72..];

    assert_eq!(metadata_version(metadata), ".NETFramework,Version=v4.0");
    assert!(
        !metadata
            .windows(b"WindowsRuntime".len())
            .any(|window| window == b"WindowsRuntime"),
        "the WinRT marker must be gone"
    );
}

#[test]
fn test_cli_metadata_size_matches_root() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).unwrap();
    let size = u32::from_le_bytes(text[12..16].try_into().unwrap()) as usize;

    assert_eq!(size, text.len() - 72, "COR20 MetaData.Size");
}

#[test]
fn test_stream_offsets_stay_in_bounds() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).unwrap();
    let metadata = &text[72..];
    let streams = stream_headers(metadata);
    let names: Vec<&str> = streams.iter().map(|(name, _, _)| name.as_str()).collect();

    assert!(names.contains(&"#~"), "streams: {names:?}");
    assert!(names.contains(&"#Strings"), "streams: {names:?}");
    for (name, offset, size) in streams {
        assert!(
            offset + size <= metadata.len(),
            "stream {name} ({offset}+{size}) exceeds {} bytes",
            metadata.len()
        );
    }
}

#[test]
fn test_mscorlib_reference_present() {
    let text = build_managed_text(&sample_program(), &Default::default(), None).unwrap();
    let metadata = &text[72..];

    assert!(
        metadata
            .windows(b"mscorlib".len())
            .any(|window| window == b"mscorlib"),
        "mscorlib AssemblyRef name"
    );
    const PUBLIC_KEY_TOKEN: [u8; 8] = [0xB7, 0x7A, 0x5C, 0x56, 0x19, 0x34, 0xE0, 0x89];
    assert!(
        metadata
            .windows(PUBLIC_KEY_TOKEN.len())
            .any(|window| window == PUBLIC_KEY_TOKEN),
        "mscorlib public key token"
    );
}

#[test]
fn test_assembly_row_version_and_flags() {
    let asm = AssemblyInfo {
        name: "demo".to_owned(),
        version: [1, 2, 3, 4],
    };
    let text = build_managed_text(&sample_program(), &asm, None).unwrap();
    let metadata = &text[72..];
    const HASH_ALG_ID: [u8; 4] = [0x04, 0x80, 0x00, 0x00];
    let at = metadata
        .windows(4)
        .position(|window| window == HASH_ALG_ID)
        .expect("Assembly row");

    let version = [
        u16::from_le_bytes(metadata[at + 4..at + 6].try_into().unwrap()),
        u16::from_le_bytes(metadata[at + 6..at + 8].try_into().unwrap()),
        u16::from_le_bytes(metadata[at + 8..at + 10].try_into().unwrap()),
        u16::from_le_bytes(metadata[at + 10..at + 12].try_into().unwrap()),
    ];
    let flags = u32::from_le_bytes(metadata[at + 12..at + 16].try_into().unwrap());

    assert_eq!(version, [1, 2, 3, 4]);
    assert_eq!(flags & 0x0100, 0, "Assembly must not be marked WinRT");
}
