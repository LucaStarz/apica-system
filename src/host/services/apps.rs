//! The applications: the current one, the installed ones, the settings of the system.

use crate::host::types::LogLevel;
use crate::vm::program::specs::AppSpecs;

/// The applications: the current one, the installed ones, the settings of the system.
pub trait AppsHost {
    fn log(&mut self, level: LogLevel, message: &str, newline: bool);

    fn quit_application(&mut self);
    fn load_application(&mut self, app_name: &str) -> bool;
    /// Lets the user pick an Apica Distribuable (`.apd`) and installs it into the apps
    /// directory: `Ok(Some(name))` once installed, `Ok(None)` if the user cancelled,
    /// `Err` with the reason the file was refused.
    fn load_new_distribuable(&mut self) -> Result<Option<String>, String>;

    /// Deletes the installed application `app_name` and its files; `Err` holds the
    /// reason it cannot be (unknown, the menu, running).
    fn uninstall_application(&mut self, app_name: &str) -> Result<(), String>;
    /// Name of the current application.
    fn app_name(&self) -> &str;
    /// `version` spec of the current application.
    fn app_version(&self) -> &str;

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
}
