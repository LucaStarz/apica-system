//! The builtin functions added in 0.14.0 that need the host: the window, the input, the
//! drawings, the interface, the sounds, the collisions of images, the spatial grids, the files
//! and the saved data. Those that only compute are in `apica_common::operations`.

use crate::host::drawing;
use crate::host::effects::Light;
use crate::host::geometry;
use crate::host::grid::{MAX_GRIDS, SpatialGrid};
use crate::host::images::{PlacedFrame, Picture, frames_collide};
use crate::host::particles::{Emitter, MAX_EMITTERS};
use crate::host::polygon::triangulate;
use crate::host::store::fits;
use crate::host::text;
use crate::host::types::{NO_TINT, RenderCommand};
use crate::host::ui::{Widget, WidgetResult};
use crate::host::window::WindowMode;
use crate::host::{AudioCommand, Camera, Host, Rgba, Shape};
use crate::vm::builtins::{
    MAX_PITCH, bool_value, canvas_error, extract_bool, extract_i64, file_error, move_result_value, particle_settings,
    rectangles, shape_lengths,
};
use apica_common::bytecodes::{BuiltinFunctionBytecode, TypeBytecode};
use apica_common::constants::enums::{
    ApicaAudioEffect, ApicaCursorShape, ApicaMessageBoxKind, ApicaScalingMode, ApicaSoundGroup, ApicaWave,
};
use apica_common::constants::errors;
use apica_common::constants::gamepad::MAX_GAMEPADS;
use apica_common::constants::shapes::SIZE_STRUCT_NAME;
use apica_common::operations::functions::{
    arg, argb_value, extract_color, extract_f64, extract_str, extract_u64, float_value, uint_value, unit_arg,
};
use apica_common::operations::geometry::{float_list, instance};
use apica_common::operations::serialize::serialize;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{ListValue, TypeValue, Value};
use std::sync::Arc;

/// Most frames per second an application asks for.
const MAX_TARGET_FPS: u64 = 1000;
/// Largest image of a cursor or of a window icon, in pixels on each side.
const MAX_CURSOR_SIZE: u32 = 256;
const MAX_ICON_SIZE: u32 = 1024;
/// Fastest time of an application, in times the real one.
const MAX_TIME_SCALE: f64 = 100.0;
/// Most lines of `APICA::DrawGrid` on each axis.
const MAX_GRID_LINES: f64 = 4096.0;
/// Most tiles of `APICA::DrawTiledBackground`.
const MAX_BACKGROUND_TILES: f64 = 65_536.0;
/// Most bands of `APICA::GetMusicSpectrum`.
const MAX_SPECTRUM_BANDS: u64 = 256;
/// Highest frequency of `APICA::PlayTone`, and its longest duration.
const MAX_TONE_FREQUENCY: f64 = 20_000.0;
const MAX_TONE_SECONDS: f64 = 60.0;
/// Most decimals of `APICA::FormatNumber`.
const MAX_DECIMALS: u64 = 20;

fn null() -> OperationResult {
    Ok(Element::init(Value::Null))
}

fn int_value(v: i64) -> OperationResult {
    Ok(Element::init(Value::Integer(Some(v))))
}

fn text_value(text: impl Into<apica_common::values::Text>) -> OperationResult {
    Ok(Element::init(Value::String(Some(text.into()))))
}

fn invalid(what: &str, reason: impl std::fmt::Display, name: &str) -> Signal {
    Signal::error(errors::ARGUMENT_ERROR, format!("Invalid {what} in `APICA::{name}`: {reason}"))
}

/// A finite number.
fn finite(args: &[Element], index: usize, what: &str, name: &str) -> Result<f64, Signal> {
    let value = extract_f64(arg(args, index, name)?, name)?;
    if value.is_finite() { Ok(value) } else { Err(invalid(what, format!("expected a finite number, got {value}"), name)) }
}

/// A finite number, not negative.
fn length(args: &[Element], index: usize, what: &str, name: &str) -> Result<f64, Signal> {
    let value = finite(args, index, what, name)?;
    if value >= 0.0 { Ok(value) } else { Err(invalid(what, format!("expected a positive number, got {value}"), name)) }
}

/// A finite number above zero.
fn positive(args: &[Element], index: usize, what: &str, name: &str) -> Result<f64, Signal> {
    let value = finite(args, index, what, name)?;
    if value > 0.0 { Ok(value) } else { Err(invalid(what, format!("expected a number above 0, got {value}"), name)) }
}

fn color(args: &[Element], index: usize, name: &str) -> Result<Rgba, Signal> {
    extract_color(arg(args, index, name)?, name)
}

fn string<'a>(args: &'a [Element], index: usize, name: &str) -> Result<&'a str, Signal> {
    extract_str(arg(args, index, name)?, name)
}

fn uint(args: &[Element], index: usize, name: &str) -> Result<u64, Signal> {
    extract_u64(arg(args, index, name)?, name)
}

fn boolean(args: &[Element], index: usize, name: &str) -> Result<bool, Signal> {
    extract_bool(arg(args, index, name)?, name)
}

/// A member of a builtin enumeration.
fn member<T>(args: &[Element], index: usize, from: fn(u64) -> Option<T>, enumeration: &str, name: &str) -> Result<T, Signal> {
    let value = uint(args, index, name)?;
    from(value).ok_or_else(|| invalid(enumeration, format!("`{value}` is not a member of `APICA::{enumeration}`"), name))
}

/// The points `[x, y, x…]` of a list argument.
fn points(args: &[Element], index: usize, name: &str) -> Result<Vec<(f64, f64)>, Signal> {
    let numbers = float_list(arg(args, index, name)?, "points", name)?;
    if numbers.len() % 2 != 0 || numbers.iter().any(|v| !v.is_finite()) {
        return Err(invalid("points", "expected finite numbers, an x and a y for each point", name));
    }
    Ok(numbers.chunks(2).map(|p| (p[0], p[1])).collect())
}

