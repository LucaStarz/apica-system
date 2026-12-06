pub mod apps;
pub mod datetime;
pub mod distribuable;
pub mod headless;
pub mod paths;
pub mod random;
pub mod text;
pub mod settings;
pub mod types;

pub use headless::HeadlessHost;
use crate::vm::specs::AppSpecs;
pub use paths::is_valid_app_name;
#[cfg(feature = "gui")]
pub use types::RenderCommand;
pub use types::{Camera, LogLevel, Rgba, Shape, ShapeKind};

pub trait Host {
    fn log(&mut self, level: LogLevel, message: &str, newline: bool);

    fn quit_application(&mut self);
    fn load_application(&mut self, app_name: &str) -> bool;
    /// Lets the user pick an Apica Distribuable (`.apd`) and installs it into the apps
    /// directory: `Ok(Some(name))` once installed, `Ok(None)` if the user cancelled,
    /// `Err` with the reason the file was refused.
    fn load_new_distribuable(&mut self) -> Result<Option<String>, String>;

    fn set_window_title(&mut self, title: &str);
    fn set_window_resizable(&mut self, resizable: bool);
    fn set_window_clear_color(&mut self, r: u8, g: u8, b: u8);
    fn set_window_size(&mut self, width: u32, height: u32);
    fn set_logical_size(&mut self, width: u32, height: u32);

    fn is_key_just_released(&self, key: u64) -> bool;
    fn is_key_released(&self, key: u64) -> bool;
    fn is_key_just_pressed(&self, key: u64) -> bool;
    fn is_key_pressed(&self, key: u64) -> bool;

    /// Cursor position in logical (renderer) coordinates.
    fn get_mouse_position(&self) -> (f64, f64);
    /// Wheel movement during the last frame, in lines (positive: away from the user).
    fn get_mouse_wheel(&self) -> f64;
    fn is_mouse_button_just_released(&self, button: u64) -> bool;
    fn is_mouse_button_released(&self, button: u64) -> bool;
    fn is_mouse_button_just_pressed(&self, button: u64) -> bool;
    fn is_mouse_button_pressed(&self, button: u64) -> bool;

    /// Generator of the `APICA::Random…` builtins.
    fn rng(&mut self) -> &mut random::Rng;

    fn load_spritesheet_2d(&mut self, path: &str, columns: u64, rows: u64) -> Option<u64>;
    fn unload_spritesheet_2d(&mut self, id: u64);
    fn draw_sprite_2d_at(&mut self, id: u64, frame: u64, x: f64, y: f64);
    /// Draws the frame stretched to `width` x `height` logical pixels.
    fn draw_sprite_2d_scaled_at(&mut self, id: u64, frame: u64, x: f64, y: f64, width: f64, height: f64);
    /// Draws the frame stretched to `width` x `height`, turned by `angle` radians
    /// around its centre, mirrored, its colour multiplied by `tint`.
    #[allow(clippy::too_many_arguments)]
    fn draw_sprite_2d_ex_at(
        &mut self,
        id: u64,
        frame: u64,
        position: (f64, f64),
        size: (f64, f64),
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    );
    fn get_spritesheet_2d_columns(&self, id: u64) -> u64;
    fn get_spritesheet_2d_rows(&self, id: u64) -> u64;
    fn get_spritesheet_2d_frames(&self, id: u64) -> u64;

    fn set_system_language(&mut self, lang: &str) -> bool;
    fn get_system_language(&self) -> &str;
    /// Sets the birthday from `"MM-DD"`; `false` if it is not a valid day of the year.
    fn set_system_birthday(&mut self, birthday: &str) -> bool;
    /// The birthday as `"MM-DD"`, `None` until it is set.
    fn get_system_birthday(&self) -> Option<String>;
    /// `false` unless `format` is a member of `APICA::HourFormat` (`ApicaHourFormat`).
    fn set_system_hour_format(&mut self, format: u64) -> bool;
    fn get_system_hour_format(&self) -> u64;
    /// `false` unless `color` is a `0xRRGGBB` value (no alpha).
    fn set_system_favorite_color(&mut self, color: u64) -> bool;
    fn get_system_favorite_color(&self) -> u64;

