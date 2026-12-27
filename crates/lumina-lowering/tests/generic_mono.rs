use std::collections::HashMap;

use lumina_diag::{Severity, SourceMap};
use lumina_lexer::{Lexer, Preprocessor};
use lumina_lowering::{
    build_program_metadata, collect_generic_instances, lower_program, mangle_generic_name,
    substitute_generic_params,
};
use lumina_parser::parse_source_file;
use lumina_sema::{analyze, SemTy};
use lumina_stdlib::inject_builtins;

fn analyze_src(src: &str) -> lumina_sema::AnalysisResult {
    // Leak the source map so the result can carry 'static lifetimes.
    let sm = Box::leak(Box::new(SourceMap::new()));
    let fid = sm.add("generic.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let pre = Box::leak(Box::new(pre));
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, parse_diags) = parse_source_file(tokens, fid, sm);
    assert!(parse_diags.iter().all(|d| d.severity != Severity::Error));
    let ast = Box::leak(Box::new(ast));
    analyze(ast, &mut *sm, Some(inject_builtins))
}

#[test]
fn test_mangle_name() {
    let table = analyze_src("class Box<T> { var value: T; }").table;
    assert_eq!(mangle_generic_name("Box", &[SemTy::Int], &table), "Box__int");
    let box_id = match table.name_to_ty.get("Box") {
        Some(SemTy::Class(id)) => *id,
        other => panic!("Box not registered: {other:?}"),
    };
    let nested = SemTy::GenericInstance(box_id, vec![SemTy::Int]);
    assert_eq!(
        mangle_generic_name("Box", &[nested], &table),
        "Box__Box__int"
    );
}

#[test]
fn test_substitute_generic_params() {
    let mut subst = HashMap::new();
    subst.insert("T".to_owned(), SemTy::Int);
    assert_eq!(
        substitute_generic_params(&SemTy::GenericParam("T".to_owned()), &subst),
        SemTy::Int
    );
    assert_eq!(
        substitute_generic_params(&SemTy::Int, &subst),
        SemTy::Int
    );
}

#[test]
fn test_collect_generic_instances() {
    let analyzed = analyze_src("class Box<T> { var value: T; } class P { static fn F() -> int { var Box<int> b = new Box<int>(1); return 0; } }");
    let instances = collect_generic_instances(&analyzed.table, &analyzed.expr_types);
    assert!(
        instances
            .iter()
            .any(|(id, args)| args == &vec![SemTy::Int] && analyzed.table.types[id.0 as usize].name.name == "Box"),
        "expected Box<int> instance, got {instances:?}"
    );
}

#[test]
fn test_lir_type_generated() {
    let analyzed = analyze_src("class Box<T> { var value: T; } class P { static fn F() -> int { var Box<int> b = new Box<int>(1); return 0; } }");
    let (program, _, plan) = build_program_metadata(&analyzed.table, analyzed.stdlib.as_ref(), &analyzed.expr_types);
    assert!(
        program.types.iter().any(|ty| ty.name == "Box__int"),
        "expected Box__int LirTypeInfo"
    );
    assert!(!plan.instantiation_map.is_empty(), "expected non-empty instantiation map");
}

#[test]
fn test_instantiation_methods_generated() {
    let analyzed = analyze_src("class Box<T> { var value: T; fn _init(v: T) { this.value = v; } fn Get() -> T { return this.value; } } class P { static fn F() -> int { var Box<int> b = new Box<int>(1); b.Get(); return 0; } }");
    let (program, _, plan) = build_program_metadata(&analyzed.table, analyzed.stdlib.as_ref(), &analyzed.expr_types);
    let box_int = *plan.instantiation_map.iter().find(|((id, args), _)| {
        args == &vec![SemTy::Int] && analyzed.table.types[id.0 as usize].name.name == "Box"
    }).map(|(_, idx)| idx).expect("Box<int> type");
    let names: Vec<_> = plan
        .instance_methods
        .iter()
        .filter(|info| info.new_type_id == box_int)
        .map(|info| info.method_name.as_str())
        .collect();
    assert!(names.contains(&"_init"), "methods: {names:?}");
    assert!(names.contains(&"Get"), "methods: {names:?}");
    assert!(program.methods.iter().any(|m| m.declaring_type == box_int && m.name == "Get"));
}

#[test]
fn test_box_int_get_chunk_generated() {
    let src = "class Box<T> { var value: T; fn _init(v: T) { this.value = v; } fn Get() -> T { return this.value; } } class P { static fn F() -> int { var Box<int> b = new Box<int>(1); b.Get(); return 0; } }";
    let sm = Box::leak(Box::new(SourceMap::new()));
    let fid = sm.add("generic.lu", src);
    let pre = Preprocessor::run(src, &[]).unwrap();
    let pre = Box::leak(Box::new(pre));
    let mut lexer = Lexer::new(&pre.text, fid);
    let (tokens, _) = lexer.tokenize();
    let (ast, _) = parse_source_file(tokens, fid, sm);
    let ast = Box::leak(Box::new(ast));
    let analyzed = analyze(ast, &mut *sm, Some(inject_builtins));
    let (program, diags) = lower_program(
        ast,
        &analyzed.table,
        analyzed.stdlib.as_ref(),
        &analyzed.resolved_calls,
        &analyzed.resolved_members,
        &analyzed.resolved_consts,
        &analyzed.expr_types,
        &analyzed.resolved_method_refs,
    );
    let _ = &diags;
    // `b.Get()` in Main still reports LUM0700 until 6c-2d; here we only check
    // that the monomorphized method chunks were generated.
    assert!(
        program.chunks.iter().any(|c| c.name == "Box__int.Get"),
        "expected Box__int.Get chunk, got {:?}",
        program.chunks.iter().map(|c| &c.name).collect::<Vec<_>>()
    );
    assert!(program.chunks.iter().any(|c| c.name == "Box__int._init"));
}

#[test]
fn test_method_remap_and_vtable_slot() {
    let analyzed = analyze_src("class Box<T> { var value: T; fn _init(v: T) { this.value = v; } fn Get() -> T { return this.value; } } class P { static fn F() -> int { var Box<int> b = new Box<int>(1); b.Get(); return 0; } }");
    let (program, _, plan) = build_program_metadata(&analyzed.table, analyzed.stdlib.as_ref(), &analyzed.expr_types);
    let box_int = *plan.instantiation_map.iter().find(|((id, args), _)| {
        args == &vec![SemTy::Int] && analyzed.table.types[id.0 as usize].name.name == "Box"
    }).map(|(_, idx)| idx).expect("Box<int> type");
    let get_info = plan
        .instance_methods
        .iter()
        .find(|info| info.new_type_id == box_int && info.method_name == "Get")
        .expect("Box<int>.Get");
    // remap entry exists
    assert_eq!(
        plan.method_remap.get(&(get_info.base_method_flat_index, box_int)),
        Some(&get_info.instance_flat_index)
    );
    // vtable slot inherited from base method
    let base_slot = program.methods[get_info.base_method_flat_index as usize].slot;
    assert!(base_slot.is_some(), "base Get should have a vtable slot");
    assert_eq!(
        program.methods[get_info.instance_flat_index as usize].slot,
        base_slot
    );
    assert_eq!(
        program.types[box_int as usize].vtable[base_slot.unwrap() as usize],
        get_info.instance_flat_index
    );
}
