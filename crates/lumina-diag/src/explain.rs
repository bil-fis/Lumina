//! Human-readable explanations for Lumina diagnostic codes.
//!
//! Every code emitted by the compiler has an entry here so users can run
//! `lumina --explain LUMxxxx` to understand an error and how to fix it.

/// All documented diagnostic codes.
pub const KNOWN_CODES: &[&str] = &[
    "LUM0001", "LUM0002", "LUM0003", "LUM0101", "LUM0102", "LUM0200", "LUM0201", "LUM0202",
    "LUM0203", "LUM0204", "LUM0205", "LUM0206", "LUM0207", "LUM0208", "LUM0301", "LUM0302",
    "LUM0303", "LUM0304", "LUM0305", "LUM0306", "LUM0307", "LUM0308", "LUM0309", "LUM0311",
    "LUM0312", "LUM0313", "LUM0314", "LUM0315", "LUM0316", "LUM0320", "LUM0321", "LUM0322",
    "LUM0402", "LUM0410", "LUM0411", "LUM0420", "LUM0430", "LUM0501", "LUM0502", "LUM0503",
    "LUM0504", "LUM0510", "LUM0511", "LUM0512", "LUM0513", "LUM0514", "LUM0515", "LUM0520",
    "LUM0521", "LUM0522", "LUM0530", "LUM0600", "LUM0601", "LUM0602", "LUM0603", "LUM0604",
    "LUM0605", "LUM0606", "LUM0607", "LUM0608", "LUM0609", "LUM0610", "LUM0611", "LUM0612",
    "LUM0613", "LUM0614", "LUM0615", "LUM0616", "LUM0617", "LUM0618", "LUM0620", "LUM0700",
    "LUM0701", "LUM0702", "LUM0703", "LUM0705", "LUM0706", "LUM0707", "LUM0709", "LUM0710",
    "LUM0711",
];

/// Returns the explanation for `code` in `lang`, falling back to English.
///
/// Translations live in the i18n catalog under `<code>.explain`; the hardcoded
/// English text below remains the final fallback.
pub fn lookup_with_lang(code: &str, lang: &str) -> Option<&'static str> {
    crate::i18n::lookup(&format!("{code}.explain"), lang).or_else(|| lookup(code))
}

