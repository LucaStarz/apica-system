//! Lists, dicts, structures and their attributes.

use std::collections::HashMap;
use apica_common::operations as ops;
use apica_common::bytecodes::{ApicaBytecode, TypeBytecode};
use apica_common::constants::errors;
use apica_common::results::{Element, Signal};
use apica_common::values::{ListValue, ReferenceStep, StructValue, Text, TypeValue, Value};
use apica_common::values::dict_value::{DictKey, DictValue};
use crate::vm::builtins::iterator_items;
use crate::vm::program::reader::{BytecodeReader, VmError};
use super::VirtualMachine;
use super::references::dangling_reference_error;

impl VirtualMachine {
    /// Pops one value per name and pushes an instance of the structure `name`.
    fn build_struct(&mut self, name: Text, names: Vec<Text>) -> Result<(), VmError> {
        let Some(split) = self.stack.len().checked_sub(names.len()) else {
            return Err(VmError::StackUnderflow);
        };
        let fields = names.into_iter().zip(self.stack.drain(split..).map(|el| el.value)).collect();
        self.push(Element::init(Value::Struct(Box::new(StructValue { name, fields: Some(fields) }))))
    }

    /// Lists, dicts, structures, attributes and the collections gone through by `foreach`.
    pub(super) fn run_data(&mut self, op: ApicaBytecode, pc: &mut usize) -> Result<(), VmError> {
        match op {

            ApicaBytecode::BuildType => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let tv = r.read_type_payload(0)?;
                *pc = r.pc;
                self.push(Element::init(Value::Type(Box::new(tv))))?;
            }

            ApicaBytecode::BuildList => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let count = r.read_u32()? as usize;
                let elem_type = r.read_type_value(0)?;
                *pc = r.pc;

                if count > self.stack.len() {
                    return Err(VmError::StackUnderflow);
                }
                let split_idx = self.stack.len() - count;
                let raw_items: Vec<Element> = self.stack.drain(split_idx..).collect();

                let mut items = Vec::with_capacity(count);
                let mut build_err = None;
                for el in raw_items {
                    match ops::convert(&el, &elem_type, false) {
                        Ok(converted) => items.push(converted.value),
                        Err(sig) => {
                            build_err = Some(sig);
                            break;
                        }
                    }
                }

                if let Some(signal) = build_err {
                    self.dispatch_signal(signal, pc)?;
                } else {
                    self.push(Element::init(Value::List(Box::new(ListValue {
                        items: Some(items),
                        r#type: elem_type,
                    }))))?;
                }
            }

