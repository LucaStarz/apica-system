//! Sprites, shapes, texts, canvases, shaders, the camera.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::results::Element;
use apica_common::values::{ListValue, TypeValue, Value};
use crate::host::{DrawHost, HeadlessHost, ImageHost, WindowHost};
use crate::host::types::{
    BUILTIN_SHADER_ID, Camera, Gradient, NO_TINT, RenderCommand, Shape, ShapeKind,
};
use crate::vm::builtins::rights::VmRights;
use super::{app_dir_with, call, error_name, f, float, floats, int, run, s, u};
use super::super::eval_builtin_function;

#[test]
fn scaled_sprites() {
    use BuiltinFunctionBytecode as B;
    let f = |v: f64| Element::init(Value::Float(Some(v)));
    let mut host = HeadlessHost::new();
    eval_builtin_function(B::DrawSprite2DScaledAt, &[u(3), u(1), f(-2.0), u(4), u(32), f(16.5)], VmRights::App, &mut host).unwrap();
    assert_eq!(
        host.render_commands.pop(),
        Some(RenderCommand::DrawSprite2D {
            spritesheet: 3,
            frame: 1,
            x: -2.0,
            y: 4.0,
            size: Some((32.0, 16.5)),
            angle: 0.0,
            flip_x: false,
            flip_y: false,
            tint: NO_TINT,
        })
    );
    let result = eval_builtin_function(B::DrawSprite2DScaledAt, &[u(3), u(1), u(0), u(0), f(-1.0), u(1)], VmRights::App, &mut host);
    assert_eq!(error_name(result), errors::ARGUMENT_ERROR);
}

#[test]
fn shader_lifecycle() {
    let mut host = HeadlessHost::new();
    host.current_app_dir = app_dir_with(&[("tint.wgsl", "// fragment")]);
    let load = |host: &mut HeadlessHost, vertex: Element, fragment: Element| {
        eval_builtin_function(BuiltinFunctionBytecode::LoadShader, &[vertex, fragment], VmRights::Mod, host)
    };
    let null = || Element::init(Value::Null);

    let id = match load(&mut host, null(), s("tint.wgsl")).unwrap().value {
        Value::UnsignedInteger(Some(id)) => id,
        other => panic!("expected an id, got {other:?}"),
    };
    assert!(host.render_commands.contains(&RenderCommand::LoadShader {
        id,
        vertex_source: None,
        fragment_source: Some(String::from("// fragment")),
    }));

    // Missing file, unsafe path, no path at all.
    assert_eq!(error_name(load(&mut host, null(), s("missing.wgsl"))), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(load(&mut host, s("../tint.wgsl"), null())), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(load(&mut host, null(), null())), errors::ARGUMENT_ERROR);

    let use_shader = |host: &mut HeadlessHost, id: u64| {
        eval_builtin_function(BuiltinFunctionBytecode::UseShader, &[u(id)], VmRights::Mod, host)
    };
    use_shader(&mut host, id).unwrap();
    assert_eq!(host.active_shader, id);
    assert_eq!(error_name(use_shader(&mut host, 999)), errors::ARGUMENT_ERROR);
    use_shader(&mut host, BUILTIN_SHADER_ID).unwrap();
    use_shader(&mut host, id).unwrap();

    // Unloading the active shader goes back to the built-in one.
    eval_builtin_function(BuiltinFunctionBytecode::UnloadShader, &[u(id)], VmRights::Mod, &mut host).unwrap();
    assert_eq!(host.active_shader, BUILTIN_SHADER_ID);
    assert_eq!(
        host.render_commands.last(),
        Some(&RenderCommand::UseShader { shader: BUILTIN_SHADER_ID })
    );
    assert_eq!(error_name(use_shader(&mut host, id)), errors::ARGUMENT_ERROR);

    let _ = std::fs::remove_dir_all(&host.current_app_dir);
}

fn last_use_shader(host: &HeadlessHost) -> Option<u64> {
    host.render_commands.iter().rev().find_map(|c| match c {
        RenderCommand::UseShader { shader } => Some(*shader),
        _ => None,
    })
}

#[test]
fn shaders_follow_paused_applications() {
    let mut host = HeadlessHost::new();
    host.current_app_dir = app_dir_with(&[("a.wgsl", "")]);
    let id = host.load_shader(Some("a.wgsl"), None).unwrap();
    assert!(host.use_shader(id));

    // Pausing: the child starts on the built-in shader and cannot use the parent's.
    let parent_state = host.take_app_state();
    assert_eq!(host.active_shader, BUILTIN_SHADER_ID);
    assert!(!host.use_shader(id));
    let child_dir = host.current_app_dir.clone();
    host.reset_for_app_switch(child_dir, None);
    assert_eq!(
        last_use_shader(&host),
        Some(BUILTIN_SHADER_ID),
        "state commands must survive an application switch"
    );

    // Resuming: the parent gets its shader back.
    host.release_app_resources();
    host.restore_app_state(parent_state);
    assert_eq!(host.active_shader, id);
    assert_eq!(last_use_shader(&host), Some(id));

    let _ = std::fs::remove_dir_all(&host.current_app_dir);
}

