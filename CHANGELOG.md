# Changelog

All notable changes to `apica-system` are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.14.0]

Requires `apica-common` 0.14.0.

### Added

- Interface: `Button`, `Checkbox`, `Slider`, `ProgressBar`, `TextInput`, `Dropdown`, `TabBar`,
  `BeginScrollArea`, `EndScrollArea`, `Tooltip`, `MessageBox` and `ShowNotification`.
- Window: its monitor, position and state, `SetTargetFPS`, `SetVSync`, `SetWindowIcon`,
  `SetRendererSize`, `SetScalingMode`, `SetKeepScreenOn`…
- Inputs: typed text, repeated and held keys, double clicks, drags, cursors, the name and the dead
  zone of the gamepads, `GetLastInputDevice`.
- Drawings: curves, rings, arrows, dashed lines, grids, nine-slices, textured polygons, batches of
  sprites, tiled backgrounds, `SetGlobalTint`, outlined and turned text, `BlendMode.Multiply`.
- Lights (`SetAmbientLight`, `DrawLight`), `FlashScreen` and `FadeScreen`.
- Images made by the application (`CreateImage`, `SetImagePixel`, `UpdateImage`), `GetPixelColor`,
  `GetCanvasPixelColor` and `SaveCanvas`.
- Particle emitters, and particles drawn with a sprite that turns.
- `PauseTimer`, `ResumeTimer`, `GetTimerRemaining` and `SetTimeScale`.
- Audio: volume groups, `CrossfadeMusic`, `PlaySoundAt`, `SetMusicLoop`, `PlayTone`,
  `SetAudioEffect`, `GetMusicSpectrum`…
- Collisions: rays, polygons, pixels of sprites, `MoveCircle`, `BounceVector` and the spatial grids.
- `SaveData` and `LoadData`, files read and written in one call, JSON, CSV, Base64, compression and
  SHA-256.
- The 38 methods of `apic` 0.14.0, sets, and lists spread into arguments.
- The instructions of the bytecode version 6, and the compressed `.apb` files. The applications
  compiled for the previous versions still run.

### Changed

- Loops on numbers are about 1.8 times faster, the attributes of instances 2.6 times and the
  elements of lists 2.9 times, for applications compiled with `apic` 0.14.0. A large `switch` is 3 to
  4 times faster.
- Changing an element of a list no longer copies the list.

### Fixed

- A damaged bytecode file is reported as such.

## [0.13.0]

Requires `apica-common` 0.13.0.

### Added

- `After`, `Every`, `CancelTimer` and `IsTimerActive`: functions called later, or regularly.
- `Tween`: a number that goes to a value by itself, with an `APICA::Easing`.
- `ParticleConfig`, `EmitParticles`, `DrawParticles`, `ClearParticles` and `GetParticleCount`.
- `FindPath`: the shortest way between two cells of a map.
- `BindAction`, `IsActionPressed`, `IsActionJustPressed`, `IsActionReleased` and
  `IsActionJustReleased`: named actions, whatever the key or the gamepad button.
- List methods `reduce`, `zip`, `groupBy` and `distinct`.
- The instructions of the bytecode version 5: the table of the texts, and the instructions that
  do the work of several others. The applications compiled for the previous versions still run.

### Changed

- Texts are shared rather than copied, and the operations on numbers are faster.
- The error messages name the builtin methods in camelCase, like `apic` 0.13.0 (`toUpper`,
  `isEmpty`, `removeAt`…). The applications already compiled still run.

## [0.12.0]

Requires `apica-common` 0.12.0.

### Added

- The opcodes of `foreach` (`BuildIterator` and `NextElement`), also over a reference to a
  list or a dict, whose elements can then be modified.
- Runtime errors are located: the crash message in the log and `Apica --test` show the calls
  being run with their file and line (`at Enemy.hit (src/enemy.apc:42)`), also for an endless
  loop or recursion, and `error.stack_trace` holds them. The application must be compiled by
  `apic` 0.12.0, without `--no-debug`.
- The opcodes of `??` and of the references to an element (`JumpIfNotNull` and `ElementRef`).
- `LoadFont` takes TrueType and OpenType fonts (`.ttf`, `.otf`): smooth at any size, with
  characters of their own widths, which the measures, the alignment and the wrapping of
  the text follow. An unreadable or invalid file is an `ArgumentError`.
- The built-in font has the accented capitals of the European languages, the missing ASCII
  characters (the apostrophe, `%`, `&`, `[`…) and `« » … € £ ° × ÷ ¿ ¡ ©`.
