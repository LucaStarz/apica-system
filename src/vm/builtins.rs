pub use crate::vm::rights::{DEFAULT_MENU_APP, VmRights, check_rights, required_rights};

use crate::host::{Host, LogLevel, Shape, ShapeKind};
use apica_common::bytecodes::{BuiltinFunctionBytecode, BuiltinMethodBytecode};
use apica_common::constants::errors;
use apica_common::operations::repr;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::constants::app_info::{APP_INFO_FIELDS, APP_INFO_STRUCT_NAME};
use apica_common::values::{ListValue, StructValue, TypeValue, Value};
use crate::vm::specs::AppSpecs;

/// Argument `index` of `APICA::{func_name}`, as an `ArgumentError` when it is missing
/// (malformed bytecode) instead of a panic.
#[inline]
fn arg<'a>(args: &'a [Element], index: usize, func_name: &str) -> Result<&'a Element, Signal> {
    args.get(index).ok_or_else(|| {
        Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Missing argument #{} in `APICA::{func_name}`", index + 1),
        )
    })
}

#[inline]
fn extract_u64(el: &Element, func_name: &str) -> Result<u64, Signal> {
    match &el.value {
        Value::UnsignedInteger(Some(v)) => Ok(*v),
        Value::Integer(Some(v)) if *v >= 0 => Ok(*v as u64),
        Value::Boolean(Some(b)) => Ok(u64::from(*b)),
        Value::Character(Some(c)) => Ok(u64::from(*c)),
        _ => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid unsigned integer argument in `APICA::{func_name}`"),
        )),
    }
}

#[inline]
fn extract_f64(el: &Element, func_name: &str) -> Result<f64, Signal> {
    match &el.value {
        Value::Float(Some(v)) => Ok(*v),
        Value::Integer(Some(v)) => Ok(*v as f64),
        Value::UnsignedInteger(Some(v)) => Ok(*v as f64),
        Value::Boolean(Some(b)) => Ok(f64::from(u8::from(*b))),
        Value::Character(Some(c)) => Ok(f64::from(*c)),
        _ => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid float argument in `APICA::{func_name}`"),
        )),
    }
}

#[inline]
fn extract_bool(el: &Element, func_name: &str) -> Result<bool, Signal> {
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

#[inline]
fn extract_str<'a>(el: &'a Element, func_name: &str) -> Result<&'a str, Signal> {
    match &el.value {
        Value::String(Some(s)) => Ok(s),
        _ => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Expected non-null string argument in `APICA::{func_name}`"),
        )),
    }
}

/// Red, green and blue channels of a colour.
type Rgb = (u8, u8, u8);

/// `0xRRGGBB` colour argument of a shape builtin.
fn extract_color(el: &Element, func_name: &str) -> Result<Rgb, Signal> {
    let color = extract_u64(el, func_name)?;
    if color > 0xFF_FF_FF {
        return Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid color `{color:#X}` in `APICA::{func_name}`: expected 0xRRGGBB"),
        ));
    }
    Ok(((color >> 16) as u8, (color >> 8) as u8, color as u8))
}

/// Arguments of a shape builtin: the coordinates `args[..coords]` (any float), then the
/// lengths up to the last argument (sizes, radii, thickness: never negative), then
/// the `0xRRGGBB` colour.
fn shape_args<const N: usize>(
    args: &[Element],
    coords: usize,
    names: [&str; N],
    func_name: &str,
) -> Result<([f32; N], Rgb), Signal> {
    let values = shape_lengths(args, 0, coords, names, func_name)?;
    let color = extract_color(arg(args, N, func_name)?, func_name)?;
    Ok((values.map(|v| v as f32), color))
}

/// The arguments `args[first..first + N]`: coordinates (the first `coords`, any float)
/// then lengths, never negative.
fn shape_lengths<const N: usize>(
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
            (Box::<str>::from(field.name), value)
        })
        .collect();
    Value::Struct(Box::new(StructValue {
        name: APP_INFO_STRUCT_NAME.into(),
        fields: Some(fields),
    }))
}

