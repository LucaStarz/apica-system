use std::collections::{HashMap, HashSet};
pub use apica_common::operations::functions::Rgba;
use std::path::PathBuf;
use std::sync::Arc;
use crate::host::font::VectorFont;
use apica_common::constants::blend_mode::ApicaBlendMode;
use apica_common::constants::enums::{ApicaAudioEffect, ApicaSoundGroup, ApicaWave};

/// Shader id of the built-in shader, always available to `UseShader`.
pub const BUILTIN_SHADER_ID: u64 = 0;

/// Clear colour of an application that never called `SetWindowClearColor`.
pub const DEFAULT_CLEAR_COLOR: (u8, u8, u8) = (20, 20, 26);
pub const DEFAULT_HOUR_FORMAT: u64 = apica_common::constants::hour_format::ApicaHourFormat::H24 as u64;
/// `0xRRGGBB`.
pub const DEFAULT_FAVORITE_COLOR: u64 = 0x3A_7B_D5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Success,
    Warning,
    Error,
}

impl LogLevel {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Success => "SUCCESS",
            Self::Warning => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyState {
    pub pressed: bool,
    pub just_pressed: bool,
    pub just_released: bool,
}

impl KeyState {
    /// Records a press (`true`) or release event of the key or button.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn update(&mut self, is_pressed: bool) {
        if is_pressed {
            self.just_pressed |= !self.pressed;
        } else {
            self.just_released |= self.pressed;
        }
        self.pressed = is_pressed;
    }
}

/// Opaque white: a sprite tinted with it is unchanged.
pub const NO_TINT: Rgba = (255, 255, 255, 255);

/// Outline of a shape drawn by the `Draw…At` shape builtins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    /// The triangle of `Shape::points`.
    Triangle,
    /// A ring of radius `points[1][0]` and width `outline`, centred in the box, from
    /// the angle `points[0][0]` to `points[0][1]` (radians, clockwise on the screen).
    Arc,
}

/// Second colour of a rectangle (`APICA::DrawGradientRectangleAt`), `Shape::color` being
/// the first one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub to: Rgba,
    /// From the top to the bottom rather than from the left to the right.
    pub vertical: bool,
}

/// A coloured shape: the rectangle (with corners rounded by `radius`) or the ellipse
/// inscribed in the box at `(x, y)` of size `width` x `height`, turned by `angle`
/// radians around the box's centre, or the triangle of `points` inside that box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub angle: f32,
    /// Width of the outline in logical pixels, `None` for a filled shape.
    pub outline: Option<f32>,
    pub color: Rgba,
    /// Corners of a triangle, from the box's top-left corner; zero for other shapes.
    pub points: [[f32; 2]; 3],
    /// Radius of the corners of a rectangle (at most half its smaller side when drawn).
    pub radius: f32,
    /// Edges of a triangle drawn without anti-aliasing, as bits (1: from the first
    /// corner to the second, 2: second to third, 4: third to first): the edges inside a
    /// polygon, shared by two of its triangles.
    pub inner_edges: u8,
    /// Gradient of a filled rectangle without rounded corners.
    pub gradient: Option<Gradient>,
}

/// Space left around a triangle in its box, so that its anti-aliased edges are not cut.
const TRIANGLE_MARGIN: f32 = 1.0;

impl Shape {
    /// Axis-aligned shape filling the box at `(x, y)`.
    pub const fn boxed(kind: ShapeKind, x: f32, y: f32, width: f32, height: f32, color: Rgba) -> Self {
        Self {
            kind,
            x,
            y,
            width,
            height,
            angle: 0.0,
            outline: None,
            color,
            points: [[0.0; 2]; 3],
            radius: 0.0,
            inner_edges: 0,
            gradient: None,
        }
    }