- `MoveRectInTilemap`: `MoveRect` against the solid tiles of a map.
- `GetAnimationFrame`: the frame of a spritesheet animation at a given time.
- `WorldToScreenX`, `WorldToScreenY`, `SetCameraBounds` and `SetCameraRotation`.

### Changed

- A character a font does not have is drawn as the closest one it has (`é` as `e`, `’` as
  `'`), rather than as a question mark.

### Fixed

- A `null` variable that was assigned a constant could not be assigned again.
- `numbers as list<float!>!` converts the numbers of the collection (in `apica-common`).

## [0.11.0]

Requires `apica-common` 0.11.0.

### Changed

- Releases hold a zip per platform (`Apica-linux-x64.zip`…) instead of the binary alone:
  `Apica` and an `apps/` directory with the menu and the official applications.

### Added

- Text: `DisplayTextAlignedAt` (each line from, around or up to `x`),
  `DisplayTextWrappedAt` (line breaks between words) and `MeasureWrappedTextHeight`.
- `BeginClip` and `EndClip` keep the draws inside a rectangle; clips nest, follow the
  camera, and end with the canvas or the frame.
- `SetBlendMode`: `Alpha`, `Additive` or `Subtract`, kept by each application, also with
  its own shaders.
- List methods `map`, `filter`, `find`, `any`, `all` and `sort_by`. Their function runs
  as an ordinary call: the instruction budget of a frame, the call depth and exceptions
  apply to it.
- `UninstallApp` (`MENU` right) deletes an installed application and its files; not the
  menu nor a running application (`AppUninstallError`).
- `GetAppName`, `GetOwnVersion` and `IsWindowFocused`.
- `CheckLinesCollision`, `CheckLineRectCollision` and `IsPointInPolygon`.
- `GetMouseDeltaX` / `GetMouseDeltaY`, and `VibrateGamepad`, which stops when the
  application closes or is paused.
- Files: `RenameFile`, `CopyFile`, `DirectoryExists` and `GetFileSize`, confined to the
  directory of the application and refusing its protected files like the others.
- Shader parameters: `SetShaderFloat` (16 numbers) and `SetShaderColor` (8 colours), read
  with `shader_float` and `shader_color` of the shader prelude. These two names, and
  `ShaderParams` and `shader_params`, can no longer be declared by a shader.
- `DrawTilemapAt` (a map in one call, only its visible cells being drawn),
  `DrawSprite2DRegionAt` (any part of an image) and `DrawGradientRectangleAt`.
- `SaveScreenshot`: the screen as a PNG file in the directory of the application.
- `GetLastKeyPressed` and `GetKeyName`, which follows the keyboard layout for the letters
  already pressed.
- `MoveRect` moves a rectangle up to the obstacles on its way.
- `SetSoundPan`, `FadeMusic` and `GetMusicLength`.

### Fixed

- On Windows, a protected file could be written through a name ending with dots or
  spaces (`GAME.apb.`).

## [0.10.0]

Requires `apica-common` 0.10.0 (bytecode version 4).

### Added

- Files of the application, in its directory (the one holding its `.apb`): `OpenFile`
  in the modes of `APICA::FileMode` (writing modes create the missing directories),
  `ReadFile`, `ReadLine`, `WriteFile`, `WriteLine`, `CloseFile`, `FileExists`,
  `DeleteFile` (a file or an empty directory), `ListFiles` and `CreateDirectory`.
  Paths cannot leave the directory, even through a symbolic link; the `.apb` and `.apd`
  files and the icon of the application cannot be written or deleted. At most 64 files
  are open at once; they stay open while the application is paused and are closed when
  it ends. Failures throw `FileError`.
- Methods `serialize` and `deserialize`; broken text throws `SerializationError`.
- String methods `repeat`, `pad_left`, `pad_right`, `char_at`, `chars`, `count`,
  `last_index_of`, `trim_start`, `trim_end`, `is_digit`, `is_alpha` and
  `is_whitespace` (also on characters); list methods `join`, `slice`, `first`, `last`,
  `min`, `max`, `sum`, `count`, `last_index_of`, `extend` and `fill`; dictionary
  methods `get` and `merge`. Texts they build are limited to 16 MiB (`ArgumentError`).
- `HexColor(argb)`: a colour from its `0xAARRGGBB` value (`ArgumentError` above
  `0xFFFFFFFF`).
