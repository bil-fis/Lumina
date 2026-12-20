# Lumina for Visual Studio Code

Syntax highlighting, diagnostics, navigation, and snippets for the Lumina programming language.

## Features

- Syntax highlighting for all Lumina syntax:
  - Keywords, built-in types, operators
  - Preprocessor directives (`#define`, `#if`, `#elif`, `#else`, `#endif`)
  - 4 string literal forms (`"..."`, `@"..."`, `$"..."`, `"""..."""`)
  - Numeric literals (decimal, hex, binary, octal, with `_` separators and `L`/`f`/`d` suffixes)
  - Documentation comments (`/// *docs ... docs*`)
  - Annotations (`@import`, `@test`, etc.)
  - Function names, type names
- Language server support:
  - Diagnostics from the real Lumina lexer, parser, and semantic analyzer
  - Hover with expression types, declaration signatures, and documentation
  - Go to definition for types, methods, fields, properties, and constants in the current file
  - Document outline for namespaces, types, and members
- Snippets for common constructs (`fn`, `class`, `if`, `for`, `try`, `main`, etc.)
- Bracket matching, auto-closing, comment toggling

## Installation

### From VSIX (recommended for alpha)

Build the language server from the repository root, then package the extension:

```bash
cargo build -p lumina-lsp
cd editors/vscode
npm install
npx @vscode/vsce package
```

Then in VSCode: `Ctrl+Shift+P` → "Extensions: Install from VSIX" → select `lumina-0.1.0.vsix`.

The extension resolves `lumina-lsp` from `PATH`. Alternatively, set
`lumina.languageServer.path` to the absolute executable path, for example
`D:\Projects\lumina\target\debug\lumina-lsp.exe`, and reload VSCode.

### From source (development)

Run `npm install` and `npm run compile` before launching the extension in an Extension Development Host.

## Known Limitations

- **Single-file analysis** — project files are not loaded transitively; cross-file definitions are not available yet.
- **No completion** — autocompletion is planned for the next LSP milestone.
- **Full-document reanalysis** — edits use full text synchronization and reparse the current file.
- **No semantic highlighting** — syntax colors still come from the TextMate grammar.
- **Scope names** follow VSCode's standard TextMate scope conventions, but token distinctions between similar constructs (e.g., `var` in different contexts) may not be perfect.

## Related

- [Lumina language specification](../../docs/设计文档.md)
- [Full syntax example](../../example.lu)
