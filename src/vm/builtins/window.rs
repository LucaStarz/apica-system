//! The window, the monitors, the clipboard, the messages to the user.

use std::sync::Arc;
use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::enums::{ApicaMessageBoxKind, ApicaScalingMode};
use apica_common::operations::builtins::functions::{
    arg, extract_color, extract_str, extract_u64, float_value, uint_value,
};
use apica_common::results::{Element, OperationResult};
use apica_common::values::Value;
use crate::host::{Host, LogLevel};
use crate::host::window::WindowMode;
use super::arguments::{
    bool_value, boolean, clamp_dimension, extract_bool, extract_i64, int_value, invalid, member,
    null, string, uint,
};
use super::files::file_error;

/// The window and the clipboard.
pub(super) fn window_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::SetWindowTitle => {
            let title = extract_str(arg(args, 0, "SetWindowTitle")?, "SetWindowTitle")?;
            host.set_window_title(title);
            Ok(Element::init(Value::Null))
        }
        B::SetWindowResizable => {
            let res = extract_bool(arg(args, 0, "SetWindowResizable")?, "SetWindowResizable")?;
            host.set_window_resizable(res);
            Ok(Element::init(Value::Null))
        }
        B::SetWindowClearColor => {
            // The window is opaque: the alpha of the colour is ignored.
            let (r, g, b, _) = extract_color(arg(args, 0, "SetWindowClearColor")?, "SetWindowClearColor")?;
            host.set_window_clear_color(r, g, b);
            Ok(Element::init(Value::Null))
        }
        B::SetWindowSize => {
            let w = extract_u64(arg(args, 0, "SetWindowSize")?, "SetWindowSize")?;
            let h = extract_u64(arg(args, 1, "SetWindowSize")?, "SetWindowSize")?;
            let (w, h) = (clamp_dimension(w), clamp_dimension(h));
            host.set_window_size(w, h);
            Ok(Element::init(Value::Null))
        }

        B::GetWindowWidth => uint_value(host.get_window_size().0.into()),
        B::GetWindowHeight => uint_value(host.get_window_size().1.into()),
        B::GetRendererWidth => uint_value(host.get_renderer_size().0.into()),
        B::GetRendererHeight => uint_value(host.get_renderer_size().1.into()),
        B::SetFullscreen => {
            host.set_fullscreen(extract_bool(arg(args, 0, "SetFullscreen")?, "SetFullscreen")?);
            Ok(Element::init(Value::Null))
        }
        B::IsFullscreen => bool_value(host.is_fullscreen()),
        B::SetCursorVisible => {
            host.set_cursor_visible(extract_bool(arg(args, 0, "SetCursorVisible")?, "SetCursorVisible")?);
            Ok(Element::init(Value::Null))
        }
        B::GetClipboardText => Ok(Element::init(Value::String(host.get_clipboard_text().map(Into::into)))),
        B::SetClipboardText => {
            let text = extract_str(arg(args, 0, "SetClipboardText")?, "SetClipboardText")?;
            // The desktop may refuse: the application goes on without the clipboard.
            if let Err(reason) = host.set_clipboard_text(text) {
                host.log(LogLevel::Warning, &format!("{reason} in `APICA::SetClipboardText`"), true);
            }
            Ok(Element::init(Value::Null))
        }
        B::IsWindowFocused => bool_value(host.is_window_focused()),
        _ => unreachable!("routed by the caller"),
    }
}

/// Most frames per second an application asks for.
const MAX_TARGET_FPS: u64 = 1000;

const MAX_ICON_SIZE: u32 = 1024;

/// The monitors, the place of the window, its frames, the messages to the user.
pub(super) fn screen_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {
        // Window and screen.
        B::GetMonitorCount => uint_value(host.window_state().monitors.len() as u64),
        B::GetMonitorWidth | B::GetMonitorHeight | B::GetMonitorRefreshRate => {
            let index = uint(args, 0, name)?;
            let monitor = usize::try_from(index).ok().and_then(|i| host.window_state().monitors.get(i).copied());
            uint_value(monitor.map_or(0, |m| {
                u64::from(match bytecode {
                    B::GetMonitorWidth => m.width,
                    B::GetMonitorHeight => m.height,
                    _ => m.refresh_rate,
                })
            }))
        }
        B::SetWindowPosition => {
            let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let x = clamp(extract_i64(arg(args, 0, name)?, name)?);
            let y = clamp(extract_i64(arg(args, 1, name)?, name)?);
            host.window_state_mut().requests.position = Some((x, y));
            null()
        }
        B::GetWindowX => int_value(i64::from(host.window_state().position.0)),
        B::GetWindowY => int_value(i64::from(host.window_state().position.1)),
        B::CenterWindow => {
            host.window_state_mut().requests.center = true;
            null()
        }
        B::SetTargetFPS => {
            let fps = uint(args, 0, name)?;
            if fps > MAX_TARGET_FPS {
                return Err(invalid("rate", format!("expected at most {MAX_TARGET_FPS} frames per second (0 for no limit)"), name));
            }
            host.app_extras_mut().window.target_fps = fps as u32;
            null()
        }
        B::SetVSync => {
            host.app_extras_mut().window.vsync = boolean(args, 0, name)?;
            null()
        }
        B::SetWindowIcon => {
            let path = string(args, 0, name)?;
            let picture = host.read_picture(path).map_err(|reason| file_error(reason, name))?;
            if picture.width > MAX_ICON_SIZE || picture.height > MAX_ICON_SIZE {
                return Err(invalid("icon", format!("expected at most {MAX_ICON_SIZE} pixels on each side"), name));
            }
            host.app_extras_mut().window.icon = Some(Arc::new(picture));
            null()
        }
        B::MinimizeWindow | B::MaximizeWindow | B::RestoreWindow => {
            let mode = match bytecode {
                B::MinimizeWindow => WindowMode::Minimized,
                B::MaximizeWindow => WindowMode::Maximized,
                _ => WindowMode::Restored,
            };
            host.window_state_mut().requests.mode = Some(mode);
            null()
        }
        B::IsWindowMinimized => bool_value(host.window_state().minimized),
        B::IsWindowMaximized => bool_value(host.window_state().maximized),
        B::RequestWindowAttention => {
            host.window_state_mut().requests.attention = true;
            null()
        }
        B::SetRendererSize => {
            let width = u32::try_from(uint(args, 0, name)?).unwrap_or(u32::MAX);
            let height = u32::try_from(uint(args, 1, name)?).unwrap_or(u32::MAX);
            host.set_logical_size(width, height);
            null()
        }
        B::SetScalingMode => {
            host.app_extras_mut().window.scaling_mode = member(args, 0, ApicaScalingMode::from_u64, "ScalingMode", name)?;
            null()
        }
        B::SetKeepScreenOn => {
            host.app_extras_mut().window.keep_screen_on = boolean(args, 0, name)?;
            null()
        }
        B::GetDPIScale => float_value(host.window_state().dpi_scale),
        B::MessageBox => {
            let kind = member(args, 0, ApicaMessageBoxKind::from_u64, "MessageBoxKind", name)?;
            let (title, text) = (string(args, 1, name)?, string(args, 2, name)?);
            bool_value(host.message_box(kind, title, text))
        }

        // System.
        B::ShowNotification => {
            let (title, text) = (string(args, 0, name)?, string(args, 1, name)?);
            host.show_notification(title, text);
            null()
        }
        _ => unreachable!("routed by the caller"),
    }
}
