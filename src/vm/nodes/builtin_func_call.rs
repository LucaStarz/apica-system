use apica_common::bytecodes::builtin_function::ApicaBuiltinFunctionBytecode;
use apica_common::bytecodes::types::ApicaTypeBytecode;
use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::bool::ValueBool;
use apica_common::values::null::ValueNull;
use apica_common::values::stack_trace::ValueStackTrace;
use apica_common::values::value::Value;
use crate::utils::commands::VMToSystemCommand;
use crate::utils::{constants, errors};
use crate::utils::inputs::KEYS_LENGTH;
use crate::vm::evaluator::Evaluator;
use crate::vm::inputs::KeyState;
use crate::vm::nodes::node::{Node, NodeTrait};
use crate::vm::rights::VMRights;

pub struct NodeBuiltinFunctionCall {
    bytecode: ApicaBuiltinFunctionBytecode,
    parameters: Vec<Node>,
}

impl NodeBuiltinFunctionCall {
    pub fn new(bytecode: ApicaBuiltinFunctionBytecode, parameters: Vec<Node>) -> NodeBuiltinFunctionCall {
        NodeBuiltinFunctionCall { bytecode, parameters }
    }

    fn return_and_add_trace(&self, mut element: Element) -> Element {
        element.add_trace(format!("In builtin-function `{:?}`", self.bytecode));
        element
    }

    fn check_params_length(&self, parameters: &Vec<Element>, expected: usize) -> Option<Element> {
        if parameters.len() < expected {
            Some(errors::too_few_arguments(1, 0))
        } else if parameters.len() > expected {
            Some(errors::too_many_arguments(1, parameters.len() as u64))
        } else {
            None
        }
    }

