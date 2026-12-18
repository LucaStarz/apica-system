//! Reading the arguments of the functions, and making their results.

use apica_common::bytecodes::TypeBytecode;
use apica_common::constants::errors;
use apica_common::operations::builtins::functions::{
    arg, extract_color, extract_f64, extract_str, extract_u64, unit_arg,
};
use apica_common::operations::builtins::geometry::float_list;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{ListValue, TypeValue, Value};
use crate::host::Rgba;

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

/// Window / renderer dimension from a script value: `u64` values above `u32::MAX`
/// saturate instead of wrapping to a tiny size.
#[inline]
pub fn clamp_dimension(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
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

/// A volume argument, from 0 (silent) to 1.
pub(crate) fn extract_volume(args: &[Element], index: usize, func_name: &str) -> Result<f64, Signal> {
    unit_arg(args, index, "volume", func_name)
}

/// Error of a number that is not a member of the builtin enumeration `APICA::{enum_name}`.
pub(super) fn not_a_member(what: &str, value: u64, enum_name: &str, func_name: &str) -> Signal {
    Signal::error(
        errors::ARGUMENT_ERROR,
        format!("Invalid {what} `{value}` in `APICA::{func_name}`: expected a member of `APICA::{enum_name}`"),
    )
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

/// An angle argument in radians: any finite number.
pub(super) fn angle_arg(args: &[Element], index: usize, name: &str, func_name: &str) -> Result<f64, Signal> {
    let v = extract_f64(arg(args, index, func_name)?, func_name)?;
    if !v.is_finite() {
        return Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid {name} `{v}` in `APICA::{func_name}`: expected a finite number of radians"),
        ));
    }
    Ok(v)
}

pub(super) fn null() -> OperationResult {
    Ok(Element::init(Value::Null))
}

pub(super) fn int_value(v: i64) -> OperationResult {
    Ok(Element::init(Value::Integer(Some(v))))
}

pub(super) fn text_value(text: impl Into<apica_common::values::Text>) -> OperationResult {
    Ok(Element::init(Value::String(Some(text.into()))))
}

pub(super) fn invalid(what: &str, reason: impl std::fmt::Display, name: &str) -> Signal {
    Signal::error(errors::ARGUMENT_ERROR, format!("Invalid {what} in `APICA::{name}`: {reason}"))
}

/// A finite number.
pub(super) fn finite(args: &[Element], index: usize, what: &str, name: &str) -> Result<f64, Signal> {
    let value = extract_f64(arg(args, index, name)?, name)?;
    if value.is_finite() { Ok(value) } else { Err(invalid(what, format!("expected a finite number, got {value}"), name)) }
}

/// A finite number, not negative.
pub(super) fn length(args: &[Element], index: usize, what: &str, name: &str) -> Result<f64, Signal> {
    let value = finite(args, index, what, name)?;
    if value >= 0.0 { Ok(value) } else { Err(invalid(what, format!("expected a positive number, got {value}"), name)) }
}

/// A finite number above zero.
pub(super) fn positive(args: &[Element], index: usize, what: &str, name: &str) -> Result<f64, Signal> {
    let value = finite(args, index, what, name)?;
    if value > 0.0 { Ok(value) } else { Err(invalid(what, format!("expected a number above 0, got {value}"), name)) }
}

pub(super) fn color(args: &[Element], index: usize, name: &str) -> Result<Rgba, Signal> {
    extract_color(arg(args, index, name)?, name)
}

pub(super) fn string<'a>(args: &'a [Element], index: usize, name: &str) -> Result<&'a str, Signal> {
    extract_str(arg(args, index, name)?, name)
}

pub(super) fn uint(args: &[Element], index: usize, name: &str) -> Result<u64, Signal> {
    extract_u64(arg(args, index, name)?, name)
}

pub(super) fn boolean(args: &[Element], index: usize, name: &str) -> Result<bool, Signal> {
    extract_bool(arg(args, index, name)?, name)
}

/// A member of a builtin enumeration.
pub(super) fn member<T>(args: &[Element], index: usize, from: fn(u64) -> Option<T>, enumeration: &str, name: &str) -> Result<T, Signal> {
    let value = uint(args, index, name)?;
    from(value).ok_or_else(|| invalid(enumeration, format!("`{value}` is not a member of `APICA::{enumeration}`"), name))
}

/// The points `[x, y, x…]` of a list argument.
pub(super) fn points(args: &[Element], index: usize, name: &str) -> Result<Vec<(f64, f64)>, Signal> {
    let numbers = float_list(arg(args, index, name)?, "points", name)?;
    if numbers.len() % 2 != 0 || numbers.iter().any(|v| !v.is_finite()) {
        return Err(invalid("points", "expected finite numbers, an x and a y for each point", name));
    }
    Ok(numbers.chunks(2).map(|p| (p[0], p[1])).collect())
}

/// The texts of a `list<string>` argument.
pub(super) fn texts(args: &[Element], index: usize, what: &str, name: &str) -> Result<Vec<String>, Signal> {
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

pub(super) fn list_of(kind: TypeBytecode, items: Vec<Value>) -> OperationResult {
    Ok(Element::init(Value::List(Box::new(ListValue { items: Some(items), r#type: TypeValue::new(kind, false) }))))
}
