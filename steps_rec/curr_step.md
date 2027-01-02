# Lumina 当前项目进度（curr_step）

> 记录基准：`alpha-v0.2.1`，最近提交 `4076d48`（2027-01-02）。
> 本文件是**当前实现状态**的唯一权威快照；`docs/设计文档.md` 中的 ✅ 仅表示设计已确定，实现状态以本文件为准。
> **进度记录规范**：每次完成任务后，在 `steps_rec/` 新建自增编号 `step<N>.md`（记录改动、文件、验证、提交号），再更新本文件。最新 step：[`step1.md`](step1.md)。

## 1. 工程概况

| 项 | 当前值 |
|---|---|
| 版本 | `0.2.1`（`crates/lumina-cli/Cargo.toml`） |
| Workspace | 16 个 crate，edition 2021，`resolver = "2"` |
| 测试基线 | `cargo test --workspace` → **983 passed / 0 failed / 1 ignored** |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` 干净 |
| i18n | `lumina-i18nc check` → `ok: 852 translations checked`；3 个 locale × 284 键、82 个 LUM 码（`en`、`zh-CN`、`zh-CN-kawaii`） |
| 标准库 | `stdlib/**/*.lu` 36 个文件，135 个 `@host` 方法 |
| 诊断码 | `LUM0000`–`LUM0711`，82 个覆盖码，全部有中英文译文与 `--explain` 说明 |
| 目标平台 | Windows x86_64 原生构建（`check`/`run` 跨平台） |

## 2. 已完成能力

### 2.1 语言前端与编译流水线
- 预处理（`#if` / `#define` / `#endif`）、词法、递归下降 + Pratt 解析、语义分析（符号表、类型检查、重载、接口冲突、`where` 约束、可达性、文档注释提取）
- AST → LIR lowering（含**泛型单态化** `collect_generic_instances` / `mangle_generic_name`、lambda、异常、安全点/栈映射标注）与 LIR 验证器
- 诊断体系 `LUMxxxx`：颜色渲染、源码标注、`--explain`、萌化变体 locale（`--lang zh-CN-kawaii`，仿 kawaii-gcc 风格），`BUILTIN` 兜底 + `.i18n` 节嵌入
- 运行时语言选择：默认跟随操作系统 UI 语言（Windows `GetUserDefaultLocaleName`，中文系统输出 `zh-CN`）；优先级 `--lang` > `LUMINA_CLI_LOCALE` > 可执行文件同目录 `lumina.cfg` 的 `locale` > `LUMINA_LANG` > OS 语言 > `LC_*`/`LANG` > `en`

### 2.2 执行与运行时
- 解释器执行 LIR（`-` `--tier interp|jit|auto` 当前均解析为解释器）
- **两代 GC**（`crates/lumina-runtime/src/gc/mod.rs`）：年轻代复制收集（句柄间接层 + `Box<T>` 所有权转移，存活 2 次 minor 后晋升）、老年代增量标记-清除（`collect_incremental` + 增量更新写屏障 `write_barrier`，解释器在 `StoreField` 与安全点调用）；`Gc<T>` / `GC.Collect` / `GC.CollectionCount` API 保持兼容
- 多线程（`Thread.Start` / `Join` / `Sleep` / `CurrentId`）与 `lock`
- FFI（`extern fn` + `libffi`）、.NET CLR 互操作预览（`DotNet.` / `DotNet::`，仅支持 void 返回方法）
- 35 个 stdlib 类型 / 147 个 MethodDef 的 `Lumina.Runtime` 元数据镜像嵌入 `luminart.dll` 的 `.meta` 节

### 2.3 构建产物与元数据
- `lumina build` 产出三文件：`Example.exe`（native bootstrap）、`Example.dll`（managed PE：ECMA-335 元数据 + `.lumina` 节 + `AssemblyRef("Lumina.Runtime")`）、`luminart.dll`
- `--single-file` 产出单文件自包含 EXE（10 节，运行输出与 `lumina run example.lu` 逐行一致）
- Windows 资源管理器「属性 → 详细信息」：`VS_VERSIONINFO` 含文件/产品版本、公司、说明、版权、内部名称、原始文件名、`CompilerName=Lumina`、`CompilerVersion=0.2.1`、`TargetFramework`；修复了 `IMAGE_RESOURCE_DATA_ENTRY.OffsetToData` 的 RVA 补正
- 编译器元数据以 `.rsrc` 自定义资源 `RT_LUMINAC`（`0x8001`）嵌入，载荷 `LUMC` + 明文签名 `Lumina Compiler v0.2.1 (windows-x86_64); Lumina,Version=v0.2.1; LuminaCompilerMetadata` + 版本/commit/dirty/时间戳/host/tier/LIR 版本/locale/源文件；**不设置 PE CLI Header 数据目录 14**，避免 .NET Framework 4 弹窗
- 云沙箱复验（单文件版）：`score 0.8`、无恶意检出、无网络/落盘，仅 `console_output` 与 `has_pdb` 低危提示，节数 10（`many_sections` 已消除）