- Typed text: `GetCharPressed()` gives the characters typed, in order (up to 64 per
  frame, control characters left out), with the keyboard layout and dead keys.
- Gamepads (with `gilrs`): `IsGamepadConnected(pad)`, `IsGamepadButtonPressed`,
  `IsGamepadButtonJustPressed`, `IsGamepadButtonJustReleased`, `IsGamepadButtonReleased`
  (`APICA::GamepadButton`) and `GetGamepadAxis` (`APICA::GamepadAxis`, -1 to 1 for the
  sticks with up negative, 0 to 1 for the triggers). Gamepads are numbered 0 to 3 in the
  order they connect.
- Window: `SetFullscreen(on)` (borderless), `IsFullscreen()`, which follows the user
  leaving it, and `SetCursorVisible(visible)`; clipboard (with `arboard`):
  `GetClipboardText()` and `SetClipboardText(text)`. These four need the `APP` right;
  each application keeps its own fullscreen and cursor state.
- Audio: `StopSound(sound)`, `SetSoundPitch(sound, pitch)` (speed of its next plays,
  above 0 and at most 16), `IsSoundPlaying(sound)`, `IsMusicPlaying()`,
  `GetMusicPosition()` and `SeekMusic(seconds)`.
- Colours: `GetColorRed` / `Green` / `Blue` / `Alpha`, `LightenColor(color, amount)` and
  `DarkenColor(color, amount)` (towards white or black, `amount` from 0 to 1, alpha
  kept) and `InvertColor`.
- Shapes: `DrawPixelAt(x, y, color)`; `DrawPolygonAt(points, color)`, any simple
  polygon (concave included, at most 256 corners, `ArgumentError` when it crosses
  itself), and `DrawPolygonOutlineAt(points, thickness, color)`; `DrawArcAt(x, y,
  radius, start_angle, end_angle, thickness, color)` and `DrawSectorAt(x, y, radius,
  start_angle, end_angle, color)`, angles in radians clockwise from the right.
- Canvases: `CreateCanvas(width, height)` (at most 16 per application, 4096 pixels a
  side), `BeginCanvas(canvas)` / `EndCanvas()` to draw into one, `ClearCanvas(canvas,
  color)`, `DrawCanvasAt(canvas, x, y)` and `DrawCanvasExAt(canvas, x, y, width, height,
  rotation, flip_x, flip_y, tint)`, `UnloadCanvas(canvas)`. A canvas starts transparent
  and keeps its content from one frame to the next; it is not shaken by `ShakeCamera`.
- Maths and text: `SmoothStep(edge0, edge1, x)`, `Fract(x)`, `Hypot(x, y)`,
  `Remap(value, from_min, from_max, to_min, to_max)` (`ArgumentError` for an empty
  range), `FormatFloat(x, decimals)` (at most 20 decimals) and `GetActualTimestamp()`
  (seconds since 1970); string methods `to_int`, `to_uint` and `to_float`.

### Changed

- `SetWindowClearColor(color)` takes one `0xAARRGGBB` colour (its alpha ignored) instead
  of three channels.
- An application must be `apps/<NAME>/<NAME>.apb`, in its own directory named like its
  bytecode: an `.apb` put directly in `apps/` is no longer an application.
- `Apica --test` runs a script in the directory of its `.apb`, like an installed
  application.
- Building with the `gui` feature on Linux needs udev (`libudev-dev`) for the gamepads.

## [0.9.0]

Requires `apica-common` 0.9.0 (bytecode version 3).

### Added

- Mouse: `GetMouseX`, `GetMouseY` (logical coordinates), `GetMouseWheel` (lines during
  the last frame), `IsMouseButtonPressed`, `IsMouseButtonJustPressed`,
  `IsMouseButtonReleased` and `IsMouseButtonJustReleased`, from the winit cursor,
  button and wheel events.
- Random: `RandomInt`, `RandomUint` (bounds included), `RandomFloat`,
  `RandomFloatRange`, `RandomBool`, `Chance` and `SetRandomSeed`, on a xoshiro256**
  generator seeded from the clock.
- Maths: `Abs`, `Sign`, `Min`, `Max`, `Clamp` (result typed after the arguments),
  `Sqrt`, `Pow`, `Floor`, `Ceil`, `Round`, `Lerp`, `Sin`, `Cos`, `Tan`, `Atan2`,
  `ToRadians`, `ToDegrees`, `Distance` and `Angle`.
