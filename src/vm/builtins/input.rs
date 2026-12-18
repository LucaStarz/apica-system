//! The keyboard, the mouse, the gamepads and the named actions.

use std::sync::Arc;
use apica_common::bytecodes::{BuiltinFunctionBytecode, TypeBytecode};
use apica_common::constants::errors;
use apica_common::constants::enums::ApicaCursorShape;
use apica_common::constants::input::gamepad::MAX_GAMEPADS;
use apica_common::constants::input::keys::ApicaKey;
use apica_common::operations::builtins::functions::{
    arg, extract_f64, extract_str, extract_u64, float_value, uint_value, unit_arg,
};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::Value;
use crate::host::Host;
use super::arguments::{
    bool_value, boolean, finite, invalid, list_items, list_of, member, not_a_member, null,
    text_value, uint,
};
use super::sprites::{crop, frame_of};

/// Keys, mouse buttons, gamepads and named actions.
pub(super) fn input_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::IsKeyJustReleased => {
            let k = extract_u64(arg(args, 0, "IsKeyJustReleased")?, "IsKeyJustReleased")?;
            Ok(Element::init(Value::Boolean(Some(
                host.is_key_just_released(k),
            ))))
        }
        B::IsKeyReleased => {
            let k = extract_u64(arg(args, 0, "IsKeyReleased")?, "IsKeyReleased")?;
            Ok(Element::init(Value::Boolean(Some(host.is_key_released(k)))))
        }
        B::IsKeyJustPressed => {
            let k = extract_u64(arg(args, 0, "IsKeyJustPressed")?, "IsKeyJustPressed")?;
            Ok(Element::init(Value::Boolean(Some(
                host.is_key_just_pressed(k),
            ))))
        }
        B::IsKeyPressed => {
            let k = extract_u64(arg(args, 0, "IsKeyPressed")?, "IsKeyPressed")?;
            Ok(Element::init(Value::Boolean(Some(host.is_key_pressed(k)))))
        }

        B::GetMouseX => float_value(host.get_mouse_position().0),
        B::GetMouseY => float_value(host.get_mouse_position().1),
        B::GetMouseWheel => float_value(host.get_mouse_wheel()),
        B::IsMouseButtonJustReleased => {
            let b = extract_u64(arg(args, 0, "IsMouseButtonJustReleased")?, "IsMouseButtonJustReleased")?;
            Ok(Element::init(Value::Boolean(Some(host.is_mouse_button_just_released(b)))))
        }
        B::IsMouseButtonReleased => {
            let b = extract_u64(arg(args, 0, "IsMouseButtonReleased")?, "IsMouseButtonReleased")?;
            Ok(Element::init(Value::Boolean(Some(host.is_mouse_button_released(b)))))
        }
        B::IsMouseButtonJustPressed => {
            let b = extract_u64(arg(args, 0, "IsMouseButtonJustPressed")?, "IsMouseButtonJustPressed")?;
            Ok(Element::init(Value::Boolean(Some(host.is_mouse_button_just_pressed(b)))))
        }
        B::IsMouseButtonPressed => {
            let b = extract_u64(arg(args, 0, "IsMouseButtonPressed")?, "IsMouseButtonPressed")?;
            Ok(Element::init(Value::Boolean(Some(host.is_mouse_button_pressed(b)))))
        }

        B::GetCharPressed => Ok(Element::init(Value::Character(host.next_typed_char().map(u32::from)))),
        B::IsGamepadConnected => {
            let pad = extract_u64(arg(args, 0, "IsGamepadConnected")?, "IsGamepadConnected")?;
            bool_value(host.gamepad(pad).is_some())
        }
        B::IsGamepadButtonPressed
        | B::IsGamepadButtonJustPressed
        | B::IsGamepadButtonJustReleased
        | B::IsGamepadButtonReleased => {
            let name = match bytecode {
                B::IsGamepadButtonPressed => "IsGamepadButtonPressed",
                B::IsGamepadButtonJustPressed => "IsGamepadButtonJustPressed",
                B::IsGamepadButtonJustReleased => "IsGamepadButtonJustReleased",
                _ => "IsGamepadButtonReleased",
            };
            let (pad, button) = gamepad_args(args, name, false)?;
            let state = host.gamepad(pad).and_then(|p| p.buttons.get(&button)).copied().unwrap_or_default();
            bool_value(match bytecode {
                B::IsGamepadButtonPressed => state.pressed,
                B::IsGamepadButtonJustPressed => state.just_pressed,
                B::IsGamepadButtonJustReleased => state.just_released,
                _ => !state.pressed,
            })
        }
        B::GetGamepadAxis => {
            let (pad, axis) = gamepad_args(args, "GetGamepadAxis", true)?;
            let value = host.gamepad(pad).and_then(|p| p.axes.get(&axis)).copied().unwrap_or(0.0);
            // Inside the dead zone the stick rests; past it, the value starts again from 0.
            let deadzone = host.app_extras().gamepad_deadzone;
            let value = if value.abs() <= deadzone { 0.0 } else { value.signum() * (value.abs() - deadzone) / (1.0 - deadzone) };
            float_value(value)
        }
        B::GetMouseDeltaX => float_value(host.get_mouse_delta().0),
        B::GetMouseDeltaY => float_value(host.get_mouse_delta().1),
        B::VibrateGamepad => {
            let name = "VibrateGamepad";
            let pad = extract_u64(arg(args, 0, name)?, name)?;
            let strength = unit_arg(args, 1, "strength", name)?;
            let seconds = extract_f64(arg(args, 2, name)?, name)?;
            if !(0.0..=MAX_VIBRATION_SECONDS).contains(&seconds) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid seconds `{seconds}` in `APICA::{name}`: expected 0 to {MAX_VIBRATION_SECONDS}"),
                ));
            }
            host.vibrate_gamepad(pad, strength, seconds);
            Ok(Element::init(Value::Null))
        }

        B::GetLastKeyPressed => Ok(Element::init(Value::UnsignedInteger(host.last_key_pressed()))),
        B::GetKeyName => {
            let raw = extract_u64(arg(args, 0, "GetKeyName")?, "GetKeyName")?;
            let key = ApicaKey::from_u64(raw).ok_or_else(|| not_a_member("key", raw, "Key", "GetKeyName"))?;
            let name = host.key_label(raw).map_or_else(|| key.name(), String::from);
            Ok(Element::init(Value::string(name)))
        }

        B::BindAction => {
            use apica_common::constants::input::gamepad::ApicaGamepadButton;
            let name = "BindAction";
            let action = extract_str(arg(args, 0, name)?, name)?;
            let members = |index: usize, what: &str, enum_name: &str, is_member: fn(u64) -> bool| {
                list_items(arg(args, index, name)?, what, name)?
                    .iter()
                    .map(|item| {
                        let value = extract_u64(&Element::init(item.clone()), name)?;
                        if is_member(value) { Ok(value) } else { Err(not_a_member(what, value, enum_name, name)) }
                    })
                    .collect::<Result<Vec<u64>, Signal>>()
            };
            let keys = members(1, "key", "Key", |v| ApicaKey::from_u64(v).is_some())?;
            let buttons = members(2, "button", "GamepadButton", |v| ApicaGamepadButton::from_u64(v).is_some())?;
            host.bind_action(action, keys, buttons);
            Ok(Element::init(Value::Null))
        }
        B::IsActionPressed | B::IsActionJustPressed | B::IsActionJustReleased | B::IsActionReleased => {
            let name = match bytecode {
                B::IsActionPressed => "IsActionPressed",
                B::IsActionJustPressed => "IsActionJustPressed",
                B::IsActionJustReleased => "IsActionJustReleased",
                _ => "IsActionReleased",
            };
            let action = extract_str(arg(args, 0, name)?, name)?;
            let Some(state) = host.action_state(action) else {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown action `{action}` in `APICA::{name}`: bind it with `APICA::BindAction`"),
                ));
            };
            bool_value(match bytecode {
                B::IsActionPressed => state.pressed,
                B::IsActionJustPressed => state.just_pressed,
                B::IsActionJustReleased => state.just_released,
                _ => !state.pressed,
            })
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// Longest vibration of `APICA::VibrateGamepad`.
const MAX_VIBRATION_SECONDS: f64 = 60.0;

