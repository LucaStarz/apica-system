mod apps;
mod audio;
mod drawing;
mod files;
mod images;
mod input;
mod window;

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use apica_common::constants::enums::ApicaMessageBoxKind;
use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use drawing::Shake;
use crate::host::{Host, WindowHost};
use crate::host::desktop::clipboard::{Clipboard, MemoryClipboard};
use crate::host::desktop::datetime::format_datetime;
use crate::host::desktop::distribuable::pick_distribuable_file;
use crate::host::desktop::settings::SystemSettings;
use crate::host::extras::AppExtras;
use crate::host::input::InputExtras;
use crate::host::input::actions::Actions;
use crate::host::random::Rng;
use crate::host::render::effects::Light;
use crate::host::render::font::VectorFont;
use crate::host::render::images::Picture;
use crate::host::render::particles::Particles;
use crate::host::storage::files::AppFiles;
use crate::host::types::{
    AudioCommand, AudioStatus, BUILTIN_SHADER_ID, Camera, CameraSetup, Clip, DEFAULT_CLEAR_COLOR,
    GamepadState, KeyState, LogLevel, NO_TINT, RenderCommand, Shape, SpritesheetMeta, Vibration,
};
use crate::host::window::WindowState;

/// Most canvases an application keeps at once.
pub const MAX_CANVASES: usize = 16;
/// Largest side of a canvas, in pixels.
pub const MAX_CANVAS_SIZE: u32 = 4096;

/// Shows a message to the user, `true` when they agree.
pub type MessageBox = Box<dyn FnMut(ApicaMessageBoxKind, &str, &str) -> bool>;
/// Shows a notification: its title, then its text.
pub type Notifier = Box<dyn FnMut(&str, &str)>;

