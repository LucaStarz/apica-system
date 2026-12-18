//! The mouse, the keyboard, the gamepads, the window.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::constants::input::keys::ApicaKey;
use apica_common::results::Element;
use apica_common::values::Value;
use crate::host::HeadlessHost;
use crate::vm::builtins::rights::VmRights;
use super::{call, error_name, float, run, s, text_of, u};
use super::super::eval_builtin_function;

#[test]
fn mouse() {
    use BuiltinFunctionBytecode as B;
    use apica_common::constants::input::mouse_buttons::ApicaMouseButton as M;
    let mut host = HeadlessHost::new();
    host.mouse_position = (12.5, 40.0);
    host.mouse_wheel = -2.0;
    host.mouse_buttons.insert(
        M::Left as u64,
        crate::host::types::KeyState { pressed: true, just_pressed: true, just_released: false },
    );
    let mut v = |bytecode, args: &[Element]| run(&mut host, bytecode, args);
    assert!(matches!(v(B::GetMouseX, &[]), Value::Float(Some(12.5))));
    assert!(matches!(v(B::GetMouseY, &[]), Value::Float(Some(40.0))));
    assert!(matches!(v(B::GetMouseWheel, &[]), Value::Float(Some(-2.0))));
    let left = M::Left as u64;
    let right = M::Right as u64;
    assert!(matches!(v(B::IsMouseButtonPressed, &[u(left)]), Value::Boolean(Some(true))));
    assert!(matches!(v(B::IsMouseButtonJustPressed, &[u(left)]), Value::Boolean(Some(true))));
    assert!(matches!(v(B::IsMouseButtonReleased, &[u(left)]), Value::Boolean(Some(false))));
    assert!(matches!(v(B::IsMouseButtonReleased, &[u(right)]), Value::Boolean(Some(true))));
    assert!(matches!(v(B::IsMouseButtonJustReleased, &[u(right)]), Value::Boolean(Some(false))));

    host.end_frame_inputs();
    assert!(matches!(run(&mut host, B::IsMouseButtonJustPressed, &[u(left)]), Value::Boolean(Some(false))));
    assert!(matches!(run(&mut host, B::IsMouseButtonPressed, &[u(left)]), Value::Boolean(Some(true))));
    assert!(matches!(run(&mut host, B::GetMouseWheel, &[]), Value::Float(Some(0.0))), "the wheel is per frame");
}

#[test]
fn window_time_and_text() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    host.window_size = (1280, 720);
    host.logical_size = (320, 180);
    assert!(matches!(run(&mut host, B::GetWindowWidth, &[]), Value::UnsignedInteger(Some(1280))));
    assert!(matches!(run(&mut host, B::GetWindowHeight, &[]), Value::UnsignedInteger(Some(720))));
    assert!(matches!(run(&mut host, B::GetRendererWidth, &[]), Value::UnsignedInteger(Some(320))));
    host.logical_size = (0, 0);
    assert!(matches!(run(&mut host, B::GetRendererHeight, &[]), Value::UnsignedInteger(Some(720))), "no logical size: the window");

    // Before a full second, the rate of the last frame; then the measure.
    host.begin_frame(0.02);
    assert!(matches!(run(&mut host, B::GetFPS, &[]), Value::UnsignedInteger(Some(50))));
    for _ in 0..60 {
        host.begin_frame(1.0 / 30.0);
    }
    assert!(matches!(run(&mut host, B::GetFPS, &[]), Value::UnsignedInteger(Some(30))));
    let Value::Float(Some(elapsed)) = run(&mut host, B::GetElapsedTime, &[]) else { panic!() };
    assert!((elapsed - 2.02).abs() < 1e-9, "{elapsed}");
    // A paused application keeps its time; the next one starts from zero.
    let state = host.take_app_state();
    assert!(matches!(run(&mut host, B::GetElapsedTime, &[]), Value::Float(Some(0.0))));
    host.restore_app_state(state);
    assert!(matches!(run(&mut host, B::GetElapsedTime, &[]), Value::Float(Some(e)) if (e - 2.02).abs() < 1e-9));

    assert!(matches!(run(&mut host, B::MeasureTextWidth, &[u(1), s("SCORE"), u(8)]), Value::Float(Some(40.0))));
    assert!(matches!(run(&mut host, B::MeasureTextHeight, &[u(1), s("a\nb"), u(10)]), Value::Float(Some(22.0))));
    let result = eval_builtin_function(B::MeasureTextWidth, &[u(1), s("a"), float(-1.0)], VmRights::Mod, &mut host);
    assert_eq!(error_name(result), errors::ARGUMENT_ERROR);
}

