use apica_common::bytecodes::builtin_function::ApicaBuiltinFunctionBytecode;
use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::bool::ValueBool;
use apica_common::values::f64::ValueF64;
use apica_common::values::i64::ValueI64;
use apica_common::values::null::ValueNull;
use apica_common::values::stack_trace::ValueStackTrace;
use apica_common::values::string::ValueString;
use apica_common::values::u32::ValueU32;
use apica_common::values::value::Value;
use chrono::{DateTime, Local};
use crate::utils::commands::VMToSystemCommand;
use crate::utils::errors;
use crate::utils::inputs::KEYS_LENGTH;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::evaluator::utilities::{check_params_length, get_bool_not_null, get_f32_not_null, get_f64_not_null, get_i64_not_null, get_string_not_null, get_u32_not_null};
use crate::vm::snapshot::inputs::KeyState;
use crate::vm::rights::VMRights;

pub fn return_and_add_trace(mut element: Element, bytecode: ApicaBuiltinFunctionBytecode) -> Element {
    element.add_trace(format!("In builtin-function `{:?}`", bytecode));
    element
}

pub fn evaluate_quit_app(parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if !parameters.is_empty() {
        return errors::too_many_arguments(0, parameters.len());
    }

    if !evaluator.rights().contains(VMRights::APP) {
        return errors::too_few_rights();
    }

    evaluator.quit();
    Element::new(
        ElementModifier::TERMINATE,
        Value::Null(ValueNull::new())
    )
}

pub fn evaluate_load_app(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let name = match get_string_not_null(&mut parameters[0], "name") {
        Ok(name) => name,
        Err(err) => return err,
    };

    evaluator.load_app(&name);
    Element::new(
        ElementModifier::TERMINATE,
        Value::Null(ValueNull::new())
    )
}

pub fn evaluate_log(parameters: Vec<Element>, evaluator: &mut Evaluator, coloration: &'static str, end: char) -> Element {
    let mut buffer = String::new();

    for mut param in parameters {
        param.check_and_convert(ApicaTypeBytecode::String);
        if param.is_error_or_control() { return param; }

        if let Value::String(string) = param.get_value() {
            buffer.push_str(string.value().unwrap_or("null"));
        }
    }

    buffer.push(end);
    evaluator.sender().send_event(VMToSystemCommand::Log(
        buffer,
        coloration
    )).unwrap_or(());

    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new())
    )
}

pub fn evaluate_is_key(mut parameters: Vec<Element>, evaluator: &mut Evaluator, state: KeyState) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let key_code = match get_u32_not_null(&mut parameters[0], "key_code") {
        Ok(code) => code,
        Err(err) => return err,
    };

    match evaluator.snapshots().inputs().is_key_state(key_code as usize, state) {
        Some(result) => Element::new(
            ElementModifier::NONE,
            Value::Bool(ValueBool::with_value(result))
        ),

        None => Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                format!("Argument `key` should be less than {}, but got {}", KEYS_LENGTH, key_code),
            )))
        )
    }
}

pub fn evaluate_set_title(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let title = match get_string_not_null(&mut parameters[0], "title") {
        Ok(title) => title,
        Err(err) => return err,
    };

    evaluator.sender().send_event(VMToSystemCommand::SetTitle(title)).unwrap_or(());
    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new())
    )
}

pub fn evaluate_set_resizable(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let resizable = match get_bool_not_null(&mut parameters[0], "resizable") {
        Ok(resizable) => resizable,
        Err(err) => return err,
    };

    evaluator.sender().send_event(VMToSystemCommand::EnableResizable(resizable)).unwrap_or(());
    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new())
    )
}

pub fn evaluate_load_spritesheet(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 5) {
        return err;
    }

    let spritesheet = match get_string_not_null(&mut parameters[0], "spritesheet") {
        Ok(spritesheet) => spritesheet,
        Err(err) => return err,
    };

    let path = match get_string_not_null(&mut parameters[1], "path") {
        Ok(path) => path,
        Err(err) => return err,
    };
    
    let full_path = format!("{}/{}", evaluator.app_path(), path);
    let image = match image::open(&full_path) {
        Ok(image) => image.to_rgba8(),
        Err(_) => return Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::PATH_ERROR.into(),
                format!("Failed to load spritesheet at `{}`", full_path),
            )))
        ),
    };

    let sprite_width = match get_u32_not_null(&mut parameters[2], "sprite_width") {
        Ok(sprite_width) => sprite_width,
        Err(err) => return err,
    };

    if sprite_width == 0 {
        return Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                String::from("Argument `sprite_width` cannot be equals to 0")
            )))
        );
    }

    let sprite_height = match get_u32_not_null(&mut parameters[3], "sprite_height") {
        Ok(sprite_height) => sprite_height,
        Err(err) => return err,
    };

    if sprite_height == 0 {
        return Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                String::from("Argument `sprite_height` cannot be equals to 0")
            )))
        );
    }

    let is_linear = match get_bool_not_null(&mut parameters[4], "is_linear") {
        Ok(is_linear) => is_linear,
        Err(err) => return err,
    };

    let (width, height) = image.dimensions();
    evaluator.mut_snapshots().mut_spritesheets().add_snapshot(
        spritesheet.clone(),
        width / sprite_width,
        height / sprite_height
    );

    evaluator.sender().send_event(VMToSystemCommand::LoadSpritesheet(
        spritesheet, image, sprite_width, sprite_height, is_linear
    )).unwrap_or(());

    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new())
    )
}

