use crate::host::paths::{is_safe_asset_path, is_valid_app_name};
use crate::host::types::{
    AppHostState, BUILTIN_SHADER_ID, DEFAULT_CLEAR_COLOR, DEFAULT_FAVORITE_COLOR, DEFAULT_HOUR_FORMAT, KeyState, LogLevel, RenderCommand, SpritesheetMeta,
};
use crate::host::Host;
use crate::host::distribuable::{install_distribuable, pick_distribuable_file};
use crate::host::datetime::format_datetime;
use apica_common::constants::hour_format::ApicaHourFormat;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct HeadlessHost {
    pub logs: Vec<(LogLevel, String)>,
    pub quit_requested: bool,
    pub requested_next_app: Option<String>,
    pub current_app_dir: PathBuf,
    /// Directory holding the applications, where distribuables are installed.
    pub apps_dir: PathBuf,
    /// Asks the user for an `.apd` file (the system file manager by default).
    pub distribuable_picker: Box<dyn FnMut() -> Option<PathBuf>>,
    pub window_title: String,
    pub window_size: (u32, u32),
    pub logical_size: (u32, u32),
    pub resizable: bool,
    pub language: String,
    /// `(month, day)`, `None` until set.
    pub birthday: Option<(u8, u8)>,
    /// A member of `APICA::HourFormat` (`ApicaHourFormat`).
    pub hour_format: u64,
    /// `0xRRGGBB`.
    pub favorite_color: u64,
    pub delta_time: f64,
    pub keys: HashMap<u64, KeyState>,
    pub spritesheets: HashMap<u64, SpritesheetMeta>,
    /// Fonts loaded by the current application (ids from `alloc_id`).
    pub fonts: HashSet<u64>,
    /// Shaders loaded by the current application (ids from `alloc_id`).
    pub shaders: HashSet<u64>,
    /// Shader selected by `UseShader`, `BUILTIN_SHADER_ID` by default.
    pub active_shader: u64,
    pub clear_color: (u8, u8, u8),
    pub render_commands: Vec<RenderCommand>,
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
            apps_dir: PathBuf::new(),
            distribuable_picker: Box::new(pick_distribuable_file),
            window_title: String::from("Apica"),
            window_size: (800, 600),
            logical_size: (800, 600),
            resizable: true,
            language: String::from("fr"),
            birthday: None,
            hour_format: DEFAULT_HOUR_FORMAT,
            favorite_color: DEFAULT_FAVORITE_COLOR,
            delta_time: 1.0 / 60.0,
            keys: HashMap::new(),
            spritesheets: HashMap::new(),
            fonts: HashSet::new(),
            shaders: HashSet::new(),
            active_shader: BUILTIN_SHADER_ID,
            clear_color: DEFAULT_CLEAR_COLOR,
            render_commands: Vec::new(),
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
        };
        self.restore_app_state(AppHostState::default());
        state
    }

    /// Reattaches the state of a resumed application.
    pub fn restore_app_state(&mut self, state: AppHostState) {
        self.spritesheets = state.spritesheets;
        self.fonts = state.fonts;
        self.shaders = state.shaders;
        self.select_shader(state.active_shader);
        self.resizable = state.resizable;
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
        let mut fonts: Vec<u64> = self.fonts.drain().collect();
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

    #[cfg(feature = "gui")]
    pub fn push_key_event(&mut self, key_code: u64, is_pressed: bool) {
        let entry = self.keys.entry(key_code).or_default();
        if is_pressed {
            if !entry.pressed {
                entry.just_pressed = true;
            }
            entry.pressed = true;
        } else {
            if entry.pressed {
                entry.just_released = true;
            }
            entry.pressed = false;
        }
    }

    pub fn end_frame_inputs(&mut self) {
        for state in self.keys.values_mut() {
            state.just_pressed = false;
            state.just_released = false;
        }
    }

    #[cfg(feature = "gui")]
    pub fn take_render_commands(&mut self) -> Vec<RenderCommand> {
        std::mem::take(&mut self.render_commands)
    }

    #[cfg(feature = "gui")]
    #[inline]
    pub fn compute_logical_viewport(
        window_size: (u32, u32),
        logical_size: (u32, u32),
    ) -> (f32, f32, f32, f32) {
        let win_w = window_size.0.max(1) as f32;
        let win_h = window_size.1.max(1) as f32;
        let log_w = if logical_size.0 == 0 {
            win_w
        } else {
            logical_size.0 as f32
        };
        let log_h = if logical_size.1 == 0 {
            win_h
        } else {
            logical_size.1 as f32
        };

        let scale = (win_w / log_w).min(win_h / log_h);
        let offset_x = (win_w - log_w * scale) * 0.5;
        let offset_y = (win_h - log_h * scale) * 0.5;
        (scale, scale, offset_x, offset_y)
    }
}

