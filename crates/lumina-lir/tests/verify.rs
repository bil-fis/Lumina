use lumina_diag::Diagnostic;
use lumina_lir::{
    verify, Chunk, ChunkKind, Constant, LirField, LirMethod, LirTypeInfo, LirTypeKind, Op, Program,
    ReturnKind, ValueType,
};

fn program(ops: Vec<Op>) -> Program {
    Program {
        chunks: vec![chunk(ops, Vec::new(), 0, Vec::new())],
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

fn chunk(ops: Vec<Op>, locals: Vec<ValueType>, arg_count: u16, constants: Vec<Constant>) -> Chunk {
    Chunk {
        id: 0,
        name: "test".to_owned(),
        ops,
        constants,
        locals: locals
            .into_iter()
            .enumerate()
            .map(|(index, ty)| lumina_lir::LocalSlot {
                name: format!("local{index}"),
                ty,
            })
            .collect(),
        arg_count,
        return_kind: ReturnKind::Value,
        kind: ChunkKind::Method,
        max_stack: 0,
        is_static: true,
        exception_table: Vec::new(),
        safepoints: Vec::new(),
        stack_maps: Vec::new(),
    }
}

fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|diagnostic| diagnostic.code == code)
}

#[test]
fn test_verify_simple_chunk() {
    let verified = verify(&program(vec![
        Op::PushInt(1),
        Op::PushInt(2),
        Op::Add,
        Op::RetValue,
    ]))
    .expect("chunk should verify");
    assert_eq!(verified[0].max_stack, 2);
}

#[test]
fn test_verify_stack_underflow() {
    let diags = verify(&program(vec![Op::Add, Op::RetValue])).unwrap_err();
    assert!(has_code(&diags, "LUM0602"));
}

#[test]
fn test_verify_jump_out_of_bounds() {
    let diags = verify(&program(vec![Op::Jump(100)])).unwrap_err();
    assert!(has_code(&diags, "LUM0600"));
}

#[test]
fn test_verify_local_index() {
    let mut program = program(vec![Op::LoadLocal(5), Op::RetValue]);
    program.chunks[0].locals = Vec::new();
    let diags = verify(&program).unwrap_err();
    assert!(has_code(&diags, "LUM0603"));
}

#[test]
fn test_verify_arg_index() {
    let mut program = program(vec![Op::LoadArg(5), Op::RetValue]);
    program.chunks[0].arg_count = 2;
    let diags = verify(&program).unwrap_err();
    assert!(has_code(&diags, "LUM0604"));
}

#[test]
fn test_verify_constant_index() {
    let diags = verify(&program(vec![Op::PushString(5), Op::RetValue])).unwrap_err();
    assert!(has_code(&diags, "LUM0605"));
}

#[test]
fn test_verify_branch_depth_consistency() {
    let diags = verify(&program(vec![
        Op::PushBool(true),
        Op::JumpIfFalse(4),
        Op::PushInt(1),
        Op::Jump(5),
        Op::Nop,
        Op::PushInt(2),
        Op::Add,
        Op::RetValue,
    ]))
    .unwrap_err();
    assert!(has_code(&diags, "LUM0601"));
}

#[test]
fn test_verify_switch() {
    let verified = verify(&program(vec![
        Op::PushInt(0),
        Op::Switch(vec![2, 4]),
        Op::PushInt(10),
        Op::RetValue,
        Op::PushInt(20),
        Op::RetValue,
    ]))
    .expect("switch chunk should verify");
    assert_eq!(verified[0].max_stack, 1);
}

#[test]
fn test_max_stack_computed() {
    let verified = verify(&program(vec![
        Op::PushInt(1),
        Op::PushInt(2),
        Op::PushInt(3),
        Op::Add,
        Op::Add,
        Op::RetValue,
    ]))
    .expect("chunk should verify");
    assert_eq!(verified[0].max_stack, 3);
}

fn type_info(name: &str, parent: Option<u32>, total_field_count: u32) -> LirTypeInfo {
    LirTypeInfo {
        name: name.to_owned(),
        short_name: name.to_owned(),
        parent,
        local_fields: Vec::new(),
        total_field_count,
        vtable: Vec::new(),
        local_methods: Vec::new(),
        kind: LirTypeKind::Class,
        builtin_kind: None,
    }
}

