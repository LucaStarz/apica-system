use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::stack_trace::ValueStackTrace;
use apica_common::values::value::Value;
use crate::utils::errors;

fn convert_element(element: &mut Element, name: &str, to: ApicaTypeBytecode) -> Result<(), Element> {
    element.check_and_convert(to);
    if element.is_error_or_control() {
        Err(Element::new(
            ElementModifier::ERROR,
            Value::StackTrace(Box::new(ValueStackTrace::with_details(
                errors::ARGUMENT_ERROR.into(),
                format!("Argument `{}` should be a {}", name, to.repr()),
            ))),
        ))
    } else {
        Ok(())
    }
}

fn should_not_be_null(name: &str) -> Element {
    Element::new(
        ElementModifier::ERROR,
        Value::StackTrace(Box::new(ValueStackTrace::with_details(
            errors::ARGUMENT_ERROR.into(),
            format!("Argument `{}` should not be null", name),
        )))
    )
}

pub fn check_params_length(parameters: &Vec<Element>, expected: usize) -> Option<Element> {
    if parameters.len() < expected {
        Some(errors::too_few_arguments(1, 0))
    } else if parameters.len() > expected {
        Some(errors::too_many_arguments(1, parameters.len()))
    } else {
        None
    }
}

pub fn get_u32_not_null(element: &mut Element, name: &str) -> Result<u32, Element> {
    if let Err(err) = convert_element(element, name, ApicaTypeBytecode::U32) {
        return Err(err);
    }

    if let Value::U32(value) = element.get_value() {
        if let Some(u32_value) = value.value() {
            Ok(u32_value)
        } else {
            unreachable!();
        }
    } else {
        Err(should_not_be_null(name))
    }
}

pub fn get_i64_not_null(element: &mut Element, name: &str) -> Result<i64, Element> {
    if let Err(err) = convert_element(element, name, ApicaTypeBytecode::I64) {
        return Err(err);
    }

    if let Value::I64(value) = element.get_value() {
        if let Some(i64_value) = value.value() {
            Ok(i64_value)
        } else {
            unreachable!();
        }
    } else {
        Err(should_not_be_null(name))
    }
}

pub fn get_f32_not_null(element: &mut Element, name: &str) -> Result<f32, Element> {
    if let Err(err) = convert_element(element, name, ApicaTypeBytecode::F32) {
        return Err(err);
    }

    if let Value::F32(value) = element.get_value() {
        if let Some(f32_value) = value.value() {
            Ok(f32_value)
        } else {
            unreachable!();
        }
    } else {
        Err(should_not_be_null(name))
    }
}

pub fn get_f64_not_null(element: &mut Element, name: &str) -> Result<f64, Element> {
    if let Err(err) = convert_element(element, name, ApicaTypeBytecode::F64) {
        return Err(err);
    }

    if let Value::F64(value) = element.get_value() {
        if let Some(f64_value) = value.value() {
            Ok(f64_value)
        } else {
            unreachable!();
        }
    } else {
        Err(should_not_be_null(name))
    }
}

pub fn get_bool_not_null(element: &mut Element, name: &str) -> Result<bool, Element> {
    if let Err(err) = convert_element(element, name, ApicaTypeBytecode::Bool) {
        return Err(err);
    }

    if let Value::Bool(value) = element.get_value() {
        if let Some(bool_value) = value.value() {
            Ok(bool_value)
        } else {
            unreachable!();
        }
    } else {
        Err(should_not_be_null(name))
    }
}

pub fn get_string_not_null(element: &mut Element, name: &str) -> Result<String, Element> {
    if let Err(err) = convert_element(element, name, ApicaTypeBytecode::String) {
        return Err(err);
    }

    if let Value::String(value) = element.get_value() {
        if let Some(string_value) = value.value() {
            Ok(string_value.to_string())
        } else {
            unreachable!();
        }
    } else {
        Err(should_not_be_null(name))
    }
}