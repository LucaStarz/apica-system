//! Gamepads of the windowed system, read with gilrs and numbered from 0 in the order
//! they connect (`APICA::MAX_GAMEPADS` at most).

use crate::host::HeadlessHost;
use apica_common::constants::gamepad::{ApicaGamepadAxis, ApicaGamepadButton, MAX_GAMEPADS};
use gilrs::{Axis, Button, EventType, GamepadId, Gilrs};

pub struct GamepadInput {
    gilrs: Gilrs,
    /// The gamepad of each number, `None` when the number is free.
    slots: Vec<Option<GamepadId>>,
}

impl GamepadInput {
    /// `Err` holds the reason gamepads cannot be read; the applications then see
    /// none.
    pub fn new(host: &mut HeadlessHost) -> Result<Self, String> {
        let gilrs = Gilrs::new().map_err(|e| format!("Gamepads are not available: {e}"))?;
        let mut input = Self { gilrs, slots: vec![None; MAX_GAMEPADS as usize] };
        let connected: Vec<GamepadId> =
            input.gilrs.gamepads().filter(|(_, pad)| pad.is_connected()).map(|(id, _)| id).collect();
        for id in connected {
            input.slot_of(id, host);
        }
        Ok(input)
    }

    /// Number of the gamepad `id`, given the first free one if it has none; `None`
    /// when every number is taken.
    fn slot_of(&mut self, id: GamepadId, host: &mut HeadlessHost) -> Option<usize> {
        if let Some(slot) = self.slots.iter().position(|s| *s == Some(id)) {
            return Some(slot);
        }
        let slot = self.slots.iter().position(Option::is_none)?;
        self.slots[slot] = Some(id);
        let state = host.gamepad_mut(slot);
        *state = Default::default();
        state.connected = true;
        Some(slot)
    }

    /// Gives the host the events of the gamepads since the last call.
    pub fn poll(&mut self, host: &mut HeadlessHost) {
        while let Some(event) = self.gilrs.next_event() {
            if event.event == EventType::Disconnected {
                if let Some(slot) = self.slots.iter().position(|s| *s == Some(event.id)) {
                    self.slots[slot] = None;
                    *host.gamepad_mut(slot) = Default::default();
                }
                continue;
            }
            let Some(slot) = self.slot_of(event.id, host) else {
                continue;
            };
            let pad = host.gamepad_mut(slot);
            match event.event {
                EventType::ButtonPressed(button, _) | EventType::ButtonReleased(button, _) => {
                    if let Some(button) = map_button(button) {
                        let pressed = matches!(event.event, EventType::ButtonPressed(..));
                        pad.buttons.entry(button as u64).or_default().update(pressed);
                    }
                }
                // Analog triggers are buttons with a value for gilrs, axes for Apica.
                EventType::ButtonChanged(button, value, _) => {
                    let axis = match button {
                        Button::LeftTrigger2 => Some(ApicaGamepadAxis::LeftTrigger),
                        Button::RightTrigger2 => Some(ApicaGamepadAxis::RightTrigger),
                        _ => None,
                    };
                    if let Some(axis) = axis {
                        pad.axes.insert(axis as u64, f64::from(value.clamp(0.0, 1.0)));
                    }
                }
                EventType::AxisChanged(axis, value, _) => {
                    if let Some((axis, value)) = map_axis(axis, value) {
                        pad.axes.insert(axis as u64, value);
                    }
                }
                _ => {}
            }
        }
    }
}

fn map_button(button: Button) -> Option<ApicaGamepadButton> {
    use ApicaGamepadButton as B;
    Some(match button {
        Button::South => B::South,
        Button::East => B::East,
        Button::West => B::West,
        Button::North => B::North,
        Button::LeftTrigger => B::LeftBumper,
        Button::RightTrigger => B::RightBumper,
        Button::LeftTrigger2 => B::LeftTrigger,
        Button::RightTrigger2 => B::RightTrigger,
        Button::Select => B::Select,
        Button::Start => B::Start,
        Button::Mode => B::Guide,
        Button::LeftThumb => B::LeftStick,
        Button::RightThumb => B::RightStick,
        Button::DPadUp => B::DpadUp,
        Button::DPadDown => B::DpadDown,
        Button::DPadLeft => B::DpadLeft,
        Button::DPadRight => B::DpadRight,
        _ => return None,
    })
}

/// An Apica axis and its value: gilrs counts up as positive, Apica as negative, like
/// the screen.
fn map_axis(axis: Axis, value: f32) -> Option<(ApicaGamepadAxis, f64)> {
    let value = f64::from(value.clamp(-1.0, 1.0));
    Some(match axis {
        Axis::LeftStickX => (ApicaGamepadAxis::LeftX, value),
        Axis::LeftStickY => (ApicaGamepadAxis::LeftY, -value),
        Axis::RightStickX => (ApicaGamepadAxis::RightX, value),
        Axis::RightStickY => (ApicaGamepadAxis::RightY, -value),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamepad_mapping() {
        assert_eq!(map_button(Button::South), Some(ApicaGamepadButton::South));
        assert_eq!(map_button(Button::LeftTrigger), Some(ApicaGamepadButton::LeftBumper));
        assert_eq!(map_button(Button::RightTrigger2), Some(ApicaGamepadButton::RightTrigger));
        assert_eq!(map_button(Button::C), None);
        assert_eq!(map_axis(Axis::LeftStickY, 1.0), Some((ApicaGamepadAxis::LeftY, -1.0)), "up is negative");
        assert_eq!(map_axis(Axis::RightStickX, 2.0), Some((ApicaGamepadAxis::RightX, 1.0)));
        assert_eq!(map_axis(Axis::DPadX, 1.0), None);
    }
}
