# Lumina

Lumina 是一门实验性的静态类型编程语言，配套自研编译器、解释器和原生构建工具链。编译器完全使用 Rust 实现，源码见 [`docs/设计文档.md`](docs/设计文档.md)。

> 当前版本：`alpha-v0.2.1` · 许可证：[Apache-2.0](LICENSE) · 目标平台：Windows x86_64（`build` 子命令），`check` / `run` 跨平台可用。

## 当前状态

完整语法参考 [`example.lu`](example.lu) 已可端到端执行：

```bash
lumina run example.lu                  # 退出码 0，输出完整结果
lumina build example.lu --output build # → Example.exe + Example.dll + luminart.dll
./build/Example.exe                    # 输出与 lumina run 逐行一致
```

## 特性

- **现代类型系统**：类、接口、泛型（含 `where` 约束）、枚举、struct、可空类型（`int?`）、属性、运算符重载、方法重载。
- **表达力强的语法**：模式匹配 `switch`（常量 / 类型 / `null` / 守卫 / `or` 模式）、`for-in`、lambda、方法引用、委托、`is` / `as`、插值字符串、逐字字符串、多行字符串。
- **异常处理**：`try` / `catch` / `finally` / `throw`，以及 `assert if (...)`。
- **元编程与互操作**：文档注释、注解（`@construct`、`@test`、`@import`、`@marshal`、`@implicit`）、`typeof` / `sizeof` / `nameof`、FFI（`extern fn` + `libffi`）、.NET CLR 调用（`DotNet.` / `DotNet::` 前缀）。
- **托管执行**：单代标记-清除 GC（`Gc<T>` / `GC.Collect`）、多线程（`Thread.Start` / `Join` / `Sleep` / `CurrentId`）、`.mproj` 项目文件（多源文件、项目引用、原生资源）。
- **完整工具链**：词法 → 解析 → 语义分析 → LIR 降级与验证 → 解释执行 或 原生打包，各阶段独立成 crate。
- **原生产物**：`lumina build` 生成三文件应用（EXE 引导程序 + 托管 DLL + 运行时 DLL），EXE 带版本 / 图标 / 公司等 Windows 资源。

完整的语言特性清单与语法示例见 [`example.lu`](example.lu)。

## 快速开始

### 前置条件

- Rust 稳定版（edition 2021，`resolver = "2"`）
- Windows x86_64 目标（使用 `build` 时）

### 构建编译器

```bash
cargo build --workspace --release
```

生成的编译器位于 `target/release/lumina.exe`（Windows）或 `target/release/lumina`（其他平台）。

### 运行示例

```bash
# 类型检查
cargo run -p lumina-cli -- check example.lu

# 解释执行
cargo run -p lumina-cli -- run tests/hello/hello.lu

# 带参数运行（参数透传给程序，Environment.Args 读取）
cargo run -p lumina-cli -- run tests/todo.lu add "buy milk"
```

输出：

```
Hello, Lumina!
42
```

## 命令行接口

```
lumina <SUBCOMMAND> [OPTIONS] [FILES...]
```

| 子命令 | 说明 |
|---|---|
| `check` | 类型检查一个或多个源文件，不生成输出 |
| `run` | 编译并用解释器执行源文件，剩余参数透传给程序 |
| `build` | 构建原生可执行文件（Windows） |
| `help` / `-h` / `--help` | 打印帮助 |
| `--version` / `-V` | 打印版本 |

常用选项：

| 选项 | 适用 | 说明 |
|---|---|---|
| `--tier interp\|jit\|auto` | `run` | 执行层，默认 `auto`（当前解析为解释器；JIT 尚未实现） |
| `--dump-ast` / `--dump-doc` | `check` | 打印 AST / 提取的文档注释 |
| `--deny-warnings` | `check` | 将警告视为错误 |
| `--output <dir>` | `build` | 输出目录，默认 `target` |
| `--explain <LUMxxxx>` | 通用 | 查看诊断说明，例如 `lumina --explain LUM0304` |

## 标准库