#[test]
fn shapes() {
    use BuiltinFunctionBytecode as B;
    let f = |v: f64| Element::init(Value::Float(Some(v)));
    let i = |v: i64| Element::init(Value::Integer(Some(v)));
    let mut host = HeadlessHost::new();
    let mut draw = |bytecode, args: &[Element]| -> Result<RenderCommand, String> {
        eval_builtin_function(bytecode, args, VmRights::App, &mut host)
            .map_err(|signal| error_name(Err(signal)))?;
        Ok(host.render_commands.pop().expect("a draw command"))
    };
    let orange = (0xFF, 0x88, 0x00, 0xFF);

    assert_eq!(
        draw(B::DrawRectangleAt, &[i(-4), f(2.5), u(10), f(6.0), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Rectangle, -4.0, 2.5, 10.0, 6.0, orange)))
    );
    assert_eq!(
        draw(B::DrawRectangleOutlineAt, &[u(0), u(0), u(8), u(8), f(1.5), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Rectangle, 0.0, 0.0, 8.0, 8.0, orange).outlined(1.5)))
    );
    // Circles and ellipses are placed by their centre.
    assert_eq!(
        draw(B::DrawCircleAt, &[u(50), u(40), u(10), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Ellipse, 40.0, 30.0, 20.0, 20.0, orange)))
    );
    assert_eq!(
        draw(B::DrawCircleOutlineAt, &[u(50), u(40), u(10), u(2), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::ellipse(50.0, 40.0, 10.0, 10.0, orange).outlined(2.0)))
    );
    assert_eq!(
        draw(B::DrawEllipseAt, &[u(50), u(40), u(10), u(5), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Ellipse, 40.0, 35.0, 20.0, 10.0, orange)))
    );
    assert_eq!(
        draw(B::DrawEllipseOutlineAt, &[u(50), u(40), u(10), u(5), u(1), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::ellipse(50.0, 40.0, 10.0, 5.0, orange).outlined(1.0)))
    );
    // A horizontal line from (0, 10) to (20, 10), 4 pixels thick.
    assert_eq!(
        draw(B::DrawLineAt, &[u(0), u(10), u(20), u(10), u(4), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Rectangle, 0.0, 8.0, 20.0, 4.0, orange)))
    );
    // Line ends may be negative.
    assert!(draw(B::DrawLineAt, &[i(-5), i(-5), u(5), u(5), u(1), u(0)]).is_ok());

    let argument_error = Err(errors::ARGUMENT_ERROR.to_string());
    assert_eq!(draw(B::DrawCircleAt, &[u(0), u(0), u(5), u(0x1_0000_0000)]), argument_error, "colour above 0xFFFFFFFF");
    assert_eq!(draw(B::DrawCircleAt, &[u(0), u(0), i(-5), u(0)]), argument_error, "negative radius");
    assert_eq!(draw(B::DrawRectangleAt, &[u(0), u(0), f(f64::NAN), u(1), u(0)]), argument_error, "NaN width");
    assert_eq!(draw(B::DrawLineAt, &[u(0), u(0), u(1), u(1), f(-1.0), u(0)]), argument_error, "negative thickness");
    assert_eq!(draw(B::DrawRectangleAt, &[u(0), u(0), u(1)]), argument_error, "missing arguments");
    assert!(host.render_commands.is_empty(), "a refused shape is not drawn");
    let mut draw = |bytecode, args: &[Element]| -> Result<RenderCommand, String> {
        eval_builtin_function(bytecode, args, VmRights::App, &mut host)
            .map_err(|signal| error_name(Err(signal)))?;
        Ok(host.render_commands.pop().expect("a draw command"))
    };

    // Colours are 0xAARRGGBB: without alpha, a colour is fully transparent.
    assert_eq!(
        draw(B::DrawCircleAt, &[u(0), u(0), u(5), u(0x8000_00FF)]),
        Ok(RenderCommand::DrawShape(Shape::ellipse(0.0, 0.0, 5.0, 5.0, (0, 0, 0xFF, 0x80))))
    );
    assert_eq!(
        draw(B::DrawCircleAt, &[u(0), u(0), u(5), u(0xFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::ellipse(0.0, 0.0, 5.0, 5.0, (0xFF, 0x88, 0x00, 0x00))))
    );

    // Triangles, by their three corners.
    assert_eq!(
        draw(B::DrawTriangleAt, &[i(-2), u(0), u(8), f(0.5), u(3), u(9), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::triangle([[-2.0, 0.0], [8.0, 0.5], [3.0, 9.0]], orange)))
    );
    assert_eq!(
        draw(B::DrawTriangleOutlineAt, &[u(0), u(0), u(8), u(0), u(0), u(8), u(2), u(0xFFFF8800)]),
        Ok(RenderCommand::DrawShape(Shape::triangle([[0.0, 0.0], [8.0, 0.0], [0.0, 8.0]], orange).outlined(2.0)))
    );
    assert_eq!(
        draw(B::DrawTriangleOutlineAt, &[u(0), u(0), u(8), u(0), u(0), u(8), i(-1), u(0)]),
        argument_error,
        "negative thickness"
    );
    assert_eq!(draw(B::DrawTriangleAt, &[u(0), u(0), u(8), u(0), u(0), u(8)]), argument_error, "missing colour");
}

#[test]
fn transformed_sprites() {
    use BuiltinFunctionBytecode as B;
    let f = |v: f64| Element::init(Value::Float(Some(v)));
    let b = |v: bool| Element::init(Value::Boolean(Some(v)));
    let mut host = HeadlessHost::new();
    let args = [u(3), u(1), f(-2.0), u(4), u(32), u(16), f(1.5), b(true), b(false), u(0x80FF_0000)];
    eval_builtin_function(B::DrawSprite2DExAt, &args, VmRights::App, &mut host).unwrap();
    assert_eq!(
        host.render_commands.pop(),
        Some(RenderCommand::DrawSprite2D {
            spritesheet: 3,
            frame: 1,
            x: -2.0,
            y: 4.0,
            size: Some((32.0, 16.0)),
            angle: 1.5,
            flip_x: true,
            flip_y: false,
            tint: (0xFF, 0, 0, 0x80),
        })
    );
    let mut bad = args.clone();
    bad[4] = f(-1.0);
    let result = eval_builtin_function(B::DrawSprite2DExAt, &bad, VmRights::App, &mut host);
    assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "negative width");
    let mut bad = args.clone();
    bad[9] = u(0x1_0000_0000);
    let result = eval_builtin_function(B::DrawSprite2DExAt, &bad, VmRights::App, &mut host);
    assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "colour above 0xFFFFFFFF");
    let result = eval_builtin_function(B::DrawSprite2DExAt, &args[..9], VmRights::App, &mut host);
    assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "missing tint");
    assert!(host.render_commands.is_empty());
}