- Conversions: `ParseInt`, `ParseUint` and `ParseFloat` (`null` when the text is not a
  number); a value is turned into text with `as string`.
- Window and time: `GetWindowWidth`, `GetWindowHeight` (updated when the user resizes
  the window), `GetRendererWidth`, `GetRendererHeight`, `GetFPS`, `GetElapsedTime`
  (per application, pauses excluded); `MeasureTextWidth` and `MeasureTextHeight`, from
  the layout the renderer uses.
- Collisions: `CheckRectsCollision`, `CheckCirclesCollision`,
  `CheckCircleRectCollision`, `IsPointInRect` and `IsPointInCircle`.
- Methods: the `BuiltinMethodCallWithArguments` opcode; strings `contains`,
  `starts_with`, `ends_with`, `index_of`, `to_upper`, `to_lower`, `trim`, `replace`,
  `substring`, `split`; lists `contains`, `index_of`, `random_choice`, `reverse`,
  `sort`, `shuffle` (with the system generator); dictionaries `keys`, `values` (sorted
  by key) and `has_key`.
- Sprites: `DrawSprite2DExAt(spritesheet, frame, x, y, width, height, rotation, flip_x,
  flip_y, tint)`, turned around its centre (radians), mirrored and tinted. Custom
  shaders get the rotation from the prelude's `sprite_vertex` and the tint from
  `tinted`.
- Shapes: `DrawTriangleAt(x1, y1, x2, y2, x3, y3, color)` and `DrawTriangleOutlineAt`,
  anti-aliased like the others; every shape can be translucent.
- Camera: `SetCamera(x, y, zoom)` centres the screen on a world point, `ResetCamera`
  returns to screen coordinates (for an interface drawn over the world), and
  `GetMouseWorldX` / `GetMouseWorldY` give the mouse through the camera. It applies
  to sprites, text and shapes in call order, and is saved with the application when it
  is paused.
- Colours: `RGBColor(red, green, blue)` (opaque) and `RGBAColor(red, green, blue,
  alpha)`, channels of 0 to 255; `HSVColor(hue, saturation, value)`,
  `LerpColor(from, to, t)` and `ColorWithAlpha(color, alpha)`.
- Audio, with `rodio` (`gui` feature): `LoadSound` (WAV, Ogg Vorbis, MP3, FLAC),
  `UnloadSound`, `PlaySound(sound, volume)`, a music channel (`PlayMusic(sound,
  looping, volume)`, `StopMusic`, `PauseMusic`, `ResumeMusic`, `SetMusicVolume`) and
  `SetMasterVolume` / `GetMasterVolume`. A paused application's sounds stop and its
  music waits until it resumes; its sounds are unloaded when it closes. Without an
  audio device, the builtins work silently. On Linux, building needs the ALSA
  development files; the release workflow installs them and builds Linux ARM64 on an
  ARM runner instead of cross compiling.
- Animation and maths: `EaseIn`, `EaseOut`, `EaseInOut` (cubic), `Wrap` (typed like
  `Clamp`), `MoveTowards`, `Asin`, `Acos`, `Log`, `Exp` and `Noise2D(x, y, seed)`
  (Perlin noise between -1 and 1).
- `ShakeCamera(intensity, duration)`: random moves of the whole screen, fading out.
- `DisplayTextColoredAt(font, text, x, y, size, color)`: text in a colour.
- `DrawRoundedRectangleAt` and `DrawRoundedRectangleOutlineAt`, with a corner radius.

### Changed

- Runs bytecode versions 1 to 3, and refuses newer programs.
- **Breaking:** every colour is `0xAARRGGBB`, alpha first: a colour without alpha
  (`0xFF8800`) is now fully transparent and must become `0xFFFF8800`. Values above
  `0xFFFFFFFF` throw `ArgumentError`. `SetSystemFavoriteColor` takes an ARGB colour
  and keeps only its RGB part; `GetSystemFavoriteColor` returns it opaque
  (`0xFF3A7BD5` by default), so `settings.cfg` files stay valid. `PONG` and
  `APICA_MENU` were migrated.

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

[Unreleased]: https://github.com/LucaStarz/apica-system/compare/v0.13.0...HEAD
[0.13.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.13.0
[0.12.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.12.0
[0.11.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.11.0
[0.10.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.10.0
[0.9.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.9.0
[0.8.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.8.0
[0.7.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.7.0
[0.6.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.6.0
[0.5.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.5.0
[0.4.0]: https://github.com/LucaStarz/apica-system/releases/tag/v0.4.0
