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

cargo build --release --no-default-features   # without the window and sound (headless only)
# on Linux, the window needs ALSA and udev: libasound2-dev and libudev-dev (Debian, Ubuntu)
```

On Linux, the sound needs the ALSA development files (`libasound2-dev` on Debian and
Ubuntu, `alsa-lib` on Arch, `alsa-lib-devel` on Fedora).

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
    my_game.apb           # the directory and the bytecode have the same name
logs/
  2026-11-28/
    APICA_MENU.log        # written when the app's `logger` spec is true
settings.cfg              # system settings, written when the menu changes one
```

`apps/` and `logs/` are created if they are missing. At boot, the runtime starts
`APICA_MENU`. An application `NAME` is `apps/NAME/NAME.apb`: its own directory, named
like its bytecode, which holds its assets and files. An `.apb` put directly in `apps/`,
or in a directory of another name, is not an application.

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
| Window       | `SetWindowTitle`, `SetWindowSize`, `SetWindowResizable`, `SetWindowClearColor`, `GetWindowWidth` / `Height`, `GetRendererWidth` / `Height`, `SetFullscreen`, `IsFullscreen`, `SetCursorVisible` |
| Keyboard     | `IsKeyPressed`, `IsKeyJustPressed`, `IsKeyReleased`, `IsKeyJustReleased`, `GetCharPressed` |
| Gamepads     | `IsGamepadConnected`, `IsGamepadButtonPressed`, `IsGamepadButtonJustPressed`, `IsGamepadButtonReleased`, `IsGamepadButtonJustReleased`, `GetGamepadAxis` |
| Clipboard    | `GetClipboardText`, `SetClipboardText`                                           |
| Mouse        | `GetMouseX`, `GetMouseY`, `GetMouseWheel`, `IsMouseButtonPressed`, `IsMouseButtonJustPressed`, `IsMouseButtonReleased`, `IsMouseButtonJustReleased` |
| Random       | `RandomInt`, `RandomUint`, `RandomFloat`, `RandomFloatRange`, `RandomBool`, `Chance`, `SetRandomSeed` |
| Maths        | `Abs`, `Sign`, `Min`, `Max`, `Clamp`, `Wrap`, `Sqrt`, `Pow`, `Floor`, `Ceil`, `Round`, `Lerp`, `MoveTowards`, `Sin`, `Cos`, `Tan`, `Asin`, `Acos`, `Atan2`, `Log`, `Exp`, `ToRadians`, `ToDegrees`, `Distance`, `Angle`, `Noise2D`, `SmoothStep`, `Fract`, `Hypot`, `Remap` |
| Animation    | `EaseIn`, `EaseOut`, `EaseInOut`                                                 |
| Conversions  | `ParseInt`, `ParseUint`, `ParseFloat`, `FormatFloat` (and `value as string` in the language) |
| Sprites      | `LoadSpritesheet2D`, `UnloadSpritesheet2D`, `DrawSprite2DAt`, `DrawSprite2DScaledAt`, `DrawSprite2DExAt`, `GetSpritesheet2DColumns` / `Rows` / `Frames` |
| Shapes       | `DrawRectangleAt`, `DrawRoundedRectangleAt`, `DrawCircleAt`, `DrawEllipseAt`, `DrawTriangleAt`, `DrawPolygonAt` and their `…OutlineAt` variants, `DrawLineAt`, `DrawPixelAt`, `DrawArcAt`, `DrawSectorAt` |
| Canvases     | `CreateCanvas`, `UnloadCanvas`, `BeginCanvas`, `EndCanvas`, `ClearCanvas`, `DrawCanvasAt`, `DrawCanvasExAt` |
| Colours      | `HexColor`, `RGBColor`, `RGBAColor`, `HSVColor`, `LerpColor`, `ColorWithAlpha`, `GetColorRed` / `Green` / `Blue` / `Alpha`, `LightenColor`, `DarkenColor`, `InvertColor` |
| Camera       | `SetCamera`, `ResetCamera`, `ShakeCamera`, `GetMouseWorldX`, `GetMouseWorldY`    |
| Audio        | `LoadSound`, `UnloadSound`, `PlaySound`, `StopSound`, `SetSoundPitch`, `IsSoundPlaying`, `PlayMusic`, `StopMusic`, `PauseMusic`, `ResumeMusic`, `IsMusicPlaying`, `GetMusicPosition`, `SeekMusic`, `SetMusicVolume`, `SetMasterVolume`, `GetMasterVolume` |
| Text         | `LoadFont`, `UnloadFont`, `DisplayTextAt`, `DisplayTextColoredAt`, `MeasureTextWidth`, `MeasureTextHeight` |
| Collisions   | `CheckRectsCollision`, `CheckCirclesCollision`, `CheckCircleRectCollision`, `IsPointInRect`, `IsPointInCircle` |
| Shaders      | `LoadShader`, `UnloadShader`, `UseShader`                                        |
| System       | `Get` / `SetSystemLanguage`, `Get` / `SetSystemBirthday`, `Get` / `SetSystemHourFormat`, `Get` / `SetSystemFavoriteColor` |
| Time         | `GetDeltaTime`, `GetElapsedTime`, `GetFPS`, `GetActualTimestamp`, `GetActualMilliTimestamp`, `GetFormattedDateTime`, `GetActualFormattedDateTime` |

