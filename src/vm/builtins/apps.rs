//! The applications, the log, the settings of the system, the dates.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::constants::system::app_info::{APP_INFO_FIELDS, APP_INFO_STRUCT_NAME};
use apica_common::operations::repr;
use apica_common::operations::builtins::functions::{
    OPAQUE, arg, extract_color, extract_f64, extract_str, extract_u64, float_value, uint_value,
};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{ListValue, StructValue, Text, TypeValue, Value};
use crate::host::{Host, LogLevel};
use crate::vm::program::specs::AppSpecs;
use super::arguments::extract_bool;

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

/// The applications, the log and the settings of the system.
pub(super) fn app_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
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

        B::UninstallApp => {
            let app_name = extract_str(arg(args, 0, "UninstallApp")?, "UninstallApp")?;
            host.uninstall_application(app_name)
                .map_err(|reason| Signal::error(errors::APP_UNINSTALL_ERROR, reason))?;
            Ok(Element::init(Value::Null))
        }
        B::GetAppName => Ok(Element::init(Value::string(host.app_name()))),
        B::GetOwnVersion => Ok(Element::init(Value::string(host.app_version()))),
        _ => unreachable!("routed by the caller"),
    }
}

/// Dates, durations and animations.
pub(super) fn time_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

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
        B::GetFPS => uint_value(host.get_fps()),
        B::GetElapsedTime => float_value(host.get_elapsed_time()),

        B::GetActualTimestamp => uint_value(host.get_actual_milli_timestamp() / 1000),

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
        _ => unreachable!("routed by the caller"),
    }
}
