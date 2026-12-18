//! The camera, the clipping, the blending, the lights and the effects on the screen.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use apica_common::operations::builtins::functions::{
    arg, extract_str, extract_u64, float_args, float_value,
};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::Value;
use crate::host::{Camera, CameraSetup, Host};
use crate::host::render::effects::Light;
use crate::host::types::{NO_TINT, RenderCommand};
use super::arguments::{angle_arg, color, length, not_a_member, null, shape_lengths};
use super::files::file_error;

/// The camera, the clipping and the blending.
pub(super) fn camera_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {
        B::SetCamera => {
            let [x, y, zoom] = float_args(args, "SetCamera")?;
            if !(x.is_finite() && y.is_finite() && zoom.is_finite() && zoom > 0.0) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid camera ({x}, {y}) x{zoom} in `APICA::SetCamera`: expected finite numbers and a positive zoom"),
                ));
            }
            host.set_up_camera(CameraSetup { view: Some((x, y, zoom)), ..host.get_camera_setup() });
            Ok(Element::init(Value::Null))
        }
        B::ResetCamera => {
            host.set_up_camera(CameraSetup { view: None, ..host.get_camera_setup() });
            Ok(Element::init(Value::Null))
        }
        B::SetCameraRotation => {
            let angle = angle_arg(args, 0, "angle", "SetCameraRotation")?;
            host.set_up_camera(CameraSetup { angle, ..host.get_camera_setup() });
            Ok(Element::init(Value::Null))
        }
        B::SetCameraBounds => {
            let name = "SetCameraBounds";
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            if ![x, y, width, height].iter().all(|v| v.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid bounds in `APICA::{name}`: expected finite numbers"),
                ));
            }
            host.set_up_camera(CameraSetup { bounds: [x, y, width, height], ..host.get_camera_setup() });
            Ok(Element::init(Value::Null))
        }
        B::WorldToScreenX | B::WorldToScreenY => {
            let name = if bytecode == B::WorldToScreenX { "WorldToScreenX" } else { "WorldToScreenY" };
            let [x, y] = float_args(args, name)?;
            let (sx, sy) = host.get_camera().to_screen(x, y);
            float_value(if bytecode == B::WorldToScreenX { sx } else { sy })
        }
        B::GetMouseWorldX | B::GetMouseWorldY => {
            let (mx, my) = host.get_mouse_position();
            let (wx, wy) = host.get_camera().to_world(mx, my);
            float_value(if bytecode == B::GetMouseWorldX { wx } else { wy })
        }

        B::ShakeCamera => {
            let [intensity, duration] =
                shape_lengths(args, 0, 0, ["intensity", "duration"], "ShakeCamera")?;
            if !(intensity.is_finite() && duration.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    "Invalid shake in `APICA::ShakeCamera`: expected finite numbers".to_string(),
                ));
            }
            host.shake_camera(intensity, duration);
            Ok(Element::init(Value::Null))
        }
        B::BeginClip => {
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], "BeginClip")?;
            host.begin_clip(x, y, width, height);
            Ok(Element::init(Value::Null))
        }
        B::EndClip => {
            host.end_clip();
            Ok(Element::init(Value::Null))
        }
        B::SetBlendMode => {
            let raw = extract_u64(arg(args, 0, "SetBlendMode")?, "SetBlendMode")?;
            let mode = ApicaBlendMode::from_u64(raw)
                .ok_or_else(|| not_a_member("blend mode", raw, "BlendMode", "SetBlendMode"))?;
            host.set_blend_mode(mode);
            Ok(Element::init(Value::Null))
        }
        B::SaveScreenshot => {
            let path = extract_str(arg(args, 0, "SaveScreenshot")?, "SaveScreenshot")?;
            host.save_screenshot(path).map_err(|reason| file_error(reason, "SaveScreenshot"))?;
            Ok(Element::init(Value::Null))
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// The part of the world the screen shows: x, y, width, height.
pub(super) fn visible_world(host: &dyn Host) -> [f64; 4] {
    let (width, height) = host.get_renderer_size();
    let camera = host.get_camera();
    Camera::bounding_box([0.0, 0.0, f64::from(width), f64::from(height)], |x, y| camera.to_world(x, y))
}

/// Flashes, fades, tints and lights.
pub(super) fn effect_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {
        B::FlashScreen | B::FadeScreen => {
            let color = color(args, 0, name)?;
            let duration = length(args, 1, "duration", name)?;
            let effects = &mut host.app_extras_mut().effects;
            if bytecode == B::FlashScreen {
                effects.flash(color, duration);
            } else {
                effects.fade(color, duration);
            }
            null()
        }
        B::SetGlobalTint => {
            let tint = color(args, 0, name)?;
            host.app_extras_mut().effects.global_tint = tint;
            host.push_render_command(RenderCommand::SetGlobalTint(tint));
            null()
        }
        B::SetAmbientLight => {
            let light = color(args, 0, name)?;
            // White light changes nothing.
            host.app_extras_mut().effects.ambient = (light != NO_TINT).then_some(light);
            null()
        }
        B::DrawLight => {
            let [x, y, radius] = shape_lengths(args, 0, 2, ["x", "y", "radius"], name)?;
            let color = color(args, 3, name)?;
            let camera = host.get_camera();
            let (x, y) = camera.to_screen(x, y);
            host.app_extras_mut().effects.add_light(Light { x, y, radius: radius * camera.zoom, color });
            null()
        }
        _ => unreachable!("routed by the caller"),
    }
}