### Mouse, random and maths

The mouse position is in logical (renderer) coordinates, like the draw calls: it is
negative or beyond the logical size in the bands around the viewport. Buttons are the
builtin enumeration `APICA::MouseButton` (`Left`, `Right`, `Middle`, `Back`,
`Forward`); `GetMouseWheel()` is the wheel movement during the last frame, in lines
(positive away from the user).

`RandomInt(min, max)` and `RandomUint(min, max)` include both bounds;
`RandomFloat()` is in `[0, 1)` and `RandomFloatRange(min, max)` in `[min, max)`;
`Chance(p)` is `true` with probability `p`. A range with `min > max` is an
`ArgumentError`. The generator (xoshiro256**) is seeded from the clock at startup;
`SetRandomSeed(seed)` makes the next values reproducible.

`Abs`, `Sign`, `Min`, `Max` and `Clamp` return a `float` if an argument is a float,
else an `int` if one is an int, else a `uint`; the other maths builtins work on
floats, angles in radians. `Sqrt` of a negative number is a `NegativeOperandError`;
`Asin` and `Acos` outside -1 to 1 and `Log` (natural logarithm) of a number that is not
above 0 throw `ArgumentError`.

`Wrap(value, min, max)` brings `value` into `[min, max)`, typed like `Clamp`
(`Wrap(-1, 0, 4)` is `3`; `min` must be below `max`). `MoveTowards(current, target,
max_step)` moves by at most `max_step` without passing the target. `EaseIn(t)`,
`EaseOut(t)` and `EaseInOut(t)` are cubic easings of `t`, clamped to 0..1, to pass to
`Lerp`. `Noise2D(x, y, seed)` is a smooth gradient (Perlin) noise between -1 and 1,
always the same for the same arguments (0 at whole coordinates: sample between them).
`ParseInt` / `ParseUint` read decimal or `0x` / `0o` / `0b` prefixed text and
`ParseFloat` a finite decimal number, `null` when the text is not one (the string
methods `to_int`, `to_uint` and `to_float` do the same). To turn a value into text,
cast it: `score as string` gives the text `LogInfo` would print; `FormatFloat(x,
decimals)` rounds it to at most 20 decimals.

`SmoothStep(edge0, edge1, x)` is the smooth (Hermite) step from 0 to 1 between the
edges, `Fract(x)` the part above `Floor(x)`, `Hypot(x, y)` the length of `(x, y)` and
`Remap(value, from_min, from_max, to_min, to_max)` maps a range onto another, without
clamping (`from_min` must differ from `from_max`).

### Typed text, gamepads and window

`GetCharPressed()` returns the characters typed since the last frame one at a time,
in order, with the keyboard layout, dead keys and accents applied (`null` when there
are none left): use it for text fields, and `IsKeyPressed` for game controls. Control
characters (Enter, Backspace…) are not given: read them as keys.

Up to four gamepads are numbered 0 to 3 in the order they connect; a number keeps its
gamepad until it disconnects. Buttons are `APICA::GamepadButton` members, laid out like
a common controller (`South` is the lower face button); `GetGamepadAxis(pad, axis)`
gives the sticks from -1 to 1 (up and left negative, like the screen) and the triggers
from 0 to 1, and 0 for a gamepad that is not connected (a pad number above 3 never
is). A button or axis that is not a member of its enumeration throws `ArgumentError`.

