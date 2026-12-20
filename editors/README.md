# Lumina IDE Plugins

Syntax highlighting and editor support for the Lumina programming language.

| IDE | Directory | Status |
|-----|-----------|--------|
| Visual Studio Code | [`vscode/`](vscode/) | Available |
| Visual Studio | `visualstudio/` | Planned |
| JetBrains IDEs | `jetbrains/` | Planned |

## Installation

### Visual Studio Code

```bash
cd editors/vscode
npm install -g @vscode/vsce
vsce package
# VSCode: Extensions → Install from VSIX → lumina-0.1.0.vsix
```

## Development

Each IDE extension is independent. See the README in each directory for build/test instructions.
