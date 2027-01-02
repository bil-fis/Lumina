# 贡献指南（Contributing to Lumina）

感谢参与 Lumina！本文覆盖开发环境、代码约定、测试与提交流程，以及 `locales/*.lumi` 的翻译工作流。

## 开发环境

- Rust 稳定版（edition 2021，`resolver = "2"`；仓库当前在 `rustc 1.100+` 上开发）
- Windows x86_64（`lumina build` 原生产物为目标平台；`check` / `run` 跨平台可用）
- 可选：.NET 桌面运行时 —— CLR 互操作测试（`crates/lumina-cli/tests/clr.rs`）在检测不到运行时会自动跳过
- 可选：`dotnet` SDK（重建 `tests/wpf_hello` 等 CLR 示例时需要）

## 常用命令

```bash
cargo build --workspace                          # 构建
cargo test --workspace                           # 全量测试（当前 967 passed 基线，只增不减）
cargo clippy --workspace --all-targets -- -D warnings   # lint，必须零告警
cargo run -p lumina-cli -- check example.lu      # 快速语法检查
cargo run -p lumina-cli -- run example.lu        # 解释执行
scripts/check-i18n-coverage.sh                   # i18n 门禁（check + build + 四个二进制的 .i18n 节检查）
```

## Workspace 结构

```
crates/
  lumina-lexer        词法与预处理（LUM02xx）
  lumina-parser       语法分析（LUM04xx）
  lumina-ast          AST 定义
  lumina-sema         语义分析与类型检查（LUM03xx / LUM05xx / LUM0705）
  lumina-lowering     AST → LIR 降级（LUM06xx / LUM07xx）
  lumina-lir          中间表示与验证
  lumina-codegen      原生代码生成
  lumina-runtime      运行时（GC、线程、内置函数）
  lumina-stdlib       标准库（`System.Console` 等以源码形式注入）
  lumina-diag         诊断渲染、颜色、i18n 运行时、--explain
  lumina-i18nc        构建期工具：编译/校验 .lumi → .i18n 节（豁免自身 i18n）
  lumina-cli          编译器 CLI（check / run / build / explain）
  lumina-lsp          语言服务器（hover / 补全 / 跳转）
  lumina-packager     luminapack：把 luminabase.exe 打包为 luminabase.dll（构建工具）
  lumina-bootstrap    luminabase / luminabase-static：生成的可执行文件的引导程序
  lumina-runtime-dll  luminart.dll（static-runtime feature 用）
```

## 代码约定

- edition 2021；**不要**全仓跑 `cargo fmt` —— 只用 `rustfmt` 格式化本次改动的文件。
- `cargo clippy -- -D warnings` 必须干净。
- 生产代码不使用 `panic!` / `unwrap()`；测试可以 `unwrap()`，但要用有意义的 `expect("...")` 消息。
- 每个 `pub fn` 必须有 doc comment。
- 改动最小化：不顺手重构无关代码。
- 不修改 `example.lu` 与 `tests/` 下现有脚本（`tests/compile_fail/` 是编译失败的负例夹具，允许新增）。
- 二进制内嵌 `.i18n` 节，语言选择优先级链（`--lang` > `LUMINA_CLI_LOCALE` > 可执行文件同目录 `lumina.cfg` 的 `locale` > `LUMINA_LANG` > 操作系统 UI 语言 > `LC_*`/`LANG` > 内嵌默认 > 硬编码英文）对所有用户可见的二进制生效（见下文 i18n 章节）。

## 新增诊断码（LUMxxxx）流程

1. 在 emit 点（lexer / parser / sema / …）使用新的 `LUMxxxx` 码构造 `Diagnostic`；
   语义分析阶段经由 `ty_check` 的 helper 时会自动提取 `{expected}` / `{got}` / `{name}` 占位符。
2. 在 `crates/lumina-diag/src/explain.rs` 登记：加入 `KNOWN_CODES` 并写英文说明（`--explain` 的最终兜底）。
3. 在 `locales/en.lumi` 写英文源（`message` / `label` / `explain`），在 `locales/zh-CN.lumi` 补中文翻译。
4. 需要无节兜底时（LSP 单测等），同步 `crates/lumina-diag/src/i18n.rs` 的 `BUILTIN` 表。
5. 加测试：诊断渲染断言放 `crates/lumina-diag/tests/diagnostics.rs`，CLI 端到端断言放 `crates/lumina-cli/tests/`。
6. 跑 `cargo run -p lumina-i18nc -- check` —— 缺键是 error，多余键是 warning。

## 提交规范

- 提交信息用 `<前缀>: <简述>` 形式（历史示例：`i18n:`、`test:`、`CLR-10 + WPF:`、`docs:`），每个逻辑改动一个提交，不做大杂烩提交。
- 提交前必须通过：`cargo test --workspace` 全绿 + `cargo clippy -- -D warnings` 干净（涉及 locale 时加 `lumina-i18nc check`）。
- 涉及 `locales/` 的 PR 在描述中列出验证命令输出（见下方审查清单）。

## 测试注意事项

- CLR / WPF / WinForms 测试（`tests/clr.rs`）需要 Windows 与 .NET 运行时；运行时缺失时打印跳过信息并直接通过。
- UI 测试统一使用 3 秒超时语义：`run_with_timeout(3s)` 后进程仍在运行 = 对话框已显示 = 成功；提前退出或非零退出码都算失败。
- 检查二进制是否嵌入了翻译数据：`grep -a LI18N target/debug/<bin>.exe`。

## 拉取请求

