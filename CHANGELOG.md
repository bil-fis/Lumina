# Changelog

All notable changes to Lumina are documented in this file.

## [0.2.1] - 2026-12-27

### Highlights

**`.mproj` project mode and .NET CLR interop.** `lumina build` now builds XML `.mproj` projects
(multi-file sources, project references, executable resources, `<EnableDotNet>`), and `DotNet.` /
`DotNet::` calls invoke .NET methods through `hostfxr` with an `UnmanagedCallersOnly` C# bridge.
The PoC `tests/clr_hello` prints `Hello from .NET`.

### Added

- `.mproj` XML project files (`crates/lumina-cli/src/mproj.rs`): `<PropertyGroup>` / `<ItemGroup>`,
  `<Sources>` (file or directory, recursive), `<AssemblyName>`, `<OutputType>`, `<SingleFile>`,
  `<Executable*>` resources, `<EnableDotNet>`, `<TargetFramework>`, `<ProjectReference>`, `<DotNetReference>`
- `lumina build` project mode: no argument (current dir), `<dir>`, `<file.mproj>`; `<file.lu>`
  remains single-file mode with `.mproj` metadata discovery and `lumina.toml` fallback
- Multi-file compilation: `analyze_files` + `lower_program_files`, `@EntryMain` entry priority
- FFI (`@import` / `extern fn`, `libffi` marshalling via `LoadLibraryW` / `dlopen`, `Op::CallExtern`)
- GC (`Gc<T>` / `Heap` / `GcTrace`, single-generation mark-and-sweep, `GC.Collect`)
- Threading (`Thread.Start` / `Join` / `Sleep` / `CurrentId`), independent interpreter per thread
- .NET CLR calls: `KwDotNet` keyword, `ColonColon` (`::`) token, `Op::CallClr`,
  `Program.clr_methods`, `LirClrMethod`, `ClrRuntime` via `hostfxr`, generated
  `runtime_config.json` + `LuminaClrBridge.dll` (`UnmanagedCallersOnly`)
- Diagnostics: `LUM0619` (CLR index out of bounds), `LUM0710` (`<EnableDotNet>true</EnableDotNet>`
  required), `LUM0711` (non-void CLR returns unsupported)
- Visual Studio extension v0.0.1 (`editors/visualstudio/`): `.lu` TextMate grammar, `.mproj` XML
  editor association, optional `lumina-lsp` client
- VSCode extension v0.2.1: `.mproj` language/grammar/configuration, `DotNet` and `::` highlighting,
  `dotnet` snippet
- `tests/clr_hello` PoC and 19 new tests (parser / sema / lowering / runtime / CLI)

### Changed

- `.lumina` format version `3` → `4` (`Program::clr_methods`)
- Project manifests migrated from `tests/hello/lumina.toml` and `tests/guess/lumina.toml` to
  `Hello.mproj` and `GuessNumber.mproj`
- `README.md` updated for `alpha-v0.2.1`, `.mproj`, CLR preview, and IDE plugins
- All crates bumped to `0.2.1`

### Known limitations

- `<PackageReference>` (versioned packages) is not supported (`LUM0709`); use `<ProjectReference>`
- CLR calls are limited to void-returning methods (`ReadLine` reports `LUM0711`); building the
  bridge requires the .NET SDK and .NET 8+ runtime
- `goto_definition` for stdlib symbols still returns `None` (carried over from 0.2.0)

## [0.2.0] - 2026-12-27

### Highlights

**Standard library is now `.lu` source files.** `stdlib/**/*.lu` (34 files) declares every stdlib type and 135 host methods via `extern fn` + `@host("name")` annotations. `lumina-stdlib`'s `registry.rs` (-974 lines) and `types.rs` (-65 lines) are gone — `inject_builtins` reads `STDLIB_FILES` through `lumina-lexer` / `lumina-parser` / `lumina-sema`.

**LSP hover shows stdlib docs.** `/// *docs ... docs*` from `.lu` files is rendered in hover for stdlib types and methods (e.g. `Console.WriteLine`, `Rect.Area`).

### Added

- `stdlib/**/*.lu` — 34 files, 135/135 host coverage (System / IO / Text / Json / Time / Lumina.Generic / Exception / CompareTo)
- `lumina-lsp.exe` — LSP server (stdio JSON-RPC)
- `MethodInfo.host_fn_name` / `PropertyInfo.doc` / `MethodInfo.doc` — filled from `@host` annotations and `/// *docs`
- `lumina_sema::parse_doc_comment(&DocComment) -> DocParsed`
- `lumina-lsp` hover falls back to declaration-level doc (stdlib symbols work without per-file `FileDoc`)
- `SourceMap::find_by_name` — idempotent stdlib file registration
- `lumina-sema` `collect_type_names` / `collect_members` / `resolve_extends_and_constraints` are `pub`

### Changed