            ApicaBytecode::BuildStruct => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let name: Text = r.read_str()?.into();
                let count = r.read_u16()? as usize;
                let mut names = Vec::with_capacity(count);
                for _ in 0..count {
                    names.push(Text::from(r.read_str()?));
                }
                *pc = r.pc;
                self.build_struct(name, names)?;
            }
            ApicaBytecode::BuildNamedStruct => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let name = self.text(r.read_u16()?)?;
                let count = r.read_u16()? as usize;
                let mut names = Vec::with_capacity(count);
                for _ in 0..count {
                    names.push(self.text(r.read_u16()?)?);
                }
                *pc = r.pc;
                self.build_struct(name, names)?;
            }

            ApicaBytecode::FieldGet => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let field = r.read_u16()?;
                *pc = r.pc;
                let mut target = self.pop()?;
                let result = match &mut target.value {
                    Value::Reference(reference) => {
                        let reference = (**reference).clone();
                        self.resolve_ref_target(&reference)
                            .and_then(|instance| field_mut(instance, field).map(|v| v.clone()))
                    }
                    instance => field_mut(instance, field).map(|v| v.clone()),
                };
                match result {
                    Ok(value) => self.push(Element::init(value))?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::FieldRef => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let field = r.read_u16()?;
                *pc = r.pc;
                let mut target = self.pop()?;
                match &mut target.value {
                    Value::Reference(reference) if reference.index.is_some() => {
                        reference.path.push(ReferenceStep::Field(field));
                        self.push(target)?;
                    }
                    Value::Reference(_) | Value::Null => {
                        self.dispatch_signal(Signal::null_operation_error("."), pc)?;
                    }
                    _ => {
                        let signal = Signal::error(
                            errors::TYPE_ERROR,
                            "Only a reference designates the field of an instance",
                        );
                        self.dispatch_signal(signal, pc)?;
                    }
                }
            }

            ApicaBytecode::ElementRef => {
                let index = self.pop()?;
                let mut target = self.pop()?;
                let Value::Reference(reference) = &mut target.value else {
                    let signal = Signal::error(
                        errors::TYPE_ERROR,
                        "Only a reference designates the element of a collection",
                    );
                    self.dispatch_signal(signal, pc)?;
                    return Ok(());
                };
                let step = self
                    .resolve_ref_target(reference)
                    .and_then(|collection| ops::element_step(collection, &index));
                match step {
                    Ok(step) => {
                        reference.path.push(step);
                        self.push(target)?;
                    }
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::FieldSet => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let field = r.read_u16()?;
                *pc = r.pc;
                let reference = self.pop()?;
                let value = self.pop()?;
                let Value::Reference(reference) = reference.value else {
                    let signal = Signal::error(
                        errors::TYPE_ERROR,
                        "Only a reference designates the field of an instance",
                    );
                    self.dispatch_signal(signal, pc)?;
                    return Ok(());
                };
                let stored = self
                    .resolve_mutable_target(&reference)
                    .and_then(|instance| field_mut(instance, field))
                    .map(|slot| *slot = value.value.clone());
                match stored {
                    Ok(()) => self.push(value)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::BuildIterator => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let with_keys = r.read_u8()? == 2;
                *pc = r.pc;
                let collection = self.pop()?;
                let items = match &collection.value {
                    Value::Reference(reference) => self.reference_items(reference, with_keys),
                    _ => iterator_items(collection.value, with_keys),
                };
                match items {
                    Ok(items) => self.push(Element::init(Value::List(Box::new(ListValue {
                        items: Some(items),
                        r#type: TypeValue::new(TypeBytecode::Any, true),
                    }))))?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }
            ApicaBytecode::NextElement => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let slot = r.read_u16()?;
                let is_global = r.read_bool()?;
                let count = r.read_u8()?;
                let dist = r.read_u32()? as usize;
                *pc = r.pc;
                for _ in 0..count {
                    // Taken out of the variable in place: a step costs the same
                    // whatever the size of the collection.
                    let iterator = if is_global { self.get_global_mut(slot)? } else { self.get_local_mut(slot)? };
                    let Value::List(list) = &mut iterator.value else {
                        return Err(VmError::CorruptedBytecode("`NextElement` without an iterator"));
                    };
                    let Some(value) = list.items.as_mut().and_then(Vec::pop) else {
                        *pc += dist;
                        break;
                    };
                    self.push(Element::init(value))?;
                }
            }

            ApicaBytecode::BuildDict => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let count = r.read_u32()? as usize;
                let key_type = r.read_type_value(0)?;
                let value_type = r.read_type_value(0)?;
                *pc = r.pc;

                let total_elems = count * 2;
                if total_elems > self.stack.len() {
                    return Err(VmError::StackUnderflow);
                }
                let split_idx = self.stack.len() - total_elems;
                let raw_items: Vec<Element> = self.stack.drain(split_idx..).collect();

                let mut entries = HashMap::with_capacity(count);
                let mut build_err = None;
                for pair in raw_items.as_chunks::<2>().0 {
                    let converted_key = match ops::convert(&pair[0], &key_type, false) {
                        Ok(k) => k,
                        Err(sig) => {
                            build_err = Some(sig);
                            break;
                        }
                    };
                    let converted_val = match ops::convert(&pair[1], &value_type, false) {
                        Ok(v) => v,
                        Err(sig) => {
                            build_err = Some(sig);
                            break;
                        }
                    };
                    match DictKey::from_value(&converted_key.value) {
                        Ok(k) => {
                            entries.insert(k, converted_val.value);
                        }
                        Err(sig) => {
                            build_err = Some(sig);
                            break;
                        }
                    }
                }

                if let Some(signal) = build_err {
                    self.dispatch_signal(signal, pc)?;
                } else {
                    self.push(Element::init(Value::Dict(Box::new(DictValue {
                        entries: Some(entries),
                        key_type,
                        value_type,
                    }))))?;
                }
            }
            _ => unreachable!("routed by the caller"),
        }
        Ok(())
    }
}

/// The value held by `value` that `step` designates.
pub(crate) fn step_mut<'a>(value: &'a mut Value, step: &ReferenceStep) -> Result<&'a mut Value, Signal> {
    match (step, value) {
        (ReferenceStep::Field(field), value) => field_mut(value, *field),
        (ReferenceStep::Item(index), Value::List(list)) => {
            list.items.as_mut().and_then(|items| items.get_mut(*index)).ok_or_else(|| missing_step_error(step))
        }
        (ReferenceStep::Key(key), Value::Dict(dict)) => {
            dict.entries.as_mut().and_then(|entries| entries.get_mut(key)).ok_or_else(|| missing_step_error(step))
        }
        _ => Err(dangling_reference_error()),
    }
}

/// The error of a step to an element that its collection no longer has.
pub(crate) fn missing_step_error(step: &ReferenceStep) -> Signal {
    let (name, what) = match step {
        ReferenceStep::Field(_) => return dangling_reference_error(),
        ReferenceStep::Item(index) => (errors::INDEX_OUT_OF_BOUNDS_ERROR, format!("element {index} of the list")),
        ReferenceStep::Key(key) => (errors::KEY_ERROR, format!("value `{}` of the dict", ops::repr_value(&key.to_value()))),
    };
    Signal::error(name, format!("The referenced {what} no longer exists"))
}

/// Field `field` of the instance `value`.
pub(crate) fn field_mut(value: &mut Value, field: u16) -> Result<&mut Value, Signal> {
    let has_field = matches!(&*value, Value::Struct(instance)
        if instance.fields.as_ref().is_some_and(|fields| fields.len() > field as usize));
    if !has_field {
        return Err(field_error(value, field));
    }
    match value {
        Value::Struct(instance) => instance.fields.as_mut().map(|fields| &mut fields[field as usize].1),
        _ => None,
    }
    .ok_or_else(dangling_reference_error)
}

/// Why `value` has no field `field`.
pub(crate) fn field_error(value: &Value, field: u16) -> Signal {
    match value {
        Value::Struct(instance) if instance.fields.is_some() => {
            Signal::error(errors::TYPE_ERROR, format!("`{}` has no field #{field}", instance.plain_name()))
        }
        Value::Struct(_) | Value::Null => Signal::null_operation_error("."),
        _ => Signal::error(errors::TYPE_ERROR, "Only a structure instance has fields"),
    }
}