1. PR 描述里写明动机、改动范围与验证结果（命令 + 输出摘要）。
2. 保持提交历史整洁（每个提交可独立构建、测试通过）。
3. 涉及用户可见行为（诊断文案、`--help`、`--explain`）时，附中英文输出对比。

---

# Locale 翻译工作流（`locales/*.lumi`）

每个 `.lumi` 文件是一种语言，TOML 格式。`lumina-i18nc` 把 `locales/` 下的所有
`*.lumi` 编译成单个 `.i18n` 数据节，由各构建脚本嵌入 `lumina.exe` /
`lumina-lsp.exe` 等面向用户的二进制。

### 运行时语言选择

默认跟随操作系统 UI 语言（Windows 通过 `GetUserDefaultLocaleName`，中文系统输出
`zh-CN`；Linux/macOS 通过 `LANG` / `LC_*`）。完整优先级从高到低：

1. `--lang <tag>` 命令行参数
2. 环境变量 `LUMINA_CLI_LOCALE`
3. 可执行文件同目录 `lumina.cfg` 中的 `locale` 值（如 `locale = zh-CN-kawaii`）
4. 环境变量 `LUMINA_LANG`
5. 操作系统 UI 语言
6. `LC_ALL` / `LC_MESSAGES` / `LANG`
7. 内嵌默认（`en`）→ `BUILTIN` → 硬编码英文

`lumina.cfg` 支持 `locale = <tag>` 或 `locale: <tag>`，`#` / `;` 开头为注释；
未设置或找不到对应 `.lumi` 时按上述链回退到英文。

### 分工（GCC gettext 模型）

- **开发者**：在 Rust 代码的 emit 点引入新的 `LUMxxxx` 码，在
  `crates/lumina-diag/src/explain.rs` 写英文说明，并在 `locales/en.lumi`
  添加英文源文本。英文是参考 locale。
- **翻译者**：只改动 `<lang>.lumi` 文件，不碰 Rust 代码。新增 `ja.lumi`
  会被 `lumina-i18nc build` 自动纳入 —— blob 里少一个 locale 是 bug，
  不是需要手动登记的步骤。

### 不翻译的内容

- `--help` 占位符：`<SUBCOMMAND>` / `[OPTIONS]` / `[FILES...]`
- 选项名：`--tier`、`--lang`、`--dump-ast` 等
- 命令字面量：`lumina --explain LUM0304`
- 技术值：`interp|jit|auto`、`zh-CN`、`int`、`string`、`Console.WriteLine`、
  `var int x = 1`（代码示例中的字面量保持原样）

### 需要翻译的内容

- 诊断的 `message` / `label` / `explain` / `note` / `hint` 文本
- `help.*` 描述文本（子命令、选项、区块标题）
- `hover.*` 文档摘要与参数说明

### 缩写本地化

与 GCC `.po` 文件惯例一致：

| en | zh-CN |
|----|-------|
| `e.g.` | `例如` |
| `i.e.` | `即` |

### 占位符规则

`{expected}` / `{got}` / `{name}` / `{count}` / `{code}` 等占位符必须与
`en.lumi` **完全一致** —— 名称与数量都不能增减。占位符不一致会导致渲染
出错（未填充的 `{name}` 原样显示）并使 `lumina-i18nc check` 失败。
`{...}`（三个点）是文档文本（如 `\u{...}`），不是占位符。

### zh-CN 术语表

下表术语与 `locales/zh-CN.lumi` 现有译法一致 —— 翻译时请复用，不要另造
译名。标记 *(尚未使用)* 的术语在本仓库还没有既定译法；首次使用前请在 PR
描述中提议。

| en | zh-CN | 用途 |
|----|-------|------|
| diagnostic | 诊断 | `--lang` 选项描述 |
| error | 错误 | severity 关键词、`cli.compile_failed` |
| warning | 警告 | severity 关键词、`cli.warnings_emitted` |
| hint | 提示 | `label.hint`、`severity.hint`、`= 提示:` |
| note | 附注 | `label.note`、`= 附注:` |
| suggestion | 建议 | `label.suggestion`、`= 建议:` |
| lowering | 降级 | LUM0600–LUM0700 说明 |
| runtime | 运行时 | `--tier` 选项描述 |
| chunk | chunk | **保留英文**（LUM0612–LUM0614、LUM0603），不翻译 |
| monomorphize | *(尚未使用)* | 首次使用前先在 PR 中提议 |
| safepoint | *(尚未使用)* | 首次使用前先在 PR 中提议 |
| trait | *(尚未使用)* | 首次使用前先在 PR 中提议 |
| type argument | 类型实参 | LUM0510 相关 |
| overload | 重载 | LUM0316 说明 |
| identifier | 标识符 | LUM0305 |
| member | 成员 | LUM0303、LUM0503 |
| entry point | 入口点 | LUM0702 |
| marshal (FFI) | 封送 | LUM0707 |

### 审查清单（涉及 `locales/` 的 PR）

1. `en.lumi` 的占位符逐字保留（不多不少）。
2. 符号、选项名、命令字面量与技术值未被改动。
3. 缩写已本地化（`e.g.` → `例如`、`i.e.` → `即`）。
4. 键集合与 `en.lumi` 对齐（缺失键 = error，多余键 = warning）。
5. 术语与上方术语表及现有译文一致。
6. `cargo run -p lumina-i18nc -- check locales` 通过（退出码 0）。

### CI 门禁

`scripts/check-i18n-coverage.sh` 校验所有 locale（`lumina-i18nc check`）、
重新构建 blob（`lumina-i18nc build`），并验证面向用户的二进制（`lumina`、
`lumina-lsp`、`luminapack`、`luminabase`）都嵌入了 `.i18n` 节。
