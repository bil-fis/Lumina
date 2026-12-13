//! Type definitions for the Lumina abstract syntax tree.
//!
//! This crate contains no parsing, semantic analysis or printing logic.

use lumina_diag::Span;

/// A named identifier together with its source range.
#[derive(Debug, Clone)]
pub struct Ident {
    /// Identifier spelling.
    pub name: String,
    /// Source range of the identifier.
    pub span: Span,
}

impl Ident {
    /// Creates an identifier named `name` at `span`.
    pub fn new(name: impl Into<String>, span: Span) -> Self {
        Self {
            name: name.into(),
            span,
        }
    }
}

/// A dotted path such as `System.IO.Console`.
#[derive(Debug, Clone)]
pub struct Path {
    /// Path segments in source order.
    pub segments: Vec<Ident>,
    /// Source range covering the whole path.
    pub span: Span,
}

impl Path {
    /// Creates a path consisting of a single identifier.
    pub fn single(ident: Ident) -> Self {
        let span = ident.span;
        Self {
            segments: vec![ident],
            span,
        }
    }
}

/// Declared accessibility of a declaration.
#[derive(Debug, Clone)]
pub enum Visibility {
    /// No visibility modifier was written.
    Inherit,
    /// Public visibility.
    Public,
    /// Private visibility.
    Private,
    /// Protected visibility.
    Protected,
}

/// A documentation comment attached to a declaration.
#[derive(Debug, Clone)]
pub struct DocComment {
    /// Raw content produced by the lexer.
    pub raw: String,
    /// Source range of the comment.
    pub span: Span,
}

/// An annotation such as `@import("user32.dll")`.
#[derive(Debug, Clone)]
pub struct Annotation {
    /// Annotation name path.
    pub name: Path,
    /// Positional and named arguments.
    pub args: Vec<AnnotationArg>,
    /// Source range covering the whole annotation.
    pub span: Span,
}

/// One argument of an [`Annotation`].
#[derive(Debug, Clone)]
pub enum AnnotationArg {
    /// A positional argument.
    Positional(Expr),
    /// A named argument such as `encoding: "utf16"`.
    Named {
        /// Argument name.
        name: Ident,
        /// Argument value.
        value: Expr,
    },
}

/// A reference to a type.
#[derive(Debug, Clone)]
pub struct TypeRef {
    /// Shape of the type reference.
    pub kind: TypeRefKind,
    /// Source range of the type reference.
    pub span: Span,
}

impl TypeRef {
    /// Creates a simple named type such as `int` or `Box<T>`.
    pub fn named_simple(name: Ident, span: Span) -> Self {
        Self {
            kind: TypeRefKind::Named {
                path: vec![name],
                generic_args: Vec::new(),
            },
            span,
        }
    }

    /// Creates the `void` type.
    pub fn void(span: Span) -> Self {
        Self {
            kind: TypeRefKind::Void,
            span,
        }
    }
}

/// Kinds of type reference.
#[derive(Debug, Clone)]
pub enum TypeRefKind {
    /// A named type with optional generic arguments.
    Named {
        /// Dotted name segments.
        path: Vec<Ident>,
        /// Generic arguments.
        generic_args: Vec<TypeRef>,
    },
    /// A nullable type `T?`.
    Nullable(Box<TypeRef>),
    /// A function type `(T, U) -> R`.
    Function {
        /// Parameter types.
        params: Vec<TypeRef>,
        /// Return type.
        return_type: Box<TypeRef>,
    },
    /// A tuple type such as `(int, string)`.
    Tuple(Vec<TypeRef>),
    /// The `void` type.
    Void,
}

/// A parsed source file.
#[derive(Debug, Clone)]
pub struct SourceFile {
    /// File-level namespace declarations in source order.
    pub namespaces: Vec<NamespaceDecl>,
    /// Import declarations.
    pub imports: Vec<ImportDecl>,
    /// Top-level declarations.
    pub items: Vec<Item>,
    /// Source range covering the file.
    pub span: Span,
}