pub fn evaluate_unload_spritesheet(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let spritesheet = match get_string_not_null(&mut parameters[0], "spritesheet") {
        Ok(spritesheet) => spritesheet,
        Err(err) => return err,
    };

    evaluator.mut_snapshots().mut_spritesheets().remove_snapshot(&spritesheet);
    evaluator.sender().send_event(VMToSystemCommand::UnloadSpritesheet(spritesheet)).unwrap_or(());
    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new())
    )
}

pub fn evaluate_draw_sprite_at(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 4) {
        return err;
    }

    let spritesheet = match get_string_not_null(&mut parameters[0], "spritesheet") {
        Ok(spritesheet) => spritesheet,
        Err(err) => return err,
    };

    let frame = match get_u32_not_null(&mut parameters[1], "frame") {
        Ok(frame) => frame,
        Err(err) => return err,
    };

    let x = match get_f32_not_null(&mut parameters[2], "x") {
        Ok(x) => x,
        Err(err) => return err,
    };

    let y = match get_f32_not_null(&mut parameters[3], "y") {
        Ok(y) => y,
        Err(err) => return err,
    };

    if !evaluator.snapshots().spritesheets().contains_snapshot(&spritesheet) {
        Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                format!("Spritesheet `{}` not found", spritesheet)
            )))
        )
    } else {
        evaluator.sender().send_event(VMToSystemCommand::DrawSpriteAt(
            spritesheet, frame, x, y
        )).unwrap_or(());

        Element::new(
            ElementModifier::NONE,
            Value::Null(ValueNull::new())
        )
    }
}

pub fn evaluate_get_delta_time(parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if !parameters.is_empty() {
        return errors::too_many_arguments(0, parameters.len());
    }

    Element::new(
        ElementModifier::NONE,
        Value::F64(ValueF64::with_value(evaluator.delta_time()))
    )
}

pub fn evaluate_get_spritesheet_columns(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let spritesheet = match get_string_not_null(&mut parameters[0], "spritesheet") {
        Ok(spritesheet) => spritesheet,
        Err(err) => return err,
    };

    match evaluator.snapshots().spritesheets().snapshot_columns(&spritesheet) {
        Some(columns) => Element::new(
            ElementModifier::NONE,
            Value::U32(ValueU32::with_value(columns))
        ),

        None => Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                format!("Spritesheet `{}` not found", spritesheet)
            )))
        ),
    }
}

pub fn evaluate_get_spritesheet_rows(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let spritesheet = match get_string_not_null(&mut parameters[0], "spritesheet") {
        Ok(spritesheet) => spritesheet,
        Err(err) => return err,
    };

    match evaluator.snapshots().spritesheets().snapshot_rows(&spritesheet) {
        Some(rows) => Element::new(
            ElementModifier::NONE,
            Value::U32(ValueU32::with_value(rows))
        ),

        None => Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                format!("Spritesheet `{}` not found", spritesheet)
            )))
        ),
    }
}

pub fn evaluate_get_spritesheet_frames(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let spritesheet = match get_string_not_null(&mut parameters[0], "spritesheet") {
        Ok(spritesheet) => spritesheet,
        Err(err) => return err,
    };

    match evaluator.snapshots().spritesheets().snapshot_frames(&spritesheet) {
        Some(frames) => Element::new(
            ElementModifier::NONE,
            Value::U32(ValueU32::with_value(frames))
        ),

        None => Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                format!("Spritesheet `{}` not found", spritesheet)
            )))
        ),
    }
}

pub fn evaluate_set_clear_color(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 3) {
        return err;
    }

    let color_r = match get_f64_not_null(&mut parameters[0], "r") {
        Ok(color_r) => color_r,
        Err(err) => return err,
    };

    let color_g = match get_f64_not_null(&mut parameters[1], "g") {
        Ok(color_g) => color_g,
        Err(err) => return err,
    };

    let color_b = match get_f64_not_null(&mut parameters[2], "b") {
        Ok(color_b) => color_b,
        Err(err) => return err,
    };

    evaluator.sender().send_event(VMToSystemCommand::SetClearColor(wgpu::Color {
        r: color_r, g: color_g, b: color_b, a: 1.0,
    })).unwrap_or(());

    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new()),
    )
}

