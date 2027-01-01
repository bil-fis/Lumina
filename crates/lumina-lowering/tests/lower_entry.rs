use lumina_diag::Diagnostic;
use lumina_lir::{LirMethod, Program, ValueType};
use lumina_lowering::find_entry;
use lumina_sema::SymbolTable;

fn method(
    declaring_type: u32,
    chunk_idx: u32,
    name: &str,
    is_static: bool,
    ret: Option<ValueType>,
) -> LirMethod {
    LirMethod {
        name: name.to_owned(),
        declaring_type,
        chunk_idx,
        is_static,
        is_ctor: false,
        is_dtor: false,
        arg_count: 0,
        slot: None,
        param_tys: Vec::new(),
        return_ty: ret,
        host_fn_idx: None,
    }
}

fn program(methods: Vec<LirMethod>) -> Program {
    Program {
        chunks: Vec::new(),
        entry: None,
        types: Vec::new(),
        fields: Vec::new(),
        methods,
        host_functions: Vec::new(),
        extern_functions: Vec::new(),
        clr_methods: Vec::new(),
        clr_object_types: Vec::new(),
        clr_properties: Vec::new(),
        method_handles: Vec::new(),
        type_init_chunks: Vec::new(),
    }
}

fn has_code(diags: &[Diagnostic], code: &str) -> bool {
    diags.iter().any(|d| d.code == code)
}

#[test]
fn test_find_entry_found() {
    let program = program(vec![method(0, 0, "Main", true, Some(ValueType::Int))]);
    assert_eq!(find_entry(&program, &SymbolTable::new()).unwrap(), 0);
}

#[test]
fn test_find_entry_void_ret() {
    let program = program(vec![method(0, 3, "Main", true, None)]);
    assert_eq!(find_entry(&program, &SymbolTable::new()).unwrap(), 3);
}

#[test]
fn test_find_entry_missing() {
    let program = program(vec![method(0, 0, "Other", true, Some(ValueType::Int))]);
    let diags = find_entry(&program, &SymbolTable::new()).unwrap_err();
    assert!(has_code(&diags, "LUM0702"));
}

#[test]
fn test_find_entry_ambiguous() {
    let program = program(vec![
        method(0, 0, "Main", true, Some(ValueType::Int)),
        method(1, 1, "Main", true, None),
    ]);
    let diags = find_entry(&program, &SymbolTable::new()).unwrap_err();
    assert!(has_code(&diags, "LUM0703"));
}

#[test]
fn test_find_entry_non_static() {
    let program = program(vec![
        method(0, 0, "Main", false, Some(ValueType::Int)),
        method(1, 1, "Main", true, None),
    ]);
    assert_eq!(find_entry(&program, &SymbolTable::new()).unwrap(), 1);
}