#[test]
fn camera() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    host.logical_size = (400, 300);
    host.mouse_position = (200.0, 150.0);
    let world = |host: &mut HeadlessHost| (run(host, B::GetMouseWorldX, &[]), run(host, B::GetMouseWorldY, &[]));
    assert_eq!(world(&mut host), (Value::Float(Some(200.0)), Value::Float(Some(150.0))), "no camera");

    // The camera centres the screen on (1000, -50), twice as big.
    run(&mut host, B::SetCamera, &[u(1000), int(-50), float(2.0)]);
    let camera = Camera::centred_on(1000.0, -50.0, 2.0, (400, 300));
    assert_eq!(host.render_commands.last(), Some(&RenderCommand::SetCamera(camera)));
    assert_eq!(host.get_camera(), camera);
    assert_eq!(world(&mut host), (Value::Float(Some(1000.0)), Value::Float(Some(-50.0))));
    host.mouse_position = (0.0, 0.0);
    assert_eq!(world(&mut host), (Value::Float(Some(900.0)), Value::Float(Some(-125.0))));

    for args in [[u(0), u(0), u(0)], [u(0), u(0), float(-1.0)], [float(f64::NAN), u(0), u(1)], [u(0), u(0), float(f64::INFINITY)]] {
        let result = eval_builtin_function(B::SetCamera, &args, VmRights::App, &mut host);
        assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "{args:?}");
    }
    assert_eq!(host.get_camera(), camera, "a refused camera changes nothing");

    // The camera is part of the application state.
    let state = host.take_app_state();
    assert_eq!(host.get_camera(), Camera::IDENTITY, "the next application starts without a camera");
    host.render_commands.clear();
    host.restore_app_state(state);
    assert_eq!(host.get_camera(), camera);
    assert!(host.render_commands.contains(&RenderCommand::SetCamera(camera)));

    run(&mut host, B::ResetCamera, &[]);
    assert_eq!(host.get_camera(), Camera::IDENTITY);
    assert_eq!(host.render_commands.last(), Some(&RenderCommand::SetCamera(Camera::IDENTITY)));
}

#[test]
fn turned_and_bounded_camera() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    host.logical_size = (400, 300);
    let close = |a: (f64, f64), b: (f64, f64)| assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9, "{a:?} {b:?}");
    let on_screen = |host: &mut HeadlessHost, x: f64, y: f64| {
        let [sx, sy] = [B::WorldToScreenX, B::WorldToScreenY].map(|b| run(host, b, &[float(x), float(y)]));
        let (Value::Float(Some(sx)), Value::Float(Some(sy))) = (sx, sy) else { panic!("expected floats") };
        (sx, sy)
    };
    assert_eq!(on_screen(&mut host, 12.0, 34.0), (12.0, 34.0), "no camera");
    run(&mut host, B::SetCamera, &[u(1000), u(500), u(2)]);
    assert_eq!(on_screen(&mut host, 1010.0, 490.0), (220.0, 130.0));

    // A quarter turn clockwise: what is on the right of the world goes up.
    run(&mut host, B::SetCameraRotation, &[float(std::f64::consts::FRAC_PI_2)]);
    close(on_screen(&mut host, 1000.0, 500.0), (200.0, 150.0));
    close(on_screen(&mut host, 1010.0, 500.0), (200.0, 130.0));
    host.mouse_position = (200.0, 130.0);
    let mouse = [B::GetMouseWorldX, B::GetMouseWorldY].map(|b| run(&mut host, b, &[]));
    let [Value::Float(Some(x)), Value::Float(Some(y))] = mouse else { panic!("expected floats") };
    close((x, y), (1010.0, 500.0));

    // `ResetCamera` draws on the screen; the next `SetCamera` is turned again.
    run(&mut host, B::ResetCamera, &[]);
    assert_eq!(host.get_camera(), Camera::IDENTITY);
    run(&mut host, B::SetCamera, &[u(0), u(0), u(1)]);
    close(on_screen(&mut host, 10.0, 0.0), (200.0, 140.0));
    run(&mut host, B::SetCameraRotation, &[u(0)]);
    assert_eq!(host.get_camera(), Camera::centred_on(0.0, 0.0, 1.0, (400, 300)));

    // The view stays in the bounds, which apply at once.
    run(&mut host, B::SetCameraBounds, &[u(0), u(0), u(1000), u(200)]);
    assert_eq!(on_screen(&mut host, 0.0, 100.0), (0.0, 150.0), "stops on the left, centred on the small height");
    run(&mut host, B::SetCamera, &[u(5000), u(0), u(2)]);
    assert_eq!(on_screen(&mut host, 1000.0, 0.0), (400.0, 0.0));
    run(&mut host, B::SetCameraBounds, &[u(0), u(0), u(1000), u(0)]);
    run(&mut host, B::SetCamera, &[u(500), int(-900), u(1)]);
    assert_eq!(on_screen(&mut host, 500.0, -900.0), (200.0, 150.0), "no limit for a zero height");
    // Turned by a quarter, the view is 300 wide.
    run(&mut host, B::SetCameraRotation, &[float(std::f64::consts::FRAC_PI_2)]);
    run(&mut host, B::SetCamera, &[u(0), u(0), u(1)]);
    close(host.get_camera().to_world(200.0, 150.0), (150.0, 0.0));

    let setup = host.get_camera_setup();
    for (bytecode, args) in [
        (B::SetCameraRotation, vec![float(f64::NAN)]),
        (B::SetCameraBounds, vec![u(0), u(0), int(-1), u(5)]),
        (B::SetCameraBounds, vec![float(f64::INFINITY), u(0), u(1), u(5)]),
    ] {
        assert_eq!(error_name(eval_builtin_function(bytecode, &args, VmRights::App, &mut host)), errors::ARGUMENT_ERROR);
    }
    assert_eq!(host.get_camera_setup(), setup);
    let state = host.take_app_state();
    assert_eq!(host.get_camera_setup(), Default::default());
    host.restore_app_state(state);
    assert_eq!(host.get_camera_setup(), setup);
    host.release_app_resources();
    assert_eq!(host.get_camera_setup(), Default::default());
}