标准库的类型与方法声明写在 `stdlib/**/*.lu`（34 个文件）。每个方法都是 `extern fn`，用
`@host("name")` 注解绑定到运行时的 host 函数表；`lumina-stdlib` 在 `analyze` 时解析这些
文件来填充符号表，不再有硬编码的注册表。约定见 [stdlib/README.md](stdlib/README.md)。

## 原生构建（Windows）

`lumina build` 将源码编译为三个文件：

```bash
cargo run -p lumina-cli -- build tests/hello/hello.lu --output tests/hello/out
```

产物（以 `HelloApp` 为例）：

| 文件 | 说明 |
|---|---|
| `HelloApp.exe` | 引导程序（由 `luminabase` 模板生成，含版本 / 图标等资源） |
| `HelloApp.dll` | 托管程序集：ECMA-335 CLI 元数据 + `.lumina` 序列化程序段 |
| `luminart.dll` | 原生运行时，导出 `LuminaRuntimeStart` 等 C ABI 入口 |

分发时把这三个文件放在同一目录即可。程序集名按以下优先级确定：

1. `.mproj` 的 `<AssemblyName>`（或 `<Name>`）
2. 源文件顶层命名空间的最后一段
3. 源文件名

### `.mproj` 项目文件示例

`lumina build`（无参数）在当前目录查找唯一的 `*.mproj`；`lumina build <dir>` 在指定目录查找；
`lumina build <file.mproj>` 显式构建；`lumina build <file.lu>` 仍为单文件模式（会向上查找 `.mproj` 读取元数据）。

```xml
<?xml version="1.0" encoding="utf-8"?>
<Project>
  <PropertyGroup>
    <Name>HelloApp</Name>
    <Version>1.0.0</Version>
    <OutputType>Exe</OutputType>
    <AssemblyName>HelloApp</AssemblyName>
    <Sources>src</Sources>
    <SingleFile>false</SingleFile>
    <EnableDotNet>false</EnableDotNet>
    <TargetFramework>net8.0</TargetFramework>
  </PropertyGroup>
  <PropertyGroup>
    <ExecutableIcon>assets/app.ico</ExecutableIcon>
    <ExecutableVersion>1.2.3.4</ExecutableVersion>
    <ExecutableCompany>My Company</ExecutableCompany>
    <ExecutableProduct>My App</ExecutableProduct>
    <ExecutableDescription>Test application</ExecutableDescription>
    <ExecutableCopyright>Copyright 2026</ExecutableCopyright>
  </PropertyGroup>
  <ItemGroup>
    <ProjectReference Include="../OtherLib/OtherLib.mproj" />
  </ItemGroup>
</Project>
```

`Executable*` 的内容写入 EXE 的 `VS_VERSIONINFO` 资源，其中还包含编译器信息（`CompilerName`、`CompilerVersion`、`TargetFramework`）。
`<PackageReference>`（版本化包引用）暂不支持，会报 `LUM0709`。
旧版 `lumina.toml` 仍可作为单文件模式的元数据回退格式。

### .NET CLR 互操作（预览）

设置 `<EnableDotNet>true</EnableDotNet>` 后可用 `DotNet.` / `DotNet::` 前缀调用 .NET 方法（当前仅支持 void 返回，非 void 返回报 `LUM0711`）：

```lumina
DotNet.System.Console.WriteLine("Hello from .NET");
DotNet::System.Console.WriteLine("Hello from .NET"); // 等价
```

`lumina build` 会生成 `runtime_config.json` 及 C# `UnmanagedCallersOnly` 桥接 `LuminaClrBridge.dll`（需本机安装 .NET SDK 与 .NET 8+ 运行时）。参见 [`tests/clr_hello`](tests/clr_hello)。

## 示例程序

