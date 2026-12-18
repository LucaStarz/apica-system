mod camera;
mod commands;
mod input;
mod shapes;
mod state;

use std::collections::HashSet;
use std::path::PathBuf;
pub use apica_common::operations::builtins::functions::Rgba;

pub use camera::{Camera, CameraSetup, Clip};
pub use commands::{AudioCommand, RenderCommand};
pub use input::{GamepadState, KeyState, Vibration};
pub use shapes::{Gradient, Shape, ShapeKind};
pub use state::AppHostState;

/// Shader id of the built-in shader, always available to `UseShader`.
pub const BUILTIN_SHADER_ID: u64 = 0;

/// Clear colour of an application that never called `SetWindowClearColor`.
pub const DEFAULT_CLEAR_COLOR: (u8, u8, u8) = (20, 20, 26);
pub const DEFAULT_HOUR_FORMAT: u64 = apica_common::constants::system::hour_format::ApicaHourFormat::H24 as u64;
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

/// Opaque white: a sprite tinted with it is unchanged.
pub const NO_TINT: Rgba = (255, 255, 255, 255);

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