#[test]
fn animation_frames() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let args = |count, fps, time, looping| [u(10), u(count), float(fps), float(time), Element::init(Value::Boolean(Some(looping)))];
    let mut frame = |time, looping| run(&mut host, B::GetAnimationFrame, &args(4, 8.0, time, looping));
    for (time, looping, expected) in [
        (0.0, true, 10), (0.124, true, 10), (0.125, true, 11), (0.49, true, 13), (0.5, true, 10), (0.5, false, 13),
        (1e300, false, 13), (-3.0, true, 10), (-3.0, false, 10),
    ] {
        assert_eq!(frame(time, looping), Value::UnsignedInteger(Some(expected)), "{time} {looping}");
    }
    for bad in [args(0, 8.0, 0.0, true), args(4, -1.0, 0.0, true), args(4, f64::NAN, 0.0, true), args(4, 8.0, f64::INFINITY, true)] {
        assert_eq!(error_name(eval_builtin_function(B::GetAnimationFrame, &bad, VmRights::App, &mut host)), errors::ARGUMENT_ERROR);
    }
}

#[test]
fn vector_fonts() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    host.current_app_dir = app_dir_with(&[]);
    std::fs::write(host.current_app_dir.join("a.TTF"), crate::host::render::font::tests::font_bytes()).unwrap();
    std::fs::write(host.current_app_dir.join("bad.otf"), b"nothing").unwrap();
    let Value::UnsignedInteger(Some(id)) = run(&mut host, B::LoadFont, &[s("a.TTF")]) else { panic!("expected a font") };
    assert!(matches!(host.render_commands.last(), Some(RenderCommand::LoadVectorFont { id: loaded, .. }) if *loaded == id));
    let mut width = |font| run(&mut host, B::MeasureTextWidth, &[u(font), s("Ai"), u(10)]);
    assert_eq!([width(id), width(0)], [Value::Float(Some(9.0)), Value::Float(Some(20.0))]);
    assert_eq!(run(&mut host, B::MeasureWrappedTextHeight, &[u(id), s("AA AA"), u(20), u(10)]), Value::Float(Some(22.0)));
    for bad in ["bad.otf", "missing.ttf", "../a.ttf"] {
        assert_eq!(error_name(eval_builtin_function(B::LoadFont, &[s(bad)], VmRights::App, &mut host)), errors::ARGUMENT_ERROR, "{bad}");
    }
    assert!(matches!(run(&mut host, B::LoadFont, &[s("glyphs.png")]), Value::UnsignedInteger(Some(_))));

    run(&mut host, B::UnloadFont, &[u(id)]);
    assert_eq!(host.render_commands.last(), Some(&RenderCommand::UnloadFont { id }));
    assert!(host.get_vector_font(id).is_none());
}

#[test]
fn rgb_colors() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    assert_eq!(run(&mut host, B::RGBColor, &[u(0xFF), u(0x88), u(0)]), Value::UnsignedInteger(Some(0xFFFF_8800)));
    assert_eq!(run(&mut host, B::RGBAColor, &[u(0x12), u(0x34), u(0x56), u(0x78)]), Value::UnsignedInteger(Some(0x7812_3456)));
    assert_eq!(run(&mut host, B::RGBAColor, &[u(0), u(0), u(0), u(0)]), Value::UnsignedInteger(Some(0)));
    for (bytecode, args) in [
        (B::RGBColor, vec![u(256), u(0), u(0)]),
        (B::RGBColor, vec![u(0), int(-1), u(0)]),
        (B::RGBColor, vec![u(0), u(0)]),
        (B::RGBAColor, vec![u(0), u(0), u(0), u(300)]),
    ] {
        let result = eval_builtin_function(bytecode, &args, VmRights::App, &mut host);
        assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "{bytecode:?} {args:?}");
    }
}

#[test]
fn shader_parameters() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    host.current_app_dir = app_dir_with(&[("a.wgsl", "")]);
    let Value::UnsignedInteger(Some(shader)) = run(&mut host, B::LoadShader, &[Element::init(Value::Null), s("a.wgsl")]) else {
        panic!("expected a shader");
    };
    host.render_commands.clear();
    run(&mut host, B::SetShaderFloat, &[u(shader), u(15), f(0.5)]);
    run(&mut host, B::SetShaderColor, &[u(shader), u(7), u(0x80FF_0000)]);
    assert_eq!(
        host.render_commands,
        [
            RenderCommand::SetShaderFloat { shader, index: 15, value: 0.5 },
            RenderCommand::SetShaderColor { shader, index: 7, color: (255, 0, 0, 128) },
        ]
    );
    for (bytecode, args) in [
        (B::SetShaderFloat, [u(shader), u(16), f(0.5)]),
        (B::SetShaderFloat, [u(shader), u(0), f(f64::NAN)]),
        (B::SetShaderFloat, [u(shader), u(0), f(1e300)]),
        (B::SetShaderFloat, [u(BUILTIN_SHADER_ID), u(0), f(0.5)]),
        (B::SetShaderFloat, [u(shader + 1), u(0), f(0.5)]),
        (B::SetShaderColor, [u(shader), u(8), u(0)]),
        (B::SetShaderColor, [u(shader), u(0), u(0x1_0000_0000)]),
    ] {
        assert_eq!(error_name(call(&mut host, bytecode, &args)), errors::ARGUMENT_ERROR, "{args:?}");
    }
    // A paused application keeps its shaders and gives them parameters again later.
    let state = host.take_app_state();
    assert_eq!(error_name(call(&mut host, B::SetShaderFloat, &[u(shader), u(0), f(1.0)])), errors::ARGUMENT_ERROR);
    host.restore_app_state(state);
    run(&mut host, B::SetShaderFloat, &[u(shader), u(0), f(1.0)]);
}

