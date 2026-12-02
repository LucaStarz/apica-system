pub use crate::vm::rights::{DEFAULT_MENU_APP, VmRights, check_rights, required_rights};

use crate::host::{Host, LogLevel};
use apica_common::bytecodes::{BuiltinFunctionBytecode, BuiltinMethodBytecode};
use apica_common::constants::errors;
use apica_common::operations::repr;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{ListValue, TypeValue, Value};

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
            let items = host.get_installed_apps().into_iter().map(Value::string).collect();
            Ok(Element::init(Value::List(Box::new(ListValue {
                items: Some(items),
                r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::String, false),
            }))))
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
        },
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
    use crate::host::types::{BUILTIN_SHADER_ID, RenderCommand};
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
        let call = |host: &mut HeadlessHost, bytecode, args: &[Element], rights| {
            eval_builtin_function(bytecode, args, rights, host)
        };
        use BuiltinFunctionBytecode as B;
        let root = app_dir_with(&[]);
        let mut host = HeadlessHost::new();
        host.apps_dir = root.clone();
        for name in ["Zeta", "Alpha", DEFAULT_MENU_APP] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join(format!("{name}.apb")), apb_with_specs("x", "1.2.3")).unwrap();
        }
        std::fs::create_dir_all(root.join("Empty")).unwrap();

        // The menu is not listed, nor a directory without bytecode.
        let apps = call(&mut host, B::GetInstalledApps, &[], VmRights::Menu).unwrap();
        let Value::List(list) = apps.value else { panic!("expected a list") };
        let names: Vec<String> = list.items.unwrap().iter().map(|v| match v {
            Value::String(Some(s)) => s.to_string(),
            other => panic!("expected a string, got {other:?}"),
        }).collect();
        assert_eq!(names, ["Alpha", "Zeta"]);

        let version = call(&mut host, B::GetAppVersion, &[s("Alpha")], VmRights::Menu).unwrap();
        assert!(matches!(version.value, Value::String(Some(ref v)) if v.as_ref() == "1.2.3"));
        let missing = call(&mut host, B::GetAppVersion, &[s("Nope")], VmRights::Menu).unwrap();
        assert!(matches!(missing.value, Value::String(None)));

        for bytecode in [B::GetInstalledApps, B::GetAppVersion] {
            let result = call(&mut host, bytecode, &[s("Alpha")], VmRights::App);
            assert_eq!(error_name(result), errors::PERMISSION_DENIED_ERROR);
        }
        let _ = std::fs::remove_dir_all(root);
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
}