### 2.4 工具链与文档
- `lumina`（CLI：check/run/build/explain/help/version）、`lumina-lsp`（hover/补全/跳转；`DotNet` CLR 命名空间由内建知识库提供中英双语 hover 与多级补全，不改 sema 语义）、`lumina-i18nc`（动态 `read_dir` 遍历 `locales/*.lumi`，check/build/stats/dump/extract）、`luminapack`、`luminabase`/`luminabase-static`
- 文档：`README.md`、`CONTRIBUTING.md`（翻译工作流 + zh-CN 术语表 + 审查清单 + CI 门禁说明）、`CHANGELOG.md`、`docs/设计文档.md`、`docs/jit-abi.md`、`scripts/check-i18n-coverage.sh`
- i18n 门禁：`scripts/check-i18n-coverage.sh` 验证所有 locale、blob 与四个用户二进制的 `LI18N` 节

## 3. 未完成特性（按影响排序）

1. **JIT 与分层执行（tier-up）**：`--tier jit` 报 `JIT is not implemented`；无 `lumina-jit` crate；Cranelift 集成、热点计数、栈映射属规划（`docs/jit-abi.md`、MVP-C）
2. **async / await**：仅保留字与 `is_async` 标记，无状态机、调度器、`Task`
3. **闭包（lambda 捕获外部变量）**：当前仅支持无捕获 lambda
4. **完整反射（`System.Reflection`）**：设计第 19 章规划，stdlib 中无对应实现
5. **调试器（DAP / `lumina debug`）**：属 MVP-B 规划，CLI 无 `debug` 子命令
6. **多线程并行安全点轮询与栈映射格式优化**：两代 GC 与写屏障已实现；多线程间并行 GC 协调与 LIR 栈映射位图格式尚未落地
7. **包管理器 / `<PackageReference>`**：版本号包引用报 `LUM0709`，使用 `<ProjectReference>`；长期规划 #15
8. **CLR 有返回值方法**：仅支持 void 返回（`LUM0711`）
9. **Linux ELF / `.so`、AOT、反编译器、性能剖析器、IDE 插件**：长期规划 #17–#20
10. **LSP `goto_definition` 对标准库符号**：仍返回 `None`
11. **降级器具体语法缺口**（`LUM0700`）：实例字段 `??=`、静态字段复合赋值、`base(args)` 带参父类构造、`for-in` 仅限显式类型+字面量有界范围、值/引用类型互转 `cast`、`?.` 无 getter 属性、无初始化器变量声明等
12. **待决设计项**：`switch` 解构模式、泛型协变/逆变、`for-in` 的 `Dispose`、`char`/`string` 索引细节、文档注释→XML 映射、宏/代码生成

设计上明确**不做**：REPL、顶层语句、强名称签名、泛型协变/逆变、`&&`/`||` 运算符重载。

## 4. 当前阶段与下一步建议

**当前阶段**：`alpha-v0.2.1` 已完成「解释器 + 原生三文件/单文件产物 + 完整 i18n + 产物元数据 + 资源管理器属性」闭环，对应设计文档 MVP-A / MVP-B（部分）/ MVP-D（Windows 部分）。

**建议优先级**：
1. JIT（Cranelift + tier-up + 栈映射/安全点）—— 解锁 `--tier jit` 与性能对比
2. async/await 状态机与 `Task`
3. 闭包捕获
4. 调试器（DAP）与 `lumina debug`
5. 标准库反射与多线程安全点轮询

## 5. 近期提交记录

```
4076d48 docs: add NOTICE with third-party library licenses
c4d541a runtime: implement generational GC (copying nursery + incremental old mark-sweep)
feeb3f3 lsp: resolve and display DotNet namespace (hover + completion)
048aee7 i18n: follow OS locale with lumina.cfg and LUMINA_CLI_LOCALE overrides
d7f17ff docs: add steps_rec/curr_step.md and sync design doc with implementation status
ec4d37c i18n: add kawaii Chinese locale variant (zh-CN-kawaii)
c28fd89 meta: embed compiler identity in .rsrc custom resource (RT_LUMINAC)
99923a5 meta: fix RT_VERSION resource RVA and populate Explorer Details fields
```