pub struct HeadlessHost {
    pub logs: Vec<(LogLevel, String)>,
    pub quit_requested: bool,
    pub requested_next_app: Option<String>,
    pub current_app_dir: PathBuf,
    /// Name of the current application.
    pub app_name: String,
    /// `version` spec of the current application.
    pub app_version: String,
    /// Applications paused under the current one: they cannot be uninstalled.
    pub paused_apps: Vec<String>,
    /// Directory holding the applications, where distribuables are installed.
    pub apps_dir: PathBuf,
    /// Asks the user for an `.apd` file (the system file manager by default).
    pub distribuable_picker: Box<dyn FnMut() -> Option<PathBuf>>,
    pub window_title: String,
    pub window_size: (u32, u32),
    pub logical_size: (u32, u32),
    pub resizable: bool,
    pub settings: SystemSettings,
    /// Where `settings` is saved after each change; `None` keeps it in memory only.
    pub settings_path: Option<PathBuf>,
    pub delta_time: f64,
    /// Seconds the current application has run (see `begin_frame`).
    pub elapsed_time: f64,
    /// Frames per second measured over the last full second, `None` before.
    fps: Option<f64>,
    /// Frames and seconds counted since the last FPS measure.
    fps_window: (u32, f64),
    pub keys: HashMap<u64, KeyState>,
    /// Members of `APICA::MouseButton`, like `keys`.
    pub mouse_buttons: HashMap<u64, KeyState>,
    /// Cursor position in logical coordinates.
    pub mouse_position: (f64, f64),
    /// `mouse_position` at the end of the last frame.
    previous_mouse_position: (f64, f64),
    /// Wheel movement accumulated during the current frame.
    pub mouse_wheel: f64,
    pub rng: Rng,
    pub spritesheets: HashMap<u64, SpritesheetMeta>,
    /// Fonts loaded by the current application (ids from `alloc_id`).
    pub fonts: HashMap<u64, Option<VectorFont>>,
    /// Shaders loaded by the current application (ids from `alloc_id`).
    pub shaders: HashSet<u64>,
    /// Shader selected by `UseShader`, `BUILTIN_SHADER_ID` by default.
    pub active_shader: u64,
    /// Camera set by `SetCamera`, `Camera::IDENTITY` without one.
    pub camera: Camera,
    /// What `camera` was computed from (`SetCamera`, `SetCameraRotation`…).
    pub camera_setup: CameraSetup,
    pub blend_mode: ApicaBlendMode,
    /// Clips in place, each inside the previous one.
    clips: Vec<Clip>,
    /// Clips of the screen while the draws go to a canvas.
    screen_clips: Vec<Clip>,
    pub clear_color: (u8, u8, u8),
    pub render_commands: Vec<RenderCommand>,
    /// Sounds loaded by the current application (ids from `alloc_id`), with their length
    /// in seconds when it is known.
    pub sounds: HashMap<u64, Option<f64>>,
    /// Length of the last music played, in seconds.
    music_length: Option<f64>,
    /// Volume of every sound of the current application, from 0 to 1.
    pub master_volume: f64,
    pub audio_commands: Vec<AudioCommand>,
    /// Shake started by `APICA::ShakeCamera`, `None` when the screen is still.
    shake: Option<Shake>,
    /// Files opened by the current application.
    pub files: AppFiles,
    /// Icon of the current application (its `icon` spec), protected from its writes.
    pub app_icon: Option<String>,
    /// Characters typed during the current frame, not read yet.
    pub typed_chars: VecDeque<char>,
    /// Key pressed last during the current frame.
    pub last_key_pressed: Option<u64>,
    /// What the keys type on the keyboard of the user, learned as they are pressed.
    pub key_labels: HashMap<u64, char>,
    /// Gamepads, by number (`APICA::MAX_GAMEPADS` at most).
    pub gamepads: Vec<GamepadState>,
    /// Vibrations asked during the current frame.
    pub vibrations: Vec<Vibration>,
    /// Whether the current application made a gamepad vibrate.
    has_vibrated: bool,
    /// Whether the window receives the keyboard.
    pub focused: bool,
    pub fullscreen: bool,
    pub cursor_visible: bool,
    /// The memory of the runtime until the windowed system gives the desktop's.
    pub clipboard: Box<dyn Clipboard>,
    pub audio_status: AudioStatus,
    /// Canvases of the current application, with their size.
    pub canvases: HashMap<u64, (u32, u32)>,
    /// Canvas the draws go to, `None` for the screen.
    canvas_target: Option<u64>,
    pub particles: Particles,
    pub actions: Actions,
    /// The window as the windowed system reports it, and what is asked of it.
    pub window: WindowState,
    /// What the host follows of the keyboard and mouse beyond their state.
    pub input: InputExtras,
    /// What the current application keeps of the features added in 0.14.0.
    pub extras: AppExtras,
    /// Images of the spritesheets, read on first use (`APICA::GetPixelColor`).
    pictures: HashMap<u64, Arc<Picture>>,
    /// Canvas the lights are drawn on, with its size.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    light_canvas: Option<(u64, (u32, u32))>,
    /// Canvases whose pixels the renderer reads after each frame, and those it read.
    pub watched_canvases: HashSet<u64>,
    pub canvas_pixels: HashMap<u64, Arc<Picture>>,
    /// Shows a message to the user (`APICA::MessageBox`), `true` when they agree.
    pub message_box: MessageBox,
    /// Shows a notification of the desktop (`APICA::ShowNotification`).
    pub notifier: Notifier,
    /// Seconds of the frame before the time scale of the application.
    real_delta_time: f64,
    next_resource_id: u64,
    start_instant: Instant,
    log_writer: Option<BufWriter<File>>,
}