#[test]
fn tilemaps_regions_and_gradients() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let ints = |values: &[i64]| {
        Element::init(Value::List(Box::new(ListValue {
            items: Some(values.iter().map(|v| Value::Integer(Some(*v))).collect()),
            r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, false),
        })))
    };
    let map = |tiles: Element, columns: u64, size: f64| [u(3), tiles, u(columns), f(8.0), f(-4.0), f(size), f(16.0)];
    run(&mut host, B::DrawTilemapAt, &map(ints(&[0, 1, -1, i64::MAX, 4, 5]), 3, 16.0));
    assert_eq!(
        host.render_commands,
        [RenderCommand::DrawTilemap {
            spritesheet: 3,
            tiles: vec![0, 1, -1, -1, 4, 5],
            columns: 3,
            x: 8.0,
            y: -4.0,
            tile_width: 16.0,
            tile_height: 16.0,
        }]
    );
    assert!(!host.render_commands[0].is_state_command());
    host.render_commands.clear();
    run(&mut host, B::DrawTilemapAt, &map(ints(&[]), u64::MAX, 16.0));
    assert!(host.render_commands.is_empty(), "an empty map draws nothing");
    let null_list = Element::init(Value::List(Box::new(ListValue {
        items: None,
        r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, false),
    })));
    for args in [
        map(ints(&[0, 1, 2]), 2, 16.0),
        map(ints(&[0, 1]), 0, 16.0),
        map(ints(&[0, 1]), 2, -1.0),
        map(floats(&[0.0]), 1, 16.0),
        map(null_list, 1, 16.0),
        map(u(1), 1, 16.0),
    ] {
        assert_eq!(error_name(call(&mut host, B::DrawTilemapAt, &args)), errors::ARGUMENT_ERROR, "{args:?}");
    }

    let region = |width: f64| [u(3), f(8.0), f(0.0), f(width), f(10.0), f(1.0), f(2.0), f(40.0), f(20.0)];
    run(&mut host, B::DrawSprite2DRegionAt, &region(20.0));
    assert_eq!(
        host.render_commands,
        [RenderCommand::DrawSpriteRegion {
            spritesheet: 3,
            source: [8.0, 0.0, 20.0, 10.0],
            x: 1.0,
            y: 2.0,
            size: (40.0, 20.0),
        }]
    );
    assert_eq!(error_name(call(&mut host, B::DrawSprite2DRegionAt, &region(-20.0))), errors::ARGUMENT_ERROR);

    let vertical = Element::init(Value::Boolean(Some(true)));
    run(&mut host, B::DrawGradientRectangleAt, &[f(1.0), f(2.0), f(30.0), f(40.0), u(0xFF00_00FF), u(0), vertical]);
    let gradient = Gradient { to: (0, 0, 0, 0), vertical: true };
    assert_eq!(drawn_shapes(&host), [Shape::shaded(1.0, 2.0, 30.0, 40.0, (0, 0, 255, 255), gradient)]);
}

#[test]
fn screenshots() {
    use BuiltinFunctionBytecode as B;
    let root = app_dir_with(&[]);
    let mut host = HeadlessHost::new();
    host.current_app_dir = root.join("GAME");
    std::fs::create_dir_all(host.current_app_dir.join("folder.png")).unwrap();
    host.app_icon = Some("icon.png".to_string());
    run(&mut host, B::SaveScreenshot, &[s("shots/first.PNG")]);
    let full_path = host.current_app_dir.join("shots/first.PNG");
    assert!(full_path.parent().unwrap().is_dir(), "the missing directories are created");
    assert_eq!(host.render_commands, [RenderCommand::Screenshot { full_path }]);
    for bad in ["../out.png", "/tmp/out.png", "shot.jpg", "png", "", "GAME.apb", "icon.png", "folder.png", "folder.png/../../x.png"] {
        assert_eq!(error_name(call(&mut host, B::SaveScreenshot, &[s(bad)])), errors::FILE_ERROR, "{bad}");
    }
    assert_eq!(host.render_commands.len(), 1);
    // The next application is not the one to photograph.
    host.reset_for_app_switch(root, None);
    assert!(host.render_commands.is_empty());
}

