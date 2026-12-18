//! The window, the clipboard and the messages to the user.

use apica_common::constants::enums::ApicaMessageBoxKind;

/// The window, the clipboard and the messages to the user.
pub trait WindowHost {
    /// Whether the window receives the keyboard.
    fn is_window_focused(&self) -> bool;
    fn set_window_title(&mut self, title: &str);
    fn set_window_resizable(&mut self, resizable: bool);
    fn set_window_clear_color(&mut self, r: u8, g: u8, b: u8);
    fn set_window_size(&mut self, width: u32, height: u32);
    fn set_logical_size(&mut self, width: u32, height: u32);
    fn set_fullscreen(&mut self, fullscreen: bool);
    fn is_fullscreen(&self) -> bool;
    fn set_cursor_visible(&mut self, visible: bool);
    /// Text of the clipboard, `None` when it holds none.
    fn get_clipboard_text(&mut self) -> Option<String>;
    fn set_clipboard_text(&mut self, text: &str) -> Result<(), String>;
    /// Size of the window, in logical (unscaled) pixels.
    fn get_window_size(&self) -> (u32, u32);
    /// Size of the logical drawing area (the window size when the application declares
    /// none).
    fn get_renderer_size(&self) -> (u32, u32);
    fn window_state(&self) -> &crate::host::window::WindowState;
    fn window_state_mut(&mut self) -> &mut crate::host::window::WindowState;
    fn message_box(&mut self, kind: ApicaMessageBoxKind, title: &str, text: &str) -> bool;
    fn show_notification(&mut self, title: &str, text: &str);
}
