use crate::host::window::logical_viewport;
use apica_common::constants::enums::ApicaScalingMode;
use winit::keyboard::KeyCode;

pub fn map_winit_keycode(code: KeyCode) -> Option<u64> {
    use apica_common::constants::input::keys::ApicaKey as K;
    let k = match code {
        KeyCode::KeyA => K::A,
        KeyCode::KeyB => K::B,
        KeyCode::KeyC => K::C,
        KeyCode::KeyD => K::D,
        KeyCode::KeyE => K::E,
        KeyCode::KeyF => K::F,
        KeyCode::KeyG => K::G,
        KeyCode::KeyH => K::H,
        KeyCode::KeyI => K::I,
        KeyCode::KeyJ => K::J,
        KeyCode::KeyK => K::K,
        KeyCode::KeyL => K::L,
        KeyCode::KeyM => K::M,
        KeyCode::KeyN => K::N,
        KeyCode::KeyO => K::O,
        KeyCode::KeyP => K::P,
        KeyCode::KeyQ => K::Q,
        KeyCode::KeyR => K::R,
        KeyCode::KeyS => K::S,
        KeyCode::KeyT => K::T,
        KeyCode::KeyU => K::U,
        KeyCode::KeyV => K::V,
        KeyCode::KeyW => K::W,
        KeyCode::KeyX => K::X,
        KeyCode::KeyY => K::Y,
        KeyCode::KeyZ => K::Z,

        KeyCode::Digit0 => K::Digit0,
        KeyCode::Digit1 => K::Digit1,
        KeyCode::Digit2 => K::Digit2,
        KeyCode::Digit3 => K::Digit3,
        KeyCode::Digit4 => K::Digit4,
        KeyCode::Digit5 => K::Digit5,
        KeyCode::Digit6 => K::Digit6,
        KeyCode::Digit7 => K::Digit7,
        KeyCode::Digit8 => K::Digit8,
        KeyCode::Digit9 => K::Digit9,

        KeyCode::ArrowUp => K::Up,
        KeyCode::ArrowDown => K::Down,
        KeyCode::ArrowLeft => K::Left,
        KeyCode::ArrowRight => K::Right,

        KeyCode::Space => K::Space,
        KeyCode::Enter => K::Enter,
        KeyCode::Escape => K::Escape,
        KeyCode::Tab => K::Tab,
        KeyCode::Backspace => K::Backspace,
        KeyCode::ShiftLeft => K::LeftShift,
        KeyCode::ShiftRight => K::RightShift,
        KeyCode::ControlLeft => K::LeftCtrl,
        KeyCode::ControlRight => K::RightCtrl,
        KeyCode::AltLeft => K::LeftAlt,
        KeyCode::AltRight => K::RightAlt,

        KeyCode::F1 => K::F1,
        KeyCode::F2 => K::F2,
        KeyCode::F3 => K::F3,
        KeyCode::F4 => K::F4,
        KeyCode::F5 => K::F5,
        KeyCode::F6 => K::F6,
        KeyCode::F7 => K::F7,
        KeyCode::F8 => K::F8,
        KeyCode::F9 => K::F9,
        KeyCode::F10 => K::F10,
        KeyCode::F11 => K::F11,
        KeyCode::F12 => K::F12,
        _ => return None,
    };
    Some(k as u64)
}
/// Member of `APICA::MouseButton` of a winit button.
pub fn map_winit_mouse_button(button: winit::event::MouseButton) -> Option<u64> {
    use apica_common::constants::input::mouse_buttons::ApicaMouseButton as M;
    use winit::event::MouseButton;
    let b = match button {
        MouseButton::Left => M::Left,
        MouseButton::Right => M::Right,
        MouseButton::Middle => M::Middle,
        MouseButton::Back => M::Back,
        MouseButton::Forward => M::Forward,
        MouseButton::Other(_) => return None,
    };
    Some(b as u64)
}

/// Pixels of a touchpad scroll counted as one wheel line.
pub const PIXELS_PER_WHEEL_LINE: f64 = 20.0;

/// Logical (renderer) coordinates of a point of the window, in physical pixels:
/// undoes the scale and the centring of the logical viewport.
pub fn window_to_logical(
    position: (f64, f64),
    window_size: (u32, u32),
    logical_size: (u32, u32),
    mode: ApicaScalingMode,
) -> (f64, f64) {
    let (sx, sy, ox, oy) = logical_viewport(window_size, logical_size, mode);
    (
        (position.0 - f64::from(ox)) / f64::from(sx),
        (position.1 - f64::from(oy)) / f64::from(sy),
    )
}

/// The point of the window, in physical pixels, of a logical point: the inverse of
/// [`window_to_logical`].
pub fn logical_to_window(
    position: (f64, f64),
    window_size: (u32, u32),
    logical_size: (u32, u32),
    mode: ApicaScalingMode,
) -> (f64, f64) {
    let (sx, sy, ox, oy) = logical_viewport(window_size, logical_size, mode);
    (position.0 * f64::from(sx) + f64::from(ox), position.1 * f64::from(sy) + f64::from(oy))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIT: ApicaScalingMode = ApicaScalingMode::Fit;

    #[test]
    fn window_to_logical_undoes_the_viewport() {
        // 320x180 shown in 1280x800: scale 4, 40 px bands above and below.
        assert_eq!(window_to_logical((0.0, 40.0), (1280, 800), (320, 180), FIT), (0.0, 0.0));
        assert_eq!(window_to_logical((640.0, 400.0), (1280, 800), (320, 180), FIT), (160.0, 90.0));
        // Outside the viewport: negative coordinates.
        assert_eq!(window_to_logical((0.0, 0.0), (1280, 800), (320, 180), FIT), (0.0, -10.0));
        assert_eq!(logical_to_window((160.0, 90.0), (1280, 800), (320, 180), FIT), (640.0, 400.0));
    }
}
