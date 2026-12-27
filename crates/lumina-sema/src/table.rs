use std::collections::HashMap;

use lumina_ast::{DocComment, Ident, MethodName, TypeRef, Visibility};
use lumina_diag::Span;

use crate::ty::{SemTy, TypeId};

/// All symbols collected from a source file.
#[derive(Debug, Clone)]
pub struct SymbolTable {
    /// All user-defined types, indexed by [`TypeId`].
    pub types: Vec<TypeInfo>,
    /// Root of the namespace tree.
    pub root: NamespaceNode,
    /// Built-in aliases and user-defined type full names.
    pub name_to_ty: HashMap<String, SemTy>,
    /// Flat list of all collected methods in declaration order.
    pub flat_methods: Vec<FlatMethod>,
    /// User-defined `@implicit` conversions: (source type, target type) -> flat method index.
    pub implicit_conversions: HashMap<(SemTy, SemTy), u32>,
}

/// Stable handle to one collected method.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatMethod {
    /// Type declaring the method.
    pub declaring_ty: TypeId,
    /// Type-local method name.
    pub name: String,
    /// Position inside the same-name method vector on the declaring type.
    pub index_in_type: usize,
}

/// Handle to a method resolved at a call site.
#[derive(Clone, Copy, Debug)]
pub struct MethodHandle {
    /// Index into [`SymbolTable::flat_methods`].
    pub flat_index: u32,
}

/// Category of a resolved field access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberKind {
    /// Instance field stored on an object.
    InstanceField,
    /// Static field stored in the interpreter's static storage.
    StaticField,
    /// Instance property accessed through getter/setter methods.
    InstanceProperty {
        /// Getter method flat index, when present.
        getter: Option<u32>,
        /// Setter method flat index, when present.
        setter: Option<u32>,
    },
    /// Static property accessed through getter/setter methods.
    StaticProperty {
        /// Getter method flat index, when present.
        getter: Option<u32>,
        /// Setter method flat index, when present.
        setter: Option<u32>,
    },
}

/// Handle to a field resolved at an access site.
#[derive(Clone, Debug)]
pub struct MemberHandle {
    /// Field category.
    pub kind: MemberKind,
    /// Index into the flattened LIR field list.
    pub global_field_idx: u32,
}

impl SymbolTable {
    /// Creates an empty table with built-in aliases registered.
    pub fn new() -> Self {
        let mut table = Self {
            types: Vec::new(),
            root: NamespaceNode::new(String::new()),
            name_to_ty: HashMap::new(),
            flat_methods: Vec::new(),
            implicit_conversions: HashMap::new(),
        };
        for (name, ty) in builtin_aliases() {
            table.name_to_ty.insert(name.to_owned(), ty);
        }
        table
    }

    /// Returns the built-in semantic type for `name`, if any.
    pub(crate) fn builtin(name: &str) -> Option<SemTy> {
        builtin_aliases()
            .into_iter()
            .find(|(alias, _)| *alias == name)
            .map(|(_, ty)| ty)
    }

    /// Returns the [`TypeId`] registered under `full_name`, if it is user-defined.
    pub(crate) fn user_type_id(&self, full_name: &str) -> Option<TypeId> {
        match self.name_to_ty.get(full_name)? {
            SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => {
                Some(*id)
            }
            _ => None,
        }
    }
}

impl Default for SymbolTable {
    fn default() -> Self {
        Self::new()
    }
}

fn builtin_aliases() -> Vec<(&'static str, SemTy)> {
    vec![
        ("int", SemTy::Int),
        ("Int32", SemTy::Int),
        ("long", SemTy::Long),
        ("Int64", SemTy::Long),
        ("float", SemTy::Float),
        ("Float32", SemTy::Float),
        ("double", SemTy::Double),
        ("Float64", SemTy::Double),
        ("bool", SemTy::Bool),
        ("Boolean", SemTy::Bool),
        ("char", SemTy::Char),
        ("Char", SemTy::Char),
        ("string", SemTy::String),
        ("String", SemTy::String),
        ("object", SemTy::Object),
        ("Object", SemTy::Object),
        ("void", SemTy::Void),
        ("Array", SemTy::Array(Box::new(SemTy::Error))),
        ("array", SemTy::Array(Box::new(SemTy::Error))),
        ("Range", SemTy::Range),
        ("range", SemTy::Range),
        // `Delegate` is the documented base of delegate values; the runtime
        // stores them as `Value::Delegate`, so it has no symbol-table type and
        // stays loosely typed instead of being reported as undefined.
        ("Delegate", SemTy::Error),
    ]
}

/// Information about one user-defined type.
#[derive(Debug, Clone)]
pub struct TypeInfo {
    /// Assigned type identifier.
    pub id: TypeId,
    /// Declared name.
    pub name: Ident,
    /// Fully qualified name, for example `Lumina.Example.Me.Rect`.
    pub full_name: String,
    /// Which kind of type was declared.
    pub kind: TypeKind,
    /// Namespace path containing this type.
    pub parent_ns: Vec<Ident>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Generic parameter names.
    pub generics: Vec<Ident>,
    /// Original base types, resolved in Phase 2.
    pub extends: Vec<TypeRef>,
    /// Collected members.
    pub members: MemberTable,
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
    /// Source range of the declaration.
    pub span: Span,
    /// Resolved base types.
    pub extends_resolved: Vec<ResolvedExtend>,
    /// Resolved generic where clauses.
    pub where_constraints: Vec<SemWhereClause>,
}

