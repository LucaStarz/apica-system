//! The applications: the current one, the installed ones, the settings of the system.

use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use apica_common::constants::system::hour_format::ApicaHourFormat;
use crate::host::{AppsHost, DrawHost, WindowHost};
use crate::host::desktop::apps::{app_paths, app_specs, launchable_apps, uninstall_app};
use crate::host::desktop::distribuable::install_distribuable;
use crate::host::desktop::settings::{
    SystemSettings, format_birthday, is_valid_language, parse_birthday,
};
use crate::host::extras::AppExtras;
use crate::host::input::actions::Actions;
use crate::host::render::particles::Particles;
use crate::host::storage::paths::{is_safe_asset_path, is_valid_app_name};
use crate::host::types::{
    AppHostState, AudioCommand, AudioStatus, BUILTIN_SHADER_ID, Camera, CameraSetup, LogLevel,
    NO_TINT, RenderCommand,
};
use crate::vm::program::specs::AppSpecs;
use super::HeadlessHost;

impl HeadlessHost {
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

    pub fn flush_logs(&mut self) {
        if let Some(writer) = &mut self.log_writer {
            let _ = writer.flush();
        }
    }

    #[inline]
    pub fn has_log_writer(&self) -> bool {
        self.log_writer.is_some()
    }
}

impl AppsHost for HeadlessHost {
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
}