    /// Installed applications, sorted by name, the menu excluded: the name and the
    /// specs, `None` when the bytecode cannot be read.
    fn get_installed_apps(&self) -> Vec<(String, Option<AppSpecs>)>;
    /// Loads the `icon` image of the installed application `app_name` as a one-frame
    /// spritesheet; `None` if it declares none or the image cannot be read.
    fn load_app_icon(&mut self, app_name: &str) -> Option<u64>;
    /// `version` spec of the installed application `app_name`, `None` if it is not
    /// installed or cannot be read.
    fn get_app_version(&self, app_name: &str) -> Option<String>;

    fn get_delta_time(&self) -> f64;
    /// Seconds the current application has run, its pauses excluded.
    fn get_elapsed_time(&self) -> f64;
    /// Frames per second, measured over the last second.
    fn get_fps(&self) -> u64;
    /// Size of the window, in logical (unscaled) pixels.
    fn get_window_size(&self) -> (u32, u32);
    /// Size of the logical drawing area (the window size when the application declares
    /// none).
    fn get_renderer_size(&self) -> (u32, u32);
    /// Formats a millisecond timestamp (UTC), `%L` following the system hour format;
    /// `Err` holds the reason the format is invalid.
    fn get_formatted_datetime(&self, timestamp: u64, format: &str) -> Result<String, String>;
    fn get_actual_formatted_datetime(&self, format: &str) -> Result<String, String>;
    fn get_actual_milli_timestamp(&self) -> u64;

    fn load_font(&mut self, path: &str) -> Option<u64>;
    fn unload_font(&mut self, id: u64);
    /// Draws `text` at `position`, the colour of its glyphs multiplied by `color`.
    fn display_text_at(&mut self, font: u64, text: &str, position: (f64, f64), size: f64, color: Rgba);
    fn draw_shape(&mut self, shape: Shape);
    /// Camera of the following draws (`Camera::IDENTITY` to draw on the screen).
    fn set_camera(&mut self, camera: Camera);
    fn get_camera(&self) -> Camera;
    /// Shakes the screen by up to `intensity` logical pixels, fading out over
    /// `duration` seconds; a zero intensity or duration stops the shake.
    fn shake_camera(&mut self, intensity: f64, duration: f64);

    /// Reads a sound file from the application directory; `Err` holds the reason it
    /// cannot be loaded.
    fn load_sound(&mut self, path: &str) -> Result<u64, String>;
    fn unload_sound(&mut self, id: u64);
    /// Plays a sound once at `volume` (0 to 1); `false` if the application does not
    /// own `id`.
    fn play_sound(&mut self, id: u64, volume: f64) -> bool;
    /// Plays a sound as the music (replacing the current one); `false` if the
    /// application does not own `id`.
    fn play_music(&mut self, id: u64, looping: bool, volume: f64) -> bool;
    fn stop_music(&mut self);
    fn pause_music(&mut self);
    fn resume_music(&mut self);
    fn set_music_volume(&mut self, volume: f64);
    fn set_master_volume(&mut self, volume: f64);
    fn get_master_volume(&self) -> f64;

    /// Reads the given WGSL stages from the application directory; `Err` holds the
    /// reason the shader cannot be loaded.
    fn load_shader(
        &mut self,
        vertex_path: Option<&str>,
        fragment_path: Option<&str>,
    ) -> Result<u64, String>;
    fn unload_shader(&mut self, id: u64);
    /// Selects the shader used by the next draws (`0` = built-in); `false` if the
    /// current application does not own `id`.
    fn use_shader(&mut self, id: u64) -> bool;
}