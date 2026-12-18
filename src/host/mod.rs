pub mod desktop;
pub mod extras;
pub mod geometry;
pub mod headless;
pub mod input;
pub mod random;
pub mod render;
pub mod services;
pub mod storage;
pub mod types;
pub mod ui;
pub mod window;

pub use services::{AppsHost, AudioHost, DrawHost, FileHost, ImageHost, InputHost, WindowHost};
pub use headless::HeadlessHost;
pub use storage::paths::is_valid_app_name;
pub use types::{AudioCommand, Camera, CameraSetup, LogLevel, Rgba, Shape, ShapeKind};

/// Font of the text drawn without a font of the application: no application font has this
/// identifier.
pub const BUILTIN_FONT_ID: u64 = 0;

/// What the virtual machine asks of the system. Each domain has its trait.
pub trait Host:
    AppsHost + WindowHost + InputHost + ImageHost
    + DrawHost + AudioHost + FileHost
{
    /// Generator of the `APICA::Random…` builtins.
    fn rng(&mut self) -> &mut random::Rng;

    fn get_delta_time(&self) -> f64;
    /// Seconds the current application has run, its pauses excluded.
    fn get_elapsed_time(&self) -> f64;
    /// Frames per second, measured over the last second.
    fn get_fps(&self) -> u64;
    /// Formats a millisecond timestamp (UTC), `%L` following the system hour format;
    /// `Err` holds the reason the format is invalid.
    fn get_formatted_datetime(&self, timestamp: u64, format: &str) -> Result<String, String>;
    fn get_actual_formatted_datetime(&self, format: &str) -> Result<String, String>;
    fn get_actual_milli_timestamp(&self) -> u64;

    // Since 0.14.0.

    /// A new identifier of a resource of the current application.
    fn alloc_id(&mut self) -> u64;
    fn app_extras(&self) -> &extras::AppExtras;
    fn app_extras_mut(&mut self) -> &mut extras::AppExtras;
}
