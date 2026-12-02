# apica-system

`Apica`, the official runtime for the Apica language. It runs Apica bytecode (`.apb`)
produced by [`apica-compiler`](https://github.com/LucaStarz/apica-compiler) in a
window, with 2D sprites, text, keyboard input and logging.

The bytecode format and value semantics come from
[`apica-common`](https://github.com/LucaStarz/apica-common), which the runtime shares
with the compiler.

## Installation

Download the `Apica` binary for your platform from the
[latest release](https://github.com/LucaStarz/apica-system/releases/latest)
(Linux, Windows and macOS, x64 and ARM64).

Or build it from source:

```sh
cargo build --release
# binary: target/release/Apica

cargo build --release --no-default-features   # without the window (headless only)
```

## Usage

```text
Apica                     Start the runtime in a window
Apica --headless          Start the runtime without a window
Apica --test <file.apb>   Run a single bytecode file and report errors
```

The runtime works from the directory that contains the executable:

```text
Apica
apps/
  APICA_MENU/
    APICA_MENU.apb        # started at boot
    assets/…
  my_game/
    my_game.apb
  other_app.apb           # flat layout also accepted
logs/
  2026-11-28/
    APICA_MENU.log        # written when the app's `logger` spec is true
settings.cfg              # system settings, written when the menu changes one
```

`apps/` and `logs/` are created if they are missing. At boot, the runtime starts
`APICA_MENU`. An application `NAME` is looked up as `apps/NAME/NAME.apb`, then
`apps/NAME.apb`, and its asset paths are relative to its directory.

`Ctrl` + `Escape` asks the current application to quit.

## Applications

Each application runs its `init` entrypoint once, `update` every frame until it calls
`APICA::QuitApp()`, then `quit`.

`APICA::LoadApp("name")` pauses the current application and starts another one. When
the child quits (or crashes), the parent is resumed with its window settings and
resources. When the last application quits, the runtime exits.

Unhandled exceptions are written to the application's log file
(`logs/<date>/<NAME>.log`) instead of stopping the runtime.

### Rights

| Right  | Who has it      | Unlocks                                                    |
| ------ | --------------- | ---------------------------------------------------------- |
| `MENU` | `APICA_MENU`    | `LoadNewApicaDistribuable`, `GetInstalledApps`, `GetAppVersion`, `LoadAppIcon`, `SetSystem…` (language, birthday, hour format, favorite color) |
| `APP`  | every other app | `QuitApp`, `SetWindowTitle` / `Size` / `Resizable` / `ClearColor` |
| `MOD`  | —               | everything else (logging, input, sprites, fonts, time…)    |

Calling a builtin without the required right throws `PermissionDeniedError`.

### Builtins

| Area         | `APICA::` functions                                                              |
| ------------ | -------------------------------------------------------------------------------- |
| Logging      | `LogInfo`, `LogSuccess`, `LogWarning`, `LogError` and their `Logn…` variants     |
| Applications | `QuitApp`, `LoadApp`, `LoadNewApicaDistribuable`, `GetInstalledApps`, `GetAppVersion`, `LoadAppIcon` |
| Window       | `SetWindowTitle`, `SetWindowSize`, `SetWindowResizable`, `SetWindowClearColor`   |
| Keyboard     | `IsKeyPressed`, `IsKeyJustPressed`, `IsKeyReleased`, `IsKeyJustReleased`         |
| Sprites      | `LoadSpritesheet2D`, `UnloadSpritesheet2D`, `DrawSprite2DAt`, `DrawSprite2DScaledAt`, `GetSpritesheet2DColumns` / `Rows` / `Frames` |
| Shapes       | `DrawRectangleAt`, `DrawCircleAt`, `DrawEllipseAt` and their `…OutlineAt` variants, `DrawLineAt` |
| Text         | `LoadFont`, `UnloadFont`, `DisplayTextAt`                                        |
| Shaders      | `LoadShader`, `UnloadShader`, `UseShader`                                        |
| System       | `Get` / `SetSystemLanguage`, `Get` / `SetSystemBirthday`, `Get` / `SetSystemHourFormat`, `Get` / `SetSystemFavoriteColor` |
| Time         | `GetDeltaTime`, `GetActualMilliTimestamp`, `GetFormattedDateTime`, `GetActualFormattedDateTime` |

### System settings

| Setting        | Value                                   | Default    |
| -------------- | --------------------------------------- | ---------- |
| Language       | two lowercase letters (`"en"`)          | `"fr"`     |
| Birthday       | `"MM-DD"` (`"02-29"` allowed)           | `null`     |
| Hour format    | `APICA::HourFormat.H12` or `.H24`       | `H24`      |
| Favorite color | `0xRRGGBB`                              | `0x3A7BD5` |

The settings are saved to `settings.cfg` (one `key=value` per line) after each change
and loaded at startup; a missing file or an invalid line gives the default. An invalid
value throws `InvalidLanguageError` (language) or `ArgumentError` and leaves the setting
unchanged. The `%L` date specifier shows the time in the system hour format.

### Installing applications

`APICA::LoadNewApicaDistribuable()` (`MENU` right) opens the system file manager to
pick an Apica Distribuable (`.apd`, made by `apic pack`). The archive must contain
`<NAME>.apb`, `NAME` being the name of the `.apd` file; it is extracted into
`apps/<NAME>/` (replacing a previous installation, never `APICA_MENU`) and the function
returns `NAME`, or `null` if the user cancelled. The bytecode must have an `id` spec
that no other installed application uses (reinstalling `NAME` keeps its `id`). A
refused file throws `DistribuableInstallError` and leaves the apps directory unchanged.

`APICA::GetInstalledApps()` lists the installed applications (sorted by name, the menu
excluded) without running them, as `list<struct<APICA::AppInfo>!>!`. An
`APICA::AppInfo` has read-only attributes: `name` (`string!`, the name of the bytecode
file, used by `LoadApp`) and one per specification, null when the application does not
declare it: `id`, `title`, `version`, `icon` (`string`), `width`, `height`,
`renderer_width`, `renderer_height` (`uint`) and `logger` (`bool`). An application whose
bytecode cannot be read has only its name. `APICA::GetAppVersion(name)` reads the
`version` spec of one application.

`APICA::LoadAppIcon(name)` loads the image named by the `icon` spec of an installed
application (relative to its directory) as a one-frame spritesheet, or returns `null`
when it has no icon or the image cannot be read. `APICA::DrawSprite2DScaledAt(sheet,
frame, x, y, width, height)` draws a frame at a given size, whatever the image's.

The menu shows each application as a card with its icon (a default one otherwise), its
title and its version (`???` when not declared); Enter launches it.

Methods: `length`, `is_empty`, `bin_repr`, `oct_repr`, `hex_repr`, and `name`,
`details`, `stack_trace` on errors. Methods that modify their receiver (see the
compiler's README): `push`, `pop`, `insert`, `remove_at`, `remove` and `clear`.

### Shapes

| Function                                                   | Draws                                      |
| ---------------------------------------------------------- | ------------------------------------------ |
| `DrawRectangleAt(x, y, width, height, color)`              | a rectangle, `(x, y)` being its top-left corner |
| `DrawRectangleOutlineAt(x, y, width, height, thickness, color)` | the outline of that rectangle, drawn inside it |
| `DrawCircleAt(x, y, radius, color)`                        | a disc centred on `(x, y)`                 |
| `DrawCircleOutlineAt(x, y, radius, thickness, color)`      | the outline of that circle, drawn inside it |
| `DrawEllipseAt(x, y, radius_x, radius_y, color)`           | an ellipse centred on `(x, y)`             |
| `DrawEllipseOutlineAt(x, y, radius_x, radius_y, thickness, color)` | the outline of that ellipse, drawn inside it |
| `DrawLineAt(x1, y1, x2, y2, thickness, color)`             | a segment from `(x1, y1)` to `(x2, y2)`    |

Positions and lengths are logical pixels (`float`, integers accepted); the colour is
`0xRRGGBB`, like the favorite color. A negative length or a colour above `0xFFFFFF`
throws `ArgumentError`; a shape of size zero draws nothing. Edges are anti-aliased.
Shapes are drawn in call order with sprites and text, always with the built-in shape
shader (`UseShader` does not apply to them).

### Shaders

`APICA::LoadShader(vertex_path, fragment_path)` loads WGSL files from the application
directory; either path can be `null` to keep the built-in stage. `APICA::UseShader(id)`
selects the shader for the following draws, `0` being the built-in shader. A vertex
file defines `vs_main`, a fragment file defines `fs_main`:

```wgsl
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(t_diffuse, s_diffuse, in.uv);
    return vec4<f32>(color.rgb * (0.5 + 0.5 * sin(screen.time)), color.a);
}
```

Every file is compiled after [`shader_prelude.wgsl`](src/graphics/shader_prelude.wgsl),
which declares `screen` (`resolution`, `scale`, `offset`, `time` in seconds), the
`t_diffuse` / `s_diffuse` spritesheet texture, `InstanceInput`, `VertexOutput` and the
`quad_corner` / `logical_to_clip` helpers. A shader that does not compile is reported
in the application's log and draws with the built-in shader.

### Dates

`GetFormattedDateTime(timestamp, format)` and `GetActualFormattedDateTime(format)` take
millisecond timestamps and format them in UTC with `strftime`-style specifiers: `%Y`,
`%y`, `%m`, `%B`, `%b`, `%d`, `%e`, `%j`, `%A`, `%a`, `%u`, `%w`, `%H`, `%I`, `%p`,
`%M`, `%S`, `%f`, `%3f`, `%.3f`, `%s`, `%F`, `%T`, `%R`, `%L`, `%D`, `%c`, `%%`… with the
`-` (no padding), `_` (spaces) and `0` flags. The full list is in
[`src/host/datetime.rs`](src/host/datetime.rs).

```apica
APICA::LognInfo(APICA::GetActualFormattedDateTime("%A %-d %B %Y, %H:%M"))
// Saturday 7 March 2026, 09:05
```

### Text

Text uses a built-in 8×8 ASCII font, or a font image laid out as a 16×6 grid of the
ASCII characters `0x20` to `0x7F`. Asset paths must be relative and cannot contain
`..` or `:`.

## Architecture

| Module           | Role                                                                    |
| ---------------- | ----------------------------------------------------------------------- |
| `src/runtime.rs` | Application stack, boot, app lookup, transitions, crash logging         |
| `src/vm/`        | Bytecode reader, function discovery, specs, rights, interpreter, builtins |
| `src/host/`      | `Host` trait and its headless implementation: logs, input, resources, render commands |
| `src/graphics/`  | `winit` window and `wgpu` renderer (`gui` feature)                      |
| `src/test_runner.rs` | `Apica --test`                                                      |

The VM never touches the window: builtins call the `Host`, which records render
commands that the renderer draws at the end of each frame. Without the `gui` feature,
only the headless host is built.

## Development

```sh
cargo test
```

`tests/run_scripts.rs` runs every `tests/apb/**/*.apb` file with `Apica --test`. These
files are compiled from `apica-compiler/tests/apc`; a run fails on any unhandled
exception, any `APICA::LognError` call, or if `update` never calls `QuitApp()`.

Every push to `main` runs the tests. When the version in `Cargo.toml` changes, it also
builds `Apica` for every platform and publishes a release tagged `vX.Y.Z` with the
binaries attached. See [CHANGELOG.md](CHANGELOG.md) for the history.

## License

MIT — see [LICENSE](LICENSE).