/// Returns the English explanation for a diagnostic code, or `None` for unknown codes.
pub fn lookup(code: &str) -> Option<&'static str> {
    Some(match code {
        // ---- LUM00xx: internal / tooling ----
        "LUM0001" => "Internal compiler error. This indicates a bug in the compiler, not in your program. Please report the source that triggered it.",
        "LUM0002" => "Internal invariant violation. The compiler reached an unexpected state; please report a minimal reproducer.",
        "LUM0003" => "Unsupported operation in the current build. The feature is recognized but not implemented yet.",

        // ---- LUM01xx: CLI / files ----
        "LUM0101" => "Cannot read source file. Check that the path exists and is readable.\nExample: `lumina check missing.lu`.",
        "LUM0102" => "Source file not found. Verify the path and current working directory.\nExample: `lumina run ./src/app.lu`.",

        // ---- LUM02xx: lexer / preprocessor ----
        "LUM0200" => "Unknown character in source. The lexer cannot classify this byte.\nExample: a stray `@` or non-ASCII punctuation outside a string.",
        "LUM0201" => "Invalid number literal. Check digit separators and suffixes (`f`, `d`, `L`).\nExample: `1__000` or `0xGG`.",
        "LUM0202" => "Unterminated string literal. Close the quote or use a multi-line string.",
        "LUM0203" => "Unterminated block comment. Add a matching `*/`.",
        "LUM0204" => "Invalid escape sequence in a string. Use `\\n`, `\\t`, `\\u{...}`, etc.",
        "LUM0205" => "Invalid preprocessor directive. Check `#if` / `#define` syntax.",
        "LUM0206" => "Unbalanced preprocessor conditional: a `#if` has no matching `#endif`.",
        "LUM0207" => "Duplicate or conflicting preprocessor definition.",
        "LUM0208" => "Invalid character literal. A character literal must contain exactly one character.",

        // ---- LUM03xx: semantic analysis (high frequency) ----
        "LUM0301" => "Integer literal is too large or cannot be parsed. Use a smaller value or a `long` suffix (`L`).",
        "LUM0302" => concat!(
            "Callee is not callable.\n",
            "\n",
            "The value before `(` is not a method, delegate, or function type. Common causes:\n",
            "  - Misspelled method name\n",
            "  - Calling an instance method on a type, or a static method on an instance\n",
            "  - Forgetting parentheses or using a field as a function\n",
            "\n",
            "Example:\n",
            "  var int x = 1; x();   // LUM0302: x is not callable\n",
            "\n",
            "See also: LUM0303 (undefined member), LUM0311 (argument count), LUM0316 (overload ambiguity)."
        ),
        "LUM0303" => concat!(
            "Undefined field or member.\n",
            "\n",
            "The requested member does not exist on the receiver type. Common causes:\n",
            "  - Misspelled field or property name\n",
            "  - Accessing a private member from outside its class\n",
            "  - Wrong receiver type (e.g. an int where a custom class is expected)\n",
            "\n",
            "Example:\n",
            "  var string s = \"x\"; s.Count;   // LUM0303: string has no Count member\n",
            "\n",
            "See also: LUM0302 (not callable), LUM0501 (undefined type)."
        ),
        "LUM0304" => concat!(
            "Type mismatch.\n",
            "\n",
            "An expression's type does not match the expected type. Common causes:\n",
            "  - Assigning a value of one type to a variable of another\n",
            "  - Returning the wrong type from a function\n",
            "  - Passing arguments of the wrong type to a method\n",
            "\n",
            "Example:\n",
            "  var int x = \"hello\";   // LUM0304: expected int, found string\n",
            "\n",
            "See also: LUM0305 (undefined identifier), LUM0316 (ambiguous overload)."
        ),
        "LUM0305" => concat!(
            "Undefined identifier.\n",
            "\n",
            "A name is used before it is declared, is misspelled, or is not in scope.\n",
            "Common causes:\n",
            "  - Typo in a variable or type name\n",
            "  - Missing `import` for the namespace that defines it\n",
            "  - Using a local outside its block\n",
            "\n",
            "Example:\n",
            "  Console.WriteLine(missing);   // LUM0305: undefined identifier\n",
            "\n",
            "See also: LUM0501 (undefined type), LUM0303 (undefined member)."
        ),
        "LUM0306" => "Condition must be a bool. `if`, `while`, and ternary conditions require a boolean expression.\nExample: `if (1) { }` should be `if (1 == 1) { }`.",
        "LUM0307" => "Duplicate declaration. A name is declared twice in the same scope.",
        "LUM0308" => "A void method cannot return a value. Use `return;` instead of `return expr;` in a void method.",
        "LUM0309" => "Invalid use of `this` outside an instance method, or in a static context.",
        "LUM0311" => concat!(
            "Wrong number of arguments.\n",
            "\n",
            "A call supplies more or fewer arguments than the target method accepts.\n",
            "Common causes:\n",
            "  - Forgotten required argument\n",
            "  - Extra trailing argument\n",
            "  - No matching constructor overload\n",
            "\n",
            "Example:\n",
            "  f(1, 2);   // LUM0311: f expects 1 argument\n",
            "\n",
            "See also: LUM0302 (not callable), LUM0316 (ambiguous overload)."
        ),
        "LUM0312" => "A void value cannot be used here. Void methods do not produce a value for assignment or expressions.",
        "LUM0313" => "Only arrays (and indexable collections) can be indexed with `[]`.",
        "LUM0314" => "Argument type mismatch. One of the arguments to a call has the wrong type.",
        "LUM0315" => "Expression cannot be assigned to. The left side of `=` must be a variable, field, or index expression.",
        "LUM0316" => concat!(
            "Ambiguous overload.\n",
            "\n",
            "More than one overload matches the call with equal cost, so the compiler cannot choose.\n",
            "Add an explicit cast or use a more specific argument type.\n",
            "\n",
            "Example:\n",
            "  f(null);   // LUM0316: matches both f(string) and f(Object)\n",
            "\n",
            "See also: LUM0304 (type mismatch), LUM0311 (argument count)."
        ),
        "LUM0320" => "Reachability warning: statements after a terminating `return` / `throw` are unreachable.",
        "LUM0321" => concat!(
            "Missing return.\n",
            "\n",
            "A non-void method has a control-flow path that does not return a value.\n",
            "Add a `return` at the end or in every branch.\n",
            "\n",
            "Example:\n",
            "  fn F() -> int { if (x) { return 1; } }   // LUM0321: missing return\n",
            "\n",
            "See also: LUM0308 (void method returning a value)."
        ),
        "LUM0322" => "Unused value warning. An expression result is computed but never used.",

        // ---- LUM04xx: parser ----
        "LUM0402" => concat!(
            "Unexpected token.\n",
            "\n",
            "The parser found a token where the grammar expected something else. Common causes:\n",
            "  - Missing semicolon, comma, or closing bracket\n",
            "  - Unbalanced parentheses or braces\n",
            "  - Misspelled keyword\n",
            "\n",
            "Example:\n",
            "  var int x = 1   // LUM0402: expected ';'\n"
        ),
        "LUM0410" => "Expected a declaration (class, interface, enum, struct, function, or namespace) at this position.",
        "LUM0411" => "Unexpected item. The token cannot appear here in a class, file, or switch arm.",
        "LUM0420" => "Unsupported unary operator. For example, unary `+` is not implemented; use `x` directly.",
        "LUM0430" => "Expected a pattern in a `switch` arm or `is` expression.",

        // ---- LUM05xx: declarations / types ----
        "LUM0501" => concat!(
            "Undefined type.\n",
            "\n",
            "A type name cannot be resolved. Common causes:\n",
            "  - Misspelled type name\n",
            "  - Missing `import` for the type's namespace\n",
            "  - Using a type before it is declared\n",
            "\n",
            "Example:\n",
            "  var List<int> xs;   // LUM0501 if `import List;` is missing\n",
            "\n",
            "See also: LUM0305 (undefined identifier), LUM0502 (duplicate type)."
        ),
        "LUM0502" => "Duplicate type declaration. Two types share the same fully qualified name.",
        "LUM0503" => "Duplicate member declaration. A type declares the same field, method, or property twice.",
        "LUM0504" => "Invalid base type. A class cannot inherit from itself, a sealed type, or a non-class.",
        "LUM0510" => "Invalid type arguments. A generic type is used with the wrong number or kind of type arguments.",
        "LUM0511" => "Generic constraint violation. A type argument does not satisfy a `where` constraint.",
        "LUM0512" => "Invalid interface implementation. A class claims to implement an interface without providing required members.",
        "LUM0513" => "Invalid access modifier in this context (e.g. `private` on a top-level type).",
        "LUM0514" => "Invalid override. The method does not override an accessible base method.",
        "LUM0515" => "Invalid constant expression. A `const` initializer must be compile-time evaluable.",
        "LUM0520" => "Static/instance context violation. An instance member was accessed from a static context, or vice versa.\nExample: calling an instance method from `static fn Main()` without an object.",
        "LUM0521" => "Invalid field initializer. A field initializer cannot reference instance members or non-constant values.",
        "LUM0522" => "Invalid property declaration. A property needs at least one accessor or a valid auto-property initializer.",
        "LUM0530" => "Invalid attribute/annotation usage. Check the annotation name, target, and arguments.",

        // ---- LUM06xx: lowering / LIR verification ----
        "LUM0600" => "Lowering is not implemented for this language construct in the current version.",
        "LUM0601" => "LIR stack underflow during lowering. The generated instruction sequence pops more values than it pushes; usually a lowering bug.",
        "LUM0602" => "LIR stack overflow or unbalanced stack. The generated instruction sequence leaves unexpected values on the stack.",
        "LUM0603" => "Invalid local slot in generated LIR. A local index is out of range for the chunk.",
        "LUM0604" => "Invalid argument slot in generated LIR. An argument index is out of range for the method signature.",
        "LUM0605" => "Invalid constant pool reference in generated LIR.",
        "LUM0606" => "Invalid branch target in generated LIR. A jump points outside the instruction stream.",
        "LUM0607" => "Invalid exception handler range in generated LIR.",
        "LUM0608" => "Invalid method reference in generated LIR.",
        "LUM0609" => "Invalid type reference in generated LIR.",
        "LUM0610" => "LIR verification failed: value type mismatch on the operand stack.",
        "LUM0611" => "LIR verification failed: wrong stack height at a join point.",
        "LUM0612" => "LIR verification failed: invalid return kind for this chunk.",
        "LUM0613" => "LIR verification failed: duplicate or unreachable local slot.",
        "LUM0614" => "LIR verification failed: invalid switch table or pattern arm.",
        "LUM0615" => "LIR verification failed: invalid delegate or method reference.",
        "LUM0616" => "LIR verification failed: unknown type pattern operand.",
        "LUM0617" => "LIR verification failed: primitive type pattern used with a non-primitive value.",
        "LUM0618" => "LIR verification failed: extern function index out of bounds.",
        "LUM0620" => "LIR verification failed: CLR object type or property index out of bounds.",

        // ---- LUM07xx: entry point / CLI build ----
        "LUM0700" => "Lowering could not generate code for an expression or statement. The construct is parsed but has no LIR lowering yet.\nExample: an unsupported expression in a method body.",
        "LUM0701" => "Code generation failed. The target container could not be produced from the LIR program.",
        "LUM0702" => "Missing entry point. A program must declare `public static fn Main() -> int`.\nExample:\n  public class Program { public static fn Main() -> int { return 0; } }",
        "LUM0703" => "Native build failed. Check that the toolchain files (`luminabase.dll`, `luminart.dll`) are next to `lumina.exe`.",
        "LUM0705" => "@LuminaStd marks a type as part of the Lumina standard library.\n\n\
                      Types with `@LuminaStd` are not compiled in user code: they are skipped \
                      during type collection, so the standard-library declaration stays the only \
                      one. The annotation is reserved for `stdlib/**/*.lu` files; \
                      `lumina build --build-std` compiles those sources.",
        "LUM0706" => "An `extern fn` declaration requires `@import(\"library.dll\")` naming the dynamic library that exports the symbol.",
        "LUM0707" => "FFI supports primitive types, `string` and `System.IntPtr` only; struct/class parameters or return types cannot be marshalled.",
        "LUM0709" => "Versioned `<PackageReference>` in a `.mproj` file is not supported; use `<ProjectReference Include=\"path/to/Lib.mproj\" />` instead.",
        "LUM0710" => "CLR usage (`DotNet.` / `DotNet::`) requires `<EnableDotNet>true</EnableDotNet>` in the project's `.mproj` file.",
        "LUM0711" => "CLR methods with a return value are not supported in this version; only void CLR methods can be called.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{lookup, KNOWN_CODES};

    #[test]
    fn test_lookup_known_code() {
        let explanation = lookup("LUM0304").expect("LUM0304 should be documented");
        assert!(explanation.contains("Type mismatch"));
        assert!(explanation.len() > 80);
    }

    #[test]
    fn test_lookup_unknown_code() {
        assert_eq!(lookup("LUM9999"), None);
        assert_eq!(lookup("garbage"), None);
    }

    #[test]
    fn test_all_codes_documented() {
        let codes = KNOWN_CODES;
        for code in codes {
            assert!(lookup(code).is_some(), "missing explanation for {code}");
        }
    }
}