/// The texts of a `list<string>` argument.
fn texts(args: &[Element], index: usize, what: &str, name: &str) -> Result<Vec<String>, Signal> {
    let Value::List(list) = &arg(args, index, name)?.value else {
        return Err(invalid(what, "expected a list of texts", name));
    };
    let items = list.items.as_ref().ok_or_else(|| invalid(what, "the list is null", name))?;
    items
        .iter()
        .map(|item| match item {
            Value::String(Some(text)) => Ok(text.to_string()),
            _ => Err(invalid(what, "expected texts that are not null", name)),
        })
        .collect()
}

fn list_of(kind: TypeBytecode, items: Vec<Value>) -> OperationResult {
    Ok(Element::init(Value::List(Box::new(ListValue { items: Some(items), r#type: TypeValue::new(kind, false) }))))
}

fn unknown_sound(id: u64, name: &str) -> Signal {
    Signal::error(errors::ARGUMENT_ERROR, format!("Unknown sound `{id}` in `APICA::{name}`: load it with `APICA::LoadSound`"))
}

fn unknown_spritesheet(id: u64, name: &str) -> Signal {
    Signal::error(
        errors::ARGUMENT_ERROR,
        format!("Unknown spritesheet `{id}` in `APICA::{name}`: load it with `APICA::LoadSpritesheet2D`"),
    )
}

/// The image of a spritesheet and the rectangle of one of its frames.
fn frame_of(host: &mut dyn Host, sheet: u64, frame: u64, name: &str) -> Result<(Arc<Picture>, [u32; 4]), Signal> {
    let picture = host.picture(sheet).ok_or_else(|| unknown_spritesheet(sheet, name))?;
    let (columns, rows) = (host.get_spritesheet_2d_columns(sheet), host.get_spritesheet_2d_rows(sheet));
    let rect = picture
        .frame_rect(columns, rows, frame)
        .ok_or_else(|| invalid("frame", format!("the spritesheet `{sheet}` has no frame {frame}"), name))?;
    Ok((picture, rect))
}

/// The frame as an image of its own.
fn crop(picture: &Picture, [x, y, width, height]: [u32; 4]) -> Picture {
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    for row in y..y + height {
        let start = (row as usize * picture.width as usize + x as usize) * 4;
        pixels.extend_from_slice(&picture.pixels[start..start + width as usize * 4]);
    }
    Picture { width, height, pixels }
}

/// The part of the world the screen shows: x, y, width, height.
fn visible_world(host: &dyn Host) -> [f64; 4] {
    let (width, height) = host.get_renderer_size();
    let camera = host.get_camera();
    Camera::bounding_box([0.0, 0.0, f64::from(width), f64::from(height)], |x, y| camera.to_world(x, y))
}

fn draw_shapes(host: &mut dyn Host, shapes: Vec<Shape>) {
    for shape in shapes {
        host.draw_shape(shape);
    }
}

fn widget_result(result: Result<WidgetResult, String>, name: &str) -> OperationResult {
    match result.map_err(|reason| invalid("call", reason, name))? {
        WidgetResult::Nothing => null(),
        WidgetResult::Bool(value) => bool_value(value),
        WidgetResult::Number(value) => float_value(value),
        WidgetResult::Index(value) => uint_value(value),
        WidgetResult::Text(text, _) => text_value(text),
    }
}

/// Runs one of the functions of this module.
pub fn eval(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {
        // Window and screen.
        B::GetMonitorCount => uint_value(host.window_state().monitors.len() as u64),
        B::GetMonitorWidth | B::GetMonitorHeight | B::GetMonitorRefreshRate => {
            let index = uint(args, 0, name)?;
            let monitor = usize::try_from(index).ok().and_then(|i| host.window_state().monitors.get(i).copied());
            uint_value(monitor.map_or(0, |m| {
                u64::from(match bytecode {
                    B::GetMonitorWidth => m.width,
                    B::GetMonitorHeight => m.height,
                    _ => m.refresh_rate,
                })
            }))
        }
        B::SetWindowPosition => {
            let clamp = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let x = clamp(extract_i64(arg(args, 0, name)?, name)?);
            let y = clamp(extract_i64(arg(args, 1, name)?, name)?);
            host.window_state_mut().requests.position = Some((x, y));
            null()
        }
        B::GetWindowX => int_value(i64::from(host.window_state().position.0)),
        B::GetWindowY => int_value(i64::from(host.window_state().position.1)),
        B::CenterWindow => {
            host.window_state_mut().requests.center = true;
            null()
        }
        B::SetTargetFPS => {
            let fps = uint(args, 0, name)?;
            if fps > MAX_TARGET_FPS {
                return Err(invalid("rate", format!("expected at most {MAX_TARGET_FPS} frames per second (0 for no limit)"), name));
            }
            host.app_extras_mut().window.target_fps = fps as u32;
            null()
        }
        B::SetVSync => {
            host.app_extras_mut().window.vsync = boolean(args, 0, name)?;
            null()
        }
        B::SetWindowIcon => {
            let path = string(args, 0, name)?;
            let picture = host.read_picture(path).map_err(|reason| file_error(reason, name))?;
            if picture.width > MAX_ICON_SIZE || picture.height > MAX_ICON_SIZE {
                return Err(invalid("icon", format!("expected at most {MAX_ICON_SIZE} pixels on each side"), name));
            }
            host.app_extras_mut().window.icon = Some(Arc::new(picture));
            null()
        }
        B::MinimizeWindow | B::MaximizeWindow | B::RestoreWindow => {
            let mode = match bytecode {
                B::MinimizeWindow => WindowMode::Minimized,
                B::MaximizeWindow => WindowMode::Maximized,
                _ => WindowMode::Restored,
            };
            host.window_state_mut().requests.mode = Some(mode);
            null()
        }
        B::IsWindowMinimized => bool_value(host.window_state().minimized),
        B::IsWindowMaximized => bool_value(host.window_state().maximized),
        B::RequestWindowAttention => {
            host.window_state_mut().requests.attention = true;
            null()
        }
        B::SetRendererSize => {
            let width = u32::try_from(uint(args, 0, name)?).unwrap_or(u32::MAX);
            let height = u32::try_from(uint(args, 1, name)?).unwrap_or(u32::MAX);
            host.set_logical_size(width, height);
            null()
        }
        B::SetScalingMode => {
            host.app_extras_mut().window.scaling_mode = member(args, 0, ApicaScalingMode::from_u64, "ScalingMode", name)?;
            null()
        }
        B::SetKeepScreenOn => {
            host.app_extras_mut().window.keep_screen_on = boolean(args, 0, name)?;
            null()
        }
        B::GetDPIScale => float_value(host.window_state().dpi_scale),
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
        B::CreateEmitter => {
            let settings = particle_settings(arg(args, 0, name)?, name)?;
            let (x, y) = (finite(args, 1, "x", name)?, finite(args, 2, "y", name)?);
            let rate = length(args, 3, "rate", name)?;
            if host.particles_mut().emitters.len() >= MAX_EMITTERS {
                return Err(invalid("call", format!("too many emitters (at most {MAX_EMITTERS}): stop some with `APICA::StopEmitter`"), name));
            }
            let id = host.alloc_id();
            host.particles_mut().emitters.insert(id, Emitter::new(settings, (x, y), rate));
            uint_value(id)
        }
        B::MoveEmitter => {
            let id = uint(args, 0, name)?;
            let position = (finite(args, 1, "x", name)?, finite(args, 2, "y", name)?);
            let emitter = host.particles_mut().emitters.get_mut(&id).ok_or_else(|| {
                invalid("emitter", format!("unknown emitter `{id}`: create it with `APICA::CreateEmitter`"), name)
            })?;
            emitter.position = position;
            null()
        }
        B::StopEmitter => {
            // Only the owner of an emitter may stop it.
            host.particles_mut().emitters.remove(&uint(args, 0, name)?);
            null()
        }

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

        // Drawing.
        B::DrawPolylineAt | B::DrawSplineAt => {
            let points = points(args, 0, name)?;
            let thickness = length(args, 1, "thickness", name)?;
            let color = color(args, 2, name)?;
            let (points, closed) = if bytecode == B::DrawSplineAt {
                (drawing::spline_points(&points), false)
            } else {
                (points, boolean(args, 3, name)?)
            };
            draw_shapes(host, drawing::polyline(&points, thickness, color, closed));
            null()
        }
        B::DrawDashedLineAt => {
            let [x1, y1, x2, y2, thickness, dash, gap] =
                shape_lengths(args, 0, 4, ["x1", "y1", "x2", "y2", "thickness", "dash", "gap"], name)?;
            if dash <= 0.0 {
                return Err(invalid("dash", "expected a length above 0", name));
            }
            let color = color(args, 7, name)?;
            draw_shapes(host, drawing::dashed_line((x1, y1), (x2, y2), thickness, (dash, gap), color));
            null()
        }
        B::DrawBezierAt => {
            let [x1, y1, cx, cy, x2, y2, thickness] =
                shape_lengths(args, 0, 6, ["x1", "y1", "control x", "control y", "x2", "y2", "thickness"], name)?;
            let color = color(args, 7, name)?;
            let curve = drawing::bezier_points((x1, y1), (cx, cy), (x2, y2));
            draw_shapes(host, drawing::polyline(&curve, thickness, color, false));
            null()
        }
        B::DrawRingAt => {
            let [x, y, inner, outer] = shape_lengths(args, 0, 2, ["x", "y", "inner radius", "outer radius"], name)?;
            let (start, end) = (finite(args, 4, "start angle", name)?, finite(args, 5, "end angle", name)?);
            let color = color(args, 6, name)?;
            host.draw_shape(drawing::ring((x, y), (inner, outer), (start, end), color));
            null()
        }
        B::DrawArrowAt => {
            let [x1, y1, x2, y2, thickness, head] =
                shape_lengths(args, 0, 4, ["x1", "y1", "x2", "y2", "thickness", "head size"], name)?;
            let color = color(args, 6, name)?;
            draw_shapes(host, drawing::arrow((x1, y1), (x2, y2), thickness, head, color));
            null()
        }
        B::DrawGrid => {
            let cell = positive(args, 0, "cell", name)?;
            let color = color(args, 1, name)?;
            let [x, y, width, height] = visible_world(host);
            if width / cell > MAX_GRID_LINES || height / cell > MAX_GRID_LINES {
                return Err(invalid("cell", format!("{cell} draws too many lines on the screen: expected larger cells"), name));
            }
            // One pixel wide on the screen.
            let thickness = (1.0 / host.get_camera().zoom) as f32;
            let mut line = (x / cell).floor() * cell;
            while line <= x + width {
                host.draw_shape(Shape::line(line as f32, y as f32, line as f32, (y + height) as f32, thickness, color));
                line += cell;
            }
            let mut line = (y / cell).floor() * cell;
            while line <= y + height {
                host.draw_shape(Shape::line(x as f32, line as f32, (x + width) as f32, line as f32, thickness, color));
                line += cell;
            }
            null()
        }
        B::DrawGradientCircleAt => {
            let [x, y, radius] = shape_lengths(args, 0, 2, ["x", "y", "radius"], name)?;
            let (inner, outer) = (color(args, 3, name)?, color(args, 4, name)?);
            draw_shapes(host, drawing::gradient_disc((x, y), radius, inner, outer));
            null()
        }
        B::DrawNineSliceAt => {
            let (sheet, frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
            let [x, y, width, height, border] = shape_lengths(args, 2, 2, ["x", "y", "width", "height", "border"], name)?;
            let (_, [fx, fy, fw, fh]) = frame_of(host, sheet, frame, name)?;
            let (fx, fy, fw, fh) = (f64::from(fx), f64::from(fy), f64::from(fw), f64::from(fh));
            let border = border.min(fw / 2.0).min(fh / 2.0).min(width / 2.0).min(height / 2.0);
            let source_x = [fx, fx + border, fx + fw - border, fx + fw];
            let source_y = [fy, fy + border, fy + fh - border, fy + fh];
            let drawn_x = [x, x + border, x + width - border, x + width];
            let drawn_y = [y, y + border, y + height - border, y + height];
            for row in 0..3 {
                for column in 0..3 {
                    let source = [source_x[column], source_y[row], source_x[column + 1] - source_x[column], source_y[row + 1] - source_y[row]];
                    let size = (drawn_x[column + 1] - drawn_x[column], drawn_y[row + 1] - drawn_y[row]);
                    if source[2] > 0.0 && source[3] > 0.0 && size.0 > 0.0 && size.1 > 0.0 {
                        host.draw_sprite_region(sheet, source, (drawn_x[column], drawn_y[row]), size);
                    }
                }
            }
            null()
        }
        B::DrawTexturedPolygonAt => {
            let (sheet, frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
            let corners: Vec<[f32; 2]> = points(args, 2, name)?.into_iter().map(|(x, y)| [x as f32, y as f32]).collect();
            let tint = color(args, 3, name)?;
            let parts = triangulate(&corners).map_err(|reason| invalid("polygon", reason, name))?;
            let (min_x, max_x) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
            let (min_y, max_y) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
            if !parts.is_empty() {
                host.push_render_command(RenderCommand::DrawTexturedTriangles {
                    spritesheet: sheet,
                    frame,
                    triangles: parts.into_iter().map(|(triangle, _)| triangle).collect(),
                    bounds: [min_x, min_y, max_x - min_x, max_y - min_y],
                    tint,
                });
            }
            null()
        }
        B::DrawSpriteBatch => {
            let sheet = uint(args, 0, name)?;
            let numbers = float_list(arg(args, 1, name)?, "sprites", name)?;
            if numbers.len() % 3 != 0 || numbers.iter().any(|v| !v.is_finite()) {
                return Err(invalid("sprites", "expected a frame, an x and a y for each sprite", name));
            }
            for sprite in numbers.chunks(3) {
                if sprite[0] < 0.0 || sprite[0].fract() != 0.0 {
                    return Err(invalid("sprites", format!("the frame `{}` is not a whole number", sprite[0]), name));
                }
                host.draw_sprite_2d_at(sheet, sprite[0] as u64, sprite[1], sprite[2]);
            }
            null()
        }
        B::SetGlobalTint => {
            let tint = color(args, 0, name)?;
            host.app_extras_mut().effects.global_tint = tint;
            host.push_render_command(RenderCommand::SetGlobalTint(tint));
            null()
        }
        B::DrawTiledBackground => {
            let (sheet, frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
            let offset = (finite(args, 2, "x offset", name)?, finite(args, 3, "y offset", name)?);
            let (_, [_, _, fw, fh]) = frame_of(host, sheet, frame, name)?;
            let (fw, fh) = (f64::from(fw), f64::from(fh));
            let [x, y, width, height] = visible_world(host);
            let left = ((x - offset.0) / fw).floor() * fw + offset.0;
            let top = ((y - offset.1) / fh).floor() * fh + offset.1;
            let columns = ((x + width - left) / fw).ceil().max(1.0);
            let rows = ((y + height - top) / fh).ceil().max(1.0);
            if columns * rows > MAX_BACKGROUND_TILES {
                return Err(invalid("background", "its frame is too small for the screen", name));
            }
            let tiles = vec![frame as i32; (columns * rows) as usize];
            host.draw_tilemap(sheet, tiles, columns as u32, (left, top), (fw, fh));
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
        B::GetPixelColor => {
            let (sheet, x, y) = (uint(args, 0, name)?, uint(args, 1, name)?, uint(args, 2, name)?);
            let picture = host.picture(sheet).ok_or_else(|| unknown_spritesheet(sheet, name))?;
            match picture.pixel(x, y) {
                Some(pixel) => argb_value(pixel),
                None => Ok(Element::init(Value::UnsignedInteger(None))),
            }
        }
        B::GetCanvasPixelColor => {
            let (canvas, x, y) = (uint(args, 0, name)?, uint(args, 1, name)?, uint(args, 2, name)?);
            match host.canvas_pixel(canvas, x, y).map_err(|reason| canvas_error(reason, name))? {
                Some(pixel) => argb_value(pixel),
                None => Ok(Element::init(Value::UnsignedInteger(None))),
            }
        }
        B::SaveCanvas => {
            let canvas = uint(args, 0, name)?;
            host.save_canvas(canvas, string(args, 1, name)?).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::CreateImage => {
            let width = u32::try_from(uint(args, 0, name)?).unwrap_or(u32::MAX);
            let height = u32::try_from(uint(args, 1, name)?).unwrap_or(u32::MAX);
            uint_value(host.create_image(width, height).map_err(|reason| invalid("image", reason, name))?)
        }
        B::SetImagePixel => {
            let (image, x, y) = (uint(args, 0, name)?, uint(args, 1, name)?, uint(args, 2, name)?);
            let color = color(args, 3, name)?;
            let picture = host.app_extras_mut().images.get_mut(&image).ok_or_else(|| {
                invalid("image", format!("unknown image `{image}`: create it with `APICA::CreateImage`"), name)
            })?;
            let (width, height) = (picture.width, picture.height);
            if !picture.set_pixel(x, y, color) {
                return Err(Signal::error(
                    errors::INDEX_OUT_OF_BOUNDS_ERROR,
                    format!("Pixel ({x}, {y}) outside the image `{image}` of {width}x{height} in `APICA::{name}`"),
                ));
            }
            null()
        }
        B::UpdateImage => {
            host.update_image(uint(args, 0, name)?).map_err(|reason| invalid("image", reason, name))?;
            null()
        }
        B::SetTextureFilter => {
            let (id, smooth) = (uint(args, 0, name)?, boolean(args, 1, name)?);
            // Only the owner of a spritesheet may change it.
            if host.get_spritesheet_2d_frames(id) > 0 {
                host.push_render_command(RenderCommand::SetTextureFilter { id, smooth });
            }
            null()
        }

        // Time.
        B::SetTimeScale => {
            let scale = length(args, 0, "scale", name)?;
            if scale > MAX_TIME_SCALE {
                return Err(invalid("scale", format!("expected at most {MAX_TIME_SCALE}"), name));
            }
            host.app_extras_mut().time_scale = scale;
            null()
        }

        // Text and interface.
        B::MeasureText => {
            let font = uint(args, 0, name)?;
            let text = string(args, 1, name)?;
            let size = length(args, 2, "size", name)?;
            let (width, height) = text::measure_text(host.get_vector_font(font), text, size);
            let fields = [("width", Value::Float(Some(width))), ("height", Value::Float(Some(height)))];
            Ok(Element::init(instance(SIZE_STRUCT_NAME, &fields)))
        }
        B::DisplayOutlinedTextAt => {
            let font = uint(args, 0, name)?;
            let text = string(args, 1, name)?;
            let [x, y, size] = shape_lengths(args, 2, 2, ["x", "y", "size"], name)?;
            let (fill, outline) = (color(args, 5, name)?, color(args, 6, name)?);
            let thickness = length(args, 7, "thickness", name)?;
            if thickness > 0.0 {
                for (dx, dy) in [(-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0), (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0)] {
                    host.display_text_at(font, text, (x + dx * thickness, y + dy * thickness), size, outline);
                }
            }
            host.display_text_at(font, text, (x, y), size, fill);
            null()
        }
        B::DisplayTextExAt => {
            let font = uint(args, 0, name)?;
            let text = string(args, 1, name)?;
            let [x, y, size] = shape_lengths(args, 2, 2, ["x", "y", "size"], name)?;
            let angle = finite(args, 5, "angle", name)?;
            let scale = length(args, 6, "scale", name)?;
            let color = color(args, 7, name)?;
            host.push_render_command(RenderCommand::DisplayText {
                font,
                text: text.to_string(),
                x: x as f32,
                y: y as f32,
                size: (size * scale) as f32,
                color,
                angle: angle as f32,
            });
            null()
        }
        B::TruncateText => {
            let text = string(args, 0, name)?;
            let font = uint(args, 1, name)?;
            let size = length(args, 2, "size", name)?;
            let width = length(args, 3, "width", name)?;
            text_value(text::truncate_text(host.get_vector_font(font), text, width, size))
        }
        B::Button => {
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let text = string(args, 4, name)?;
            widget_result(host.run_widget(Widget::Button { rect: [x, y, width, height], text }), name)
        }
        B::Checkbox => {
            let position = (finite(args, 0, "x", name)?, finite(args, 1, "y", name)?);
            let (text, checked) = (string(args, 2, name)?, boolean(args, 3, name)?);
            widget_result(host.run_widget(Widget::Checkbox { position, text, checked }), name)
        }
        B::Slider => {
            let [x, y, width] = shape_lengths(args, 0, 2, ["x", "y", "width"], name)?;
            let value = finite(args, 3, "value", name)?;
            let (min, max) = (finite(args, 4, "min", name)?, finite(args, 5, "max", name)?);
            if min > max {
                return Err(apica_common::operations::functions::min_greater_than_max(min, max, name));
            }
            widget_result(host.run_widget(Widget::Slider { position: (x, y), width, value, range: (min, max) }), name)
        }
        B::ProgressBar => {
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let value = extract_f64(arg(args, 4, name)?, name)?;
            widget_result(host.run_widget(Widget::ProgressBar { rect: [x, y, width, height], value }), name)
        }
        B::TextInput => Err(invalid("call", "a text field changes a variable: it is run by the virtual machine", name)),
        B::Dropdown => {
            let id = string(args, 0, name)?;
            let [x, y, width] = shape_lengths(args, 1, 2, ["x", "y", "width"], name)?;
            let options = texts(args, 4, "options", name)?;
            let selected = uint(args, 5, name)?;
            widget_result(host.run_widget(Widget::Dropdown { id, position: (x, y), width, options: &options, selected }), name)
        }
        B::TabBar => {
            let [x, y, width] = shape_lengths(args, 0, 2, ["x", "y", "width"], name)?;
            let tabs = texts(args, 3, "tabs", name)?;
            let selected = uint(args, 4, name)?;
            widget_result(host.run_widget(Widget::TabBar { position: (x, y), width, tabs: &tabs, selected }), name)
        }
        B::BeginScrollArea => {
            let id = string(args, 0, name)?;
            let [x, y, width, height, content_height] =
                shape_lengths(args, 1, 2, ["x", "y", "width", "height", "content height"], name)?;
            widget_result(host.run_widget(Widget::BeginScrollArea { id, rect: [x, y, width, height], content_height }), name)
        }
        B::EndScrollArea => widget_result(host.run_widget(Widget::EndScrollArea), name),
        B::Tooltip => {
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let text = string(args, 4, name)?;
            widget_result(host.run_widget(Widget::Tooltip { rect: [x, y, width, height], text }), name)
        }
        B::MessageBox => {
            let kind = member(args, 0, ApicaMessageBoxKind::from_u64, "MessageBoxKind", name)?;
            let (title, text) = (string(args, 1, name)?, string(args, 2, name)?);
            bool_value(host.message_box(kind, title, text))
        }

        // Sound.
        B::GetMusicVolume => float_value(host.app_extras().audio.music_volume),
        B::GetSoundVolume => {
            let id = uint(args, 0, name)?;
            if !host.owns_sound(id) {
                return Err(unknown_sound(id, name));
            }
            float_value(host.app_extras().audio.sound_volume(id))
        }
        B::SetSoundVolume => {
            let id = uint(args, 0, name)?;
            let volume = unit_arg(args, 1, "volume", name)?;
            if !host.owns_sound(id) {
                return Err(unknown_sound(id, name));
            }
            host.app_extras_mut().audio.sound_volumes.insert(id, volume);
            host.push_audio_command(AudioCommand::SetSoundVolume { id, volume: volume as f32 });
            null()
        }
        B::SetSoundGroup => {
            let id = uint(args, 0, name)?;
            let group = member(args, 1, ApicaSoundGroup::from_u64, "SoundGroup", name)?;
            if !host.owns_sound(id) {
                return Err(unknown_sound(id, name));
            }
            host.app_extras_mut().audio.sound_groups.insert(id, group);
            host.push_audio_command(AudioCommand::SetSoundGroup { id, group });
            null()
        }
        B::SetGroupVolume => {
            let group = member(args, 0, ApicaSoundGroup::from_u64, "SoundGroup", name)?;
            let volume = unit_arg(args, 1, "volume", name)?;
            host.app_extras_mut().audio.group_volumes[group as usize] = volume;
            host.push_audio_command(AudioCommand::SetGroupVolume { group, volume: volume as f32 });
            null()
        }
        B::GetGroupVolume => {
            let group = member(args, 0, ApicaSoundGroup::from_u64, "SoundGroup", name)?;
            float_value(host.app_extras().audio.group_volume(group))
        }
        B::CrossfadeMusic => {
            let id = uint(args, 0, name)?;
            let seconds = length(args, 1, "duration", name)?;
            let looping = boolean(args, 2, name)?;
            if !host.crossfade_music(id, seconds, looping) {
                return Err(unknown_sound(id, name));
            }
            null()
        }
        B::PlaySoundAt => {
            let id = uint(args, 0, name)?;
            let (x, y) = (finite(args, 1, "x", name)?, finite(args, 2, "y", name)?);
            let range = positive(args, 3, "range", name)?;
            if !host.owns_sound(id) {
                return Err(unknown_sound(id, name));
            }
            // Heard from the centre of the screen.
            let (width, height) = host.get_renderer_size();
            let listener = host.get_camera().to_world(f64::from(width) / 2.0, f64::from(height) / 2.0);
            let distance = (x - listener.0).hypot(y - listener.1);
            if distance < range {
                let pan = ((x - listener.0) / range).clamp(-1.0, 1.0);
                host.play_sound_with(id, 1.0 - distance / range, None, Some(pan));
            }
            null()
        }
        B::PlaySoundRandomPitch => {
            let id = uint(args, 0, name)?;
            let (low, high) = (finite(args, 1, "lowest pitch", name)?, finite(args, 2, "highest pitch", name)?);
            if !(low > 0.0 && high <= MAX_PITCH) {
                return Err(invalid("pitch", format!("expected above 0, at most {MAX_PITCH}"), name));
            }
            if low > high {
                return Err(apica_common::operations::functions::min_greater_than_max(low, high, name));
            }
            let pitch = low + (high - low) * host.rng().unit_f64();
            if !host.play_sound_with(id, 1.0, Some(pitch), None) {
                return Err(unknown_sound(id, name));
            }
            null()
        }
        B::SetMusicLoop => {
            let (start, end) = (length(args, 0, "start", name)?, length(args, 1, "end", name)?);
            if end != 0.0 && end <= start {
                return Err(invalid("loop", format!("the end ({end}) must come after the start ({start}), or be 0 for the end of the music"), name));
            }
            host.push_audio_command(AudioCommand::SetMusicLoop { start: start as f32, end: end as f32 });
            null()
        }
        B::PlayTone => {
            let frequency = positive(args, 0, "frequency", name)?;
            let seconds = positive(args, 1, "duration", name)?;
            let wave = member(args, 2, ApicaWave::from_u64, "Wave", name)?;
            let volume = unit_arg(args, 3, "volume", name)?;
            if frequency > MAX_TONE_FREQUENCY || seconds > MAX_TONE_SECONDS {
                return Err(invalid("tone", format!("expected at most {MAX_TONE_FREQUENCY} Hz and {MAX_TONE_SECONDS} seconds"), name));
            }
            host.push_audio_command(AudioCommand::PlayTone { frequency: frequency as f32, seconds: seconds as f32, wave, volume: volume as f32 });
            null()
        }
        B::SetAudioEffect => {
            let effect = member(args, 0, ApicaAudioEffect::from_u64, "AudioEffect", name)?;
            let amount = unit_arg(args, 1, "amount", name)?;
            host.app_extras_mut().audio.effect = (effect, amount);
            host.push_audio_command(AudioCommand::SetAudioEffect { effect, amount: amount as f32 });
            null()
        }
        B::GetMusicSpectrum => {
            let bands = uint(args, 0, name)?;
            if !(1..=MAX_SPECTRUM_BANDS).contains(&bands) {
                return Err(invalid("bands", format!("expected 1 to {MAX_SPECTRUM_BANDS}"), name));
            }
            let levels = spectrum(&host.audio_status().music_samples, bands as usize);
            list_of(TypeBytecode::Float, levels.into_iter().map(|level| Value::Float(Some(level))).collect())
        }

        // Collisions and grids.
        B::DoSpritesCollide => {
            let (first, first_frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
            let position = (finite(args, 2, "x1", name)?, finite(args, 3, "y1", name)?);
            let (second, second_frame) = (uint(args, 4, name)?, uint(args, 5, name)?);
            let other_position = (finite(args, 6, "x2", name)?, finite(args, 7, "y2", name)?);
            let (picture, rect) = frame_of(host, first, first_frame, name)?;
            let (other, other_rect) = frame_of(host, second, second_frame, name)?;
            let a = PlacedFrame { picture: &picture, rect, position };
            let b = PlacedFrame { picture: &other, rect: other_rect, position: other_position };
            bool_value(frames_collide(&a, &b))
        }
        B::CreateSpatialGrid => {
            let cell = positive(args, 0, "cell", name)?;
            if host.app_extras().grids.len() >= MAX_GRIDS {
                return Err(invalid("call", format!("too many grids (at most {MAX_GRIDS})"), name));
            }
            let id = host.alloc_id();
            host.app_extras_mut().grids.insert(id, SpatialGrid::new(cell));
            uint_value(id)
        }
        B::GridInsert | B::GridRemove | B::GridClear | B::QueryGrid => {
            let id = uint(args, 0, name)?;
            let grid = host.app_extras_mut().grids.get_mut(&id).ok_or_else(|| {
                invalid("grid", format!("unknown grid `{id}`: create it with `APICA::CreateSpatialGrid`"), name)
            })?;
            match bytecode {
                B::GridInsert => {
                    let item = uint(args, 1, name)?;
                    let rect = shape_lengths(args, 2, 2, ["x", "y", "width", "height"], name)?;
                    grid.insert(item, rect).map_err(|reason| invalid("rectangle", reason, name))?;
                    null()
                }
                B::GridRemove => {
                    grid.remove(uint(args, 1, name)?);
                    null()
                }
                B::GridClear => {
                    grid.clear();
                    null()
                }
                _ => {
                    let rect = shape_lengths(args, 1, 2, ["x", "y", "width", "height"], name)?;
                    let found = grid.query(rect).map_err(|reason| invalid("rectangle", reason, name))?;
                    list_of(TypeBytecode::UnsignedInt, found.into_iter().map(|id| Value::UnsignedInteger(Some(id))).collect())
                }
            }
        }
        B::MoveCircle => {
            let [x, y, radius] = shape_lengths(args, 0, 2, ["x", "y", "radius"], name)?;
            let (dx, dy) = (finite(args, 3, "dx", name)?, finite(args, 4, "dy", name)?);
            if !(x.is_finite() && y.is_finite() && radius.is_finite()) {
                return Err(invalid("move", "expected finite numbers", name));
            }
            let obstacles = rectangles(arg(args, 5, name)?, "obstacles", name)?;
            Ok(Element::init(move_result_value(geometry::move_circle((x, y), radius, (dx, dy), &obstacles))))
        }

        // Files and data.
        B::SaveData => {
            let key = string(args, 0, name)?;
            let text = serialize(&arg(args, 1, name)?.value)?;
            let (store, path) = host.store().map_err(|reason| file_error(reason, name))?;
            store.set(key, text, &path).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::LoadData => {
            let key = string(args, 0, name)?;
            let default = arg(args, 1, name)?;
            let (store, _) = host.store().map_err(|reason| file_error(reason, name))?;
            Ok(match store.get(key) {
                Some(value) if fits(&value, &default.value) => Element::init(value),
                _ => default.clone(),
            })
        }
        B::DeleteData => {
            let key = string(args, 0, name)?;
            let (store, path) = host.store().map_err(|reason| file_error(reason, name))?;
            store.remove(key, &path).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::HasData => {
            let key = string(args, 0, name)?;
            let (store, _) = host.store().map_err(|reason| file_error(reason, name))?;
            bool_value(store.contains(key))
        }
        B::ListData => {
            let (store, _) = host.store().map_err(|reason| file_error(reason, name))?;
            list_of(TypeBytecode::String, store.keys().into_iter().map(Value::string).collect())
        }
        B::ReadAllText | B::ReadLines => {
            let path = string(args, 0, name)?;
            let bytes = host.read_bytes(path).map_err(|reason| file_error(reason, name))?;
            let text = String::from_utf8(bytes).map_err(|_| file_error(format!("`{path}` is not UTF-8 text"), name))?;
            if bytecode == B::ReadAllText {
                text_value(text)
            } else {
                list_of(TypeBytecode::String, text.lines().map(Value::string).collect())
            }
        }
        B::WriteAllText | B::AppendText => {
            let (path, text) = (string(args, 0, name)?, string(args, 1, name)?);
            host.write_bytes(path, text.as_bytes(), bytecode == B::AppendText).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::ReadBytes => {
            let bytes = host.read_bytes(string(args, 0, name)?).map_err(|reason| file_error(reason, name))?;
            list_of(TypeBytecode::UnsignedInt, bytes.into_iter().map(|b| Value::UnsignedInteger(Some(u64::from(b)))).collect())
        }
        B::WriteBytes => {
            let path = string(args, 0, name)?;
            let Value::List(list) = &arg(args, 1, name)?.value else {
                return Err(invalid("bytes", "expected a list of numbers", name));
            };
            let items = list.items.as_ref().ok_or_else(|| invalid("bytes", "the list is null", name))?;
            let bytes = items
                .iter()
                .map(|item| match item {
                    Value::UnsignedInteger(Some(b)) => u8::try_from(*b).ok(),
                    _ => None,
                })
                .collect::<Option<Vec<u8>>>()
                .ok_or_else(|| invalid("bytes", "expected numbers from 0 to 255", name))?;
            host.write_bytes(path, &bytes, false).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::DeleteDirectory => {
            let (path, recursive) = (string(args, 0, name)?, boolean(args, 1, name)?);
            host.delete_directory(path, recursive).map_err(|reason| file_error(reason, name))?;
            null()
        }
        B::GetFileModifiedTime => {
            uint_value(host.modified_time(string(args, 0, name)?).map_err(|reason| file_error(reason, name))?)
        }

        // System.
        B::ShowNotification => {
            let (title, text) = (string(args, 0, name)?, string(args, 1, name)?);
            host.show_notification(title, text);
            null()
        }
        B::FormatNumber => {
            let value = extract_f64(arg(args, 0, name)?, name)?;
            let decimals = uint(args, 1, name)?;
            if decimals > MAX_DECIMALS {
                return Err(invalid("decimals", format!("expected at most {MAX_DECIMALS}"), name));
            }
            text_value(format_number(value, decimals as usize, host.get_system_language()))
        }

        _ => Err(Signal::error(errors::ARGUMENT_ERROR, format!("`APICA::{name}` is not run by the host"))),
    }
}

/// Runs `APICA::TextInput` with `text`, the text the variable holds: the text it holds after
/// the frame, and whether it changed.
pub fn text_input(args: &[Element], text: &str, host: &mut dyn Host) -> Result<(String, bool), Signal> {
    let name = "TextInput";
    let id = string(args, 0, name)?;
    let [x, y, width] = shape_lengths(args, 1, 2, ["x", "y", "width"], name)?;
    match host.run_widget(Widget::TextInput { id, position: (x, y), width, text }) {
        Ok(WidgetResult::Text(text, changed)) => Ok((text, changed)),
        Ok(_) => Ok((text.to_string(), false)),
        Err(reason) => Err(invalid("call", reason, name)),
    }
}

/// Level of each of `bands` bands of frequencies of `samples` (mono), from the lowest, each band
/// twice as wide as the one before it. The levels go from 0 (silent) to about 1.
fn spectrum(samples: &[f32], bands: usize) -> Vec<f64> {
    let count = samples.len();
    if count < 2 {
        return vec![0.0; bands];
    }
    // The magnitude of each frequency, a Hann window smoothing the ends.
    let bins = count / 2;
    let window = |i: usize| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (count - 1) as f64).cos();
    let windowed: Vec<f64> = samples.iter().enumerate().map(|(i, &s)| f64::from(s) * window(i)).collect();
    let magnitudes: Vec<f64> = (1..=bins)
        .map(|k| {
            let step = std::f64::consts::TAU * k as f64 / count as f64;
            let (mut re, mut im) = (0.0, 0.0);
            for (i, &s) in windowed.iter().enumerate() {
                let (sin, cos) = (step * i as f64).sin_cos();
                re += s * cos;
                im -= s * sin;
            }
            re.hypot(im) * 4.0 / count as f64
        })
        .collect();
    // Bands from the first bin to the last, logarithmically.
    let edge = |band: usize| (bins as f64).powf(band as f64 / bands as f64);
    (0..bands)
        .map(|band| {
            let (from, to) = (edge(band) as usize, (edge(band + 1) as usize).max(edge(band) as usize + 1));
            let part = &magnitudes[from.min(bins - 1)..to.min(bins)];
            let peak = part.iter().copied().fold(0.0, f64::max);
            peak.min(1.0)
        })
        .collect()
}

/// `value` with `decimals` decimals, its digits grouped by thousands as the language writes
/// them.
pub fn format_number(value: f64, decimals: usize, language: &str) -> String {
    if !value.is_finite() {
        return if value.is_nan() { String::from("NaN") } else if value > 0.0 { String::from("inf") } else { String::from("-inf") };
    }
    let (group, point) = match language {
        "fr" | "ru" | "pl" | "cs" | "sv" | "fi" | "no" | "nb" | "uk" => (" ", ","),
        "de" | "es" | "it" | "pt" | "nl" | "da" | "tr" | "id" | "el" | "ro" => (".", ","),
        _ => (",", "."),
    };
    let written = format!("{:.*}", decimals, value.abs());
    let (whole, fraction) = written.split_once('.').map_or((written.as_str(), None), |(w, f)| (w, Some(f)));
    let mut grouped = String::new();
    for (i, digit) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push_str(group);
        }
        grouped.push(digit);
    }
    // No minus sign before a zero.
    let negative = value < 0.0 && written.bytes().any(|b| b.is_ascii_digit() && b != b'0');
    let mut out = String::from(if negative { "-" } else { "" });
    out.push_str(&grouped);
    if let Some(fraction) = fraction {
        out.push_str(point);
        out.push_str(fraction);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_by_language() {
        assert_eq!(format_number(1234567.891, 2, "en"), "1,234,567.89");
        assert_eq!(format_number(1234567.891, 2, "fr"), "1 234 567,89");
        assert_eq!(format_number(-1234.6, 0, "de"), "-1.235");
        assert_eq!(format_number(999.0, 1, "en"), "999.0");
        assert_eq!(format_number(-0.001, 2, "en"), "0.00");
        assert_eq!(format_number(f64::NAN, 2, "en"), "NaN");
    }

    #[test]
    fn spectra_find_the_frequency() {
        // 8 cycles in 256 samples: the bin 8.
        let samples: Vec<f32> = (0..256).map(|i| (std::f32::consts::TAU * 8.0 * i as f32 / 256.0).sin()).collect();
        let levels = spectrum(&samples, 7);
        let loudest = levels.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        // Bands of 128 bins: 1, 2, 4, 8, 16…: the bin 8 is in the fourth one.
        assert_eq!(loudest, 3, "{levels:?}");
        assert!(levels[loudest] > 0.5);
        assert_eq!(spectrum(&[], 4), vec![0.0; 4]);
    }
}
