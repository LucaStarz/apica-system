# Changelog

All notable changes to `apica-system` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.8.0]

Requires `apica-common` 0.8.0.

### Added

- Structures: the VM runs `BuildStruct`, `FieldGet`, `FieldRef` and `FieldSet`, reads
  `struct<Name>` types, and follows the field path of a reference when it dereferences
  it or assigns through it.
- Shapes: `DrawRectangleAt`, `DrawRectangleOutlineAt`, `DrawCircleAt`,
  `DrawCircleOutlineAt`, `DrawEllipseAt`, `DrawEllipseOutlineAt` and `DrawLineAt`
  (position, size, `0xRRGGBB` colour), drawn anti-aliased by a built-in shape shader.
- `icon` spec. `APICA::GetInstalledApps()` returns an `APICA::AppInfo` per
  application: its name and its specs, null when not declared.
- `APICA::LoadAppIcon(name)` (`MENU` right) loads the icon of an installed application;
  `APICA::DrawSprite2DScaledAt` draws a sprite at a given size.
- `BuiltinMethodCallOnPlace`: the collection methods `push`, `pop`, `insert`,
  `remove_at`, `remove` and `clear` modify the variable, attribute or referenced value
  they are called on.

### Fixed

- A function call drops whatever its callee left on the stack when it returns.
- The window clear colour is converted to linear on an sRGB surface, so it shows as
  given instead of lighter.

## [0.7.0]

Requires `apica-common` 0.7.0.

### Added

- The system settings (language, birthday, hour format, favorite color) are saved to
  `settings.cfg`, next to `apps/`, after each change and loaded at startup; invalid
  lines fall back to the defaults.
- Date format specifier `%L`: the time in the system hour format, `%H:%M` (`H24`) or
  `%I:%M %p` (`H12`).
- `APICA::GetInstalledApps()` (requires `MENU`): names of the installed applications,
  sorted, the menu excluded. `APICA::GetAppVersion(name)` (requires `MENU`): the
  `version` spec of an installed application, `null` if it is not installed.
- An application's `id` spec identifies it: installing an `.apd` whose bytecode has no
  `id`, or the `id` of another installed application, throws `DistribuableInstallError`.
- `vm::discovery::read_specs` reads the specs of a bytecode file without running it.

### Changed

- The VM applies the specs through `read_spec_value`, shared with the bytecode scans.
- `host::apps` resolves application paths for the runtime and the new builtins.
- `tests/apb/builtins/functions.apb` calls the new application builtins.

### Removed

- Execution of the `LogicalAnd` and `LogicalOr` opcodes, which the compiler never
  emits (removed from `apica-common`).

## [0.6.0]

Requires `apica-common` 0.6.0.

### Added

- `APICA::LoadNewApicaDistribuable()` (requires `MENU`): opens the system file manager
  (`rfd`, `gui` feature) to pick an Apica Distribuable (`.apd`), checks that the archive
  contains `<NAME>.apb` (`NAME` being the name of the file) and extracts it into
  `apps/<NAME>/`, replacing a previous installation. Returns `NAME`, `null` if the user
  cancelled; a refused file (not a ZIP, missing bytecode, unsafe entry, invalid name,
  `APICA_MENU`) throws `DistribuableInstallError` and changes nothing.
- System settings (require `MENU` to set): `SetSystemBirthday` / `GetSystemBirthday`
  (`"MM-DD"`, `null` until set), `SetSystemHourFormat` / `GetSystemHourFormat`
  (`APICA::HourFormat.H12` or `H24`, default `H24`) and `SetSystemFavoriteColor` / `GetSystemFavoriteColor`
  (`0xRRGGBB`, default `0x3A7BD5`). An invalid value throws `ArgumentError`.
- `tests/apb/builtins/functions.apb` calls the new settings builtins.

## [0.5.0]

Requires `apica-common` 0.5.0.

### Added

- Function values: `LoadFunction` pushes a declared function, `Lambda` pushes a lambda
  and skips its body, `CallValue` calls the function value below the arguments.
  Calling a `null` function throws `NullOperationError`, a wrong number of arguments
  throws `ArgumentError`.

### Fixed

- Calling a function emitted after the running entrypoint (or global initializer) no
  longer silently ends that entrypoint.

## [0.4.0]

First tracked release. Complete rewrite of the runtime on top of `apica-common` 0.4.2:
the virtual machine, the host layer and the renderer are rewritten, and the VM now runs
on the same thread as the window instead of talking to it through channels.

### Added

#### Runtime

- `SystemRuntime`: loads `apps/` and `logs/` next to the executable (creating them if
  needed) and boots the `APICA_MENU` application.
- Applications are looked up as `apps/<NAME>/<NAME>.apb`, then `apps/<NAME>.apb`.
  Application names are limited to ASCII letters, digits, `_` and `-`.
- Application stack: `APICA::LoadApp` pauses the current application (VM, resources and
  window state) and starts the new one; when it quits, the parent is resumed with its
  title, window size, logical size and resources restored.
- Crashes (unhandled exceptions, unreadable or invalid bytecode, missing application)
  are written to the application's log file, then the parent application is resumed.
- Logs are written to `logs/<YYYY-MM-DD>/<NAME>.log` when the `logger` spec is enabled,
  one line per call with its level (`INFO`, `SUCCESS`, `WARN`, `ERROR`).

