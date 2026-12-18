# apica-system

`Apica`, the official runtime for the Apica language. It runs Apica bytecode (`.apb`)
produced by [`apica-compiler`](https://github.com/LucaStarz/apica-compiler) in a
window, with 2D sprites, text, keyboard input and logging.

The bytecode format and value semantics come from
[`apica-common`](https://github.com/LucaStarz/apica-common), which the runtime shares
with the compiler.

## Installation

Download the zip for your platform from the
[latest release](https://github.com/LucaStarz/apica-system/releases/latest)
(Linux, Windows and macOS, x64 and ARM64) and extract it in a directory of its own: it
holds the `Apica` binary and, in `apps/`, the menu and the official applications.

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
(`logs/<date>/<NAME>.log`) instead of stopping the runtime, with the calls being run, the
innermost first:

```text
Unhandled exception `ZeroDivisionError`: Division or modulo by zero
    at Enemy.hit (src/enemy.apc:42)
    at entry update (src/main.apc:18)
```

The lines come from the bytecode: an application built with `apic build --no-debug`, or by a
version of `apic` older than 0.12.0, only has the first one.

### Rights

| Right  | Who has it      | Unlocks                                                    |
| ------ | --------------- | ---------------------------------------------------------- |
| `MENU` | `APICA_MENU`    | `LoadNewApicaDistribuable`, `UninstallApp`, `GetInstalledApps`, `GetAppVersion`, `LoadAppIcon`, `SetSystem…` (language, birthday, hour format, favorite color) |
| `APP`  | every other app | `LoadApp`, `QuitApp`, every function that changes the window, the cursor or the clipboard, `MessageBox`, `ShowNotification` |
| `MOD`  | —               | everything else (logging, input, sprites, fonts, time…)    |

Calling a builtin without the required right throws `PermissionDeniedError`.

### Builtins

| Area         | `APICA::` functions                                                              |
| ------------ | -------------------------------------------------------------------------------- |
| Logging      | `LogInfo`, `LogSuccess`, `LogWarning`, `LogError` and their `Logn…` variants     |
| Applications | `QuitApp`, `LoadApp`, `LoadNewApicaDistribuable`, `UninstallApp`, `GetInstalledApps`, `GetAppVersion`, `LoadAppIcon`, `GetAppName`, `GetOwnVersion` |
| Window       | `SetWindowTitle`, `SetWindowSize`, `SetWindowResizable`, `SetWindowClearColor`, `GetWindowWidth` / `Height`, `GetRendererWidth` / `Height`, `SetFullscreen`, `IsFullscreen`, `SetCursorVisible`, `IsWindowFocused`, `GetMonitorCount`, `GetMonitorWidth`, `GetMonitorHeight`, `GetMonitorRefreshRate`, `SetWindowPosition`, `GetWindowX`, `GetWindowY`, `CenterWindow`, `SetTargetFPS`, `SetVSync`, `SetWindowIcon`, `MinimizeWindow`, `MaximizeWindow`, `RestoreWindow`, `IsWindowMinimized`, `IsWindowMaximized`, `RequestWindowAttention`, `SetRendererSize`, `SetScalingMode`, `SetKeepScreenOn`, `GetDPIScale` |
| Keyboard     | `IsKeyPressed`, `IsKeyJustPressed`, `IsKeyReleased`, `IsKeyJustReleased`, `GetLastKeyPressed`, `GetKeyName`, `GetCharPressed`, `IsKeyRepeated`, `GetTypedText`, `GetPressedKeys`, `GetKeyHoldTime`, `IsAnyKeyPressed` |
| Gamepads     | `IsGamepadConnected`, `IsGamepadButtonPressed`, `IsGamepadButtonJustPressed`, `IsGamepadButtonReleased`, `IsGamepadButtonJustReleased`, `GetGamepadAxis`, `VibrateGamepad`, `GetGamepadName`, `GetGamepadCount`, `SetGamepadDeadzone`, `GetLastGamepadButton`, `GetLastInputDevice` |
| Clipboard    | `GetClipboardText`, `SetClipboardText`                                           |
| Mouse        | `GetMouseX`, `GetMouseY`, `GetMouseDeltaX`, `GetMouseDeltaY`, `GetMouseWheel`, `IsMouseButtonPressed`, `IsMouseButtonJustPressed`, `IsMouseButtonReleased`, `IsMouseButtonJustReleased`, `SetMousePosition`, `SetMouseLocked`, `SetCursor`, `SetCursorImage`, `IsMouseInWindow`, `IsDoubleClicked`, `IsMouseDragging`, `GetDragStartX`, `GetDragStartY`, `GetMouseWheelX` |
| Random       | `RandomInt`, `RandomUint`, `RandomFloat`, `RandomFloatRange`, `RandomBool`, `Chance`, `SetRandomSeed` |
| Maths        | `Abs`, `Sign`, `Min`, `Max`, `Clamp`, `Wrap`, `Sqrt`, `Pow`, `Floor`, `Ceil`, `Round`, `Lerp`, `MoveTowards`, `Sin`, `Cos`, `Tan`, `Asin`, `Acos`, `Atan2`, `Log`, `Exp`, `ToRadians`, `ToDegrees`, `Distance`, `Angle`, `Noise2D`, `SmoothStep`, `Fract`, `Hypot`, `Remap` |
| Animation    | `EaseIn`, `EaseOut`, `EaseInOut`, `GetAnimationFrame`, `Tween`                   |
| Timers       | `After`, `Every`, `CancelTimer`, `IsTimerActive`, `PauseTimer`, `ResumeTimer`, `GetTimerRemaining`, `SetTimeScale` |
| Particles    | `ParticleConfig`, `EmitParticles`, `DrawParticles`, `ClearParticles`, `GetParticleCount`, `CreateEmitter`, `MoveEmitter`, `StopEmitter` |
| Paths        | `FindPath`                                                                       |
| Actions      | `BindAction`, `IsActionPressed`, `IsActionJustPressed`, `IsActionReleased`, `IsActionJustReleased` |
| Conversions  | `ParseInt`, `ParseUint`, `ParseFloat`, `FormatFloat` (and `value as string` in the language), `FormatNumber`, `FromCodePoint`, `ParseColor`, `ColorToHex` |
| Sprites      | `LoadSpritesheet2D`, `UnloadSpritesheet2D`, `DrawSprite2DAt`, `DrawSprite2DScaledAt`, `DrawSprite2DExAt`, `DrawSprite2DRegionAt`, `DrawTilemapAt`, `GetSpritesheet2DColumns` / `Rows` / `Frames`, `DrawNineSliceAt`, `DrawTexturedPolygonAt`, `DrawSpriteBatch`, `DrawTiledBackground`, `SetTextureFilter`, `CreateImage`, `SetImagePixel`, `UpdateImage`, `GetPixelColor` |
| Shapes       | `DrawRectangleAt`, `DrawRoundedRectangleAt`, `DrawCircleAt`, `DrawEllipseAt`, `DrawTriangleAt`, `DrawPolygonAt` and their `…OutlineAt` variants, `DrawLineAt`, `DrawPixelAt`, `DrawArcAt`, `DrawSectorAt`, `DrawGradientRectangleAt`, `DrawPolylineAt`, `DrawDashedLineAt`, `DrawBezierAt`, `DrawSplineAt`, `DrawRingAt`, `DrawArrowAt`, `DrawGrid`, `DrawGradientCircleAt` |
| Drawing      | `BeginClip`, `EndClip`, `SetBlendMode`, `SaveScreenshot`, `SetGlobalTint`, `FlashScreen`, `FadeScreen`, `SetAmbientLight`, `DrawLight` |
| Canvases     | `CreateCanvas`, `UnloadCanvas`, `BeginCanvas`, `EndCanvas`, `ClearCanvas`, `DrawCanvasAt`, `DrawCanvasExAt`, `GetCanvasPixelColor`, `SaveCanvas` |
| Colours      | `HexColor`, `RGBColor`, `RGBAColor`, `HSVColor`, `LerpColor`, `ColorWithAlpha`, `GetColorRed` / `Green` / `Blue` / `Alpha`, `LightenColor`, `DarkenColor`, `InvertColor` |
| Camera       | `SetCamera`, `ResetCamera`, `SetCameraRotation`, `SetCameraBounds`, `ShakeCamera`, `WorldToScreenX`, `WorldToScreenY`, `GetMouseWorldX`, `GetMouseWorldY` |
| Audio        | `LoadSound`, `UnloadSound`, `PlaySound`, `StopSound`, `SetSoundPitch`, `SetSoundPan`, `IsSoundPlaying`, `PlayMusic`, `StopMusic`, `PauseMusic`, `ResumeMusic`, `IsMusicPlaying`, `GetMusicPosition`, `GetMusicLength`, `SeekMusic`, `SetMusicVolume`, `FadeMusic`, `SetMasterVolume`, `GetMasterVolume`, `GetMusicVolume`, `GetSoundVolume`, `SetSoundVolume`, `SetSoundGroup`, `SetGroupVolume`, `GetGroupVolume`, `CrossfadeMusic`, `PlaySoundAt`, `PlaySoundRandomPitch`, `SetMusicLoop`, `PlayTone`, `SetAudioEffect`, `GetMusicSpectrum` |
| Text         | `LoadFont`, `UnloadFont`, `DisplayTextAt`, `DisplayTextColoredAt`, `DisplayTextAlignedAt`, `DisplayTextWrappedAt`, `MeasureTextWidth`, `MeasureTextHeight`, `MeasureWrappedTextHeight`, `MeasureText`, `DisplayOutlinedTextAt`, `DisplayTextExAt`, `TruncateText` |
| Interface    | `Button`, `Checkbox`, `Slider`, `ProgressBar`, `TextInput`, `Dropdown`, `TabBar`, `BeginScrollArea`, `EndScrollArea`, `Tooltip`, `MessageBox`, `ShowNotification` |
| Collisions   | `CheckRectsCollision`, `CheckCirclesCollision`, `CheckCircleRectCollision`, `CheckLinesCollision`, `CheckLineRectCollision`, `IsPointInRect`, `IsPointInCircle`, `IsPointInPolygon`, `MoveRect`, `MoveRectInTilemap`, `Raycast`, `RaycastTilemap`, `HasLineOfSight`, `DoPolygonsCollide`, `CheckCirclePolygonCollision`, `GetRectOverlap`, `GetClosestPointOnLine`, `DistanceToLine`, `DistanceToRect`, `DoSpritesCollide`, `MoveCircle`, `BounceVector` |
| Grids        | `CreateSpatialGrid`, `GridInsert`, `GridRemove`, `GridClear`, `QueryGrid` |
| Files        | `OpenFile`, `CloseFile`, `ReadFile`, `ReadLine`, `WriteFile`, `WriteLine`, `FileExists`, `DirectoryExists`, `GetFileSize`, `ListFiles`, `CreateDirectory`, `RenameFile`, `CopyFile`, `DeleteFile`, `ReadAllText`, `WriteAllText`, `AppendText`, `ReadLines`, `ReadBytes`, `WriteBytes`, `DeleteDirectory`, `GetFileModifiedTime`, `JoinPath`, `GetFileName`, `GetFileExtension`, `GetParentPath` |
| Data         | `SaveData`, `LoadData`, `DeleteData`, `HasData`, `ListData`, `ParseJSON`, `ToJSON`, `ParseCSV`, `Compress`, `Decompress`, `EncodeBase64`, `DecodeBase64`, `HashText` |
| Shaders      | `LoadShader`, `UnloadShader`, `UseShader`, `SetShaderFloat`, `SetShaderColor`    |
| System       | `Get` / `SetSystemLanguage`, `Get` / `SetSystemBirthday`, `Get` / `SetSystemHourFormat`, `Get` / `SetSystemFavoriteColor` |
| Time         | `GetDeltaTime`, `GetElapsedTime`, `GetFPS`, `GetActualTimestamp`, `GetActualMilliTimestamp`, `GetFormattedDateTime`, `GetActualFormattedDateTime` |

### Mouse, random and maths

The mouse position is in logical (renderer) coordinates, like the draw calls: it is
negative or beyond the logical size in the bands around the viewport. Buttons are the
builtin enumeration `APICA::MouseButton` (`Left`, `Right`, `Middle`, `Back`,
`Forward`); `GetMouseWheel()` is the wheel movement during the last frame, in lines
(positive away from the user). `GetMouseDeltaX()` and `GetMouseDeltaY()` are the
movement of the cursor since the last frame, in logical pixels; it is 0 when the cursor
enters the window, and stops at the edges of the desktop.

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
methods `toInt`, `toUint` and `toFloat` do the same). To turn a value into text,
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

`GetLastKeyPressed()` is the key pressed last during the frame (`null` without one), to
let the player choose the controls; it does not give the keys the system does not know
(those out of `APICA::Key`). `GetKeyName(key)` is the name to show for a key: `"Space"`,
`"Left Shift"`, `"F1"`… `APICA::Key` designates places on a QWERTY keyboard: the name of
a letter key is what it types on the keyboard of the player (`"A"` for `Key.Q` on an
AZERTY one) once it has been pressed, and its QWERTY letter before.

```apica
const key: enum<APICA::Key> = APICA::GetLastKeyPressed()
if (key != null) {
    jump_key = key as enum<APICA::Key>!
    APICA::LognInfo("Jump: ", APICA::GetKeyName(jump_key))
}
```

Up to four gamepads are numbered 0 to 3 in the order they connect; a number keeps its
gamepad until it disconnects. Buttons are `APICA::GamepadButton` members, laid out like
a common controller (`South` is the lower face button); `GetGamepadAxis(pad, axis)`
gives the sticks from -1 to 1 (up and left negative, like the screen) and the triggers
from 0 to 1, and 0 for a gamepad that is not connected (a pad number above 3 never
is). `VibrateGamepad(pad, strength, seconds)` makes a gamepad vibrate, replacing its
current vibration: a strength from 0 to 1 and at most 60 seconds, 0 stopping it. Nothing
happens when it is not connected or has no motor, and the vibration ends when the
application closes or is paused. A button or axis that is not a member of its enumeration throws `ArgumentError`.

`SetFullscreen(true)` shows the application borderless on the whole screen;
`IsFullscreen()` follows the user leaving it. `SetCursorVisible(false)` hides the mouse
cursor over the window. `IsWindowFocused()` is `false` while another window receives the
keyboard (to pause a game). `GetClipboardText()` and `SetClipboardText(text)` share text
with the other programs of the desktop (`null` when the clipboard holds no text; a
refused write is logged as a warning). Apart from `IsWindowFocused`, these need the `APP` right; each
application keeps its own fullscreen and cursor state.

`GetTypedText()` is all the text typed during the frame, `IsKeyRepeated(key)` is true at the
press of a key then each time the keyboard repeats it, and `GetKeyHoldTime(key)` is how many
seconds it has been down. `IsDoubleClicked(button)` wants two presses within 0.4 second at the
same place; `IsMouseDragging(button)` is true once the cursor is 4 pixels away from where the
button was pressed, which `GetDragStartX()` and `GetDragStartY()` give.

`SetCursor(shape)` takes a member of `APICA::CursorShape`, `SetCursorImage(spritesheet, frame)`
a frame of at most 256 pixels on each side (`null` goes back to the shape), and
`SetMouseLocked(true)` keeps the cursor in the window. `GetLastInputDevice()` tells whether the
user last touched the `Keyboard`, the `Mouse` or a `Gamepad`, to show the right buttons.
`SetGamepadDeadzone(0.2)` reads as zero the axes pushed less than that.

### The window

Monitors are numbered from 0; the size and refresh rate of one that does not exist are 0.
`SetWindowPosition` and `GetWindowX` / `Y` count physical pixels on the desktop: some systems
(Wayland) neither give nor change the position of a window.

`SetScalingMode(mode)` chooses how the drawing area fills the window: `APICA::ScalingMode.Fit`
(the default: as large as it fits, with bands), `Stretch` (the whole window) or `Integer` (a whole
multiple, for pixel art). `SetRendererSize(width, height)` changes the size of that area.
`SetTargetFPS(fps)` limits the frames per second (1000 at most, `0` for no limit) and
`SetVSync(enabled)` follows the screen or not. These choices belong to the application: they are
put aside while another one runs.

### Named actions

`BindAction(name, keys, buttons)` names what a list of keys and a list of gamepad buttons do;
binding the name again replaces both, to let the player choose the controls. The four functions
on an action follow those on a key: it is pressed while one of its keys or buttons is, on any
gamepad, and pressing a second one meanwhile is not a new press. An action that is not bound
throws `ArgumentError`.

```apica
APICA::BindAction("jump", [APICA::Key.Space], [APICA::GamepadButton.South])
if (APICA::IsActionJustPressed("jump")) speed_y = -300.0
```

### Collisions, window and time

Rectangles are given by their top-left corner and size, circles by their centre and
radius, like the shapes. Shapes that only touch do not collide; `IsPointInRect`
includes the left and top edges, `IsPointInCircle` the circle.
`CheckLinesCollision(ax1, ay1, ax2, ay2, bx1, by1, bx2, by2)` tells whether two segments
share a point, their ends included; `CheckLineRectCollision(x1, y1, x2, y2, x, y, width,
height)` whether a segment goes inside a rectangle; `IsPointInPolygon(px, py, points)`
takes the corners like `DrawPolygonAt`. A negative size or
radius is an `ArgumentError`.

`MoveRect(x, y, width, height, dx, dy, obstacles)` moves a rectangle by `(dx, dy)` and
stops it against the obstacles, a list `[x, y, width, height, x, …]` of rectangles. It
moves horizontally then vertically, slides along what it touches, and never goes through
an obstacle however fast it is; an obstacle it already overlaps does not hold it. It
returns a `struct<APICA::MoveResult>!`: the new position `x` and `y`, and the sides that
were stopped, `hit_left`, `hit_right`, `hit_top` and `hit_bottom`. A side is only hit by a
move towards it: keep a little gravity to know that a character stands on the ground.

```apica
const move = APICA::MoveRect(x, y, 16, 16, speed_x * dt, speed_y * dt, walls)
x = move.x
y = move.y
if (move.hit_bottom || move.hit_top) speed_y = 0.0
```

`MoveRectInTilemap(x, y, width, height, dx, dy, tiles, columns, tile_width, tile_height,
solid_tiles)` does the same in a map drawn by `DrawTilemapAt`: the obstacles are the tiles
whose number is in the list `solid_tiles`. The map starts at `(0, 0)` (subtract its
position from `x` and `y` if it is drawn elsewhere), and nothing is solid outside it. Only
the tiles around the move are read, so the size of the map does not matter:

```apica
const move = APICA::MoveRectInTilemap(x, y, 12, 14, speed_x * dt, speed_y * dt,
    level, 40, 16, 16, [0, 1, 2])
```

`FindPath(tiles, columns, start, end, solid_tiles)` is the shortest way between two cells of
such a map, from one cell to the next of the same row or column, outside the solid tiles. Cells
are given by their index in `tiles` (`row * columns + column`). The path holds the index of
every cell, both ends included; it is empty when there is none. It reads the whole map at worst:
call it when the goal changes cell rather than at every frame.

### Rays, polygons and grids

`Raycast(x, y, direction_x, direction_y, rects)` gives the first rectangle a ray hits, `null` without
one: the length of the direction is how far it goes. The `struct<APICA::RayHit>` holds the point
`x`, `y`, the normal `normal_x`, `normal_y` of the side, the `distance` and the `index` of the
rectangle. `RaycastTilemap(x, y, direction_x, direction_y, tiles, columns, tile_width, tile_height,
solid)` does it in a map, where `index` is the tile, and `HasLineOfSight(x1, y1, x2, y2, tiles,
columns, tile_width, tile_height, solid)` tells whether no solid tile is between two points.

`DoPolygonsCollide(first, second)` takes any polygons, and `DoSpritesCollide(first, frame, x, y,
second, frame, x, y)` compares the pixels that are not transparent. `GetRectOverlap` gives the
common part of two rectangles (`struct<APICA::Rect>`, `null` without one).
`MoveCircle(x, y, radius, dx, dy, rects)` is `MoveRect` for a circle, and
`BounceVector(vx, vy, normal_x, normal_y, bounciness)` the speed after a bounce (`1` loses nothing).

With hundreds of objects, comparing each one with all the others is slow. A spatial grid only gives
those nearby; a cell should be about as large as the objects:

```apica
const grid = APICA::CreateSpatialGrid(32)
APICA::GridInsert(grid, enemy.id, enemy.x, enemy.y, 16, 16)     // again when it moves
foreach (const id in APICA::QueryGrid(grid, x, y, 64, 64)) hit(id)
```

### Timers

`After(delay, action)` calls a function without parameters once, in `delay` seconds;
`Every(interval, action)` calls it each `interval` seconds, until `CancelTimer(timer)`.
`IsTimerActive(timer)` tells whether a timer is still running. The timers advance just before
`update`, with `GetDeltaTime()`, and stop while the application is paused. After a long frame,
`Every` catches up, with at most 16 calls in a frame. An error thrown by the function stops the
application like one thrown by `update`.

`Tween(&variable, end, duration, easing)` brings a number from its value to `end` in `duration`
seconds, and stores exactly `end` at the end; an integer is rounded. `easing` is an
`APICA::Easing`: `Linear`, `EaseIn`, `EaseOut`, `EaseInOut`, `Back` (goes a little past the end),
`Bounce` or `Elastic`. A new `Tween` of the same variable replaces the one it had, and a
variable that no longer exists (a removed element) cancels it. An application runs at most
10,000 timers at once.

`PauseTimer(timer)` and `ResumeTimer(timer)` stop a timer for a while, and
`GetTimerRemaining(timer)` gives the seconds left (`null` for one that is over).
`SetTimeScale(scale)` slows the time of the application down or speeds it up (`0.5` for slow motion,
`0` to stop it, 100 at most): `GetDeltaTime()`, and so the timers and the particles, follow it.

### Particles

`ParticleConfig()` gives the settings of a burst of particles, and `EmitParticles(x, y, config)`
emits it. The system moves the particles, makes them fade and forgets them: `DrawParticles()`
draws those alive, where it is called in the frame.

| Attribute                     | Default          | Meaning                                                  |
| ----------------------------- | ---------------- | -------------------------------------------------------- |
| `count`                       | 20               | particles emitted                                        |
| `life_min`, `life_max`        | 0.4, 0.8         | seconds before a particle disappears                     |
| `speed_min`, `speed_max`      | 40, 120          | pixels per second                                        |
| `angle`, `spread`             | 0, 2π            | middle direction and width of the cone, in radians       |
| `gravity`                     | 0                | pixels per second, each second, towards the bottom       |
| `size_start`, `size_end`      | 4, 0             | width of a particle when it appears and when it disappears |
| `color_start`, `color_end`    | white, transparent | colour at both ends of its life                        |
| `spritesheet`, `frame`        | 0, 0             | frame drawn in place of a square (`0` for none)          |
| `spin_min`, `spin_max`        | 0, 0             | radians per second the particle turns by                 |

Each particle takes a random value between a minimum and its maximum. At most 10,000 particles
are alive: those beyond are not emitted. `ClearParticles()` removes them all.

### Spritesheet animations

`GetAnimationFrame(first, count, fps, time, looping)` is the frame to draw `time` seconds
after the start of an animation: it has `count` frames from the frame `first`, `fps` of
them each second. It starts again after the last one when `looping` is `true`, and stays on
it otherwise; before its start (a negative time), it is on the first one.

```apica
const run_frame = APICA::GetAnimationFrame(8, 6, 12, APICA::GetElapsedTime(), true)
APICA::DrawSprite2DAt(hero, run_frame, x, y)
```

`GetWindowWidth` / `Height` follow the window when the user resizes it;
`GetRendererWidth` / `Height` are the logical drawing area. `GetElapsedTime()` counts
the seconds the application has run, its pauses excluded; `GetFPS()` is measured over
the last second. `MeasureTextWidth(font, text, size)` is the width of the longest
line of `text` drawn at `size`, `MeasureTextHeight` the height of all its lines.

### Emitters

`CreateEmitter(config, x, y, rate)` emits `rate` particles per second with the settings of a
`ParticleConfig` until `StopEmitter(emitter)`; `MoveEmitter(emitter, x, y)` makes it follow
something. `DrawParticles()` draws its particles with the others.

### Light and screen effects

`FlashScreen(color, duration)` covers the screen with a colour that fades out.
`FadeScreen(color, duration)` brings the screen to a colour **and leaves it there**: fade to
`APICA::Color.TRANSPARENT` to come back. `SetGlobalTint(color)` multiplies the colour of every
draw that follows; white changes nothing.

`SetAmbientLight(color)` gives the light of the places no light reaches (white turns the lighting
off), and `DrawLight(x, y, radius, color)` adds a light for this frame, 1024 at most:

```apica
APICA::SetAmbientLight(APICA::HexColor(0xFF202040))         // a dark night
APICA::DrawLight(player.x, player.y, 80, APICA::Color.CREAM)
```

### Interface

Each call draws a widget for this frame and returns what the user did with it; the application
keeps the value. Widgets are placed on the screen, without the camera.

```apica
global var name: string! = ""
global var volume: float! = 1.0
global var level: uint! = 0

entry update {
    if (APICA::Button(8, 8, 80, 24, "Play")) start()
    volume = APICA::Slider(8, 40, 120, volume, 0, 1)
    level = APICA::Dropdown("level", 8, 70, 120, ["Easy", "Hard"], level)
    if (APICA::TextInput("name", 8, 110, 120, &name)) APICA::LognInfo("now ", name)
}
```

| Function                                                        | Returns                                        |
| --------------------------------------------------------------- | ---------------------------------------------- |
| `Button(x, y, width, height, text)`                             | whether it was clicked                         |
| `Checkbox(x, y, text, checked)`                                 | whether it is checked now                      |
| `Slider(x, y, width, value, min, max)`                          | its value now                                  |
| `ProgressBar(x, y, width, height, value)`                       | nothing; `value` goes from 0 to 1              |
| `TextInput(id, x, y, width, &text)`                             | whether the text changed (1024 characters at most) |
| `Dropdown(id, x, y, width, options, selected)`                  | the index chosen now                           |
| `TabBar(x, y, width, tabs, selected)`                           | the index of the tab now                       |
| `BeginScrollArea(id, x, y, width, height, content_height)`      | how far it is scrolled: subtract it from the `y` of what is drawn before `EndScrollArea()` |
| `Tooltip(x, y, width, height, text)`                            | nothing; shows when the cursor stays on that place |

An `id` tells apart the widgets that remember something from one frame to the next: two of them
on the same screen need different ones.

`MessageBox(kind, title, text)` opens a dialog of the system and **waits for the answer**: with
`APICA::MessageBoxKind.Confirmation` it returns whether the user agreed, with `Info`, `Warning` and
`Error` always `true`. `ShowNotification(title, text)` does not wait; it only works on Linux, with
`notify-send`.

### Text layout and clipping

`DisplayTextAlignedAt(font, text, x, y, size, align, color)` draws each line of `text`
from `x` (`APICA::TextAlign.Left`), centred on it (`Center`) or ending at it (`Right`).
`DisplayTextWrappedAt(font, text, x, y, max_width, size, color)` breaks the lines between
words so that none is wider than `max_width` (a longer word is cut), and
`MeasureWrappedTextHeight(font, text, max_width, size)` is the height it takes.

Between `BeginClip(x, y, width, height)` and `EndClip()`, only what is inside the
rectangle is drawn: a scrolling list, a text box. The rectangle goes through the camera
like the draws. A clip inside another one keeps their common part, and its `EndClip`
goes back to the outer one. Every frame and every canvas starts without a clip, and the
clip of the screen comes back after `EndCanvas`; `ClearCanvas` ignores clips.

`SetBlendMode(mode)` changes how the following sprites, text and shapes mix with what is
below: `APICA::BlendMode.Alpha` covers it (the default), `Additive` adds its light (fire,
lasers, glows) `Subtract` removes it (smoke, shadows) and `Multiply` multiplies what is below by its
colour (coloured shadows), all of them weighted by the alpha of the colour. It is kept from one frame to the next, and each application has its
own.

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

`APICA::UninstallApp(name)` (`MENU` right) deletes the directory of an installed
application, the files it saved included: ask the user first. The menu itself, an
application waiting under the current one and an unknown name throw `AppUninstallError`.

`APICA::GetAppName()` is the name of the running application (the one of its bytecode
file) and `APICA::GetOwnVersion()` its `version` spec; they need no right.

The menu shows each application as a card with its icon (a default one otherwise), its
title and its version (`???` when not declared); Enter launches it.

Methods: `length`, `isEmpty`, `binRepr`, `octRepr`, `hexRepr`, and `name`,
`details`, `stackTrace` on errors. Methods that modify their receiver (see the
compiler's README): `push`, `pop`, `insert`, `removeAt`, `remove` and `clear`. The list
methods taking a function (`map`, `filter`, `find`, `any`, `all`, `sortBy`) run it as
ordinary calls, within the instruction budget of the frame.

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

`DrawGradientRectangleAt(x, y, width, height, from, to, vertical)` fills a rectangle with
a gradient from the colour `from` to the colour `to`: from the top to the bottom when
`vertical` is `true`, else from the left to the right. The colours are mixed like
`LerpColor` does, transparency included.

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

Other drawings take a thickness in pixels: `DrawPolylineAt(points, thickness, color, closed)` joins
points `[x, y, x, y…]`, `DrawSplineAt(points, thickness, color)` draws a smooth curve through them,
`DrawBezierAt(x1, y1, control_x, control_y, x2, y2, thickness, color)` a curve pulled towards a
point, `DrawDashedLineAt(x1, y1, x2, y2, thickness, dash, gap, color)` a dashed line and
`DrawArrowAt(x1, y1, x2, y2, thickness, head_size, color)` an arrow.
`DrawRingAt(x, y, inner_radius, outer_radius, start_angle, end_angle, color)` takes its angles like
`DrawArcAt`, `DrawGradientCircleAt(x, y, radius, inner_color, outer_color)` goes from one colour to
another, and `DrawGrid(cell, color)` covers the visible part of the world with lines.

### Sprites

`DrawSprite2DExAt(spritesheet, frame, x, y, width, height, rotation, flip_x, flip_y,
tint)` draws a frame in the box at `(x, y)`, turned by `rotation` radians clockwise
around the centre of the box, mirrored horizontally and/or vertically, and multiplied
by `tint` (`0xFFFFFFFF` leaves it unchanged; a lower alpha makes it translucent).

`DrawSprite2DRegionAt(spritesheet, source_x, source_y, source_width, source_height, x, y,
width, height)` draws any rectangle of the image, in pixels and whatever its frames,
stretched to `width` x `height`. The part out of the image is not drawn.

`DrawTilemapAt(spritesheet, tiles, columns, x, y, tile_width, tile_height)` draws a whole
map in one call: `tiles` gives the frame of each cell, row by row, in rows of `columns`
cells, the first one at `(x, y)`. `-1` (or a frame the spritesheet does not have) leaves
a cell empty. Only the cells on the screen are drawn, so a large map is cheap. An
incomplete last row throws `ArgumentError`.

```apica
// Three columns, two rows, a hole in the second one.
APICA::DrawTilemapAt(tileset, [0, 1, 0, 2, -1, 2], 3, 0, 0, 16, 16)
```

- `DrawSpriteBatch(spritesheet, [frame, x, y, frame, x, y…])` draws many sprites in one call.
- `DrawNineSliceAt(spritesheet, frame, x, y, width, height, border)` stretches a frame without
  deforming its border: panels, buttons, bubbles.
- `DrawTexturedPolygonAt(spritesheet, frame, points, tint)` puts a frame on a polygon.
- `DrawTiledBackground(spritesheet, frame, offset_x, offset_y)` repeats a frame over the screen.
- `SetTextureFilter(spritesheet, smooth)` smooths an enlarged image or keeps its pixels sharp.

`CreateImage(width, height)` makes a transparent image (4096 pixels on each side at most, 64 images
at most), used like a spritesheet of one frame. `SetImagePixel(image, x, y, color)` changes it in
memory, and `UpdateImage(image)` sends the changes to the screen: call it once, after the last
pixel. `GetPixelColor(spritesheet, x, y)` reads a pixel of any spritesheet, `null` outside it.

### Screenshots

`SaveScreenshot(path)` saves what the application shows at the end of the frame, without
the bands around it, as a PNG file of its directory: `path` ends with `.png` and follows
the rules of the [files](#files) (missing directories are created, the icon is
protected, a refused path throws `FileError`). The image has the size of the drawing area
in the window. A failure to write it is reported in the application's log. Nothing is
saved with `--headless`, nor when the application leaves the frame to another one.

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
APICA::DrawCircleAt(player.x, player.y, 2, APICA::ColorWithAlpha(APICA::Color.CYAN, 60))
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
the current camera; `WorldToScreenX(x, y)` and `WorldToScreenY(x, y)` are where a point of
the world is drawn, to place an arrow or a health bar in the interface (call them before
`ResetCamera()`). The camera is kept from one frame to the next, and each application has
its own.

`SetCameraBounds(x, y, width, height)` keeps the camera inside a part of the world: what
the screen shows never goes out of the level, which is centred when it is smaller than the
screen. A width or a height of 0 is no limit on that axis, so
`SetCameraBounds(0, 0, 0, 0)` removes the bounds. `SetCameraRotation(angle)` turns the
camera around the centre of the screen, in radians clockwise: the world is drawn turned
the other way. Both stay for the next `SetCamera`, and neither applies to what is drawn
after `ResetCamera`. A clip drawn through a turned camera is the upright rectangle around
it.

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
octave higher, above 0 and at most 16) and `SetSoundPan(sound, pan)` the side they are
heard on, from `-1` (left) to `1` (right), `0` being the centre. `FadeMusic(volume,
seconds)` brings the volume of the music to `volume` little by little (at most an hour),
until then or the next `SetMusicVolume`; at 0 the music is silent but not stopped.
`IsMusicPlaying()` is `false` when the music is
paused, stopped or over; `GetMusicPosition()` is its position in seconds and
`SeekMusic(seconds)` moves it there; `GetMusicLength()` is its length in seconds, `null`
without a music or when its file does not tell it. Volumes go from 0 (silent) to 1; another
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

Every sound belongs to a group of `APICA::SoundGroup`: `Effects` unless `SetSoundGroup(sound, group)`
puts it in `Music` or `Voice`. `SetGroupVolume(group, volume)` is what a settings page changes.
`PlaySoundAt(sound, x, y, range)` plays a sound of the world: quieter far from the centre of the
screen, silent at `range`, and more on the side it comes from. `PlaySoundRandomPitch(sound, min, max)`
keeps a repeated sound from being monotonous.

`CrossfadeMusic(sound, seconds, looping)` goes from the current music to another one.
`SetMusicLoop(start, end)` repeats only a part of it, in seconds (`0` for the end of the music).
`SetAudioEffect(effect, amount)` applies an `APICA::AudioEffect` (`LowPass`, `Echo`, `Reverb` or
`NoEffect`) to everything, `amount` from 0 to 1. `PlayTone(frequency, seconds, wave, volume)` plays
an `APICA::Wave` without any file, and `GetMusicSpectrum(bands)` gives the level of each band of
frequencies, from the lowest (256 bands at most).

### Files

Each application has its files in its own directory, the one holding its `.apb`
(`apps/<NAME>/`). `OpenFile(path, mode)` opens one with a member of `APICA::FileMode`
(`Read`, `Overwrite`, `Append`, `CreateNew` or `ReadWrite`; writing modes create the
missing directories) and returns a `builtin<file>`; `ReadFile`, `ReadLine`, `WriteFile`,
`WriteLine` and `CloseFile` use it. `FileExists`, `DeleteFile` (a file or an empty
directory), `ListFiles` and `CreateDirectory` take a path. `DirectoryExists(path)` tells
whether a directory exists and `GetFileSize(path)` gives the size of a file in bytes.
`CopyFile(from, to)` copies a file and `RenameFile(from, to)` moves a file or a
directory; both create the missing directories and replace an existing file `to`, never a
directory. To save safely, write a new file, then rename it over the old one.

Paths are relative, separated by `/`, without `..` or `:`; a symbolic link cannot lead
out of the directory. The `.apb` and `.apd` files and the icon of the application can
be read (so copied) but never written, renamed or deleted, nor can a directory holding
one be renamed. An application keeps at most 64 files open; they
stay open while it is paused by another one and are closed when it ends. Every failure
throws `FileError`.

`value.serialize()` and `text.deserialize()` turn values into text and back, with
their exact types (`list<int!>[1, -2]`, `struct<Save>{name: "Ada", best: 12u}`):
together with the files, they save the state of an application.

`ReadAllText(path)`, `ReadLines(path)`, `ReadBytes(path)`, `WriteAllText(path, text)`,
`AppendText(path, text)` and `WriteBytes(path, bytes)` do the whole work in one call, without
opening the file. `DeleteDirectory(path, true)` also deletes what the directory holds.
`JoinPath("maps", name, "data.txt")`, `GetFileName`, `GetFileExtension` (without the dot) and
`GetParentPath` only work on the text of a path.

### Saved data and formats

`SaveData(key, value)` keeps a value between two runs, and `LoadData(key, default)` reads it back
with its exact type; the default is given when nothing is saved, or when what is saved is of another
type. The values are in the file `.apica-data` of the application (16 MiB at most), replaced whole
at each change so that a crash never damages it: save when something changes, not at every frame.

```apica
global var best: uint! = 0

entry init { best = APICA::LoadData("best", 0 as uint!) }

func gameOver(score: uint!) {
    if (score > best) APICA::SaveData("best", score)
}
```

`ParseJSON(text)` gives an `any` (objects are `dict`s) and throws `SerializationError` on invalid
text; `ToJSON(value)` writes numbers, texts, lists, sets, dicts and instances.
`ParseCSV(text, ",")` gives the rows as lists of texts, quoted fields included.
`Compress(text)` gives Base64 text that `Decompress` reads, `EncodeBase64` and `DecodeBase64` do not
compress; reading gives `null` on an invalid text. `HashText(text)` is its SHA-256, in hexadecimal.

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

Every file is compiled after [`prelude.wgsl`](src/graphics/shaders/prelude.wgsl),
which declares `screen` (`resolution`, `scale`, `offset`, `time` in seconds), the
`t_diffuse` / `s_diffuse` spritesheet texture, `InstanceInput`, `VertexOutput` and the
`quad_corner` / `logical_to_clip` helpers. `sprite_vertex(vertex_idx, instance)` is the
built-in vertex stage (with the rotation of `DrawSprite2DExAt`) and `tinted(color, in)`
applies the tint and transparency of the sprite: a custom `fs_main` that does not call
it ignores them. The camera is applied before the shader, which sees screen
coordinates. A shader that does not compile is reported
in the application's log and draws with the built-in shader.

An application gives values to its shaders with `SetShaderFloat(shader, index, value)`
(16 numbers, `index` from 0 to 15) and `SetShaderColor(shader, index, color)` (8 colours,
0 to 7). The shader reads them with `shader_float(index)` and `shader_color(index)` of the
prelude, in both stages; they are zero until they are given. A value applies to the draws
that follow, and stays until it is changed or the shader is unloaded: the same shader can
draw two sprites of a frame with different values. An unknown index or shader (the
built-in one takes none) throws `ArgumentError`.

```wgsl
@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = tinted(textureSample(t_diffuse, s_diffuse, in.uv), in);
    // A hit: the sprite flashes in the colour 0 by the amount 0.
    return vec4<f32>(mix(color.rgb, shader_color(0).rgb, shader_float(0)), color.a);
}
```

### Dates

`GetFormattedDateTime(timestamp, format)` and `GetActualFormattedDateTime(format)` take
millisecond timestamps and format them in UTC with `strftime`-style specifiers: `%Y`,
`%y`, `%m`, `%B`, `%b`, `%d`, `%e`, `%j`, `%A`, `%a`, `%u`, `%w`, `%H`, `%I`, `%p`,
`%M`, `%S`, `%f`, `%3f`, `%.3f`, `%s`, `%F`, `%T`, `%R`, `%L`, `%D`, `%c`, `%%`… with the
`-` (no padding), `_` (spaces) and `0` flags. The full list is in
[`src/host/desktop/datetime.rs`](src/host/desktop/datetime.rs).

```apica
APICA::LognInfo(APICA::GetActualFormattedDateTime("%A %-d %B %Y, %H:%M"))
// Saturday 7 March 2026, 09:05
```

### Text

Text is drawn with the built-in font (`APICA::DEFAULT_FONT`) or one that `LoadFont` loads:

- The built-in font is made of 8×8 glyphs, all in capitals: ASCII, the accented letters of
  the European languages and a few symbols (`« » … € £ ° × ÷ ¿ ¡ ©`).
- A `.ttf` or `.otf` file is a TrueType or OpenType font, smooth at any size. Its
  characters have their own widths, and `size` is the height from the top of the tallest
  letters to the bottom of the descenders. An unreadable or invalid file is an
  `ArgumentError`.
- Any other file is an image laid out as a 16×6 grid of the ASCII characters `0x20` to
  `0x7F`.

Every glyph of the built-in font and of an image is a square of `size` logical pixels. A
character the font does not have is drawn as the closest one it has (`é` as `e`), then as
`?`. Use `MeasureTextWidth` rather than a number of characters to place a text. Asset paths must be relative and cannot contain
`..` or `:`. `DisplayTextColoredAt(font, text, x, y, size, color)` multiplies the
colour of the glyphs by `color` (white glyphs take exactly that colour, a lower alpha
makes them translucent); `DisplayTextAt` keeps the colours of the font.

## Architecture

| Module                                                    | Role                                                                                                            |
| --------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `src/runtime.rs`                                          | Application stack, boot, app lookup, transitions, crash logging                                                 |
| `src/vm/program/`                                         | Bytecode reader, function discovery, specs                                                                      |
| `src/vm/machine/`                                         | Interpreter: instructions, calls, data, operators, errors, timers                                               |
| `src/vm/builtins/`                                        | Builtin functions and methods, one file per domain, and the rights                                              |
| `src/host/services/`                                      | The traits that make up `Host`: what the VM asks of the system                                                  |
| `src/host/headless/`                                      | Implementation of `Host` without a window                                                                       |
| `src/host/{input,render,geometry,storage,desktop,types}/` | State and data of each domain, shared by the hosts                                                              |
| `src/graphics/`                                           | `winit` window, `wgpu` renderer, `rodio` audio player, `gilrs` gamepads and `arboard` clipboard (`gui` feature) |
| `src/test_runner.rs`                                      | `Apica --test`                                                                                                  |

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
builds `Apica` for every platform and publishes a release tagged `vX.Y.Z` with a
zip per platform: the binary and, in `apps/`, the applications of the last push to
`apica-apps` (its release `latest`; if that repository is private, the secret
`APICA_APPS_TOKEN` must hold a token that can read it). See [CHANGELOG.md](CHANGELOG.md) for the history.

## License

MIT — see [LICENSE](LICENSE).