/// A file-level namespace declaration such as `namespace Lumina.Example;`.
#[derive(Debug, Clone)]
pub struct NamespaceDecl {
    /// Dotted namespace path.
    pub path: Vec<Ident>,
    /// Source range of the declaration.
    pub span: Span,
}

/// An import declaration.
#[derive(Debug, Clone)]
pub enum ImportDecl {
    /// A plain `import Path;` declaration.
    Import {
        /// Imported path.
        path: Vec<Ident>,
        /// Optional local alias.
        alias: Option<Ident>,
        /// Source range of the declaration.
        span: Span,
    },
    /// A `from Module import A, B;` declaration.
    From {
        /// Module path.
        module: Vec<Ident>,
        /// Imported names.
        names: Vec<ImportName>,
        /// Source range of the declaration.
        span: Span,
    },
}

/// One imported name inside an [`ImportDecl::From`] declaration.
#[derive(Debug, Clone)]
pub struct ImportName {
    /// Imported name.
    pub name: Ident,
    /// Optional local alias.
    pub alias: Option<Ident>,
    /// Source range of the imported name.
    pub span: Span,
}

/// A top-level declaration.
#[derive(Debug, Clone)]
pub enum Item {
    /// A class or interface declaration.
    Class(ClassDecl),
    /// A struct declaration.
    Struct(StructDecl),
    /// An enum declaration.
    Enum(EnumDecl),
    /// A braced namespace block.
    Namespace(NamespaceBlock),
    /// An import inside a namespace block.
    Import(ImportDecl),
}

/// A braced namespace declaration.
#[derive(Debug, Clone)]
pub struct NamespaceBlock {
    /// Dotted namespace path; at least one segment.
    pub path: Vec<Ident>,
    /// Declarations inside the block.
    pub items: Vec<Item>,
    /// Source range of the block.
    pub span: Span,
}

/// A class or interface declaration.
#[derive(Debug, Clone)]
pub struct ClassDecl {
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
    /// Attached annotations.
    pub annotations: Vec<Annotation>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Type name.
    pub name: Ident,
    /// Whether this class is marked as an interface.
    pub is_interface: bool,
    /// Generic parameters.
    pub generics: Vec<GenericParam>,
    /// Base types and implemented interfaces.
    pub extends: Vec<TypeRef>,
    /// Generic where clauses.
    pub where_clauses: Vec<WhereClause>,
    /// Class members.
    pub members: Vec<ClassMember>,
    /// Source range of the declaration.
    pub span: Span,
}

/// A struct declaration.
#[derive(Debug, Clone)]
pub struct StructDecl {
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
    /// Attached annotations.
    pub annotations: Vec<Annotation>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Type name.
    pub name: Ident,
    /// Generic parameters.
    pub generics: Vec<GenericParam>,
    /// Generic where clauses.
    pub where_clauses: Vec<WhereClause>,
    /// Struct members.
    pub members: Vec<ClassMember>,
    /// Source range of the declaration.
    pub span: Span,
}

/// An enum declaration.
#[derive(Debug, Clone)]
pub struct EnumDecl {
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
    /// Attached annotations.
    pub annotations: Vec<Annotation>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Enum name.
    pub name: Ident,
    /// Variant names.
    pub variants: Vec<Ident>,
    /// Source range of the declaration.
    pub span: Span,
}

/// A generic type parameter.
#[derive(Debug, Clone)]
pub struct GenericParam {
    /// Parameter name.
    pub name: Ident,
    /// Constraints written inline on the parameter.
    pub constraints: Vec<WhereConstraint>,
    /// Source range of the parameter.
    pub span: Span,
}

/// A `where T: ...` clause.
#[derive(Debug, Clone)]
pub struct WhereClause {
    /// Constrained parameter.
    pub param: Ident,
    /// Constraints on the parameter.
    pub constraints: Vec<WhereConstraint>,
    /// Source range of the clause.
    pub span: Span,
}