#[test]
fn last_key_and_key_names() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let (q, digit, shift) = (ApicaKey::Q as u64, ApicaKey::Digit1 as u64, ApicaKey::LeftShift as u64);
    let last = |host: &mut HeadlessHost| match run(host, B::GetLastKeyPressed, &[]) {
        Value::UnsignedInteger(key) => key,
        other => panic!("{other:?}"),
    };
    assert_eq!(last(&mut host), None);
    host.push_key_event(shift, true);
    host.push_key_event(q, true);
    host.push_key_event(shift, false);
    assert_eq!((last(&mut host), last(&mut host)), (Some(q), Some(q)), "the last press, as long as the frame");
    host.end_frame_inputs();
    host.push_key_event(q, true);
    assert_eq!(last(&mut host), None, "a key held down is not pressed again");
    host.push_key_event(q, false);
    host.push_key_event(q, true);
    assert_eq!(last(&mut host), Some(q));
    let state = host.take_app_state();
    assert_eq!(last(&mut host), None, "the key was for the other application");
    host.restore_app_state(state);

    let name = |host: &mut HeadlessHost, key: u64| text_of(call(host, B::GetKeyName, &[u(key)]));
    assert_eq!((name(&mut host, q), name(&mut host, digit), name(&mut host, shift)), ("Q".into(), "1".into(), "Left Shift".into()));
    // An AZERTY keyboard: the letters change, the digits keep their name.
    host.learn_key_label(q, "a");
    host.learn_key_label(digit, "&");
    host.learn_key_label(ApicaKey::M as u64, ",");
    host.learn_key_label(ApicaKey::E as u64, "é");
    assert_eq!((name(&mut host, q), name(&mut host, digit)), ("A".into(), "1".into()));
    assert_eq!((name(&mut host, ApicaKey::M as u64), name(&mut host, ApicaKey::E as u64)), (",".into(), "E".into()));
    for bad in [0, 64] {
        assert_eq!(error_name(call(&mut host, B::GetKeyName, &[u(bad)])), errors::ARGUMENT_ERROR);
    }
}

#[test]
fn mouse_movement_focus_and_vibrations() {
    use crate::host::types::Vibration;
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let host = &mut host;
    let call = |host: &mut HeadlessHost, f, args: &[Element]| eval_builtin_function(f, args, VmRights::Mod, host);
    let delta = |host: &mut HeadlessHost| {
        (call(host, B::GetMouseDeltaX, &[]).unwrap().value, call(host, B::GetMouseDeltaY, &[]).unwrap().value)
    };
    let moved = |x, y| (Value::Float(Some(x)), Value::Float(Some(y)));
    host.mouse_position = (10.0, 20.0);
    host.reset_mouse_delta();
    assert_eq!(delta(host), moved(0.0, 0.0), "the cursor entered the window");
    host.mouse_position = (13.0, 18.0);
    assert_eq!(delta(host), moved(3.0, -2.0));
    host.end_frame_inputs();
    assert_eq!(delta(host), moved(0.0, 0.0));

    host.focused = false;
    assert_eq!(call(host, B::IsWindowFocused, &[]).unwrap().value, Value::Boolean(Some(false)));

    let vibrate = [u(0), Element::init(Value::Float(Some(0.5))), u(2)];
    call(host, B::VibrateGamepad, &vibrate).unwrap();
    assert!(host.vibrations.is_empty(), "no such gamepad");
    host.gamepad_mut(0).connected = true;
    call(host, B::VibrateGamepad, &vibrate).unwrap();
    assert_eq!(std::mem::take(&mut host.vibrations), [Vibration { pad: 0, strength: 0.5, seconds: 2.0 }]);
    for (strength, seconds) in [(1.5, 1.0), (-0.1, 1.0), (0.5, -1.0), (0.5, 61.0), (0.5, f64::NAN)] {
        let args = [u(0), Element::init(Value::Float(Some(strength))), Element::init(Value::Float(Some(seconds)))];
        assert_eq!(error_name(call(host, B::VibrateGamepad, &args)), errors::ARGUMENT_ERROR);
    }
    // The gamepads stop with the application, once.
    host.release_app_resources();
    assert!(host.vibrations.len() == 4 && host.vibrations.iter().all(|v| v.strength == 0.0));
    host.vibrations.clear();
    host.release_app_resources();
    assert!(host.vibrations.is_empty());
}

