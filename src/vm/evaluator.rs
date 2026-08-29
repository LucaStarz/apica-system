use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use apica_common::bytecodes::entrypoint::ApicaEntrypointBytecode;
use apica_common::bytecodes::specification::ApicaSpecificationBytecode;
use apica_common::elements::element::Element;
use apica_common::elements::modifier::ElementModifier;
use apica_common::values::value::{Value, ValueTrait};
use bitflags::bitflags;
use winit::event_loop::EventLoopProxy;
use crate::utils::commands::VMToSystemCommand;
use crate::utils::{constants, errors};
use crate::utils::inputs::InputsMessage;
use crate::utils::status::ApicaStatus;
use crate::vm::inputs::InputsSnapshot;
use crate::vm::nodes::node::NodeTrait;
use crate::vm::reader::BytecodeReader;
use crate::vm::rights::VMRights;

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct EvaluationModifier: u8 {
        const NONE =            0b0000_0000;
        const GLOBAL =          0b0000_0001;
    }
}

pub struct Evaluator {
    sender: EventLoopProxy<VMToSystemCommand>,
    apica_status: Arc<AtomicU8>,

    pub modifier: EvaluationModifier,
    entry: Option<ApicaEntrypointBytecode>,
    rights: VMRights,

    elements: Vec<Option<Element>>,
    inputs: InputsSnapshot,
    next_app: Option<String>,
}

impl Evaluator {
    pub fn new(sender: EventLoopProxy<VMToSystemCommand>, apica_status: Arc<AtomicU8>) -> Evaluator {
        Evaluator {
            sender, apica_status,

            modifier: EvaluationModifier::NONE, entry: None, rights: VMRights::NONE,
            elements: Vec::new(), inputs: InputsSnapshot::new(), next_app: None,
        }
    }

    pub fn set_inputs(&mut self, inputs: InputsMessage) {
        self.inputs.set_data(inputs);
    }
    
    pub fn inputs(&self) -> &InputsSnapshot {
        &self.inputs
    }

    pub fn is_running(&self) -> bool {
        let current_status = ApicaStatus::from_bits_truncate(self.apica_status.load(Ordering::Relaxed));
        current_status.contains(ApicaStatus::VM_RUNNING)
    }

    pub fn is_system_running(&self) -> bool {
        let current_status = ApicaStatus::from_bits_truncate(self.apica_status.load(Ordering::Relaxed));
        current_status.contains(ApicaStatus::SYS_RUNNING)
    }

    pub fn set_element(&mut self, id: u32, element: Element) {
        if let Some(elt) = self.elements.get_mut(id as usize) {
            *elt = Some(element);
        } else {
            self.sender.send_event(VMToSystemCommand::Log(
                format!("{}: {}", errors::EVL_ERROR_TOO_BIG_ID, id),
                constants::COLOR_ERROR
            )).unwrap_or(());
        }
    }

    pub fn get_element(&self, id: u32) -> Option<Element> {
        if let Some(elt) = self.elements.get(id as usize)
            && let Some(elt) = elt {
            Some(Element::new(
                ElementModifier::NONE,
                elt.get_value().copy()
            ))
        } else {
            self.sender.send_event(VMToSystemCommand::Log(
                format!("{}: {}", errors::EVL_ERROR_TOO_BIG_ID, id),
                constants::COLOR_ERROR
            )).unwrap_or(());
            None
        }
    }

    pub fn get_mut_element(&mut self, id: u32) -> Option<&mut Element> {
        if let Some(elt) = self.elements.get_mut(id as usize)
            && let Some(elt) = elt {
            Some(elt)
        } else {
            self.sender.send_event(VMToSystemCommand::Log(
                format!("{}: {}", errors::EVL_ERROR_TOO_BIG_ID, id),
                constants::COLOR_ERROR
            )).unwrap_or(());
            None
        }
    }

    pub fn rights(&self) -> &VMRights {
        &self.rights
    }

    pub fn sender(&self) -> &EventLoopProxy<VMToSystemCommand> {
        &self.sender
    }

    pub fn quit(&mut self) {
        self.entry = Some(ApicaEntrypointBytecode::Quit);
    }

    pub fn load_app(&mut self, app_name: &str) {
        self.next_app = Some(app_name.to_string());
        self.quit();
    }