/// Window / renderer dimension from a script value: `u64` values above `u32::MAX`
/// saturate instead of wrapping to a tiny size.
#[inline]
pub fn clamp_dimension(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

/// The loaders return `uint!`: a refused path is an error, never `null`.
fn invalid_asset_path(path: &str, func_name: &str) -> Signal {
    Signal::error(
        errors::ARGUMENT_ERROR,
        format!("Invalid or unsafe asset path `{path}` in `APICA::{func_name}`"),
    )
}

fn datetime_format_error(reason: &str, func_name: &str) -> Signal {
    Signal::error(
        errors::ARGUMENT_ERROR,
        format!("{reason} in `APICA::{func_name}`"),
    )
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
            let channel = |i: usize| -> Result<u8, Signal> {
                let v = extract_u64(arg(args, i, "SetWindowClearColor")?, "SetWindowClearColor")?;
                Ok(v.min(u64::from(u8::MAX)) as u8)
            };
            let (r, g, b) = (channel(0)?, channel(1)?, channel(2)?);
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
            let color = extract_u64(arg(args, 0, "SetSystemFavoriteColor")?, "SetSystemFavoriteColor")?;
            if !host.set_system_favorite_color(color) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid color `{color:#X}` in `APICA::SetSystemFavoriteColor`: expected 0xRRGGBB"),
                ));
            }
            Ok(Element::init(Value::Null))
        }
        B::GetSystemFavoriteColor => Ok(Element::init(Value::UnsignedInteger(Some(
            host.get_system_favorite_color(),
        )))),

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
            let id = host.load_font(path).ok_or_else(|| invalid_asset_path(path, "LoadFont"))?;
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
            host.display_text_at(font, text, x, y, size);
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
    }
}