pub fn evaluate_set_window_size(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 2) {
        return err;
    }

    let width = match get_u32_not_null(&mut parameters[0], "width") {
        Ok(width) => width,
        Err(err) => return err,
    };

    let height = match get_u32_not_null(&mut parameters[1], "height") {
        Ok(height) => height,
        Err(err) => return err,
    };

    evaluator.sender().send_event(VMToSystemCommand::SetWindowSize(
        width, height,
    )).unwrap_or(());
    
    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new()),
    )
}

pub fn evaluate_set_system_language(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let language = match get_string_not_null(&mut parameters[0], "language") {
        Ok(language) => language,
        Err(err) => return err,
    };

    if !evaluator.rights().contains(VMRights::MAIN_MENU) {
        return errors::too_few_rights();
    }

    evaluator.mut_configs().set_language(language);

    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new()),
    )
}

pub fn evaluate_get_system_language(parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if !parameters.is_empty() {
        return errors::too_many_arguments(0, parameters.len());
    }

    let language = evaluator.configs().language().to_string();
    Element::new(
        ElementModifier::NONE,
        Value::String(ValueString::with_value(language)),
    )
}

pub fn evaluate_get_formatted_datetime(mut parameters: Vec<Element>) -> Element {
    if let Some(err) = check_params_length(&parameters, 2) {
        return err;
    }

    let format = match get_string_not_null(&mut parameters[0], "format") {
        Ok(format) => format,
        Err(err) => return err,
    };

    let timestamp = match get_i64_not_null(&mut parameters[0], "timestamp") {
        Ok(timestamp) => timestamp,
        Err(err) => return err,
    };

    let datetime = match DateTime::from_timestamp_millis(timestamp) {
        Some(datetime) => datetime,
        None => return Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                String::from("`timestamp` is incorrect")
            )))
        )
    };

    let result = datetime.format(&format).to_string();
    Element::new(
        ElementModifier::NONE,
        Value::String(ValueString::with_value(result))
    )
}

pub fn evaluate_get_actual_formatted_datetime(mut parameters: Vec<Element>) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let format = match get_string_not_null(&mut parameters[0], "format") {
        Ok(format) => format,
        Err(err) => return err,
    };

    let result = Local::now().format(&format).to_string();
    Element::new(
        ElementModifier::NONE,
        Value::String(ValueString::with_value(result))
    )
}

pub fn evaluate_load_font(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 2) {
        return err;
    }

    let font = match get_string_not_null(&mut parameters[0], "font") {
        Ok(font) => font,
        Err(err) => return err,
    };

    let path = match get_string_not_null(&mut parameters[1], "path") {
        Ok(path) => format!("{}/{}", evaluator.app_path(), path),
        Err(err) => return err,
    };

    evaluator.sender().send_event(VMToSystemCommand::LoadFont(
        font, path
    )).unwrap_or(());

    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new()),
    )
}

pub fn evaluate_unload_font(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 1) {
        return err;
    }

    let font = match get_string_not_null(&mut parameters[0], "font") {
        Ok(font) => font,
        Err(err) => return err,
    };

    evaluator.sender().send_event(VMToSystemCommand::UnloadFont(font)).unwrap_or(());
    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new()),
    )
}

pub fn evaluate_display_text_at(mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
    if let Some(err) = check_params_length(&parameters, 5) {
        return err;
    }

    let font = match get_string_not_null(&mut parameters[0], "font") {
        Ok(font) => font,
        Err(err) => return err,
    };

    let text = match get_string_not_null(&mut parameters[1], "text") {
        Ok(text) => text,
        Err(err) => return err,
    };

    let size = match get_f32_not_null(&mut parameters[2], "size") {
        Ok(size) => size,
        Err(err) => return err,
    };

    let x = match get_f32_not_null(&mut parameters[3], "x") {
        Ok(x) => x,
        Err(err) => return err,
    };

    let y = match get_f32_not_null(&mut parameters[4], "y") {
        Ok(y) => y,
        Err(err) => return err,
    };

    evaluator.sender().send_event(VMToSystemCommand::DisplayTextAt(
        font, text, size, x, y
    )).unwrap_or(());

    Element::new(
        ElementModifier::NONE,
        Value::Null(ValueNull::new()),
    )
}

pub fn evaluate_get_actual_milli_timestamp(parameters: Vec<Element>) -> Element {
    if !parameters.is_empty() {
        return errors::too_many_arguments(0, parameters.len());
    }

    Element::new(
        ElementModifier::NONE,
        Value::I64(ValueI64::with_value(Local::now().timestamp_millis()))
    )
}