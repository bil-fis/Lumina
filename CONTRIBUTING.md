# Contributing to Lumina

## Locale files (`locales/*.lumi`) — translation workflow

Each `.lumi` file is one language, written in TOML. `lumina-i18nc` compiles
every `*.lumi` in `locales/` into a single `.i18n` blob that build scripts
embed into `lumina.exe` / `lumina-lsp.exe` / other user-facing binaries.

### Who does what (GCC gettext model)

- **Developers** introduce a new `LUMxxxx` code at the emission site (Rust),
  document it in `crates/lumina-diag/src/explain.rs`, and add the English
  source text to `locales/en.lumi`. English is the reference locale.
- **Translators** only touch `<lang>.lumi` files. They never edit Rust code.
  A new `ja.lumi` is picked up automatically by `lumina-i18nc build` — a
  missing locale in the blob is a bug, not a manual step.

### What must NOT be translated

- `--help` placeholders: `<SUBCOMMAND>` / `[OPTIONS]` / `[FILES...]`
- Option names: `--tier`, `--lang`, `--dump-ast`, ...
- Command literals: `lumina --explain LUM0304`
- Technical values: `interp|jit|auto`, `zh-CN`, `int`, `string`,
  `Console.WriteLine`, `var int x = 1` (code examples keep their literals)

### What IS translated

- Diagnostic `message` / `label` / `explain` / `note` / `hint` texts
- `help.*` description texts (subcommands, options, section headings)
- `hover.*` documentation summaries and parameter descriptions

### Abbreviations

Localize abbreviations like GCC `.po` files do:

| en | zh-CN |
|----|-------|
| `e.g.` | `例如` |
| `i.e.` | `即` |

### Placeholder rules

Placeholders such as `{expected}` / `{got}` / `{name}` / `{count}` / `{code}`
must appear **exactly** as in `en.lumi` — same names, same count. Adding or
dropping a placeholder breaks rendering (unfilled `{name}` shows up literally)
and fails `lumina-i18nc check`. `{...}` (three dots) is documentation text,
not a placeholder.

### zh-CN terminology (glossary)

Terms below reflect the wording already used in `locales/zh-CN.lumi` — when
translating, reuse these; do not invent alternatives. Terms marked
*(not yet used)* have no established translation in this repo yet; propose one
in the PR description before introducing it.

| en | zh-CN | Notes / where used |
|----|-------|--------------------|
| diagnostic | 诊断 | `--lang` option description |
| error | 错误 | severity keyword, `cli.compile_failed` |
| warning | 警告 | severity keyword, `cli.warnings_emitted` |
| hint | 提示 | `label.hint`, `severity.hint`, `= 提示:` |
| note | 附注 | `label.note`, `= 附注:` |
| suggestion | 建议 | `label.suggestion`, `= 建议:` |
| lowering | 降级 | LUM0600–LUM0700 explanations |
| runtime | 运行时 | `--tier` option description |
| chunk | chunk | **kept in English** (LUM0612–LUM0614, LUM0603); do not translate |
| monomorphize | *(not yet used)* | propose in PR before first use |
| safepoint | *(not yet used)* | propose in PR before first use |
| trait | *(not yet used)* | propose in PR before first use |
| type argument | 类型实参 | LUM0510 area |
| overload | 重载 | LUM0316 explanations |
| identifier | 标识符 | LUM0305 |
| member | 成员 | LUM0303, LUM0503 |
| entry point | 入口点 | LUM0702 |
| marshal (FFI) | 封送 | LUM0707 |

### Reviewer checklist (PRs touching `locales/`)

1. All placeholders from `en.lumi` are preserved verbatim (no more, no less).
2. Symbols, option names, command literals and technical values are untouched.
3. Abbreviations are localized (`e.g.` → `例如`, `i.e.` → `即`).
4. Key set matches `en.lumi` (missing key = error, extra key = warning).
5. Terminology matches the glossary above and existing translations.
6. `cargo run -p lumina-i18nc -- check locales` passes (exit code 0).

### CI gate

`scripts/check-i18n-coverage.sh` validates every locale (`lumina-i18nc
check`), rebuilds the blob (`lumina-i18nc build`) and verifies that the
user-facing binaries (`lumina`, `lumina-lsp`, `luminapack`, `luminabase`)
embed the `.i18n` section.
