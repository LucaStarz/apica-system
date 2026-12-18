use crate::host::paths::{is_safe_asset_path, is_valid_app_name};
use crate::host::clipboard::{Clipboard, MemoryClipboard};
use crate::host::types::{
    AppHostState, AudioCommand, AudioStatus, GamepadState, BUILTIN_SHADER_ID, Camera, CameraSetup, Clip, DEFAULT_CLEAR_COLOR, KeyState, LogLevel, NO_TINT, RenderCommand, Rgba,
    Shape, SpritesheetMeta, Vibration,
};
use crate::host::Host;
use crate::host::effects::Light;
use crate::host::extras::AppExtras;
use crate::host::images::Picture;
use crate::host::input::InputExtras;
use crate::host::particles::DrawnParticle;
use crate::host::ui::{UiDraw, UiInput, Widget, WidgetResult};
use crate::host::window::WindowState;
use apica_common::constants::enums::ApicaMessageBoxKind;
use apica_common::constants::mouse_buttons::ApicaMouseButton;
use crate::host::files::{self, AppFiles};
use crate::host::font::{VectorFont, is_vector_font_path};
use apica_common::constants::blend_mode::ApicaBlendMode;
use apica_common::constants::file_mode::ApicaFileMode;
use apica_common::constants::gamepad::MAX_GAMEPADS;
use apica_common::constants::keys::ApicaKey;
use crate::host::actions::Actions;
use crate::host::particles::{ParticleSettings, Particles};
use crate::host::random::Rng;
use crate::host::distribuable::{install_distribuable, pick_distribuable_file};
use crate::host::datetime::format_datetime;
use crate::host::apps::{app_paths, app_specs, launchable_apps, uninstall_app};
use crate::vm::specs::AppSpecs;
use crate::host::settings::{SystemSettings, format_birthday, is_valid_language, parse_birthday};
use apica_common::constants::hour_format::ApicaHourFormat;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Most canvases an application keeps at once.
pub const MAX_CANVASES: usize = 16;
/// Largest side of a canvas, in pixels.
pub const MAX_CANVAS_SIZE: u32 = 4096;

fn unknown_canvas(id: u64) -> String {
    format!("Unknown canvas `{id}`: create it with `APICA::CreateCanvas`")
}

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

/// A screen shake: random moves of at most `intensity` logical pixels, fading out over
/// `duration` seconds.
#[derive(Debug, Clone, Copy)]
struct Shake {
    intensity: f64,
    duration: f64,
    remaining: f64,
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

    /// Loads the settings saved at `path` (the defaults if there are none) and saves
    /// every later change there.
    pub fn use_settings_file(&mut self, path: PathBuf) {
        self.settings = SystemSettings::load(&path);
        self.settings_path = Some(path);
    }

    fn save_settings(&mut self) {
        let Some(path) = &self.settings_path else {
            return;
        };
        if let Err(err) = self.settings.save(path) {
            let message = format!("Failed to save the settings to `{}`: {err}", path.display());
            self.log(LogLevel::Warning, &message, true);
        }
    }

    /// Registers a spritesheet of the current application loaded from `full_path`.
    fn register_spritesheet(&mut self, full_path: PathBuf, columns: u64, rows: u64) -> u64 {
        let id = self.alloc_id();
        self.spritesheets.insert(
            id,
            SpritesheetMeta {
                columns,
                rows,
                frames: columns.saturating_mul(rows),
                path: Some(full_path.clone()),
            },
        );
        self.render_commands.push(RenderCommand::LoadSpritesheet2D {
            id,
            full_path,
            columns,
            rows,
        });
        id
    }

    pub fn alloc_id(&mut self) -> u64 {
        let id = self.next_resource_id;
        self.next_resource_id += 1;
        id
    }

