//! The keyboard, the mouse and the gamepads.

use apica_common::constants::input::gamepad::MAX_GAMEPADS;
use apica_common::constants::input::keys::ApicaKey;
use crate::host::InputHost;
use crate::host::input::InputExtras;
use crate::host::types::{GamepadState, KeyState, Vibration};
use super::HeadlessHost;

impl HeadlessHost {
    /// Stops the gamepads the current application made vibrate.
    pub(super) fn stop_vibrations(&mut self) {
        self.vibrations.clear();
        if std::mem::take(&mut self.has_vibrated) {
            self.vibrations
                .extend((0..MAX_GAMEPADS).map(|pad| Vibration { pad, strength: 0.0, seconds: 0.0 }));
        }
    }

    #[cfg(feature = "gui")]
    pub fn take_vibrations(&mut self) -> Vec<Vibration> {
        std::mem::take(&mut self.vibrations)
    }

    /// Forgets the last position of the cursor: it did not move to where it is (it
    /// entered the window, or the logical coordinates changed).
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn reset_mouse_delta(&mut self) {
        self.previous_mouse_position = self.mouse_position;
    }

    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn push_key_event(&mut self, key_code: u64, is_pressed: bool) {
        let state = self.keys.entry(key_code).or_default();
        // A key held down repeats its press event.
        if is_pressed && !state.pressed {
            self.last_key_pressed = Some(key_code);
        }
        if is_pressed {
            self.input.key_pressed(key_code, state.pressed);
        }
        state.update(is_pressed);
    }

    /// Remembers what a key types without modifiers (`APICA::GetKeyName`). Only the
    /// letters of a QWERTY keyboard move from one layout to another in a way worth
    /// showing: the other keys keep the name of `ApicaKey`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn learn_key_label(&mut self, key_code: u64, label: &str) {
        let is_letter = ApicaKey::from_u64(key_code).is_some_and(|key| key.letter().is_some());
        let mut chars = label.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && is_letter && c.is_ascii_graphic()
        {
            self.key_labels.insert(key_code, c.to_ascii_uppercase());
        }
    }

    /// `button` is a member of `APICA::MouseButton`.
    #[cfg(feature = "gui")]
    pub fn push_mouse_button_event(&mut self, button: u64, is_pressed: bool) {
        if is_pressed {
            self.input.button_pressed(button, self.mouse_position);
        }
        self.mouse_buttons.entry(button).or_default().update(is_pressed);
    }

    /// A character typed by the user, given to `APICA::GetCharPressed`; control
    /// characters are left out.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn push_typed_char(&mut self, c: char) {
        /// More characters in one frame are typed too fast to matter.
        const MAX_TYPED_CHARS: usize = 64;
        if !c.is_control() && self.typed_chars.len() < MAX_TYPED_CHARS {
            self.typed_chars.push_back(c);
            self.input.typed_text.push(c);
        }
    }

    /// The state of gamepad `pad`, created when needed.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn gamepad_mut(&mut self, pad: usize) -> &mut GamepadState {
        if self.gamepads.len() <= pad {
            self.gamepads.resize_with(pad + 1, GamepadState::default);
        }
        &mut self.gamepads[pad]
    }

    pub fn end_frame_inputs(&mut self) {
        let pads = self.gamepads.iter_mut().flat_map(|pad| pad.buttons.values_mut());
        for state in self.keys.values_mut().chain(self.mouse_buttons.values_mut()).chain(pads) {
            state.just_pressed = false;
            state.just_released = false;
        }
        self.mouse_wheel = 0.0;
        self.previous_mouse_position = self.mouse_position;
        self.typed_chars.clear();
        self.last_key_pressed = None;
        self.input.end_frame();
        for pad in &mut self.gamepads {
            pad.last_button = None;
        }
    }
}

impl InputHost for HeadlessHost {
    fn is_key_just_released(&self, key: u64) -> bool {
        self.keys.get(&key).is_some_and(|k| k.just_released)
    }

    fn is_key_released(&self, key: u64) -> bool {
        self.keys.get(&key).is_none_or(|k| !k.pressed)
    }

    fn is_key_just_pressed(&self, key: u64) -> bool {
        self.keys.get(&key).is_some_and(|k| k.just_pressed)
    }

    fn is_key_pressed(&self, key: u64) -> bool {
        self.keys.get(&key).is_some_and(|k| k.pressed)
    }

    fn bind_action(&mut self, name: &str, keys: Vec<u64>, buttons: Vec<u64>) {
        self.actions.bind(name, keys, buttons);
    }

    fn action_state(&self, name: &str) -> Option<KeyState> {
        self.actions.state(name, &self.keys, &self.gamepads)
    }

    fn get_mouse_position(&self) -> (f64, f64) {
        self.mouse_position
    }

    fn get_mouse_delta(&self) -> (f64, f64) {
        (
            self.mouse_position.0 - self.previous_mouse_position.0,
            self.mouse_position.1 - self.previous_mouse_position.1,
        )
    }

    fn get_mouse_wheel(&self) -> f64 {
        self.mouse_wheel
    }

    fn is_mouse_button_just_released(&self, button: u64) -> bool {
        self.mouse_buttons.get(&button).is_some_and(|b| b.just_released)
    }

    fn is_mouse_button_released(&self, button: u64) -> bool {
        self.mouse_buttons.get(&button).is_none_or(|b| !b.pressed)
    }

    fn is_mouse_button_just_pressed(&self, button: u64) -> bool {
        self.mouse_buttons.get(&button).is_some_and(|b| b.just_pressed)
    }

    fn is_mouse_button_pressed(&self, button: u64) -> bool {
        self.mouse_buttons.get(&button).is_some_and(|b| b.pressed)
    }

    fn next_typed_char(&mut self) -> Option<char> {
        self.typed_chars.pop_front()
    }

    fn last_key_pressed(&self) -> Option<u64> {
        self.last_key_pressed
    }

    fn key_label(&self, key: u64) -> Option<char> {
        self.key_labels.get(&key).copied()
    }

    fn gamepad(&self, pad: u64) -> Option<&GamepadState> {
        let pad = usize::try_from(pad).ok()?;
        self.gamepads.get(pad).filter(|state| state.connected)
    }

    fn vibrate_gamepad(&mut self, pad: u64, strength: f64, seconds: f64) {
        if self.gamepad(pad).is_some() {
            self.has_vibrated = true;
            self.vibrations.push(Vibration { pad, strength, seconds });
        }
    }

    fn input_extras(&self) -> &InputExtras {
        &self.input
    }

    fn key_state(&self, key: u64) -> Option<KeyState> {
        self.keys.get(&key).copied()
    }

    fn mouse_button_state(&self, button: u64) -> Option<KeyState> {
        self.mouse_buttons.get(&button).copied()
    }

    fn pressed_keys(&self) -> Vec<u64> {
        let mut keys: Vec<u64> = self.keys.iter().filter(|(_, state)| state.pressed).map(|(&key, _)| key).collect();
        keys.sort_unstable();
        keys
    }
}