/// A resolved base type reference.
#[derive(Debug, Clone)]
pub struct ResolvedExtend {
    /// Resolved semantic type.
    pub ty: SemTy,
    /// Source range of the original type reference.
    pub span: Span,
}

/// A resolved generic where clause.
#[derive(Debug, Clone)]
pub struct SemWhereClause {
    /// Constrained generic parameter.
    pub param: Ident,
    /// Resolved constraints.
    pub constraints: Vec<SemWhereConstraint>,
    /// Source range of the original clause.
    pub span: Span,
}

/// One resolved generic constraint.
#[derive(Debug, Clone)]
pub enum SemWhereConstraint {
    /// A type constraint.
    Type(SemTy),
    /// A `new()` constraint.
    New,
    /// A `struct` constraint.
    Struct,
    /// A `class` constraint.
    Class,
}

/// Kind of a user-defined type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeKind {
    /// A class.
    Class,
    /// A struct.
    Struct,
    /// An enum.
    Enum,
    /// An interface-style class.
    Interface,
}

/// Members of a user-defined type.
#[derive(Debug, Clone, Default)]
pub struct MemberTable {
    /// Fields by name.
    pub fields: HashMap<String, FieldInfo>,
    /// Constants by name.
    pub consts: HashMap<String, ConstInfo>,
    /// Methods by name; the vector holds overloads.
    pub methods: HashMap<String, Vec<MethodInfo>>,
    /// Properties by name.
    pub properties: HashMap<String, PropertyInfo>,
    /// Enum variants in declaration order.
    pub enums: Vec<Ident>,
}

/// A collected field.
#[derive(Debug, Clone)]
pub struct FieldInfo {
    /// Type that declares this field.
    pub declaring_ty: TypeId,
    /// Field name.
    pub name: Ident,
    /// Resolved field type.
    pub ty: SemTy,
    /// Whether the field is static.
    pub is_static: bool,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Source range of the declaration.
    pub span: Span,
    /// Index in the flattened LIR field list.
    pub global_field_idx: u32,
}

/// A collected constant.
#[derive(Debug, Clone)]
pub struct ConstInfo {
    /// Type that declares this constant.
    pub declaring_ty: TypeId,
    /// Constant name.
    pub name: Ident,
    /// Optional explicit type; `None` is inferred in Phase 3.
    pub ty: Option<SemTy>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Source range of the declaration.
    pub span: Span,
    /// Compile-time constant value, when evaluable.
    pub value: Option<ConstValue>,
}

/// A compile-time constant value.
#[derive(Clone, Debug, PartialEq)]
pub enum ConstValue {
    /// 32-bit integer.
    Int(i32),
    /// 64-bit integer.
    Long(i64),
    /// 32-bit float.
    Float(f32),
    /// 64-bit float.
    Double(f64),
    /// String value.
    String(String),
    /// Character value.
    Char(char),
    /// Boolean value.
    Bool(bool),
    /// Null value.
    Null,
}

/// A collected method.
#[derive(Debug, Clone)]
pub struct MethodInfo {
    /// Type that declares this method.
    pub declaring_ty: TypeId,
    /// Method name.
    pub name: MethodName,
    /// Whether the method is static.
    pub is_static: bool,
    /// Whether the method is external.
    pub is_extern: bool,
    /// Whether the method is async.
    pub is_async: bool,
    /// Parameter names and resolved types.
    pub params: Vec<(Ident, SemTy)>,
    /// Resolved return type.
    pub ret: SemTy,
    /// Generic parameter names.
    pub generics: Vec<Ident>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Resolved explicit interface qualifier.
    pub explicit_interface: Option<SemTy>,
    /// Whether the method has a body.
    pub has_body: bool,
    /// Source range of the declaration.
    pub span: Span,
    /// Index in [`SymbolTable::flat_methods`].
    pub flat_index: u32,
    /// Index into the program's host function table when natively implemented.
    pub host_fn_idx: Option<u32>,
    /// `@host("...")` name declared on the method, resolved into [`Self::host_fn_idx`].
    pub host_fn_name: Option<String>,
    /// Dynamic library named by `@import("...")` on an `extern fn`.
    pub import_dll: Option<String>,
    /// Exported symbol name for an `extern fn` (defaults to the method name).
    pub extern_name: Option<String>,
    /// String encoding requested by `@marshal(encoding: "...")`.
    pub marshal_encoding: Option<String>,
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
}

/// A collected property.
#[derive(Debug, Clone)]
pub struct PropertyInfo {
    /// Type that declares this property.
    pub declaring_ty: TypeId,
    /// Property name.
    pub name: Ident,
    /// Resolved property type.
    pub ty: SemTy,
    /// Whether a getter is present.
    pub has_getter: bool,
    /// Whether a setter is present.
    pub has_setter: bool,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Source range of the declaration.
    pub span: Span,
    /// Getter method flat index, when synthesized.
    pub getter_flat_index: Option<u32>,
    /// Setter method flat index, when synthesized.
    pub setter_flat_index: Option<u32>,
    /// Backing field index for auto properties.
    pub backing_field_idx: Option<u32>,
    /// Whether the property is static.
    pub is_static: bool,
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
}

/// One node of the namespace tree.
#[derive(Debug, Clone)]
pub struct NamespaceNode {
    /// Namespace name; empty for the root.
    pub name: String,
    /// Child namespaces.
    pub children: HashMap<String, NamespaceNode>,
    /// Types directly declared in this namespace.
    pub types: Vec<TypeId>,
}

impl NamespaceNode {
    /// Creates an empty namespace node named `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            children: HashMap::new(),
            types: Vec::new(),
        }
    }
}
