use std::collections::HashMap;

use lumina_sema::{SemTy, SymbolTable, TypeId};

#[test]
fn test_generic_param_hash_eq() {
    let mut map = HashMap::new();
    map.insert(SemTy::GenericParam("T".to_owned()), 1u32);
    assert_eq!(map.get(&SemTy::GenericParam("T".to_owned())), Some(&1));
    assert_ne!(
        SemTy::GenericParam("T".to_owned()),
        SemTy::GenericParam("U".to_owned())
    );
}

#[test]
fn test_generic_instance_hash_eq() {
    let mut map = HashMap::new();
    map.insert(SemTy::GenericInstance(TypeId(7), vec![SemTy::Int]), 1u32);
    assert_eq!(
        map.get(&SemTy::GenericInstance(TypeId(7), vec![SemTy::Int])),
        Some(&1)
    );
    assert_ne!(
        SemTy::GenericInstance(TypeId(7), vec![SemTy::Int]),
        SemTy::GenericInstance(TypeId(7), vec![SemTy::String])
    );
}

#[test]
fn test_generic_display() {
    let table = SymbolTable::new();
    assert_eq!(SemTy::GenericParam("T".to_owned()).display(&table), "T");
    // No type registered at id 7 -> fallback representation.
    assert_eq!(
        SemTy::GenericInstance(TypeId(7), vec![SemTy::Int]).display(&table),
        "TypeId(7)<int>"
    );
}