impl Default for HeadlessHost {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadlessHost {
    pub fn new() -> Self {
        Self {
            logs: Vec::new(),
            quit_requested: false,
            requested_next_app: None,
            current_app_dir: PathBuf::new(),
            app_name: String::new(),
            app_version: String::new(),
            paused_apps: Vec::new(),
            apps_dir: PathBuf::new(),
            distribuable_picker: Box::new(pick_distribuable_file),
            window_title: String::from("Apica"),
            window_size: (800, 600),
            logical_size: (800, 600),
            resizable: true,
            settings: SystemSettings::default(),
            settings_path: None,
            delta_time: 1.0 / 60.0,
            elapsed_time: 0.0,
            fps: None,
            fps_window: (0, 0.0),
            keys: HashMap::new(),
            mouse_buttons: HashMap::new(),
            mouse_position: (0.0, 0.0),
            previous_mouse_position: (0.0, 0.0),
            mouse_wheel: 0.0,
            rng: Rng::from_entropy(),
            spritesheets: HashMap::new(),
            fonts: HashMap::new(),
            shaders: HashSet::new(),
            active_shader: BUILTIN_SHADER_ID,
            camera: Camera::IDENTITY,
            camera_setup: CameraSetup::default(),
            blend_mode: ApicaBlendMode::default(),
            clips: Vec::new(),
            screen_clips: Vec::new(),
            clear_color: DEFAULT_CLEAR_COLOR,
            render_commands: Vec::new(),
            sounds: HashMap::new(),
            music_length: None,
            master_volume: 1.0,
            audio_commands: Vec::new(),
            shake: None,
            files: AppFiles::default(),
            app_icon: None,
            typed_chars: VecDeque::new(),
            last_key_pressed: None,
            key_labels: HashMap::new(),
            gamepads: Vec::new(),
            vibrations: Vec::new(),
            has_vibrated: false,
            focused: true,
            fullscreen: false,
            cursor_visible: true,
            clipboard: Box::new(MemoryClipboard::default()),
            audio_status: AudioStatus::default(),
            canvases: HashMap::new(),
            canvas_target: None,
            particles: Particles::default(),
            actions: Actions::default(),
            window: WindowState::default(),
            input: InputExtras::default(),
            extras: AppExtras::default(),
            pictures: HashMap::new(),
            light_canvas: None,
            watched_canvases: HashSet::new(),
            canvas_pixels: HashMap::new(),
            // Without a desktop: every question is accepted, the notifications are dropped.
            message_box: Box::new(|_, _, _| true),
            notifier: Box::new(|_, _| {}),
            real_delta_time: 1.0 / 60.0,
            next_resource_id: 1,
            start_instant: Instant::now(),
            log_writer: None,
        }
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_resource_id;
        self.next_resource_id += 1;
        id
    }

    /// Starts a frame that follows the previous one by `delta_time` seconds.
    pub fn begin_frame(&mut self, real_delta_time: f64) {
        self.real_delta_time = real_delta_time;
        // The time of the application goes at its own speed.
        let delta_time = real_delta_time * self.extras.time_scale;
        self.delta_time = delta_time;
        self.elapsed_time += delta_time;
        self.input.begin_frame(real_delta_time, &self.keys);
        self.extras.effects.advance(delta_time);
        self.extras.effects.lights.clear();
        let (frames, seconds) = &mut self.fps_window;
        *frames += 1;
        *seconds += real_delta_time;
        if *seconds >= 1.0 {
            self.fps = Some(f64::from(*frames) / *seconds);
            self.fps_window = (0, 0.0);
        }
        self.update_shake(delta_time);
        self.particles.advance(delta_time);
        // Every frame starts on the whole screen.
        self.canvas_target = None;
        self.clips.clear();
        self.screen_clips.clear();
    }

