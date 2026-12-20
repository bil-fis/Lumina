//! Registration of the built-in `System` types, methods and constants.

use std::collections::HashMap;

use lumina_ast::{Ident, MethodName, Visibility};
use lumina_diag::{Diagnostic, FileId, Span};
use lumina_sema::{
    ConstInfo, ConstValue, FlatMethod, MemberTable, MethodInfo, NamespaceNode, PropertyInfo, SemTy,
    TypeId, TypeInfo, TypeKind,
};

use crate::types::{
    ASSERTION_ERROR, BOOL_TYPE, CHAR_TYPE, CONSOLE, DATETIME, DIVIDE_BY_ZERO_EXCEPTION, ENVIRONMENT,
    EXCEPTION, FLOAT32, FLOAT64, INTPTR, INT32, INT64, IO_DIR, IO_FILE, IO_PATH, JSON, LIST,
    LUMINA_EXCEPTION, MAP, MATH, NULL_REFERENCE_EXCEPTION, OBJECT, QUEUE, RANDOM, RECTANGLE, SET,
    STACK, STOPWATCH, STRING, TEXT, TIME, TIMESPAN, TYPE,
};

fn span() -> Span {
    Span {
        file: FileId(0),
        start: 0,
        end: 0,
    }
}

fn ident(name: &str) -> Ident {
    Ident::new(name, span())
}

