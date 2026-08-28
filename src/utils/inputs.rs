use winit::keyboard::ModifiersState;

pub const KEYS_LENGTH: usize = 256;

#[derive(Copy, Clone)]
pub struct InputsMessage {
    pub keys: [bool; KEYS_LENGTH],
    pub keys_modifier: ModifiersState,
    pub mouse_position: (f64, f64),
}

impl InputsMessage {
    pub fn new() -> InputsMessage {
        InputsMessage {
            keys: [false; KEYS_LENGTH],
            keys_modifier: ModifiersState::default(),
            mouse_position: (0.0, 0.0),
        }
    }
}