    /// Draws what covers the whole screen once the application has drawn its frame: the
    /// lights, then the colour of a flash or a fade.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn finish_frame(&mut self) {
        let lighting = self.extras.effects.ambient;
        let overlay = self.extras.effects.overlay_color();
        if lighting.is_none() && overlay.is_none() {
            return;
        }
        let screen = self.get_renderer_size();
        // On the screen, without camera, clip or tint.
        if self.canvas_target.take().is_some() {
            self.render_commands.push(RenderCommand::SetTarget(None));
        }
        self.clips.clear();
        self.screen_clips.clear();
        self.render_commands.push(RenderCommand::SetClip(None));
        self.render_commands.push(RenderCommand::SetCamera(Camera::IDENTITY));
        self.render_commands.push(RenderCommand::SetGlobalTint(NO_TINT));
        let (width, height) = (screen.0 as f32, screen.1 as f32);
        if let Some(ambient) = lighting {
            let canvas = match self.light_canvas {
                Some((id, size)) if size == screen => id,
                previous => {
                    if let Some((id, _)) = previous {
                        self.render_commands.push(RenderCommand::UnloadCanvas { id });
                    }
                    let id = self.alloc_id();
                    self.render_commands.push(RenderCommand::CreateCanvas { id, width: screen.0, height: screen.1 });
                    self.light_canvas = Some((id, screen));
                    id
                }
            };
            self.render_commands.push(RenderCommand::ClearCanvas { id: canvas, color: (ambient.0, ambient.1, ambient.2, 255) });
            self.render_commands.push(RenderCommand::SetTarget(Some(canvas)));
            self.render_commands.push(RenderCommand::SetBlendMode(ApicaBlendMode::Additive));
            for light in std::mem::take(&mut self.extras.effects.lights) {
                let Light { x, y, radius, color } = light;
                let edge = (color.0, color.1, color.2, 0);
                for shape in crate::host::render::drawing::gradient_disc((x, y), radius, color, edge) {
                    self.render_commands.push(RenderCommand::DrawShape(shape));
                }
            }
            self.render_commands.push(RenderCommand::SetTarget(None));
            self.render_commands.push(RenderCommand::SetBlendMode(ApicaBlendMode::Multiply));
            self.render_commands.push(RenderCommand::DrawSprite2D {
                spritesheet: canvas,
                frame: 0,
                x: 0.0,
                y: 0.0,
                size: Some((width, height)),
                angle: 0.0,
                flip_x: false,
                flip_y: false,
                tint: NO_TINT,
            });
        }
        if let Some(color) = overlay {
            self.render_commands.push(RenderCommand::SetBlendMode(ApicaBlendMode::Alpha));
            let cover = Shape::boxed(crate::host::types::ShapeKind::Rectangle, 0.0, 0.0, width, height, color);
            self.render_commands.push(RenderCommand::DrawShape(cover));
        }
        // The state of the application comes back for the next frame.
        self.render_commands.push(RenderCommand::SetBlendMode(self.blend_mode));
        self.render_commands.push(RenderCommand::SetCamera(self.camera));
        self.render_commands.push(RenderCommand::SetGlobalTint(self.extras.effects.global_tint));
    }
}

impl Host for HeadlessHost {
    fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    fn get_delta_time(&self) -> f64 {
        self.delta_time
    }

    fn get_elapsed_time(&self) -> f64 {
        self.elapsed_time
    }

    fn get_fps(&self) -> u64 {
        // Before the first full second, the rate of the last frame.
        let fps = self.fps.unwrap_or_else(|| {
            if self.delta_time > 0.0 { 1.0 / self.delta_time } else { 0.0 }
        });
        fps.round() as u64
    }

    fn get_formatted_datetime(&self, timestamp: u64, format: &str) -> Result<String, String> {
        format_datetime(timestamp, format, self.settings.hour_format)
    }

    fn get_actual_formatted_datetime(&self, format: &str) -> Result<String, String> {
        let ts = self.get_actual_milli_timestamp();
        self.get_formatted_datetime(ts, format)
    }

    fn get_actual_milli_timestamp(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or_else(|_| self.start_instant.elapsed().as_millis() as u64)
    }

    fn alloc_id(&mut self) -> u64 {
        HeadlessHost::alloc_id(self)
    }

    fn app_extras(&self) -> &AppExtras {
        &self.extras
    }

    fn app_extras_mut(&mut self) -> &mut AppExtras {
        &mut self.extras
    }
}
