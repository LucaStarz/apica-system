pub mod apps;
pub mod datetime;
pub mod distribuable;
pub mod headless;
pub mod paths;
pub mod settings;
pub mod types;

pub use headless::HeadlessHost;
use crate::vm::specs::AppSpecs;
pub use paths::is_valid_app_name;
#[cfg(feature = "gui")]
pub use types::RenderCommand;
pub use types::{LogLevel, Shape, ShapeKind};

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

    fn load_spritesheet_2d(&mut self, path: &str, columns: u64, rows: u64) -> Option<u64>;
    fn unload_spritesheet_2d(&mut self, id: u64);
    fn draw_sprite_2d_at(&mut self, id: u64, frame: u64, x: f64, y: f64);
    /// Draws the frame stretched to `width` x `height` logical pixels.
    fn draw_sprite_2d_scaled_at(&mut self, id: u64, frame: u64, x: f64, y: f64, width: f64, height: f64);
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
    /// `false` unless `color` is a `0xRRGGBB` value.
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
    /// Formats a millisecond timestamp (UTC), `%L` following the system hour format;
    /// `Err` holds the reason the format is invalid.
    fn get_formatted_datetime(&self, timestamp: u64, format: &str) -> Result<String, String>;
    fn get_actual_formatted_datetime(&self, format: &str) -> Result<String, String>;
    fn get_actual_milli_timestamp(&self) -> u64;

    fn load_font(&mut self, path: &str) -> Option<u64>;
    fn unload_font(&mut self, id: u64);
    fn display_text_at(&mut self, font: u64, text: &str, x: f64, y: f64, size: f64);
    fn draw_shape(&mut self, shape: Shape);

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