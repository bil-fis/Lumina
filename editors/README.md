# Lumina IDE Plugins

Syntax highlighting and editor support for the Lumina programming language.

| IDE | Directory | Status |
|-----|-----------|--------|
| Visual Studio Code | [`vscode/`](vscode/) | Available |
| Visual Studio | [`visualstudio/`](visualstudio/) | Available |
| JetBrains IDEs | `jetbrains/` | Planned |

## Installation

### Visual Studio Code

```bash
# From the repository root:
cargo build -p lumina-lsp
cd editors/vscode
npm install
npx @vscode/vsce package
# VSCode: Extensions → Install from VSIX → lumina-0.2.0.vsix
```

The language server is resolved from `PATH`, or from the
`lumina.languageServer.path` VSCode setting.

## Development

Each IDE extension is independent. See the README in each directory for build/test instructions.