    fn apply_specifications(&mut self, name: &str, reader: &BytecodeReader) -> bool {
        if let Some(id_count) = reader.specification(&ApicaSpecificationBytecode::IdCount)
            && let Value::U32(id_count_val) = id_count && let Some(id_count_val) = id_count_val.value() {
            self.elements = std::iter::repeat_with(|| None).take(id_count_val as usize).collect();

            if let Some(title) = reader.specification(&ApicaSpecificationBytecode::Title)
                && let Value::String(title_val) = title && let Some(title_val) = title_val.value() {
                self.sender.send_event(VMToSystemCommand::SetTitle(title_val.to_string())).unwrap_or(());
            } else {
                self.sender.send_event(VMToSystemCommand::SetTitle(name.to_string())).unwrap_or(());
            }

            if let Some(logger_activation) = reader.specification(&ApicaSpecificationBytecode::LoggerActivation)
                && let Value::Bool(activation) = logger_activation && let Some(activation_val) = activation.value()
                && !activation_val {
                self.sender.send_event(VMToSystemCommand::EnableLoggerFor(String::new(), false)).unwrap_or(());
            }

            self.entry = Some(ApicaEntrypointBytecode::Init);
            self.apica_status.fetch_or(ApicaStatus::VM_RUNNING.bits(), Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    pub fn evaluate(&mut self, reader: &BytecodeReader) {
        if let Some(entry) = self.entry {
            if let Some(entrypoint) = reader.entry_node(&entry) {
                let result = entrypoint.evaluate(self);
                match result.modifier {
                    ElementModifier::ERROR => if let Value::Error(err) = result.get_value() && let Some(err_name) = err.name() {
                        if let Some(err_details) = err.details() {
                            self.sender.send_event(VMToSystemCommand::Log(
                                format!("{}: {}", err_name, err_details),
                                constants::COLOR_ERROR
                            )).unwrap_or(());
                        } else {
                            self.sender.send_event(VMToSystemCommand::Log(
                                err_name.to_string(),
                                constants::COLOR_ERROR
                            )).unwrap_or(());
                        }
                    } else if let Value::StackTrace(stack) = result.get_value() {
                        self.sender.send_event(VMToSystemCommand::Log(
                            format!("In entrypoint `{:?}`:\n{}", entry, stack.message()),
                            constants::COLOR_ERROR
                        )).unwrap_or(());
                    },

                    ElementModifier::BREAK => self.sender.send_event(VMToSystemCommand::Log(
                        errors::EVL_ERROR_CORRUPTED_BREAK.into(),
                        constants::COLOR_ERROR
                    )).unwrap_or(()),

                    ElementModifier::CONTINUE => self.sender.send_event(VMToSystemCommand::Log(
                        errors::EVL_ERROR_CORRUPTED_CONTINUE.into(),
                        constants::COLOR_ERROR
                    )).unwrap_or(()),

                    ElementModifier::RETURN => self.sender.send_event(VMToSystemCommand::Log(
                        errors::EVL_ERROR_CORRUPTED_RETURN.into(),
                        constants::COLOR_ERROR
                    )).unwrap_or(()),

                    _ => {},
                }
            } else {
                self.sender.send_event(VMToSystemCommand::Log(
                    format!("{}: `{:?}`", errors::EVL_ERROR_GET_ENTRYPOINT, entry),
                    constants::COLOR_ERROR
                )).unwrap_or(());
            }

            if entry == ApicaEntrypointBytecode::Init {
                self.entry = Some(ApicaEntrypointBytecode::Update);
            } else if entry == ApicaEntrypointBytecode::Quit || !self.is_running() {
                self.entry = None;
                self.sender.send_event(VMToSystemCommand::ClearAll).unwrap_or(());
            }
        }
    }

    pub fn read_next_app(&mut self, reader: &mut BytecodeReader) {
        if self.next_app.is_some() {
            let app_name = self.next_app.take().unwrap();
            if app_name == constants::MAIN_MENU_APP_NAME {
                self.read_next_app(reader);
            } else {
                println!("Reading next app {}", &app_name);
                if self.read_app(reader, &app_name) {
                    self.apply_specifications(&app_name, &reader);
                }

                self.rights = VMRights::APP | VMRights::MOD;
            }
        } else {
            if self.rights.contains(VMRights::MAIN_MENU) {
                self.apica_status.store(ApicaStatus::NONE.bits(), Ordering::Relaxed);
            } else {
                if self.read_app(reader, constants::MAIN_MENU_APP_NAME) {
                    self.apply_specifications(&constants::MAIN_MENU_APP_NAME, reader);
                }

                self.rights = VMRights::MAIN_MENU | VMRights::APP | VMRights::MOD;
            }
        }
    }

    fn read_app(&mut self, reader: &mut BytecodeReader, app_name: &str) -> bool {
        self.sender.send_event(VMToSystemCommand::EnableLoggerFor(
            app_name.to_string(),
            true
        )).unwrap_or(());

        if !reader.read_app(app_name, &self.sender) {
            self.sender.send_event(VMToSystemCommand::ClearAll).unwrap_or(());
            false
        } else {
            true
        }
    }
}