pub fn eval_builtin_method(receiver: &Element, method: BuiltinMethodBytecode) -> OperationResult {
    use BuiltinMethodBytecode as M;
    match method {
        M::Length => match &receiver.value {
            Value::String(Some(s)) => Ok(Element::init(Value::UnsignedInteger(Some(
                s.chars().count() as u64,
            )))),
            Value::List(l) => {
                let len = l
                    .items
                    .as_ref()
                    .ok_or_else(|| Signal::null_method_error("length"))?
                    .len();
                Ok(Element::init(Value::UnsignedInteger(Some(len as u64))))
            }
            Value::Dict(d) => {
                let len = d
                    .entries
                    .as_ref()
                    .ok_or_else(|| Signal::null_method_error("length"))?
                    .len();
                Ok(Element::init(Value::UnsignedInteger(Some(len as u64))))
            }
            Value::Null | Value::String(None) => Err(Signal::null_method_error("length")),
            _ => Err(Signal::error(
                errors::METHOD_ERROR,
                "Method `length` is only available on string, list, or dict",
            )),
        },
        M::IsEmpty => match &receiver.value {
            Value::String(Some(s)) => Ok(Element::init(Value::Boolean(Some(s.is_empty())))),
            Value::List(l) => {
                let empty = l
                    .items
                    .as_ref()
                    .ok_or_else(|| Signal::null_method_error("is_empty"))?
                    .is_empty();
                Ok(Element::init(Value::Boolean(Some(empty))))
            }
            Value::Dict(d) => {
                let empty = d
                    .entries
                    .as_ref()
                    .ok_or_else(|| Signal::null_method_error("is_empty"))?
                    .is_empty();
                Ok(Element::init(Value::Boolean(Some(empty))))
            }
            Value::Null | Value::String(None) => Err(Signal::null_method_error("is_empty")),
            _ => Err(Signal::error(
                errors::METHOD_ERROR,
                "Method `is_empty` is only available on string, list, or dict",
            )),
        },
        M::BinaryRepresentation => match &receiver.value {
            Value::Integer(Some(v)) => {
                Ok(Element::init(Value::string(format!("0b{:b}", *v as u64))))
            }
            Value::UnsignedInteger(Some(v)) => {
                Ok(Element::init(Value::string(format!("0b{v:b}"))))
            }
            Value::Character(Some(v)) => Ok(Element::init(Value::string(format!("0b{v:b}")))),
            Value::Null
            | Value::Integer(None)
            | Value::UnsignedInteger(None)
            | Value::Character(None) => Err(Signal::null_method_error("bin_repr")),
            _ => Err(Signal::error(
                errors::METHOD_ERROR,
                "`bin_repr` requires an integer or char",
            )),
        },
        M::OctalRepresentation => match &receiver.value {
            Value::Integer(Some(v)) => {
                Ok(Element::init(Value::string(format!("0o{:o}", *v as u64))))
            }
            Value::UnsignedInteger(Some(v)) => {
                Ok(Element::init(Value::string(format!("0o{v:o}"))))
            }
            Value::Character(Some(v)) => Ok(Element::init(Value::string(format!("0o{v:o}")))),
            Value::Null
            | Value::Integer(None)
            | Value::UnsignedInteger(None)
            | Value::Character(None) => Err(Signal::null_method_error("oct_repr")),
            _ => Err(Signal::error(
                errors::METHOD_ERROR,
                "`oct_repr` requires an integer or char",
            )),
        },
        M::HexadecimalRepresentation => match &receiver.value {
            Value::Integer(Some(v)) => {
                Ok(Element::init(Value::string(format!("0x{:x}", *v as u64))))
            }
            Value::UnsignedInteger(Some(v)) => {
                Ok(Element::init(Value::string(format!("0x{v:x}"))))
            }
            Value::Character(Some(v)) => Ok(Element::init(Value::string(format!("0x{v:x}")))),
            Value::Null
            | Value::Integer(None)
            | Value::UnsignedInteger(None)
            | Value::Character(None) => Err(Signal::null_method_error("hex_repr")),
            _ => Err(Signal::error(
                errors::METHOD_ERROR,
                "`hex_repr` requires an integer or char",
            )),
        },
        M::Name => match &receiver.value {
            Value::Error(e) => Ok(Element::init(Value::String(
                e.name.as_deref().map(Into::into),
            ))),
            Value::Null => Err(Signal::null_method_error("name")),
            _ => Err(Signal::error(
                errors::METHOD_ERROR,
                "`name` requires an error value"
            )),
        },
        M::Details => match &receiver.value {
            Value::Error(e) => Ok(Element::init(Value::String(
                e.details.as_deref().map(Into::into),
            ))),
            Value::Null => Err(Signal::null_method_error("details")),
            _ => Err(Signal::error(
                errors::METHOD_ERROR,
                "`details` requires an error value",
            )),
        },
        M::StackTrace => match &receiver.value {
            Value::Error(e) => {
                let items = e
                    .stack_trace
                    .iter()
                    .map(|s| Value::string(s.as_str()))
                    .collect();
                Ok(Element::init(Value::List(Box::new(ListValue {
                    items: Some(items),
                    r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::String, false),
                }))))
            }
            Value::Null => Err(Signal::null_method_error("stack_trace")),
            _ => Err(Signal::error(
                errors::METHOD_ERROR,
                "`stack_trace` requires an error value",
            )),
        },        // Methods modifying their receiver run on a place (`BuiltinMethodCallOnPlace`).
        M::Push | M::Pop | M::Insert | M::RemoveAt | M::Remove | M::Clear => Err(Signal::error(
            errors::METHOD_ERROR,
            format!("Method `{}` modifies its receiver: call it on a variable", method.source_name()),
        )),
    }
}