`SetFullscreen(true)` shows the application borderless on the whole screen;
`IsFullscreen()` follows the user leaving it. `SetCursorVisible(false)` hides the mouse
cursor over the window. `GetClipboardText()` and `SetClipboardText(text)` share text
with the other programs of the desktop (`null` when the clipboard holds no text; a
refused write is logged as a warning). These four need the `APP` right; each
application keeps its own fullscreen and cursor state.

### Collisions, window and time

Rectangles are given by their top-left corner and size, circles by their centre and
radius, like the shapes. Shapes that only touch do not collide; `IsPointInRect`
includes the left and top edges, `IsPointInCircle` the circle. A negative size or
radius is an `ArgumentError`.

`GetWindowWidth` / `Height` follow the window when the user resizes it;
`GetRendererWidth` / `Height` are the logical drawing area. `GetElapsedTime()` counts
the seconds the application has run, its pauses excluded; `GetFPS()` is measured over
the last second. `MeasureTextWidth(font, text, size)` is the width of the longest
line of `text` drawn at `size`, `MeasureTextHeight` the height of all its lines.

### System settings

| Setting        | Value                                   | Default    |
| -------------- | --------------------------------------- | ---------- |
| Language       | two lowercase letters (`"en"`)          | `"fr"`     |
| Birthday       | `"MM-DD"` (`"02-29"` allowed)           | `null`     |
| Hour format    | `APICA::HourFormat.H12` or `.H24`       | `H24`      |
| Favorite color | `builtin<color>`, always returned opaque | `0xFF3A7BD5` |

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
| `DrawRoundedRectangleAt(x, y, width, height, radius, color)` | a rectangle with corners rounded by `radius` (at most half its smaller side: a pill) |
| `DrawRoundedRectangleOutlineAt(x, y, width, height, radius, thickness, color)` | the outline of that rectangle, drawn inside it |
| `DrawCircleAt(x, y, radius, color)`                        | a disc centred on `(x, y)`                 |
| `DrawCircleOutlineAt(x, y, radius, thickness, color)`      | the outline of that circle, drawn inside it |
| `DrawEllipseAt(x, y, radius_x, radius_y, color)`           | an ellipse centred on `(x, y)`             |
| `DrawEllipseOutlineAt(x, y, radius_x, radius_y, thickness, color)` | the outline of that ellipse, drawn inside it |
| `DrawLineAt(x1, y1, x2, y2, thickness, color)`             | a segment from `(x1, y1)` to `(x2, y2)`    |
| `DrawTriangleAt(x1, y1, x2, y2, x3, y3, color)`            | a triangle of those three corners          |
| `DrawTriangleOutlineAt(x1, y1, x2, y2, x3, y3, thickness, color)` | the outline of that triangle, drawn inside it |
| `DrawPolygonAt(points, color)`                             | a polygon, `points` being `[x1, y1, x2, y2, …]` |
| `DrawPolygonOutlineAt(points, thickness, color)`           | the outline of that polygon, centred on its sides, with round joints |
| `DrawArcAt(x, y, radius, start_angle, end_angle, thickness, color)` | a part of the circle centred on `(x, y)`, from `start_angle` to `end_angle` |
| `DrawSectorAt(x, y, radius, start_angle, end_angle, color)` | a pie slice of the disc centred on `(x, y)` |
| `DrawPixelAt(x, y, color)`                                 | a square of one logical pixel at `(x, y)`  |

Positions and lengths are logical pixels (`float`, integers accepted). A negative
length throws `ArgumentError`; a shape of size zero (or a flat triangle) draws nothing.
Edges are anti-aliased. Angles are in radians, clockwise on the screen from the right
(`0` points right, `APICA::PI / 2` down). A polygon may be concave, its corners in
either order, but at most 256 of them and without crossing itself (`ArgumentError`).
Shapes are drawn in call order with sprites and text, always with the built-in shape
shader (`UseShader` does not apply to them).

### Colours