/// `"MM-DD"` as `(month, day)`, `None` unless it is a day of the year (`02-29` included).
fn parse_birthday(text: &str) -> Option<(u8, u8)> {
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b'-' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| -> Option<u8> {
        let part = &text[range];
        part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok())?
    };
    let (month, day) = (number(0..2)?, number(3..5)?);
    let days_in_month = match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    (1..=days_in_month).contains(&day).then_some((month, day))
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

    fn load_spritesheet_2d(&mut self, path: &str, columns: u64, rows: u64) -> Option<u64> {
        if !is_safe_asset_path(path) || columns == 0 || rows == 0 {
            return None;
        }
        let id = self.alloc_id();
        self.spritesheets.insert(
            id,
            SpritesheetMeta {
                columns,
                rows,
                frames: columns.saturating_mul(rows),
            },
        );
        self.render_commands.push(RenderCommand::LoadSpritesheet2D {
            id,
            full_path: self.current_app_dir.join(path),
            columns,
            rows,
        });
        Some(id)
    }

    fn unload_spritesheet_2d(&mut self, id: u64) {
        // Only the owner of a spritesheet may unload it.
        if self.spritesheets.remove(&id).is_none() {
            return;
        }
        self.render_commands
            .push(RenderCommand::UnloadSpritesheet2D { id });
    }

    fn draw_sprite_2d_at(&mut self, id: u64, frame: u64, x: f64, y: f64) {
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame,
            x: x as f32,
            y: y as f32,
        });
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
        if lang.len() == 2 && lang.bytes().all(|b| b.is_ascii_lowercase()) {
            self.language = lang.to_string();
            true
        } else {
            false
        }
    }

    fn get_system_language(&self) -> &str {
        &self.language
    }

    fn set_system_birthday(&mut self, birthday: &str) -> bool {
        match parse_birthday(birthday) {
            Some(date) => {
                self.birthday = Some(date);
                true
            }
            None => false,
        }
    }

    fn get_system_birthday(&self) -> Option<String> {
        self.birthday.map(|(month, day)| format!("{month:02}-{day:02}"))
    }

    fn set_system_hour_format(&mut self, format: u64) -> bool {
        match ApicaHourFormat::from_u64(format) {
            Some(format) => {
                self.hour_format = format as u64;
                true
            }
            None => false,
        }
    }

    fn get_system_hour_format(&self) -> u64 {
        self.hour_format
    }

    fn set_system_favorite_color(&mut self, color: u64) -> bool {
        if color <= 0xFF_FFFF {
            self.favorite_color = color;
            true
        } else {
            false
        }
    }

    fn get_system_favorite_color(&self) -> u64 {
        self.favorite_color
    }

    fn get_delta_time(&self) -> f64 {
        self.delta_time
    }

    fn get_formatted_datetime(&self, timestamp: u64, format: &str) -> Result<String, String> {
        format_datetime(timestamp, format)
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

    fn load_font(&mut self, path: &str) -> Option<u64> {
        if !is_safe_asset_path(path) {
            return None;
        }
        let id = self.alloc_id();
        self.fonts.insert(id);
        self.render_commands.push(RenderCommand::LoadFont {
            id,
            full_path: self.current_app_dir.join(path),
        });
        Some(id)
    }

    fn unload_font(&mut self, id: u64) {
        if !self.fonts.remove(&id) {
            return;
        }
        self.render_commands.push(RenderCommand::UnloadFont { id });
    }

    fn display_text_at(&mut self, font: u64, text: &str, x: f64, y: f64, size: f64) {
        self.render_commands.push(RenderCommand::DisplayText {
            font,
            text: text.to_string(),
            x: x as f32,
            y: y as f32,
            size: size as f32,
        });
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
}