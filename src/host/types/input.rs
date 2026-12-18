//! Keys and gamepads.

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct KeyState {
    pub pressed: bool,
    pub just_pressed: bool,
    pub just_released: bool,
}

impl KeyState {
    /// Records a press (`true`) or release event of the key or button.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn update(&mut self, is_pressed: bool) {
        if is_pressed {
            self.just_pressed |= !self.pressed;
        } else {
            self.just_released |= self.pressed;
        }
        self.pressed = is_pressed;
    }
}

/// A vibration asked by `APICA::VibrateGamepad`, replacing the one of the gamepad; a
/// strength or a duration of zero stops it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vibration {
    pub pad: u64,
    /// From 0 to 1.
    pub strength: f64,
    pub seconds: f64,
}

/// Buttons and axes of a gamepad (`APICA::IsGamepadButtonPressed`…).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GamepadState {
    pub connected: bool,
    /// Members of `APICA::GamepadButton`.
    pub buttons: HashMap<u64, KeyState>,
    /// Members of `APICA::GamepadAxis`, from -1 to 1 (0 to 1 for triggers).
    pub axes: HashMap<u64, f64>,
    /// Name given by the gamepad.
    pub name: String,
    /// Button pressed last during the frame.
    pub last_button: Option<u64>,
}