    /// Rectangle at `(x, y)` whose corners are rounded by `radius`.
    pub const fn rounded(x: f32, y: f32, width: f32, height: f32, radius: f32, color: Rgba) -> Self {
        Self { radius, ..Self::boxed(ShapeKind::Rectangle, x, y, width, height, color) }
    }

    /// Rectangle at `(x, y)` going from `color` to the colour of `gradient`.
    pub const fn shaded(x: f32, y: f32, width: f32, height: f32, color: Rgba, gradient: Gradient) -> Self {
        Self { gradient: Some(gradient), ..Self::boxed(ShapeKind::Rectangle, x, y, width, height, color) }
    }

    /// Ellipse of radii `rx` and `ry` centred on `(cx, cy)`.
    pub const fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, color: Rgba) -> Self {
        Self::boxed(ShapeKind::Ellipse, cx - rx, cy - ry, 2.0 * rx, 2.0 * ry, color)
    }

    /// Triangle of corners `corners`, in a box that holds it with a margin.
    pub fn triangle(corners: [[f32; 2]; 3], color: Rgba) -> Self {
        let min_x = corners.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min) - TRIANGLE_MARGIN;
        let min_y = corners.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min) - TRIANGLE_MARGIN;
        let max_x = corners.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max) + TRIANGLE_MARGIN;
        let max_y = corners.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max) + TRIANGLE_MARGIN;
        Self {
            points: corners.map(|[px, py]| [px - min_x, py - min_y]),
            ..Self::boxed(ShapeKind::Triangle, min_x, min_y, max_x - min_x, max_y - min_y, color)
        }
    }

    /// A triangle of a polygon, whose `inner_edges` are shared with other triangles.
    pub fn polygon_part(corners: [[f32; 2]; 3], inner_edges: u8, color: Rgba) -> Self {
        Self { inner_edges, ..Self::triangle(corners, color) }
    }

    /// Ring of radius `radius` and width `thickness` around `(cx, cy)`, from
    /// `start` to `end` radians (clockwise on the screen). A sector is the arc of
    /// half its radius, as wide as its radius.
    pub fn arc(cx: f32, cy: f32, radius: f32, start: f32, end: f32, thickness: f32, color: Rgba) -> Self {
        let outer = radius + thickness / 2.0 + TRIANGLE_MARGIN;
        let mut shape = Self::boxed(ShapeKind::Arc, cx - outer, cy - outer, 2.0 * outer, 2.0 * outer, color);
        shape.outline = Some(thickness);
        shape.points = [[start, end], [radius, 0.0], [0.0, 0.0]];
        shape
    }

    /// Whether the shape covers no area (a flat triangle), drawn as nothing.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn is_flat(&self) -> bool {
        let [a, b, c] = self.points;
        self.kind == ShapeKind::Triangle
            && ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() < f32::EPSILON
    }

    /// The shape seen through `camera`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn through(self, camera: &Camera) -> Self {
        let zoom = camera.zoom as f32;
        if self.kind == ShapeKind::Triangle && camera.angle != 0.0 {
            // The box of a triangle stays upright, and the triangles of a polygon keep
            // the same corners.
            let corners = self.points.map(|[px, py]| {
                let (x, y) = camera.to_screen(f64::from(self.x) + f64::from(px), f64::from(self.y) + f64::from(py));
                [x as f32, y as f32]
            });
            return Self {
                outline: self.outline.map(|t| t * zoom),
                inner_edges: self.inner_edges,
                ..Self::triangle(corners, self.color)
            };
        }
        let [x, y, width, height] = [self.x, self.y, self.width, self.height].map(f64::from);
        let [x, y, width, height] = camera.box_to_screen([x, y, width, height]);
        Self {
            x,
            y,
            width,
            height,
            angle: self.angle - camera.angle as f32,
            outline: self.outline.map(|t| t * zoom),
            // The angles of an arc do not change, its radius does.
            points: if self.kind == ShapeKind::Arc {
                [self.points[0], [self.points[1][0] * zoom, 0.0], [0.0, 0.0]]
            } else {
                self.points.map(|[px, py]| [px * zoom, py * zoom])
            },
            radius: self.radius * zoom,
            ..self
        }
    }

    /// Segment from `(x1, y1)` to `(x2, y2)`: a rectangle `thickness` wide, turned
    /// along the segment.
    pub fn line(x1: f32, y1: f32, x2: f32, y2: f32, thickness: f32, color: Rgba) -> Self {
        let (dx, dy) = (x2 - x1, y2 - y1);
        let length = dx.hypot(dy);
        let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
        Self {
            angle: dy.atan2(dx),
            ..Self::boxed(ShapeKind::Rectangle, cx - length / 2.0, cy - thickness / 2.0, length, thickness, color)
        }
    }

    pub const fn outlined(self, thickness: f32) -> Self {
        Self { outline: Some(thickness), ..self }
    }
}