Every colour (shapes, sprite tints, text, clear colour, favorite color) is a
`builtin<color>`: a `uint` `0xAARRGGBB` at runtime, alpha first, `0xFF` being opaque
and `0x00` invisible. `APICA::HexColor(0xFFFF8800)` makes one from its value
(`0xFF8800` would be a fully transparent orange), `APICA::RGBColor(red, green, blue)`
an opaque one and `APICA::RGBAColor(red, green, blue, alpha)` a translucent one, from
channels of 0 to 255. A channel above 255 or a value above `0xFFFFFFFF` throws
`ArgumentError` (with literal arguments, the colour is computed by the compiler, which
reports it). A plain number is not a colour: use `HexColor` or `as builtin<color>`.
`SetWindowClearColor(color)` ignores the alpha: the background is always opaque.

`HSVColor(hue, saturation, value)` gives the opaque colour of a hue in degrees (any
value: `-120` is `240`) and a saturation and value from 0 to 1, for rainbows and colour
cycles. `LerpColor(from, to, t)` mixes two colours, alpha included (`t` clamped to
0..1), and `ColorWithAlpha(color, alpha)` changes only the alpha of a colour.
`GetColorRed(color)`, `GetColorGreen`, `GetColorBlue` and `GetColorAlpha` read one
channel (0 to 255); `LightenColor(color, amount)` and `DarkenColor(color, amount)` move
it towards white or black (`amount` from 0 to 1) and `InvertColor` gives its opposite,
all three keeping the alpha.

```apica
const ORANGE: builtin<color>! = APICA::RGBColor(255, 136, 0) // 0xFFFF8800
const SHADOW = APICA::HexColor(0x60000000)                     // translucent black
const FADED = APICA::ColorWithAlpha(ORANGE, 128)          // 0x80FF8800
const RAINBOW = APICA::HSVColor(APICA::GetElapsedTime() * 90, 1, 1)
```

### Sprites

`DrawSprite2DExAt(spritesheet, frame, x, y, width, height, rotation, flip_x, flip_y,
tint)` draws a frame in the box at `(x, y)`, turned by `rotation` radians clockwise
around the centre of the box, mirrored horizontally and/or vertically, and multiplied
by `tint` (`0xFFFFFFFF` leaves it unchanged; a lower alpha makes it translucent).

### Canvases

A canvas is an image the application draws into and then draws like a sprite: for a
minimap, a trail that builds up from frame to frame, or a scene drawn once.
`CreateCanvas(width, height)` makes a transparent one of that many pixels (1 to 4096 a
side, at most 16 per application) and returns a `builtin<canvas>`. Between
`BeginCanvas(canvas)` and `EndCanvas()`, sprites, text and shapes are drawn into it, in
its own pixels (the camera still applies, the shake does not). It keeps what is drawn
until `ClearCanvas(canvas, color)` fills it again.

`DrawCanvasAt(canvas, x, y)` draws it at its size, `DrawCanvasExAt(canvas, x, y, width,
height, rotation, flip_x, flip_y, tint)` like `DrawSprite2DExAt`. A canvas cannot be
drawn into itself; `UnloadCanvas(canvas)` frees it, and the canvases of an application
are freed when it closes. An unknown canvas, a wrong size or a seventeenth canvas throws
`ArgumentError`.

```apica
const trail = APICA::CreateCanvas(320, 180)
// in update:
APICA::BeginCanvas(trail)
APICA::DrawCircleAt(player.x, player.y, 2, APICA::ColorWithAlpha(APICA::CYAN, 60))
APICA::EndCanvas()
APICA::DrawCanvasAt(trail, 0, 0)
```

### Camera

`SetCamera(x, y, zoom)` shows the world point `(x, y)` at the centre of the screen,
magnified `zoom` times (`zoom > 0`); the following sprites, text and shapes are drawn
through it, until `ResetCamera()` draws at screen coordinates again. Draw the world
first, then reset the camera to draw the interface:

```apica
APICA::SetCamera(player.x, player.y, 2.0)
draw_level()
APICA::ResetCamera()
APICA::DisplayTextAt(font, $"Score: {score}", 8.0, 8.0, 8.0)
```

`GetMouseWorldX()` and `GetMouseWorldY()` are the mouse position in the world, through
the current camera. The camera is kept from one frame to the next, and each
application has its own.

`ShakeCamera(intensity, duration)` shakes the whole screen (interface included) by up
to `intensity` logical pixels, fading out over `duration` seconds; a new call replaces
the current shake and `ShakeCamera(0, 0)` stops it. The mouse position is not shaken.

### Audio

