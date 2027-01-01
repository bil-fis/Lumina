use lumina_lir::{
    deserialize_program, serialize_program, Chunk, ChunkKind, Op, Program, ReturnKind,
    SerializeError, ValueType, CURRENT_FORMAT_VERSION, MAGIC,
};

fn program(ops: Vec<Op>) -> Program {
    Program {
        chunks: vec![Chunk {
            id: 0,
            name: "test".to_owned(),
            ops,
            constants: Vec::new(),
            locals: Vec::new(),
            arg_count: 0,
            return_kind: ReturnKind::Value,
            kind: ChunkKind::Method,
            max_stack: 4,
            is_static: true,
            exception_table: Vec::new(),
            safepoints: Vec::new(),
            stack_maps: Vec::new(),
        }],
        entry: Some(0),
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
fn test_serialize_empty_program() {
    let empty = Program {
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
    };
    let blob = serialize_program(&empty).expect("serialize should succeed");
    assert_eq!(&blob[0..4], &MAGIC);
    let decoded = deserialize_program(&blob).expect("deserialize should succeed");
    assert!(decoded.chunks.is_empty());
    assert_eq!(decoded.entry, None);
}

#[test]
fn test_serialize_simple_chunk() {
    let source = program(vec![Op::PushInt(42), Op::RetValue]);
    let blob = serialize_program(&source).expect("serialize should succeed");
    assert_eq!(
        u32::from_le_bytes(blob[4..8].try_into().unwrap()),
        CURRENT_FORMAT_VERSION
    );
    let decoded = deserialize_program(&blob).expect("deserialize should succeed");
    assert_eq!(decoded.chunks[0].ops, source.chunks[0].ops);
    assert_eq!(decoded.chunks[0].name, "test");
}

#[test]
fn test_deserialize_bad_magic() {
    let mut blob = serialize_program(&program(vec![Op::RetVoid])).unwrap();
    blob[0] = b'X';
    let error = deserialize_program(&blob).unwrap_err();
    assert!(matches!(error, SerializeError::InvalidMagic { .. }));
}

#[test]
fn test_deserialize_bad_version() {
    let mut blob = serialize_program(&program(vec![Op::RetVoid])).unwrap();
    blob[4..8].copy_from_slice(&99u32.to_le_bytes());
    // Fix checksum so version check is reached before CRC check.
    let checksum = {
        let split = blob.len() - 4;
        crc32fast::hash(&blob[..split])
    };
    let split = blob.len() - 4;
    blob[split..].copy_from_slice(&checksum.to_le_bytes());
    let error = deserialize_program(&blob).unwrap_err();
    assert!(matches!(
        error,
        SerializeError::UnsupportedVersion { got: 99, .. }
    ));
}

#[test]
fn test_serialize_version_2() {
    assert_eq!(CURRENT_FORMAT_VERSION, 6);
    let blob = serialize_program(&program(vec![Op::RetVoid])).unwrap();
    assert_eq!(
        u32::from_le_bytes(blob[4..8].try_into().unwrap()),
        6
    );
}

#[test]
fn test_deserialize_v1_rejected() {
    let mut blob = serialize_program(&program(vec![Op::RetVoid])).unwrap();
    blob[4..8].copy_from_slice(&1u32.to_le_bytes());
    let split = blob.len() - 4;
    let checksum = crc32fast::hash(&blob[..split]);
    blob[split..].copy_from_slice(&checksum.to_le_bytes());
    let error = deserialize_program(&blob).unwrap_err();
    assert!(matches!(
        error,
        SerializeError::UnsupportedVersion { got: 1, max: 6 }
    ));
}

#[test]
fn test_deserialize_bad_crc() {
    let mut blob = serialize_program(&program(vec![Op::RetVoid])).unwrap();
    let last = blob.len() - 1;
    blob[last] ^= 0xff;
    let error = deserialize_program(&blob).unwrap_err();
    assert!(matches!(error, SerializeError::ChecksumMismatch { .. }));
}

#[test]
fn test_deserialize_too_short() {
    let error = deserialize_program(&[0u8; 8]).unwrap_err();
    assert!(matches!(error, SerializeError::TooShort));
}

#[test]
fn test_roundtrip_all_opcodes() {
    let ops = vec![
        Op::PushInt(1),
        Op::PushLong(2),
        Op::PushFloat(1.5),
        Op::PushDouble(2.5),
        Op::PushChar('x'),
        Op::PushBool(true),
        Op::PushNull,
        Op::IsPrimitive(ValueType::Int),
        Op::Convert {
            from: ValueType::Int,
            to: ValueType::Double,
        },
        Op::NewDelegate(0),
        Op::CallHost(0),
        Op::MapGet,
        Op::RetValue,
    ];
    let source = program(ops.clone());
    let blob = serialize_program(&source).unwrap();
    let decoded = deserialize_program(&blob).unwrap();
    assert_eq!(decoded.chunks[0].ops, ops);
}
