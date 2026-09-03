use std::sync::mpsc::Sender;
use winit::event::{KeyEvent, Modifiers};
use winit::keyboard::{ModifiersState, PhysicalKey};
use winit::platform::scancode::PhysicalKeyExtScancode;
use crate::utils::commands::SystemToVMCommand;
use crate::utils::inputs::{InputsMessage, KEYS_LENGTH};

pub struct InputsSystem {
    data: InputsMessage,
}

impl InputsSystem {
    pub fn new() -> InputsSystem {
        InputsSystem { data: InputsMessage::new() }
    }

    pub fn send_data(&self, sender: &Sender<SystemToVMCommand>) {
        sender.send(SystemToVMCommand::NewInputs(
            Box::new(self.data.clone())
        )).unwrap_or(());
    }

    pub fn handle_modifiers(&mut self, modifiers: Modifiers) {
        self.data.keys_modifier = modifiers.state()
    }

    pub fn modifiers(&self) -> &ModifiersState {
        &self.data.keys_modifier
    }

    pub fn handle_keyboard_input(&mut self, event: KeyEvent) {
        if let PhysicalKey::Code(key_code) = event.physical_key && let Some(scancode) = key_code.to_scancode()
            && (scancode as usize) < KEYS_LENGTH {
            self.data.keys[scancode as usize] = event.state.is_pressed();
        }
    }
    
    pub fn handle_mouse_position(&mut self, x: f64, y: f64) {
        self.data.mouse_position = (x, y);
    }
}