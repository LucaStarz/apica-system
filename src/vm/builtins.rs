use std::collections::HashSet;
pub use crate::vm::rights::{DEFAULT_MENU_APP, VmRights, check_rights, required_rights};

use crate::host::random::noise_2d;
use crate::host::particles::ParticleSettings;
use crate::host::{geometry, text};
use crate::host::types::{Gradient, NO_TINT};
use crate::host::{CameraSetup, Host, LogLevel, Rgba, Shape, ShapeKind};
use apica_common::bytecodes::{BuiltinFunctionBytecode, BuiltinMethodBytecode, TypeBytecode};
use apica_common::constants::blend_mode::ApicaBlendMode;
use apica_common::constants::errors;
use apica_common::constants::keys::ApicaKey;
use apica_common::constants::particles::{PARTICLE_CONFIG_FIELDS, PARTICLE_CONFIG_STRUCT_NAME};
use apica_common::constants::move_result::{MOVE_RESULT_FIELDS, MOVE_RESULT_STRUCT_NAME};
use apica_common::constants::shader_params::{SHADER_COLOR_COUNT, SHADER_FLOAT_COUNT};
use apica_common::constants::text_align::ApicaTextAlign;
use apica_common::operations::functions::{
    self, OPAQUE, arg, extract_color, extract_f64, extract_str, extract_u64, float_args, float_value, min_greater_than_max,
    uint_value, unit_arg,
};
use apica_common::operations::read_methods::{call_method, dict_key_order, eval_receiver_method, receiver_list, string_list};
use apica_common::operations::repr;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::constants::app_info::{APP_INFO_FIELDS, APP_INFO_STRUCT_NAME};
use apica_common::values::{ListValue, StructValue, Text, TypeValue, Value};
use apica_common::values::dict_value::DictKey;
use crate::vm::specs::AppSpecs;

use crate::vm::extended;
#[inline]
pub(crate) fn extract_bool(el: &Element, func_name: &str) -> Result<bool, Signal> {
    match &el.value {
        Value::Boolean(Some(b)) => Ok(*b),
        Value::Integer(Some(v)) => Ok(*v != 0),
        Value::UnsignedInteger(Some(v)) => Ok(*v != 0),
        _ => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid boolean argument in `APICA::{func_name}`"),
        )),
    }
}

/// Arguments of a shape builtin: the coordinates `args[..coords]` (any float), then the
/// lengths up to the last argument (sizes, radii, thickness: never negative), then
/// the `0xAARRGGBB` colour.
pub(crate) fn shape_args<const N: usize>(
    args: &[Element],
    coords: usize,
    names: [&str; N],
    func_name: &str,
) -> Result<([f32; N], Rgba), Signal> {
    let values = shape_lengths(args, 0, coords, names, func_name)?;
    let color = extract_color(arg(args, N, func_name)?, func_name)?;
    Ok((values.map(|v| v as f32), color))
}

/// The arguments `args[first..first + N]`: coordinates (the first `coords`, any float)
/// then lengths, never negative.
pub(crate) fn shape_lengths<const N: usize>(
    args: &[Element],
    first: usize,
    coords: usize,
    names: [&str; N],
    func_name: &str,
) -> Result<[f64; N], Signal> {
    let mut values = [0.0; N];
    for (i, value) in values.iter_mut().enumerate() {
        let v = extract_f64(arg(args, first + i, func_name)?, func_name)?;
        if i >= coords && (v.is_nan() || v < 0.0) {
            return Err(Signal::error(
                errors::ARGUMENT_ERROR,
                format!("Invalid {} `{v}` in `APICA::{func_name}`: expected a positive number", names[i]),
            ));
        }
        *value = v;
    }
    Ok(values)
}

/// `APICA::AppInfo` instance of the application `name`: each specification it does not
/// declare (all of them when `specs` is `None`) is null.
fn app_info_value(name: &str, specs: Option<&AppSpecs>) -> Value {
    use apica_common::bytecodes::SpecificationBytecode as S;
    let fields = APP_INFO_FIELDS
        .iter()
        .map(|field| {
            let declared = |spec| specs.filter(|s| s.declares(spec));
            let value = match field.spec {
                None => Value::string(name),
                Some(spec) => match spec {
                    S::Id => Value::String(declared(spec).map(|s| s.id.as_str().into())),
                    S::Title => Value::String(declared(spec).map(|s| s.title.as_str().into())),
                    S::Version => Value::String(declared(spec).map(|s| s.version.as_str().into())),
                    S::Icon => Value::String(declared(spec).and_then(|s| s.icon.as_deref()).map(Into::into)),
                    S::WindowWidth => Value::UnsignedInteger(declared(spec).map(|s| s.window_width)),
                    S::WindowHeight => Value::UnsignedInteger(declared(spec).map(|s| s.window_height)),
                    S::RendererWidth => Value::UnsignedInteger(declared(spec).map(|s| s.renderer_width)),
                    S::RendererHeight => Value::UnsignedInteger(declared(spec).map(|s| s.renderer_height)),
                    S::LoggerActivation => Value::Boolean(declared(spec).map(|s| s.logger_enabled)),
                },
            };
            (Text::from(field.name), value)
        })
        .collect();
    Value::Struct(Box::new(StructValue {
        name: APP_INFO_STRUCT_NAME.into(),
        fields: Some(fields),
    }))
}

/// `APICA::MoveResult` instance.
pub(crate) fn move_result_value(moved: geometry::Moved) -> Value {
    let values = [
        Value::Float(Some(moved.x)),
        Value::Float(Some(moved.y)),
        Value::Boolean(Some(moved.hit_left)),
        Value::Boolean(Some(moved.hit_right)),
        Value::Boolean(Some(moved.hit_top)),
        Value::Boolean(Some(moved.hit_bottom)),
    ];
    let fields = MOVE_RESULT_FIELDS.iter().zip(values).map(|(&(name, _), value)| (Text::from(name), value)).collect();
    Value::Struct(Box::new(StructValue { name: MOVE_RESULT_STRUCT_NAME.into(), fields: Some(fields) }))
}

/// Window / renderer dimension from a script value: `u64` values above `u32::MAX`
/// saturate instead of wrapping to a tiny size.
#[inline]
pub fn clamp_dimension(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

fn datetime_format_error(reason: &str, func_name: &str) -> Signal {
    Signal::error(
        errors::ARGUMENT_ERROR,
        format!("{reason} in `APICA::{func_name}`"),
    )
}

#[inline]
pub(crate) fn extract_i64(el: &Element, func_name: &str) -> Result<i64, Signal> {
    match &el.value {
        Value::Integer(Some(v)) => Ok(*v),
        Value::UnsignedInteger(Some(v)) if i64::try_from(*v).is_ok() => Ok(*v as i64),
        Value::Boolean(Some(b)) => Ok(i64::from(*b)),
        Value::Character(Some(c)) => Ok(i64::from(*c)),
        _ => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid integer argument in `APICA::{func_name}`"),
        )),
    }
}

pub(crate) fn bool_value(v: bool) -> OperationResult {
    Ok(Element::init(Value::Boolean(Some(v))))
}

/// Arguments of a collision builtin: `coords` lists the `(first, count)` runs of
/// coordinates (any float); the other arguments are sizes or radii, never negative.
pub(crate) fn collision_args<const N: usize>(
    args: &[Element],
    coords: &[(usize, usize)],
    names: [&str; N],
    func_name: &str,
) -> Result<[f64; N], Signal> {
    let mut values = [0.0; N];
    for (i, value) in values.iter_mut().enumerate() {
        let v = extract_f64(arg(args, i, func_name)?, func_name)?;
        let is_coord = coords.iter().any(|&(first, count)| (first..first + count).contains(&i));
        if !is_coord && (v.is_nan() || v < 0.0) {
            return Err(Signal::error(
                errors::ARGUMENT_ERROR,
                format!("Invalid {} `{v}` in `APICA::{func_name}`: expected a positive number", names[i]),
            ));
        }
        *value = v;
    }
    Ok(values)
}

/// A volume argument, from 0 (silent) to 1.
pub(crate) fn extract_volume(args: &[Element], index: usize, func_name: &str) -> Result<f64, Signal> {
    unit_arg(args, index, "volume", func_name)
}

fn join_log_args(args: &[Element]) -> String {
    let mut out = String::new();
    for arg in args.iter() {
        out.push_str(&repr(arg));
    }
    out
}

