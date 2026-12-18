//! The window as the windowed system reports it, and what the applications ask of it
//! (`APICA::SetWindowPosition`, `APICA::SetTargetFPS`…). Without a window, the requests are
//! kept and nothing reports anything back.

use crate::host::render::images::Picture;
use apica_common::constants::enums::{ApicaCursorShape, ApicaScalingMode};
use std::sync::Arc;

/// A screen connected to the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Monitor {
    /// Size in physical pixels.
    pub width: u32,
    pub height: u32,
    /// Images per second, `0` when it is not known.
    pub refresh_rate: u32,
}

/// What the window is asked to become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowMode {
    Minimized,
    Maximized,
    /// Neither minimized nor maximized.
    Restored,
}

/// What the windowed system reports after each frame, and what it is asked to do.
#[derive(Debug, Clone)]
pub struct WindowState {
    pub monitors: Vec<Monitor>,
    /// Position of the window on the desktop, in physical pixels.
    pub position: (i32, i32),
    pub minimized: bool,
    pub maximized: bool,
    /// Physical pixels of a logical one on the screen of the window.
    pub dpi_scale: f64,
    /// Whether the cursor is over the window.
    pub mouse_inside: bool,
    pub requests: WindowRequests,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            monitors: Vec::new(),
            position: (0, 0),
            minimized: false,
            maximized: false,
            dpi_scale: 1.0,
            mouse_inside: false,
            requests: WindowRequests::default(),
        }
    }
}

/// What the applications asked of the window during the frame, carried out after it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowRequests {
    /// Physical pixels on the desktop.
    pub position: Option<(i32, i32)>,
    /// Centred on its screen.
    pub center: bool,
    pub mode: Option<WindowMode>,
    /// Flashes in the task bar until the user looks at it.
    pub attention: bool,
    /// Where the cursor goes, in logical pixels.
    pub mouse_position: Option<(f64, f64)>,
}

/// What an application chose for the window: it is given back when the application resumes.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowPrefs {
    /// Most frames per second, `0` for no limit.
    pub target_fps: u32,
    pub vsync: bool,
    pub scaling_mode: ApicaScalingMode,
    /// Keeps the screen from going to sleep.
    pub keep_screen_on: bool,
    /// Keeps the cursor in the window.
    pub mouse_locked: bool,
    pub cursor: ApicaCursorShape,
    /// Image of the cursor in place of `cursor`.
    pub cursor_image: Option<Arc<Picture>>,
    /// Icon of the window, the system's when `None`.
    pub icon: Option<Arc<Picture>>,
}

impl Default for WindowPrefs {
    fn default() -> Self {
        Self {
            target_fps: 0,
            vsync: true,
            scaling_mode: ApicaScalingMode::Fit,
            keep_screen_on: false,
            mouse_locked: false,
            cursor: ApicaCursorShape::Default,
            cursor_image: None,
            icon: None,
        }
    }
}

/// How the logical area is shown in a window: `(scale_x, scale_y, offset_x, offset_y)`, a
/// logical point `p` being drawn at `p * scale + offset` in physical pixels. A logical size of
/// zero on an axis is the window's.
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn logical_viewport(
    window_size: (u32, u32),
    logical_size: (u32, u32),
    mode: ApicaScalingMode,
) -> (f32, f32, f32, f32) {
    let win_w = window_size.0.max(1) as f32;
    let win_h = window_size.1.max(1) as f32;
    let log_w = if logical_size.0 == 0 { win_w } else { logical_size.0 as f32 };
    let log_h = if logical_size.1 == 0 { win_h } else { logical_size.1 as f32 };
    let (sx, sy) = match mode {
        ApicaScalingMode::Fit => {
            let scale = (win_w / log_w).min(win_h / log_h);
            (scale, scale)
        }
        ApicaScalingMode::Stretch => (win_w / log_w, win_h / log_h),
        ApicaScalingMode::Integer => {
            let fit = (win_w / log_w).min(win_h / log_h);
            // Smaller than the area: shown smaller, not cut.
            let scale = if fit >= 1.0 { fit.floor() } else { fit };
            (scale, scale)
        }
    };
    if mode == ApicaScalingMode::Stretch {
        // Filled to the edges, whatever the rounding.
        return (sx, sy, 0.0, 0.0);
    }
    let offset_x = (win_w - log_w * sx) * 0.5;
    let offset_y = (win_h - log_h * sy) * 0.5;
    (sx, sy, offset_x, offset_y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_modes() {
        // 320x180 in 1280x800.
        assert_eq!(logical_viewport((1280, 800), (320, 180), ApicaScalingMode::Fit), (4.0, 4.0, 0.0, 40.0));
        assert_eq!(logical_viewport((1280, 800), (320, 180), ApicaScalingMode::Stretch), (4.0, 800.0 / 180.0, 0.0, 0.0));
        // 300x200 in 1000x700: 3.33 fits, 3 is whole.
        assert_eq!(logical_viewport((1000, 700), (300, 200), ApicaScalingMode::Integer), (3.0, 3.0, 50.0, 50.0));
        // Too large for the window: shown smaller.
        let (scale, _, _, _) = logical_viewport((100, 100), (200, 200), ApicaScalingMode::Integer);
        assert_eq!(scale, 0.5);
        // Without a logical size, the window's.
        assert_eq!(logical_viewport((640, 480), (0, 0), ApicaScalingMode::Fit), (1.0, 1.0, 0.0, 0.0));
    }
}