    fn evaluate_quit_app(&self, parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
        if !parameters.is_empty() {
            return errors::too_many_arguments(0, parameters.len() as u64);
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

    fn evaluate_load_app(&self, parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
        if let Some(err) = self.check_params_length(&parameters, 1) {
            return err;
        }

        if let Value::String(name) = parameters[0].get_value() {
            evaluator.load_app(name.value().unwrap_or("null"));
            Element::new(
                ElementModifier::TERMINATE,
                Value::Null(ValueNull::new())
            )
        } else {
            Element::new(
                ElementModifier::ERROR,
                Value::StackTrace(Box::new(ValueStackTrace::with_details(
                    errors::ARGUMENT_ERROR.into(),
                    String::from("argument `name` should be a string"),
                )))
            )
        }
    }

    fn evaluate_log(&self, parameters: Vec<Element>, evaluator: &mut Evaluator, coloration: &'static str, end: char) -> Element {
        let mut buffer = String::new();

        for mut param in parameters {
            param.check_and_convert(ApicaTypeBytecode::String);
            if param.is_error_or_control() { return self.return_and_add_trace(param); }

            if let Value::String(string) = param.get_value() && let Some(string_value) = string.value() {
                buffer.push_str(string_value);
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

    fn evaluate_is_key(&self, mut parameters: Vec<Element>, evaluator: &mut Evaluator, state: KeyState) -> Element {
        if let Some(err) = self.check_params_length(&parameters, 1) {
            return err;
        }

        let mut param = parameters.remove(0);
        param.check_and_convert(ApicaTypeBytecode::U32);
        if param.is_error_or_control() { return self.return_and_add_trace(param); }

        if let Value::U32(key) = param.get_value() {
            let key_code = key.value().unwrap_or(0) as usize;
            match evaluator.inputs().is_key_state(key_code, state) {
                Some(result) => Element::new(
                    ElementModifier::NONE,
                    Value::Bool(ValueBool::with_value(result))
                ),
                None => Element::new(
                    ElementModifier::ERROR,
                    Value::StackTrace(Box::new(ValueStackTrace::with_details(
                        errors::ARGUMENT_ERROR.into(),
                        format!("argument `key` should be less than {}, but got {}", KEYS_LENGTH, key_code)
                    )))
                )
            }
        } else {
            Element::new(
                ElementModifier::ERROR,
                Value::StackTrace(Box::new(ValueStackTrace::with_details(
                    errors::ARGUMENT_ERROR.into(),
                    String::from("argument `key` should be a u32"),
                )))
            )
        }
    }

    fn evaluate_set_title(&self, parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
        if let Some(err) = self.check_params_length(&parameters, 1) {
            return err;
        }

        if let Value::String(name) = parameters[0].get_value() {
            evaluator.sender().send_event(
                VMToSystemCommand::SetTitle(name.value().unwrap_or("null").into())
            ).unwrap_or(());

            Element::new(
                ElementModifier::TERMINATE,
                Value::Null(ValueNull::new())
            )
        } else {
            Element::new(
                ElementModifier::ERROR,
                Value::StackTrace(Box::new(ValueStackTrace::with_details(
                    errors::ARGUMENT_ERROR.into(),
                    String::from("argument `name` should be a string"),
                )))
            )
        }
    }

    fn evaluate_set_resizable(&self, mut parameters: Vec<Element>, evaluator: &mut Evaluator) -> Element {
        if let Some(err) = self.check_params_length(&parameters, 1) {
            return err;
        }

        let mut param = parameters.remove(0);
        param.check_and_convert(ApicaTypeBytecode::Bool);
        if param.is_error_or_control() { return self.return_and_add_trace(param); }

        if let Value::Bool(resizable) = param.get_value() {
            let enabled = resizable.value().unwrap_or(false);
            evaluator.sender().send_event(VMToSystemCommand::EnableResizable(enabled)).unwrap_or(());

            Element::new(
                ElementModifier::NONE,
                Value::Null(ValueNull::new())
            )
        } else {
            Element::new(
                ElementModifier::ERROR,
                Value::StackTrace(Box::new(ValueStackTrace::with_details(
                    errors::ARGUMENT_ERROR.into(),
                    String::from("argument `key` should be a u32"),
                )))
            )
        }
    }
}

impl NodeTrait for NodeBuiltinFunctionCall {
    fn evaluate(&self, evaluator: &mut Evaluator) -> Element {
        let parameters = self.parameters.iter()
            .map(|p| {
                let param = p.evaluate(evaluator);
                if param.is_error_or_control() { return self.return_and_add_trace(param); }
                param
            }).collect::<Vec<Element>>();

        let result = match self.bytecode {
            ApicaBuiltinFunctionBytecode::LogInfo => self.evaluate_log(parameters, evaluator, constants::COLOR_INFO, '\0'),
            ApicaBuiltinFunctionBytecode::LognInfo => self.evaluate_log(parameters, evaluator, constants::COLOR_INFO, '\n'),
            ApicaBuiltinFunctionBytecode::LogSuccess => self.evaluate_log(parameters, evaluator, constants::COLOR_SUCCESS, '\0'),
            ApicaBuiltinFunctionBytecode::LognSuccess => self.evaluate_log(parameters, evaluator, constants::COLOR_SUCCESS, '\n'),
            ApicaBuiltinFunctionBytecode::LogWarning => self.evaluate_log(parameters, evaluator, constants::COLOR_WARNING, '\0'),
            ApicaBuiltinFunctionBytecode::LognWarning => self.evaluate_log(parameters, evaluator, constants::COLOR_WARNING, '\n'),
            ApicaBuiltinFunctionBytecode::LogError => self.evaluate_log(parameters, evaluator, constants::COLOR_ERROR, '\0'),
            ApicaBuiltinFunctionBytecode::LognError => self.evaluate_log(parameters, evaluator, constants::COLOR_ERROR, '\n'),

            ApicaBuiltinFunctionBytecode::IsKeyReleased => self.evaluate_is_key(parameters, evaluator, KeyState::Released),
            ApicaBuiltinFunctionBytecode::IsKeyPressed => self.evaluate_is_key(parameters, evaluator, KeyState::Pressed),
            ApicaBuiltinFunctionBytecode::IsKeyJustReleased => self.evaluate_is_key(parameters, evaluator, KeyState::JustReleased),
            ApicaBuiltinFunctionBytecode::IsKeyJustPressed => self.evaluate_is_key(parameters, evaluator, KeyState::JustPressed),

            ApicaBuiltinFunctionBytecode::QuitApp => self.evaluate_quit_app(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::LoadApp => self.evaluate_load_app(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::SetTitle => self.evaluate_set_title(parameters, evaluator),
            ApicaBuiltinFunctionBytecode::SetResizable => self.evaluate_set_resizable(parameters, evaluator),

            _ => Element::new(
                ElementModifier::ERROR,
                Value::StackTrace(Box::new(ValueStackTrace::with_details(
                    String::from("AccessError"),
                    format!("{}: `{:?}`", errors::EVL_ERROR_UNKNOWN_BUILTIN_FUNCTION, self.bytecode)
                )))
            ),
        };

        if result.is_error_or_control() {
            self.return_and_add_trace(result)
        } else {
            result
        }
    }

    #[cfg(debug_assertions)]
    fn show(&self, indent: &mut String) {
        println!("{}NodeBuiltinFunctionCall<func: {:?}>", indent, self.bytecode);
        indent.push_str("  ");
        for param in self.parameters.iter() {
            param.show(indent);
        }

        indent.pop();
        indent.pop();
    }
}