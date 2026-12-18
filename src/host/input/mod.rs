//! What the host follows of the keyboard and the mouse beyond their state: repeated keys,
//! held keys, double clicks, drags (`APICA::IsKeyRepeated`, `APICA::IsDoubleClicked`…).

pub mod actions;

use crate::host::types::KeyState;
use apica_common::constants::enums::ApicaInputDevice;
use std::collections::{HashMap, HashSet};

/// Most seconds between the two presses of a double click.
pub const DOUBLE_CLICK_SECONDS: f64 = 0.4;
/// Farthest the cursor goes between the two presses of a double click, in logical pixels.
pub const DOUBLE_CLICK_DISTANCE: f64 = 6.0;
/// Distance from the press, in logical pixels, from which the cursor drags.
pub const DRAG_DISTANCE: f64 = 4.0;

/// A press of a mouse button.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    /// `InputExtras::clock` at the press.
    time: f64,
    position: (f64, f64),
}

#[derive(Debug, Clone)]
pub struct InputExtras {
    /// Seconds since the start of the system, the frames added up.
    clock: f64,
    /// Keys whose press repeated during the frame (held down).
    repeated_keys: HashSet<u64>,
    /// What was typed during the frame (`APICA::GetTypedText`).
    pub typed_text: String,
    /// Seconds each key held down has been, from its press.
    hold_times: HashMap<u64, f64>,
    /// Last press of each mouse button.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    presses: HashMap<u64, Press>,
    /// Buttons pressed a second time during the frame.
    double_clicked: HashSet<u64>,
    /// Where each mouse button was pressed last.
    pressed_at: HashMap<u64, (f64, f64)>,
    /// Where the last press of a mouse button was.
    pub drag_start: (f64, f64),
    /// Horizontal wheel movement accumulated during the frame, in lines (positive: right).
    pub mouse_wheel_x: f64,
    pub last_device: ApicaInputDevice,
}

impl Default for InputExtras {
    fn default() -> Self {
        Self {
            clock: 0.0,
            repeated_keys: HashSet::new(),
            typed_text: String::new(),
            hold_times: HashMap::new(),
            #[cfg_attr(not(feature = "gui"), allow(dead_code))]
            presses: HashMap::new(),
            double_clicked: HashSet::new(),
            pressed_at: HashMap::new(),
            drag_start: (0.0, 0.0),
            mouse_wheel_x: 0.0,
            last_device: ApicaInputDevice::Keyboard,
        }
    }
}

impl InputExtras {
    /// A key was pressed (`repeat`: the press of a key held down).
    pub fn key_pressed(&mut self, key: u64, repeat: bool) {
        self.last_device = ApicaInputDevice::Keyboard;
        if repeat {
            self.repeated_keys.insert(key);
        }
    }

    /// A mouse button was pressed with the cursor at `position`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn button_pressed(&mut self, button: u64, position: (f64, f64)) {
        self.last_device = ApicaInputDevice::Mouse;
        self.drag_start = position;
        self.pressed_at.insert(button, position);
        let press = Press { time: self.clock, position };
        match self.presses.get(&button) {
            Some(last)
                if press.time - last.time <= DOUBLE_CLICK_SECONDS
                    && distance(press.position, last.position) <= DOUBLE_CLICK_DISTANCE =>
            {
                self.double_clicked.insert(button);
                // A third press starts another double click.
                self.presses.remove(&button);
            }
            _ => {
                self.presses.insert(button, press);
            }
        }
    }

    /// Starts a frame `delta_time` seconds after the previous one, `keys` holding the state of
    /// every key.
    pub fn begin_frame(&mut self, delta_time: f64, keys: &HashMap<u64, KeyState>) {
        self.clock += delta_time;
        self.hold_times.retain(|key, _| keys.get(key).is_some_and(|state| state.pressed));
        for (&key, state) in keys {
            if state.pressed {
                let held = self.hold_times.entry(key).or_insert(0.0);
                // Pressed during this frame: no time yet.
                if !state.just_pressed {
                    *held += delta_time;
                }
            }
        }
    }

    pub fn end_frame(&mut self) {
        self.repeated_keys.clear();
        self.typed_text.clear();
        self.double_clicked.clear();
        self.mouse_wheel_x = 0.0;
    }

    /// Whether the key was pressed or its press repeated during the frame.
    pub fn is_key_repeated(&self, key: u64, state: Option<&KeyState>) -> bool {
        state.is_some_and(|state| state.just_pressed) || self.repeated_keys.contains(&key)
    }

    pub fn hold_time(&self, key: u64) -> f64 {
        self.hold_times.get(&key).copied().unwrap_or(0.0)
    }

    pub fn is_double_clicked(&self, button: u64) -> bool {
        self.double_clicked.contains(&button)
    }

    /// Whether the button is held down and the cursor went far enough from its press.
    pub fn is_dragging(&self, button: u64, state: Option<&KeyState>, mouse: (f64, f64)) -> bool {
        state.is_some_and(|state| state.pressed)
            && self.pressed_at.get(&button).is_some_and(|&start| distance(mouse, start) >= DRAG_DISTANCE)
    }
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: u64 = 0;

    fn pressed() -> KeyState {
        KeyState { pressed: true, just_pressed: false, just_released: false }
    }

    #[test]
    fn double_clicks() {
        let mut input = InputExtras::default();
        input.button_pressed(LEFT, (10.0, 10.0));
        assert!(!input.is_double_clicked(LEFT));
        input.begin_frame(0.2, &HashMap::new());
        input.button_pressed(LEFT, (12.0, 10.0));
        assert!(input.is_double_clicked(LEFT));
        input.end_frame();
        // A third press starts again.
        input.begin_frame(0.1, &HashMap::new());
        input.button_pressed(LEFT, (12.0, 10.0));
        assert!(!input.is_double_clicked(LEFT));
        // Too late.
        input.begin_frame(0.5, &HashMap::new());
        input.button_pressed(LEFT, (12.0, 10.0));
        assert!(!input.is_double_clicked(LEFT));
    }

    #[test]
    fn drags_and_held_keys() {
        let mut input = InputExtras::default();
        input.button_pressed(LEFT, (10.0, 10.0));
        assert!(!input.is_dragging(LEFT, Some(&pressed()), (12.0, 10.0)));
        assert!(input.is_dragging(LEFT, Some(&pressed()), (20.0, 10.0)));
        assert!(!input.is_dragging(LEFT, None, (20.0, 10.0)));

        let mut keys = HashMap::from([(7, KeyState { just_pressed: true, ..pressed() })]);
        input.begin_frame(0.5, &keys);
        assert_eq!(input.hold_time(7), 0.0);
        keys.insert(7, pressed());
        input.begin_frame(0.5, &keys);
        input.begin_frame(0.25, &keys);
        assert_eq!(input.hold_time(7), 0.75);
        keys.clear();
        input.begin_frame(0.5, &keys);
        assert_eq!(input.hold_time(7), 0.0);
    }
}
