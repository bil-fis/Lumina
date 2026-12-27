# 标准库声明源码

本目录的 `.lu` 文件是 Lumina 标准库的**声明源码**。编译器（`lumina-stdlib`）在每次语义
分析开始时把它们解析并注入 `SymbolTable`，走与用户代码完全相同的收集流程。

原生实现不在这里：Rust 侧 `crates/lumina-stdlib/src/host/` 提供 host 函数表，二者通过
`@host("...")` 注解按名字绑定。

## 目录与命名空间

| 路径 | 命名空间 | 类型 |
|------|----------|------|
| `Exception.lu` / `Json.lu` / `Text.lu` / `Time.lu` | 根 | `Exception` / `Json` / `Text` / `Time` |
| `IO/File.lu` | `IO` | `IO.File` |
| `Lumina/Generic/List.lu` | `Lumina.Generic` | `Lumina.Generic.List` |
| `System/Console.lu` | `System` | `System.Console` |
| `System/Drawing/Rectangle.lu` | `System.Drawing` | `System.Drawing.Rectangle` |
| `Time/Stopwatch.lu` | `Time` | `Time.Stopwatch` |

- 命名空间由**目录结构**决定，文件内不写 `namespace`；根命名空间文件同样不写。
- 泛型集合声明为 `public class List<T>`；方法参数一律用 `Object`（装箱擦除）。

## 成员写法

```lumina
/// *docs
/// Writes a string followed by a newline.
/// docs*
@host("console_writeline_string")
public static extern fn WriteLine(msg: string) -> void;
```

- **方法**：`public extern fn` + `@host("name")`，以 `;` 结尾、无 body。
- **属性**：`@host("name") public prop Length: int { get { } }`，`@host` 落在 getter 上。
- **`_init` 构造函数**：不写 `public`，注入时由 `fill_host_fn_idx` 统一提升为 `public`。
- **常量**：`public const PI = 3.14159;`（注入后求值）。

## 硬性约定

1. `@host` 的名字必须存在于 `host_fn_table()`（`crates/lumina-stdlib/src/host/mod.rs`）；
   否则注入时报 **LUM0530**。`tests/stdlib_files.rs` 会校验全部名字可命中。
2. 每个文件只声明**一个**与文件名同名的类型，避免 `TypeId` 顺序歧义。
3. 集合、`IO.File/Dir/Path`、`Time.Stopwatch` 的**短名**在注入后被移除，只在
   `import Lumina.Generic;` / `import IO;` / `import Time;` 之后可见。
4. `.lu` 无法表达别名，legacy 全名（`System.Text`、`System.Collections.Generic.List` 等）
   由 `crates/lumina-stdlib/src/inject.rs` 的 `register_aliases` 补齐。
5. `/// *docs … docs*` 会保留到语义表，直接被 LSP hover 使用，请保持文档与签名同步。