    pub fn reset_for_app_switch(&mut self, app_dir: PathBuf, log_file_path: Option<&Path>) {
        self.quit_requested = false;
        self.requested_next_app = None;
        self.current_app_dir = app_dir;
        // Draw commands of the previous application are dropped. State commands
        // (resource loads and unloads, clear colour, active shader) are kept: the
        // renderer must stay in sync with the host.
        self.render_commands.retain(RenderCommand::is_state_command);
        if let Some(writer) = &mut self.log_writer {
            let _ = writer.flush();
        }
        self.log_writer = log_file_path.and_then(|p| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .ok()
                .map(BufWriter::new)
        });
    }

    /// Detaches the resources and window state of the current application (it is
    /// being paused) and gives the next one a fresh default state.
    pub fn take_app_state(&mut self) -> AppHostState {
        let state = AppHostState {
            spritesheets: std::mem::take(&mut self.spritesheets),
            fonts: std::mem::take(&mut self.fonts),
            shaders: std::mem::take(&mut self.shaders),
            active_shader: self.active_shader,
            resizable: self.resizable,
            clear_color: self.clear_color,
            elapsed_time: self.elapsed_time,
            camera: self.camera,
            camera_setup: self.camera_setup,
            blend_mode: self.blend_mode,
            name: std::mem::take(&mut self.app_name),
            version: std::mem::take(&mut self.app_version),
            sounds: std::mem::take(&mut self.sounds),
            music_length: self.music_length,
            master_volume: self.master_volume,
            files: std::mem::take(&mut self.files),
            icon: self.app_icon.take(),
            canvases: std::mem::take(&mut self.canvases),
            fullscreen: self.fullscreen,
            cursor_visible: self.cursor_visible,
            particles: std::mem::take(&mut self.particles),
            actions: std::mem::take(&mut self.actions),
            extras: std::mem::take(&mut self.extras),
        };
        self.audio_commands.push(AudioCommand::SuspendApp);
        self.stop_shake();
        self.stop_vibrations();
        self.apply_app_state(AppHostState::default());
        state
    }

    /// Reattaches the state of a resumed application.
    pub fn restore_app_state(&mut self, state: AppHostState) {
        self.apply_app_state(state);
        self.audio_commands.push(AudioCommand::ResumeApp);
    }

    fn apply_app_state(&mut self, state: AppHostState) {
        self.spritesheets = state.spritesheets;
        self.fonts = state.fonts;
        self.shaders = state.shaders;
        self.select_shader(state.active_shader);
        self.resizable = state.resizable;
        self.elapsed_time = state.elapsed_time;
        self.camera_setup = state.camera_setup;
        self.set_camera(state.camera);
        self.set_blend_mode(state.blend_mode);
        self.clips.clear();
        self.screen_clips.clear();
        self.app_name = state.name;
        self.app_version = state.version;
        self.sounds = state.sounds;
        self.music_length = state.music_length;
        self.master_volume = state.master_volume;
        self.files = state.files;
        self.app_icon = state.icon;
        self.canvases = state.canvases;
        self.canvas_target = None;
        self.fullscreen = state.fullscreen;
        self.cursor_visible = state.cursor_visible;
        self.particles = state.particles;
        self.actions = state.actions;
        self.extras = state.extras;
        self.render_commands.push(RenderCommand::SetGlobalTint(self.extras.effects.global_tint));
        self.typed_chars.clear();
        self.last_key_pressed = None;
        self.audio_status = AudioStatus::default();
        self.set_window_clear_color(state.clear_color.0, state.clear_color.1, state.clear_color.2);
    }

    /// Unloads every resource of the current application (it is closing).
    pub fn release_app_resources(&mut self) {
        let mut sheets: Vec<u64> = self.spritesheets.drain().map(|(id, _)| id).collect();
        sheets.sort_unstable();
        for id in sheets {
            self.render_commands
                .push(RenderCommand::UnloadSpritesheet2D { id });
        }
        let mut fonts: Vec<u64> = self.fonts.drain().map(|(id, _)| id).collect();
        fonts.sort_unstable();
        for id in fonts {
            self.render_commands.push(RenderCommand::UnloadFont { id });
        }
        let mut shaders: Vec<u64> = self.shaders.drain().collect();
        shaders.sort_unstable();
        for id in shaders {
            self.render_commands.push(RenderCommand::UnloadShader { id });
        }
        self.select_shader(BUILTIN_SHADER_ID);
        self.camera_setup = CameraSetup::default();
        self.set_camera(Camera::IDENTITY);
        self.set_blend_mode(ApicaBlendMode::default());
        self.clips.clear();
        self.screen_clips.clear();
        self.stop_shake();
        self.stop_vibrations();

        self.audio_commands.push(AudioCommand::StopMusic);
        let mut sounds: Vec<u64> = self.sounds.drain().map(|(id, _)| id).collect();
        sounds.sort_unstable();
        for id in sounds {
            self.audio_commands.push(AudioCommand::UnloadSound { id });
        }
        self.master_volume = 1.0;
        // Dropping the files closes them.
        self.files.open.clear();
        self.app_icon = None;
        self.app_name.clear();
        self.app_version.clear();
        let mut canvases: Vec<u64> = self.canvases.drain().map(|(id, _)| id).collect();
        canvases.sort_unstable();
        for id in canvases {
            self.render_commands.push(RenderCommand::UnloadCanvas { id });
        }
        self.canvas_target = None;
        self.fullscreen = false;
        self.cursor_visible = true;
        self.particles = Particles::default();
        self.actions = Actions::default();
        self.audio_status = AudioStatus::default();
        let mut images: Vec<u64> = self.extras.images.drain().map(|(id, _)| id).collect();
        images.sort_unstable();
        for id in images {
            self.render_commands.push(RenderCommand::UnloadSpritesheet2D { id });
        }
        self.extras = AppExtras::default();
        self.render_commands.push(RenderCommand::SetGlobalTint(NO_TINT));
        self.pictures.clear();
        self.watched_canvases.clear();
        self.canvas_pixels.clear();
    }

    /// Where `path` leads in the directory of the current application.
    fn app_file(&self, path: &str, allow_root: bool) -> Result<PathBuf, String> {
        files::resolve(&self.current_app_dir, path, allow_root)
    }

    /// Like `app_file`, for a file the application changes: never its bytecode, a
    /// distribuable or its icon.
    fn writable_app_file(&self, path: &str) -> Result<PathBuf, String> {
        let full = self.app_file(path, false)?;
        if files::is_protected(&self.current_app_dir, &full, self.app_icon.as_deref()) {
            return Err(format!("`{path}` is a protected file of the application: it cannot be changed"));
        }
        Ok(full)
    }

    fn open_file_mut(&mut self, id: u64) -> Result<&mut files::OpenFile, String> {
        self.files
            .open
            .get_mut(&id)
            .ok_or_else(|| format!("Unknown file `{id}`: open it with `APICA::OpenFile`"))
    }

    fn stop_shake(&mut self) {
        if self.shake.take().is_some() {
            self.render_commands.push(RenderCommand::SetShake { x: 0.0, y: 0.0 });
        }
    }

    /// Stops the gamepads the current application made vibrate.
    fn stop_vibrations(&mut self) {
        self.vibrations.clear();
        if std::mem::take(&mut self.has_vibrated) {
            self.vibrations
                .extend((0..MAX_GAMEPADS).map(|pad| Vibration { pad, strength: 0.0, seconds: 0.0 }));
        }
    }

    #[cfg(feature = "gui")]
    pub fn take_vibrations(&mut self) -> Vec<Vibration> {
        std::mem::take(&mut self.vibrations)
    }

    /// Forgets the last position of the cursor: it did not move to where it is (it
    /// entered the window, or the logical coordinates changed).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn reset_mouse_delta(&mut self) {
        self.previous_mouse_position = self.mouse_position;
    }

    /// Tells the renderer which clip is in place.
    fn sync_clip(&mut self) {
        self.render_commands.push(RenderCommand::SetClip(self.clips.last().copied()));
    }

    /// Moves the screen for this frame while a shake lasts.
    fn update_shake(&mut self, delta_time: f64) {
        let Some(shake) = &mut self.shake else {
            return;
        };
        shake.remaining -= delta_time;
        if shake.remaining <= 0.0 {
            self.stop_shake();
            return;
        }
        let amplitude = shake.intensity * shake.remaining / shake.duration;
        let x = (self.rng.unit_f64() * 2.0 - 1.0) * amplitude;
        let y = (self.rng.unit_f64() * 2.0 - 1.0) * amplitude;
        self.render_commands.push(RenderCommand::SetShake { x: x as f32, y: y as f32 });
    }

    #[cfg(feature = "gui")]
    pub fn take_audio_commands(&mut self) -> Vec<AudioCommand> {
        std::mem::take(&mut self.audio_commands)
    }

    fn select_shader(&mut self, id: u64) {
        self.active_shader = id;
        self.render_commands
            .push(RenderCommand::UseShader { shader: id });
    }

    /// Source of one shader stage, read from the application directory.
    fn read_shader_source(&self, path: &str) -> Result<String, String> {
        if !is_safe_asset_path(path) {
            return Err(format!("Invalid or unsafe shader path `{path}`"));
        }
        fs::read_to_string(self.current_app_dir.join(path))
            .map_err(|e| format!("Failed to read shader `{path}`: {e}"))
    }

    pub fn flush_logs(&mut self) {
        if let Some(writer) = &mut self.log_writer {
            let _ = writer.flush();
        }
    }

    #[inline]
    pub fn has_log_writer(&self) -> bool {
        self.log_writer.is_some()
    }

    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn push_key_event(&mut self, key_code: u64, is_pressed: bool) {
        let state = self.keys.entry(key_code).or_default();
        // A key held down repeats its press event.
        if is_pressed && !state.pressed {
            self.last_key_pressed = Some(key_code);
        }
        if is_pressed {
            self.input.key_pressed(key_code, state.pressed);
        }
        state.update(is_pressed);
    }

    /// Remembers what a key types without modifiers (`APICA::GetKeyName`). Only the
    /// letters of a QWERTY keyboard move from one layout to another in a way worth
    /// showing: the other keys keep the name of `ApicaKey`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn learn_key_label(&mut self, key_code: u64, label: &str) {
        let is_letter = ApicaKey::from_u64(key_code).is_some_and(|key| key.letter().is_some());
        let mut chars = label.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && is_letter && c.is_ascii_graphic()
        {
            self.key_labels.insert(key_code, c.to_ascii_uppercase());
        }
    }

    /// `button` is a member of `APICA::MouseButton`.
    #[cfg(feature = "gui")]
    pub fn push_mouse_button_event(&mut self, button: u64, is_pressed: bool) {
        if is_pressed {
            self.input.button_pressed(button, self.mouse_position);
        }
        self.mouse_buttons.entry(button).or_default().update(is_pressed);
    }

    /// A character typed by the user, given to `APICA::GetCharPressed`; control
    /// characters are left out.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn push_typed_char(&mut self, c: char) {
        /// More characters in one frame are typed too fast to matter.
        const MAX_TYPED_CHARS: usize = 64;
        if !c.is_control() && self.typed_chars.len() < MAX_TYPED_CHARS {
            self.typed_chars.push_back(c);
            self.input.typed_text.push(c);
        }
    }

    /// The state of gamepad `pad`, created when needed.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn gamepad_mut(&mut self, pad: usize) -> &mut GamepadState {
        if self.gamepads.len() <= pad {
            self.gamepads.resize_with(pad + 1, GamepadState::default);
        }
        &mut self.gamepads[pad]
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

    pub fn end_frame_inputs(&mut self) {
        let pads = self.gamepads.iter_mut().flat_map(|pad| pad.buttons.values_mut());
        for state in self.keys.values_mut().chain(self.mouse_buttons.values_mut()).chain(pads) {
            state.just_pressed = false;
            state.just_released = false;
        }
        self.mouse_wheel = 0.0;
        self.previous_mouse_position = self.mouse_position;
        self.typed_chars.clear();
        self.last_key_pressed = None;
        self.input.end_frame();
        for pad in &mut self.gamepads {
            pad.last_button = None;
        }
    }

    /// The commands of the frame, the effects on the whole screen at their end.
    #[cfg(feature = "gui")]
    pub fn take_render_commands(&mut self) -> Vec<RenderCommand> {
        self.finish_frame();
        for &id in &self.watched_canvases {
            self.render_commands.push(RenderCommand::ReadCanvas { id });
        }
        std::mem::take(&mut self.render_commands)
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
                for shape in crate::host::drawing::gradient_disc((x, y), radius, color, edge) {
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

    /// The widget drawn on the screen, and what the user did with it.
    pub fn run_widget(&mut self, widget: Widget) -> Result<WidgetResult, String> {
        let left = ApicaMouseButton::Left as u64;
        let left_state = self.mouse_buttons.get(&left).copied().unwrap_or_default();
        let key = |key: ApicaKey| self.input.is_key_repeated(key as u64, self.keys.get(&(key as u64)));
        let screen = self.get_renderer_size();
        let input = UiInput {
            mouse: self.mouse_position,
            press: self.input.drag_start,
            left_pressed: left_state.pressed,
            left_just_pressed: left_state.just_pressed,
            left_just_released: left_state.just_released,
            wheel: self.mouse_wheel,
            typed: self.input.typed_text.clone(),
            erase: key(ApicaKey::Backspace),
            leave: key(ApicaKey::Enter) || key(ApicaKey::Escape),
            delta_time: self.real_delta_time,
            clock: self.elapsed_time,
            screen: (f64::from(screen.0), f64::from(screen.1)),
        };
        let mut draws = Vec::new();
        let result = self.extras.ui.run(widget, &input, &mut draws)?;
        let camera = self.camera;
        if camera != Camera::IDENTITY {
            self.render_commands.push(RenderCommand::SetCamera(Camera::IDENTITY));
        }
        for draw in draws {
            match draw {
                UiDraw::Shape(shape) => self.render_commands.push(RenderCommand::DrawShape(shape)),
                UiDraw::Text { text, x, y, color } => self.render_commands.push(RenderCommand::DisplayText {
                    font: crate::host::BUILTIN_FONT_ID,
                    text,
                    x: x as f32,
                    y: y as f32,
                    size: crate::host::ui::TEXT_SIZE as f32,
                    color,
                    angle: 0.0,
                }),
                // On the screen: the camera does not move it.
                UiDraw::BeginClip([x, y, width, height]) => {
                    let clip = Clip { x, y, width, height };
                    self.clips.push(self.clips.last().map_or(clip, |outer| clip.intersect(*outer)));
                    self.sync_clip();
                }
                UiDraw::EndClip => self.end_clip(),
            }
        }
        if camera != Camera::IDENTITY {
            self.render_commands.push(RenderCommand::SetCamera(camera));
        }
        Ok(result)
    }

    /// The image of the spritesheet `id`: one the application made, or its file read on first
    /// use. `None` for an unknown spritesheet or an image that cannot be read.
    pub fn picture(&mut self, id: u64) -> Option<Arc<Picture>> {
        if let Some(image) = self.extras.images.get(&id) {
            return Some(Arc::new(image.clone()));
        }
        if let Some(picture) = self.pictures.get(&id) {
            return Some(picture.clone());
        }
        let path = self.spritesheets.get(&id)?.path.clone()?;
        let picture = Arc::new(Picture::open(&path).ok()?);
        self.pictures.insert(id, picture.clone());
        Some(picture)
    }
}

impl Host for HeadlessHost {
    fn log(&mut self, level: LogLevel, message: &str, newline: bool) {
        let mut text = message.to_string();
        if newline {
            text.push('\n');
        }
        let color = match level {
            LogLevel::Info => "\x1b[37m",
            LogLevel::Success => "\x1b[32m",
            LogLevel::Warning => "\x1b[33m",
            LogLevel::Error => "\x1b[31m",
        };

        if let Some(writer) = &mut self.log_writer {
            // One line per log call, colour reset before the line break.
            let _ = writeln!(writer, "{color}[{}] {message}\x1b[0m", level.tag());
        }
        self.logs.push((level, text));
    }

    fn quit_application(&mut self) {
        self.quit_requested = true;
    }

    fn load_application(&mut self, app_name: &str) -> bool {
        if !is_valid_app_name(app_name) {
            return false;
        }
        self.requested_next_app = Some(app_name.to_string());
        true
    }

    fn load_new_distribuable(&mut self) -> Result<Option<String>, String> {
        let Some(apd) = (self.distribuable_picker)() else {
            return Ok(None);
        };
        install_distribuable(&self.apps_dir, &apd).map(Some)
    }

    fn uninstall_application(&mut self, app_name: &str) -> Result<(), String> {
        if self.app_name == app_name || self.paused_apps.iter().any(|name| name == app_name) {
            return Err(format!("`{app_name}` is running: close it first"));
        }
        uninstall_app(&self.apps_dir, app_name)
    }

    fn app_name(&self) -> &str {
        &self.app_name
    }

    fn app_version(&self) -> &str {
        &self.app_version
    }

    fn is_window_focused(&self) -> bool {
        self.focused
    }

    fn set_window_title(&mut self, title: &str) {
        self.window_title = title.to_string();
    }

    fn set_window_resizable(&mut self, resizable: bool) {
        self.resizable = resizable;
    }

    fn set_window_clear_color(&mut self, r: u8, g: u8, b: u8) {
        self.clear_color = (r, g, b);
        self.render_commands
            .push(RenderCommand::ClearColor { r, g, b });
    }

    fn set_window_size(&mut self, width: u32, height: u32) {
        self.window_size = (width.max(1), height.max(1));
    }

    fn set_logical_size(&mut self, width: u32, height: u32) {
        self.logical_size = (width, height);
    }

    fn is_key_just_released(&self, key: u64) -> bool {
        self.keys.get(&key).is_some_and(|k| k.just_released)
    }

    fn is_key_released(&self, key: u64) -> bool {
        self.keys.get(&key).is_none_or(|k| !k.pressed)
    }

    fn is_key_just_pressed(&self, key: u64) -> bool {
        self.keys.get(&key).is_some_and(|k| k.just_pressed)
    }

    fn is_key_pressed(&self, key: u64) -> bool {
        self.keys.get(&key).is_some_and(|k| k.pressed)
    }

    fn bind_action(&mut self, name: &str, keys: Vec<u64>, buttons: Vec<u64>) {
        self.actions.bind(name, keys, buttons);
    }

    fn action_state(&self, name: &str) -> Option<KeyState> {
        self.actions.state(name, &self.keys, &self.gamepads)
    }

    fn get_mouse_position(&self) -> (f64, f64) {
        self.mouse_position
    }

    fn get_mouse_delta(&self) -> (f64, f64) {
        (
            self.mouse_position.0 - self.previous_mouse_position.0,
            self.mouse_position.1 - self.previous_mouse_position.1,
        )
    }

    fn get_mouse_wheel(&self) -> f64 {
        self.mouse_wheel
    }

    fn is_mouse_button_just_released(&self, button: u64) -> bool {
        self.mouse_buttons.get(&button).is_some_and(|b| b.just_released)
    }

    fn is_mouse_button_released(&self, button: u64) -> bool {
        self.mouse_buttons.get(&button).is_none_or(|b| !b.pressed)
    }

    fn is_mouse_button_just_pressed(&self, button: u64) -> bool {
        self.mouse_buttons.get(&button).is_some_and(|b| b.just_pressed)
    }

    fn is_mouse_button_pressed(&self, button: u64) -> bool {
        self.mouse_buttons.get(&button).is_some_and(|b| b.pressed)
    }

    fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    fn load_spritesheet_2d(&mut self, path: &str, columns: u64, rows: u64) -> Option<u64> {
        if !is_safe_asset_path(path) || columns == 0 || rows == 0 {
            return None;
        }
        let full_path = self.current_app_dir.join(path);
        Some(self.register_spritesheet(full_path, columns, rows))
    }

    fn load_app_icon(&mut self, app_name: &str) -> Option<u64> {
        let (app_dir, _) = app_paths(&self.apps_dir, app_name)?;
        let icon = app_specs(&self.apps_dir, app_name)?.icon?;
        if !is_safe_asset_path(&icon) {
            return None;
        }
        let full_path = app_dir.join(icon);
        #[cfg(feature = "gui")]
        if image::image_dimensions(&full_path).is_err() {
            return None;
        }
        #[cfg(not(feature = "gui"))]
        if !full_path.is_file() {
            return None;
        }
        Some(self.register_spritesheet(full_path, 1, 1))
    }

    fn draw_sprite_2d_scaled_at(&mut self, id: u64, frame: u64, x: f64, y: f64, width: f64, height: f64) {
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame,
            x: x as f32,
            y: y as f32,
            size: Some((width as f32, height as f32)),
            angle: 0.0,
            flip_x: false,
            flip_y: false,
            tint: NO_TINT,
        });
    }

    fn draw_sprite_2d_ex_at(
        &mut self,
        id: u64,
        frame: u64,
        position: (f64, f64),
        size: (f64, f64),
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    ) {
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame,
            x: position.0 as f32,
            y: position.1 as f32,
            size: Some((size.0 as f32, size.1 as f32)),
            angle: angle as f32,
            flip_x: flip.0,
            flip_y: flip.1,
            tint,
        });
    }

    fn unload_spritesheet_2d(&mut self, id: u64) {
        // Only the owner of a spritesheet may unload it.
        if self.spritesheets.remove(&id).is_none() {
            return;
        }
        self.pictures.remove(&id);
        self.extras.images.remove(&id);
        self.render_commands
            .push(RenderCommand::UnloadSpritesheet2D { id });
    }

    fn draw_sprite_2d_at(&mut self, id: u64, frame: u64, x: f64, y: f64) {
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame,
            x: x as f32,
            y: y as f32,
            size: None,
            angle: 0.0,
            flip_x: false,
            flip_y: false,
            tint: NO_TINT,
        });
    }

    fn draw_tilemap(
        &mut self,
        id: u64,
        tiles: Vec<i32>,
        columns: u32,
        position: (f64, f64),
        tile_size: (f64, f64),
    ) {
        self.render_commands.push(RenderCommand::DrawTilemap {
            spritesheet: id,
            tiles,
            columns,
            x: position.0 as f32,
            y: position.1 as f32,
            tile_width: tile_size.0 as f32,
            tile_height: tile_size.1 as f32,
        });
    }

    fn draw_sprite_region(&mut self, id: u64, source: [f64; 4], position: (f64, f64), size: (f64, f64)) {
        self.render_commands.push(RenderCommand::DrawSpriteRegion {
            spritesheet: id,
            source: source.map(|v| v as f32),
            x: position.0 as f32,
            y: position.1 as f32,
            size: (size.0 as f32, size.1 as f32),
        });
    }

    fn save_screenshot(&mut self, path: &str) -> Result<(), String> {
        let full_path = self.writable_app_file(path)?;
        if !full_path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png")) {
            return Err(format!("Invalid screenshot path `{path}`: expected a `.png` file"));
        }
        files::prepare_destination(&full_path, path)?;
        self.render_commands.push(RenderCommand::Screenshot { full_path });
        Ok(())
    }

    fn get_spritesheet_2d_columns(&self, id: u64) -> u64 {
        self.spritesheets.get(&id).map_or(0, |s| s.columns)
    }

    fn get_spritesheet_2d_rows(&self, id: u64) -> u64 {
        self.spritesheets.get(&id).map_or(0, |s| s.rows)
    }

    fn get_spritesheet_2d_frames(&self, id: u64) -> u64 {
        self.spritesheets.get(&id).map_or(0, |s| s.frames)
    }

    fn set_system_language(&mut self, lang: &str) -> bool {
        if !is_valid_language(lang) {
            return false;
        }
        self.settings.language = lang.to_string();
        self.save_settings();
        true
    }

    fn get_system_language(&self) -> &str {
        &self.settings.language
    }

    fn set_system_birthday(&mut self, birthday: &str) -> bool {
        let Some(date) = parse_birthday(birthday) else {
            return false;
        };
        self.settings.birthday = Some(date);
        self.save_settings();
        true
    }

    fn get_system_birthday(&self) -> Option<String> {
        self.settings.birthday.map(format_birthday)
    }

    fn set_system_hour_format(&mut self, format: u64) -> bool {
        let Some(format) = ApicaHourFormat::from_u64(format) else {
            return false;
        };
        self.settings.hour_format = format as u64;
        self.save_settings();
        true
    }

    fn get_system_hour_format(&self) -> u64 {
        self.settings.hour_format
    }

    fn set_system_favorite_color(&mut self, color: u64) -> bool {
        if color > 0xFF_FFFF {
            return false;
        }
        self.settings.favorite_color = color;
        self.save_settings();
        true
    }

    fn get_system_favorite_color(&self) -> u64 {
        self.settings.favorite_color
    }

    fn get_installed_apps(&self) -> Vec<(String, Option<AppSpecs>)> {
        launchable_apps(&self.apps_dir)
            .into_iter()
            .map(|name| {
                let specs = app_specs(&self.apps_dir, &name);
                (name, specs)
            })
            .collect()
    }

    fn get_app_version(&self, app_name: &str) -> Option<String> {
        app_specs(&self.apps_dir, app_name).map(|specs| specs.version)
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

    fn get_window_size(&self) -> (u32, u32) {
        self.window_size
    }

    fn get_renderer_size(&self) -> (u32, u32) {
        let (w, h) = self.logical_size;
        (
            if w == 0 { self.window_size.0 } else { w },
            if h == 0 { self.window_size.1 } else { h },
        )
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

    fn load_font(&mut self, path: &str) -> Result<u64, String> {
        if !is_safe_asset_path(path) {
            return Err(format!("Invalid or unsafe asset path `{path}`"));
        }
        let full_path = self.current_app_dir.join(path);
        let font = if is_vector_font_path(path) {
            let data = fs::read(&full_path).map_err(|e| format!("Failed to read font `{path}`: {e}"))?;
            Some(VectorFont::parse(data).map_err(|e| format!("Invalid font `{path}`: {e}"))?)
        } else {
            None
        };
        let id = self.alloc_id();
        self.render_commands.push(match font.clone() {
            Some(font) => RenderCommand::LoadVectorFont { id, font },
            None => RenderCommand::LoadFont { id, full_path },
        });
        self.fonts.insert(id, font);
        Ok(id)
    }

    fn get_vector_font(&self, id: u64) -> Option<&VectorFont> {
        self.fonts.get(&id)?.as_ref()
    }

    fn unload_font(&mut self, id: u64) {
        if self.fonts.remove(&id).is_none() {
            return;
        }
        self.render_commands.push(RenderCommand::UnloadFont { id });
    }

    fn display_text_at(&mut self, font: u64, text: &str, position: (f64, f64), size: f64, color: Rgba) {
        self.render_commands.push(RenderCommand::DisplayText {
            font,
            text: text.to_string(),
            x: position.0 as f32,
            y: position.1 as f32,
            size: size as f32,
            color,
            angle: 0.0,
        });
    }

    fn draw_shape(&mut self, shape: Shape) {
        self.render_commands.push(RenderCommand::DrawShape(shape));
    }

    fn emit_particles(&mut self, position: (f64, f64), settings: &ParticleSettings) {
        self.particles.emit(position, settings);
    }

    fn draw_particles(&mut self) {
        self.render_commands.extend(self.particles.drawn().map(|particle| {
            let DrawnParticle { position: (x, y), size, color, sprite, angle } = particle;
            match sprite {
                Some((spritesheet, frame)) => RenderCommand::DrawSprite2D {
                    spritesheet,
                    frame,
                    x: (x - size / 2.0) as f32,
                    y: (y - size / 2.0) as f32,
                    size: Some((size as f32, size as f32)),
                    angle: angle as f32,
                    flip_x: false,
                    flip_y: false,
                    tint: color,
                },
                None => {
                    let radius = (size / 2.0) as f32;
                    RenderCommand::DrawShape(Shape::ellipse(x as f32, y as f32, radius, radius, color))
                }
            }
        }));
    }

    fn clear_particles(&mut self) {
        self.particles.clear();
    }

    fn particle_count(&self) -> usize {
        self.particles.len()
    }

    fn set_camera(&mut self, camera: Camera) {
        self.camera = camera;
        self.render_commands.push(RenderCommand::SetCamera(camera));
    }

    fn get_camera(&self) -> Camera {
        self.camera
    }

    fn set_up_camera(&mut self, setup: CameraSetup) {
        self.camera_setup = setup;
        self.set_camera(setup.camera(self.get_renderer_size()));
    }

    fn get_camera_setup(&self) -> CameraSetup {
        self.camera_setup
    }

    fn set_blend_mode(&mut self, mode: ApicaBlendMode) {
        self.blend_mode = mode;
        self.render_commands.push(RenderCommand::SetBlendMode(mode));
    }

    fn begin_clip(&mut self, x: f64, y: f64, width: f64, height: f64) {
        // A turned rectangle is clipped by the upright one around it.
        let [x, y, width, height] = if self.camera.angle == 0.0 {
            let (left, top) = self.camera.to_screen(x, y);
            [left, top, width * self.camera.zoom, height * self.camera.zoom]
        } else {
            Camera::bounding_box([x, y, width, height], |x, y| self.camera.to_screen(x, y))
        };
        let clip = Clip { x, y, width, height };
        self.clips.push(self.clips.last().map_or(clip, |outer| clip.intersect(*outer)));
        self.sync_clip();
    }

    fn end_clip(&mut self) {
        if self.clips.pop().is_some() {
            self.sync_clip();
        }
    }

    fn shake_camera(&mut self, intensity: f64, duration: f64) {
        if intensity <= 0.0 || duration <= 0.0 {
            self.stop_shake();
            return;
        }
        self.shake = Some(Shake { intensity, duration, remaining: duration });
    }

    fn load_sound(&mut self, path: &str) -> Result<u64, String> {
        if !is_safe_asset_path(path) {
            return Err(format!("Invalid or unsafe sound path `{path}`"));
        }
        let data: Arc<[u8]> = fs::read(self.current_app_dir.join(path))
            .map_err(|e| format!("Failed to read sound `{path}`: {e}"))?
            .into();
        #[cfg(feature = "gui")]
        let length = crate::graphics::audio::sound_length(&data)
            .map_err(|e| format!("Unsupported sound `{path}`: {e}"))?;
        // Without audio output, any file is accepted.
        #[cfg(not(feature = "gui"))]
        let length = None;
        let id = self.alloc_id();
        self.sounds.insert(id, length);
        self.audio_commands.push(AudioCommand::LoadSound { id, data });
        Ok(id)
    }

    fn unload_sound(&mut self, id: u64) {
        // Only the owner of a sound may unload it.
        if self.sounds.remove(&id).is_some() {
            self.extras.audio.forget(id);
            self.audio_status.playing_sounds.remove(&id);
            self.audio_commands.push(AudioCommand::UnloadSound { id });
        }
    }

    fn play_sound(&mut self, id: u64, volume: f64) -> bool {
        self.play_sound_with(id, volume, None, None)
    }

    fn play_music(&mut self, id: u64, looping: bool, volume: f64) -> bool {
        let Some(&length) = self.sounds.get(&id) else {
            return false;
        };
        self.music_length = length;
        self.extras.audio.music_volume = volume;
        self.audio_commands.push(AudioCommand::PlayMusic { id, looping, volume: volume as f32 });
        self.audio_status.has_music = true;
        self.audio_status.music_playing = true;
        self.audio_status.music_position = 0.0;
        true
    }

    fn stop_music(&mut self) {
        self.audio_status.has_music = false;
        self.audio_status.music_playing = false;
        self.audio_status.music_position = 0.0;
        self.audio_commands.push(AudioCommand::StopMusic);
    }

    fn pause_music(&mut self) {
        self.audio_status.music_playing = false;
        self.audio_commands.push(AudioCommand::PauseMusic);
    }

    fn resume_music(&mut self) {
        self.audio_status.music_playing = self.audio_status.has_music;
        self.audio_commands.push(AudioCommand::ResumeMusic);
    }

    fn set_music_volume(&mut self, volume: f64) {
        self.extras.audio.music_volume = volume;
        self.audio_commands.push(AudioCommand::SetMusicVolume(volume as f32));
    }

    fn set_master_volume(&mut self, volume: f64) {
        self.master_volume = volume;
        self.audio_commands.push(AudioCommand::SetMasterVolume(volume as f32));
    }

    fn get_master_volume(&self) -> f64 {
        self.master_volume
    }

    fn load_shader(
        &mut self,
        vertex_path: Option<&str>,
        fragment_path: Option<&str>,
    ) -> Result<u64, String> {
        if vertex_path.is_none() && fragment_path.is_none() {
            return Err(String::from("At least one shader path is required"));
        }
        let vertex_source = vertex_path.map(|p| self.read_shader_source(p)).transpose()?;
        let fragment_source = fragment_path.map(|p| self.read_shader_source(p)).transpose()?;

        let id = self.alloc_id();
        self.shaders.insert(id);
        self.render_commands.push(RenderCommand::LoadShader {
            id,
            vertex_source,
            fragment_source,
        });
        Ok(id)
    }

    fn unload_shader(&mut self, id: u64) {
        // Only the owner of a shader may unload it.
        if !self.shaders.remove(&id) {
            return;
        }
        self.render_commands.push(RenderCommand::UnloadShader { id });
        if self.active_shader == id {
            self.select_shader(BUILTIN_SHADER_ID);
        }
    }

    fn use_shader(&mut self, id: u64) -> bool {
        if id != BUILTIN_SHADER_ID && !self.shaders.contains(&id) {
            return false;
        }
        self.select_shader(id);
        true
    }

    fn set_shader_float(&mut self, id: u64, index: usize, value: f64) -> bool {
        if !self.shaders.contains(&id) {
            return false;
        }
        self.render_commands.push(RenderCommand::SetShaderFloat { shader: id, index, value: value as f32 });
        true
    }

    fn set_shader_color(&mut self, id: u64, index: usize, color: Rgba) -> bool {
        if !self.shaders.contains(&id) {
            return false;
        }
        self.render_commands.push(RenderCommand::SetShaderColor { shader: id, index, color });
        true
    }

    fn open_file(&mut self, path: &str, mode: u64) -> Result<u64, String> {
        let mode = ApicaFileMode::from_u64(mode)
            .ok_or_else(|| format!("Invalid file mode `{mode}`: expected a member of `APICA::FileMode`"))?;
        let full = if mode.can_write() { self.writable_app_file(path)? } else { self.app_file(path, false)? };
        if self.files.open.len() >= files::MAX_OPEN_FILES {
            return Err(format!("Too many open files (at most {}): close some with `APICA::CloseFile`", files::MAX_OPEN_FILES));
        }
        let file = files::open(&full, path, mode)?;
        let id = self.alloc_id();
        self.files.open.insert(id, file);
        Ok(id)
    }

    fn close_file(&mut self, id: u64) -> bool {
        self.files.open.remove(&id).is_some()
    }

    fn read_file(&mut self, id: u64) -> Result<String, String> {
        self.open_file_mut(id)?.read_to_end()
    }

    fn read_line(&mut self, id: u64) -> Result<Option<String>, String> {
        self.open_file_mut(id)?.read_line()
    }

    fn write_file(&mut self, id: u64, text: &str) -> Result<(), String> {
        self.open_file_mut(id)?.write(text)
    }

    fn file_exists(&self, path: &str) -> Result<bool, String> {
        Ok(self.app_file(path, false)?.exists())
    }

    fn directory_exists(&self, path: &str) -> Result<bool, String> {
        Ok(self.app_file(path, true)?.is_dir())
    }

    fn file_size(&self, path: &str) -> Result<u64, String> {
        files::size(&self.app_file(path, false)?, path)
    }

    fn rename_file(&mut self, from: &str, to: &str) -> Result<(), String> {
        let source = self.writable_app_file(from)?;
        let destination = self.writable_app_file(to)?;
        files::rename(&self.current_app_dir, self.app_icon.as_deref(), (&source, from), (&destination, to))
    }

    fn copy_file(&mut self, from: &str, to: &str) -> Result<(), String> {
        let source = self.app_file(from, false)?;
        let destination = self.writable_app_file(to)?;
        files::copy((&source, from), (&destination, to))
    }

    fn delete_file(&mut self, path: &str) -> Result<(), String> {
        let full = self.writable_app_file(path)?;
        files::delete(&full, path)
    }

    fn list_files(&self, directory: &str) -> Result<Vec<String>, String> {
        let full = self.app_file(directory, true)?;
        files::list(&full, directory)
    }

    fn create_directory(&mut self, path: &str) -> Result<(), String> {
        let full = self.app_file(path, false)?;
        fs::create_dir_all(&full).map_err(|e| format!("Failed to create the directory `{path}`: {e}"))
    }

    fn next_typed_char(&mut self) -> Option<char> {
        self.typed_chars.pop_front()
    }

    fn last_key_pressed(&self) -> Option<u64> {
        self.last_key_pressed
    }

    fn key_label(&self, key: u64) -> Option<char> {
        self.key_labels.get(&key).copied()
    }

    fn gamepad(&self, pad: u64) -> Option<&GamepadState> {
        let pad = usize::try_from(pad).ok()?;
        self.gamepads.get(pad).filter(|state| state.connected)
    }

    fn vibrate_gamepad(&mut self, pad: u64, strength: f64, seconds: f64) {
        if self.gamepad(pad).is_some() {
            self.has_vibrated = true;
            self.vibrations.push(Vibration { pad, strength, seconds });
        }
    }

    fn set_fullscreen(&mut self, fullscreen: bool) {
        self.fullscreen = fullscreen;
    }

    fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }

    fn set_cursor_visible(&mut self, visible: bool) {
        self.cursor_visible = visible;
    }

    fn get_clipboard_text(&mut self) -> Option<String> {
        self.clipboard.text()
    }

    fn set_clipboard_text(&mut self, text: &str) -> Result<(), String> {
        self.clipboard.set_text(text)
    }

    fn stop_sound(&mut self, id: u64) -> bool {
        if !self.sounds.contains_key(&id) {
            return false;
        }
        self.audio_status.playing_sounds.remove(&id);
        self.audio_commands.push(AudioCommand::StopSound { id });
        true
    }

    fn set_sound_pitch(&mut self, id: u64, pitch: f64) -> bool {
        if !self.sounds.contains_key(&id) {
            return false;
        }
        self.audio_commands.push(AudioCommand::SetSoundPitch { id, pitch: pitch as f32 });
        true
    }

    fn set_sound_pan(&mut self, id: u64, pan: f64) -> bool {
        if !self.sounds.contains_key(&id) {
            return false;
        }
        self.audio_commands.push(AudioCommand::SetSoundPan { id, pan: pan as f32 });
        true
    }

    fn fade_music(&mut self, volume: f64, seconds: f64) {
        self.extras.audio.music_volume = volume;
        self.audio_commands.push(AudioCommand::FadeMusic { volume: volume as f32, seconds: seconds as f32 });
    }

    fn music_length(&self) -> Option<f64> {
        self.music_length.filter(|_| self.audio_status.has_music)
    }

    fn seek_music(&mut self, seconds: f64) {
        if self.audio_status.has_music {
            self.audio_status.music_position = seconds;
        }
        self.audio_commands.push(AudioCommand::SeekMusic(seconds as f32));
    }

    fn audio_status(&self) -> &AudioStatus {
        &self.audio_status
    }

    fn create_canvas(&mut self, width: u32, height: u32) -> Result<u64, String> {
        if width == 0 || height == 0 || width > MAX_CANVAS_SIZE || height > MAX_CANVAS_SIZE {
            return Err(format!(
                "Invalid canvas size {width}x{height}: expected 1 to {MAX_CANVAS_SIZE} pixels on each side"
            ));
        }
        if self.canvases.len() >= MAX_CANVASES {
            return Err(format!(
                "Too many canvases (at most {MAX_CANVASES}): unload some with `APICA::UnloadCanvas`"
            ));
        }
        let id = self.alloc_id();
        self.canvases.insert(id, (width, height));
        self.render_commands.push(RenderCommand::CreateCanvas { id, width, height });
        Ok(id)
    }

    fn unload_canvas(&mut self, id: u64) {
        // Only the owner of a canvas may unload it.
        if self.canvases.remove(&id).is_none() {
            return;
        }
        self.watched_canvases.remove(&id);
        self.canvas_pixels.remove(&id);
        if self.canvas_target == Some(id) {
            self.end_canvas();
        }
        self.render_commands.push(RenderCommand::UnloadCanvas { id });
    }

    fn begin_canvas(&mut self, id: u64) -> Result<(), String> {
        if !self.canvases.contains_key(&id) {
            return Err(unknown_canvas(id));
        }
        // The clips of the screen wait for its return; a canvas starts without one.
        if self.canvas_target.replace(id).is_none() {
            self.screen_clips = std::mem::take(&mut self.clips);
        }
        self.clips.clear();
        self.render_commands.push(RenderCommand::SetTarget(Some(id)));
        Ok(())
    }

    fn end_canvas(&mut self) {
        if self.canvas_target.take().is_some() {
            self.clips = std::mem::take(&mut self.screen_clips);
            self.render_commands.push(RenderCommand::SetTarget(None));
            if !self.clips.is_empty() {
                self.sync_clip();
            }
        }
    }

    fn clear_canvas(&mut self, id: u64, color: Rgba) -> Result<(), String> {
        if !self.canvases.contains_key(&id) {
            return Err(unknown_canvas(id));
        }
        self.render_commands.push(RenderCommand::ClearCanvas { id, color });
        Ok(())
    }

    fn draw_canvas(
        &mut self,
        id: u64,
        position: (f64, f64),
        size: Option<(f64, f64)>,
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    ) -> Result<(), String> {
        let Some(&(width, height)) = self.canvases.get(&id) else {
            return Err(unknown_canvas(id));
        };
        if self.canvas_target == Some(id) {
            return Err(format!("Canvas `{id}` cannot be drawn on itself: call `APICA::EndCanvas` first"));
        }
        let size = size.unwrap_or((f64::from(width), f64::from(height)));
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame: 0,
            x: position.0 as f32,
            y: position.1 as f32,
            size: Some((size.0 as f32, size.1 as f32)),
            angle: angle as f32,
            flip_x: flip.0,
            flip_y: flip.1,
            tint,
        });
        Ok(())
    }

    fn alloc_id(&mut self) -> u64 {
        HeadlessHost::alloc_id(self)
    }

    fn push_render_command(&mut self, command: RenderCommand) {
        self.render_commands.push(command);
    }

    fn push_audio_command(&mut self, command: AudioCommand) {
        self.audio_commands.push(command);
    }

    fn window_state(&self) -> &WindowState {
        &self.window
    }

    fn window_state_mut(&mut self) -> &mut WindowState {
        &mut self.window
    }

    fn input_extras(&self) -> &InputExtras {
        &self.input
    }

    fn app_extras(&self) -> &AppExtras {
        &self.extras
    }

    fn app_extras_mut(&mut self) -> &mut AppExtras {
        &mut self.extras
    }

    fn particles_mut(&mut self) -> &mut Particles {
        &mut self.particles
    }

    fn key_state(&self, key: u64) -> Option<KeyState> {
        self.keys.get(&key).copied()
    }

    fn mouse_button_state(&self, button: u64) -> Option<KeyState> {
        self.mouse_buttons.get(&button).copied()
    }

    fn pressed_keys(&self) -> Vec<u64> {
        let mut keys: Vec<u64> = self.keys.iter().filter(|(_, state)| state.pressed).map(|(&key, _)| key).collect();
        keys.sort_unstable();
        keys
    }

    fn owns_sound(&self, id: u64) -> bool {
        self.sounds.contains_key(&id)
    }

    fn picture(&mut self, id: u64) -> Option<Arc<Picture>> {
        HeadlessHost::picture(self, id)
    }

    fn read_picture(&self, path: &str) -> Result<Picture, String> {
        let full = self.app_file(path, false)?;
        Picture::open(&full).map_err(|e| format!("Failed to read the image `{path}`: {e}"))
    }

    fn create_image(&mut self, width: u32, height: u32) -> Result<u64, String> {
        use crate::host::images::{MAX_IMAGE_SIZE, MAX_IMAGES};
        if width == 0 || height == 0 || width > MAX_IMAGE_SIZE || height > MAX_IMAGE_SIZE {
            return Err(format!(
                "Invalid image size {width}x{height}: expected 1 to {MAX_IMAGE_SIZE} pixels on each side"
            ));
        }
        if self.extras.images.len() >= MAX_IMAGES {
            return Err(format!("Too many images (at most {MAX_IMAGES}): unload some with `APICA::UnloadSpritesheet2D`"));
        }
        let id = self.alloc_id();
        let picture = Picture::transparent(width, height);
        self.spritesheets.insert(id, SpritesheetMeta { columns: 1, rows: 1, frames: 1, path: None });
        self.render_commands.push(RenderCommand::LoadImage { id, width, height, pixels: picture.pixels.clone().into() });
        self.extras.images.insert(id, picture);
        Ok(id)
    }

    fn update_image(&mut self, id: u64) -> Result<(), String> {
        let picture = self
            .extras
            .images
            .get(&id)
            .ok_or_else(|| format!("Unknown image `{id}`: create it with `APICA::CreateImage`"))?;
        let (width, height, pixels) = (picture.width, picture.height, picture.pixels.clone().into());
        self.render_commands.push(RenderCommand::LoadImage { id, width, height, pixels });
        Ok(())
    }

    fn canvas_pixel(&mut self, id: u64, x: u64, y: u64) -> Result<Option<Rgba>, String> {
        if !self.canvases.contains_key(&id) {
            return Err(unknown_canvas(id));
        }
        // Read from now on, after each frame.
        self.watched_canvases.insert(id);
        Ok(self.canvas_pixels.get(&id).and_then(|picture| picture.pixel(x, y)))
    }

    fn save_canvas(&mut self, id: u64, path: &str) -> Result<(), String> {
        if !self.canvases.contains_key(&id) {
            return Err(unknown_canvas(id));
        }
        let full_path = self.writable_app_file(path)?;
        if !full_path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png")) {
            return Err(format!("Invalid canvas path `{path}`: expected a `.png` file"));
        }
        files::prepare_destination(&full_path, path)?;
        self.render_commands.push(RenderCommand::SaveCanvas { id, full_path });
        Ok(())
    }

    fn run_widget(&mut self, widget: Widget) -> Result<WidgetResult, String> {
        HeadlessHost::run_widget(self, widget)
    }

    fn message_box(&mut self, kind: ApicaMessageBoxKind, title: &str, text: &str) -> bool {
        (self.message_box)(kind, title, text)
    }

    fn show_notification(&mut self, title: &str, text: &str) {
        (self.notifier)(title, text);
    }

    fn read_bytes(&self, path: &str) -> Result<Vec<u8>, String> {
        files::read_bytes(&self.app_file(path, false)?, path)
    }

    fn write_bytes(&mut self, path: &str, bytes: &[u8], append: bool) -> Result<(), String> {
        let full = self.writable_app_file(path)?;
        files::write_bytes(&full, path, bytes, append)
    }

    fn delete_directory(&mut self, path: &str, recursive: bool) -> Result<(), String> {
        let full = self.app_file(path, false)?;
        files::delete_directory(&self.current_app_dir, self.app_icon.as_deref(), (&full, path), recursive)
    }

    fn modified_time(&self, path: &str) -> Result<u64, String> {
        files::modified_time(&self.app_file(path, true)?, path)
    }

    fn store(&mut self) -> Result<(&mut crate::host::store::Store, PathBuf), String> {
        let path = self.current_app_dir.join(crate::host::store::STORE_FILE_NAME);
        if self.extras.store.is_none() {
            self.extras.store = Some(crate::host::store::Store::load(&path)?);
        }
        Ok((self.extras.store.get_or_insert_with(Default::default), path))
    }

    fn play_sound_with(&mut self, id: u64, volume: f64, pitch: Option<f64>, pan: Option<f64>) -> bool {
        if !self.sounds.contains_key(&id) {
            return false;
        }
        let (pitch, pan) = (pitch.map(|p| p as f32), pan.map(|p| p as f32));
        self.audio_commands.push(AudioCommand::PlaySound { id, volume: volume as f32, pitch, pan });
        self.audio_status.playing_sounds.insert(id);
        true
    }

    fn crossfade_music(&mut self, id: u64, seconds: f64, looping: bool) -> bool {
        let Some(&length) = self.sounds.get(&id) else {
            return false;
        };
        self.music_length = length;
        let volume = self.extras.audio.music_volume as f32;
        self.audio_commands.push(AudioCommand::CrossfadeMusic { id, seconds: seconds as f32, looping, volume });
        self.audio_status.has_music = true;
        self.audio_status.music_playing = true;
        self.audio_status.music_position = 0.0;
        true
    }
}