pub fn eval_member_access(receiver: &Element, member: &str) -> OperationResult {
    match member {
        "name" => eval_builtin_method(receiver, BuiltinMethodBytecode::Name),
        "details" => eval_builtin_method(receiver, BuiltinMethodBytecode::Details),
        "stack_trace" => eval_builtin_method(receiver, BuiltinMethodBytecode::StackTrace),
        "length" => eval_builtin_method(receiver, BuiltinMethodBytecode::Length),
        "is_empty" => eval_builtin_method(receiver, BuiltinMethodBytecode::IsEmpty),
        _ => Err(Signal::error(
            errors::MEMBER_ACCESS_ERROR,
            format!("Unknown member `{member}`"),
        )),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HeadlessHost;
    use crate::vm::discovery::apb_with_specs;
    use crate::host::types::{BUILTIN_SHADER_ID, RenderCommand, Shape, ShapeKind};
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

        // Favorite color: 0xRRGGBB.
        call(&mut host, B::SetSystemFavoriteColor, &[u(0xFF8800)]).unwrap();
        assert!(matches!(
            call(&mut host, B::GetSystemFavoriteColor, &[]).unwrap().value,
            Value::UnsignedInteger(Some(0xFF8800))
        ));
        assert_eq!(error_name(call(&mut host, B::SetSystemFavoriteColor, &[u(0x100_0000)])), errors::ARGUMENT_ERROR);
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
            Some(RenderCommand::DrawSprite2D { spritesheet: 3, frame: 1, x: -2.0, y: 4.0, size: Some((32.0, 16.5)) })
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
        let orange = (0xFF, 0x88, 0x00);

        assert_eq!(
            draw(B::DrawRectangleAt, &[i(-4), f(2.5), u(10), f(6.0), u(0xFF8800)]),
            Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Rectangle, -4.0, 2.5, 10.0, 6.0, orange)))
        );
        assert_eq!(
            draw(B::DrawRectangleOutlineAt, &[u(0), u(0), u(8), u(8), f(1.5), u(0xFF8800)]),
            Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Rectangle, 0.0, 0.0, 8.0, 8.0, orange).outlined(1.5)))
        );
        // Circles and ellipses are placed by their centre.
        assert_eq!(
            draw(B::DrawCircleAt, &[u(50), u(40), u(10), u(0xFF8800)]),
            Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Ellipse, 40.0, 30.0, 20.0, 20.0, orange)))
        );
        assert_eq!(
            draw(B::DrawCircleOutlineAt, &[u(50), u(40), u(10), u(2), u(0xFF8800)]),
            Ok(RenderCommand::DrawShape(Shape::ellipse(50.0, 40.0, 10.0, 10.0, orange).outlined(2.0)))
        );
        assert_eq!(
            draw(B::DrawEllipseAt, &[u(50), u(40), u(10), u(5), u(0xFF8800)]),
            Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Ellipse, 40.0, 35.0, 20.0, 10.0, orange)))
        );
        assert_eq!(
            draw(B::DrawEllipseOutlineAt, &[u(50), u(40), u(10), u(5), u(1), u(0xFF8800)]),
            Ok(RenderCommand::DrawShape(Shape::ellipse(50.0, 40.0, 10.0, 5.0, orange).outlined(1.0)))
        );
        // A horizontal line from (0, 10) to (20, 10), 4 pixels thick.
        assert_eq!(
            draw(B::DrawLineAt, &[u(0), u(10), u(20), u(10), u(4), u(0xFF8800)]),
            Ok(RenderCommand::DrawShape(Shape::boxed(ShapeKind::Rectangle, 0.0, 8.0, 20.0, 4.0, orange)))
        );
        // Line ends may be negative.
        assert!(draw(B::DrawLineAt, &[i(-5), i(-5), u(5), u(5), u(1), u(0)]).is_ok());

        let argument_error = Err(errors::ARGUMENT_ERROR.to_string());
        assert_eq!(draw(B::DrawCircleAt, &[u(0), u(0), u(5), u(0x100_0000)]), argument_error, "colour above 0xFFFFFF");
        assert_eq!(draw(B::DrawCircleAt, &[u(0), u(0), i(-5), u(0)]), argument_error, "negative radius");
        assert_eq!(draw(B::DrawRectangleAt, &[u(0), u(0), f(f64::NAN), u(1), u(0)]), argument_error, "NaN width");
        assert_eq!(draw(B::DrawLineAt, &[u(0), u(0), u(1), u(1), f(-1.0), u(0)]), argument_error, "negative thickness");
        assert_eq!(draw(B::DrawRectangleAt, &[u(0), u(0), u(1)]), argument_error, "missing arguments");
        assert!(host.render_commands.is_empty(), "a refused shape is not drawn");
    }
}