fn static_method(name: &str, chunk_idx: u32, arg_count: u16) -> LirMethod {
    LirMethod {
        name: name.to_owned(),
        declaring_type: 0,
        chunk_idx,
        is_static: true,
        is_ctor: false,
        is_dtor: false,
        arg_count,
        slot: None,
        param_tys: Vec::new(),
        return_ty: None,
        host_fn_idx: None,
    }
}

#[test]
fn test_verify_newobj_type_idx() {
    let diags = verify(&program(vec![Op::NewObj(5), Op::RetValue])).unwrap_err();
    assert!(has_code(&diags, "LUM0606"));
}

#[test]
fn test_verify_loadfield_idx() {
    let diags = verify(&program(vec![Op::LoadStaticField(10), Op::RetValue])).unwrap_err();
    assert!(has_code(&diags, "LUM0607"));
}

#[test]
fn test_verify_call_idx() {
    let diags = verify(&program(vec![Op::Call(0), Op::RetValue])).unwrap_err();
    assert!(has_code(&diags, "LUM0608"));
}

#[test]
fn test_verify_method_chunk_idx() {
    let mut target = program(vec![Op::RetVoid]);
    target.methods.push(static_method("C.F", 10, 0));
    let diags = verify(&target).unwrap_err();
    assert!(has_code(&diags, "LUM0609"));
}

#[test]
fn test_verify_field_count_consistency() {
    let mut target = program(vec![Op::RetVoid]);
    let parent = type_info("Base", None, 2);
    let mut child = type_info("Child", Some(0), 4);
    child.local_fields = vec![0, 1, 2];
    target.fields.extend((0..3).map(|index| LirField {
        name: format!("f{index}"),
        ty: ValueType::Int,
        declaring_type: 1,
        is_static: false,
        local_slot: index,
    }));
    target.types.push(parent);
    target.types.push(child);
    let diags = verify(&target).unwrap_err();
    assert!(has_code(&diags, "LUM0610"));
}

#[test]
fn test_verify_call_stack_effect() {
    let target_chunk = chunk(
        vec![Op::PushInt(99), Op::RetValue],
        Vec::new(),
        0,
        Vec::new(),
    );
    let mut ok = program(vec![
        Op::PushInt(1),
        Op::PushInt(2),
        Op::Call(0),
        Op::RetValue,
    ]);
    ok.chunks.push(target_chunk.clone());
    ok.types.push(type_info("C", None, 0));
    ok.methods.push(static_method("C.Add", 1, 2));
    let verified = verify(&ok).expect("call should verify");
    assert_eq!(verified.len(), 2);

    let mut bad = program(vec![Op::PushInt(1), Op::Call(0), Op::RetValue]);
    bad.chunks.push(target_chunk);
    bad.types.push(type_info("C", None, 0));
    bad.methods.push(static_method("C.Add", 1, 2));
    let diags = verify(&bad).unwrap_err();
    assert!(has_code(&diags, "LUM0602"));
}

#[test]
fn test_verify_convert() {
    let ok = program(vec![
        Op::PushInt(1),
        Op::Convert {
            from: ValueType::Int,
            to: ValueType::Long,
        },
        Op::RetValue,
    ]);
    assert!(verify(&ok).is_ok());

    let bad = program(vec![
        Op::PushNull,
        Op::Convert {
            from: ValueType::Object,
            to: ValueType::Int,
        },
        Op::RetValue,
    ]);
    let diags = verify(&bad).unwrap_err();
    assert!(has_code(&diags, "LUM0611"));
}

#[test]
fn test_verify_castclass_idx() {
    let diags = verify(&program(vec![Op::CastClass(5), Op::RetValue])).unwrap_err();
    assert!(has_code(&diags, "LUM0606"));
}

fn static_field(name: &str) -> LirField {
    LirField {
        name: name.to_owned(),
        ty: ValueType::Int,
        declaring_type: 0,
        is_static: true,
        local_slot: u32::MAX,
    }
}

fn instance_field(name: &str) -> LirField {
    LirField {
        name: name.to_owned(),
        ty: ValueType::Int,
        declaring_type: 0,
        is_static: false,
        local_slot: 0,
    }
}

