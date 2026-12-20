# Lumina for Visual Studio Code

Syntax highlighting and snippets for the Lumina programming language.

## Features

- Syntax highlighting for all Lumina syntax:
  - Keywords, built-in types, operators
  - Preprocessor directives (`#define`, `#if`, `#elif`, `#else`, `#endif`)
  - 4 string literal forms (`"..."`, `@"..."`, `$"..."`, `"""..."""`)
  - Numeric literals (decimal, hex, binary, octal, with `_` separators and `L`/`f`/`d` suffixes)
  - Documentation comments (`/// *docs ... docs*`)
  - Annotations (`@import`, `@test`, etc.)
  - Function names, type names
- Snippets for common constructs (`fn`, `class`, `if`, `for`, `try`, `main`, etc.)
- Bracket matching, auto-closing, comment toggling

## Installation

### From VSIX (recommended for alpha)

```bash
cd editors/vscode
npm install -g @vscode/vsce
vsce package
```

Then in VSCode: `Ctrl+Shift+P` → "Extensions: Install from VSIX" → select `lumina-0.1.0.vsix`.

### From source (development)

Copy `editors/vscode/` into `<VSCode extensions dir>/lumina/`, restart VSCode.

## Known Limitations

- **No LSP** — no autocompletion, go-to-definition, diagnostics, or hover. Only syntax highlighting and snippets.
- **No semantic highlighting** — type-aware coloring requires a language server.
- **Scope names** follow VSCode's standard TextMate scope conventions, but token distinctions between similar constructs (e.g., `var` in different contexts) may not be perfect.

## Related

- [Lumina language specification](../../docs/设计文档.md)
- [Full syntax example](../../example.lu)