#[test]
fn aligned_and_wrapped_text() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let host = &mut host;
    let call = |host: &mut HeadlessHost, f, args: &[Element]| eval_builtin_function(f, args, VmRights::Mod, host);
    let drawn = |host: &mut HeadlessHost| -> Vec<(String, f32, f32)> {
        std::mem::take(&mut host.render_commands)
            .into_iter()
            .map(|c| match c {
                RenderCommand::DisplayText { text, x, y, .. } => (text, x, y),
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    };
    let white = u(0xFFFF_FFFF);
    let aligned = |align| [u(0), s("abcd\nab"), u(100), u(10), u(10), u(align), white.clone()];
    call(host, B::DisplayTextAlignedAt, &aligned(2)).unwrap();
    assert_eq!(drawn(host), [("abcd".to_string(), 80.0, 10.0), ("ab".to_string(), 90.0, 22.0)]);
    call(host, B::DisplayTextAlignedAt, &aligned(3)).unwrap();
    assert_eq!(drawn(host), [("abcd".to_string(), 60.0, 10.0), ("ab".to_string(), 80.0, 22.0)]);
    assert_eq!(error_name(call(host, B::DisplayTextAlignedAt, &aligned(4))), errors::ARGUMENT_ERROR);

    call(host, B::DisplayTextWrappedAt, &[u(0), s("one two three"), u(5), u(6), u(70), u(10), white.clone()]).unwrap();
    assert_eq!(drawn(host), [("one two\nthree".to_string(), 5.0, 6.0)]);
    let height = call(host, B::MeasureWrappedTextHeight, &[u(0), s("one two three"), u(70), u(10)]).unwrap();
    assert_eq!(height.value, Value::Float(Some(22.0)));
    let negative = [u(0), s("a"), Element::init(Value::Integer(Some(-1))), u(10)];
    assert_eq!(error_name(call(host, B::MeasureWrappedTextHeight, &negative)), errors::ARGUMENT_ERROR);
    assert!(host.render_commands.is_empty());
}

#[test]
fn clips_and_blend_modes() {
    use crate::host::types::Clip;
    use BuiltinFunctionBytecode as B;
    use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
    let mut host = HeadlessHost::new();
    host.set_logical_size(100, 100);
    let host = &mut host;
    let call = |host: &mut HeadlessHost, f, args: &[Element]| eval_builtin_function(f, args, VmRights::Mod, host);
    let sent = |host: &mut HeadlessHost| std::mem::take(&mut host.render_commands);
    let clip = |x, y, width, height| RenderCommand::SetClip(Some(Clip { x, y, width, height }));
    let rect = |v: [u64; 4]| v.map(u);

    // A clip in a clip keeps their common part; each `EndClip` removes one.
    call(host, B::BeginClip, &rect([10, 10, 50, 50])).unwrap();
    call(host, B::BeginClip, &rect([40, 0, 50, 30])).unwrap();
    call(host, B::BeginClip, &rect([0, 0, 5, 5])).unwrap();
    for _ in 0..4 {
        call(host, B::EndClip, &[]).unwrap();
    }
    assert_eq!(sent(host), [
        clip(10.0, 10.0, 50.0, 50.0),
        clip(40.0, 10.0, 20.0, 20.0),
        clip(40.0, 10.0, 0.0, 0.0),
        clip(40.0, 10.0, 20.0, 20.0),
        clip(10.0, 10.0, 50.0, 50.0),
        RenderCommand::SetClip(None),
    ]);
    let negative = [u(0), u(0), Element::init(Value::Integer(Some(-1))), u(0)];
    assert_eq!(error_name(call(host, B::BeginClip, &negative)), errors::ARGUMENT_ERROR);

    // Through the camera, like the draws.
    host.set_camera(Camera::centred_on(0.0, 0.0, 2.0, (100, 100)));
    call(host, B::BeginClip, &rect([0, 0, 10, 10])).unwrap();
    assert_eq!(sent(host).last(), Some(&clip(50.0, 50.0, 20.0, 20.0)));
    host.set_camera(Camera::IDENTITY);

    // A canvas starts without a clip; the one of the screen comes back after it.
    let canvas = host.create_canvas(8, 8).unwrap();
    sent(host);
    host.begin_canvas(canvas).unwrap();
    host.begin_clip(0.0, 0.0, 4.0, 4.0);
    host.end_canvas();
    assert_eq!(sent(host), [
        RenderCommand::SetTarget(Some(canvas)),
        clip(0.0, 0.0, 4.0, 4.0),
        RenderCommand::SetTarget(None),
        clip(50.0, 50.0, 20.0, 20.0),
    ]);
    // A frame starts without one.
    host.begin_frame(0.016);
    call(host, B::EndClip, &[]).unwrap();
    assert!(sent(host).is_empty());

    // The blend mode belongs to the application and lasts.
    call(host, B::SetBlendMode, &[u(2)]).unwrap();
    assert_eq!(sent(host), [RenderCommand::SetBlendMode(ApicaBlendMode::Additive)]);
    assert_eq!(error_name(call(host, B::SetBlendMode, &[u(9)])), errors::ARGUMENT_ERROR);
    host.begin_frame(0.016);
    let state = host.take_app_state();
    assert_eq!(host.blend_mode, ApicaBlendMode::Alpha);
    host.restore_app_state(state);
    assert_eq!(host.blend_mode, ApicaBlendMode::Additive);
    host.release_app_resources();
    assert_eq!(host.blend_mode, ApicaBlendMode::Alpha);
}

#[test]
fn colours_as_values() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
        eval_builtin_function(bytecode, args, VmRights::App, host)
    };
    assert!(matches!(call(&mut host, B::HexColor, &[u(0x80FF_8800)]).unwrap().value, Value::UnsignedInteger(Some(0x80FF_8800))));
    assert_eq!(error_name(call(&mut host, B::HexColor, &[u(0x1_0000_0000)])), errors::ARGUMENT_ERROR);
    // The window is opaque: the alpha is ignored.
    call(&mut host, B::SetWindowClearColor, &[u(0x0010_121C)]).unwrap();
    assert_eq!(host.clear_color, (0x10, 0x12, 0x1C));
    assert_eq!(error_name(call(&mut host, B::SetWindowClearColor, &[u(0x1_0000_0000)])), errors::ARGUMENT_ERROR);
}