/// View of the world set by `APICA::SetCamera`: a point of the world is drawn at
/// `world * zoom + offset` (logical pixels), `world` being turned by `-angle` first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub zoom: f64,
    pub offset: (f64, f64),
    /// Radians the camera is turned by, clockwise: the world turns the other way.
    pub angle: f64,
}

/// What the application asked of its camera, which the [`Camera`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CameraSetup {
    /// Point at the centre of the screen and zoom (`APICA::SetCamera`), `None` to draw
    /// on the screen (`APICA::ResetCamera`).
    pub view: Option<(f64, f64, f64)>,
    /// `APICA::SetCameraRotation`.
    pub angle: f64,
    /// Part of the world the camera stays in (x, y, width, height:
    /// `APICA::SetCameraBounds`); a zero width or height is no limit on its axis.
    pub bounds: [f64; 4],
}

impl CameraSetup {
    /// The camera on a `screen` of logical size.
    pub fn camera(self, screen: (u32, u32)) -> Camera {
        let Some((x, y, zoom)) = self.view else {
            return Camera::IDENTITY;
        };
        let (width, height) = (f64::from(screen.0) / zoom, f64::from(screen.1) / zoom);
        let (sin, cos) = (self.angle.sin().abs(), self.angle.cos().abs());
        // Half of the world the screen shows, its corners included when it is turned.
        let half = ((width * cos + height * sin) / 2.0, (width * sin + height * cos) / 2.0);
        let keep = |centre: f64, half: f64, start: f64, length: f64| {
            if length <= 0.0 {
                centre
            } else if length <= 2.0 * half {
                // Too small to fill the screen: centred.
                start + length / 2.0
            } else {
                centre.clamp(start + half, start + length - half)
            }
        };
        let [bounds_x, bounds_y, bounds_width, bounds_height] = self.bounds;
        let x = keep(x, half.0, bounds_x, bounds_width);
        let y = keep(y, half.1, bounds_y, bounds_height);
        Camera::centred_on(x, y, zoom, screen).turned(self.angle, (x, y))
    }
}

impl Camera {
    /// No camera: the world is the screen.
    pub const IDENTITY: Self = Self { zoom: 1.0, offset: (0.0, 0.0), angle: 0.0 };

    /// Camera showing the world point `(x, y)` at the centre of a `screen` of logical
    /// size, magnified `zoom` times.
    pub fn centred_on(x: f64, y: f64, zoom: f64, screen: (u32, u32)) -> Self {
        let centre = (f64::from(screen.0) / 2.0, f64::from(screen.1) / 2.0);
        Self { zoom, offset: (centre.0 - x * zoom, centre.1 - y * zoom), angle: 0.0 }
    }

    /// The camera turned by `angle` radians around the world point `pivot`, which stays
    /// where it is on the screen.
    fn turned(self, angle: f64, pivot: (f64, f64)) -> Self {
        let before = self.to_screen(pivot.0, pivot.1);
        let turned = Self { angle, ..self };
        let after = turned.to_screen(pivot.0, pivot.1);
        if angle == 0.0 { turned } else { turned.shifted((before.0 - after.0, before.1 - after.1)) }
    }