/// One generic constraint.
#[derive(Debug, Clone)]
pub enum WhereConstraint {
    /// A type constraint such as `IFoo`.
    Type(TypeRef),
    /// A `new()` constraint.
    New,
    /// A `struct` constraint.
    Struct,
    /// A `class` constraint.
    Class,
}

/// A member of a class or struct.
#[derive(Debug, Clone)]
pub enum ClassMember {
    /// A field.
    Field(FieldDecl),
    /// A constant.
    Const(ConstDecl),
    /// A method.
    Method(MethodDecl),
    /// A property.
    Property(PropertyDecl),
}

/// A field declaration.
#[derive(Debug, Clone)]
pub struct FieldDecl {
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
    /// Attached annotations.
    pub annotations: Vec<Annotation>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Whether the field is static.
    pub is_static: bool,
    /// Field name.
    pub name: Ident,
    /// Field type.
    pub ty: TypeRef,
    /// Optional initializer expression.
    pub initializer: Option<Expr>,
    /// Source range of the declaration.
    pub span: Span,
}

/// A constant declaration.
#[derive(Debug, Clone)]
pub struct ConstDecl {
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
    /// Attached annotations.
    pub annotations: Vec<Annotation>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Constant name.
    pub name: Ident,
    /// Optional explicit type.
    pub ty: Option<TypeRef>,
    /// Constant value.
    pub value: Expr,
    /// Source range of the declaration.
    pub span: Span,
}

/// A method declaration.
#[derive(Debug, Clone)]
pub struct MethodDecl {
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
    /// Attached annotations.
    pub annotations: Vec<Annotation>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Whether the method is static.
    pub is_static: bool,
    /// Whether the method is async.
    pub is_async: bool,
    /// Whether the method is external.
    pub is_extern: bool,
    /// Method name.
    pub name: MethodName,
    /// Explicit interface qualifier for `(IFoo).Bar`.
    pub explicit_interface: Option<TypeRef>,
    /// Generic parameters.
    pub generics: Vec<GenericParam>,
    /// Generic where clauses.
    pub where_clauses: Vec<WhereClause>,
    /// Method parameters.
    pub params: Vec<Param>,
    /// Optional return type; `None` means `void`.
    pub return_type: Option<TypeRef>,
    /// Optional body; `None` means abstract, external or interface method.
    pub body: Option<BlockStmt>,
    /// Source range of the declaration.
    pub span: Span,
}

/// The name of a method.
#[derive(Debug, Clone)]
pub enum MethodName {
    /// The `_init` constructor.
    Constructor,
    /// The `_destroy` destructor.
    Destructor,
    /// A named method, including static constructors.
    Named(Ident),
    /// An operator overload.
    Operator(OperatorKind),
}

/// An overloaded operator.
#[derive(Debug, Clone)]
pub enum OperatorKind {
    /// Binary `+`.
    Plus,
    /// Binary `-`.
    Minus,
    /// Binary `*`.
    Star,
    /// Binary `/`.
    Slash,
    /// Binary `%`.
    Percent,
    /// `==`.
    EqEq,
    /// `!=`.
    NotEq,
    /// `<`.
    Lt,
    /// `>`.
    Gt,
    /// `<=`.
    Le,
    /// `>=`.
    Ge,
    /// Indexing `[]`.
    Index,
    /// Unary `-`.
    UnaryMinus,
}

/// A method or lambda parameter.
#[derive(Debug, Clone)]
pub struct Param {
    /// Parameter name.
    pub name: Ident,
    /// Parameter type.
    pub ty: TypeRef,
    /// Source range of the parameter.
    pub span: Span,
}

