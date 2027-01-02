# zh-CN terminology (GLOSSARY)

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
| label (translation slot) | label | TOML key, never translated |
| message | message | TOML key, never translated |
| explain | explain | TOML key, never translated |
| monomorphize | *(not yet used)* | propose in PR before first use |
| safepoint | *(not yet used)* | propose in PR before first use |
| trait | *(not yet used)* | propose in PR before first use |
| type argument | 类型实参 | LUM0510 area |
| overload | 重载 | LUM0316 explanations |
| identifier | 标识符 | LUM0305 |
| member | 成员 | LUM0303, LUM0503 |
| entry point | 入口点 | LUM0702 |
| marshal (FFI) | 封送 | LUM0707 |