    pub fn to_screen(self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = if self.angle == 0.0 { (x, y) } else { rotated(x, y, -self.angle) };
        (x * self.zoom + self.offset.0, y * self.zoom + self.offset.1)
    }

    /// Where the box `[x, y, width, height]` of the world is drawn: its top-left corner
    /// and size once turned upright around its centre. It is drawn turned by `-angle`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn box_to_screen(self, [x, y, width, height]: [f64; 4]) -> [f32; 4] {
        let (drawn_width, drawn_height) = (width * self.zoom, height * self.zoom);
        let (left, top) = if self.angle == 0.0 {
            self.to_screen(x, y)
        } else {
            let (cx, cy) = self.to_screen(x + width / 2.0, y + height / 2.0);
            (cx - drawn_width / 2.0, cy - drawn_height / 2.0)
        };
        [left as f32, top as f32, drawn_width as f32, drawn_height as f32]
    }

    /// Smallest upright rectangle `(x, y, width, height)` around the corners of
    /// `[x, y, width, height]` moved by `to`: `to_screen` or `to_world`.
    pub fn bounding_box([x, y, width, height]: [f64; 4], to: impl Fn(f64, f64) -> (f64, f64)) -> [f64; 4] {
        let corners = [to(x, y), to(x + width, y), to(x, y + height), to(x + width, y + height)];
        let low = corners.iter().fold((f64::INFINITY, f64::INFINITY), |low, c| (low.0.min(c.0), low.1.min(c.1)));
        let high = corners.iter().fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |high, c| (high.0.max(c.0), high.1.max(c.1)));
        [low.0, low.1, high.0 - low.0, high.1 - low.1]
    }

    pub fn to_world(self, x: f64, y: f64) -> (f64, f64) {
        let (x, y) = ((x - self.offset.0) / self.zoom, (y - self.offset.1) / self.zoom);
        if self.angle == 0.0 { (x, y) } else { rotated(x, y, self.angle) }
    }

    /// The camera moved by `shift` logical pixels on the screen (`APICA::ShakeCamera`).
    pub fn shifted(self, shift: (f64, f64)) -> Self {
        Self { offset: (self.offset.0 + shift.0, self.offset.1 + shift.1), ..self }
    }
}