/// A property declaration.
#[derive(Debug, Clone)]
pub struct PropertyDecl {
    /// Attached documentation comment.
    pub doc: Option<DocComment>,
    /// Attached annotations.
    pub annotations: Vec<Annotation>,
    /// Declared visibility.
    pub visibility: Visibility,
    /// Property name.
    pub name: Ident,
    /// Property type.
    pub ty: TypeRef,
    /// Getter body, if present.
    pub getter: Option<BlockStmt>,
    /// Setter, if present.
    pub setter: Option<SetterDecl>,
    /// Whether the property is static.
    pub is_static: bool,
    /// Initializer for an auto property.
    pub initializer: Option<Expr>,
    /// Source range of the declaration.
    pub span: Span,
}

/// A property setter.
#[derive(Debug, Clone)]
pub struct SetterDecl {
    /// Optional explicit parameter name.
    pub param: Option<Ident>,
    /// Setter body.
    pub body: BlockStmt,
    /// Source range of the setter.
    pub span: Span,
}

/// A statement.
#[derive(Debug, Clone)]
pub enum Stmt {
    /// A local variable declaration.
    Var(VarStmt),
    /// An expression statement.
    Expr(ExprStmt),
    /// A nested block.
    Block(BlockStmt),
    /// An `if` statement.
    If(IfStmt),
    /// A `while` loop.
    While(WhileStmt),
    /// A traditional `for` loop.
    For(ForStmt),
    /// A `for`-`in` loop.
    ForIn(ForInStmt),
    /// A `switch` statement.
    Switch(SwitchStmt),
    /// A `break` statement.
    Break(Span),
    /// A `continue` statement.
    Continue(Span),
    /// A `return` statement.
    Return(ReturnStmt),
    /// A `throw` statement.
    Throw(ThrowStmt),
    /// A `try` statement.
    Try(TryStmt),
    /// An `assert if` statement.
    AssertIf(AssertIfStmt),
    /// An `assert` message statement.
    AssertMsg(AssertMsgStmt),
    /// An empty statement.
    Empty(Span),
}

/// A braced block of statements.
#[derive(Debug, Clone)]
pub struct BlockStmt {
    /// Contained statements.
    pub stmts: Vec<Stmt>,
    /// Source range of the block.
    pub span: Span,
}

/// A local variable declaration.
#[derive(Debug, Clone)]
pub struct VarStmt {
    /// Declared type.
    pub ty: TypeRef,
    /// Variable name.
    pub name: Ident,
    /// Optional initializer.
    pub initializer: Option<Expr>,
    /// Source range of the declaration.
    pub span: Span,
}

/// An expression used as a statement.
#[derive(Debug, Clone)]
pub struct ExprStmt {
    /// The expression.
    pub expr: Expr,
    /// Source range of the statement.
    pub span: Span,
}

/// An `if` statement.
#[derive(Debug, Clone)]
pub struct IfStmt {
    /// Condition expression.
    pub cond: Expr,
    /// Then branch.
    pub then_branch: BlockStmt,
    /// Optional else or else-if branch.
    pub else_branch: Option<ElseBranch>,
    /// Source range of the statement.
    pub span: Span,
}

/// The else part of an [`IfStmt`].
#[derive(Debug, Clone)]
pub enum ElseBranch {
    /// An `else` block.
    Else(BlockStmt),
    /// An `else if` statement.
    ElseIf(Box<IfStmt>),
}

/// A `while` loop.
#[derive(Debug, Clone)]
pub struct WhileStmt {
    /// Loop condition.
    pub cond: Expr,
    /// Loop body.
    pub body: BlockStmt,
    /// Source range of the loop.
    pub span: Span,
}

/// A traditional `for` loop.
#[derive(Debug, Clone)]
pub struct ForStmt {
    /// Optional initializer statement.
    pub init: Option<Box<Stmt>>,
    /// Optional condition.
    pub cond: Option<Expr>,
    /// Optional update statement.
    pub update: Option<Box<Stmt>>,
    /// Loop body.
    pub body: BlockStmt,
    /// Source range of the loop.
    pub span: Span,
}

