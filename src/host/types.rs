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
}

impl RenderCommand {
    /// Commands that change the renderer's state (GPU resources, clear colour,
    /// active shader), as opposed to drawing: they must survive an application switch.
    pub const fn is_state_command(&self) -> bool {
        !matches!(self, Self::DrawSprite2D { .. } | Self::DisplayText { .. })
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