/// The point turned by `angle` radians around the origin, clockwise on the screen.
fn rotated(x: f64, y: f64, angle: f64) -> (f64, f64) {
    let (sin, cos) = angle.sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

/// Rectangle the draws are kept in (`APICA::BeginClip`), in logical pixels on the
/// screen or canvas (the camera already applied).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Clip {
    /// The part of `self` inside `other`, empty (no width or height) when there is none.
    pub fn intersect(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        Self {
            x,
            y,
            width: ((self.x + self.width).min(other.x + other.width) - x).max(0.0),
            height: ((self.y + self.height).min(other.y + other.height) - y).max(0.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RenderCommand {
    ClearColor {
        r: u8,
        g: u8,
        b: u8,
    },
    LoadSpritesheet2D {
        id: u64,
        full_path: PathBuf,
        columns: u64,
        rows: u64,
    },
    UnloadSpritesheet2D {
        id: u64,
    },
    DrawSprite2D {
        spritesheet: u64,
        frame: u64,
        x: f32,
        y: f32,
        /// Drawn size; `None` keeps the frame's size.
        size: Option<(f32, f32)>,
        /// Radians, around the centre of the sprite.
        angle: f32,
        flip_x: bool,
        flip_y: bool,
        /// Multiplies the colour of the frame (`NO_TINT` keeps it).
        tint: Rgba,
    },
    /// Frames of a spritesheet laid out in a grid whose top-left corner is at `(x, y)`.
    DrawTilemap {
        spritesheet: u64,
        /// A frame for each cell, row by row; an unknown frame (`-1`) leaves it empty.
        tiles: Vec<i32>,
        /// Cells of a row, never zero.
        columns: u32,
        x: f32,
        y: f32,
        tile_width: f32,
        tile_height: f32,
    },
    /// The part `source` (x, y, width and height in pixels) of a spritesheet's image,
    /// stretched to `size`.
    DrawSpriteRegion {
        spritesheet: u64,
        source: [f32; 4],
        x: f32,
        y: f32,
        size: (f32, f32),
    },
    LoadFont {
        id: u64,
        full_path: PathBuf,
    },
    LoadVectorFont {
        id: u64,
        font: VectorFont,
    },
    UnloadFont {
        id: u64,
    },
    DisplayText {
        font: u64,
        text: String,
        x: f32,
        y: f32,
        size: f32,
        /// Multiplies the colour of the glyphs (`NO_TINT` keeps it).
        color: Rgba,
        /// Radians the text turns by around `(x, y)`.
        angle: f32,
    },
    /// A shader stage left to `None` uses the built-in one. The sources are the WGSL
    /// files as written by the application (without the shared prelude).
    LoadShader {
        id: u64,
        vertex_source: Option<String>,
        fragment_source: Option<String>,
    },
    UnloadShader {
        id: u64,
    },
    /// `0` selects the built-in shader.
    UseShader {
        shader: u64,
    },
    /// Gives the shader the number `index`, for the following draws.
    SetShaderFloat {
        shader: u64,
        index: usize,
        value: f32,
    },
    /// Gives the shader the colour `index`, for the following draws.
    SetShaderColor {
        shader: u64,
        index: usize,
        color: Rgba,
    },
    /// Shapes are always drawn with the built-in shape shader.
    DrawShape(Shape),
    /// The camera of the following draws, until the next `SetCamera`.
    SetCamera(Camera),
    /// How the following draws mix with what is below, until the next `SetBlendMode`.
    SetBlendMode(ApicaBlendMode),
    /// The rectangle the following draws are kept in, `None` for no limit. Every frame
    /// and every `SetTarget` starts without one.
    SetClip(Option<Clip>),
    /// Moves everything drawn from now on by `(x, y)` logical pixels on the screen
    /// (`APICA::ShakeCamera`), until the next `SetShake`.
    SetShake { x: f32, y: f32 },
    /// A transparent image of `width` x `height` pixels that the application draws on
    /// (`APICA::CreateCanvas`), drawn like a one-frame spritesheet of the same id.
    CreateCanvas { id: u64, width: u32, height: u32 },
    UnloadCanvas { id: u64 },
    /// Where the following draws go: a canvas, or the screen (`None`). Every frame
    /// starts on the screen.
    SetTarget(Option<u64>),
    /// Fills the canvas with `color` (`APICA::ClearCanvas`).
    ClearCanvas { id: u64, color: Rgba },
    /// Saves the screen as a PNG file once the frame is drawn.
    Screenshot { full_path: PathBuf },
    /// Multiplies the colour of every following draw, until the next `SetGlobalTint`.
    SetGlobalTint(Rgba),
    /// Gives the spritesheet `id` (of one frame) the RGBA `pixels`, row by row: a new
    /// image or new pixels of an image (`APICA::CreateImage`, `APICA::UpdateImage`).
    LoadImage { id: u64, width: u32, height: u32, pixels: Arc<[u8]> },
    /// Whether the spritesheet is drawn smoothed (`true`) or with sharp pixels when it is
    /// stretched.
    SetTextureFilter { id: u64, smooth: bool },
    /// Triangles filled with a frame of a spritesheet: the frame covers `bounds` (x, y,
    /// width, height), the rectangle around them.
    DrawTexturedTriangles { spritesheet: u64, frame: u64, triangles: Vec<[[f32; 2]; 3]>, bounds: [f32; 4], tint: Rgba },
    /// Saves the canvas as a PNG file once the frame is drawn.
    SaveCanvas { id: u64, full_path: PathBuf },
    /// Reads the pixels of the canvas once the frame is drawn (`APICA::GetCanvasPixelColor`).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    ReadCanvas { id: u64 },
}

impl RenderCommand {
    /// Commands that change the renderer's state (GPU resources, clear colour,
    /// active shader), as opposed to drawing: they must survive an application switch.
    pub const fn is_state_command(&self) -> bool {
        !matches!(
            self,
            Self::DrawSprite2D { .. }
                | Self::DrawTilemap { .. }
                | Self::DrawSpriteRegion { .. }
                | Self::DisplayText { .. }
                | Self::DrawShape(_)
                | Self::SetTarget(_)
                | Self::SetClip(_)
                | Self::ClearCanvas { .. }
                | Self::Screenshot { .. }
                | Self::DrawTexturedTriangles { .. }
                | Self::SaveCanvas { .. }
                | Self::ReadCanvas { .. }
        )
    }
}

/// Host-side state owned by one application, kept aside while it is paused.
#[derive(Debug)]
pub struct AppHostState {
    pub spritesheets: HashMap<u64, SpritesheetMeta>,
    /// Fonts loaded by the application, with their outlines unless they come from an
    /// image.
    pub fonts: HashMap<u64, Option<VectorFont>>,
    pub shaders: HashSet<u64>,
    /// `0` is the built-in shader.
    pub active_shader: u64,
    pub resizable: bool,
    pub clear_color: (u8, u8, u8),
    /// Seconds the application has run, its pauses excluded.
    pub elapsed_time: f64,
    pub camera: Camera,
    pub camera_setup: CameraSetup,
    pub blend_mode: ApicaBlendMode,
    /// Name of the application and its `version` spec.
    pub name: String,
    pub version: String,
    /// Sounds loaded by the application, with their length in seconds when it is known.
    pub sounds: HashMap<u64, Option<f64>>,
    /// Length of the music in seconds, `None` when it is not known.
    pub music_length: Option<f64>,
    /// Volume of every sound of the application (`APICA::SetMasterVolume`).
    pub master_volume: f64,
    /// Files the application opened.
    pub files: crate::host::files::AppFiles,
    /// Icon of the application (its `icon` spec), which it cannot change.
    pub icon: Option<String>,
    /// Canvases created by the application, with their size.
    pub canvases: HashMap<u64, (u32, u32)>,
    pub fullscreen: bool,
    pub cursor_visible: bool,
    pub particles: crate::host::particles::Particles,
    /// Named actions bound by the application.
    pub actions: crate::host::actions::Actions,
    /// What the application keeps of the features added in 0.14.0.
    pub extras: crate::host::extras::AppExtras,
}

impl Default for AppHostState {
    fn default() -> Self {
        Self {
            spritesheets: HashMap::new(),
            fonts: HashMap::new(),
            shaders: HashSet::new(),
            active_shader: BUILTIN_SHADER_ID,
            resizable: true,
            clear_color: DEFAULT_CLEAR_COLOR,
            elapsed_time: 0.0,
            camera: Camera::IDENTITY,
            camera_setup: CameraSetup::default(),
            blend_mode: ApicaBlendMode::default(),
            name: String::new(),
            version: String::new(),
            sounds: HashMap::new(),
            music_length: None,
            master_volume: 1.0,
            files: crate::host::files::AppFiles::default(),
            icon: None,
            canvases: HashMap::new(),
            fullscreen: false,
            cursor_visible: true,
            particles: Default::default(),
            actions: Default::default(),
            extras: Default::default(),
        }
    }
}

/// Audio of the current application, played by the windowed system. Volumes go from
/// 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub enum AudioCommand {
    /// The content of a sound file (WAV, Ogg Vorbis, MP3 or FLAC).
    LoadSound { id: u64, data: Arc<[u8]> },
    UnloadSound { id: u64 },
    /// Plays the sound once, over the other sounds, with its own pitch and pan unless
    /// they are given.
    PlaySound { id: u64, volume: f32, pitch: Option<f32>, pan: Option<f32> },
    /// Stops every play of the sound.
    StopSound { id: u64 },
    /// Speed of the next plays of the sound (1 unchanged, 2 an octave higher).
    SetSoundPitch { id: u64, pitch: f32 },
    /// Where the next plays of the sound are heard: -1 on the left, 1 on the right.
    SetSoundPan { id: u64, pan: f32 },
    /// Brings the volume of the music to `volume` over `seconds`.
    FadeMusic { volume: f32, seconds: f32 },
    /// Moves the music to `seconds` from its start.
    SeekMusic(f32),
    /// Plays the sound as the music, replacing the previous one.
    PlayMusic { id: u64, looping: bool, volume: f32 },
    StopMusic,
    PauseMusic,
    ResumeMusic,
    SetMusicVolume(f32),
    /// Volume multiplying every sound and the music.
    SetMasterVolume(f32),
    /// The current application is paused: its sounds stop and its music waits.
    SuspendApp,
    /// The application suspended last is resumed (the current one has closed and
    /// stopped its sounds): its music and volume come back.
    ResumeApp,
    /// Volume of the next plays of the sound.
    SetSoundVolume { id: u64, volume: f32 },
    /// Group whose volume the next plays of the sound follow.
    SetSoundGroup { id: u64, group: ApicaSoundGroup },
    SetGroupVolume { group: ApicaSoundGroup, volume: f32 },
    /// Plays the sound as the music, the previous music fading out while it fades in.
    CrossfadeMusic { id: u64, seconds: f32, looping: bool, volume: f32 },
    /// The music goes back to `start` when it reaches `end` (seconds), `end` being zero for
    /// its end.
    SetMusicLoop { start: f32, end: f32 },
    /// A sound made of a wave.
    PlayTone { frequency: f32, seconds: f32, wave: ApicaWave, volume: f32 },
    /// Effect on every sound and the music, `amount` from 0 to 1.
    SetAudioEffect { effect: ApicaAudioEffect, amount: f32 },
}

#[derive(Debug, Clone, Default)]
pub struct SpritesheetMeta {
    pub columns: u64,
    pub rows: u64,
    pub frames: u64,
    /// The image file, `None` for an image made by the application.
    pub path: Option<PathBuf>,
}
/// What the audio of the current application is doing, as `IsMusicPlaying`,
/// `GetMusicPosition` and `IsSoundPlaying` see it. The windowed system refreshes it
/// after each frame; without audio output it follows the commands.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioStatus {
    /// Whether a music is loaded (playing or paused).
    pub has_music: bool,
    pub music_playing: bool,
    /// Seconds from the start of the music.
    pub music_position: f64,
    /// Sounds being played.
    pub playing_sounds: HashSet<u64>,
    /// The last samples of the music heard, mono, for `APICA::GetMusicSpectrum`.
    pub music_samples: Vec<f32>,
    /// Samples per second of `music_samples`.
    pub sample_rate: u32,
}

/// A vibration asked by `APICA::VibrateGamepad`, replacing the one of the gamepad; a
/// strength or a duration of zero stops it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vibration {
    pub pad: u64,
    /// From 0 to 1.
    pub strength: f64,
    pub seconds: f64,
}

/// Buttons and axes of a gamepad (`APICA::IsGamepadButtonPressed`…).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GamepadState {
    pub connected: bool,
    /// Members of `APICA::GamepadButton`.
    pub buttons: HashMap<u64, KeyState>,
    /// Members of `APICA::GamepadAxis`, from -1 to 1 (0 to 1 for triggers).
    pub axes: HashMap<u64, f64>,
    /// Name given by the gamepad.
    pub name: String,
    /// Button pressed last during the frame.
    pub last_button: Option<u64>,
}
