use crate::table::SymbolTable;

/// Identifier of a user-defined type in the symbol table.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TypeId(pub u32);

/// A semantic type produced by type resolution.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum SemTy {
    /// The `void` type.
    Void,
    /// The `bool` type.
    Bool,
    /// The `int` / `Int32` type.
    Int,
    /// The `long` / `Int64` type.
    Long,
    /// The `float` / `Float32` type.
    Float,
    /// The `double` / `Float64` type.
    Double,
    /// The `char` type.
    Char,
    /// The `string` type.
    String,
    /// The `object` type.
    Object,
    /// A user-defined class.
    Class(TypeId),
    /// A user-defined struct.
    Struct(TypeId),
    /// A user-defined enum.
    Enum(TypeId),
    /// A user-defined interface.
    Interface(TypeId),
    /// A nullable type.
    Nullable(Box<SemTy>),
    /// An array type.
    Array(Box<SemTy>),
    /// A function type.
    Function {
        /// Parameter types.
        params: Vec<SemTy>,
        /// Return type.
        ret: Box<SemTy>,
    },
    /// A tuple type.
    Tuple(Vec<SemTy>),
    /// Type of the `null` literal, used only during inference.
    Null,
    /// Type of a range expression such as `0..10`.
    Range,
    /// An unbound generic parameter (e.g. `T` inside `Box<T>`).
    GenericParam(String),
    /// An instantiated generic type (e.g. `Box<int>`).
    GenericInstance(TypeId, Vec<SemTy>),
    /// Recovery type used when resolution fails.
    Error,
}

impl SemTy {
    /// Whether this type is the error recovery type.
    pub fn is_error(&self) -> bool {
        matches!(self, SemTy::Error)
    }

    /// Whether this is one of the four numeric primitive types.
    pub fn is_numeric(&self) -> bool {
        matches!(
            self,
            SemTy::Int | SemTy::Long | SemTy::Float | SemTy::Double
        )
    }

    /// Whether this is an integral primitive type.
    pub fn is_integral(&self) -> bool {
        matches!(self, SemTy::Int | SemTy::Long | SemTy::Char | SemTy::Bool)
    }

    /// Whether this type behaves as a reference type.
    pub fn is_reference_like(&self) -> bool {
        matches!(
            self,
            SemTy::Null
                | SemTy::Object
                | SemTy::Class(_)
                | SemTy::Interface(_)
                | SemTy::String
                | SemTy::Array(_)
                | SemTy::Function { .. }
                | SemTy::Nullable(_)
                | SemTy::Tuple(_)
        )
    }

    /// Whether this type behaves as a value type.
    pub fn is_value_like(&self) -> bool {
        matches!(
            self,
            SemTy::Bool
                | SemTy::Int
                | SemTy::Long
                | SemTy::Float
                | SemTy::Double
                | SemTy::Char
                | SemTy::Struct(_)
                | SemTy::Enum(_)
        )
    }

    /// Renders this type using `table` for user-defined type names.
    pub fn display(&self, table: &SymbolTable) -> String {
        match self {
            SemTy::Void => "void".to_owned(),
            SemTy::Bool => "bool".to_owned(),
            SemTy::Int => "int".to_owned(),
            SemTy::Long => "long".to_owned(),
            SemTy::Float => "float".to_owned(),
            SemTy::Double => "double".to_owned(),
            SemTy::Char => "char".to_owned(),
            SemTy::String => "string".to_owned(),
            SemTy::Object => "object".to_owned(),
            SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => table
                .types
                .get(id.0 as usize)
                .map(|info| info.full_name.clone())
                .unwrap_or_else(|| "<unknown>".to_owned()),
            SemTy::Nullable(inner) => format!("{}?", inner.display(table)),
            SemTy::Array(inner) => format!("Array<{}>", inner.display(table)),
            SemTy::Function { params, ret } => {
                let params = params
                    .iter()
                    .map(|ty| ty.display(table))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({params}) -> {}", ret.display(table))
            }
            SemTy::Tuple(items) => {
                let items = items
                    .iter()
                    .map(|ty| ty.display(table))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({items})")
            }
            SemTy::Null => "<null>".to_owned(),
            SemTy::Range => "range".to_owned(),
            SemTy::GenericParam(name) => name.clone(),
            SemTy::GenericInstance(id, args) => {
                let base = table
                    .types
                    .get(id.0 as usize)
                    .map_or_else(|| format!("TypeId({})", id.0), |info| info.name.name.clone());
                let args = args
                    .iter()
                    .map(|ty| ty.display(table))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{base}<{args}>")
            }
            SemTy::Error => "<error>".to_owned(),
        }
    }
}
