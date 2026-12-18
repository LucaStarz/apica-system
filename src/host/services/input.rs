//! The keyboard, the mouse and the gamepads.

use crate::host::types::{GamepadState, KeyState};

/// The keyboard, the mouse and the gamepads.
pub trait InputHost {
    fn is_key_just_released(&self, key: u64) -> bool;
    fn is_key_released(&self, key: u64) -> bool;
    fn is_key_just_pressed(&self, key: u64) -> bool;
    fn is_key_pressed(&self, key: u64) -> bool;
    /// Gives the action `name` its keys and its gamepad buttons, in place of those it had.
    fn bind_action(&mut self, name: &str, keys: Vec<u64>, buttons: Vec<u64>);
    /// State of the action `name`, `None` when it is not bound.
    fn action_state(&self, name: &str) -> Option<KeyState>;

    /// Cursor position in logical (renderer) coordinates.
    fn get_mouse_position(&self) -> (f64, f64);
    /// Movement of the cursor since the last frame, in logical coordinates.
    fn get_mouse_delta(&self) -> (f64, f64);
    /// Wheel movement during the last frame, in lines (positive: away from the user).
    fn get_mouse_wheel(&self) -> f64;
    fn is_mouse_button_just_released(&self, button: u64) -> bool;
    fn is_mouse_button_released(&self, button: u64) -> bool;
    fn is_mouse_button_just_pressed(&self, button: u64) -> bool;
    fn is_mouse_button_pressed(&self, button: u64) -> bool;

    /// The next character typed during this frame (`APICA::GetCharPressed`), `None`
    /// when there is none left.
    fn next_typed_char(&mut self) -> Option<char>;
    /// Gamepad `pad` (0 for the first one), `None` when it is not connected.
    fn gamepad(&self, pad: u64) -> Option<&GamepadState>;
    /// Makes gamepad `pad` vibrate at `strength` (0 to 1) for `seconds`, replacing its
    /// vibration; nothing happens without such a gamepad.
    fn vibrate_gamepad(&mut self, pad: u64, strength: f64, seconds: f64);
    /// The key pressed last during this frame (a member of `APICA::Key`), `None` without
    /// one.
    fn last_key_pressed(&self) -> Option<u64>;
    /// What the key `key` types on the keyboard of the user, `None` when it is not known.
    fn key_label(&self, key: u64) -> Option<char>;
    fn input_extras(&self) -> &crate::host::input::InputExtras;
    fn key_state(&self, key: u64) -> Option<KeyState>;
    fn mouse_button_state(&self, button: u64) -> Option<KeyState>;
    /// The keys held down, in increasing order.
    fn pressed_keys(&self) -> Vec<u64>;
}
