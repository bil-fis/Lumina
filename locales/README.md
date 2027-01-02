# Lumina locale files (`locales/*.lumi`)

Each `.lumi` file is one language, written in TOML. `lumina-i18nc` compiles
every `*.lumi` in this directory into a single `.i18n` blob that build scripts
embed into `lumina.exe` / `lumina-lsp.exe` / other user-facing binaries.

## Who does what (GCC gettext model)

- **Developers** introduce a new `LUMxxxx` code at the emission site (Rust),
  document it in `crates/lumina-diag/src/explain.rs`, and add the English
  source text to `locales/en.lumi`. English is the reference locale.
- **Translators** only touch `<lang>.lumi` files. They never edit Rust code.
  A new `ja.lumi` is picked up automatically by `lumina-i18nc build` — a
  missing locale in the blob is a bug, not a manual step.

## What must NOT be translated

- `--help` placeholders: `<SUBCOMMAND>` / `[OPTIONS]` / `[FILES...]`
- Option names: `--tier`, `--lang`, `--dump-ast`, ...
- Command literals: `lumina --explain LUM0304`
- Technical values: `interp|jit|auto`, `zh-CN`, `int`, `string`,
  `Console.WriteLine`, `var int x = 1` (code examples keep their literals)

## What IS translated

- Diagnostic `message` / `label` / `explain` / `note` / `hint` texts
- `help.*` description texts (subcommands, options, section headings)
- `hover.*` documentation summaries and parameter descriptions

## Abbreviations

Localize abbreviations like GCC `.po` files do:

| en | zh-CN |
|----|-------|
| `e.g.` | `例如` |
| `i.e.` | `即` |

## Placeholder rules

Placeholders such as `{expected}` / `{got}` / `{name}` / `{count}` / `{code}`
must appear **exactly** as in `en.lumi` — same names, same count. Adding or
dropping a placeholder breaks rendering (unfilled `{name}` shows up literally)
and fails `lumina-i18nc check`. `{...}` (three dots) is documentation text,
not a placeholder.

## Reviewer checklist (PRs touching `locales/`)

1. All placeholders from `en.lumi` are preserved verbatim (no more, no less).
2. Symbols, option names, command literals and technical values are untouched.
3. Abbreviations are localized (`e.g.` → `例如`, `i.e.` → `即`).
4. Key set matches `en.lumi` (missing key = error, extra key = warning).
5. Terminology matches `GLOSSARY.md` and existing translations.
6. `cargo run -p lumina-i18nc -- check locales` passes (exit code 0).
