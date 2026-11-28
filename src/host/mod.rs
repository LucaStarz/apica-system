pub mod datetime;
pub mod headless;
pub mod paths;
pub mod types;

pub use headless::HeadlessHost;
pub use paths::is_valid_app_name;
#[cfg(feature = "gui")]
pub use types::RenderCommand;
pub use types::LogLevel;

pub trait Host {
    fn log(&mut self, level: LogLevel, message: &str, newline: bool);

    fn quit_application(&mut self);
    fn load_application(&mut self, app_name: &str) -> bool;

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
    fn get_spritesheet_2d_columns(&self, id: u64) -> u64;
    fn get_spritesheet_2d_rows(&self, id: u64) -> u64;
    fn get_spritesheet_2d_frames(&self, id: u64) -> u64;

    fn set_system_language(&mut self, lang: &str) -> bool;
    fn get_system_language(&self) -> &str;

    fn get_delta_time(&self) -> f64;
    /// Formats a millisecond timestamp (UTC); `Err` holds the reason the format is invalid.
    fn get_formatted_datetime(&self, timestamp: u64, format: &str) -> Result<String, String>;
    fn get_actual_formatted_datetime(&self, format: &str) -> Result<String, String>;
    fn get_actual_milli_timestamp(&self) -> u64;

    fn load_font(&mut self, path: &str) -> Option<u64>;
    fn unload_font(&mut self, id: u64);
    fn display_text_at(&mut self, font: u64, text: &str, x: f64, y: f64, size: f64);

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