pub fn eval_builtin_function(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    rights: VmRights,
    host: &mut dyn Host,
) -> OperationResult {
    let req = required_rights(bytecode);
    check_rights(rights, req, &format!("{bytecode:?}"))?;

    use BuiltinFunctionBytecode as B;
    // The functions of 0.14.0 and later.
    if bytecode as usize >= B::GetMonitorCount as usize {
        return match functions::call_function(bytecode, args) {
            Some(result) => result,
            None => extended::eval(bytecode, args, host),
        };
    }
    match bytecode {
        B::QuitApplication => {
            host.quit_application();
            Ok(Element::init(Value::Null))
        }
        B::LoadApplication => {
            let app_name = extract_str(arg(args, 0, "LoadApp")?, "LoadApp")?;
            if !host.load_application(app_name) {
                return Err(Signal::error(
                    errors::APP_LOAD_ERROR,
                    format!("Invalid or unsafe application name `{app_name}`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::LoadNewApicaDistribuable => match host.load_new_distribuable() {
            Ok(Some(app_name)) => Ok(Element::init(Value::string(app_name))),
            Ok(None) => Ok(Element::init(Value::String(None))),
            Err(reason) => Err(Signal::error(errors::DISTRIBUABLE_INSTALL_ERROR, reason)),
        },
        B::GetInstalledApps => {
            let items = host
                .get_installed_apps()
                .into_iter()
                .map(|(name, specs)| app_info_value(&name, specs.as_ref()))
                .collect();
            Ok(Element::init(Value::List(Box::new(ListValue {
                items: Some(items),
                r#type: TypeValue::structure(APP_INFO_STRUCT_NAME.to_string(), false),
            }))))
        }
        B::LoadAppIcon => {
            let app_name = extract_str(arg(args, 0, "LoadAppIcon")?, "LoadAppIcon")?;
            Ok(Element::init(Value::UnsignedInteger(host.load_app_icon(app_name))))
        }
        B::GetAppVersion => {
            let app_name = extract_str(arg(args, 0, "GetAppVersion")?, "GetAppVersion")?;
            Ok(Element::init(match host.get_app_version(app_name) {
                Some(version) => Value::string(version),
                None => Value::String(None),
            }))
        }

        B::LogInfo => {
            host.log(LogLevel::Info, &join_log_args(args), false);
            Ok(Element::init(Value::Null))
        }
        B::LogInfoNewLine => {
            host.log(LogLevel::Info, &join_log_args(args), true);
            Ok(Element::init(Value::Null))
        }
        B::LogSuccess => {
            host.log(LogLevel::Success, &join_log_args(args), false);
            Ok(Element::init(Value::Null))
        }
        B::LogSuccessNewLine => {
            host.log(LogLevel::Success, &join_log_args(args), true);
            Ok(Element::init(Value::Null))
        }
        B::LogWarning => {
            host.log(LogLevel::Warning, &join_log_args(args), false);
            Ok(Element::init(Value::Null))
        }
        B::LogWarningNewLine => {
            host.log(LogLevel::Warning, &join_log_args(args), true);
            Ok(Element::init(Value::Null))
        }
        B::LogError => {
            host.log(LogLevel::Error, &join_log_args(args), false);
            Ok(Element::init(Value::Null))
        }
        B::LogErrorNewLine => {
            host.log(LogLevel::Error, &join_log_args(args), true);
            Ok(Element::init(Value::Null))
        }

        B::SetWindowTitle => {
            let title = extract_str(arg(args, 0, "SetWindowTitle")?, "SetWindowTitle")?;
            host.set_window_title(title);
            Ok(Element::init(Value::Null))
        }
        B::SetWindowResizable => {
            let res = extract_bool(arg(args, 0, "SetWindowResizable")?, "SetWindowResizable")?;
            host.set_window_resizable(res);
            Ok(Element::init(Value::Null))
        }
        B::SetWindowClearColor => {
            // The window is opaque: the alpha of the colour is ignored.
            let (r, g, b, _) = extract_color(arg(args, 0, "SetWindowClearColor")?, "SetWindowClearColor")?;
            host.set_window_clear_color(r, g, b);
            Ok(Element::init(Value::Null))
        }
        B::SetWindowSize => {
            let w = extract_u64(arg(args, 0, "SetWindowSize")?, "SetWindowSize")?;
            let h = extract_u64(arg(args, 1, "SetWindowSize")?, "SetWindowSize")?;
            let (w, h) = (clamp_dimension(w), clamp_dimension(h));
            host.set_window_size(w, h);
            Ok(Element::init(Value::Null))
        }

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

        B::LoadSpritesheet2D => {
            let path = extract_str(arg(args, 0, "LoadSpritesheet2D")?, "LoadSpritesheet2D")?;
            let cols = extract_u64(arg(args, 1, "LoadSpritesheet2D")?, "LoadSpritesheet2D")?;
            let rows = extract_u64(arg(args, 2, "LoadSpritesheet2D")?, "LoadSpritesheet2D")?;
            let id = host.load_spritesheet_2d(path, cols, rows).ok_or_else(|| {
                Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!(
                        "Invalid spritesheet `{path}` ({cols}x{rows}) in `APICA::LoadSpritesheet2D`"
                    ),
                )
            })?;
            Ok(Element::init(Value::UnsignedInteger(Some(id))))
        }
        B::UnloadSpritesheet2D => {
            let id = extract_u64(arg(args, 0, "UnloadSpritesheet2D")?, "UnloadSpritesheet2D")?;
            host.unload_spritesheet_2d(id);
            Ok(Element::init(Value::Null))
        }
        B::DrawSprite2DAt => {
            let id = extract_u64(arg(args, 0, "DrawSprite2DAt")?, "DrawSprite2DAt")?;
            let frame = extract_u64(arg(args, 1, "DrawSprite2DAt")?, "DrawSprite2DAt")?;
            let x = extract_f64(arg(args, 2, "DrawSprite2DAt")?, "DrawSprite2DAt")?;
            let y = extract_f64(arg(args, 3, "DrawSprite2DAt")?, "DrawSprite2DAt")?;
            host.draw_sprite_2d_at(id, frame, x, y);
            Ok(Element::init(Value::Null))
        }
        B::DrawSprite2DScaledAt => {
            let id = extract_u64(arg(args, 0, "DrawSprite2DScaledAt")?, "DrawSprite2DScaledAt")?;
            let frame = extract_u64(arg(args, 1, "DrawSprite2DScaledAt")?, "DrawSprite2DScaledAt")?;
            let [x, y, width, height] =
                shape_lengths(args, 2, 2, ["x", "y", "width", "height"], "DrawSprite2DScaledAt")?;
            host.draw_sprite_2d_scaled_at(id, frame, x, y, width, height);
            Ok(Element::init(Value::Null))
        }
        B::GetSpritesheet2DColumns => {
            let id = extract_u64(arg(args, 0, "GetSpritesheet2DColumns")?, "GetSpritesheet2DColumns")?;
            Ok(Element::init(Value::UnsignedInteger(Some(
                host.get_spritesheet_2d_columns(id),
            ))))
        }
        B::GetSpritesheet2DRows => {
            let id = extract_u64(arg(args, 0, "GetSpritesheet2DRows")?, "GetSpritesheet2DRows")?;
            Ok(Element::init(Value::UnsignedInteger(Some(
                host.get_spritesheet_2d_rows(id),
            ))))
        }
        B::GetSpritesheet2DFrames => {
            let id = extract_u64(arg(args, 0, "GetSpritesheet2DFrames")?, "GetSpritesheet2DFrames")?;
            Ok(Element::init(Value::UnsignedInteger(Some(
                host.get_spritesheet_2d_frames(id),
            ))))
        }

        B::SetSystemLanguage => {
            let lang = extract_str(arg(args, 0, "SetSystemLanguage")?, "SetSystemLanguage")?;
            if !host.set_system_language(lang) {
                return Err(Signal::error(
                    errors::INVALID_LANGUAGE_ERROR,
                    format!("Invalid language code `{lang}`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::GetSystemLanguage => Ok(Element::init(Value::string(host.get_system_language()))),
        B::SetSystemBirthday => {
            let birthday = extract_str(arg(args, 0, "SetSystemBirthday")?, "SetSystemBirthday")?;
            if !host.set_system_birthday(birthday) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid birthday `{birthday}` in `APICA::SetSystemBirthday`: expected \"MM-DD\""),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::GetSystemBirthday => Ok(Element::init(match host.get_system_birthday() {
            Some(birthday) => Value::string(birthday),
            None => Value::String(None),
        })),
        B::SetSystemHourFormat => {
            let format = extract_u64(arg(args, 0, "SetSystemHourFormat")?, "SetSystemHourFormat")?;
            if !host.set_system_hour_format(format) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid hour format `{format}` in `APICA::SetSystemHourFormat`: expected a member of `APICA::HourFormat`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::GetSystemHourFormat => Ok(Element::init(Value::UnsignedInteger(Some(
            host.get_system_hour_format(),
        )))),
        B::SetSystemFavoriteColor => {
            // An `0xAARRGGBB` colour: the setting keeps its red, green and blue.
            let (r, g, b, _) = extract_color(arg(args, 0, "SetSystemFavoriteColor")?, "SetSystemFavoriteColor")?;
            host.set_system_favorite_color(u64::from(r) << 16 | u64::from(g) << 8 | u64::from(b));
            Ok(Element::init(Value::Null))
        }
        B::GetSystemFavoriteColor => uint_value(OPAQUE | host.get_system_favorite_color()),

        B::GetDeltaTime => Ok(Element::init(Value::Float(Some(host.get_delta_time())))),
        B::GetFormattedDateTime => {
            let ts = extract_u64(arg(args, 0, "GetFormattedDateTime")?, "GetFormattedDateTime")?;
            let fmt = extract_str(arg(args, 1, "GetFormattedDateTime")?, "GetFormattedDateTime")?;
            let text = host
                .get_formatted_datetime(ts, fmt)
                .map_err(|e| datetime_format_error(&e, "GetFormattedDateTime"))?;
            Ok(Element::init(Value::string(text)))
        }
        B::GetActualFormattedDateTime => {
            let fmt = extract_str(arg(args, 0, "GetActualFormattedDateTime")?, "GetActualFormattedDateTime")?;
            let text = host
                .get_actual_formatted_datetime(fmt)
                .map_err(|e| datetime_format_error(&e, "GetActualFormattedDateTime"))?;
            Ok(Element::init(Value::string(text)))
        }
        B::GetActualMilliTimestamp => Ok(Element::init(Value::UnsignedInteger(Some(
            host.get_actual_milli_timestamp(),
        )))),

        B::LoadFont => {
            let path = extract_str(arg(args, 0, "LoadFont")?, "LoadFont")?;
            let id = host
                .load_font(path)
                .map_err(|reason| Signal::error(errors::ARGUMENT_ERROR, format!("{reason} in `APICA::LoadFont`")))?;
            Ok(Element::init(Value::UnsignedInteger(Some(id))))
        }
        B::UnloadFont => {
            let id = extract_u64(arg(args, 0, "UnloadFont")?, "UnloadFont")?;
            host.unload_font(id);
            Ok(Element::init(Value::Null))
        }
        B::DisplayTextAt => {
            let font = extract_u64(arg(args, 0, "DisplayTextAt")?, "DisplayTextAt")?;
            let text = extract_str(arg(args, 1, "DisplayTextAt")?, "DisplayTextAt")?;
            let x = extract_f64(arg(args, 2, "DisplayTextAt")?, "DisplayTextAt")?;
            let y = extract_f64(arg(args, 3, "DisplayTextAt")?, "DisplayTextAt")?;
            let size = extract_f64(arg(args, 4, "DisplayTextAt")?, "DisplayTextAt")?;
            host.display_text_at(font, text, (x, y), size, NO_TINT);
            Ok(Element::init(Value::Null))
        }
        B::DisplayTextColoredAt => {
            let name = "DisplayTextColoredAt";
            let font = extract_u64(arg(args, 0, name)?, name)?;
            let text = extract_str(arg(args, 1, name)?, name)?;
            let x = extract_f64(arg(args, 2, name)?, name)?;
            let y = extract_f64(arg(args, 3, name)?, name)?;
            let size = extract_f64(arg(args, 4, name)?, name)?;
            let color = extract_color(arg(args, 5, name)?, name)?;
            host.display_text_at(font, text, (x, y), size, color);
            Ok(Element::init(Value::Null))
        }

        B::DrawRectangleAt => {
            let ([x, y, w, h], color) =
                shape_args(args, 2, ["x", "y", "width", "height"], "DrawRectangleAt")?;
            host.draw_shape(Shape::boxed(ShapeKind::Rectangle, x, y, w, h, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawRectangleOutlineAt => {
            let ([x, y, w, h, t], color) =
                shape_args(args, 2, ["x", "y", "width", "height", "thickness"], "DrawRectangleOutlineAt")?;
            host.draw_shape(Shape::boxed(ShapeKind::Rectangle, x, y, w, h, color).outlined(t));
            Ok(Element::init(Value::Null))
        }
        B::DrawCircleAt => {
            let ([x, y, r], color) = shape_args(args, 2, ["x", "y", "radius"], "DrawCircleAt")?;
            host.draw_shape(Shape::ellipse(x, y, r, r, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawCircleOutlineAt => {
            let ([x, y, r, t], color) =
                shape_args(args, 2, ["x", "y", "radius", "thickness"], "DrawCircleOutlineAt")?;
            host.draw_shape(Shape::ellipse(x, y, r, r, color).outlined(t));
            Ok(Element::init(Value::Null))
        }
        B::DrawEllipseAt => {
            let ([x, y, rx, ry], color) =
                shape_args(args, 2, ["x", "y", "radius_x", "radius_y"], "DrawEllipseAt")?;
            host.draw_shape(Shape::ellipse(x, y, rx, ry, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawEllipseOutlineAt => {
            let ([x, y, rx, ry, t], color) = shape_args(
                args,
                2,
                ["x", "y", "radius_x", "radius_y", "thickness"],
                "DrawEllipseOutlineAt",
            )?;
            host.draw_shape(Shape::ellipse(x, y, rx, ry, color).outlined(t));
            Ok(Element::init(Value::Null))
        }
        B::DrawLineAt => {
            let ([x1, y1, x2, y2, t], color) =
                shape_args(args, 4, ["x1", "y1", "x2", "y2", "thickness"], "DrawLineAt")?;
            host.draw_shape(Shape::line(x1, y1, x2, y2, t, color));
            Ok(Element::init(Value::Null))
        }

        B::LoadShader => {
            let vp = match &arg(args, 0, "LoadShader")?.value {
                Value::Null | Value::String(None) => None,
                Value::String(Some(s)) => Some(s.as_ref()),
                _ => {
                    return Err(Signal::error(
                        errors::ARGUMENT_ERROR,
                        "Invalid vertex_path in LoadShader",
                    ));
                }
            };
            let fp = match &arg(args, 1, "LoadShader")?.value {
                Value::Null | Value::String(None) => None,
                Value::String(Some(s)) => Some(s.as_ref()),
                _ => {
                    return Err(Signal::error(
                        errors::ARGUMENT_ERROR,
                        "Invalid fragment_path in LoadShader",
                    ));
                }
            };
            let id = host.load_shader(vp, fp).map_err(|reason| {
                Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("{reason} in `APICA::LoadShader`"),
                )
            })?;
            Ok(Element::init(Value::UnsignedInteger(Some(id))))
        }
        B::UnloadShader => {
            let id = extract_u64(arg(args, 0, "UnloadShader")?, "UnloadShader")?;
            host.unload_shader(id);
            Ok(Element::init(Value::Null))
        }
        B::UseShader => {
            let id = extract_u64(arg(args, 0, "UseShader")?, "UseShader")?;
            if !host.use_shader(id) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown shader `{id}` in `APICA::UseShader`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }

        B::RandomInt => {
            let min = extract_i64(arg(args, 0, "RandomInt")?, "RandomInt")?;
            let max = extract_i64(arg(args, 1, "RandomInt")?, "RandomInt")?;
            if min > max {
                return Err(min_greater_than_max(min, max, "RandomInt"));
            }
            Ok(Element::init(Value::Integer(Some(host.rng().range_i64(min, max)))))
        }
        B::RandomUint => {
            let min = extract_u64(arg(args, 0, "RandomUint")?, "RandomUint")?;
            let max = extract_u64(arg(args, 1, "RandomUint")?, "RandomUint")?;
            if min > max {
                return Err(min_greater_than_max(min, max, "RandomUint"));
            }
            Ok(Element::init(Value::UnsignedInteger(Some(host.rng().range_u64(min, max)))))
        }
        B::RandomFloat => float_value(host.rng().unit_f64()),
        B::RandomFloatRange => {
            let [min, max] = float_args(args, "RandomFloatRange")?;
            if !min.is_finite() || !max.is_finite() {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid range `{min}`..`{max}` in `APICA::RandomFloatRange`: expected finite numbers"),
                ));
            }
            if min > max {
                return Err(min_greater_than_max(min, max, "RandomFloatRange"));
            }
            let value = min + (max - min) * host.rng().unit_f64();
            // Rounding can reach `max`, excluded.
            float_value(if value < max { value } else { min })
        }
        B::RandomBool => Ok(Element::init(Value::Boolean(Some(host.rng().next_u64() >> 63 == 1)))),
        B::Chance => {
            let [probability] = float_args(args, "Chance")?;
            if probability.is_nan() {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    "Invalid probability `NaN` in `APICA::Chance`",
                ));
            }
            // Below 0: never, from 1: always.
            Ok(Element::init(Value::Boolean(Some(host.rng().unit_f64() < probability))))
        }
        B::SetRandomSeed => {
            let seed = extract_u64(arg(args, 0, "SetRandomSeed")?, "SetRandomSeed")?;
            *host.rng() = crate::host::random::Rng::from_seed(seed);
            Ok(Element::init(Value::Null))
        }

        // The computations, shared with the compiler.
        B::Abs
        | B::Sign
        | B::Min
        | B::Max
        | B::Clamp
        | B::Sqrt
        | B::Pow
        | B::Floor
        | B::Ceil
        | B::Round
        | B::Lerp
        | B::Sin
        | B::Cos
        | B::Tan
        | B::Atan2
        | B::ToRadians
        | B::ToDegrees
        | B::Distance
        | B::Angle
        | B::ParseInt
        | B::ParseUint
        | B::ParseFloat
        | B::RGBColor
        | B::RGBAColor
        | B::HSVColor
        | B::LerpColor
        | B::ColorWithAlpha
        | B::EaseIn
        | B::EaseOut
        | B::EaseInOut
        | B::Wrap
        | B::MoveTowards
        | B::Asin
        | B::Acos
        | B::Log
        | B::Exp
        | B::HexColor
        | B::GetColorRed
        | B::GetColorGreen
        | B::GetColorBlue
        | B::GetColorAlpha
        | B::LightenColor
        | B::DarkenColor
        | B::InvertColor
        | B::SmoothStep
        | B::Fract
        | B::Hypot
        | B::Remap
        | B::FormatFloat => functions::call_function(bytecode, args)
            .unwrap_or_else(|| Err(Signal::error(errors::ARGUMENT_ERROR, format!("`APICA::{bytecode:?}` is not a computation")))),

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

        B::GetWindowWidth => uint_value(host.get_window_size().0.into()),
        B::GetWindowHeight => uint_value(host.get_window_size().1.into()),
        B::GetRendererWidth => uint_value(host.get_renderer_size().0.into()),
        B::GetRendererHeight => uint_value(host.get_renderer_size().1.into()),
        B::GetFPS => uint_value(host.get_fps()),
        B::GetElapsedTime => float_value(host.get_elapsed_time()),
        B::MeasureTextWidth | B::MeasureTextHeight => {
            let name = if bytecode == B::MeasureTextWidth { "MeasureTextWidth" } else { "MeasureTextHeight" };
            let font = extract_u64(arg(args, 0, name)?, name)?;
            let text = extract_str(arg(args, 1, name)?, name)?;
            let [size] = shape_lengths(args, 2, 0, ["size"], name)?;
            let (width, height) = text::measure_text(host.get_vector_font(font), text, size);
            float_value(if bytecode == B::MeasureTextWidth { width } else { height })
        }

        B::DrawSprite2DExAt => {
            let name = "DrawSprite2DExAt";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let frame = extract_u64(arg(args, 1, name)?, name)?;
            let [x, y, width, height] = shape_lengths(args, 2, 2, ["x", "y", "width", "height"], name)?;
            let rotation = extract_f64(arg(args, 6, name)?, name)?;
            let flip_x = extract_bool(arg(args, 7, name)?, name)?;
            let flip_y = extract_bool(arg(args, 8, name)?, name)?;
            let tint = extract_color(arg(args, 9, name)?, name)?;
            host.draw_sprite_2d_ex_at(id, frame, (x, y), (width, height), rotation, (flip_x, flip_y), tint);
            Ok(Element::init(Value::Null))
        }
        B::DrawTriangleAt => {
            let ([x1, y1, x2, y2, x3, y3], color) =
                shape_args(args, 6, ["x1", "y1", "x2", "y2", "x3", "y3"], "DrawTriangleAt")?;
            host.draw_shape(Shape::triangle([[x1, y1], [x2, y2], [x3, y3]], color));
            Ok(Element::init(Value::Null))
        }
        B::DrawTriangleOutlineAt => {
            let ([x1, y1, x2, y2, x3, y3, t], color) = shape_args(
                args,
                6,
                ["x1", "y1", "x2", "y2", "x3", "y3", "thickness"],
                "DrawTriangleOutlineAt",
            )?;
            host.draw_shape(Shape::triangle([[x1, y1], [x2, y2], [x3, y3]], color).outlined(t));
            Ok(Element::init(Value::Null))
        }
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

        B::Noise2D => {
            let [x, y] = float_args(args, "Noise2D")?;
            let seed = extract_u64(arg(args, 2, "Noise2D")?, "Noise2D")?;
            if !(x.is_finite() && y.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid point ({x}, {y}) in `APICA::Noise2D`: expected finite numbers"),
                ));
            }
            float_value(noise_2d(x, y, seed))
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
        B::DrawRoundedRectangleAt => {
            let ([x, y, w, h, r], color) =
                shape_args(args, 2, ["x", "y", "width", "height", "radius"], "DrawRoundedRectangleAt")?;
            host.draw_shape(Shape::rounded(x, y, w, h, r, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawRoundedRectangleOutlineAt => {
            let ([x, y, w, h, r, t], color) = shape_args(
                args,
                2,
                ["x", "y", "width", "height", "radius", "thickness"],
                "DrawRoundedRectangleOutlineAt",
            )?;
            host.draw_shape(Shape::rounded(x, y, w, h, r, color).outlined(t));
            Ok(Element::init(Value::Null))
        }

        B::LoadSound => {
            let path = extract_str(arg(args, 0, "LoadSound")?, "LoadSound")?;
            let id = host
                .load_sound(path)
                .map_err(|reason| Signal::error(errors::ARGUMENT_ERROR, format!("{reason} in `APICA::LoadSound`")))?;
            uint_value(id)
        }
        B::UnloadSound => {
            let id = extract_u64(arg(args, 0, "UnloadSound")?, "UnloadSound")?;
            host.unload_sound(id);
            Ok(Element::init(Value::Null))
        }
        B::PlaySound | B::PlayMusic => {
            let name = if bytecode == B::PlaySound { "PlaySound" } else { "PlayMusic" };
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let played = if bytecode == B::PlaySound {
                let volume = extract_volume(args, 1, name)?;
                host.play_sound(id, volume)
            } else {
                let looping = extract_bool(arg(args, 1, name)?, name)?;
                let volume = extract_volume(args, 2, name)?;
                host.play_music(id, looping, volume)
            };
            if !played {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown sound `{id}` in `APICA::{name}`: load it with `APICA::LoadSound`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::StopMusic => {
            host.stop_music();
            Ok(Element::init(Value::Null))
        }
        B::PauseMusic => {
            host.pause_music();
            Ok(Element::init(Value::Null))
        }
        B::ResumeMusic => {
            host.resume_music();
            Ok(Element::init(Value::Null))
        }
        B::SetMusicVolume => {
            let volume = extract_volume(args, 0, "SetMusicVolume")?;
            host.set_music_volume(volume);
            Ok(Element::init(Value::Null))
        }
        B::SetMasterVolume => {
            let volume = extract_volume(args, 0, "SetMasterVolume")?;
            host.set_master_volume(volume);
            Ok(Element::init(Value::Null))
        }
        B::GetMasterVolume => float_value(host.get_master_volume()),

        B::CheckRectsCollision => {
            let [x1, y1, w1, h1, x2, y2, w2, h2] = collision_args(
                args,
                &[(0, 2), (4, 2)],
                ["x1", "y1", "width1", "height1", "x2", "y2", "width2", "height2"],
                "CheckRectsCollision",
            )?;
            bool_value(x1 < x2 + w2 && x2 < x1 + w1 && y1 < y2 + h2 && y2 < y1 + h1)
        }
        B::CheckCirclesCollision => {
            let [x1, y1, r1, x2, y2, r2] = collision_args(
                args,
                &[(0, 2), (3, 2)],
                ["x1", "y1", "radius1", "x2", "y2", "radius2"],
                "CheckCirclesCollision",
            )?;
            bool_value((x2 - x1).hypot(y2 - y1) < r1 + r2)
        }
        B::CheckCircleRectCollision => {
            let [cx, cy, r, x, y, w, h] = collision_args(
                args,
                &[(0, 2), (3, 2)],
                ["cx", "cy", "radius", "x", "y", "width", "height"],
                "CheckCircleRectCollision",
            )?;
            // Distance from the centre to the closest point of the rectangle.
            let (nx, ny) = (cx.clamp(x, x + w), cy.clamp(y, y + h));
            bool_value((cx - nx).hypot(cy - ny) < r)
        }
        B::IsPointInRect => {
            let [px, py, x, y, w, h] =
                collision_args(args, &[(0, 4)], ["px", "py", "x", "y", "width", "height"], "IsPointInRect")?;
            bool_value(x <= px && px < x + w && y <= py && py < y + h)
        }
        B::IsPointInCircle => {
            let [px, py, cx, cy, r] =
                collision_args(args, &[(0, 4)], ["px", "py", "cx", "cy", "radius"], "IsPointInCircle")?;
            bool_value((px - cx).hypot(py - cy) <= r)
        }

        B::OpenFile => {
            let path = extract_str(arg(args, 0, "OpenFile")?, "OpenFile")?;
            let mode = extract_u64(arg(args, 1, "OpenFile")?, "OpenFile")?;
            uint_value(host.open_file(path, mode).map_err(|reason| file_error(reason, "OpenFile"))?)
        }
        B::CloseFile => {
            let id = extract_u64(arg(args, 0, "CloseFile")?, "CloseFile")?;
            if !host.close_file(id) {
                return Err(file_error(format!("Unknown file `{id}`: open it with `APICA::OpenFile`"), "CloseFile"));
            }
            Ok(Element::init(Value::Null))
        }
        B::ReadFile => {
            let id = extract_u64(arg(args, 0, "ReadFile")?, "ReadFile")?;
            let text = host.read_file(id).map_err(|reason| file_error(reason, "ReadFile"))?;
            Ok(Element::init(Value::string(text)))
        }
        B::ReadLine => {
            let id = extract_u64(arg(args, 0, "ReadLine")?, "ReadLine")?;
            let line = host.read_line(id).map_err(|reason| file_error(reason, "ReadLine"))?;
            Ok(Element::init(Value::String(line.map(Into::into))))
        }
        B::WriteFile | B::WriteLine => {
            let name = if bytecode == B::WriteFile { "WriteFile" } else { "WriteLine" };
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let text = extract_str(arg(args, 1, name)?, name)?;
            let result = if bytecode == B::WriteLine {
                host.write_file(id, &format!("{text}\n"))
            } else {
                host.write_file(id, text)
            };
            result.map_err(|reason| file_error(reason, name))?;
            Ok(Element::init(Value::Null))
        }
        B::FileExists => {
            let path = extract_str(arg(args, 0, "FileExists")?, "FileExists")?;
            bool_value(host.file_exists(path).map_err(|reason| file_error(reason, "FileExists"))?)
        }
        B::DeleteFile => {
            let path = extract_str(arg(args, 0, "DeleteFile")?, "DeleteFile")?;
            host.delete_file(path).map_err(|reason| file_error(reason, "DeleteFile"))?;
            Ok(Element::init(Value::Null))
        }
        B::ListFiles => {
            let directory = extract_str(arg(args, 0, "ListFiles")?, "ListFiles")?;
            let names = host.list_files(directory).map_err(|reason| file_error(reason, "ListFiles"))?;
            Ok(Element::init(string_list(names.into_iter().map(Value::string).collect())))
        }
        B::CreateDirectory => {
            let path = extract_str(arg(args, 0, "CreateDirectory")?, "CreateDirectory")?;
            host.create_directory(path).map_err(|reason| file_error(reason, "CreateDirectory"))?;
            Ok(Element::init(Value::Null))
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
        B::SetFullscreen => {
            host.set_fullscreen(extract_bool(arg(args, 0, "SetFullscreen")?, "SetFullscreen")?);
            Ok(Element::init(Value::Null))
        }
        B::IsFullscreen => bool_value(host.is_fullscreen()),
        B::SetCursorVisible => {
            host.set_cursor_visible(extract_bool(arg(args, 0, "SetCursorVisible")?, "SetCursorVisible")?);
            Ok(Element::init(Value::Null))
        }
        B::GetClipboardText => Ok(Element::init(Value::String(host.get_clipboard_text().map(Into::into)))),
        B::SetClipboardText => {
            let text = extract_str(arg(args, 0, "SetClipboardText")?, "SetClipboardText")?;
            // The desktop may refuse: the application goes on without the clipboard.
            if let Err(reason) = host.set_clipboard_text(text) {
                host.log(LogLevel::Warning, &format!("{reason} in `APICA::SetClipboardText`"), true);
            }
            Ok(Element::init(Value::Null))
        }

        B::StopSound | B::SetSoundPitch => {
            let name = if bytecode == B::StopSound { "StopSound" } else { "SetSoundPitch" };
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let known = if bytecode == B::StopSound {
                host.stop_sound(id)
            } else {
                let pitch = extract_f64(arg(args, 1, name)?, name)?;
                if !(pitch > 0.0 && pitch <= MAX_PITCH) {
                    return Err(Signal::error(
                        errors::ARGUMENT_ERROR,
                        format!("Invalid pitch `{pitch}` in `APICA::SetSoundPitch`: expected above 0, at most {MAX_PITCH}"),
                    ));
                }
                host.set_sound_pitch(id, pitch)
            };
            if !known {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown sound `{id}` in `APICA::{name}`: load it with `APICA::LoadSound`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::IsSoundPlaying => {
            let id = extract_u64(arg(args, 0, "IsSoundPlaying")?, "IsSoundPlaying")?;
            bool_value(host.audio_status().playing_sounds.contains(&id))
        }
        B::IsMusicPlaying => bool_value(host.audio_status().music_playing),
        B::GetMusicPosition => float_value(host.audio_status().music_position),
        B::SeekMusic => {
            let [seconds] = shape_lengths(args, 0, 0, ["seconds"], "SeekMusic")?;
            if !seconds.is_finite() {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid seconds `{seconds}` in `APICA::SeekMusic`: expected a finite number"),
                ));
            }
            host.seek_music(seconds);
            Ok(Element::init(Value::Null))
        }

        B::DrawPixelAt => {
            let ([x, y], color) = shape_args(args, 2, ["x", "y"], "DrawPixelAt")?;
            host.draw_shape(Shape::boxed(ShapeKind::Rectangle, x, y, 1.0, 1.0, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawPolygonAt => {
            let points = polygon_points(arg(args, 0, "DrawPolygonAt")?, "DrawPolygonAt")?;
            let color = extract_color(arg(args, 1, "DrawPolygonAt")?, "DrawPolygonAt")?;
            let parts = crate::host::polygon::triangulate(&points).map_err(|reason| {
                Signal::error(errors::ARGUMENT_ERROR, format!("Invalid polygon in `APICA::DrawPolygonAt`: {reason}"))
            })?;
            for (corners, inner_edges) in parts {
                host.draw_shape(Shape::polygon_part(corners, inner_edges, color));
            }
            Ok(Element::init(Value::Null))
        }
        B::DrawPolygonOutlineAt => {
            let name = "DrawPolygonOutlineAt";
            let points = polygon_points(arg(args, 0, name)?, name)?;
            let [thickness] = shape_lengths(args, 1, 0, ["thickness"], name)?;
            let color = extract_color(arg(args, 2, name)?, name)?;
            if points.len() > crate::host::polygon::MAX_POLYGON_POINTS {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid polygon in `APICA::{name}`: too many corners ({}, at most {})", points.len(), crate::host::polygon::MAX_POLYGON_POINTS),
                ));
            }
            let t = thickness as f32;
            for (i, &[x1, y1]) in points.iter().enumerate() {
                let [x2, y2] = points[(i + 1) % points.len()];
                host.draw_shape(Shape::line(x1, y1, x2, y2, t, color));
                // Round corners join the sides.
                host.draw_shape(Shape::ellipse(x1, y1, t / 2.0, t / 2.0, color));
            }
            Ok(Element::init(Value::Null))
        }
        B::DrawArcAt | B::DrawSectorAt => {
            let name = if bytecode == B::DrawArcAt { "DrawArcAt" } else { "DrawSectorAt" };
            let [x, y, radius] = shape_lengths(args, 0, 2, ["x", "y", "radius"], name)?;
            let start = angle_arg(args, 3, "start_angle", name)?;
            let end = angle_arg(args, 4, "end_angle", name)?;
            let (thickness, color_index) = if bytecode == B::DrawArcAt {
                (shape_lengths(args, 5, 0, ["thickness"], name)?[0], 6)
            } else {
                (0.0, 5)
            };
            let color = extract_color(arg(args, color_index, name)?, name)?;
            let (start, end) = (start as f32, end as f32);
            let shape = if bytecode == B::DrawArcAt {
                Shape::arc(x as f32, y as f32, radius as f32, start, end, thickness as f32, color)
            } else {
                Shape::arc(x as f32, y as f32, radius as f32 / 2.0, start, end, radius as f32, color)
            };
            host.draw_shape(shape);
            Ok(Element::init(Value::Null))
        }
        B::CreateCanvas => {
            let width = extract_u64(arg(args, 0, "CreateCanvas")?, "CreateCanvas")?;
            let height = extract_u64(arg(args, 1, "CreateCanvas")?, "CreateCanvas")?;
            let id = host
                .create_canvas(clamp_dimension(width), clamp_dimension(height))
                .map_err(|reason| canvas_error(reason, "CreateCanvas"))?;
            uint_value(id)
        }
        B::UnloadCanvas => {
            host.unload_canvas(extract_u64(arg(args, 0, "UnloadCanvas")?, "UnloadCanvas")?);
            Ok(Element::init(Value::Null))
        }
        B::BeginCanvas => {
            let id = extract_u64(arg(args, 0, "BeginCanvas")?, "BeginCanvas")?;
            host.begin_canvas(id).map_err(|reason| canvas_error(reason, "BeginCanvas"))?;
            Ok(Element::init(Value::Null))
        }
        B::EndCanvas => {
            host.end_canvas();
            Ok(Element::init(Value::Null))
        }
        B::ClearCanvas => {
            let id = extract_u64(arg(args, 0, "ClearCanvas")?, "ClearCanvas")?;
            let color = extract_color(arg(args, 1, "ClearCanvas")?, "ClearCanvas")?;
            host.clear_canvas(id, color).map_err(|reason| canvas_error(reason, "ClearCanvas"))?;
            Ok(Element::init(Value::Null))
        }
        B::DrawCanvasAt => {
            let id = extract_u64(arg(args, 0, "DrawCanvasAt")?, "DrawCanvasAt")?;
            let x = extract_f64(arg(args, 1, "DrawCanvasAt")?, "DrawCanvasAt")?;
            let y = extract_f64(arg(args, 2, "DrawCanvasAt")?, "DrawCanvasAt")?;
            host.draw_canvas(id, (x, y), None, 0.0, (false, false), NO_TINT)
                .map_err(|reason| canvas_error(reason, "DrawCanvasAt"))?;
            Ok(Element::init(Value::Null))
        }
        B::DrawCanvasExAt => {
            let name = "DrawCanvasExAt";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let [x, y, width, height] = shape_lengths(args, 1, 2, ["x", "y", "width", "height"], name)?;
            let rotation = extract_f64(arg(args, 5, name)?, name)?;
            let flip_x = extract_bool(arg(args, 6, name)?, name)?;
            let flip_y = extract_bool(arg(args, 7, name)?, name)?;
            let tint = extract_color(arg(args, 8, name)?, name)?;
            host.draw_canvas(id, (x, y), Some((width, height)), rotation, (flip_x, flip_y), tint)
                .map_err(|reason| canvas_error(reason, name))?;
            Ok(Element::init(Value::Null))
        }

        B::GetActualTimestamp => uint_value(host.get_actual_milli_timestamp() / 1000),

        B::DisplayTextAlignedAt => {
            let name = "DisplayTextAlignedAt";
            let font = extract_u64(arg(args, 0, name)?, name)?;
            let text = extract_str(arg(args, 1, name)?, name)?;
            let x = extract_f64(arg(args, 2, name)?, name)?;
            let y = extract_f64(arg(args, 3, name)?, name)?;
            let size = extract_f64(arg(args, 4, name)?, name)?;
            let raw_align = extract_u64(arg(args, 5, name)?, name)?;
            let align = ApicaTextAlign::from_u64(raw_align)
                .ok_or_else(|| not_a_member("alignment", raw_align, "TextAlign", name))?;
            let color = extract_color(arg(args, 6, name)?, name)?;
            let vector_font = host.get_vector_font(font).cloned();
            for (dx, dy, line) in text::align_lines(vector_font.as_ref(), text, size, align) {
                host.display_text_at(font, line, (x + dx, y + dy), size, color);
            }
            Ok(Element::init(Value::Null))
        }
        B::DisplayTextWrappedAt => {
            let name = "DisplayTextWrappedAt";
            let font = extract_u64(arg(args, 0, name)?, name)?;
            let text = extract_str(arg(args, 1, name)?, name)?;
            let x = extract_f64(arg(args, 2, name)?, name)?;
            let y = extract_f64(arg(args, 3, name)?, name)?;
            let [max_width] = shape_lengths(args, 4, 0, ["max_width"], name)?;
            let size = extract_f64(arg(args, 5, name)?, name)?;
            let color = extract_color(arg(args, 6, name)?, name)?;
            let wrapped = text::wrap_text(host.get_vector_font(font), text, max_width, size);
            host.display_text_at(font, &wrapped, (x, y), size, color);
            Ok(Element::init(Value::Null))
        }
        B::MeasureWrappedTextHeight => {
            let name = "MeasureWrappedTextHeight";
            let font = extract_u64(arg(args, 0, name)?, name)?;
            let text = extract_str(arg(args, 1, name)?, name)?;
            let [max_width, size] = shape_lengths(args, 2, 0, ["max_width", "size"], name)?;
            let font = host.get_vector_font(font);
            float_value(text::measure_text(font, &text::wrap_text(font, text, max_width, size), size).1)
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

        B::UninstallApp => {
            let app_name = extract_str(arg(args, 0, "UninstallApp")?, "UninstallApp")?;
            host.uninstall_application(app_name)
                .map_err(|reason| Signal::error(errors::APP_UNINSTALL_ERROR, reason))?;
            Ok(Element::init(Value::Null))
        }
        B::IsWindowFocused => bool_value(host.is_window_focused()),
        B::GetAppName => Ok(Element::init(Value::string(host.app_name()))),
        B::GetOwnVersion => Ok(Element::init(Value::string(host.app_version()))),

        B::CheckLinesCollision => {
            let [ax1, ay1, ax2, ay2, bx1, by1, bx2, by2] = float_args(args, "CheckLinesCollision")?;
            bool_value(geometry::segments_cross([(ax1, ay1), (ax2, ay2)], [(bx1, by1), (bx2, by2)]))
        }
        B::CheckLineRectCollision => {
            let [x1, y1, x2, y2, x, y, w, h] = collision_args(
                args,
                &[(0, 6)],
                ["x1", "y1", "x2", "y2", "x", "y", "width", "height"],
                "CheckLineRectCollision",
            )?;
            bool_value(geometry::segment_enters_rect([(x1, y1), (x2, y2)], (x, y, w, h)))
        }
        B::IsPointInPolygon => {
            let name = "IsPointInPolygon";
            let px = extract_f64(arg(args, 0, name)?, name)?;
            let py = extract_f64(arg(args, 1, name)?, name)?;
            let points = polygon_points(arg(args, 2, name)?, name)?;
            bool_value(geometry::polygon_contains(&points, (px, py)))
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
        B::SetBlendMode => {
            let raw = extract_u64(arg(args, 0, "SetBlendMode")?, "SetBlendMode")?;
            let mode = ApicaBlendMode::from_u64(raw)
                .ok_or_else(|| not_a_member("blend mode", raw, "BlendMode", "SetBlendMode"))?;
            host.set_blend_mode(mode);
            Ok(Element::init(Value::Null))
        }

        B::RenameFile | B::CopyFile => {
            let name = if bytecode == B::RenameFile { "RenameFile" } else { "CopyFile" };
            let from = extract_str(arg(args, 0, name)?, name)?;
            let to = extract_str(arg(args, 1, name)?, name)?;
            let result = if bytecode == B::RenameFile { host.rename_file(from, to) } else { host.copy_file(from, to) };
            result.map_err(|reason| file_error(reason, name))?;
            Ok(Element::init(Value::Null))
        }
        B::DirectoryExists => {
            let path = extract_str(arg(args, 0, "DirectoryExists")?, "DirectoryExists")?;
            bool_value(host.directory_exists(path).map_err(|reason| file_error(reason, "DirectoryExists"))?)
        }
        B::GetFileSize => {
            let path = extract_str(arg(args, 0, "GetFileSize")?, "GetFileSize")?;
            uint_value(host.file_size(path).map_err(|reason| file_error(reason, "GetFileSize"))?)
        }

        B::SetShaderFloat | B::SetShaderColor => {
            let (name, count) = if bytecode == B::SetShaderFloat {
                ("SetShaderFloat", SHADER_FLOAT_COUNT)
            } else {
                ("SetShaderColor", SHADER_COLOR_COUNT)
            };
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let index = extract_u64(arg(args, 1, name)?, name)?;
            if index >= count {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid index `{index}` in `APICA::{name}`: expected 0 to {}", count - 1),
                ));
            }
            let known = if bytecode == B::SetShaderFloat {
                let value = extract_f64(arg(args, 2, name)?, name)?;
                // Shaders compute on 32 bits.
                if !(value as f32).is_finite() {
                    return Err(Signal::error(
                        errors::ARGUMENT_ERROR,
                        format!("Invalid value `{value}` in `APICA::{name}`: expected a finite 32-bit number"),
                    ));
                }
                host.set_shader_float(id, index as usize, value)
            } else {
                host.set_shader_color(id, index as usize, extract_color(arg(args, 2, name)?, name)?)
            };
            if !known {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown shader `{id}` in `APICA::{name}`: load it with `APICA::LoadShader`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::DrawTilemapAt => {
            let name = "DrawTilemapAt";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let items = list_items(arg(args, 1, name)?, "tiles", name)?;
            let columns = extract_u64(arg(args, 2, name)?, name)?;
            let [x, y, tile_width, tile_height] =
                shape_lengths(args, 3, 2, ["x", "y", "tile_width", "tile_height"], name)?;
            let invalid = |reason: String| {
                Signal::error(errors::ARGUMENT_ERROR, format!("Invalid tiles in `APICA::{name}`: {reason}"))
            };
            if columns == 0 {
                return Err(invalid("expected at least one column".to_string()));
            }
            if !(items.len() as u64).is_multiple_of(columns) {
                return Err(invalid(format!("{} tiles do not fill rows of {columns}", items.len())));
            }
            // The columns fit: the list holds at least as many tiles, or none.
            let Some(columns) = u32::try_from(columns).ok().filter(|_| !items.is_empty()) else {
                return Ok(Element::init(Value::Null));
            };
            let mut tiles = Vec::with_capacity(items.len());
            for item in items {
                let frame = match item {
                    Value::Integer(Some(v)) => i32::try_from(*v).unwrap_or(-1),
                    Value::UnsignedInteger(Some(v)) => i32::try_from(*v).unwrap_or(-1),
                    _ => return Err(invalid("expected integers".to_string())),
                };
                tiles.push(frame);
            }
            host.draw_tilemap(id, tiles, columns, (x, y), (tile_width, tile_height));
            Ok(Element::init(Value::Null))
        }
        B::DrawSprite2DRegionAt => {
            let name = "DrawSprite2DRegionAt";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let [sx, sy, sw, sh] =
                shape_lengths(args, 1, 2, ["source_x", "source_y", "source_width", "source_height"], name)?;
            let [x, y, width, height] = shape_lengths(args, 5, 2, ["x", "y", "width", "height"], name)?;
            host.draw_sprite_region(id, [sx, sy, sw, sh], (x, y), (width, height));
            Ok(Element::init(Value::Null))
        }
        B::DrawGradientRectangleAt => {
            let name = "DrawGradientRectangleAt";
            let ([x, y, width, height], from) = shape_args(args, 2, ["x", "y", "width", "height"], name)?;
            let to = extract_color(arg(args, 5, name)?, name)?;
            let vertical = extract_bool(arg(args, 6, name)?, name)?;
            host.draw_shape(Shape::shaded(x, y, width, height, from, Gradient { to, vertical }));
            Ok(Element::init(Value::Null))
        }
        B::SaveScreenshot => {
            let path = extract_str(arg(args, 0, "SaveScreenshot")?, "SaveScreenshot")?;
            host.save_screenshot(path).map_err(|reason| file_error(reason, "SaveScreenshot"))?;
            Ok(Element::init(Value::Null))
        }

        B::GetLastKeyPressed => Ok(Element::init(Value::UnsignedInteger(host.last_key_pressed()))),
        B::GetKeyName => {
            let raw = extract_u64(arg(args, 0, "GetKeyName")?, "GetKeyName")?;
            let key = ApicaKey::from_u64(raw).ok_or_else(|| not_a_member("key", raw, "Key", "GetKeyName"))?;
            let name = host.key_label(raw).map_or_else(|| key.name(), String::from);
            Ok(Element::init(Value::string(name)))
        }
        B::MoveRect => {
            let name = "MoveRect";
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let dx = extract_f64(arg(args, 4, name)?, name)?;
            let dy = extract_f64(arg(args, 5, name)?, name)?;
            if ![x, y, width, height, dx, dy].iter().all(|v| v.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid move in `APICA::{name}`: expected finite numbers"),
                ));
            }
            let obstacles = rectangles(arg(args, 6, name)?, "obstacles", name)?;
            let moved = geometry::move_rect((x, y, width, height), (dx, dy), &obstacles);
            Ok(Element::init(move_result_value(moved)))
        }

        B::MoveRectInTilemap => {
            let name = "MoveRectInTilemap";
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let dx = extract_f64(arg(args, 4, name)?, name)?;
            let dy = extract_f64(arg(args, 5, name)?, name)?;
            let tiles = list_items(arg(args, 6, name)?, "tiles", name)?;
            let columns = extract_u64(arg(args, 7, name)?, name)?;
            let tile_width = extract_f64(arg(args, 8, name)?, name)?;
            let tile_height = extract_f64(arg(args, 9, name)?, name)?;
            let solid = list_items(arg(args, 10, name)?, "solid tiles", name)?;
            let invalid = |reason: String| {
                Signal::error(errors::ARGUMENT_ERROR, format!("Invalid move in `APICA::{name}`: {reason}"))
            };
            if ![x, y, width, height, dx, dy].iter().all(|v| v.is_finite()) {
                return Err(invalid("expected finite numbers".to_string()));
            }
            if ![tile_width, tile_height].iter().all(|v| v.is_finite() && *v > 0.0) {
                return Err(invalid(format!("the tiles cannot be {tile_width} x {tile_height}")));
            }
            if columns == 0 {
                return Err(invalid("expected at least one column".to_string()));
            }
            if !(tiles.len() as u64).is_multiple_of(columns) {
                return Err(invalid(format!("{} tiles do not fill rows of {columns}", tiles.len())));
            }
            let solid = solid.iter().map(|v| tile(v, name)).collect::<Result<HashSet<i128>, Signal>>()?;
            let map = geometry::TileGrid {
                columns: columns as usize,
                rows: (tiles.len() as u64 / columns) as usize,
                tile: (tile_width, tile_height),
            };
            let mut obstacles = Vec::new();
            for (index, rectangle) in map.cells_on_the_way((x, y, width, height), (dx, dy)) {
                if solid.contains(&tile(&tiles[index], name)?) {
                    obstacles.push(rectangle);
                }
            }
            let moved = geometry::move_rect((x, y, width, height), (dx, dy), &obstacles);
            Ok(Element::init(move_result_value(moved)))
        }
        B::FindPath => {
            let name = "FindPath";
            let tiles = list_items(arg(args, 0, name)?, "tiles", name)?;
            let columns = extract_u64(arg(args, 1, name)?, name)?;
            let start = extract_u64(arg(args, 2, name)?, name)?;
            let end = extract_u64(arg(args, 3, name)?, name)?;
            let solid = list_items(arg(args, 4, name)?, "solid tiles", name)?;
            let invalid = |reason: String| {
                Signal::error(errors::ARGUMENT_ERROR, format!("Invalid path in `APICA::{name}`: {reason}"))
            };
            if columns == 0 {
                return Err(invalid("expected at least one column".to_string()));
            }
            if !(tiles.len() as u64).is_multiple_of(columns) {
                return Err(invalid(format!("{} tiles do not fill rows of {columns}", tiles.len())));
            }
            let cell = |index: u64| {
                usize::try_from(index)
                    .ok()
                    .filter(|&i| i < tiles.len())
                    .ok_or_else(|| invalid(format!("there is no tile `{index}` among the {} tiles", tiles.len())))
            };
            let ends = (cell(start)?, cell(end)?);
            let solid = solid.iter().map(|v| tile(v, name)).collect::<Result<HashSet<i128>, Signal>>()?;
            let is_solid: Vec<bool> = tiles
                .iter()
                .map(|value| Ok(solid.contains(&tile(value, name)?)))
                .collect::<Result<_, Signal>>()?;
            let path = geometry::find_path(columns as usize, tiles.len(), ends, |i| is_solid[i]);
            Ok(Element::init(Value::List(Box::new(ListValue {
                items: Some(path.unwrap_or_default().into_iter().map(|i| Value::UnsignedInteger(Some(i as u64))).collect()),
                r#type: TypeValue::new(TypeBytecode::UnsignedInt, false),
            }))))
        }

        // Run by the virtual machine, which keeps the timers (see `VirtualMachine::call_timer_function`).
        B::After | B::Every | B::Tween | B::CancelTimer | B::IsTimerActive => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("`APICA::{bytecode:?}` needs the virtual machine"),
        )),

        B::ParticleConfig => Ok(Element::init(Value::Struct(Box::new(StructValue {
            name: PARTICLE_CONFIG_STRUCT_NAME.into(),
            fields: Some(PARTICLE_CONFIG_FIELDS.iter().map(|field| (field.name.into(), field.default_value())).collect()),
        })))),
        B::EmitParticles => {
            let name = "EmitParticles";
            let x = extract_f64(arg(args, 0, name)?, name)?;
            let y = extract_f64(arg(args, 1, name)?, name)?;
            if !(x.is_finite() && y.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid position in `APICA::{name}`: expected finite numbers"),
                ));
            }
            let settings = particle_settings(arg(args, 2, name)?, name)?;
            host.emit_particles((x, y), &settings);
            Ok(Element::init(Value::Null))
        }
        B::DrawParticles => {
            host.draw_particles();
            Ok(Element::init(Value::Null))
        }
        B::ClearParticles => {
            host.clear_particles();
            Ok(Element::init(Value::Null))
        }
        B::GetParticleCount => uint_value(host.particle_count() as u64),

        B::BindAction => {
            use apica_common::constants::gamepad::ApicaGamepadButton;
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

        B::GetAnimationFrame => {
            let name = "GetAnimationFrame";
            let first = extract_u64(arg(args, 0, name)?, name)?;
            let count = extract_u64(arg(args, 1, name)?, name)?;
            let fps = extract_f64(arg(args, 2, name)?, name)?;
            let time = extract_f64(arg(args, 3, name)?, name)?;
            let looping = extract_bool(arg(args, 4, name)?, name)?;
            if count == 0 || !(fps.is_finite() && fps >= 0.0 && time.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid animation in `APICA::{name}`: expected at least one frame, a positive fps and a finite time"),
                ));
            }
            // A negative time (an animation that has not started) saturates to zero.
            let elapsed = (time * fps).floor() as u64;
            let frame = if looping { elapsed % count } else { elapsed.min(count - 1) };
            uint_value(first.saturating_add(frame))
        }

        B::SetSoundPan => {
            let name = "SetSoundPan";
            let id = extract_u64(arg(args, 0, name)?, name)?;
            let pan = extract_f64(arg(args, 1, name)?, name)?;
            if !(-1.0..=1.0).contains(&pan) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid pan `{pan}` in `APICA::{name}`: expected -1 (left) to 1 (right)"),
                ));
            }
            if !host.set_sound_pan(id, pan) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Unknown sound `{id}` in `APICA::{name}`: load it with `APICA::LoadSound`"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::FadeMusic => {
            let volume = extract_volume(args, 0, "FadeMusic")?;
            let seconds = extract_f64(arg(args, 1, "FadeMusic")?, "FadeMusic")?;
            if !(0.0..=MAX_FADE_SECONDS).contains(&seconds) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid seconds `{seconds}` in `APICA::FadeMusic`: expected 0 to {MAX_FADE_SECONDS}"),
                ));
            }
            host.fade_music(volume, seconds);
            Ok(Element::init(Value::Null))
        }
        B::GetMusicLength => Ok(Element::init(Value::Float(host.music_length()))),
        // Routed before this match.
        _ => extended::eval(bytecode, args, host),
    }
}

/// Fastest speed of `APICA::SetSoundPitch`.
pub(crate) const MAX_PITCH: f64 = 16.0;
/// Longest vibration of `APICA::VibrateGamepad`.
const MAX_VIBRATION_SECONDS: f64 = 60.0;
/// Longest fade of `APICA::FadeMusic`.
const MAX_FADE_SECONDS: f64 = 3600.0;

/// Error of a number that is not a member of the builtin enumeration `APICA::{enum_name}`.
fn not_a_member(what: &str, value: u64, enum_name: &str, func_name: &str) -> Signal {
    Signal::error(
        errors::ARGUMENT_ERROR,
        format!("Invalid {what} `{value}` in `APICA::{func_name}`: expected a member of `APICA::{enum_name}`"),
    )
}

/// Members of `APICA::GamepadButton` or `APICA::GamepadAxis`: the gamepad number and
/// the member, checked.
fn gamepad_args(args: &[Element], func_name: &str, is_axis: bool) -> Result<(u64, u64), Signal> {
    use apica_common::constants::gamepad::{ApicaGamepadAxis, ApicaGamepadButton};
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

/// Items of the list argument `what` of `APICA::{func_name}`.
pub(crate) fn list_items<'a>(el: &'a Element, what: &str, func_name: &str) -> Result<&'a [Value], Signal> {
    let reason = match &el.value {
        Value::List(list) => match &list.items {
            Some(items) => return Ok(items),
            None => "the list is null",
        },
        _ => "expected a list of numbers",
    };
    Err(Signal::error(errors::ARGUMENT_ERROR, format!("Invalid {what} in `APICA::{func_name}`: {reason}")))
}

/// A tile of a map: an integer.
fn tile(value: &Value, func_name: &str) -> Result<i128, Signal> {
    match value {
        Value::Integer(Some(v)) => Ok(i128::from(*v)),
        Value::UnsignedInteger(Some(v)) => Ok(i128::from(*v)),
        _ => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid tile in `APICA::{func_name}`: expected tiles that are integers"),
        )),
    }
}

/// The settings held by an instance of `APICA::ParticleConfig`, checked.
pub(crate) fn particle_settings(config: &Element, func_name: &str) -> Result<ParticleSettings, Signal> {
    let invalid = |reason: String| {
        Signal::error(errors::ARGUMENT_ERROR, format!("Invalid particles in `APICA::{func_name}`: {reason}"))
    };
    let Value::Struct(config) = &config.value else {
        return Err(invalid("expected a configuration".to_string()));
    };
    let Some(fields) = &config.fields else {
        return Err(invalid("the configuration is null".to_string()));
    };
    let field = |name: &str| {
        fields
            .iter()
            .find(|(field, _)| **field == *name)
            .map(|(_, value)| Element::init(value.clone()))
            .ok_or_else(|| invalid(format!("`{name}` is missing")))
    };
    let number = |name: &str| {
        let value = extract_f64(&field(name)?, func_name)?;
        if value.is_finite() { Ok(value) } else { Err(invalid(format!("`{name}` must be a finite number"))) }
    };
    let length = |name: &str| {
        let value = number(name)?;
        if value < 0.0 { Err(invalid(format!("`{name}` cannot be negative, got {value}"))) } else { Ok(value) }
    };
    // `min` and `max` in any order.
    let range = |name: &str| {
        let (a, b) = (length(&format!("{name}_min"))?, length(&format!("{name}_max"))?);
        Ok::<_, Signal>((a.min(b), a.max(b)))
    };
    Ok(ParticleSettings {
        count: extract_u64(&field("count")?, func_name)?,
        life: range("life")?,
        speed: range("speed")?,
        angle: number("angle")?,
        spread: number("spread")?,
        gravity: number("gravity")?,
        size: (length("size_start")?, length("size_end")?),
        color: (
            extract_color(&field("color_start")?, func_name)?,
            extract_color(&field("color_end")?, func_name)?,
        ),
        sprite: match extract_u64(&field("spritesheet")?, func_name)? {
            0 => None,
            sheet => Some((sheet, extract_u64(&field("frame")?, func_name)?)),
        },
        spin: {
            // `min` and `max` in any order, any sign.
            let (a, b) = (number("spin_min")?, number("spin_max")?);
            (a.min(b), a.max(b))
        },
    })
}

/// The rectangles of the list argument `what`: `[x, y, width, height, x…]`, finite
/// numbers.
pub(crate) fn rectangles(el: &Element, what: &str, func_name: &str) -> Result<Vec<[f64; 4]>, Signal> {
    let invalid = |reason: &str| {
        Signal::error(errors::ARGUMENT_ERROR, format!("Invalid {what} in `APICA::{func_name}`: {reason}"))
    };
    let items = list_items(el, what, func_name)?;
    if items.len() % 4 != 0 {
        return Err(invalid("expected an x, a y, a width and a height for each rectangle"));
    }
    let mut rectangles = Vec::with_capacity(items.len() / 4);
    for chunk in items.chunks(4) {
        let mut rectangle = [0.0; 4];
        for (value, item) in rectangle.iter_mut().zip(chunk) {
            *value = extract_f64(&Element::init(item.clone()), func_name)?;
        }
        if !rectangle.iter().all(|v| v.is_finite()) {
            return Err(invalid("expected finite numbers"));
        }
        if rectangle[2] < 0.0 || rectangle[3] < 0.0 {
            return Err(invalid("expected positive widths and heights"));
        }
        rectangles.push(rectangle);
    }
    Ok(rectangles)
}

/// Corners of a polygon: the list `[x1, y1, x2, y2…]` of finite numbers.
fn polygon_points(el: &Element, func_name: &str) -> Result<Vec<[f32; 2]>, Signal> {
    let invalid = |reason: &str| {
        Signal::error(errors::ARGUMENT_ERROR, format!("Invalid points in `APICA::{func_name}`: {reason}"))
    };
    let items = list_items(el, "points", func_name)?;
    if items.len() % 2 != 0 {
        return Err(invalid("expected an x and a y for each corner"));
    }
    let mut points = Vec::with_capacity(items.len() / 2);
    for pair in items.chunks(2) {
        let x = extract_f64(&Element::init(pair[0].clone()), func_name)?;
        let y = extract_f64(&Element::init(pair[1].clone()), func_name)?;
        if !(x.is_finite() && y.is_finite()) {
            return Err(invalid("expected finite numbers"));
        }
        points.push([x as f32, y as f32]);
    }
    Ok(points)
}

/// An angle argument in radians: any finite number.
fn angle_arg(args: &[Element], index: usize, name: &str, func_name: &str) -> Result<f64, Signal> {
    let v = extract_f64(arg(args, index, func_name)?, func_name)?;
    if !v.is_finite() {
        return Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid {name} `{v}` in `APICA::{func_name}`: expected a finite number of radians"),
        ));
    }
    Ok(v)
}

/// An error of a canvas builtin.
pub(crate) fn canvas_error(reason: impl std::fmt::Display, func_name: &str) -> Signal {
    Signal::error(errors::ARGUMENT_ERROR, format!("{reason} in `APICA::{func_name}`"))
}

/// A `FileError` raised by `APICA::{func_name}`.
pub(crate) fn file_error(reason: impl std::fmt::Display, func_name: &str) -> Signal {
    Signal::error(errors::FILE_ERROR, format!("{reason} in `APICA::{func_name}`"))
}

/// Calls `method`, which does not modify `receiver`, with `args`.
pub fn eval_builtin_method(
    receiver: &Element,
    method: BuiltinMethodBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    if method == BuiltinMethodBytecode::RandomChoice {
        let items = receiver_list(receiver, method)?.0;
        if items.is_empty() {
            return Err(Signal::error(
                errors::INDEX_OUT_OF_BOUNDS_ERROR,
                "Method `randomChoice` called on an empty list",
            ));
        }
        let index = host.rng().below(items.len() as u64) as usize;
        return Ok(Element::init(items[index].clone()));
    }
    if method == BuiltinMethodBytecode::Shuffled {
        let (items, r#type) = receiver_list(receiver, method)?;
        let mut copy = Value::List(Box::new(ListValue { items: Some(items.clone()), r#type: r#type.clone() }));
        apica_common::operations::methods::shuffle(&mut copy, |n| host.rng().below(n))?;
        return Ok(Element::init(copy));
    }
    call_method(receiver, method, args)
}

/// The values a `foreach` goes through, the next one last: the items of a list, the keys
/// of a dict (in order) or the characters of a string; `with_keys`, each one comes after
/// its index, or the value after its key for a dict.
pub fn iterator_items(collection: Value, with_keys: bool) -> Result<Vec<Value>, Signal> {
    let indexed = |items: Vec<Value>| {
        let mut items = if with_keys {
            let pairs = items.into_iter().enumerate();
            pairs.flat_map(|(i, item)| [Value::UnsignedInteger(Some(i as u64)), item]).collect()
        } else {
            items
        };
        items.reverse();
        items
    };
    match collection {
        Value::List(list) if list.items.is_some() => Ok(indexed(list.items.unwrap_or_default())),
        // In the order of the keys of a dictionary, numbered like a list.
        Value::Set(set) if set.items.is_some() => Ok(indexed(set.sorted_values().unwrap_or_default())),
        Value::String(Some(text)) => {
            Ok(indexed(text.chars().map(|c| Value::Character(Some(u32::from(c)))).collect()))
        }
        Value::Dict(dict) if dict.entries.is_some() => {
            let mut entries: Vec<(DictKey, Value)> = dict.entries.into_iter().flatten().collect();
            entries.sort_by(|a, b| dict_key_order(&b.0, &a.0));
            Ok(if with_keys {
                entries.into_iter().flat_map(|(key, value)| [value, key.to_value()]).collect()
            } else {
                entries.into_iter().map(|(key, _)| key.to_value()).collect()
            })
        }
        null if null.is_null() => Err(Signal::null_operation_error("foreach")),
        other => Err(Signal::error(
            errors::TYPE_ERROR,
            format!(
                "Cannot iterate over `{}`: expected a list, a dict, a set or a string",
                apica_common::operations::repr_value(&other)
            ),
        )),
    }
}

/// A property designated by its name, as `apic` compiled them until 0.12.0: the names are those
/// of that time.
pub fn eval_member_access(receiver: &Element, member: &str) -> OperationResult {
    match member {
        "name" => eval_receiver_method(receiver, BuiltinMethodBytecode::Name),
        "details" => eval_receiver_method(receiver, BuiltinMethodBytecode::Details),
        "stack_trace" => eval_receiver_method(receiver, BuiltinMethodBytecode::StackTrace),
        "length" => eval_receiver_method(receiver, BuiltinMethodBytecode::Length),
        "is_empty" => eval_receiver_method(receiver, BuiltinMethodBytecode::IsEmpty),
        _ => Err(Signal::error(
            errors::MEMBER_ACCESS_ERROR,
            format!("Unknown member `{member}`"),
        )),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use apica_common::operations::functions::{parse_float, parse_int, parse_uint};
    use crate::host::HeadlessHost;
    use crate::vm::discovery::apb_with_specs;
    use crate::host::types::{AudioCommand, BUILTIN_SHADER_ID, Camera, NO_TINT, RenderCommand, Shape, ShapeKind};
    use std::path::PathBuf;

    fn s(text: &str) -> Element {
        Element::init(Value::string(text))
    }

    fn u(v: u64) -> Element {
        Element::init(Value::UnsignedInteger(Some(v)))
    }

    fn error_name(result: OperationResult) -> String {
        match result {
            Err(signal) => match signal.value {
                Value::Error(e) => e.name.unwrap_or_default(),
                other => panic!("expected an error value, got {other:?}"),
            },
            Ok(el) => panic!("expected an error, got {:?}", el.value),
        }
    }

    /// Unique scratch directory holding the given files.
    fn app_dir_with(files: &[(&str, &str)]) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "apica-system-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, content) in files {
            std::fs::write(dir.join(name), content).unwrap();
        }
        dir
    }

    #[test]
    fn set_system_language_requires_menu_rights() {
        for rights in [VmRights::Mod, VmRights::App] {
            let mut host = HeadlessHost::new();
            let result =
                eval_builtin_function(BuiltinFunctionBytecode::SetSystemLanguage, &[s("en")], rights, &mut host);
            assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
            assert_eq!(host.settings.language, "fr", "the language must not change");
        }

        let mut host = HeadlessHost::new();
        eval_builtin_function(BuiltinFunctionBytecode::SetSystemLanguage, &[s("en")], VmRights::Menu, &mut host)
            .unwrap();
        assert_eq!(host.settings.language, "en");
    }

    #[test]
    fn system_settings_require_menu_rights() {
        let settings = [
            (BuiltinFunctionBytecode::SetSystemBirthday, s("12-25")),
            (BuiltinFunctionBytecode::SetSystemHourFormat, u(12)),
            (BuiltinFunctionBytecode::SetSystemFavoriteColor, u(0xFF8800)),
        ];
        for rights in [VmRights::Mod, VmRights::App] {
            let mut host = HeadlessHost::new();
            for (bytecode, value) in &settings {
                let result = eval_builtin_function(*bytecode, std::slice::from_ref(value), rights, &mut host);
                assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
            }
            assert_eq!(host.settings.birthday, None);
            assert_eq!(host.settings.hour_format, 24);
        }
    }

    #[test]
    fn system_settings() {
        let mut host = HeadlessHost::new();
        let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
            eval_builtin_function(bytecode, args, VmRights::Menu, host)
        };
        use BuiltinFunctionBytecode as B;

        // Birthday: `null` until set, `"MM-DD"`.
        assert!(matches!(call(&mut host, B::GetSystemBirthday, &[]).unwrap().value, Value::String(None)));
        call(&mut host, B::SetSystemBirthday, &[s("02-29")]).unwrap();
        assert!(matches!(
            call(&mut host, B::GetSystemBirthday, &[]).unwrap().value,
            Value::String(Some(ref b)) if b.as_ref() == "02-29"
        ));
        for bad in ["2-29", "02-30", "13-01", "00-10", "04-31", "12-00", "12/25", "+1-01", ""] {
            assert_eq!(error_name(call(&mut host, B::SetSystemBirthday, &[s(bad)])), errors::ARGUMENT_ERROR, "{bad}");
        }
        assert_eq!(host.settings.birthday, Some((2, 29)), "a refused birthday changes nothing");

        // Hour format: a member of `APICA::HourFormat` (H12 = 12, H24 = 24).
        assert!(matches!(call(&mut host, B::GetSystemHourFormat, &[]).unwrap().value, Value::UnsignedInteger(Some(24))));
        call(&mut host, B::SetSystemHourFormat, &[u(12)]).unwrap();
        assert!(matches!(call(&mut host, B::GetSystemHourFormat, &[]).unwrap().value, Value::UnsignedInteger(Some(12))));
        assert_eq!(error_name(call(&mut host, B::SetSystemHourFormat, &[u(13)])), errors::ARGUMENT_ERROR);
        assert_eq!(host.settings.hour_format, 12);

        // Favorite color: given as 0xAARRGGBB, kept opaque.
        call(&mut host, B::SetSystemFavoriteColor, &[u(0x40FF_8800)]).unwrap();
        assert!(matches!(
            call(&mut host, B::GetSystemFavoriteColor, &[]).unwrap().value,
            Value::UnsignedInteger(Some(0xFFFF_8800))
        ));
        assert_eq!(error_name(call(&mut host, B::SetSystemFavoriteColor, &[u(0x1_0000_0000)])), errors::ARGUMENT_ERROR);
        assert_eq!(host.settings.favorite_color, 0xFF8800);
    }

    #[test]
    fn installed_apps_and_versions() {
        use crate::vm::discovery::apb_with_string_specs;
        use apica_common::bytecodes::SpecificationBytecode as S;
        let call = |host: &mut HeadlessHost, bytecode, args: &[Element], rights| {
            eval_builtin_function(bytecode, args, rights, host)
        };
        use BuiltinFunctionBytecode as B;
        let root = app_dir_with(&[]);
        let mut host = HeadlessHost::new();
        host.apps_dir = root.clone();
        let install = |name: &str, apb: Vec<u8>| {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join(format!("{name}.apb")), apb).unwrap();
        };
        install("Zeta", apb_with_specs("x", "1.2.3"));
        install(DEFAULT_MENU_APP, apb_with_specs("menu", "1.0.0"));
        install("Alpha", apb_with_string_specs(&[
            (S::Id, "alpha"),
            (S::Title, "Alpha Game"),
            (S::Version, "0.1.0"),
            (S::Icon, "assets/icon.png"),
        ]));
        install("Broken", b"not bytecode".to_vec());
        std::fs::create_dir_all(root.join("Empty")).unwrap();

        // The menu is not listed, nor a directory without bytecode.
        let apps = call(&mut host, B::GetInstalledApps, &[], VmRights::Menu).unwrap();
        let Value::List(list) = apps.value else { panic!("expected a list") };
        assert_eq!(list.r#type, TypeValue::structure(APP_INFO_STRUCT_NAME.to_string(), false));
        let infos: Vec<StructValue> = list.items.unwrap().into_iter().map(|v| match v {
            Value::Struct(s) => *s,
            other => panic!("expected an AppInfo, got {other:?}"),
        }).collect();
        let field = |info: &StructValue, name: &str| -> Value {
            info.fields.as_ref().unwrap().iter().find(|(n, _)| n.as_ref() == name).unwrap().1.clone()
        };
        let text = |info: &StructValue, name: &str| match field(info, name) {
            Value::String(s) => s.map(|s| s.to_string()),
            other => panic!("expected a string, got {other:?}"),
        };
        let names: Vec<_> = infos.iter().map(|i| text(i, "name").unwrap()).collect();
        assert_eq!(names, ["Alpha", "Broken", "Zeta"]);
        assert!(infos.iter().all(|i| i.name.as_ref() == APP_INFO_STRUCT_NAME));
        assert!(infos.iter().all(|i| i.fields.as_ref().unwrap().len() == APP_INFO_FIELDS.len()));

        let (alpha, broken, zeta) = (&infos[0], &infos[1], &infos[2]);
        assert_eq!(text(alpha, "title").as_deref(), Some("Alpha Game"));
        assert_eq!(text(alpha, "icon").as_deref(), Some("assets/icon.png"));
        assert_eq!(text(alpha, "id").as_deref(), Some("alpha"));
        // Undeclared specs are null, not their default value.
        assert_eq!(text(zeta, "title"), None);
        assert_eq!(text(zeta, "icon"), None);
        assert_eq!(text(zeta, "version").as_deref(), Some("1.2.3"));
        assert_eq!(field(zeta, "width"), Value::UnsignedInteger(None));
        assert_eq!(field(zeta, "logger"), Value::Boolean(None));
        // An unreadable bytecode gives only the name.
        assert!(broken.fields.as_ref().unwrap()[1..].iter().all(|(_, v)| v.is_null()), "{broken:?}");

        let version = call(&mut host, B::GetAppVersion, &[s("Zeta")], VmRights::Menu).unwrap();
        assert!(matches!(version.value, Value::String(Some(ref v)) if v.as_ref() == "1.2.3"));
        let missing = call(&mut host, B::GetAppVersion, &[s("Nope")], VmRights::Menu).unwrap();
        assert!(matches!(missing.value, Value::String(None)));

        // Icons: null until the image exists, then a one-frame spritesheet.
        let icon = |host: &mut HeadlessHost, name: &str| match call(host, B::LoadAppIcon, &[s(name)], VmRights::Menu).unwrap().value {
            Value::UnsignedInteger(id) => id,
            other => panic!("expected a uint, got {other:?}"),
        };
        assert_eq!(icon(&mut host, "Alpha"), None, "the image is missing");
        assert_eq!(icon(&mut host, "Zeta"), None, "no icon spec");
        assert_eq!(icon(&mut host, "Nope"), None);
        std::fs::create_dir_all(root.join("Alpha/assets")).unwrap();
        #[cfg(feature = "gui")]
        {
            std::fs::write(root.join("Alpha/assets/icon.png"), b"not an image").unwrap();
            assert_eq!(icon(&mut host, "Alpha"), None, "an unreadable image");
            image::RgbaImage::new(4, 4).save(root.join("Alpha/assets/icon.png")).unwrap();
        }
        #[cfg(not(feature = "gui"))]
        std::fs::write(root.join("Alpha/assets/icon.png"), b"").unwrap();
        let id = icon(&mut host, "Alpha").expect("an icon");
        assert_eq!(host.get_spritesheet_2d_frames(id), 1);
        assert_eq!(
            host.render_commands.last(),
            Some(&RenderCommand::LoadSpritesheet2D {
                id,
                full_path: root.join("Alpha").join("assets/icon.png"),
                columns: 1,
                rows: 1,
            })
        );

        for bytecode in [B::GetInstalledApps, B::GetAppVersion, B::LoadAppIcon] {
            let result = call(&mut host, bytecode, &[s("Alpha")], VmRights::App);
            assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
        }
        let _ = std::fs::remove_dir_all(root);
    }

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
    fn settings_are_saved_and_loaded() {
        let root = app_dir_with(&[]);
        let path = root.join("settings.cfg");
        let mut host = HeadlessHost::new();
        host.use_settings_file(path.clone());
        use BuiltinFunctionBytecode as B;
        eval_builtin_function(B::SetSystemLanguage, &[s("en")], VmRights::Menu, &mut host).unwrap();
        eval_builtin_function(B::SetSystemHourFormat, &[u(12)], VmRights::Menu, &mut host).unwrap();
        // A refused value is not saved.
        assert!(eval_builtin_function(B::SetSystemBirthday, &[s("02-30")], VmRights::Menu, &mut host).is_err());

        let mut reloaded = HeadlessHost::new();
        reloaded.use_settings_file(path);
        assert_eq!(reloaded.settings, host.settings);
        assert_eq!(reloaded.settings.language, "en");
        assert_eq!(reloaded.settings.hour_format, 12);
        assert_eq!(reloaded.settings.birthday, None);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn load_new_distribuable_requires_menu_rights() {
        for rights in [VmRights::Mod, VmRights::App] {
            let mut host = HeadlessHost::new();
            host.distribuable_picker = Box::new(|| panic!("the file manager must not open"));
            let result =
                eval_builtin_function(BuiltinFunctionBytecode::LoadNewApicaDistribuable, &[], rights, &mut host);
            assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
        }
    }

    #[test]
    fn load_new_distribuable_installs_the_picked_file() {
        let call = |host: &mut HeadlessHost| {
            eval_builtin_function(BuiltinFunctionBytecode::LoadNewApicaDistribuable, &[], VmRights::Menu, host)
        };
        let root = app_dir_with(&[]);
        let mut host = HeadlessHost::new();
        host.apps_dir = root.join("apps");
        std::fs::create_dir_all(&host.apps_dir).unwrap();

        // Cancelled: `null`.
        host.distribuable_picker = Box::new(|| None);
        assert!(matches!(call(&mut host).unwrap().value, Value::String(None)));

        // Refused: `DistribuableInstallError`.
        let not_a_zip = root.join("Game.apd");
        std::fs::write(&not_a_zip, "not a zip").unwrap();
        host.distribuable_picker = Box::new(move || Some(not_a_zip.clone()));
        assert_eq!(error_name(call(&mut host)), errors::DISTRIBUABLE_INSTALL_ERROR);

        // Installed: the name of the application.
        let apd = root.join("Game.apd");
        {
            use std::io::Write;
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&apd).unwrap());
            zip.start_file("Game.apb", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&apb_with_specs("com.example.game", "1.0.0")).unwrap();
            zip.finish().unwrap();
        }
        host.distribuable_picker = Box::new(move || Some(apd.clone()));
        let result = call(&mut host).unwrap();
        assert!(matches!(result.value, Value::String(Some(ref n)) if n.as_ref() == "Game"));
        assert!(host.apps_dir.join("Game/Game.apb").is_file());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rights_are_checked_before_arguments() {
        // A missing argument must not leak past the permission check.
        let mut host = HeadlessHost::new();
        let result =
            eval_builtin_function(BuiltinFunctionBytecode::SetSystemLanguage, &[], VmRights::App, &mut host);
        assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
    }

    #[test]
    fn formatted_datetime() {
        let mut host = HeadlessHost::new();
        let result = eval_builtin_function(
            BuiltinFunctionBytecode::GetFormattedDateTime,
            &[u(1_772_874_302_026), s("%F %T")],
            VmRights::Mod,
            &mut host,
        )
        .unwrap();
        assert!(matches!(result.value, Value::String(Some(ref t)) if t.as_ref() == "2026-03-07 09:05:02"));

        let result = eval_builtin_function(
            BuiltinFunctionBytecode::GetActualFormattedDateTime,
            &[s("%Q")],
            VmRights::Mod,
            &mut host,
        );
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
    fn moves_in_a_tilemap() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        let tiles = |items: &[i64]| Element::init(Value::List(Box::new(ListValue {
            items: Some(items.iter().map(|v| Value::Integer(Some(*v))).collect()),
            r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, false),
        })));
        // A floor of 1 and 2, a wall of 1 on the right; 3 is not solid.
        let map = [-1, -1, 3, 1, -1, -1, 3, 1, 1, 2, 1, 1];
        let args = |at: (f64, f64), by: (f64, f64), map: &[i64], columns, tile: f64, solid: &[i64]| {
            [float(at.0), float(at.1), u(8), u(8), float(by.0), float(by.1), tiles(map), u(columns), float(tile), u(16), tiles(solid)]
        };
        let mut go = |at, by, solid: &[i64]| {
            let Value::Struct(moved) = run(&mut host, B::MoveRectInTilemap, &args(at, by, &map, 4, 16.0, solid)) else {
                panic!("expected a structure");
            };
            moved.fields.unwrap().into_iter().map(|(_, v)| repr(&Element::init(v))).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(go((2.0, 2.0), (100.0, 100.0), &[1, 2]), "40.0 24.0 false true false true");
        assert_eq!(go((2.0, 24.0), (5.0, 1.0), &[1, 2]), "7.0 24.0 false false false true", "slides over the floor tiles");
        assert_eq!(go((18.0, 20.0), (0.0, 100.0), &[1]), "18.0 120.0 false false false false", "2 is a hole");
        assert_eq!(go((2.0, 2.0), (-100.0, -50.0), &[1, 2]), "-98.0 -48.0 false false false false", "nothing solid outside");
        assert_eq!(go((2.0, 2.0), (100.0, 0.0), &[]), "102.0 2.0 false false false false");
        for bad in [
            args((0.0, 0.0), (1.0, 1.0), &map, 0, 16.0, &[1]),
            args((0.0, 0.0), (1.0, 1.0), &map, 5, 16.0, &[1]),
            args((0.0, 0.0), (1.0, 1.0), &map, 4, 0.0, &[1]),
            args((0.0, 0.0), (f64::NAN, 1.0), &map, 4, 16.0, &[1]),
        ] {
            assert_eq!(error_name(eval_builtin_function(B::MoveRectInTilemap, &bad, VmRights::App, &mut host)), errors::ARGUMENT_ERROR);
        }
    }

    #[test]
    fn vector_fonts() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        host.current_app_dir = app_dir_with(&[]);
        std::fs::write(host.current_app_dir.join("a.TTF"), crate::host::font::tests::font_bytes()).unwrap();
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
    fn iterated_collections() {
        let texts = |value: Value, with_keys| {
            iterator_items(value, with_keys).map(|mut items| {
                items.reverse();
                items.into_iter().map(|v| repr(&Element::init(v))).collect::<Vec<_>>().join(" ")
            })
        };
        assert_eq!(texts(Value::string("hé"), false).unwrap(), "h é");
        assert_eq!(texts(Value::string("hé"), true).unwrap(), "0 h 1 é");
        assert_eq!(texts(Value::string(""), true).unwrap(), "");
        for null in [Value::Null, Value::String(None)] {
            assert_eq!(error_name(texts(null, false).map(|_| Element::init(Value::Null))), errors::NULL_OPERATION_ERROR);
        }
        assert_eq!(error_name(texts(Value::Integer(Some(3)), false).map(|_| Element::init(Value::Null))), errors::TYPE_ERROR);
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

    fn int(v: i64) -> Element {
        Element::init(Value::Integer(Some(v)))
    }

    fn float(v: f64) -> Element {
        Element::init(Value::Float(Some(v)))
    }

    fn run(host: &mut HeadlessHost, bytecode: BuiltinFunctionBytecode, args: &[Element]) -> Value {
        eval_builtin_function(bytecode, args, VmRights::Mod, host).unwrap().value
    }

    #[test]
    fn random() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        let draws = |host: &mut HeadlessHost| -> Vec<String> {
            (0..20).map(|_| repr(&Element::init(run(host, B::RandomInt, &[int(-5), int(5)])))).collect()
        };
        run(&mut host, B::SetRandomSeed, &[u(1234)]);
        let first = draws(&mut host);
        run(&mut host, B::SetRandomSeed, &[u(1234)]);
        assert_eq!(draws(&mut host), first, "the same seed gives the same values");

        for _ in 0..200 {
            let Value::Integer(Some(v)) = run(&mut host, B::RandomInt, &[int(-5), int(5)]) else { panic!() };
            assert!((-5..=5).contains(&v));
            let Value::UnsignedInteger(Some(v)) = run(&mut host, B::RandomUint, &[u(3), u(4)]) else { panic!() };
            assert!((3..=4).contains(&v));
            let Value::Float(Some(v)) = run(&mut host, B::RandomFloat, &[]) else { panic!() };
            assert!((0.0..1.0).contains(&v));
            let Value::Float(Some(v)) = run(&mut host, B::RandomFloatRange, &[float(-1.0), float(1.0)]) else { panic!() };
            assert!((-1.0..1.0).contains(&v));
            assert!(matches!(run(&mut host, B::RandomBool, &[]), Value::Boolean(Some(_))));
        }
        assert!(matches!(run(&mut host, B::RandomInt, &[int(7), int(7)]), Value::Integer(Some(7))));
        assert!(matches!(run(&mut host, B::RandomFloatRange, &[float(2.0), float(2.0)]), Value::Float(Some(2.0))));
        assert!(matches!(run(&mut host, B::Chance, &[float(0.0)]), Value::Boolean(Some(false))));
        assert!(matches!(run(&mut host, B::Chance, &[float(1.0)]), Value::Boolean(Some(true))));

        let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
            eval_builtin_function(bytecode, args, VmRights::Mod, host)
        };
        assert_eq!(error_name(call(&mut host, B::RandomInt, &[int(2), int(1)])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(call(&mut host, B::RandomUint, &[u(2), u(1)])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(call(&mut host, B::RandomFloatRange, &[float(1.0), float(0.0)])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(call(&mut host, B::RandomFloatRange, &[float(0.0), float(f64::INFINITY)])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(call(&mut host, B::Chance, &[float(f64::NAN)])), errors::ARGUMENT_ERROR);
    }

    #[test]
    fn numeric_builtins_keep_the_type_of_their_arguments() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        let mut v = |bytecode, args: &[Element]| run(&mut host, bytecode, args);

        assert!(matches!(v(B::Abs, &[int(-3)]), Value::Integer(Some(3))));
        assert!(matches!(v(B::Abs, &[u(3)]), Value::UnsignedInteger(Some(3))));
        assert!(matches!(v(B::Abs, &[float(-1.5)]), Value::Float(Some(1.5))));
        assert!(matches!(v(B::Abs, &[int(i64::MIN)]), Value::Integer(Some(i64::MIN))), "wraps like `-`");
        assert!(matches!(v(B::Sign, &[int(-9)]), Value::Integer(Some(-1))));
        assert!(matches!(v(B::Sign, &[u(9)]), Value::UnsignedInteger(Some(1))));
        assert!(matches!(v(B::Sign, &[u(0)]), Value::UnsignedInteger(Some(0))));
        assert!(matches!(v(B::Sign, &[float(0.0)]), Value::Float(Some(0.0))));
        assert!(matches!(v(B::Sign, &[float(-0.5)]), Value::Float(Some(-1.0))));

        // `float` wins over `int`, `int` over `uint`.
        assert!(matches!(v(B::Min, &[u(2), u(5)]), Value::UnsignedInteger(Some(2))));
        assert!(matches!(v(B::Min, &[u(2), int(-5)]), Value::Integer(Some(-5))));
        assert!(matches!(v(B::Max, &[u(2), float(0.5)]), Value::Float(Some(2.0))));
        assert!(matches!(v(B::Max, &[int(-2), int(-1)]), Value::Integer(Some(-1))));

        assert!(matches!(v(B::Clamp, &[int(15), u(0), u(10)]), Value::Integer(Some(10))));
        assert!(matches!(v(B::Clamp, &[u(5), u(0), u(10)]), Value::UnsignedInteger(Some(5))));
        assert!(matches!(v(B::Clamp, &[float(-1.0), u(0), u(1)]), Value::Float(Some(0.0))));
        let call = |host: &mut HeadlessHost, args: &[Element]| {
            eval_builtin_function(B::Clamp, args, VmRights::Mod, host)
        };
        assert_eq!(error_name(call(&mut host, &[u(1), u(10), u(0)])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(call(&mut host, &[float(1.0), float(f64::NAN), u(0)])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(call(&mut host, &[s("1"), u(0), u(1)])), errors::ARGUMENT_ERROR);
    }

    #[test]
    fn float_math() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        let mut f = |bytecode, args: &[Element]| match run(&mut host, bytecode, args) {
            Value::Float(Some(v)) => v,
            other => panic!("{bytecode:?} returned {other:?}"),
        };
        let close = |a: f64, b: f64| (a - b).abs() < 1e-12;

        assert_eq!(f(B::Sqrt, &[u(16)]), 4.0);
        assert_eq!(f(B::Pow, &[u(2), int(-1)]), 0.5);
        assert_eq!(f(B::Floor, &[float(-1.5)]), -2.0);
        assert_eq!(f(B::Ceil, &[float(-1.5)]), -1.0);
        assert_eq!(f(B::Round, &[float(2.5)]), 3.0);
        assert_eq!(f(B::Round, &[float(-2.5)]), -3.0);
        assert_eq!(f(B::Lerp, &[u(10), u(20), float(0.25)]), 12.5);
        assert!(close(f(B::Sin, &[float(std::f64::consts::FRAC_PI_2)]), 1.0));
        assert!(close(f(B::Cos, &[u(0)]), 1.0));
        assert!(close(f(B::Tan, &[float(std::f64::consts::FRAC_PI_4)]), 1.0));
        assert!(close(f(B::Atan2, &[u(1), u(0)]), std::f64::consts::FRAC_PI_2));
        assert!(close(f(B::ToRadians, &[u(180)]), std::f64::consts::PI));
        assert!(close(f(B::ToDegrees, &[float(std::f64::consts::PI)]), 180.0));
        assert_eq!(f(B::Distance, &[u(0), u(0), u(3), u(4)]), 5.0);
        assert!(close(f(B::Angle, &[u(0), u(0), u(0), u(1)]), std::f64::consts::FRAC_PI_2));

        let result = eval_builtin_function(B::Sqrt, &[int(-1)], VmRights::Mod, &mut host);
        assert_eq!(error_name(result), errors::NEGATIVE_OPERAND_ERROR);
    }

    #[test]
    fn conversions() {
        assert_eq!(parse_int("42"), Some(42));
        assert_eq!(parse_int("  -42 "), Some(-42));
        assert_eq!(parse_int("+7"), Some(7));
        assert_eq!(parse_int("0xFF"), Some(255));
        assert_eq!(parse_int("-0b101"), Some(-5));
        assert_eq!(parse_int("0o17"), Some(15));
        assert_eq!(parse_int("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(parse_int("9223372036854775808"), None);
        for bad in ["", "-", "0x", "1.5", "12a", "--1", "-+1", "0x-1", "one"] {
            assert_eq!(parse_int(bad), None, "{bad:?}");
        }
        assert_eq!(parse_uint("18446744073709551615"), Some(u64::MAX));
        assert_eq!(parse_uint("0x10"), Some(16));
        assert_eq!(parse_uint("-1"), None);
        assert_eq!(parse_float("1.5"), Some(1.5));
        assert_eq!(parse_float(" -2 "), Some(-2.0));
        assert_eq!(parse_float("3e2"), Some(300.0));
        for bad in ["", "abc", "inf", "NaN", "1e400", "1,5"] {
            assert_eq!(parse_float(bad), None, "{bad:?}");
        }

        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        assert!(matches!(run(&mut host, B::ParseInt, &[s("x")]), Value::Integer(None)));
        assert!(matches!(run(&mut host, B::ParseUint, &[s("8")]), Value::UnsignedInteger(Some(8))));
        assert!(matches!(run(&mut host, B::ParseFloat, &[s("0.5")]), Value::Float(Some(0.5))));
    }

    #[test]
    fn mouse() {
        use BuiltinFunctionBytecode as B;
        use apica_common::constants::mouse_buttons::ApicaMouseButton as M;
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
    fn collisions() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        let mut hit = |bytecode, values: &[f64]| {
            let args: Vec<Element> = values.iter().map(|v| float(*v)).collect();
            match run(&mut host, bytecode, &args) {
                Value::Boolean(Some(b)) => b,
                other => panic!("{other:?}"),
            }
        };
        assert!(hit(B::CheckRectsCollision, &[0.0, 0.0, 10.0, 10.0, 5.0, 5.0, 10.0, 10.0]));
        assert!(!hit(B::CheckRectsCollision, &[0.0, 0.0, 10.0, 10.0, 10.0, 0.0, 10.0, 10.0]), "touching edges");
        assert!(hit(B::CheckRectsCollision, &[-5.0, -5.0, 6.0, 6.0, 0.0, 0.0, 1.0, 1.0]));
        assert!(hit(B::CheckCirclesCollision, &[0.0, 0.0, 5.0, 8.0, 0.0, 4.0]));
        assert!(!hit(B::CheckCirclesCollision, &[0.0, 0.0, 5.0, 10.0, 0.0, 5.0]), "touching circles");
        assert!(hit(B::CheckCircleRectCollision, &[15.0, 5.0, 6.0, 0.0, 0.0, 10.0, 10.0]));
        assert!(!hit(B::CheckCircleRectCollision, &[14.0, 14.0, 5.0, 0.0, 0.0, 10.0, 10.0]), "near the corner");
        assert!(hit(B::CheckCircleRectCollision, &[5.0, 5.0, 1.0, 0.0, 0.0, 10.0, 10.0]), "centre inside");
        assert!(hit(B::IsPointInRect, &[0.0, 0.0, 0.0, 0.0, 10.0, 10.0]));
        assert!(!hit(B::IsPointInRect, &[10.0, 5.0, 0.0, 0.0, 10.0, 10.0]), "the right edge is outside");
        assert!(hit(B::IsPointInCircle, &[3.0, 4.0, 0.0, 0.0, 5.0]));
        assert!(!hit(B::IsPointInCircle, &[3.0, 4.1, 0.0, 0.0, 5.0]));

        let result = eval_builtin_function(
            B::IsPointInRect,
            &[float(0.0), float(0.0), float(0.0), float(0.0), float(-1.0), float(1.0)],
            VmRights::Mod,
            &mut host,
        );
        assert_eq!(error_name(result), errors::ARGUMENT_ERROR);
    }

    fn method(host: &mut HeadlessHost, receiver: Value, method: BuiltinMethodBytecode, args: &[Element]) -> OperationResult {
        eval_builtin_method(&Element::init(receiver), method, args, host)
    }

    fn text_of(result: OperationResult) -> String {
        repr(&result.unwrap())
    }

    #[test]
    fn string_methods() {
        use BuiltinMethodBytecode as M;
        let mut host = HeadlessHost::new();
        let h = &mut host;
        let text = || Value::string("  Héllo, World  ");
        let c = |ch: char| Element::init(Value::Character(Some(ch as u32)));
        assert_eq!(text_of(method(h, text(), M::Trim, &[])), "Héllo, World");
        assert_eq!(text_of(method(h, text(), M::ToUpper, &[])), "  HÉLLO, WORLD  ");
        assert_eq!(text_of(method(h, text(), M::ToLower, &[])), "  héllo, world  ");
        assert_eq!(text_of(method(h, text(), M::Contains, &[s("World")])), "true");
        assert_eq!(text_of(method(h, text(), M::Contains, &[c('z')])), "false");
        assert_eq!(text_of(method(h, Value::string("abc"), M::StartsWith, &[s("ab")])), "true");
        assert_eq!(text_of(method(h, Value::string("abc"), M::EndsWith, &[c('c')])), "true");
        assert_eq!(text_of(method(h, Value::string("a,b,,c"), M::Split, &[c(',')])), "[a, b, , c]");
        assert_eq!(text_of(method(h, Value::string("éa"), M::Split, &[s("")])), "[é, a]");
        assert_eq!(text_of(method(h, Value::string("a-b-c"), M::Replace, &[s("-"), s("+")])), "a+b+c");
        assert_eq!(text_of(method(h, Value::string("héllo"), M::Substring, &[u(1), u(3)])), "él");
        assert_eq!(text_of(method(h, Value::string("héllo"), M::Substring, &[int(-3), u(5)])), "llo");
        assert_eq!(text_of(method(h, Value::string("héllo"), M::IndexOf, &[c('l')])), "2", "a character index");
        assert_eq!(text_of(method(h, Value::string("héllo"), M::IndexOf, &[s("z")])), "null");

        assert_eq!(error_name(method(h, Value::string("abc"), M::Substring, &[u(2), u(1)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
        assert_eq!(error_name(method(h, Value::string("abc"), M::Substring, &[u(0), u(4)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
        assert_eq!(error_name(method(h, Value::string("abc"), M::Replace, &[s(""), s("x")])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(method(h, Value::string("abc"), M::Contains, &[u(1)])), errors::TYPE_ERROR);
        assert_eq!(error_name(method(h, Value::String(None), M::Trim, &[])), errors::NULL_METHOD_ERROR);
        assert_eq!(error_name(method(h, Value::Integer(Some(1)), M::Trim, &[])), errors::METHOD_ERROR);
    }

    #[test]
    fn list_and_dict_methods() {
        use apica_common::bytecodes::TypeBytecode as T;
        use apica_common::values::dict_value::DictValue;
        use BuiltinMethodBytecode as M;
        let mut host = HeadlessHost::new();
        let list = |items: Vec<Value>| {
            Value::List(Box::new(ListValue { items: Some(items), r#type: TypeValue::new(T::Int, false) }))
        };
        let ints = || list(vec![Value::Integer(Some(4)), Value::Integer(Some(7)), Value::Integer(Some(4))]);
        assert_eq!(text_of(method(&mut host, ints(), M::Contains, &[u(7)])), "true");
        assert_eq!(text_of(method(&mut host, ints(), M::Contains, &[int(5)])), "false");
        assert_eq!(text_of(method(&mut host, ints(), M::IndexOf, &[int(4)])), "0");
        assert_eq!(text_of(method(&mut host, ints(), M::IndexOf, &[int(9)])), "null");
        for _ in 0..20 {
            let Value::Integer(Some(v)) = method(&mut host, ints(), M::RandomChoice, &[]).unwrap().value else { panic!() };
            assert!(v == 4 || v == 7);
        }
        assert_eq!(error_name(method(&mut host, list(vec![]), M::RandomChoice, &[])), errors::INDEX_OUT_OF_BOUNDS_ERROR);

        let mut entries = std::collections::HashMap::new();
        for (k, v) in [("b", 2), ("a", 1), ("c", 3)] {
            entries.insert(DictKey::String(k.into()), Value::Integer(Some(v)));
        }
        let dict = || Value::Dict(Box::new(DictValue {
            key_type: TypeValue::new(T::String, false),
            value_type: TypeValue::new(T::Int, false),
            entries: Some(entries.clone()),
        }));
        assert_eq!(text_of(method(&mut host, dict(), M::Keys, &[])), "[a, b, c]", "sorted keys");
        assert_eq!(text_of(method(&mut host, dict(), M::Values, &[])), "[1, 2, 3]", "in the order of the keys");
        assert_eq!(text_of(method(&mut host, dict(), M::HasKey, &[s("b")])), "true");
        assert_eq!(text_of(method(&mut host, dict(), M::HasKey, &[s("z")])), "false");
        assert_eq!(text_of(method(&mut host, dict(), M::HasKey, &[u(1)])), "false", "a key of another type");
        assert_eq!(error_name(method(&mut host, ints(), M::Keys, &[])), errors::METHOD_ERROR);

        // `length` as a property, through `MemberAccess`.
        assert_eq!(repr(&eval_member_access(&Element::init(ints()), "length").unwrap()), "3");
    }

    /// A valid WAV file: `samples` silent 16-bit mono samples at 8 kHz.
    pub(crate) fn wav_bytes(samples: u32) -> Vec<u8> {
        let data_len = samples * 2;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&16000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        wav.resize(wav.len() + data_len as usize, 0);
        wav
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
    fn moving_rectangles() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        let args = |dx: f64, obstacles: &[f64]| [f(0.0), f(0.0), f(8.0), f(8.0), f(dx), f(2.0), floats(obstacles)];
        let Value::Struct(result) = run(&mut host, B::MoveRect, &args(100.0, &[20.0, 0.0, 4.0, 30.0])) else {
            panic!("expected a structure");
        };
        assert_eq!(result.name.as_ref(), "APICA::MoveResult");
        let fields: Vec<String> =
            result.fields.unwrap().into_iter().map(|(name, value)| format!("{name}={}", repr(&Element::init(value)))).collect();
        assert_eq!(fields, ["x=12.0", "y=2.0", "hit_left=false", "hit_right=true", "hit_top=false", "hit_bottom=false"]);
        for bad in [
            args(f64::NAN, &[]),
            args(1.0, &[0.0, 0.0, 1.0]),
            args(1.0, &[0.0, 0.0, -1.0, 1.0]),
            args(1.0, &[0.0, f64::INFINITY, 1.0, 1.0]),
        ] {
            assert_eq!(error_name(call(&mut host, B::MoveRect, &bad)), errors::ARGUMENT_ERROR, "{bad:?}");
        }
    }

    #[test]
    fn sound_pan_music_fade_and_length() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        host.current_app_dir = app_dir_with(&[]);
        std::fs::write(host.current_app_dir.join("a.wav"), wav_bytes(12_000)).unwrap();
        let Value::UnsignedInteger(Some(id)) = run(&mut host, B::LoadSound, &[s("a.wav")]) else {
            panic!("expected a sound");
        };
        host.audio_commands.clear();
        run(&mut host, B::SetSoundPan, &[u(id), f(-0.5)]);
        run(&mut host, B::FadeMusic, &[f(0.25), f(2.0)]);
        assert_eq!(
            host.audio_commands,
            [AudioCommand::SetSoundPan { id, pan: -0.5 }, AudioCommand::FadeMusic { volume: 0.25, seconds: 2.0 }]
        );
        for (bytecode, args) in [
            (B::SetSoundPan, [u(id), f(1.5)]),
            (B::SetSoundPan, [u(id), f(f64::NAN)]),
            (B::SetSoundPan, [u(id + 1), f(0.0)]),
            (B::FadeMusic, [f(1.5), f(1.0)]),
            (B::FadeMusic, [f(1.0), f(-1.0)]),
            (B::FadeMusic, [f(1.0), f(f64::INFINITY)]),
        ] {
            assert_eq!(error_name(call(&mut host, bytecode, &args)), errors::ARGUMENT_ERROR, "{args:?}");
        }

        // The length is known with audio support only, and while there is a music.
        let expected = if cfg!(feature = "gui") { Some(1.5) } else { None };
        let length = |host: &mut HeadlessHost| match run(host, B::GetMusicLength, &[]) {
            Value::Float(length) => length,
            other => panic!("{other:?}"),
        };
        assert_eq!(length(&mut host), None);
        run(&mut host, B::PlayMusic, &[u(id), Element::init(Value::Boolean(Some(false))), f(1.0)]);
        assert_eq!(length(&mut host), expected);
        let status = host.audio_status.clone();
        let state = host.take_app_state();
        assert_eq!(length(&mut host), None);
        host.restore_app_state(state);
        host.audio_status = status;
        assert_eq!(length(&mut host), expected, "a resumed application gets its music back");
        run(&mut host, B::StopMusic, &[]);
        assert_eq!(length(&mut host), None);
    }

    #[test]
    fn renaming_and_copying_files() {
        use BuiltinFunctionBytecode as B;
        let root = app_dir_with(&[("secret.txt", "outside")]);
        let app = root.join("GAME");
        std::fs::create_dir_all(app.join("assets/ui")).unwrap();
        std::fs::create_dir_all(app.join("old")).unwrap();
        for (name, content) in [("GAME.apb", "code"), ("assets/ui/icon.png", "icon"), ("old/a.apb", "x"), ("save.txt", "héros")] {
            std::fs::write(app.join(name), content).unwrap();
        }
        let mut host = HeadlessHost::new();
        host.current_app_dir = app.clone();
        host.app_icon = Some("assets/ui/icon.png".to_string());
        let host = &mut host;
        let call = |host: &mut HeadlessHost, f, args: &[&str]| {
            let args: Vec<Element> = args.iter().map(|a| s(a)).collect();
            eval_builtin_function(f, &args, VmRights::App, host)
        };
        let read = |name: &str| std::fs::read_to_string(app.join(name)).ok();

        // Bytes, not characters.
        assert_eq!(call(host, B::GetFileSize, &["save.txt"]).unwrap().value, Value::UnsignedInteger(Some(6)));
        call(host, B::CopyFile, &["save.txt", "backups/1.txt"]).unwrap();
        assert_eq!((read("save.txt").as_deref(), read("backups/1.txt").as_deref()), (Some("héros"), Some("héros")));
        // Both replace an existing file.
        std::fs::write(app.join("new.txt"), "new").unwrap();
        call(host, B::CopyFile, &["new.txt", "backups/1.txt"]).unwrap();
        call(host, B::RenameFile, &["new.txt", "save.txt"]).unwrap();
        assert_eq!((read("save.txt").as_deref(), read("backups/1.txt").as_deref(), read("new.txt")), (Some("new"), Some("new"), None));
        // The protected files can be read, so copied.
        call(host, B::CopyFile, &["GAME.apb", "code.txt"]).unwrap();
        // Directories move too.
        call(host, B::RenameFile, &["backups", "deep/archive"]).unwrap();
        assert_eq!(read("deep/archive/1.txt").as_deref(), Some("new"));
        for (path, expected) in [("deep", true), ("", true), ("save.txt", false), ("backups", false)] {
            assert_eq!(call(host, B::DirectoryExists, &[path]).unwrap().value, Value::Boolean(Some(expected)), "{path}");
        }

        let mut refused: Vec<(B, Vec<&str>)> = vec![
            (B::GetFileSize, vec!["deep"]),
            (B::GetFileSize, vec!["missing"]),
            (B::GetFileSize, vec!["../secret.txt"]),
            (B::DirectoryExists, vec![".."]),
            // Out of the application, from or to.
            (B::CopyFile, vec!["../secret.txt", "in.txt"]),
            (B::CopyFile, vec!["save.txt", "../out.txt"]),
            (B::CopyFile, vec!["/etc/hostname", "in.txt"]),
            (B::RenameFile, vec!["../secret.txt", "in.txt"]),
            (B::RenameFile, vec!["save.txt", "../out.txt"]),
            (B::RenameFile, vec!["save.txt", "deep/../../out.txt"]),
            // Protected files, or directories holding some.
            (B::RenameFile, vec!["GAME.apb", "x.txt"]),
            (B::RenameFile, vec!["save.txt", "GAME.apb"]),
            (B::RenameFile, vec!["save.txt", "GAME.APB."]),
            (B::CopyFile, vec!["save.txt", "other.apd"]),
            (B::CopyFile, vec!["save.txt", "assets/ui/icon.png"]),
            (B::RenameFile, vec!["assets/ui/icon.png", "x.png"]),
            (B::RenameFile, vec!["assets", "x"]),
            (B::RenameFile, vec!["old", "x"]),
            (B::RenameFile, vec![".", "x"]),
            // What cannot be done.
            (B::CopyFile, vec!["save.txt", "save.txt"]),
            (B::CopyFile, vec!["save.txt", "./save.txt"]),
            (B::CopyFile, vec!["deep", "x"]),
            (B::CopyFile, vec!["save.txt", "deep"]),
            (B::RenameFile, vec!["save.txt", "deep"]),
            (B::RenameFile, vec!["deep", "save.txt"]),
            (B::RenameFile, vec!["deep", "deep/inside"]),
            (B::RenameFile, vec!["missing", "x"]),
        ];
        // A link to the outside does not help.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, app.join("link")).unwrap();
            refused.push((B::CopyFile, vec!["link/secret.txt", "in.txt"]));
            refused.push((B::RenameFile, vec!["save.txt", "link/out.txt"]));
            refused.push((B::DirectoryExists, vec!["link"]));
        }
        for (f, args) in refused {
            assert_eq!(error_name(call(host, f, &args)), errors::FILE_ERROR, "{f:?} {args:?}");
        }
        assert_eq!((read("save.txt").as_deref(), read("GAME.apb").as_deref()), (Some("new"), Some("code")));
        assert!(app.join("assets/ui/icon.png").is_file() && app.join("old/a.apb").is_file() && app.join("deep").is_dir());
        assert_eq!(std::fs::read_to_string(root.join("secret.txt")).unwrap(), "outside");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2, "nothing was written outside");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn uninstalling_applications() {
        use BuiltinFunctionBytecode as B;
        let apps = app_dir_with(&[]);
        for name in ["GAME", "PAUSED", DEFAULT_MENU_APP] {
            std::fs::create_dir_all(apps.join(name)).unwrap();
            std::fs::write(apps.join(name).join(format!("{name}.apb")), "").unwrap();
        }
        let mut host = HeadlessHost::new();
        host.apps_dir = apps.clone();
        host.app_name = DEFAULT_MENU_APP.to_string();
        host.paused_apps = vec!["PAUSED".to_string()];
        let call = |host: &mut HeadlessHost, name: &str, rights| eval_builtin_function(B::UninstallApp, &[s(name)], rights, host);
        for rights in [VmRights::Mod, VmRights::App] {
            assert_eq!(error_name(call(&mut host, "GAME", rights)), errors::PERMISSION_DENIED_ERROR);
        }
        for refused in [DEFAULT_MENU_APP, "PAUSED", "NOWHERE", "../apps", ""] {
            assert_eq!(error_name(call(&mut host, refused, VmRights::Menu)), errors::APP_UNINSTALL_ERROR, "{refused}");
        }
        assert!(apps.join("GAME").is_dir() && apps.join("PAUSED").is_dir() && apps.join(DEFAULT_MENU_APP).is_dir());
        call(&mut host, "GAME", VmRights::Menu).unwrap();
        assert!(!apps.join("GAME").exists() && apps.join("PAUSED").is_dir());
        std::fs::remove_dir_all(apps).unwrap();
    }

    #[test]
    fn application_name_and_version() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        host.app_name = "GAME".to_string();
        host.app_version = "1.2".to_string();
        let name = |host: &mut HeadlessHost| eval_builtin_function(B::GetAppName, &[], VmRights::Mod, host).unwrap().value;
        let version = |host: &mut HeadlessHost| eval_builtin_function(B::GetOwnVersion, &[], VmRights::Mod, host).unwrap().value;
        assert_eq!((name(&mut host), version(&mut host)), (Value::string("GAME"), Value::string("1.2")));
        // Each application has its own, back with it.
        let state = host.take_app_state();
        host.app_name = "OTHER".to_string();
        assert_eq!((name(&mut host), version(&mut host)), (Value::string("OTHER"), Value::string("")));
        host.release_app_resources();
        host.restore_app_state(state);
        assert_eq!((name(&mut host), version(&mut host)), (Value::string("GAME"), Value::string("1.2")));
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
        use apica_common::constants::blend_mode::ApicaBlendMode;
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
    fn application_files() {
        use apica_common::constants::file_mode::ApicaFileMode as Mode;
        use BuiltinFunctionBytecode as B;
        let dir = app_dir_with(&[("GAME.apb", "bytecode"), ("icon.png", "icon")]);
        let mut host = HeadlessHost::new();
        host.current_app_dir = dir.clone();
        host.app_icon = Some("icon.png".to_string());
        let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
            eval_builtin_function(bytecode, args, VmRights::App, host)
        };
        let open = |host: &mut HeadlessHost, path: &str, mode: Mode| {
            call(host, B::OpenFile, &[s(path), u(mode as u64)])
        };
        let id = |result: OperationResult| match result.unwrap().value {
            Value::UnsignedInteger(Some(id)) => u(id),
            other => panic!("a file id, got {other:?}"),
        };
        let text = |result: OperationResult| match result.unwrap().value {
            Value::String(text) => text.map(|t| t.to_string()),
            other => panic!("a string, got {other:?}"),
        };

        // Writing creates the missing directories.
        let f = id(open(&mut host, "saves/slot1.txt", Mode::Overwrite));
        call(&mut host, B::WriteLine, &[f.clone(), s("score=12")]).unwrap();
        call(&mut host, B::WriteFile, &[f.clone(), s("name=Ada")]).unwrap();
        assert_eq!(error_name(call(&mut host, B::ReadLine, std::slice::from_ref(&f))), errors::FILE_ERROR);
        call(&mut host, B::CloseFile, std::slice::from_ref(&f)).unwrap();
        assert_eq!(error_name(call(&mut host, B::CloseFile, std::slice::from_ref(&f))), errors::FILE_ERROR, "already closed");
        assert_eq!(error_name(call(&mut host, B::WriteFile, &[f, s("x")])), errors::FILE_ERROR);
        assert_eq!(std::fs::read_to_string(dir.join("saves/slot1.txt")).unwrap(), "score=12\nname=Ada");

        let f = id(open(&mut host, "saves/slot1.txt", Mode::Read));
        assert_eq!(text(call(&mut host, B::ReadLine, std::slice::from_ref(&f))).as_deref(), Some("score=12"));
        assert_eq!(text(call(&mut host, B::ReadFile, std::slice::from_ref(&f))).as_deref(), Some("name=Ada"));
        assert_eq!(text(call(&mut host, B::ReadLine, std::slice::from_ref(&f))), None, "end of the file");
        assert_eq!(error_name(call(&mut host, B::WriteFile, &[f, s("x")])), errors::FILE_ERROR);

        let f = id(open(&mut host, "saves/slot1.txt", Mode::Append));
        call(&mut host, B::WriteLine, &[f, s("")]).unwrap();
        assert!(std::fs::read_to_string(dir.join("saves/slot1.txt")).unwrap().ends_with("Ada\n"));
        assert_eq!(error_name(open(&mut host, "saves/slot1.txt", Mode::CreateNew)), errors::FILE_ERROR);
        assert_eq!(error_name(open(&mut host, "missing.txt", Mode::Read)), errors::FILE_ERROR);
        assert_eq!(error_name(call(&mut host, B::OpenFile, &[s("a.txt"), u(9)])), errors::FILE_ERROR);

        assert!(matches!(call(&mut host, B::FileExists, &[s("saves/slot1.txt")]).unwrap().value, Value::Boolean(Some(true))));
        assert!(matches!(call(&mut host, B::FileExists, &[s("saves/slot2.txt")]).unwrap().value, Value::Boolean(Some(false))));
        call(&mut host, B::CreateDirectory, &[s("saves/old/deep")]).unwrap();
        assert_eq!(text_of(call(&mut host, B::ListFiles, &[s("saves")])), "[old/, slot1.txt]");
        assert_eq!(text_of(call(&mut host, B::ListFiles, &[s("")])), "[GAME.apb, icon.png, saves/]");
        call(&mut host, B::DeleteFile, &[s("saves/old/deep")]).unwrap();
        assert_eq!(error_name(call(&mut host, B::DeleteFile, &[s("saves")])), errors::FILE_ERROR, "not empty");
        call(&mut host, B::DeleteFile, &[s("saves/slot1.txt")]).unwrap();

        // Nothing leaves the application directory, and its own files are protected.
        for path in ["../x.txt", "/tmp/x.txt", "a/../../x.txt", "C:/x.txt"] {
            assert_eq!(error_name(open(&mut host, path, Mode::Overwrite)), errors::FILE_ERROR, "{path}");
            assert_eq!(error_name(call(&mut host, B::FileExists, &[s(path)])), errors::FILE_ERROR, "{path}");
        }
        for path in ["GAME.apb", "copy.APD", "./icon.png"] {
            assert_eq!(error_name(open(&mut host, path, Mode::ReadWrite)), errors::FILE_ERROR, "{path}");
            assert_eq!(error_name(call(&mut host, B::DeleteFile, &[s(path)])), errors::FILE_ERROR, "{path}");
        }
        let f = id(open(&mut host, "GAME.apb", Mode::Read));
        assert_eq!(text(call(&mut host, B::ReadFile, &[f])).as_deref(), Some("bytecode"), "protected files can be read");

        // A paused application keeps its files; a closed one loses them.
        let f = id(open(&mut host, "notes.txt", Mode::Overwrite));
        let state = host.take_app_state();
        assert!(host.app_icon.is_none());
        assert_eq!(error_name(call(&mut host, B::WriteFile, &[f.clone(), s("x")])), errors::FILE_ERROR, "not the child's");
        host.restore_app_state(state);
        call(&mut host, B::WriteFile, &[f.clone(), s("back")]).unwrap();
        assert_eq!(host.app_icon.as_deref(), Some("icon.png"));
        host.release_app_resources();
        assert!(host.files.open.is_empty() && host.app_icon.is_none());
        assert_eq!(std::fs::read_to_string(dir.join("notes.txt")).unwrap(), "back");

        let _ = std::fs::remove_dir_all(dir);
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

    fn f(v: f64) -> Element {
        Element::init(Value::Float(Some(v)))
    }

    fn floats(values: &[f64]) -> Element {
        Element::init(Value::List(Box::new(ListValue {
            items: Some(values.iter().map(|&v| Value::Float(Some(v))).collect()),
            r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Float, false),
        })))
    }

    fn call(host: &mut HeadlessHost, bytecode: BuiltinFunctionBytecode, args: &[Element]) -> OperationResult {
        eval_builtin_function(bytecode, args, VmRights::App, host)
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
    fn typed_text_gamepads_and_window() {
        use BuiltinFunctionBytecode as B;
        use apica_common::constants::gamepad::{ApicaGamepadAxis as Axis, ApicaGamepadButton as Button};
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

    #[test]
    fn sound_status_and_colour_channels() {
        use BuiltinFunctionBytecode as B;
        let dir = app_dir_with(&[]);
        std::fs::write(dir.join("jump.wav"), wav_bytes(800)).unwrap();
        let mut host = HeadlessHost::new();
        host.current_app_dir = dir.clone();
        let sound = call(&mut host, B::LoadSound, &[s("jump.wav")]).unwrap();
        call(&mut host, B::PlaySound, &[sound.clone(), f(1.0)]).unwrap();
        assert_eq!(call(&mut host, B::IsSoundPlaying, std::slice::from_ref(&sound)).unwrap().value, Value::Boolean(Some(true)));
        call(&mut host, B::SetSoundPitch, &[sound.clone(), f(1.5)]).unwrap();
        call(&mut host, B::StopSound, std::slice::from_ref(&sound)).unwrap();
        assert_eq!(call(&mut host, B::IsSoundPlaying, std::slice::from_ref(&sound)).unwrap().value, Value::Boolean(Some(false)));
        assert_eq!(error_name(call(&mut host, B::SetSoundPitch, &[sound.clone(), f(0.0)])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(call(&mut host, B::StopSound, &[u(999)])), errors::ARGUMENT_ERROR);

        assert_eq!(call(&mut host, B::IsMusicPlaying, &[]).unwrap().value, Value::Boolean(Some(false)));
        call(&mut host, B::PlayMusic, &[sound.clone(), Element::init(Value::Boolean(Some(true))), f(1.0)]).unwrap();
        call(&mut host, B::SeekMusic, &[f(2.5)]).unwrap();
        assert_eq!(call(&mut host, B::IsMusicPlaying, &[]).unwrap().value, Value::Boolean(Some(true)));
        assert_eq!(call(&mut host, B::GetMusicPosition, &[]).unwrap().value, Value::Float(Some(2.5)));
        call(&mut host, B::PauseMusic, &[]).unwrap();
        assert_eq!(call(&mut host, B::IsMusicPlaying, &[]).unwrap().value, Value::Boolean(Some(false)));
        call(&mut host, B::ResumeMusic, &[]).unwrap();
        assert_eq!(call(&mut host, B::IsMusicPlaying, &[]).unwrap().value, Value::Boolean(Some(true)));
        assert_eq!(error_name(call(&mut host, B::SeekMusic, &[f(-1.0)])), errors::ARGUMENT_ERROR);
        assert!(host.audio_commands.contains(&crate::host::types::AudioCommand::SeekMusic(2.5)));
        std::fs::remove_dir_all(dir).unwrap();

        let color = u(0x80FF_8000);
        let channel = |host: &mut HeadlessHost, b| call(host, b, std::slice::from_ref(&color)).unwrap().value;
        assert_eq!(channel(&mut host, B::GetColorRed), Value::UnsignedInteger(Some(0xFF)));
        assert_eq!(channel(&mut host, B::GetColorGreen), Value::UnsignedInteger(Some(0x80)));
        assert_eq!(channel(&mut host, B::GetColorBlue), Value::UnsignedInteger(Some(0)));
        assert_eq!(channel(&mut host, B::GetColorAlpha), Value::UnsignedInteger(Some(0x80)));
        assert_eq!(call(&mut host, B::InvertColor, std::slice::from_ref(&color)).unwrap().value, Value::UnsignedInteger(Some(0x8000_7FFF)));
        assert_eq!(call(&mut host, B::LightenColor, &[u(0xFF00_0000), f(0.5)]).unwrap().value, Value::UnsignedInteger(Some(0xFF80_8080)));
        assert_eq!(call(&mut host, B::DarkenColor, &[u(0xFFFF_FFFF), f(1.0)]).unwrap().value, Value::UnsignedInteger(Some(0xFF00_0000)));
        assert_eq!(error_name(call(&mut host, B::DarkenColor, &[color, f(2.0)])), errors::ARGUMENT_ERROR);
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
    fn maths_text_and_time() {
        use BuiltinFunctionBytecode as B;
        use BuiltinMethodBytecode as M;
        let mut host = HeadlessHost::new();
        let value = |host: &mut HeadlessHost, b, args: &[Element]| call(host, b, args).unwrap().value;
        assert_eq!(value(&mut host, B::SmoothStep, &[f(0.0), f(1.0), f(0.5)]), Value::Float(Some(0.5)));
        assert_eq!(value(&mut host, B::SmoothStep, &[f(0.0), f(1.0), f(2.0)]), Value::Float(Some(1.0)));
        assert_eq!(value(&mut host, B::SmoothStep, &[f(1.0), f(1.0), f(0.0)]), Value::Float(Some(0.0)));
        assert_eq!(value(&mut host, B::Fract, &[f(-1.25)]), Value::Float(Some(0.75)));
        assert_eq!(value(&mut host, B::Hypot, &[f(3.0), f(4.0)]), Value::Float(Some(5.0)));
        assert_eq!(value(&mut host, B::Remap, &[f(5.0), f(0.0), f(10.0), f(100.0), f(200.0)]), Value::Float(Some(150.0)));
        assert_eq!(error_name(call(&mut host, B::Remap, &[f(5.0), f(1.0), f(1.0), f(0.0), f(1.0)])), errors::ARGUMENT_ERROR);
        assert_eq!(value(&mut host, B::FormatFloat, &[f(1.23456), u(2)]), Value::string("1.23"));
        assert_eq!(value(&mut host, B::FormatFloat, &[f(2.5), u(0)]), Value::string("2"));
        assert_eq!(error_name(call(&mut host, B::FormatFloat, &[f(1.0), u(21)])), errors::ARGUMENT_ERROR);
        let Value::UnsignedInteger(Some(now)) = value(&mut host, B::GetActualTimestamp, &[]) else { panic!("a timestamp") };
        assert!(now > 1_700_000_000);

        assert_eq!(method(&mut host, Value::string(" -12 "), M::ToInt, &[]).unwrap().value, Value::Integer(Some(-12)));
        assert_eq!(method(&mut host, Value::string("-12"), M::ToUint, &[]).unwrap().value, Value::UnsignedInteger(None));
        assert_eq!(method(&mut host, Value::string("1.5"), M::ToFloat, &[]).unwrap().value, Value::Float(Some(1.5)));
        assert_eq!(method(&mut host, Value::string("abc"), M::ToInt, &[]).unwrap().value, Value::Integer(None));
    }

    #[test]
    fn serialized_values() {
        use BuiltinMethodBytecode as M;
        let mut host = HeadlessHost::new();
        let h = &mut host;
        let list = Value::List(Box::new(ListValue {
            items: Some(vec![Value::Integer(Some(1)), Value::Integer(Some(-2))]),
            r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, false),
        }));
        let text = method(h, list.clone(), M::Serialize, &[]).unwrap().value;
        assert_eq!(text, Value::string("list<int!>[1, -2]"));
        assert_eq!(method(h, text, M::Deserialize, &[]).unwrap().value, list);
        assert_eq!(text_of(method(h, Value::UnsignedInteger(None), M::Serialize, &[])), "null<uint>");
        assert_eq!(error_name(method(h, Value::string("list<int!>[1"), M::Deserialize, &[])), errors::SERIALIZATION_ERROR);
        assert_eq!(error_name(method(h, Value::String(None), M::Deserialize, &[])), errors::NULL_METHOD_ERROR);
        assert_eq!(error_name(method(h, Value::Integer(Some(1)), M::Deserialize, &[])), errors::METHOD_ERROR);
        let ty = Value::Type(Box::new(TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, false)));
        assert_eq!(error_name(method(h, ty, M::Serialize, &[])), errors::SERIALIZATION_ERROR);
    }

    #[test]
    fn text_methods() {
        use BuiltinMethodBytecode as M;
        let mut host = HeadlessHost::new();
        let h = &mut host;
        let el = Element::init;
        let s = Value::string;
        let int = |i: i64| el(Value::Integer(Some(i)));
        let call = |h: &mut HeadlessHost, text: &str, m, args: &[Element]| method(h, Value::string(text), m, args);
        assert_eq!(text_of(call(h, "ab", M::Repeat, &[int(3)])), "ababab");
        assert_eq!(text_of(call(h, "ab", M::Repeat, &[int(0)])), "");
        assert_eq!(error_name(call(h, "ab", M::Repeat, &[int(-1)])), errors::ARGUMENT_ERROR);
        assert_eq!(error_name(call(h, "ab", M::Repeat, &[int(i64::MAX)])), errors::ARGUMENT_ERROR);
        assert_eq!(text_of(call(h, "7", M::PadLeft, &[int(3), el(Value::Character(Some('0' as u32)))])), "007");
        assert_eq!(text_of(call(h, "été", M::PadRight, &[int(5), el(s("."))])), "été..");
        assert_eq!(text_of(call(h, "long", M::PadLeft, &[int(2), el(s(" "))])), "long");
        assert_eq!(error_name(call(h, "x", M::PadLeft, &[int(3), el(s("ab"))])), errors::ARGUMENT_ERROR);
        assert_eq!(method(h, s("héllo"), M::CharAt, &[int(1)]).unwrap().value, Value::Character(Some('é' as u32)));
        assert_eq!(method(h, s("héllo"), M::CharAt, &[int(-1)]).unwrap().value, Value::Character(Some('o' as u32)));
        assert_eq!(error_name(call(h, "abc", M::CharAt, &[int(3)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
        assert_eq!(error_name(call(h, "", M::CharAt, &[int(0)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
        let chars = method(h, s("aé"), M::Chars, &[]).unwrap();
        assert_eq!(apica_common::operations::repr(&chars), "[a, é]");
        assert_eq!(method(h, s("banana"), M::Count, &[el(s("an"))]).unwrap().value, Value::UnsignedInteger(Some(2)));
        assert_eq!(error_name(call(h, "a", M::Count, &[el(s(""))])), errors::ARGUMENT_ERROR);
        assert_eq!(method(h, s("éabab"), M::LastIndexOf, &[el(s("ab"))]).unwrap().value, Value::UnsignedInteger(Some(3)));
        assert_eq!(method(h, s("abc"), M::LastIndexOf, &[el(s("z"))]).unwrap().value, Value::UnsignedInteger(None));
        assert_eq!(method(h, s("0123"), M::IsDigit, &[]).unwrap().value, Value::Boolean(Some(true)));
        assert_eq!(method(h, s(""), M::IsDigit, &[]).unwrap().value, Value::Boolean(Some(false)));
        assert_eq!(method(h, s("Été"), M::IsAlpha, &[]).unwrap().value, Value::Boolean(Some(true)));
        assert_eq!(method(h, Value::Character(Some(' ' as u32)), M::IsWhitespace, &[]).unwrap().value, Value::Boolean(Some(true)));
        assert_eq!(method(h, Value::Character(Some('x' as u32)), M::IsDigit, &[]).unwrap().value, Value::Boolean(Some(false)));
        assert_eq!(error_name(method(h, Value::Character(None), M::IsAlpha, &[])), errors::NULL_METHOD_ERROR);
        assert_eq!(text_of(call(h, "  a  ", M::TrimStart, &[])), "a  ");
        assert_eq!(text_of(call(h, "  a  ", M::TrimEnd, &[])), "  a");

        let list = Value::List(Box::new(ListValue {
            items: Some(vec![Value::Integer(Some(1)), Value::Integer(None), Value::Integer(Some(3))]),
            r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, true),
        }));
        assert_eq!(text_of(method(h, list, M::Join, &[el(s(", "))])), "1, null, 3");
        let words = string_list(vec![s("a"), s("b")]);
        assert_eq!(text_of(method(h, words, M::Join, &[el(Value::Character(Some('-' as u32)))])), "a-b");
    }

    #[test]
    fn list_and_dict_reading_methods() {
        use apica_common::bytecodes::TypeBytecode as T;
        use BuiltinMethodBytecode as M;
        let mut host = HeadlessHost::new();
        let h = &mut host;
        let el = Element::init;
        let int = |i: i64| el(Value::Integer(Some(i)));
        let list_of = |items: Vec<Value>, kind| {
            Value::List(Box::new(ListValue { items: Some(items), r#type: TypeValue::new(kind, false) }))
        };
        let ints = |values: &[i64]| list_of(values.iter().map(|&i| Value::Integer(Some(i))).collect(), T::Int);
        let repr = |result: OperationResult| apica_common::operations::repr(&result.unwrap());

        let l = ints(&[4, 1, 3, 1]);
        assert_eq!(repr(method(h, l.clone(), M::Slice, &[int(1), int(3)])), "[1, 3]");
        assert_eq!(repr(method(h, l.clone(), M::Slice, &[int(-2), int(4)])), "[3, 1]");
        assert_eq!(repr(method(h, l.clone(), M::Slice, &[int(2), int(2)])), "[]");
        assert_eq!(error_name(method(h, l.clone(), M::Slice, &[int(3), int(1)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
        assert_eq!(error_name(method(h, l.clone(), M::Slice, &[int(0), int(5)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
        assert_eq!(method(h, l.clone(), M::First, &[]).unwrap().value, Value::Integer(Some(4)));
        assert_eq!(method(h, l.clone(), M::Last, &[]).unwrap().value, Value::Integer(Some(1)));
        assert_eq!(method(h, l.clone(), M::Min, &[]).unwrap().value, Value::Integer(Some(1)));
        assert_eq!(method(h, l.clone(), M::Max, &[]).unwrap().value, Value::Integer(Some(4)));
        assert_eq!(method(h, l.clone(), M::Sum, &[]).unwrap().value, Value::Integer(Some(9)));
        assert_eq!(method(h, l.clone(), M::Count, &[int(1)]).unwrap().value, Value::UnsignedInteger(Some(2)));
        assert_eq!(method(h, l.clone(), M::LastIndexOf, &[int(1)]).unwrap().value, Value::UnsignedInteger(Some(3)));
        let empty = ints(&[]);
        assert_eq!(method(h, empty.clone(), M::First, &[]).unwrap().value, Value::Integer(None));
        assert_eq!(method(h, empty.clone(), M::Max, &[]).unwrap().value, Value::Integer(None));
        assert_eq!(method(h, empty, M::Sum, &[]).unwrap().value, Value::Integer(Some(0)));
        let floats = list_of(vec![Value::Float(Some(0.5)), Value::Float(Some(1.25))], T::Float);
        assert_eq!(method(h, floats, M::Sum, &[]).unwrap().value, Value::Float(Some(1.75)));
        // Like `+`, integers wrap around.
        assert_eq!(method(h, ints(&[i64::MAX, 1]), M::Sum, &[]).unwrap().value, Value::Integer(Some(i64::MIN)));
        let words = string_list(vec![Value::string("pear"), Value::string("apple")]);
        assert_eq!(method(h, words.clone(), M::Min, &[]).unwrap().value, Value::string("apple"));
        assert_eq!(error_name(method(h, words, M::Sum, &[])), errors::METHOD_ERROR);
        let mixed = list_of(vec![Value::Integer(Some(1)), Value::string("x")], T::Any);
        assert_eq!(error_name(method(h, mixed, M::Max, &[])), errors::TYPE_ERROR);

        let mut entries = std::collections::HashMap::new();
        entries.insert(DictKey::String("a".into()), Value::Integer(Some(1)));
        let dict = Value::Dict(Box::new(apica_common::values::dict_value::DictValue {
            key_type: TypeValue::new(T::String, false),
            value_type: TypeValue::new(T::Int, false),
            entries: Some(entries),
        }));
        assert_eq!(method(h, dict.clone(), M::Get, &[el(Value::string("a")), int(0)]).unwrap().value, Value::Integer(Some(1)));
        assert_eq!(method(h, dict.clone(), M::Get, &[el(Value::string("z")), int(0)]).unwrap().value, Value::Integer(Some(0)));
        assert_eq!(error_name(method(h, dict, M::Get, &[el(Value::string("z")), el(Value::string("x"))])), errors::TYPE_ERROR);
    }

    #[test]
    fn sounds_and_music() {
        use crate::host::types::AudioCommand as A;
        use BuiltinFunctionBytecode as B;
        let dir = app_dir_with(&[("broken.wav", "not a sound")]);
        std::fs::write(dir.join("jump.wav"), wav_bytes(800)).unwrap();
        let mut host = HeadlessHost::new();
        host.current_app_dir = dir.clone();
        let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
            eval_builtin_function(bytecode, args, VmRights::App, host)
        };

        let Value::UnsignedInteger(Some(jump)) = call(&mut host, B::LoadSound, &[s("jump.wav")]).unwrap().value else {
            panic!("a sound id");
        };
        assert!(matches!(host.audio_commands.last(), Some(A::LoadSound { id, data }) if *id == jump && data.len() == 44 + 1600));
        // Without audio output (no `gui` feature), the content of the file is not checked.
        let refused: &[&str] = if cfg!(feature = "gui") {
            &["missing.wav", "../jump.wav", "broken.wav"]
        } else {
            &["missing.wav", "../jump.wav"]
        };
        for path in refused {
            assert_eq!(error_name(call(&mut host, B::LoadSound, &[s(path)])), errors::ARGUMENT_ERROR, "{path}");
        }

        host.audio_commands.clear();
        call(&mut host, B::PlaySound, &[u(jump), float(0.5)]).unwrap();
        call(&mut host, B::PlayMusic, &[u(jump), Element::init(Value::Boolean(Some(true))), u(1)]).unwrap();
        call(&mut host, B::PauseMusic, &[]).unwrap();
        call(&mut host, B::ResumeMusic, &[]).unwrap();
        call(&mut host, B::SetMusicVolume, &[float(0.25)]).unwrap();
        call(&mut host, B::SetMasterVolume, &[float(0.5)]).unwrap();
        call(&mut host, B::StopMusic, &[]).unwrap();
        assert_eq!(
            host.audio_commands,
            [
                A::PlaySound { id: jump, volume: 0.5, pitch: None, pan: None },
                A::PlayMusic { id: jump, looping: true, volume: 1.0 },
                A::PauseMusic,
                A::ResumeMusic,
                A::SetMusicVolume(0.25),
                A::SetMasterVolume(0.5),
                A::StopMusic,
            ]
        );
        assert_eq!(call(&mut host, B::GetMasterVolume, &[]).unwrap().value, Value::Float(Some(0.5)));

        // Volumes go from 0 to 1, and only loaded sounds play.
        for (bytecode, args) in [
            (B::PlaySound, vec![u(jump), float(1.5)]),
            (B::PlaySound, vec![u(jump), int(-1)]),
            (B::SetMasterVolume, vec![float(f64::NAN)]),
            (B::SetMusicVolume, vec![u(2)]),
            (B::PlaySound, vec![u(jump + 100), u(1)]),
            (B::PlayMusic, vec![u(jump + 100), Element::init(Value::Boolean(Some(false))), u(1)]),
        ] {
            assert_eq!(error_name(call(&mut host, bytecode, &args)), errors::ARGUMENT_ERROR, "{bytecode:?} {args:?}");
        }

        // A paused application keeps its sounds and its volume; its music waits.
        host.audio_commands.clear();
        let state = host.take_app_state();
        assert_eq!(host.audio_commands, [A::SuspendApp]);
        assert_eq!(host.get_master_volume(), 1.0, "the next application starts at full volume");
        assert_eq!(error_name(call(&mut host, B::PlaySound, &[u(jump), u(1)])), errors::ARGUMENT_ERROR, "not its sound");
        host.audio_commands.clear();
        host.release_app_resources();
        host.restore_app_state(state);
        assert_eq!(host.audio_commands, [A::StopMusic, A::ResumeApp]);
        assert_eq!(host.get_master_volume(), 0.5);
        assert!(call(&mut host, B::PlaySound, &[u(jump), u(1)]).is_ok());

        // Closing unloads every sound.
        host.audio_commands.clear();
        host.release_app_resources();
        assert_eq!(host.audio_commands, [A::StopMusic, A::UnloadSound { id: jump }]);
        assert_eq!(host.get_master_volume(), 1.0);
        let _ = std::fs::remove_dir_all(dir);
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
    fn animation_and_maths_utilities() {
        use BuiltinFunctionBytecode as B;
        let mut host = HeadlessHost::new();
        let f = |host: &mut HeadlessHost, bytecode, args: &[Element]| match run(host, bytecode, args) {
            Value::Float(Some(v)) => v,
            other => panic!("{other:?}"),
        };
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        for bytecode in [B::EaseIn, B::EaseOut, B::EaseInOut] {
            assert_eq!(f(&mut host, bytecode, &[u(0)]), 0.0);
            assert_eq!(f(&mut host, bytecode, &[u(1)]), 1.0);
            assert_eq!(f(&mut host, bytecode, &[u(2)]), 1.0, "t is clamped");
        }
        assert!(close(f(&mut host, B::EaseIn, &[float(0.5)]), 0.125));
        assert!(close(f(&mut host, B::EaseOut, &[float(0.5)]), 0.875));
        assert!(close(f(&mut host, B::EaseInOut, &[float(0.5)]), 0.5));
        assert!(close(f(&mut host, B::EaseInOut, &[float(0.25)]), 0.0625));

        // Wrap keeps the type of its arguments, like Clamp.
        assert_eq!(run(&mut host, B::Wrap, &[int(-1), u(0), u(5)]), Value::Integer(Some(4)));
        assert_eq!(run(&mut host, B::Wrap, &[u(12), u(10), u(13)]), Value::UnsignedInteger(Some(12)));
        assert_eq!(run(&mut host, B::Wrap, &[u(2), u(10), u(13)]), Value::UnsignedInteger(Some(11)));
        assert_eq!(run(&mut host, B::Wrap, &[int(i64::MAX), int(i64::MIN), int(i64::MAX)]), Value::Integer(Some(i64::MIN)));
        assert_eq!(run(&mut host, B::Wrap, &[float(370.0), u(0), u(360)]), Value::Float(Some(10.0)));
        assert_eq!(run(&mut host, B::Wrap, &[float(-0.5), u(0), u(1)]), Value::Float(Some(0.5)));
        assert_eq!(run(&mut host, B::Wrap, &[float(-1e-20), u(0), u(1)]), Value::Float(Some(0.0)), "never max");

        assert_eq!(f(&mut host, B::MoveTowards, &[u(0), u(10), u(3)]), 3.0);
        assert_eq!(f(&mut host, B::MoveTowards, &[u(10), u(0), u(3)]), 7.0);
        assert_eq!(f(&mut host, B::MoveTowards, &[u(9), u(10), u(3)]), 10.0, "does not go past the target");

        assert!(close(f(&mut host, B::Asin, &[u(1)]), std::f64::consts::FRAC_PI_2));
        assert!(close(f(&mut host, B::Acos, &[int(-1)]), std::f64::consts::PI));
        assert!(close(f(&mut host, B::Log, &[float(std::f64::consts::E)]), 1.0));
        assert!(close(f(&mut host, B::Exp, &[u(0)]), 1.0));
        let n = f(&mut host, B::Noise2D, &[float(1.5), float(2.25), u(7)]);
        assert!((-1.0..=1.0).contains(&n));
        assert_eq!(f(&mut host, B::Noise2D, &[float(1.5), float(2.25), u(7)]), n);

        for (bytecode, args) in [
            (B::Wrap, vec![u(1), u(5), u(5)]),
            (B::Wrap, vec![float(1.0), u(5), u(0)]),
            (B::MoveTowards, vec![u(0), u(1), int(-1)]),
            (B::Asin, vec![float(1.5)]),
            (B::Acos, vec![int(-2)]),
            (B::Log, vec![u(0)]),
            (B::Noise2D, vec![float(f64::NAN), u(0), u(0)]),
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
}