#### Virtual machine

- New stack-based interpreter (`vm::machine`) for the `apica-common` 0.4 bytecode:
  locals and globals, functions with default parameters, references, lists and
  dictionaries, casts and `typeof`, `try` / `catch` / `finally`, `throw` and
  `BuildError`, with stack traces on errors.
- Functions are indexed in emission order (`vm::discovery`), matching the indices the
  compiler uses for calls. Discovery decodes every top-level instruction, so globals
  initialized with lists, dictionaries, ternaries or `&&` / `||` no longer hide the
  functions declared after them (`UndefinedFunction` at the first call).
- Application specs (`id`, `title`, `version`, window and renderer sizes, `logger`)
  are read from the bytecode, with defaults for missing fields.
- Rights: `MOD` < `APP` < `MENU`. `LoadApp` and `SetSystemLanguage` need `MENU` (only
  `APICA_MENU` has it), window functions and `QuitApp` need `APP`. A missing right
  throws `PermissionDeniedError`.
- Builtin functions of the `APICA::` package: logging (`Log*` / `Logn*`), application
  (`QuitApp`, `LoadApp`), window (title, size, resizable, clear colour), keyboard
  (`IsKeyPressed`, `IsKeyJustPressed`, `IsKeyReleased`, `IsKeyJustReleased`),
  2D spritesheets, fonts, shaders, system language, delta time and timestamps.
- `GetFormattedDateTime` / `GetActualFormattedDateTime` format millisecond timestamps
  in UTC with `strftime`-style specifiers (`%Y`, `%m`, `%d`, `%H`, `%M`, `%S`, `%3f`,
  `%A`, `%B`, `%F`, `%T`, `%c`…, with `-` / `_` / `0` padding flags), without any
  dependency. An unknown specifier throws `ArgumentError`.
- Builtin methods: `length`, `is_empty`, `bin_repr`, `oct_repr`, `hex_repr`, `name`,
  `details`, `stack_trace`.
- `tests/apb/declarations/global_initializers.apb`: functions declared around globals
  with complex initializers.
- Unit tests for date formatting, shaders and the rights of `SetSystemLanguage`.
- Malformed bytecode (missing arguments, bad operands) raises an error instead of
  panicking. Asset paths are rejected when absolute or containing `..` or `:`.

#### Graphics (`gui` feature, enabled by default)

- `winit` window and `wgpu` renderer with a logical resolution: the frame is scaled to
  fit the window, with letterboxing.
- Instanced 2D sprite rendering from spritesheets (PNG and the other formats supported
  by `image`).
- Text rendering with a built-in 8×8 ASCII font, or with a font loaded from a 16×6
  glyph atlas image.
- Application shaders: `LoadShader(vertex_path, fragment_path)` reads WGSL files from
  the application directory (a `null` stage uses the built-in one) and `UseShader(id)`
  selects the shader of the next draws (`0` is the built-in shader). A shared prelude
  (`src/graphics/shader_prelude.wgsl`) declares the bindings, the sprite inputs and
  helpers, and `screen.time` gives the seconds since the runtime started.
  A shader that fails to compile is reported in the application's log and draws with
  the built-in shader. Unreadable or unsafe paths, and `UseShader` on a shader the
  application does not own, throw `ArgumentError`. Unloading the active shader goes
  back to the built-in one, and each paused application keeps its own active shader.
- `Ctrl` + `Escape` asks the current application to quit.

#### Command line

- `Apica`: starts the runtime in a window.
- `Apica --headless`: runs the runtime without a window (nothing is rendered).
- `Apica --test <file.apb>`: runs a single bytecode file headlessly with `MENU`
  rights; it fails on any unhandled exception, on any logged error, or if `update`
  does not call `QuitApp()` within 10 000 ticks.

#### Tooling

- `tests/run_scripts.rs`: every `tests/apb/**/*.apb` file (compiled from
  `apica-compiler/tests/apc`) must pass `Apica --test`.
- GitHub Actions workflow `release.yml`: on every push to `main`, it runs
  `cargo test --all-targets --locked`. When the version in `Cargo.toml` changes, it
  builds `Apica` for Linux, Windows and macOS (x64 and ARM64) and publishes a `vX.Y.Z`
  release with the binaries.
- MIT license declared in `Cargo.toml`.

### Changed

- `apica-common` is now pulled from GitHub at tag `v0.4.2`.
- The menu application is `APICA_MENU` (was `APICA_MAIN`).
- The graphics dependencies (`winit`, `wgpu`, `pollster`, `bytemuck`, `image`) are
  optional, behind the `gui` feature.

### Removed

- The previous module layout: `systems::*`, `utils::*`, `vm::evaluator::*`,
  `vm::nodes::*` and the VM thread with its system ↔ VM command channels.
- The `configs.cfg` configuration file.
- The `bitflags`, `chrono`, `serde`, `serde_json` and `glyphon` dependencies.
- The previous `ci-cd.yml` workflow (replaced by `release.yml`).

[Unreleased]: https://github.com/LucaStarz/apica-system/compare/v0.7.0...HEAD
[0.7.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.7.0
[0.6.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.6.0
[0.5.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.5.0
[0.4.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.4.0