- `BuiltinInjector` = `fn(&mut SymbolTable, &mut SourceMap, &mut Vec<Diagnostic>)` (was 5-arg fn pointer)
- `analyze(file, sm: &mut SourceMap, inject_builtins)` — `sm` is now `&mut` (43 call sites updated)
- `System.Exception` / `Exception` aliases — `Exception` is root-namespace (`full_name == "Exception"`), `System.Exception` is an alias
- `_init` visibility is `Public` (`.lu` defaults to `Private`; `fill_host_fn_idx` normalizes to `Public`)
- VSCode extension version 0.1.0 → 0.2.0

### Removed

- `lumina-stdlib/src/registry.rs` (-974 lines)
- `lumina-stdlib/src/types.rs` (-65 lines)

### Known limitations

- `goto_definition` for stdlib symbols returns `None` (v0.1 convention — stdlib paths are relative, `Url::from_file_path` needs absolute paths). v0.2 will add a `lumina-stdlib://` virtual URI scheme.
- Type-reference expressions in function bodies (e.g. `var Zzz<int> l;`) do not emit `LUM0501` — only declaration-level type positions are checked. Pre-existing issue, unrelated to `.lu` migration.

## [0.1.2] - 2026-12-20

### Changed

- **Runtime DLL renamed from `lumina.dll` to `luminart.dll`.** The Rust `cdylib` target name changed from `lumina` to `luminart`, so the runtime no longer collides with the `lumina` CLI binary. This also removes the `lumina.pdb` output-filename collision warning that appeared on every `cargo build --workspace`.
- `lumina build` now emits `{AssemblyName}.exe` + `{AssemblyName}.dll` + `luminart.dll`.
- The bootstrap loader looks up `luminart.dll` next to the executable.
- `lumina --explain LUM0703` now names `luminart.dll` as the expected toolchain file.
- All crates bumped to `0.1.2`.

### Notes

- `luminabase.dll` (bootstrap template) is unchanged.
- Existing build outputs that still contain `lumina.dll` must be rebuilt.

## [0.1.1] - 2026-12-20

### Highlights

**`example.lu` now runs end-to-end.** `lumina run example.lu` and `lumina build example.lu` (→ `Example.exe`) produce identical output, exercising every syntax point in the design document.

### Added

- **Stack traces on uncaught exceptions** — `RuntimeError::Exception` now carries a `trace: Vec<TraceEntry>` with method names; CLI prints `  at Method.Name` frames.
- **`lumina --explain LUMxxxx`** — 73 diagnostic codes each have a description; diagnostic rendering appends a `= hint: run \`lumina --explain LUMxxxx\`` line.
- **`Json` stdlib module** — `Json.Parse` / `Json.Serialize` / `GetString` / `GetInt` / `GetDouble` / `GetBool` / `Get` / `GetArray` / `Set` / `TypeOf` (10 static methods, host functions).
- **Generic monomorphization** — `Box<int>` generates a `Box__int` LIR type with its own methods; `new Box<int>(42)`, `box.Get()`, `Box<int>.CompareTo` all work.
- **Built-in `CompareTo`** — `Int32` / `Int64` / `Float32` / `Float64` / `String` / `Char` / `Bool` all support `CompareTo`.
- **Static initialization per type** — `Program.type_init_chunks: Vec<Option<u32>>` triggers static field init + static constructor on first use of each type.
- **`@implicit` conversion** — `SymbolTable.implicit_conversions` records `@implicit` methods; lowering inserts conversion calls.
- **Exception types** — `Exception` / `DivideByZeroException` / `NullReferenceException` / `LuminaException` / `AssertionError` registered with `Message` property.

### Fixed

- Static field read/write in nested namespaces (short-name type registration).
- `new T(...)` constructor resolution in `check_new`.
- `char` literal with escaped quote (`'\''`).
- `?.` null-conditional member access lowering.
- Operator overload dispatch (`+`, `-`, `==`, `!=`) via `resolved_calls`.
- `Range` type alias + `Range` expression lowering.
- `Program.StaticAdd` method reference ordering (pending delegate resolution).
- `-> void` explicit return type lowering.
- `String.SplitLines` method.

### Changed

- `CURRENT_FORMAT_VERSION` bumped from 1 to 2 (v1 blobs rejected; alpha has no compatibility commitment).
- `RuntimeError::Exception` changed from tuple variant to struct variant `{ value, trace }`.
- DLL binary renamed from `lumina_runtime.dll` to `lumina.dll` (runtime + future JIT share one DLL).

### Known limitations

- `lumina run --tier jit` is not implemented (JIT requests fail; `auto` uses the interpreter).
- FFI actual calls (`@import` / `extern fn`) are not implemented — declarations pass sema, but calls need an FFI runtime.
- `@test` annotation runtime behavior is not implemented (`lumina test` command is absent).
- Windows Resource Manager `VersionInfo` displays empty values (data in `.rsrc` is correct, but the Windows API returns empty values — independent issue).
- GC uses `Rc` (cycle leaks — long-term issue).
- Linux / macOS native bootstrap is not implemented (`dist/` is Windows x64 only).

## [0.1.0] - 2026-12-13

Initial alpha release. See git history for details.
