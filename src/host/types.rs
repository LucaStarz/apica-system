use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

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

/// Outline of a shape drawn by the `Draw…At` shape builtins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
}

/// A coloured shape: the rectangle or the ellipse inscribed in the box at `(x, y)` of
/// size `width` x `height`, turned by `angle` radians around the box's centre.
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
    pub color: (u8, u8, u8),
}

impl Shape {
    /// Axis-aligned shape filling the box at `(x, y)`.
    pub const fn boxed(kind: ShapeKind, x: f32, y: f32, width: f32, height: f32, color: (u8, u8, u8)) -> Self {
        Self { kind, x, y, width, height, angle: 0.0, outline: None, color }
    }

    /// Ellipse of radii `rx` and `ry` centred on `(cx, cy)`.
    pub const fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, color: (u8, u8, u8)) -> Self {
        Self::boxed(ShapeKind::Ellipse, cx - rx, cy - ry, 2.0 * rx, 2.0 * ry, color)
    }

    /// Segment from `(x1, y1)` to `(x2, y2)`: a rectangle `thickness` wide, turned
    /// along the segment.
    pub fn line(x1: f32, y1: f32, x2: f32, y2: f32, thickness: f32, color: (u8, u8, u8)) -> Self {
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
    },
    LoadFont {
        id: u64,
        full_path: PathBuf,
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
    /// Shapes are always drawn with the built-in shape shader.
    DrawShape(Shape),
}

impl RenderCommand {
    /// Commands that change the renderer's state (GPU resources, clear colour,
    /// active shader), as opposed to drawing: they must survive an application switch.
    pub const fn is_state_command(&self) -> bool {
        !matches!(self, Self::DrawSprite2D { .. } | Self::DisplayText { .. } | Self::DrawShape(_))
    }
}

/// Host-side state owned by one application, kept aside while it is paused.
#[derive(Debug, Clone)]
pub struct AppHostState {
    pub spritesheets: HashMap<u64, SpritesheetMeta>,
    pub fonts: HashSet<u64>,
    pub shaders: HashSet<u64>,
    /// `0` is the built-in shader.
    pub active_shader: u64,
    pub resizable: bool,
    pub clear_color: (u8, u8, u8),
}

impl Default for AppHostState {
    fn default() -> Self {
        Self {
            spritesheets: HashMap::new(),
            fonts: HashSet::new(),
            shaders: HashSet::new(),
            active_shader: BUILTIN_SHADER_ID,
            resizable: true,
            clear_color: DEFAULT_CLEAR_COLOR,
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SpritesheetMeta {
    pub columns: u64,
    pub rows: u64,
    pub frames: u64,
}