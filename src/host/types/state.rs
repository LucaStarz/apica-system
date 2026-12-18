//! What an application keeps while it is paused.

use std::collections::{HashMap, HashSet};
use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use crate::host::render::font::VectorFont;
use super::{BUILTIN_SHADER_ID, DEFAULT_CLEAR_COLOR, SpritesheetMeta};
use super::camera::{Camera, CameraSetup};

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
    pub files: crate::host::storage::files::AppFiles,
    /// Icon of the application (its `icon` spec), which it cannot change.
    pub icon: Option<String>,
    /// Canvases created by the application, with their size.
    pub canvases: HashMap<u64, (u32, u32)>,
    pub fullscreen: bool,
    pub cursor_visible: bool,
    pub particles: crate::host::render::particles::Particles,
    /// Named actions bound by the application.
    pub actions: crate::host::input::actions::Actions,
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
            files: crate::host::storage::files::AppFiles::default(),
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