fn drawn_shapes(host: &HeadlessHost) -> Vec<Shape> {
    host.render_commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::DrawShape(shape) => Some(*shape),
            _ => None,
        })
        .collect()
}

#[test]
fn polygons_arcs_and_pixels() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let red = u(0xFFFF_0000);
    call(&mut host, B::DrawPixelAt, &[f(3.0), f(4.0), red.clone()]).unwrap();
    let square = floats(&[0.0, 0.0, 10.0, 0.0, 10.0, 10.0, 0.0, 10.0]);
    call(&mut host, B::DrawPolygonAt, &[square.clone(), red.clone()]).unwrap();
    let drawn = drawn_shapes(&host);
    assert_eq!((drawn[0].x, drawn[0].width), (3.0, 1.0));
    assert_eq!(drawn.len(), 3, "a pixel and two triangles");
    assert!(drawn[1..].iter().all(|s| s.kind == ShapeKind::Triangle && s.inner_edges.count_ones() == 1));

    host.render_commands.clear();
    call(&mut host, B::DrawPolygonOutlineAt, &[square, f(2.0), red.clone()]).unwrap();
    assert_eq!(drawn_shapes(&host).len(), 8, "four sides and four round corners");
    for bad in [floats(&[0.0, 0.0, 1.0]), floats(&[0.0, 0.0, 10.0, 10.0, 10.0, 0.0, 0.0, 10.0]), floats(&[0.0, f64::NAN, 1.0, 1.0, 2.0, 0.0])] {
        assert_eq!(error_name(call(&mut host, B::DrawPolygonAt, &[bad, red.clone()])), errors::ARGUMENT_ERROR);
    }

    host.render_commands.clear();
    call(&mut host, B::DrawArcAt, &[f(50.0), f(50.0), f(20.0), f(0.0), f(3.0), f(4.0), red.clone()]).unwrap();
    call(&mut host, B::DrawSectorAt, &[f(50.0), f(50.0), f(20.0), f(0.0), f(1.0), red.clone()]).unwrap();
    let [arc, sector] = drawn_shapes(&host)[..] else { panic!("two shapes") };
    assert_eq!((arc.kind, arc.points[0], arc.points[1][0], arc.outline), (ShapeKind::Arc, [0.0, 3.0], 20.0, Some(4.0)));
    assert_eq!((sector.points[1][0], sector.outline), (10.0, Some(20.0)), "a ring from the centre to the radius");
    assert_eq!(error_name(call(&mut host, B::DrawArcAt, &[f(0.0), f(0.0), f(-1.0), f(0.0), f(1.0), f(1.0), red.clone()])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::DrawSectorAt, &[f(0.0), f(0.0), f(1.0), f(f64::INFINITY), f(1.0), red])), errors::ARGUMENT_ERROR);
}

#[test]
fn canvases() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let canvas = call(&mut host, B::CreateCanvas, &[u(64), u(32)]).unwrap();
    let Value::UnsignedInteger(Some(id)) = canvas.value else { panic!("a canvas id") };
    call(&mut host, B::BeginCanvas, std::slice::from_ref(&canvas)).unwrap();
    call(&mut host, B::ClearCanvas, &[canvas.clone(), u(0)]).unwrap();
    // A canvas is not drawn on itself.
    assert_eq!(error_name(call(&mut host, B::DrawCanvasAt, &[canvas.clone(), f(0.0), f(0.0)])), errors::ARGUMENT_ERROR);
    call(&mut host, B::EndCanvas, &[]).unwrap();
    call(&mut host, B::DrawCanvasAt, &[canvas.clone(), f(5.0), f(6.0)]).unwrap();
    let tint = u(0xFFFF_FFFF);
    let flip = Element::init(Value::Boolean(Some(true)));
    call(&mut host, B::DrawCanvasExAt, &[canvas.clone(), f(0.0), f(0.0), f(128.0), f(64.0), f(0.5), flip.clone(), flip, tint]).unwrap();
    assert_eq!(
        host.render_commands,
        vec![
            RenderCommand::CreateCanvas { id, width: 64, height: 32 },
            RenderCommand::SetTarget(Some(id)),
            RenderCommand::ClearCanvas { id, color: (0, 0, 0, 0) },
            RenderCommand::SetTarget(None),
            RenderCommand::DrawSprite2D { spritesheet: id, frame: 0, x: 5.0, y: 6.0, size: Some((64.0, 32.0)), angle: 0.0, flip_x: false, flip_y: false, tint: NO_TINT },
            RenderCommand::DrawSprite2D { spritesheet: id, frame: 0, x: 0.0, y: 0.0, size: Some((128.0, 64.0)), angle: 0.5, flip_x: true, flip_y: true, tint: NO_TINT },
        ]
    );
    // A frame starts on the screen; an unloaded canvas is unknown.
    call(&mut host, B::BeginCanvas, std::slice::from_ref(&canvas)).unwrap();
    host.begin_frame(0.016);
    host.render_commands.clear();
    call(&mut host, B::EndCanvas, &[]).unwrap();
    assert!(host.render_commands.is_empty());
    call(&mut host, B::UnloadCanvas, std::slice::from_ref(&canvas)).unwrap();
    assert_eq!(error_name(call(&mut host, B::BeginCanvas, &[canvas])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::CreateCanvas, &[u(0), u(10)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::CreateCanvas, &[u(5000), u(10)])), errors::ARGUMENT_ERROR);
    for _ in 0..crate::host::headless::MAX_CANVASES {
        call(&mut host, B::CreateCanvas, &[u(1), u(1)]).unwrap();
    }
    assert_eq!(error_name(call(&mut host, B::CreateCanvas, &[u(1), u(1)])), errors::ARGUMENT_ERROR);
    // Closing the application unloads its canvases.
    host.render_commands.clear();
    host.release_app_resources();
    let unloads = host.render_commands.iter().filter(|c| matches!(c, RenderCommand::UnloadCanvas { .. })).count();
    assert_eq!(unloads, crate::host::headless::MAX_CANVASES);
}