/// A `for`-`in` loop.
#[derive(Debug, Clone)]
pub struct ForInStmt {
    /// Optional explicit variable type.
    pub var_ty: Option<TypeRef>,
    /// Loop variable name.
    pub var_name: Ident,
    /// Iterable expression.
    pub iterable: Expr,
    /// Loop body.
    pub body: BlockStmt,
    /// Source range of the loop.
    pub span: Span,
}

/// A `switch` statement.
#[derive(Debug, Clone)]
pub struct SwitchStmt {
    /// Value being matched.
    pub value: Expr,
    /// Pattern arms.
    pub cases: Vec<SwitchCase>,
    /// Default arm body.
    pub default: Option<Vec<Stmt>>,
    /// Source range of the statement.
    pub span: Span,
}

/// One arm of a [`SwitchStmt`].
#[derive(Debug, Clone)]
pub struct SwitchCase {
    /// Patterns accepted by this arm.
    pub patterns: Vec<Pattern>,
    /// Optional `when` guard.
    pub guard: Option<Expr>,
    /// Arm body.
    pub body: Vec<Stmt>,
    /// Source range of the arm.
    pub span: Span,
}

/// A `return` statement.
#[derive(Debug, Clone)]
pub struct ReturnStmt {
    /// Optional returned expression.
    pub expr: Option<Expr>,
    /// Source range of the statement.
    pub span: Span,
}

/// A `throw` statement.
#[derive(Debug, Clone)]
pub struct ThrowStmt {
    /// Thrown expression.
    pub expr: Expr,
    /// Source range of the statement.
    pub span: Span,
}

/// A `try` statement.
#[derive(Debug, Clone)]
pub struct TryStmt {
    /// Protected body.
    pub body: BlockStmt,
    /// Catch clauses.
    pub catches: Vec<CatchClause>,
    /// Optional finally block.
    pub finally: Option<BlockStmt>,
    /// Source range of the statement.
    pub span: Span,
}

/// One `catch` clause.
#[derive(Debug, Clone)]
pub struct CatchClause {
    /// Exception variable.
    pub var: Ident,
    /// Exception type.
    pub ty: TypeRef,
    /// Handler body.
    pub body: BlockStmt,
    /// Source range of the clause.
    pub span: Span,
}

/// An `assert if` statement.
#[derive(Debug, Clone)]
pub struct AssertIfStmt {
    /// Condition that must hold.
    pub cond: Expr,
    /// Failure message.
    pub message: Expr,
    /// Source range of the statement.
    pub span: Span,
}

/// An unconditional assert message statement.
#[derive(Debug, Clone)]
pub struct AssertMsgStmt {
    /// Failure message.
    pub message: Expr,
    /// Source range of the statement.
    pub span: Span,
}

/// A switch pattern.
#[derive(Debug, Clone)]
pub enum Pattern {
    /// A constant pattern such as `0`, `"hi"` or `null`.
    Const(Expr),
    /// An or-pattern such as `1 | 2 | 3`.
    Or(Vec<Pattern>),
    /// A type pattern with an optional binding.
    Type {
        /// Matched type.
        ty: TypeRef,
        /// Optional bound name.
        bind: Option<Ident>,
    },
}