#[test]
fn test_verify_load_static_field() {
    let mut ok = program(vec![Op::LoadStaticField(0), Op::RetValue]);
    ok.types.push(type_info("C", None, 0));
    ok.fields.push(static_field("s"));
    assert!(verify(&ok).is_ok());

    let mut bad = program(vec![Op::LoadStaticField(0), Op::RetValue]);
    bad.types.push(type_info("C", None, 1));
    bad.fields.push(instance_field("x"));
    let diags = verify(&bad).unwrap_err();
    assert!(has_code(&diags, "LUM0607"));
}

#[test]
fn test_verify_store_static_field() {
    let mut ok = program(vec![Op::PushInt(1), Op::StoreStaticField(0), Op::RetVoid]);
    ok.types.push(type_info("C", None, 0));
    ok.fields.push(static_field("s"));
    assert!(verify(&ok).is_ok());

    let mut bad = program(vec![Op::PushInt(1), Op::StoreStaticField(0), Op::RetVoid]);
    bad.types.push(type_info("C", None, 1));
    bad.fields.push(instance_field("x"));
    let diags = verify(&bad).unwrap_err();
    assert!(has_code(&diags, "LUM0607"));
}

#[test]
fn test_verify_vtable_consistency() {
    let mut target = program(vec![Op::RetVoid]);
    let mut first = type_info("A", None, 0);
    first.vtable = vec![0];
    target.types.push(first);
    target.types.push(type_info("B", None, 0));
    let diags = verify(&target).unwrap_err();
    assert!(has_code(&diags, "LUM0610"));
}

#[test]
fn test_callhost_idx_out_of_bounds() {
    let diags = verify(&program(vec![Op::CallHost(5), Op::RetVoid])).unwrap_err();
    assert!(has_code(&diags, "LUM0613"));
}

#[test]
fn test_callextern_idx_out_of_bounds() {
    let diags = verify(&program(vec![Op::CallExtern(5), Op::RetVoid])).unwrap_err();
    assert!(has_code(&diags, "LUM0618"));
}

#[test]
fn test_callextern_stack_effect() {
    let mut target = program(vec![
        Op::PushInt(1),
        Op::PushInt(2),
        Op::CallExtern(0),
        Op::RetValue,
    ]);
    target.extern_functions.push(lumina_lir::LirExternFn {
        dll_name: "test.dll".to_owned(),
        fn_name: "Add".to_owned(),
        param_tys: vec![ValueType::Int, ValueType::Int],
        return_ty: Some(ValueType::Int),
    });
    assert!(verify(&target).is_ok());

    let mut underflow = target.clone();
    underflow.chunks[0].ops = vec![Op::PushInt(1), Op::CallExtern(0), Op::RetValue];
    let diags = verify(&underflow).unwrap_err();
    assert!(has_code(&diags, "LUM0602"));
}

#[test]
fn test_callhost_stack_underflow() {
    let mut target = program(vec![Op::PushInt(1), Op::CallHost(0), Op::RetValue]);
    target.host_functions.push(lumina_lir::HostFnMeta {
        name: "Test.NeedTwo".to_owned(),
        arg_count: 2,
        returns_value: true,
    });
    let diags = verify(&target).unwrap_err();
    assert!(has_code(&diags, "LUM0602"));
}

#[test]
fn test_lirmethod_host_consistency() {
    let mut target = program(vec![Op::RetVoid]);
    let mut method = static_method("C.F", 0, 0);
    method.host_fn_idx = Some(0);
    target.methods.push(method);
    let diags = verify(&target).unwrap_err();
    assert!(has_code(&diags, "LUM0614"));
}

#[test]
fn test_verify_loadtype_idx() {
    let diags = verify(&program(vec![Op::LoadType(5), Op::RetVoid])).unwrap_err();
    assert!(has_code(&diags, "LUM0616"));
}

#[test]
fn test_verify_isprimitive_object() {
    let diags = verify(&program(vec![
        Op::PushNull,
        Op::IsPrimitive(ValueType::Object),
        Op::RetVoid,
    ]))
    .unwrap_err();
    assert!(has_code(&diags, "LUM0617"));
}

#[test]
fn test_verify_isprimitive_int_ok() {
    let target = program(vec![
        Op::PushInt(1),
        Op::IsPrimitive(ValueType::Int),
        Op::RetVoid,
    ]);
    assert!(verify(&target).is_ok());
}
