# Lumina for Visual Studio (v0.0.1)

Visual Studio 2022 / 2026 extension for the Lumina programming language.

## Features

- Syntax highlighting for `.lu` files (via the VSCode TextMate grammar, including `DotNet.` / `DotNet::`)
- Native XML editor for `.mproj` project files (tags, properties, references and completion)
- LSP client for `lumina-lsp` (optional; requires the language server on `PATH` or `LUMINA_LSP_PATH`)

## Installation

### From VSIX (recommended)

```bat
cd editors\visualstudio
msbuild /t:Restore;Build /p:Configuration=Release
REM -> Lumina.Vsix\bin\Release\Lumina.Vsix.vsix
```

In Visual Studio: `Extensions → Manage Extensions → Install from VSIX`.

### From source (development)

Open `Lumina.sln` in Visual Studio 2022, build, and press F5 to deploy to the
experimental instance. Building requires the Visual Studio SDK component
("Visual Studio extension development").

## Configuration

- `LUMINA_LSP_PATH` environment variable — path to `lumina-lsp.exe`; defaults to
  `lumina-lsp` resolved from `PATH`.

## Notes

The VSIX is not built by the repository's Cargo build; Visual Studio SDK is
required to compile it.

## Related

- [Lumina language specification](../../docs/设计文档.md)
- [VS Code extension](../vscode/)
