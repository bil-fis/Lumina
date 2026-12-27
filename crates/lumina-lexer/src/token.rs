use lumina_diag::Span;

/// One lexical token produced by [`crate::Lexer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Category of the token.
    pub kind: TokenKind,
    /// Byte range of the token in the preprocessed source text.
    pub span: Span,
    /// Original spelling of an identifier or literal, when applicable.
    pub value: Option<String>,
}

/// Category of a lexical token.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum TokenKind {
    /// A non-keyword name.
    Identifier,
    /// A decimal, binary, octal or hexadecimal integer.
    IntLiteral,
    /// A floating-point literal, with or without a suffix.
    FloatLiteral,
    /// A single-character literal.
    CharLiteral,
    /// A standard quoted string.
    StringLiteral,
    /// A verbatim string introduced by `@"`.
    VerbatimString,
    /// An interpolated string introduced by `$"`.
    InterpolatedString,
    /// A triple-quoted multiline string.
    MultilineString,
    /// A `*docs ... docs*` documentation comment.
    DocComment,

    /// The `fn` keyword.
    KwFn,
    /// The `class` keyword.
    KwClass,
    /// The `struct` keyword.
    KwStruct,
    /// The `enum` keyword.
    KwEnum,
    /// The `extends` keyword.
    KwExtends,
    /// The `interface` marker keyword.
    KwInterface,
    /// The `prop` keyword.
    KwProp,
    /// The `const` keyword.
    KwConst,
    /// The `var` keyword.
    KwVar,
    /// The `if` keyword.
    KwIf,
    /// The `else` keyword.
    KwElse,
    /// The `while` keyword.
    KwWhile,
    /// The `for` keyword.
    KwFor,
    /// The `in` keyword.
    KwIn,
    /// The `switch` keyword.
    KwSwitch,
    /// The `case` keyword.
    KwCase,
    /// The `default` keyword.
    KwDefault,
    /// The `break` keyword.
    KwBreak,
    /// The `continue` keyword.
    KwContinue,
    /// The `return` keyword.
    KwReturn,
    /// The `try` keyword.
    KwTry,
    /// The `catch` keyword.
    KwCatch,
    /// The `finally` keyword.
    KwFinally,
    /// The `throw` keyword.
    KwThrow,
    /// The `assert` keyword.
    KwAssert,
    /// The `new` keyword.
    KwNew,
    /// The `this` keyword.
    KwThis,
    /// The `null` keyword.
    KwNull,
    /// The `DotNet` keyword introducing CLR paths.
    KwDotNet,
    /// The `true` keyword.
    KwTrue,
    /// The `false` keyword.
    KwFalse,
    /// The `async` keyword.
    KwAsync,
    /// The `await` keyword.
    KwAwait,
    /// The `import` keyword.
    KwImport,
    /// The `from` keyword.
    KwFrom,
    /// The `namespace` keyword.
    KwNamespace,
    /// The `public` keyword.
    KwPublic,
    /// The `private` keyword.
    KwPrivate,
    /// The `protected` keyword.
    KwProtected,
    /// The `extern` keyword.
    KwExtern,
    /// The `static` keyword.
    KwStatic,
    /// The `is` keyword.
    KwIs,
    /// The `as` keyword.
    KwAs,
    /// The `typeof` keyword.
    KwTypeof,
    /// The `sizeof` keyword.
    KwSizeof,
    /// The `nameof` keyword.
    KwNameof,
    /// The contextual `when` keyword.
    KwWhen,
    /// The contextual `where` keyword.
    KwWhere,
    /// The `bool` type keyword.
    KwBool,
    /// The `int` type keyword.
    KwInt,
    /// The `float` type keyword.
    KwFloat,
    /// The `double` type keyword.
    KwDouble,
    /// The `long` type keyword.
    KwLong,
    /// The `char` type keyword.
    KwChar,
    /// The `string` type keyword.
    KwString,
    /// The `object` type keyword.
    KwObject,
    /// The `void` type keyword.
    KwVoid,

    /// The `+` operator.
    Plus,
    /// The `-` operator.
    Minus,
    /// The `*` operator.
    Star,
    /// The `/` operator.
    Slash,
    /// The `%` operator.
    Percent,
    /// The `+=` operator.
    PlusEq,
    /// The `-=` operator.
    MinusEq,
    /// The `*=` operator.
    StarEq,
    /// The `/=` operator.
    SlashEq,
    /// The `%=` operator.
    PercentEq,
    /// The `++` operator.
    PlusPlus,
    /// The `--` operator.
    MinusMinus,
    /// The `=` operator.
    Eq,
    /// The `==` operator.
    EqEq,
    /// The `!` operator.
    Not,
    /// The `!=` operator.
    NotEq,
    /// The `<` operator.
    Lt,
    /// The `>` operator.
    Gt,
    /// The `<=` operator.
    Le,
    /// The `>=` operator.
    Ge,
    /// The `&` operator.
    Amp,
    /// The `&&` operator.
    AmpAmp,
    /// The `&=` operator.
    AmpEq,
    /// The `|` operator.
    Pipe,
    /// The `||` operator.
    PipePipe,
    /// The `|=` operator.
    PipeEq,
    /// The `^` operator.
    Caret,
    /// The `^=` operator.
    CaretEq,
    /// The `~` operator.
    Tilde,
    /// The `<<` operator.
    Shl,
    /// The `>>` operator.
    Shr,
    /// The `<<=` operator.
    ShlEq,
    /// The `>>=` operator.
    ShrEq,
    /// The `?` operator.
    Question,
    /// The `?.` operator.
    QuestionDot,
    /// The `??` operator.
    QuestionQuestion,
    /// The `??=` operator.
    QuestionQuestionEq,
    /// The `->` operator.
    Arrow,
    /// The `=>` operator.
    FatArrow,
    /// The `.` operator.
    Dot,
    /// The `..` range operator.
    DotDot,
    /// The `..=` inclusive range operator.
    DotDotEq,
    /// The `::` punctuation (CLR path separator).
    ColonColon,
    /// The `:` punctuation.
    Colon,
    /// The `;` punctuation.
    Semicolon,
    /// The `,` punctuation.
    Comma,

    /// The `(` punctuation.
    LParen,
    /// The `)` punctuation.
    RParen,
    /// The `{` punctuation.
    LBrace,
    /// The `}` punctuation.
    RBrace,
    /// The `[` punctuation.
    LBracket,
    /// The `]` punctuation.
    RBracket,
    /// The `@` punctuation.
    At,

    /// The end of the token stream.
    Eof,
}