/// An expression.
#[derive(Debug, Clone)]
pub enum Expr {
    /// An integer literal.
    Int(IntLit),
    /// A floating-point literal.
    Float(FloatLit),
    /// A character literal.
    Char(CharLit),
    /// A normal, verbatim or multiline string literal.
    String(StringLit),
    /// An interpolated string.
    Interpolated(InterpolatedString),
    /// A boolean literal.
    Bool(BoolLit),
    /// The `null` literal.
    Null(NullLit),
    /// An array literal such as `[1, 2, 3]`.
    ArrayLit(ArrayLitExpr),
    /// A path expression.
    Path(PathExpr),
    /// A binary expression.
    Binary(BinaryExpr),
    /// A unary expression.
    Unary(UnaryExpr),
    /// A ternary expression.
    Ternary(TernaryExpr),
    /// An assignment expression.
    Assign(AssignExpr),
    /// A call expression.
    Call(CallExpr),
    /// An indexing expression.
    Index(IndexExpr),
    /// A member access.
    Member(MemberExpr),
    /// A null-conditional member access.
    NullCondMember(NullCondMemberExpr),
    /// An object creation expression.
    New(NewExpr),
    /// An array creation expression.
    NewArray(NewArrayExpr),
    /// A cast expression.
    Cast(CastExpr),
    /// An `is` expression.
    Is(IsExpr),
    /// An `as` expression.
    As(AsExpr),
    /// A range expression.
    Range(RangeExpr),
    /// A lambda expression.
    Lambda(LambdaExpr),
    /// A `typeof` expression.
    Typeof(TypeofExpr),
    /// A `sizeof` expression.
    Sizeof(SizeofExpr),
    /// A `nameof` expression.
    Nameof(NameofExpr),
    /// A parenthesized expression.
    Paren(ParenExpr),
}

impl Expr {
    /// Returns the source range of the expression.
    pub fn span(&self) -> Span {
        match self {
            Expr::Int(node) => node.span,
            Expr::Float(node) => node.span,
            Expr::Char(node) => node.span,
            Expr::String(node) => node.span,
            Expr::Interpolated(node) => node.span,
            Expr::Bool(node) => node.span,
            Expr::Null(node) => node.span,
            Expr::ArrayLit(node) => node.span,
            Expr::Path(node) => node.span,
            Expr::Binary(node) => node.span,
            Expr::Unary(node) => node.span,
            Expr::Ternary(node) => node.span,
            Expr::Assign(node) => node.span,
            Expr::Call(node) => node.span,
            Expr::Index(node) => node.span,
            Expr::Member(node) => node.span,
            Expr::NullCondMember(node) => node.span,
            Expr::New(node) => node.span,
            Expr::NewArray(node) => node.span,
            Expr::Cast(node) => node.span,
            Expr::Is(node) => node.span,
            Expr::As(node) => node.span,
            Expr::Range(node) => node.span,
            Expr::Lambda(node) => node.span,
            Expr::Typeof(node) => node.span,
            Expr::Sizeof(node) => node.span,
            Expr::Nameof(node) => node.span,
            Expr::Paren(node) => node.span,
        }
    }
}

/// An integer literal.
#[derive(Debug, Clone)]
pub struct IntLit {
    /// Original spelling including separators and suffix.
    pub raw: String,
    /// Optional numeric suffix.
    pub suffix: Option<NumericSuffix>,
    /// Source range of the literal.
    pub span: Span,
}

/// A floating-point literal.
#[derive(Debug, Clone)]
pub struct FloatLit {
    /// Original spelling including separators and suffix.
    pub raw: String,
    /// Optional numeric suffix.
    pub suffix: Option<NumericSuffix>,
    /// Source range of the literal.
    pub span: Span,
}

/// A numeric literal suffix.
#[derive(Debug, Clone)]
pub enum NumericSuffix {
    /// The `L` long suffix.
    Long,
    /// The `f` float suffix.
    Float,
    /// The `d` double suffix.
    Double,
}

/// A character literal.
#[derive(Debug, Clone)]
pub struct CharLit {
    /// Raw text between the quotes.
    pub raw: String,
    /// Source range of the literal.
    pub span: Span,
}

/// A string literal.
#[derive(Debug, Clone)]
pub struct StringLit {
    /// Which string syntax was used.
    pub kind: StringLitKind,
    /// Raw text between the quotes.
    pub raw: String,
    /// Source range of the literal.
    pub span: Span,
}

/// Supported string literal syntaxes.
#[derive(Debug, Clone)]
pub enum StringLitKind {
    /// A standard `"..."` string.
    Normal,
    /// A verbatim `@"..."` string.
    Verbatim,
    /// A triple-quoted multiline string.
    Multiline,
}