#[test]
fn typed_text_gamepads_and_window() {
    use BuiltinFunctionBytecode as B;
    use apica_common::constants::input::gamepad::{
        ApicaGamepadAxis as Axis, ApicaGamepadButton as Button,
    };
    let mut host = HeadlessHost::new();
    for c in ['é', '\u{8}', 'a'] {
        host.push_typed_char(c);
    }
    assert_eq!(call(&mut host, B::GetCharPressed, &[]).unwrap().value, Value::Character(Some('é' as u32)));
    assert_eq!(call(&mut host, B::GetCharPressed, &[]).unwrap().value, Value::Character(Some('a' as u32)), "control characters are left out");
    assert_eq!(call(&mut host, B::GetCharPressed, &[]).unwrap().value, Value::Character(None));
    host.push_typed_char('z');
    host.end_frame_inputs();
    assert_eq!(call(&mut host, B::GetCharPressed, &[]).unwrap().value, Value::Character(None), "one frame only");

    let south = u(Button::South as u64);
    assert_eq!(call(&mut host, B::IsGamepadConnected, &[u(0)]).unwrap().value, Value::Boolean(Some(false)));
    assert_eq!(call(&mut host, B::IsGamepadButtonReleased, &[u(0), south.clone()]).unwrap().value, Value::Boolean(Some(true)));
    let pad = host.gamepad_mut(1);
    pad.connected = true;
    pad.buttons.entry(Button::South as u64).or_default().update(true);
    pad.axes.insert(Axis::LeftX as u64, -0.5);
    assert_eq!(call(&mut host, B::IsGamepadConnected, &[u(1)]).unwrap().value, Value::Boolean(Some(true)));
    assert_eq!(call(&mut host, B::IsGamepadButtonJustPressed, &[u(1), south.clone()]).unwrap().value, Value::Boolean(Some(true)));
    assert_eq!(call(&mut host, B::GetGamepadAxis, &[u(1), u(Axis::LeftX as u64)]).unwrap().value, Value::Float(Some(-0.5)));
    assert_eq!(call(&mut host, B::GetGamepadAxis, &[u(1), u(Axis::RightY as u64)]).unwrap().value, Value::Float(Some(0.0)));
    host.end_frame_inputs();
    assert_eq!(call(&mut host, B::IsGamepadButtonJustPressed, &[u(1), south.clone()]).unwrap().value, Value::Boolean(Some(false)));
    assert_eq!(call(&mut host, B::IsGamepadButtonPressed, &[u(1), south]).unwrap().value, Value::Boolean(Some(true)));
    assert_eq!(error_name(call(&mut host, B::IsGamepadButtonPressed, &[u(1), u(99)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::GetGamepadAxis, &[u(1), u(0)])), errors::ARGUMENT_ERROR);

    call(&mut host, B::SetFullscreen, &[Element::init(Value::Boolean(Some(true)))]).unwrap();
    assert_eq!(call(&mut host, B::IsFullscreen, &[]).unwrap().value, Value::Boolean(Some(true)));
    call(&mut host, B::SetCursorVisible, &[Element::init(Value::Boolean(Some(false)))]).unwrap();
    assert!(!host.cursor_visible);
    assert_eq!(call(&mut host, B::GetClipboardText, &[]).unwrap().value, Value::String(None));
    call(&mut host, B::SetClipboardText, &[s("copié")]).unwrap();
    assert_eq!(call(&mut host, B::GetClipboardText, &[]).unwrap().value, Value::string("copié"));
    // The window and the clipboard belong to applications, not to mods.
    let denied = eval_builtin_function(B::SetClipboardText, &[s("x")], VmRights::Mod, &mut host);
    assert_eq!(error_name(denied), errors::PERMISSION_DENIED_ERROR);

    // The next application gets a window of its own.
    let state = host.take_app_state();
    assert!(!host.fullscreen && host.cursor_visible);
    host.restore_app_state(state);
    assert!(host.fullscreen && !host.cursor_visible);
}
