use winit::keyboard::ModifiersState;
use crate::utils::inputs::{InputsMessage, KEYS_LENGTH};

#[derive(Copy, Clone, PartialEq, Eq)]
pub enum KeyState {
    Released, JustReleased, Pressed, JustPressed
}

pub struct InputsSnapshot {
    keys: [KeyState; KEYS_LENGTH],
    keys_modifier: ModifiersState,
    mouse_position: (f64, f64),
}

impl InputsSnapshot {
    pub fn new() -> InputsSnapshot {
        InputsSnapshot {
            keys: [KeyState::Released; KEYS_LENGTH],
            keys_modifier: ModifiersState::default(),
            mouse_position: (0.0, 0.0),
        }
    }

    pub fn set_data(&mut self, data: Box<InputsMessage>) {
        self.keys_modifier = data.keys_modifier;
        for i in 0..KEYS_LENGTH {
            self.keys[i] = match (data.keys[i], self.keys[i]) {
                (true, KeyState::Released | KeyState::JustReleased) => KeyState::JustPressed,
                (true, _) => KeyState::Pressed,

                (false, KeyState::Pressed | KeyState::JustPressed) => KeyState::JustReleased,
                (false, _) => KeyState::Released,
            };
        }

        self.mouse_position = data.mouse_position;
    }

    pub fn is_key_state(&self, key: usize, state: KeyState) -> Option<bool> {
        match self.keys.get(key) {
            Some(key_state) => Some(*key_state == state),
            None => None
        }
    }
}