| 源文件 | 说明 |
|---|---|
| [`example.lu`](example.lu) | 语言特性全览（约 700 行） |
| [`tests/hello/hello.lu`](tests/hello/hello.lu) | 最小 Hello World，含 `.mproj` 原生构建配置 |
| [`tests/clr_hello/src/Main.lu`](tests/clr_hello/src/Main.lu) | .NET CLR 互操作 PoC（`Hello from .NET`） |
| [`tests/guess/guess.lu`](tests/guess/guess.lu) | 交互式猜数字游戏（随机数 + 用户输入 + 范围选择） |
| [`tests/todo.lu`](tests/todo.lu) | 命令行待办事项 |
| [`tests/word_count.lu`](tests/word_count.lu) | 文本统计 |
| [`tests/md2html.lu`](tests/md2html.lu) | Markdown 转 HTML |
| [`tests/io_test.lu`](tests/io_test.lu) | 文件与目录操作 |

标准库 `Json` 模块支持解析、访问与序列化：

```lumina
var Object data = Json.Parse("{\"name\":\"Alice\",\"age\":30}");
Console.WriteLine(Json.GetString(data, "name"));
Console.WriteLine(Json.GetInt(data, "age"));
Console.WriteLine(Json.Serialize(data));
```

猜数字游戏演示了控制台交互（`Console.ReadLine` / `Console.ReadKey`）、随机数（`Random.Next(min, max)`）与循环控制流：

```bash
cargo run -p lumina-cli -- run tests/guess/guess.lu
# 或打包后运行
cargo run -p lumina-cli -- build tests/guess/guess.lu --output tests/guess/out
```

## IDE 支持

- **VSCode 插件**（v0.2.1）：`editors/vscode/` —— `.lu` 语法高亮（含 `DotNet.` / `::`）、`.mproj` XML 高亮与片段、LSP 客户端
- **Visual Studio 插件**（v0.0.1）：`editors/visualstudio/` —— `.lu` TextMate 语法高亮、`.mproj` XML 编辑器、LSP 客户端
- **LSP 服务器**：`lumina-lsp` —— hover（类型 / 签名 / 标准库 `/// *docs`）、goto definition（用户类型）、文档大纲

插件默认从 `PATH` 查找 `lumina-lsp`；也可以把发行包里的 `dist/` 加入 `PATH`，或在设置中
指定 `lumina.languageServer.path` 为 `lumina-lsp.exe` 的绝对路径。

## 发行包

`lumina-alpha-v0.2.1-windows-x64.zip` 包含：

| 文件 | 说明 |
|---|---|
| `lumina.exe` | 编译器 / 命令行工具 |
| `luminabase.dll` | 引导程序模板 |
| `luminart.dll` | 原生运行时 |
| `lumina-lsp.exe` | LSP 服务器 |

## 项目结构

```text
crates/
├── lumina-diag          结构化诊断与源码位置渲染
├── lumina-lexer         预处理与词法分析
├── lumina-ast           AST 类型定义
├── lumina-parser        声明与表达式解析
├── lumina-sema          语义分析（类型、继承、泛型、重载）
├── lumina-lir           LIR 中间表示、序列化（.lumina）与验证
├── lumina-lowering      AST → LIR 降级
├── lumina-runtime       LIR 解释器
├── lumina-stdlib        内置类型注入与原生函数（Console/IO/Text/Random/…）
├── lumina-codegen       PE/ELF 容器、ECMA-335 元数据、资源节
├── lumina-runtime-dll   原生运行时 DLL（C ABI 导出）
├── lumina-bootstrap     引导程序模板（luminabase）
├── lumina-packager      把引导 EXE 打包为 luminabase.dll
└── lumina-cli           lumina 命令行工具
stdlib/                   标准库声明源码（`.lu` + `@host` 绑定原生实现）
docs/设计文档.md          语言与编译器设计文档
tests/                   示例与测试脚本
```

标准库的类型与方法声明用 Lumina 自己书写在 `stdlib/**/*.lu`，编译时解析后注入语义分析；
原生实现由 `lumina-stdlib` 的 host 函数表提供，二者通过 `@host("...")` 注解绑定。
约定见 [stdlib/README.md](stdlib/README.md)。

## 开发

```bash
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo doc --workspace --no-deps
```

测试覆盖词法、解析、语义、降级、运行时、序列化、代码生成和 CLI 端到端构建。Windows 下链接可能出现 `lumina.pdb` 文件名冲突警告，可忽略。

## 许可证

本项目采用 [Apache License 2.0](LICENSE)。
