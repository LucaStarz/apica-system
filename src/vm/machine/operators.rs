//! Operators, assignments and references.

use apica_common::operations as ops;
use apica_common::bytecodes::{ApicaBytecode, TypeBytecode};
use apica_common::constants::errors;
use apica_common::results::{Element, Signal};
use apica_common::values::{ReferenceValue, TypeValue, Value};
use crate::vm::program::reader::{BytecodeReader, VmError};
use super::VirtualMachine;
use super::references::{GLOBAL_REF_TAG, dangling_reference_error};

impl VirtualMachine {
    /// Operators on the values of the stack, assignments, references and casts.
    pub(super) fn run_operator(&mut self, op: ApicaBytecode, pc: &mut usize) -> Result<(), VmError> {
        match op {

            ApicaBytecode::Assign => {
                let left = self.pop()?;
                let right = self.pop()?;
                if let Value::Reference(ref_val) = &left.value
                    && !ref_val.path.is_empty()
                {
                    // Through a field: the field takes the value as it is, like a
                    // variable that is assigned for the first time.
                    match self.resolve_mutable_target(ref_val) {
                        Ok(target) => {
                            let mut slot = Element::init(std::mem::replace(target, Value::Null));
                            let result = if matches!(slot.value, Value::Null) {
                                slot.value = right.value.clone();
                                Ok(right)
                            } else {
                                ops::assign(&mut slot, &right)
                            };
                            *target = slot.value;
                            match result {
                                Ok(result) => self.push(result)?,
                                Err(signal) => self.dispatch_signal(signal, pc)?,
                            }
                        }
                        Err(signal) => self.dispatch_signal(signal, pc)?,
                    }
                } else if let Value::Reference(ref_val) = left.value {
                    let Some(abs_index) = ref_val.index else {
                        let signal = Signal::null_operation_error("=");
                        self.dispatch_signal(signal, pc)?;
                        return Ok(());
                    };
                    let Some(target) = self.resolve_ref_mut(abs_index) else {
                        let signal = dangling_reference_error();
                        self.dispatch_signal(signal, pc)?;
                        return Ok(());
                    };
                    if matches!(target.value, Value::Null) {
                        target.value = right.value.clone();
                        self.push(right)?;
                    } else {
                        match ops::assign(target, &right) {
                            Ok(result) => self.push(result)?,
                            Err(signal) => self.dispatch_signal(signal, pc)?,
                        }
                    }
                } else {
                    let mut left_mut = left;
                    match ops::assign(&mut left_mut, &right) {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, pc)?,
                    }
                }
            }

            ApicaBytecode::IndexAccess => {
                let index = self.pop()?;
                let target = self.pop()?;
                match ops::index(&target, &index) {
                    Ok(result) => self.push(result)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::IndexAssign => {
                let right = self.pop()?;
                let index = self.pop()?;
                let mut target = self.pop()?;
                if let Err(signal) = ops::index_assign(&mut target, &index, &right) {
                    self.dispatch_signal(signal, pc)?;
                    return Ok(());
                }

                self.push(target)?;
            }

            ApicaBytecode::Negate => {
                let operand = self.pop()?;
                let zero = Element::init(Value::Integer(Some(0)));
                match ops::subtract(&zero, &operand) {
                    Ok(result) => self.push(result)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }
            ApicaBytecode::BitwiseNot => {
                let operand = self.pop()?;
                match ops::bitwise_not(&operand) {
                    Ok(result) => self.push(result)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }
            ApicaBytecode::LogicalNot => {
                let operand = self.pop()?;
                match ops::logical_not(&operand) {
                    Ok(result) => self.push(result)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::LeftIncrement
            | ApicaBytecode::RightIncrement
            | ApicaBytecode::LeftDecrement
            | ApicaBytecode::RightDecrement => {
                let prev_op_offset = pc.saturating_sub(4);
                let mut operand = self.pop()?;
                let result = match op {
                    ApicaBytecode::LeftIncrement => ops::left_increment(&mut operand),
                    ApicaBytecode::RightIncrement => ops::right_increment(&mut operand),
                    ApicaBytecode::LeftDecrement => ops::left_decrement(&mut operand),
                    ApicaBytecode::RightDecrement => ops::right_decrement(&mut operand),
                    _ => unreachable!(),
                };
                match result {
                    Ok(pushed) => {
                        self.writeback_if_loaded_var(prev_op_offset, &operand)?;
                        self.push(pushed)?;
                    }
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::AddAssignment
            | ApicaBytecode::SubtractAssignment
            | ApicaBytecode::MultiplyAssignment
            | ApicaBytecode::DivideAssignment
            | ApicaBytecode::ModuloAssignment
            | ApicaBytecode::LeftShiftAssignment
            | ApicaBytecode::RightShiftAssignment
            | ApicaBytecode::BitwiseAndAssignment
            | ApicaBytecode::BitwiseOrAssignment
            | ApicaBytecode::BitwiseXorAssignment => {
                let right = self.pop()?;
                let left = self.pop()?;
                let result = match op {
                    ApicaBytecode::AddAssignment => ops::add(&left, &right),
                    ApicaBytecode::SubtractAssignment => ops::subtract(&left, &right),
                    ApicaBytecode::MultiplyAssignment => ops::multiply(&left, &right),
                    ApicaBytecode::DivideAssignment => ops::divide(&left, &right),
                    ApicaBytecode::ModuloAssignment => ops::modulo(&left, &right),
                    ApicaBytecode::LeftShiftAssignment => ops::left_shift(&left, &right),
                    ApicaBytecode::RightShiftAssignment => ops::right_shift(&left, &right),
                    ApicaBytecode::BitwiseAndAssignment => ops::bitwise_and(&left, &right),
                    ApicaBytecode::BitwiseOrAssignment => ops::bitwise_or(&left, &right),
                    ApicaBytecode::BitwiseXorAssignment => ops::bitwise_xor(&left, &right),
                    _ => unreachable!(),
                };
                match result {
                    Ok(computed) => self.push(computed)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::Cast => {
                let right_type = self.pop()?;
                let left = self.pop()?;
                let Value::Type(tv) = right_type.value else {
                    let signal =
                        Signal::error(errors::CAST_ERROR, "Right operand of `as` must be a Type");
                    self.dispatch_signal(signal, pc)?;
                    return Ok(());
                };
                match ops::convert(&left, &tv, false) {
                    Ok(result) => self.push(result)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::ReferenceOf => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let is_global = r.read_bool()?;
                let slot = r.read_u16()?;
                *pc = r.pc;

                let abs_index = if is_global {
                    self.get_global_mut(slot)?;
                    GLOBAL_REF_TAG | u32::from(slot)
                } else {
                    self.get_local_mut(slot)?;
                    let index = self.locals_base() + slot as usize;
                    u32::try_from(index)
                        .ok()
                        .filter(|i| i & GLOBAL_REF_TAG == 0)
                        .ok_or(VmError::StackOverflow)?
                };
                self.push(Element::init(Value::Reference(Box::new(ReferenceValue {
                    index: Some(abs_index),
                    r#type: TypeValue::new(TypeBytecode::Any, true),
                    path: Vec::new(),
                }))))?;
            }
            ApicaBytecode::Dereference => {
                let r = self.pop()?;
                if let Value::Reference(ref_val) = &r.value
                    && !ref_val.path.is_empty()
                {
                    match self.resolve_ref_target(ref_val).map(|v| v.clone()) {
                        Ok(value) => self.push(Element::init(value))?,
                        Err(signal) => self.dispatch_signal(signal, pc)?,
                    }
                } else if let Value::Reference(ref_val) = r.value {
                    if let Some(abs_index) = ref_val.index {
                        match self.resolve_ref_mut(abs_index).map(|el| el.clone()) {
                            Some(el) => self.push(el)?,
                            None => {
                                let signal = dangling_reference_error();
                                self.dispatch_signal(signal, pc)?;
                            }
                        }
                    } else {
                        let signal = Signal::null_operation_error("*");
                        self.dispatch_signal(signal, pc)?;
                    }
                } else {
                    let signal =
                        Signal::error(errors::DEREFERENCE_ERROR, "Cannot dereference non-reference");
                    self.dispatch_signal(signal, pc)?;
                }
            }
            _ => unreachable!("routed by the caller"),
        }
        Ok(())
    }

    fn writeback_if_loaded_var(
        &mut self,
        load_op_offset: usize,
        updated: &Element,
    ) -> Result<(), VmError> {
        if load_op_offset + 3 <= self.code.len() {
            let mut r = BytecodeReader::new(&self.code, load_op_offset);
            let op = r.read_u8()?;
            let slot = r.read_u16()?;
            if op == ApicaBytecode::LoadVar as u8 {
                *self.get_local_mut(slot)? = updated.clone();
            } else if op == ApicaBytecode::LoadGlobal as u8 {
                *self.get_global_mut(slot)? = updated.clone();
            }
        }
        Ok(())
    }
}
