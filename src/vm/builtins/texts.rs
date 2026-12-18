//! Fonts and texts.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::constants::geometry::shapes::SIZE_STRUCT_NAME;
use apica_common::constants::graphics::text_align::ApicaTextAlign;
use apica_common::operations::builtins::functions::{
    arg, extract_color, extract_f64, extract_str, extract_u64, float_value,
};
use apica_common::operations::builtins::geometry::instance;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::Value;
use crate::host::Host;
use crate::host::render::text;
use crate::host::types::{NO_TINT, RenderCommand};
use super::arguments::{
    color, finite, invalid, length, not_a_member, null, shape_lengths, string, text_value, uint,
};

/// Fonts and texts.
pub(super) fn text_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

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
        B::MeasureTextWidth | B::MeasureTextHeight => {
            let name = if bytecode == B::MeasureTextWidth { "MeasureTextWidth" } else { "MeasureTextHeight" };
            let font = extract_u64(arg(args, 0, name)?, name)?;
            let text = extract_str(arg(args, 1, name)?, name)?;
            let [size] = shape_lengths(args, 2, 0, ["size"], name)?;
            let (width, height) = text::measure_text(host.get_vector_font(font), text, size);
            float_value(if bytecode == B::MeasureTextWidth { width } else { height })
        }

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
        _ => unreachable!("routed by the caller"),
    }
}

/// Most decimals of `APICA::FormatNumber`.
const MAX_DECIMALS: u64 = 20;

/// Measured, outlined, turned and cut texts; numbers by language.
pub(super) fn text_layout_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {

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
        B::FormatNumber => {
            let value = extract_f64(arg(args, 0, name)?, name)?;
            let decimals = uint(args, 1, name)?;
            if decimals > MAX_DECIMALS {
                return Err(invalid("decimals", format!("expected at most {MAX_DECIMALS}"), name));
            }
            text_value(format_number(value, decimals as usize, host.get_system_language()))
        }
        _ => unreachable!("routed by the caller"),
    }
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