`LoadSound(path)` loads a WAV, Ogg Vorbis, MP3 or FLAC file from the application
directory and returns its id; a missing, unsafe or unreadable file throws
`ArgumentError`; the id is a `builtin<sound>`. `PlaySound(sound, volume)` plays it once, over the other sounds.
`PlayMusic(sound, looping, volume)` plays it as the music, a single channel replacing
the previous music, controlled by `StopMusic`, `PauseMusic`, `ResumeMusic` and
`SetMusicVolume`. `SetMasterVolume(volume)` scales every sound and the music of the
application (`GetMasterVolume` reads it). `StopSound(sound)` stops every play of a
sound and `IsSoundPlaying(sound)` tells whether one is still heard;
`SetSoundPitch(sound, pitch)` sets the speed of its next plays (`1` normal, `2` an
octave higher, above 0 and at most 16). `IsMusicPlaying()` is `false` when the music is
paused, stopped or over; `GetMusicPosition()` is its position in seconds and
`SeekMusic(seconds)` moves it there. Volumes go from 0 (silent) to 1; another
value, or a sound the application has not loaded, throws `ArgumentError`.

```apica
const jump = APICA::LoadSound("assets/jump.wav")
APICA::PlayMusic(APICA::LoadSound("assets/theme.ogg"), true, 0.6)
if (APICA::IsKeyJustPressed(APICA::Key.Space)) APICA::PlaySound(jump, 1)
```

A sound file is read once and decoded each time it plays (music streams from memory).
While an application is paused by another one, its sounds stop and its music waits; it
resumes with its music and volume. Its sounds are unloaded when it closes. Without an
audio device, the sound builtins work and nothing is heard.

### Files

Each application has its files in its own directory, the one holding its `.apb`
(`apps/<NAME>/`). `OpenFile(path, mode)` opens one with a member of `APICA::FileMode`
(`Read`, `Overwrite`, `Append`, `CreateNew` or `ReadWrite`; writing modes create the
missing directories) and returns a `builtin<file>`; `ReadFile`, `ReadLine`, `WriteFile`,
`WriteLine` and `CloseFile` use it. `FileExists`, `DeleteFile` (a file or an empty
directory), `ListFiles` and `CreateDirectory` take a path.

Paths are relative, separated by `/`, without `..` or `:`; a symbolic link cannot lead
out of the directory. The `.apb` and `.apd` files and the icon of the application can
be read but never written or deleted. An application keeps at most 64 files open; they
stay open while it is paused by another one and are closed when it ends. Every failure
throws `FileError`.

`value.serialize()` and `text.deserialize()` turn values into text and back, with
their exact types (`list<int!>[1, -2]`, `struct<Save>{name: "Ada", best: 12u}`):
together with the files, they save the state of an application.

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
`quad_corner` / `logical_to_clip` helpers. `sprite_vertex(vertex_idx, instance)` is the
built-in vertex stage (with the rotation of `DrawSprite2DExAt`) and `tinted(color, in)`
applies the tint and transparency of the sprite: a custom `fs_main` that does not call
it ignores them. The camera is applied before the shader, which sees screen
coordinates. A shader that does not compile is reported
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

Text uses a built-in 8×8 ASCII font (`APICA::DEFAULT_FONT`), or a font image laid out as a 16×6 grid of the
ASCII characters `0x20` to `0x7F`. Asset paths must be relative and cannot contain
`..` or `:`. `DisplayTextColoredAt(font, text, x, y, size, color)` multiplies the
colour of the glyphs by `color` (white glyphs take exactly that colour, a lower alpha
makes them translucent); `DisplayTextAt` keeps the colours of the font.

## Architecture

| Module           | Role                                                                    |
| ---------------- | ----------------------------------------------------------------------- |
| `src/runtime.rs` | Application stack, boot, app lookup, transitions, crash logging         |
| `src/vm/`        | Bytecode reader, function discovery, specs, rights, interpreter, builtins |
| `src/host/`      | `Host` trait and its headless implementation: logs, input, resources, render commands |
| `src/graphics/`  | `winit` window, `wgpu` renderer, `rodio` audio player, `gilrs` gamepads and `arboard` clipboard (`gui` feature) |
| `src/test_runner.rs` | `Apica --test`                                                      |

The VM never touches the window: builtins call the `Host`, which records render and
audio commands that the renderer draws and the audio player plays at the end of each
frame. Without the `gui` feature,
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
