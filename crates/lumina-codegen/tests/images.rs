use lumina_codegen::{CodegenError, ElfImageBuilder, PeImageBuilder, LUMINA_SECTION};
use lumina_lir::Program;
use object::{Object as _, ObjectSection};

fn empty_program() -> Program {
    Program {
        chunks: Vec::new(),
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
    }
}

#[test]
fn test_build_pe_empty_program() {
    let bytes = PeImageBuilder::build(&empty_program(), &Default::default(), None).expect("PE build should succeed");
    assert!(bytes.len() > 64, "PE image should have headers");
    assert_eq!(&bytes[0..2], b"MZ", "PE should start with MZ signature");
}

#[test]
fn test_build_pe_has_lumina_section() {
    let bytes = PeImageBuilder::build(&empty_program(), &Default::default(), None).expect("PE build should succeed");
    let file = object::File::parse(&bytes[..]).expect("generated PE should parse");
    let section = file
        .section_by_name(std::str::from_utf8(LUMINA_SECTION).unwrap())
        .expect(".lumina section should exist");
    let data = section.data().expect("section data readable");
    assert!(!data.is_empty(), ".lumina section should hold the blob");
    assert_eq!(&data[0..4], b"LUMI");
}

#[test]
fn test_build_elf_similar() {
    let bytes = ElfImageBuilder::build(&empty_program()).expect("ELF build should succeed");
    assert_eq!(&bytes[0..4], b"\x7fELF", "ELF magic");
    let file = object::File::parse(&bytes[..]).expect("generated ELF should parse");
    let section = file
        .section_by_name(std::str::from_utf8(LUMINA_SECTION).unwrap())
        .expect(".lumina section should exist");
    let data = section.data().expect("section data readable");
    assert_eq!(&data[0..4], b"LUMI");
}

#[test]
fn test_pe_is_valid_coff() {
    let bytes = PeImageBuilder::build(&empty_program(), &Default::default(), None).expect("PE build should succeed");
    let file = object::File::parse(&bytes[..]).expect("PE should be a valid object file");
    assert_eq!(file.format(), object::BinaryFormat::Pe);
    // L3c metadata requires an I386 PE for the CLR 2.0 metadata layout.
    assert_eq!(file.architecture(), object::Architecture::I386);
}

#[test]
fn test_empty_program_blob_never_errors() {
    // A program with no chunks still serializes into a valid blob.
    let result = lumina_codegen::program_blob(&empty_program());
    assert!(matches!(result, Ok(blob) if blob.starts_with(b"LUMI")));
    let _: Option<CodegenError> = None;
}