/// Members of `APICA::GamepadButton` or `APICA::GamepadAxis`: the gamepad number and
/// the member, checked.
fn gamepad_args(args: &[Element], func_name: &str, is_axis: bool) -> Result<(u64, u64), Signal> {
    use apica_common::constants::input::gamepad::{ApicaGamepadAxis, ApicaGamepadButton};
    let pad = extract_u64(arg(args, 0, func_name)?, func_name)?;
    let member = extract_u64(arg(args, 1, func_name)?, func_name)?;
    let known = if is_axis {
        ApicaGamepadAxis::from_u64(member).is_some()
    } else {
        ApicaGamepadButton::from_u64(member).is_some()
    };
    if !known {
        let kind = if is_axis { "GamepadAxis" } else { "GamepadButton" };
        return Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid {} `{member}` in `APICA::{func_name}`: expected a member of `APICA::{kind}`", if is_axis { "axis" } else { "button" }),
        ));
    }
    Ok((pad, member))
}

/// Largest image of a cursor or of a window icon, in pixels on each side.
const MAX_CURSOR_SIZE: u32 = 256;

/// Typed texts, held keys, drags, cursors.
pub(super) fn gesture_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {

        // Keyboard, mouse, gamepads.
        B::IsKeyRepeated => {
            let key = uint(args, 0, name)?;
            bool_value(host.input_extras().is_key_repeated(key, host.key_state(key).as_ref()))
        }
        B::GetTypedText => text_value(host.input_extras().typed_text.as_str()),
        B::GetPressedKeys => {
            list_of(TypeBytecode::UnsignedInt, host.pressed_keys().into_iter().map(|k| Value::UnsignedInteger(Some(k))).collect())
        }
        B::GetKeyHoldTime => float_value(host.input_extras().hold_time(uint(args, 0, name)?)),
        B::IsAnyKeyPressed => bool_value(!host.pressed_keys().is_empty()),
        B::SetMousePosition => {
            let position = (finite(args, 0, "x", name)?, finite(args, 1, "y", name)?);
            host.window_state_mut().requests.mouse_position = Some(position);
            null()
        }
        B::SetMouseLocked => {
            host.app_extras_mut().window.mouse_locked = boolean(args, 0, name)?;
            null()
        }
        B::SetCursor => {
            let shape = member(args, 0, ApicaCursorShape::from_u64, "CursorShape", name)?;
            let window = &mut host.app_extras_mut().window;
            window.cursor = shape;
            window.cursor_image = None;
            null()
        }
        B::SetCursorImage => {
            let image = match &arg(args, 0, name)?.value {
                Value::UnsignedInteger(None) | Value::Null => None,
                _ => {
                    let (sheet, frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
                    let (picture, rect) = frame_of(host, sheet, frame, name)?;
                    if rect[2] > MAX_CURSOR_SIZE || rect[3] > MAX_CURSOR_SIZE {
                        return Err(invalid("cursor", format!("expected at most {MAX_CURSOR_SIZE} pixels on each side"), name));
                    }
                    Some(Arc::new(crop(&picture, rect)))
                }
            };
            host.app_extras_mut().window.cursor_image = image;
            null()
        }
        B::IsMouseInWindow => bool_value(host.window_state().mouse_inside),
        B::IsDoubleClicked => bool_value(host.input_extras().is_double_clicked(uint(args, 0, name)?)),
        B::IsMouseDragging => {
            let button = uint(args, 0, name)?;
            let state = host.mouse_button_state(button);
            bool_value(host.input_extras().is_dragging(button, state.as_ref(), host.get_mouse_position()))
        }
        B::GetDragStartX => float_value(host.input_extras().drag_start.0),
        B::GetDragStartY => float_value(host.input_extras().drag_start.1),
        B::GetMouseWheelX => float_value(host.input_extras().mouse_wheel_x),
        B::GetGamepadName => {
            let name = host.gamepad(uint(args, 0, name)?).map(|pad| pad.name.as_str().into());
            Ok(Element::init(Value::String(name)))
        }
        B::GetGamepadCount => uint_value((0..MAX_GAMEPADS).filter(|&pad| host.gamepad(pad).is_some()).count() as u64),
        B::SetGamepadDeadzone => {
            let deadzone = finite(args, 0, "dead zone", name)?;
            if !(0.0..1.0).contains(&deadzone) {
                return Err(invalid("dead zone", format!("expected from 0 to below 1, got {deadzone}"), name));
            }
            host.app_extras_mut().gamepad_deadzone = deadzone;
            null()
        }
        B::GetLastGamepadButton => {
            let button = host.gamepad(uint(args, 0, name)?).and_then(|pad| pad.last_button);
            Ok(Element::init(Value::UnsignedInteger(button)))
        }
        B::GetLastInputDevice => uint_value(host.input_extras().last_device as u64),
        _ => unreachable!("routed by the caller"),
    }
}
