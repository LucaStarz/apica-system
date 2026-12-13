//! Named actions of `APICA::BindAction`: what the user does (`"jump"`), whatever the key or the
//! gamepad button that does it.

use std::collections::HashMap;

use crate::host::types::{GamepadState, KeyState};

/// Keys (`APICA::Key`) and gamepad buttons (`APICA::GamepadButton`) of each action.
#[derive(Debug, Clone, Default)]
pub struct Actions {
    bindings: HashMap<String, (Vec<u64>, Vec<u64>)>,
}

impl Actions {
    /// Replaces the bindings of the action `name`.
    pub fn bind(&mut self, name: &str, keys: Vec<u64>, buttons: Vec<u64>) {
        self.bindings.insert(name.to_string(), (keys, buttons));
    }

    /// State of the action `name`, `None` when it has no bindings. It is pressed while one of
    /// its keys or buttons is (on any gamepad): pressing a second one is not a new press.
    pub fn state(&self, name: &str, keys: &HashMap<u64, KeyState>, gamepads: &[GamepadState]) -> Option<KeyState> {
        let (bound_keys, bound_buttons) = self.bindings.get(name)?;
        let states = bound_keys.iter().filter_map(|key| keys.get(key)).chain(
            gamepads
                .iter()
                .filter(|pad| pad.connected)
                .flat_map(|pad| bound_buttons.iter().filter_map(|button| pad.buttons.get(button))),
        );
        let (mut pressed, mut was_pressed, mut tapped) = (false, false, false);
        for state in states {
            pressed |= state.pressed;
            was_pressed |= (state.pressed && !state.just_pressed) || (!state.just_pressed && state.just_released);
            // Pressed and released within the frame.
            tapped |= !state.pressed && state.just_pressed;
        }
        Some(KeyState {
            pressed,
            just_pressed: (pressed || tapped) && !was_pressed,
            just_released: (was_pressed || tapped) && !pressed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_action_joins_its_keys_and_buttons() {
        let mut actions = Actions::default();
        actions.bind("jump", vec![1, 2], vec![7]);
        let mut keys: HashMap<u64, KeyState> = HashMap::new();
        let mut pad = GamepadState { connected: true, ..Default::default() };
        let state = |actions: &Actions, keys: &HashMap<u64, KeyState>, pad: &GamepadState| {
            let state = actions.state("jump", keys, std::slice::from_ref(pad)).unwrap();
            (state.pressed, state.just_pressed, state.just_released)
        };
        assert!(actions.state("run", &keys, &[]).is_none());
        assert_eq!(state(&actions, &keys, &pad), (false, false, false));

        keys.entry(1).or_default().update(true);
        assert_eq!(state(&actions, &keys, &pad), (true, true, false));
        keys.get_mut(&1).unwrap().just_pressed = false;
        // A second binding pressed, then the first one released: the action goes on.
        pad.buttons.entry(7).or_default().update(true);
        assert_eq!(state(&actions, &keys, &pad), (true, false, false));
        pad.buttons.get_mut(&7).unwrap().just_pressed = false;
        keys.get_mut(&1).unwrap().update(false);
        assert_eq!(state(&actions, &keys, &pad), (true, false, false));
        keys.get_mut(&1).unwrap().just_released = false;
        pad.buttons.get_mut(&7).unwrap().update(false);
        assert_eq!(state(&actions, &keys, &pad), (false, false, true));
        pad.buttons.get_mut(&7).unwrap().just_released = false;

        // A tap shorter than a frame is not lost.
        let key = keys.entry(2).or_default();
        key.update(true);
        key.update(false);
        assert_eq!(state(&actions, &keys, &pad), (false, true, true));
    }
}