fn new_type(offset: u32, name: &str, full_name: &str) -> TypeInfo {
    TypeInfo {
        id: TypeId(offset),
        name: ident(name),
        full_name: full_name.to_owned(),
        kind: TypeKind::Class,
        parent_ns: vec![ident("System")],
        visibility: Visibility::Public,
        generics: Vec::new(),
        extends: Vec::new(),
        members: MemberTable::default(),
        doc: None,
        span: span(),
        extends_resolved: Vec::new(),
        where_constraints: Vec::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn add_method(
    types: &mut [TypeInfo],
    flat_methods: &mut Vec<FlatMethod>,
    owner: u32,
    name: &str,
    is_static: bool,
    params: Vec<(&str, SemTy)>,
    ret: SemTy,
    host_idx: u32,
) -> u32 {
    let declaring_ty = TypeId(owner);
    let bucket = types[owner as usize]
        .members
        .methods
        .entry(name.to_owned())
        .or_default();
    let index_in_type = bucket.len();
    let flat_index = flat_methods.len() as u32;
    flat_methods.push(FlatMethod {
        declaring_ty,
        name: name.to_owned(),
        index_in_type,
    });
    bucket.push(MethodInfo {
        declaring_ty,
        name: MethodName::Named(ident(name)),
        is_static,
        is_extern: true,
        is_async: false,
        params: params
            .into_iter()
            .map(|(param, ty)| (ident(param), ty))
            .collect(),
        ret,
        generics: Vec::new(),
        visibility: Visibility::Public,
        explicit_interface: None,
        has_body: false,
        span: span(),
        flat_index,
        host_fn_idx: Some(host_idx),
    });
    flat_index
}

fn add_constructor(types: &mut [TypeInfo], flat_methods: &mut Vec<FlatMethod>, owner: u32, host_idx: u32) {
    let declaring_ty = TypeId(owner);
    let bucket = types[owner as usize]
        .members
        .methods
        .entry("_init".to_owned())
        .or_default();
    let flat_index = flat_methods.len() as u32;
    flat_methods.push(FlatMethod {
        declaring_ty,
        name: "_init".to_owned(),
        index_in_type: bucket.len(),
    });
    bucket.push(MethodInfo {
        declaring_ty,
        name: MethodName::Constructor,
        is_static: false,
        is_extern: true,
        is_async: false,
        params: Vec::new(),
        ret: SemTy::Void,
        generics: Vec::new(),
        visibility: Visibility::Public,
        explicit_interface: None,
        has_body: false,
        span: span(),
        flat_index,
        host_fn_idx: Some(host_idx),
    });
}

fn add_string_constructor(
    types: &mut [TypeInfo],
    flat_methods: &mut Vec<FlatMethod>,
    owner: u32,
    host_idx: u32,
) {
    let declaring_ty = TypeId(owner);
    let bucket = types[owner as usize]
        .members
        .methods
        .entry("_init".to_owned())
        .or_default();
    let flat_index = flat_methods.len() as u32;
    flat_methods.push(FlatMethod {
        declaring_ty,
        name: "_init".to_owned(),
        index_in_type: bucket.len(),
    });
    bucket.push(MethodInfo {
        declaring_ty,
        name: MethodName::Constructor,
        is_static: false,
        is_extern: true,
        is_async: false,
        params: vec![(ident("message"), SemTy::String)],
        ret: SemTy::Void,
        generics: Vec::new(),
        visibility: Visibility::Public,
        explicit_interface: None,
        has_body: false,
        span: span(),
        flat_index,
        host_fn_idx: Some(host_idx),
    });
}

fn add_builtin_type(
    types: &mut Vec<TypeInfo>,
    name_to_ty: &mut HashMap<String, SemTy>,
    offset: u32,
    name: &str,
    generics: &[&str],
) -> u32 {
    let id = offset;
    let full = format!("Lumina.Generic.{name}");
    let ty = SemTy::Class(TypeId(id));
    name_to_ty.insert(full.clone(), ty);
    let mut info = new_type(id, name, &full);
    info.parent_ns = vec![ident("Lumina"), ident("Generic")];
    info.generics = generics.iter().map(|name| ident(name)).collect();
    types.push(info);
    id
}

#[allow(clippy::too_many_arguments)]
fn add_named_type(
    types: &mut Vec<TypeInfo>,
    name_to_ty: &mut HashMap<String, SemTy>,
    offset: u32,
    name: &str,
    full: &str,
    kind: TypeKind,
    parent: &[&str],
    aliases: &[&str],
) -> u32 {
    let id = offset;
    let ty = SemTy::Class(TypeId(id));
    name_to_ty.insert(full.to_owned(), ty.clone());
    for alias in aliases {
        name_to_ty.insert((*alias).to_owned(), ty.clone());
    }
    let mut info = new_type(id, name, full);
    info.kind = kind;
    info.parent_ns = parent.iter().map(|part| ident(part)).collect();
    types.push(info);
    id
}

fn add_const(types: &mut [TypeInfo], owner: u32, name: &str, value: f64) {
    types[owner as usize].members.consts.insert(
        name.to_owned(),
        ConstInfo {
            declaring_ty: TypeId(owner),
            name: ident(name),
            ty: Some(SemTy::Double),
            visibility: Visibility::Public,
            span: span(),
            value: Some(ConstValue::Double(value)),
        },
    );
}

/// Injects the minimal `System` type set into the symbol table.
///
/// Types are appended to `types`, so the caller's existing types keep their ids.
pub fn inject_builtins(
    types: &mut Vec<TypeInfo>,
    name_to_ty: &mut HashMap<String, SemTy>,
    root_ns: &mut NamespaceNode,
    flat_methods: &mut Vec<FlatMethod>,
    _diags: &mut Vec<Diagnostic>,
) {
    let base = types.len() as u32;
    let object = base + OBJECT;
    let string = base + STRING;
    let console = base + CONSOLE;
    let math = base + MATH;

    for (id, name) in [
        (object, "Object"),
        (string, "String"),
        (console, "Console"),
        (math, "Math"),
    ] {
        let full = format!("System.{name}");
        let ty = SemTy::Class(TypeId(id));
        name_to_ty.insert(full, ty.clone());
        name_to_ty.insert(name.to_owned(), ty);
    }

    root_ns.children.insert(
        "System".to_owned(),
        NamespaceNode {
            name: "System".to_owned(),
            children: HashMap::new(),
            types: vec![
                TypeId(object),
                TypeId(string),
                TypeId(console),
                TypeId(math),
            ],
        },
    );

    types.push(new_type(object, "Object", "System.Object"));
    types.push(new_type(string, "String", "System.String"));
    types.push(new_type(console, "Console", "System.Console"));
    types.push(new_type(math, "Math", "System.Math"));

    let length_getter = add_method(
        types,
        flat_methods,
        string,
        "get_Length",
        false,
        Vec::new(),
        SemTy::Int,
        0,
    );
    types[string as usize].members.properties.insert(
        "Length".to_owned(),
        PropertyInfo {
            declaring_ty: TypeId(string),
            name: ident("Length"),
            ty: SemTy::Int,
            has_getter: true,
            has_setter: false,
            visibility: Visibility::Public,
            span: span(),
            getter_flat_index: Some(length_getter),
            setter_flat_index: None,
            backing_field_idx: None,
            is_static: false,
        },
    );
    add_method(
        types,
        flat_methods,
        string,
        "Concat",
        true,
        vec![("a", SemTy::String), ("b", SemTy::String)],
        SemTy::String,
        1,
    );
    add_method(
        types,
        flat_methods,
        string,
        "ToUpper",
        false,
        Vec::new(),
        SemTy::String,
        2,
    );
    add_method(
        types,
        flat_methods,
        string,
        "ToLower",
        false,
        Vec::new(),
        SemTy::String,
        3,
    );
    add_method(
        types,
        flat_methods,
        string,
        "Substring",
        false,
        vec![("start", SemTy::Int), ("len", SemTy::Int)],
        SemTy::String,
        4,
    );

    add_method(
        types,
        flat_methods,
        console,
        "WriteLine",
        true,
        vec![("msg", SemTy::String)],
        SemTy::Void,
        5,
    );
    add_method(
        types,
        flat_methods,
        console,
        "WriteLine",
        true,
        vec![("msg", SemTy::Int)],
        SemTy::Void,
        6,
    );
    add_method(
        types,
        flat_methods,
        console,
        "WriteLine",
        true,
        Vec::new(),
        SemTy::Void,
        7,
    );
    add_method(
        types,
        flat_methods,
        console,
        "Write",
        true,
        vec![("msg", SemTy::String)],
        SemTy::Void,
        8,
    );
    add_method(
        types,
        flat_methods,
        console,
        "Write",
        true,
        vec![("msg", SemTy::Int)],
        SemTy::Void,
        9,
    );
    add_method(
        types,
        flat_methods,
        console,
        "ReadLine",
        true,
        Vec::new(),
        SemTy::String,
        10,
    );

    add_method(
        types,
        flat_methods,
        math,
        "Sqrt",
        true,
        vec![("x", SemTy::Double)],
        SemTy::Double,
        11,
    );
    add_method(
        types,
        flat_methods,
        math,
        "Abs",
        true,
        vec![("x", SemTy::Double)],
        SemTy::Double,
        12,
    );
    add_method(
        types,
        flat_methods,
        math,
        "Abs",
        true,
        vec![("x", SemTy::Int)],
        SemTy::Int,
        13,
    );
    add_const(types, math, "PI", std::f64::consts::PI);
    add_const(types, math, "E", std::f64::consts::E);

    register_collections(types, name_to_ty, flat_methods, base);

    add_method(
        types,
        flat_methods,
        console,
        "WriteLine",
        true,
        vec![("msg", SemTy::Object)],
        SemTy::Void,
        52,
    );

    // System.Object.GetType (fallback for all reference types).
    add_method(
        types,
        flat_methods,
        object,
        "GetType",
        false,
        Vec::new(),
        SemTy::Class(TypeId(base + TYPE)),
        112,
    );

    // Console.ReadKey: wait for a key press (line-buffered), return one char.
    add_method(
        types,
        flat_methods,
        console,
        "ReadKey",
        true,
        Vec::new(),
        SemTy::String,
        113,
    );

    register_s3_types(types, name_to_ty, flat_methods, base, console, math);

    // System.Random: pseudo-random integers (registered after S3 types so the
    // type table has grown to include the reserved RANDOM slot).
    let random = add_named_type(
        types,
        name_to_ty,
        base + RANDOM,
        "Random",
        "System.Random",
        TypeKind::Class,
        &["System"],
        &["Random"],
    );
    add_method(
        types,
        flat_methods,
        random,
        "Next",
        true,
        vec![("min", SemTy::Int), ("max", SemTy::Int)],
        SemTy::Int,
        114,
    );

    // Json: top-level static class, visible without `import`.
    let json = add_named_type(
        types,
        name_to_ty,
        base + JSON,
        "Json",
        "Json",
        TypeKind::Class,
        &[],
        &["Json"],
    );
    // Top-level type: make it visible in the root namespace so `Json.Parse`
    // is recognised as a type-qualified static call.
    root_ns.types.push(TypeId(json));
    // `Object` in source maps to the primitive SemTy::Object, not System.Object.
    let object = SemTy::Object;
    let obj_array = SemTy::Array(Box::new(object.clone()));
    type JsonMethodSpec = (&'static str, Vec<(&'static str, SemTy)>, SemTy, u32);
    let json_methods: &[JsonMethodSpec] = &[
        ("Parse", vec![("s", SemTy::String)], object.clone(), 115),
        ("Serialize", vec![("o", object.clone())], SemTy::String, 116),
        ("GetString", vec![("o", object.clone()), ("key", SemTy::String)], SemTy::String, 117),
        ("GetInt", vec![("o", object.clone()), ("key", SemTy::String)], SemTy::Int, 118),
        ("GetDouble", vec![("o", object.clone()), ("key", SemTy::String)], SemTy::Double, 119),
        ("GetBool", vec![("o", object.clone()), ("key", SemTy::String)], SemTy::Bool, 120),
        ("Get", vec![("o", object.clone()), ("key", SemTy::String)], object.clone(), 121),
        ("GetArray", vec![("o", object.clone()), ("key", SemTy::String)], obj_array, 122),
        ("Set", vec![("o", object.clone()), ("key", SemTy::String), ("value", object.clone())], SemTy::Void, 123),
        ("TypeOf", vec![("o", object.clone())], SemTy::String, 124),
    ];
    for (name, params, ret, host_idx) in json_methods {
        add_method(
            types,
            flat_methods,
            json,
            name,
            true,
            params.clone(),
            ret.clone(),
            *host_idx,
        );
    }

    // Exception hierarchy. Every exception stores its message in object slot 0.
    let exception_specs: &[(u32, &str, &str, &str)] = &[
        (EXCEPTION, "Exception", "Exception", "exception"),
        (DIVIDE_BY_ZERO_EXCEPTION, "DivideByZeroException", "System.DivideByZeroException", "division by zero"),
        (NULL_REFERENCE_EXCEPTION, "NullReferenceException", "System.NullReferenceException", "null reference"),
        (LUMINA_EXCEPTION, "LuminaException", "System.LuminaException", "lumina exception"),
        (ASSERTION_ERROR, "AssertionError", "System.AssertionError", "assertion failed"),
    ];
    for (offset, name, full, _default) in exception_specs {
        let type_id = add_named_type(
            types,
            name_to_ty,
            base + *offset,
            name,
            full,
            TypeKind::Class,
            &["System"],
            &[name],
        );
        if *offset != EXCEPTION {
            types[type_id as usize].extends_resolved.push(
                lumina_sema::ResolvedExtend {
                    ty: SemTy::Class(TypeId(base + EXCEPTION)),
                    span: span(),
                },
            );
        }
        add_constructor(types, flat_methods, type_id, 125);
        add_string_constructor(types, flat_methods, type_id, 126);
        let getter = add_method(
            types,
            flat_methods,
            type_id,
            "get_Message",
            false,
            Vec::new(),
            SemTy::String,
            127,
        );
        add_property(
            types,
            type_id,
            "Message",
            SemTy::String,
            Some(getter),
            None,
            false,
        );
    }

    // Primitive wrapper types carrying virtual methods such as `CompareTo`.
    // `name_to_ty["int"]` stays `SemTy::Int`; only `System.Int32` etc. map to
    // these TypeInfos, so sema can resolve `42.CompareTo(..)` via the wrapper.
    let primitive_specs: &[(u32, &str, &str, SemTy, u32)] = &[
        (INT32, "Int32", "System.Int32", SemTy::Int, 128),
        (INT64, "Int64", "System.Int64", SemTy::Long, 129),
        (FLOAT32, "Float32", "System.Float32", SemTy::Float, 130),
        (FLOAT64, "Float64", "System.Float64", SemTy::Double, 131),
        (BOOL_TYPE, "Boolean", "System.Boolean", SemTy::Bool, 132),
        (CHAR_TYPE, "Char", "System.Char", SemTy::Char, 133),
    ];
    for (offset, name, full, param_ty, host_idx) in primitive_specs {
        let type_id = add_named_type(
            types,
            name_to_ty,
            base + *offset,
            name,
            full,
            TypeKind::Class,
            &["System"],
            &[],
        );
        add_method(
            types,
            flat_methods,
            type_id,
            "CompareTo",
            false,
            vec![("other", param_ty.clone())],
            SemTy::Int,
            *host_idx,
        );
    }
    // String already has a TypeInfo; just add CompareTo.
    add_method(
        types,
        flat_methods,
        string,
        "CompareTo",
        false,
        vec![("other", SemTy::String)],
        SemTy::Int,
        134,
    );
}

#[allow(clippy::too_many_arguments)]
fn register_s3_types(
    types: &mut Vec<TypeInfo>,
    name_to_ty: &mut HashMap<String, SemTy>,
    flat_methods: &mut Vec<FlatMethod>,
    base: u32,
    console: u32,
    math: u32,
) {
    let system = ["System"];
    let text_ty = SemTy::Class(TypeId(base + TEXT));
    let dt_ty = SemTy::Class(TypeId(base + DATETIME));
    let ts_ty = SemTy::Class(TypeId(base + TIMESPAN));
    let sw_ty = SemTy::Class(TypeId(base + STOPWATCH));

    // System.DateTime / TimeSpan / IntPtr / Drawing.Rectangle
    let datetime = add_named_type(
        types, name_to_ty, base + DATETIME, "DateTime", "System.DateTime",
        TypeKind::Class, &system, &["DateTime", "System.General.DateTime"],
    );
    let timespan = add_named_type(
        types, name_to_ty, base + TIMESPAN, "TimeSpan", "System.TimeSpan",
        TypeKind::Class, &system, &["TimeSpan", "System.General.TimeSpan"],
    );
    add_named_type(
        types, name_to_ty, base + INTPTR, "IntPtr", "System.IntPtr",
        TypeKind::Class, &system, &["IntPtr", "System.Windows.Types.IntPtr"],
    );
    add_named_type(
        types, name_to_ty, base + RECTANGLE, "Rectangle", "System.Drawing.Rectangle",
        TypeKind::Class, &["System", "Drawing"], &["Rectangle"],
    );

    let dt_now = add_method(types, flat_methods, datetime, "get_Now", true, Vec::new(), dt_ty.clone(), 53);
    add_property(types, datetime, "Now", dt_ty.clone(), Some(dt_now), None, true);
    let dt_utc = add_method(types, flat_methods, datetime, "get_UtcNow", true, Vec::new(), dt_ty.clone(), 54);
    add_property(types, datetime, "UtcNow", dt_ty.clone(), Some(dt_utc), None, true);
    add_method(types, flat_methods, datetime, "ToString", false, Vec::new(), SemTy::String, 55);
    add_method(types, flat_methods, datetime, "Sub", false, vec![("other", dt_ty.clone())], ts_ty.clone(), 56);

    let ts_sec = add_method(types, flat_methods, timespan, "get_TotalSeconds", false, Vec::new(), SemTy::Double, 57);
    add_property(types, timespan, "TotalSeconds", SemTy::Double, Some(ts_sec), None, false);
    let ts_ms = add_method(types, flat_methods, timespan, "get_TotalMilliseconds", false, Vec::new(), SemTy::Double, 58);
    add_property(types, timespan, "TotalMilliseconds", SemTy::Double, Some(ts_ms), None, false);
    let ts_min = add_method(types, flat_methods, timespan, "get_TotalMinutes", false, Vec::new(), SemTy::Double, 59);
    add_property(types, timespan, "TotalMinutes", SemTy::Double, Some(ts_min), None, false);
    add_method(types, flat_methods, timespan, "ToString", false, Vec::new(), SemTy::String, 60);

    // Text (static class)
    let text = add_named_type(
        types, name_to_ty, base + TEXT, "Text", "Text",
        TypeKind::Class, &[], &["System.Text"],
    );
    let s = SemTy::String;
    let obj_arr = SemTy::Array(Box::new(SemTy::Object));
    add_method(types, flat_methods, text, "Upper", true, vec![("s", s.clone())], s.clone(), 61);
    add_method(types, flat_methods, text, "Lower", true, vec![("s", s.clone())], s.clone(), 62);
    add_method(types, flat_methods, text, "Trim", true, vec![("s", s.clone())], s.clone(), 63);
    let str_arr = SemTy::Array(Box::new(SemTy::String));
    add_method(types, flat_methods, text, "Split", true, vec![("s", s.clone()), ("sep", s.clone())], str_arr.clone(), 64);
    add_method(types, flat_methods, text, "Join", true, vec![("parts", obj_arr.clone()), ("sep", s.clone())], s.clone(), 65);
    add_method(types, flat_methods, text, "Replace", true, vec![("s", s.clone()), ("old", s.clone()), ("new", s.clone())], s.clone(), 66);
    add_method(types, flat_methods, text, "Contains", true, vec![("s", s.clone()), ("needle", s.clone())], SemTy::Bool, 67);
    add_method(types, flat_methods, text, "StartsWith", true, vec![("s", s.clone()), ("prefix", s.clone())], SemTy::Bool, 68);
    add_method(types, flat_methods, text, "EndsWith", true, vec![("s", s.clone()), ("suffix", s.clone())], SemTy::Bool, 69);
    add_method(types, flat_methods, text, "Substring", true, vec![("s", s.clone()), ("start", SemTy::Int), ("len", SemTy::Int)], s.clone(), 70);
    add_method(types, flat_methods, text, "Format", true, vec![("fmt", s.clone()), ("args", obj_arr.clone())], s.clone(), 71);
    add_method(types, flat_methods, text, "IsEmpty", true, vec![("s", s.clone())], SemTy::Bool, 72);
    add_method(types, flat_methods, text, "IsWhitespace", true, vec![("s", s.clone())], SemTy::Bool, 73);
    add_method(types, flat_methods, text, "SplitLines", true, vec![("s", s.clone())], str_arr.clone(), 106);

    // IO.File / IO.Dir / IO.Path
    let file = add_named_type(types, name_to_ty, base + IO_FILE, "File", "IO.File", TypeKind::Class, &["IO"], &[]);
    add_method(types, flat_methods, file, "ReadAllText", true, vec![("path", s.clone())], s.clone(), 74);
    add_method(types, flat_methods, file, "WriteAllText", true, vec![("path", s.clone()), ("content", s.clone())], SemTy::Void, 75);
    add_method(types, flat_methods, file, "Exists", true, vec![("path", s.clone())], SemTy::Bool, 76);
    add_method(types, flat_methods, file, "Delete", true, vec![("path", s.clone())], SemTy::Void, 77);
    add_method(types, flat_methods, file, "Copy", true, vec![("src", s.clone()), ("dst", s.clone())], SemTy::Void, 78);
    add_method(types, flat_methods, file, "Move", true, vec![("src", s.clone()), ("dst", s.clone())], SemTy::Void, 79);

    let dir = add_named_type(types, name_to_ty, base + IO_DIR, "Dir", "IO.Dir", TypeKind::Class, &["IO"], &[]);
    add_method(types, flat_methods, dir, "Create", true, vec![("path", s.clone())], SemTy::Void, 80);
    add_method(types, flat_methods, dir, "Delete", true, vec![("path", s.clone())], SemTy::Void, 81);
    add_method(types, flat_methods, dir, "Exists", true, vec![("path", s.clone())], SemTy::Bool, 82);
    add_method(types, flat_methods, dir, "List", true, vec![("path", s.clone())], str_arr.clone(), 83);
    let dir_current = add_method(types, flat_methods, dir, "get_Current", true, Vec::new(), s.clone(), 84);
    add_property(types, dir, "Current", s.clone(), Some(dir_current), None, true);

    let path_ty = add_named_type(types, name_to_ty, base + IO_PATH, "Path", "IO.Path", TypeKind::Class, &["IO"], &[]);
    add_method(types, flat_methods, path_ty, "Join", true, vec![("a", s.clone()), ("b", s.clone())], s.clone(), 85);
    add_method(types, flat_methods, path_ty, "GetExt", true, vec![("path", s.clone())], s.clone(), 86);
    add_method(types, flat_methods, path_ty, "GetFileName", true, vec![("path", s.clone())], s.clone(), 87);
    add_method(types, flat_methods, path_ty, "GetDir", true, vec![("path", s.clone())], s.clone(), 88);

    // Time / Stopwatch
    let time = add_named_type(types, name_to_ty, base + TIME, "Time", "Time", TypeKind::Class, &[], &[]);
    let time_now = add_method(types, flat_methods, time, "get_Now", true, Vec::new(), dt_ty.clone(), 89);
    add_property(types, time, "Now", dt_ty.clone(), Some(time_now), None, true);
    let time_utc = add_method(types, flat_methods, time, "get_UtcNow", true, Vec::new(), dt_ty.clone(), 90);
    add_property(types, time, "UtcNow", dt_ty.clone(), Some(time_utc), None, true);
    add_method(types, flat_methods, time, "Sleep", true, vec![("ms", SemTy::Int)], SemTy::Void, 91);

    let stopwatch = add_named_type(types, name_to_ty, base + STOPWATCH, "Stopwatch", "Time.Stopwatch", TypeKind::Class, &["Time"], &[]);
    add_method(types, flat_methods, stopwatch, "StartNew", true, Vec::new(), sw_ty.clone(), 92);
    add_method(types, flat_methods, stopwatch, "Stop", false, Vec::new(), SemTy::Void, 93);
    add_method(types, flat_methods, stopwatch, "Elapsed", false, Vec::new(), ts_ty.clone(), 94);
    add_method(types, flat_methods, stopwatch, "Reset", false, Vec::new(), SemTy::Void, 95);

    // Legacy path aliases (unconditional compatibility layer).
    name_to_ty.insert("System.IO.Console".to_owned(), SemTy::Class(TypeId(console)));
    name_to_ty.insert(
        "System.Collections.Generic.List".to_owned(),
        name_to_ty["Lumina.Generic.List"].clone(),
    );
    name_to_ty.insert(
        "System.Collections.Generic.Dictionary".to_owned(),
        name_to_ty["Lumina.Generic.Map"].clone(),
    );
    name_to_ty.insert("System.General.Math".to_owned(), SemTy::Class(TypeId(math)));
    name_to_ty.insert("System.Text".to_owned(), text_ty.clone());

    add_method(
        types,
        flat_methods,
        math,
        "Sqrt",
        true,
        vec![("x", SemTy::Float)],
        SemTy::Float,
        96,
    );

    // System.Environment (static class)
    let environment = add_named_type(
        types,
        name_to_ty,
        base + ENVIRONMENT,
        "Environment",
        "System.Environment",
        TypeKind::Class,
        &system,
        &["Environment"],
    );
    let args_ty = SemTy::Array(Box::new(SemTy::String));
    let args_getter = add_method(
        types,
        flat_methods,
        environment,
        "get_Args",
        true,
        Vec::new(),
        args_ty.clone(),
        97,
    );
    add_property(
        types,
        environment,
        "Args",
        args_ty,
        Some(args_getter),
        None,
        true,
    );
    add_method(
        types,
        flat_methods,
        environment,
        "Exit",
        true,
        vec![("code", SemTy::Int)],
        SemTy::Void,
        98,
    );
    add_method(
        types,
        flat_methods,
        environment,
        "GetEnv",
        true,
        vec![("name", SemTy::String)],
        SemTy::String,
        99,
    );
    add_method(
        types,
        flat_methods,
        environment,
        "SetEnv",
        true,
        vec![("name", SemTy::String), ("value", SemTy::String)],
        SemTy::Void,
        100,
    );
    for (name, ty, idx) in [
        ("CurrentDir", SemTy::String, 101u32),
        ("IsWindows", SemTy::Bool, 102),
        ("IsLinux", SemTy::Bool, 103),
        ("IsMac", SemTy::Bool, 104),
        ("PlatformName", SemTy::String, 105),
    ] {
        let getter_name = format!("get_{name}");
        let getter = add_method(
            types,
            flat_methods,
            environment,
            &getter_name,
            true,
            Vec::new(),
            ty.clone(),
            idx,
        );
        add_property(types, environment, name, ty, Some(getter), None, true);
    }

    // System.Type
    let ty_type = add_named_type(
        types,
        name_to_ty,
        base + TYPE,
        "Type",
        "System.Type",
        TypeKind::Class,
        &system,
        &["Type"],
    );
    let name_getter = add_method(
        types, flat_methods, ty_type, "get_Name", false, Vec::new(), SemTy::String, 107,
    );
    add_property(types, ty_type, "Name", SemTy::String, Some(name_getter), None, false);
    let full_getter = add_method(
        types, flat_methods, ty_type, "get_FullName", false, Vec::new(), SemTy::String, 108,
    );
    add_property(types, ty_type, "FullName", SemTy::String, Some(full_getter), None, false);
    add_method(
        types, flat_methods, ty_type, "IsInstanceOfType", false,
        vec![("o", SemTy::Object)], SemTy::Bool, 109,
    );

    // Text numeric parsing helpers
    add_method(
        types, flat_methods, text, "ParseInt", true,
        vec![("s", SemTy::String)], SemTy::Int, 110,
    );
    add_method(
        types, flat_methods, text, "ParseFloat", true,
        vec![("s", SemTy::String)], SemTy::Double, 111,
    );
}

fn register_collections(
    types: &mut Vec<TypeInfo>,
    name_to_ty: &mut HashMap<String, SemTy>,
    flat_methods: &mut Vec<FlatMethod>,
    base: u32,
) {
    let obj = SemTy::Object;
    let int = SemTy::Int;
    let boolean = SemTy::Bool;

    // List<T>
    let list = add_builtin_type(types, name_to_ty, base + LIST, "List", &["T"]);
    add_constructor(types, flat_methods, list, 14);
    add_method(types, flat_methods, list, "Add", false, vec![("item", obj.clone())], SemTy::Void, 15);
    add_method(types, flat_methods, list, "Get", false, vec![("idx", int.clone())], obj.clone(), 16);
    add_method(types, flat_methods, list, "Set", false, vec![("idx", int.clone()), ("value", obj.clone())], SemTy::Void, 17);
    let list_count = add_method(types, flat_methods, list, "get_Count", false, Vec::new(), int.clone(), 18);
    add_property(types, list, "Count", int.clone(), Some(list_count), None, false);
    add_method(types, flat_methods, list, "Clear", false, Vec::new(), SemTy::Void, 19);
    add_method(types, flat_methods, list, "IndexOf", false, vec![("item", obj.clone())], int.clone(), 20);
    add_method(types, flat_methods, list, "Contains", false, vec![("item", obj.clone())], boolean.clone(), 21);
    add_method(types, flat_methods, list, "Remove", false, vec![("item", obj.clone())], boolean.clone(), 22);
    add_method(types, flat_methods, list, "RemoveAt", false, vec![("idx", int.clone())], SemTy::Void, 23);
    add_method(types, flat_methods, list, "Insert", false, vec![("idx", int.clone()), ("item", obj.clone())], SemTy::Void, 24);

    // Map<K, V>
    let map = add_builtin_type(types, name_to_ty, base + MAP, "Map", &["K", "V"]);
    add_constructor(types, flat_methods, map, 25);
    add_method(types, flat_methods, map, "Get", false, vec![("key", obj.clone())], obj.clone(), 26);
    add_method(types, flat_methods, map, "Set", false, vec![("key", obj.clone()), ("value", obj.clone())], SemTy::Void, 27);
    add_method(types, flat_methods, map, "ContainsKey", false, vec![("key", obj.clone())], boolean.clone(), 28);
    add_method(types, flat_methods, map, "Remove", false, vec![("key", obj.clone())], boolean.clone(), 29);
    let map_count = add_method(types, flat_methods, map, "get_Count", false, Vec::new(), int.clone(), 30);
    add_property(types, map, "Count", int.clone(), Some(map_count), None, false);
    add_method(types, flat_methods, map, "Clear", false, Vec::new(), SemTy::Void, 31);
    let map_keys = add_method(types, flat_methods, map, "get_Keys", false, Vec::new(), SemTy::Array(Box::new(obj.clone())), 32);
    add_property(types, map, "Keys", SemTy::Array(Box::new(obj.clone())), Some(map_keys), None, false);
    let map_values = add_method(types, flat_methods, map, "get_Values", false, Vec::new(), SemTy::Array(Box::new(obj.clone())), 33);
    add_property(types, map, "Values", SemTy::Array(Box::new(obj.clone())), Some(map_values), None, false);

    // Set<T>
    let set = add_builtin_type(types, name_to_ty, base + SET, "Set", &["T"]);
    add_constructor(types, flat_methods, set, 34);
    add_method(types, flat_methods, set, "Add", false, vec![("item", obj.clone())], SemTy::Void, 35);
    add_method(types, flat_methods, set, "Contains", false, vec![("item", obj.clone())], boolean.clone(), 36);
    add_method(types, flat_methods, set, "Remove", false, vec![("item", obj.clone())], boolean.clone(), 37);
    let set_count = add_method(types, flat_methods, set, "get_Count", false, Vec::new(), int.clone(), 38);
    add_property(types, set, "Count", int.clone(), Some(set_count), None, false);
    add_method(types, flat_methods, set, "Clear", false, Vec::new(), SemTy::Void, 39);

    // Queue<T>
    let queue = add_builtin_type(types, name_to_ty, base + QUEUE, "Queue", &["T"]);
    add_constructor(types, flat_methods, queue, 40);
    add_method(types, flat_methods, queue, "Enqueue", false, vec![("item", obj.clone())], SemTy::Void, 41);
    add_method(types, flat_methods, queue, "Dequeue", false, Vec::new(), obj.clone(), 42);
    add_method(types, flat_methods, queue, "Peek", false, Vec::new(), obj.clone(), 43);
    let queue_count = add_method(types, flat_methods, queue, "get_Count", false, Vec::new(), int.clone(), 44);
    add_property(types, queue, "Count", int.clone(), Some(queue_count), None, false);
    let queue_empty = add_method(types, flat_methods, queue, "get_IsEmpty", false, Vec::new(), boolean.clone(), 45);
    add_property(types, queue, "IsEmpty", boolean.clone(), Some(queue_empty), None, false);

    // Stack<T>
    let stack = add_builtin_type(types, name_to_ty, base + STACK, "Stack", &["T"]);
    add_constructor(types, flat_methods, stack, 46);
    add_method(types, flat_methods, stack, "Push", false, vec![("item", obj.clone())], SemTy::Void, 47);
    add_method(types, flat_methods, stack, "Pop", false, Vec::new(), obj.clone(), 48);
    add_method(types, flat_methods, stack, "Peek", false, Vec::new(), obj.clone(), 49);
    let stack_count = add_method(types, flat_methods, stack, "get_Count", false, Vec::new(), int.clone(), 50);
    add_property(types, stack, "Count", int.clone(), Some(stack_count), None, false);
    let stack_empty = add_method(types, flat_methods, stack, "get_IsEmpty", false, Vec::new(), boolean.clone(), 51);
    add_property(types, stack, "IsEmpty", boolean.clone(), Some(stack_empty), None, false);
}

fn add_property(
    types: &mut [TypeInfo],
    owner: u32,
    name: &str,
    ty: SemTy,
    getter: Option<u32>,
    setter: Option<u32>,
    is_static: bool,
) {
    types[owner as usize].members.properties.insert(
        name.to_owned(),
        PropertyInfo {
            declaring_ty: TypeId(owner),
            name: ident(name),
            ty,
            has_getter: getter.is_some(),
            has_setter: setter.is_some(),
            visibility: Visibility::Public,
            span: span(),
            getter_flat_index: getter,
            setter_flat_index: setter,
            backing_field_idx: None,
            is_static,
        },
    );
}