#[test]
fn colour_utilities() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let color = |host: &mut HeadlessHost, bytecode, args: &[Element]| match run(host, bytecode, args) {
        Value::UnsignedInteger(Some(c)) => c,
        other => panic!("{other:?}"),
    };
    assert_eq!(color(&mut host, B::HSVColor, &[u(0), u(1), u(1)]), 0xFFFF_0000);
    assert_eq!(color(&mut host, B::HSVColor, &[u(120), u(1), u(1)]), 0xFF00_FF00);
    assert_eq!(color(&mut host, B::HSVColor, &[int(-120), u(1), u(1)]), 0xFF00_00FF, "hues wrap around");
    assert_eq!(color(&mut host, B::HSVColor, &[u(30), float(0.0), float(0.5)]), 0xFF80_8080);
    assert_eq!(color(&mut host, B::HSVColor, &[u(30), u(1), u(1)]), 0xFFFF_8000);
    assert_eq!(color(&mut host, B::LerpColor, &[u(0xFF00_0000), u(0x00FF_FFFF), float(0.5)]), 0x8080_8080);
    assert_eq!(color(&mut host, B::LerpColor, &[u(0xFF00_0000), u(0xFFFF_FFFF), u(3)]), 0xFFFF_FFFF, "t is clamped");
    assert_eq!(color(&mut host, B::ColorWithAlpha, &[u(0xFF12_3456), u(0x40)]), 0x4012_3456);
    for (bytecode, args) in [
        (B::HSVColor, vec![u(0), float(1.5), u(1)]),
        (B::HSVColor, vec![float(f64::INFINITY), u(1), u(1)]),
        (B::LerpColor, vec![u(0x1_0000_0000), u(0), u(0)]),
        (B::ColorWithAlpha, vec![u(0), u(256)]),
    ] {
        let result = eval_builtin_function(bytecode, &args, VmRights::App, &mut host);
        assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "{bytecode:?} {args:?}");
    }
}

#[test]
fn shake_coloured_text_and_rounded_rectangles() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let shakes = |host: &HeadlessHost| -> Vec<(f32, f32)> {
        host.render_commands
            .iter()
            .filter_map(|c| match c {
                RenderCommand::SetShake { x, y } => Some((*x, *y)),
                _ => None,
            })
            .collect()
    };
    run(&mut host, B::ShakeCamera, &[u(8), float(0.5)]);
    host.begin_frame(0.1);
    let first = shakes(&host);
    assert_eq!(first.len(), 1);
    // 0.4 s left of 0.5: at most 80% of the intensity.
    assert!(first[0].0.abs() <= 6.4 + 1e-4 && first[0].1.abs() <= 6.4 + 1e-4, "{first:?}");
    for _ in 0..5 {
        host.begin_frame(0.1);
    }
    assert_eq!(shakes(&host).last(), Some(&(0.0, 0.0)), "the shake ends");
    let count = shakes(&host).len();
    host.begin_frame(0.1);
    assert_eq!(shakes(&host).len(), count, "a still screen sends nothing");
    run(&mut host, B::ShakeCamera, &[u(8), u(10)]);
    host.begin_frame(0.1);
    run(&mut host, B::ShakeCamera, &[u(0), u(0)]);
    assert_eq!(shakes(&host).last(), Some(&(0.0, 0.0)), "ShakeCamera(0, 0) stops it");
    for args in [[int(-1), u(1)], [u(1), float(f64::INFINITY)]] {
        let result = eval_builtin_function(B::ShakeCamera, &args, VmRights::App, &mut host);
        assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "{args:?}");
    }

    host.render_commands.clear();
    run(&mut host, B::DisplayTextColoredAt, &[u(0), s("Hi"), u(4), float(8.5), u(16), u(0x80FF_0000)]);
    run(&mut host, B::DisplayTextAt, &[u(0), s("Hi"), u(4), u(8), u(16)]);
    assert_eq!(
        host.render_commands,
        [
            RenderCommand::DisplayText { font: 0, text: "Hi".into(), x: 4.0, y: 8.5, size: 16.0, color: (0xFF, 0, 0, 0x80), angle: 0.0 },
            RenderCommand::DisplayText { font: 0, text: "Hi".into(), x: 4.0, y: 8.0, size: 16.0, color: NO_TINT, angle: 0.0 },
        ]
    );

    host.render_commands.clear();
    run(&mut host, B::DrawRoundedRectangleAt, &[u(1), u(2), u(30), u(20), u(4), u(0xFFFF_FFFF)]);
    run(&mut host, B::DrawRoundedRectangleOutlineAt, &[u(1), u(2), u(30), u(20), u(4), float(1.5), u(0xFFFF_FFFF)]);
    let white = (255, 255, 255, 255);
    assert_eq!(
        host.render_commands,
        [
            RenderCommand::DrawShape(Shape::rounded(1.0, 2.0, 30.0, 20.0, 4.0, white)),
            RenderCommand::DrawShape(Shape::rounded(1.0, 2.0, 30.0, 20.0, 4.0, white).outlined(1.5)),
        ]
    );
    let result = eval_builtin_function(B::DrawRoundedRectangleAt, &[u(0), u(0), u(1), u(1), int(-1), u(0)], VmRights::App, &mut host);
    assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "negative radius");

    // A paused application does not shake.
    run(&mut host, B::ShakeCamera, &[u(8), u(10)]);
    host.render_commands.clear();
    let _ = host.take_app_state();
    assert_eq!(shakes(&host), [(0.0, 0.0)]);
}
