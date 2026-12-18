//! The window, the clipboard and the messages to the user.

use apica_common::constants::enums::ApicaMessageBoxKind;
use crate::host::WindowHost;
use crate::host::types::RenderCommand;
use crate::host::window::WindowState;
use super::HeadlessHost;

impl WindowHost for HeadlessHost {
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

    fn window_state(&self) -> &WindowState {
        &self.window
    }

    fn window_state_mut(&mut self) -> &mut WindowState {
        &mut self.window
    }

    fn message_box(&mut self, kind: ApicaMessageBoxKind, title: &str, text: &str) -> bool {
        (self.message_box)(kind, title, text)
    }

    fn show_notification(&mut self, title: &str, text: &str) {
        (self.notifier)(title, text);
    }
}