/// An interpolated string literal.
#[derive(Debug, Clone)]
pub struct InterpolatedString {
    /// Literal and expression parts in source order.
    pub parts: Vec<InterpolatedPart>,
    /// Source range of the literal.
    pub span: Span,
}

/// One part of an interpolated string literal.
#[derive(Debug, Clone)]
pub enum InterpolatedPart {
    /// A literal text segment.
    Literal(String),
    /// An expression whose value is formatted as a string.
    Expr(Box<Expr>),
}

/// An array literal such as `[1, 2, 3]`.
#[derive(Debug, Clone)]
pub struct ArrayLitExpr {
    /// Element expressions in source order.
    pub elements: Vec<Expr>,
    /// Source range of the literal.
    pub span: Span,
}

/// A boolean literal.
#[derive(Debug, Clone)]
pub struct BoolLit {
    /// Literal value.
    pub value: bool,
    /// Source range of the literal.
    pub span: Span,
}

/// The `null` literal.
#[derive(Debug, Clone)]
pub struct NullLit {
    /// Source range of the literal.
    pub span: Span,
}

/// A path used as an expression.
#[derive(Debug, Clone)]
pub struct PathExpr {
    /// The path.
    pub path: Path,
    /// Source range of the expression.
    pub span: Span,
}

/// A binary expression.
#[derive(Debug, Clone)]
pub struct BinaryExpr {
    /// Binary operator.
    pub op: BinaryOp,
    /// Left operand.
    pub lhs: Box<Expr>,
    /// Right operand.
    pub rhs: Box<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// Binary operators.
#[derive(Debug, Clone)]
pub enum BinaryOp {
    /// `+`.
    Add,
    /// `-`.
    Sub,
    /// `*`.
    Mul,
    /// `/`.
    Div,
    /// `%`.
    Rem,
    /// `==`.
    Eq,
    /// `!=`.
    Ne,
    /// `<`.
    Lt,
    /// `>`.
    Gt,
    /// `<=`.
    Le,
    /// `>=`.
    Ge,
    /// `&`.
    BitAnd,
    /// `|`.
    BitOr,
    /// `^`.
    BitXor,
    /// `<<`.
    Shl,
    /// `>>`.
    Shr,
    /// `&&`.
    LogAnd,
    /// `||`.
    LogOr,
    /// `??`.
    NullCoalesce,
    /// `..`.
    Range,
    /// `..=`.
    RangeInclusive,
}

/// A unary expression.
#[derive(Debug, Clone)]
pub struct UnaryExpr {
    /// Unary operator.
    pub op: UnaryOp,
    /// Operand.
    pub operand: Box<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// Unary operators.
#[derive(Debug, Clone)]
pub enum UnaryOp {
    /// Unary `-`.
    Neg,
    /// Unary `!`.
    Not,
    /// Unary `~`.
    BitNot,
    /// Prefix `++`.
    PreIncrement,
    /// Prefix `--`.
    PreDecrement,
    /// Postfix `++`.
    PostIncrement,
    /// Postfix `--`.
    PostDecrement,
}

/// A ternary conditional expression.
#[derive(Debug, Clone)]
pub struct TernaryExpr {
    /// Condition.
    pub cond: Box<Expr>,
    /// Expression chosen when the condition is true.
    pub then_expr: Box<Expr>,
    /// Expression chosen when the condition is false.
    pub else_expr: Box<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// An assignment expression.
#[derive(Debug, Clone)]
pub struct AssignExpr {
    /// Assignment operator.
    pub op: AssignOp,
    /// Assignment target.
    pub target: Box<Expr>,
    /// Assigned value.
    pub value: Box<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// Assignment operators.
#[derive(Debug, Clone)]
pub enum AssignOp {
    /// `=`.
    Assign,
    /// `+=`.
    AddAssign,
    /// `-=`.
    SubAssign,
    /// `*=`.
    MulAssign,
    /// `/=`.
    DivAssign,
    /// `%=`.
    RemAssign,
    /// `&=`.
    BitAndAssign,
    /// `|=`.
    BitOrAssign,
    /// `^=`.
    BitXorAssign,
    /// `<<=`.
    ShlAssign,
    /// `>>=`.
    ShrAssign,
    /// `??=`.
    NullCoalesceAssign,
}

/// A call expression.
#[derive(Debug, Clone)]
pub struct CallExpr {
    /// Callee expression.
    pub callee: Box<Expr>,
    /// Call arguments.
    pub args: Vec<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// An indexing expression.
#[derive(Debug, Clone)]
pub struct IndexExpr {
    /// Indexed object.
    pub obj: Box<Expr>,
    /// Index expression.
    pub index: Box<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// A member access expression.
#[derive(Debug, Clone)]
pub struct MemberExpr {
    /// Object expression.
    pub obj: Box<Expr>,
    /// Member name.
    pub name: Ident,
    /// Source range of the expression.
    pub span: Span,
}

/// A null-conditional member access expression.
#[derive(Debug, Clone)]
pub struct NullCondMemberExpr {
    /// Object expression.
    pub obj: Box<Expr>,
    /// Member name.
    pub name: Ident,
    /// Source range of the expression.
    pub span: Span,
}

/// An object creation expression.
#[derive(Debug, Clone)]
pub struct NewExpr {
    /// Allocated type.
    pub ty: TypeRef,
    /// Constructor arguments.
    pub args: Vec<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// An array creation expression.
#[derive(Debug, Clone)]
pub struct NewArrayExpr {
    /// Element type.
    pub elem_ty: TypeRef,
    /// Array size.
    pub size: Box<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// A cast expression.
#[derive(Debug, Clone)]
pub struct CastExpr {
    /// Target type.
    pub ty: TypeRef,
    /// Cast expression.
    pub expr: Box<Expr>,
    /// Source range of the expression.
    pub span: Span,
}

/// An `is` expression.
#[derive(Debug, Clone)]
pub struct IsExpr {
    /// Tested expression.
    pub expr: Box<Expr>,
    /// Tested type.
    pub ty: TypeRef,
    /// Source range of the expression.
    pub span: Span,
}

/// An `as` expression.
#[derive(Debug, Clone)]
pub struct AsExpr {
    /// Converted expression.
    pub expr: Box<Expr>,
    /// Target type.
    pub ty: TypeRef,
    /// Source range of the expression.
    pub span: Span,
}

/// A range expression.
#[derive(Debug, Clone)]
pub struct RangeExpr {
    /// Optional start expression.
    pub start: Option<Box<Expr>>,
    /// Optional end expression.
    pub end: Option<Box<Expr>>,
    /// Whether the end is inclusive.
    pub inclusive: bool,
    /// Source range of the expression.
    pub span: Span,
}

/// A lambda expression.
#[derive(Debug, Clone)]
pub struct LambdaExpr {
    /// Lambda parameters.
    pub params: Vec<Param>,
    /// Optional return type.
    pub return_type: Option<TypeRef>,
    /// Lambda body.
    pub body: BlockStmt,
    /// Source range of the expression.
    pub span: Span,
}

/// A `typeof` expression.
#[derive(Debug, Clone)]
pub struct TypeofExpr {
    /// Queried type.
    pub ty: TypeRef,
    /// Source range of the expression.
    pub span: Span,
}

/// A `sizeof` expression.
#[derive(Debug, Clone)]
pub struct SizeofExpr {
    /// Queried type.
    pub ty: TypeRef,
    /// Source range of the expression.
    pub span: Span,
}

/// A `nameof` expression.
#[derive(Debug, Clone)]
pub struct NameofExpr {
    /// Queried path.
    pub path: Path,
    /// Source range of the expression.
    pub span: Span,
}

/// A parenthesized expression.
#[derive(Debug, Clone)]
pub struct ParenExpr {
    /// Inner expression.
    pub inner: Box<Expr>,
    /// Source range of the expression.
    pub span: Span,
}
