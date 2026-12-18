//! Instructions on a place (`LoadPlace`, `StorePlace`, `UpdatePlace`, and the operands of kind
//! `Place`): a variable, then the attributes and the elements followed from it. The value is read
//! and written where it is, without making a reference or copying a collection.

use crate::vm::machine::{GLOBAL_REF_TAG, VirtualMachine, dangling_reference_error, field_error, field_mut, missing_step_error, step_mut};
use crate::vm::program::reader::{BytecodeReader, VmError};
use apica_common::bytecodes::{ApicaBytecode, OperandKind, PlaceStep};
use apica_common::constants::errors;
use apica_common::operations as ops;
use apica_common::operations::numbers::{Number, calculate};
use apica_common::results::{Element, ElementModifier, Signal};
use apica_common::values::{ReferenceStep, ReferenceValue, Text, Value};

/// References followed in a row from one step of a place.
const MAX_REFERENCE_CHAIN: usize = 64;

/// A step whose index is read.
#[derive(Debug)]
enum Step {
    Field(u16),
    Element(Element),
    Dereference,
}

/// What a place becomes.
pub enum Change {
    Value(Element),
    /// The result of an operator on its value and another one.
    Operation(ApicaBytecode, Element),
}

/// The variable and the steps of a place.
struct Head<'a> {
    reader: BytecodeReader<'a>,
    is_global: bool,
    slot: u16,
    stacked: usize,
    steps: usize,
}

impl<'a> Head<'a> {
    #[inline(always)]
    fn read(code: &'a [u8], at: usize) -> Result<Self, VmError> {
        // The length is only for those who skip the place.
        let mut reader = BytecodeReader::new(code, at + 1);
        let head = reader.read_u8()?;
        let slot = reader.read_u16()?;
        Ok(Self {
            reader,
            is_global: head & 0x80 != 0,
            slot,
            stacked: usize::from(head >> 4 & 7),
            steps: usize::from(head & 0x0F),
        })
    }

    #[inline(always)]
    fn step(&mut self) -> Result<PlaceStep, VmError> {
        PlaceStep::from_tag(self.reader.read_u8()?).ok_or(VmError::CorruptedBytecode("Unknown PlaceStep"))
    }
}

/// What a place is read from.
#[derive(Clone, Copy)]
pub struct Memory<'a> {
    pub code: &'a [u8],
    /// The variables of the function being run.
    pub frame: &'a [Element],
    /// Those of every function, which references designate. `None`: a reference to one of them
    /// cannot be followed.
    pub locals: Option<&'a [Element]>,
    pub globals: &'a [Element],
    pub stack: &'a [Element],
    pub texts: &'a [Text],
}

impl<'a> Memory<'a> {
    /// The value of the place at `at`. `above` operands are on the stack over its indexes, which
    /// stay there.
    #[inline]
    pub fn place(self, at: usize, above: usize) -> Result<Result<&'a Value, Signal>, VmError> {
        let mut head = Head::read(self.code, at)?;
        let root = if head.is_global {
            self.globals.get(head.slot as usize)
        } else {
            self.frame.get(head.slot as usize)
        };
        // A variable whose slot does not exist yet is null.
        let Some(root) = root else {
            return Ok(Err(Signal::null_operation_error(".")));
        };
        let mut stacked =
            self.stack.len().checked_sub(above + head.stacked).ok_or(VmError::StackUnderflow)?;
        let mut value = &root.value;
        for _ in 0..head.steps {
            let step = head.step()?;
            if let Value::Reference(reference) = value {
                value = match self.designated(reference) {
                    Ok(value) => value,
                    Err(signal) => return Ok(Err(signal)),
                };
            } else if step == PlaceStep::Dereference {
                return Ok(Err(dereference_error(value)));
            }
            let found = match step {
                PlaceStep::Dereference => Ok(value),
                PlaceStep::Field => field(value, head.reader.read_u16()?),
                PlaceStep::Element(kind) => {
                    let at = head.reader.pc;
                    head.reader.skip(kind.size())?;
                    let constant;
                    let index = match kind {
                        OperandKind::Stack => {
                            stacked += 1;
                            self.stack.get(stacked - 1).ok_or(VmError::StackUnderflow)?
                        }
                        OperandKind::Local | OperandKind::Global => match self.variable(kind, at)? {
                            Some(index) => index,
                            None => return Ok(Err(Signal::null_operation_error("[]"))),
                        },
                        _ => {
                            constant = self.constant(kind, at)?;
                            &constant
                        }
                    };
                    element(value, index)
                }
            };
            match found {
                Ok(found) => value = found,
                Err(signal) => return Ok(Err(signal)),
            }
        }
        Ok(Ok(value))
    }

    /// The variable named by an operand; `None` when its slot does not exist yet.
    #[inline(always)]
    fn variable(&self, kind: OperandKind, at: usize) -> Result<Option<&'a Element>, VmError> {
        let slot = BytecodeReader::new(self.code, at).read_u16()? as usize;
        Ok(if kind == OperandKind::Global { self.globals.get(slot) } else { self.frame.get(slot) })
    }

    /// The value that `reference` designates, references to references included.
    fn designated(&self, reference: &'a ReferenceValue) -> Result<&'a Value, Signal> {
        let mut reference = reference;
        for _ in 0..MAX_REFERENCE_CHAIN {
            let index = reference.index.ok_or_else(|| Signal::null_operation_error("*"))?;
            let slot = if index & GLOBAL_REF_TAG != 0 {
                self.globals.get((index & !GLOBAL_REF_TAG) as usize)
            } else {
                self.locals.and_then(|locals| locals.get(index as usize))
            };
            let mut value = &slot.ok_or_else(dangling_reference_error)?.value;
            for step in &reference.path {
                value = match step {
                    ReferenceStep::Field(index) => field(value, *index)?,
                    // The errors of an element that is gone are those of `step_mut`.
                    ReferenceStep::Item(_) | ReferenceStep::Key(_) => step_to(value, step)?,
                };
            }
            match value {
                Value::Reference(next) => reference = next,
                value => return Ok(value),
            }
        }
        Err(dangling_reference_error())
    }

    /// Changes the place at `at` inside `value`, taken out of its variable. `reference` is the
    /// variable (a global one or not) that designates it. See `change_directly`.
    #[inline]
    fn change(
        self,
        at: usize,
        mut value: &mut Value,
        reference: Option<(bool, usize)>,
        locals: &[Element],
        change: &mut Option<Change>,
    ) -> Option<()> {
        if let Some((is_global, slot)) = reference {
            let variable = if is_global { self.globals.get(slot)? } else { locals.get(slot)? };
            let Value::Reference(reference) = &variable.value else { return None };
            for step in &reference.path {
                value = step_mut(value, step).ok()?;
            }
        }
        let mut head = Head::read(self.code, at).ok()?;
        let mut stacked = self.stack.len().checked_sub(head.stacked)?;
        for left in (0..head.steps).rev() {
            value = match head.step().ok()? {
                PlaceStep::Dereference => return None,
                PlaceStep::Field => match value {
                    Value::Struct(instance) => {
                        let index = head.reader.read_u16().ok()? as usize;
                        &mut instance.fields.as_mut()?.get_mut(index)?.1
                    }
                    _ => return None,
                },
                PlaceStep::Element(kind) => {
                    let Value::List(list) = value else { return None };
                    let items = list.items.as_mut()?;
                    let at = head.reader.pc;
                    head.reader.skip(kind.size()).ok()?;
                    let position = match kind {
                        OperandKind::Stack => {
                            stacked += 1;
                            position(self.stack.get(stacked - 1)?, items.len())?
                        }
                        OperandKind::Local | OperandKind::Global => {
                            position(self.variable(kind, at).ok()??, items.len())?
                        }
                        _ => position(&self.constant(kind, at).ok()?, items.len())?,
                    };
                    items.get_mut(position)?
                }
            };
            if left > 0 && matches!(value, Value::Reference(_)) {
                return None;
            }
        }
        let result = match change.as_ref()? {
            Change::Value(right) => {
                if !is_same_scalar(value, &right.value) {
                    return None;
                }
                match change.take()? {
                    Change::Value(right) => right.value,
                    Change::Operation(..) => return None,
                }
            }
            Change::Operation(operator, right) => {
                let (left, right) = (Number::from_value(value)?, Number::from_value(&right.value)?);
                let result = calculate(*operator, left, right)?.into();
                if !is_same_scalar(value, &result) {
                    return None;
                }
                change.take();
                result
            }
        };
        *value = result;
        Some(())
    }

    /// An operand written in the instruction.
    #[inline]
    pub fn constant(&self, kind: OperandKind, at: usize) -> Result<Element, VmError> {
        let mut r = BytecodeReader::new(self.code, at);
        Ok(Element::init(match kind {
            OperandKind::SmallUint => Value::UnsignedInteger(Some(r.read_u16()?.into())),
            OperandKind::SmallInt => Value::Integer(Some((r.read_u16()? as i16).into())),
            OperandKind::Uint => Value::UnsignedInteger(Some(r.read_u64()?)),
            OperandKind::Int => Value::Integer(Some(r.read_u64()? as i64)),
            OperandKind::Float => Value::Float(Some(r.read_f64()?)),
            OperandKind::Text => {
                let text = self.texts.get(r.read_u16()? as usize).ok_or(VmError::CorruptedBytecode("Unknown text"))?;
                Value::String(Some(text.clone()))
            }
            OperandKind::Stack | OperandKind::Local | OperandKind::Global | OperandKind::Place => {
                return Err(VmError::CorruptedBytecode("Expected a constant operand"));
            }
        }))
    }
}

impl VirtualMachine {
    /// What places are read from.
    #[inline(always)]
    pub fn memory(&self) -> Memory<'_> {
        Memory {
            code: &self.code,
            frame: self.locals.get(self.locals_base()..).unwrap_or_default(),
            locals: Some(&self.locals),
            globals: &self.globals,
            stack: &self.stack,
            texts: &self.texts,
        }
    }

    /// Number of indexes that the place at `at` takes from the stack.
    #[inline(always)]
    pub fn stacked_indexes(&self, at: usize) -> Result<usize, VmError> {
        Head::read(&self.code, at).map(|head| head.stacked)
    }

    /// Changes the place at `at`, whose indexes are on top of the stack; the caller removes them.
    pub fn change_place(&mut self, at: usize, change: Change) -> Result<Result<(), Signal>, VmError> {
        let mut change = Some(change);
        if self.change_directly(at, &mut change).is_some() {
            return Ok(Ok(()));
        }
        match change {
            Some(change) => self.change_anyhow(at, change),
            None => Ok(Ok(())),
        }
    }

    /// Changes a place whose steps are those of most programs: the variable, or what it
    /// references, is not constant, no other reference is followed and the value keeps its type.
    /// `None`, changing nothing, for another place; `change` is taken otherwise.
    #[inline]
    fn change_directly(&mut self, at: usize, change: &mut Option<Change>) -> Option<()> {
        let head = Head::read(&self.code, at).ok()?;
        let root = head.slot as usize + if head.is_global { 0 } else { self.locals_base() };
        let variable = if head.is_global { self.globals.get(root)? } else { self.locals.get(root)? };
        let (is_global, slot, is_reference) = match &variable.value {
            Value::Reference(reference) => {
                let index = reference.index?;
                (index & GLOBAL_REF_TAG != 0, (index & !GLOBAL_REF_TAG) as usize, true)
            }
            _ => (head.is_global, root, false),
        };
        let target = if is_global { self.globals.get_mut(slot)? } else { self.locals.get_mut(slot)? };
        if target.modifier.constant {
            return None;
        }
        // The value is out of its variable while it changes: the indexes and the reference can
        // still be read.
        let mut value = std::mem::replace(&mut target.value, Value::Null);
        let reference = (is_reference).then_some((head.is_global, root));
        let result = self.memory().change(at, &mut value, reference, &self.locals, change);
        let target = if is_global { self.globals.get_mut(slot)? } else { self.locals.get_mut(slot)? };
        target.value = value;
        result
    }

    /// `change_place`, whatever the place is.
    fn change_anyhow(&mut self, at: usize, change: Change) -> Result<Result<(), Signal>, VmError> {
        let mut head = Head::read(&self.code, at)?;
        let mut stacked =
            self.stack.len().checked_sub(head.stacked).ok_or(VmError::StackUnderflow)?;
        let (is_global, slot, count) = (head.is_global, head.slot, head.steps);
        let root = if is_global { slot as usize } else { self.locals_base() + slot as usize };
        // The indexes are read before the collection is borrowed.
        let mut read = |step, at| -> Result<Step, VmError> {
            Ok(match step {
                PlaceStep::Dereference => Step::Dereference,
                PlaceStep::Field => Step::Field(BytecodeReader::new(&self.code, at).read_u16()?),
                PlaceStep::Element(OperandKind::Stack) => {
                    stacked += 1;
                    Step::Element(self.stack.get(stacked - 1).ok_or(VmError::StackUnderflow)?.clone())
                }
                PlaceStep::Element(kind @ (OperandKind::Local | OperandKind::Global)) => Step::Element(
                    self.memory().variable(kind, at)?.map_or_else(|| Element::init(Value::Null), |el| Element::init(el.value.clone())),
                ),
                PlaceStep::Element(kind) => Step::Element(self.memory().constant(kind, at)?),
            })
        };
        let mut next = || -> Result<Step, VmError> {
            let step = head.step()?;
            let at = head.reader.pc;
            head.reader.skip(match step {
                PlaceStep::Field => 2,
                PlaceStep::Dereference => 0,
                PlaceStep::Element(kind) => kind.size(),
            })?;
            read(step, at)
        };
        // Most places have one or two steps: they are not put in a list.
        let first = next()?;
        let mut rest = Vec::new();
        for _ in 1..count {
            rest.push(next()?);
        }
        Ok(self.change(is_global, root, first, rest, change))
    }

    fn change(
        &mut self,
        is_global: bool,
        root: usize,
        first: Step,
        mut rest: Vec<Step>,
        change: Change,
    ) -> Result<(), Signal> {
        let last = rest.pop();
        let (walked, last) = match last {
            Some(last) => (Some(first), last),
            None => (None, first),
        };
        let slots = if is_global { &mut self.globals } else { &mut self.locals };
        let slot = slots.get_mut(root).ok_or_else(|| Signal::null_operation_error("."))?;
        let mut is_constant = slot.modifier.constant;
        let mut value = &mut slot.value;
        // Whether the value is the variable itself, and whether it is inside a collection.
        let (mut is_variable, mut is_in_collection) = (true, false);
        for step in walked.iter().chain(&rest).map(Some).chain([None]) {
            for links in 0.. {
                let Value::Reference(reference) = value else { break };
                if links == MAX_REFERENCE_CHAIN {
                    return Err(dangling_reference_error());
                }
                let index = reference.index.ok_or_else(|| Signal::null_operation_error("*"))?;
                let path = reference.path.clone();
                let slot = if index & GLOBAL_REF_TAG != 0 {
                    self.globals.get_mut((index & !GLOBAL_REF_TAG) as usize)
                } else {
                    self.locals.get_mut(index as usize)
                };
                let slot = slot.ok_or_else(dangling_reference_error)?;
                is_constant = slot.modifier.constant;
                is_variable = path.is_empty();
                is_in_collection = path.iter().any(|step| !matches!(step, ReferenceStep::Field(_)));
                value = &mut slot.value;
                for step in &path {
                    value = step_mut(value, step)?;
                }
            }
            let Some(step) = step else { break };
            match step {
                Step::Dereference => continue,
                Step::Field(index) => value = field_mut(value, *index)?,
                Step::Element(index) => {
                    is_in_collection = true;
                    value = element_mut(value, index)?;
                }
            }
            is_variable = false;
        }
        // The elements of a constant collection are constant too.
        if is_constant && is_in_collection {
            return Err(Signal::constant_operation_error("="));
        }
        match last {
            Step::Field(index) => {
                let field = field_mut(value, index)?;
                *field = match change {
                    Change::Value(value) => value.value,
                    Change::Operation(operator, right) => operate(operator, field, &right)?,
                };
                Ok(())
            }
            Step::Element(index) => {
                if is_constant && is_variable {
                    return Err(Signal::error(
                        errors::CONSTANT_ASSIGN_ERROR,
                        "Cannot assign to an index of a constant collection",
                    ));
                }
                let right = match change {
                    Change::Value(value) => value,
                    Change::Operation(operator, right) => {
                        Element::init(operate(operator, element_mut(value, &index)?, &right)?)
                    }
                };
                assign_element(value, &index, right)
            }
            Step::Dereference => Err(dangling_reference_error()),
        }
    }
}

/// Whether both are simple values of one type, which can replace each other.
#[inline(always)]
fn is_same_scalar(left: &Value, right: &Value) -> bool {
    matches!(
        (left, right),
        (Value::Integer(Some(_)), Value::Integer(Some(_)))
            | (Value::UnsignedInteger(Some(_)), Value::UnsignedInteger(Some(_)))
            | (Value::Float(Some(_)), Value::Float(Some(_)))
            | (Value::Boolean(Some(_)), Value::Boolean(Some(_)))
            | (Value::String(Some(_)), Value::String(Some(_)))
    )
}

/// `value operator right`.
#[inline]
fn operate(operator: ApicaBytecode, value: &Value, right: &Element) -> Result<Value, Signal> {
    if let Some((left, right)) = Number::from_value(value).zip(Number::from_value(&right.value))
        && let Some(result) = calculate(operator, left, right)
    {
        return Ok(result.into());
    }
    ops::binary(operator, &Element::init(value.clone()), right)
        .unwrap_or_else(|| Err(Signal::error(errors::TYPE_ERROR, UNKNOWN_OPERATOR_MESSAGE)))
        .map(|result| result.value)
}

const UNKNOWN_OPERATOR_MESSAGE: &str = "Unknown operator in a fused instruction";

/// `collection[index] = right`.
#[inline]
fn assign_element(collection: &mut Value, index: &Element, right: Element) -> Result<(), Signal> {
    // An element of a list that keeps its type.
    if let Some(element) = item_mut(collection, index)
        && is_same_scalar(element, &right.value)
    {
        *element = right.value;
        return Ok(());
    }
    let mut target = Element {
        value: std::mem::replace(collection, Value::Null),
        modifier: ElementModifier::default(),
    };
    let result = ops::index_assign(&mut target, index, &right);
    *collection = target.value;
    result
}

/// Position of `index` in a list of `length` elements when it is one, the most common case.
#[inline(always)]
fn position(index: &Element, length: usize) -> Option<usize> {
    let position = match index.value {
        Value::UnsignedInteger(Some(index)) => usize::try_from(index).ok()?,
        Value::Integer(Some(index)) => usize::try_from(index).ok()?,
        _ => return None,
    };
    (position < length).then_some(position)
}

#[inline(always)]
fn item_mut<'a>(collection: &'a mut Value, index: &Element) -> Option<&'a mut Value> {
    let Value::List(list) = collection else { return None };
    let items = list.items.as_mut()?;
    let position = position(index, items.len())?;
    items.get_mut(position)
}

#[inline(always)]
fn element<'a>(collection: &'a Value, index: &Element) -> Result<&'a Value, Signal> {
    if let Value::List(list) = collection
        && let Some(items) = &list.items
        && let Some(position) = position(index, items.len())
    {
        return Ok(&items[position]);
    }
    ops::element(collection, index)
}

#[inline(always)]
fn element_mut<'a>(collection: &'a mut Value, index: &Element) -> Result<&'a mut Value, Signal> {
    if let Value::List(list) = &*collection
        && let Some(position) = list.items.as_ref().and_then(|items| position(index, items.len()))
        && let Value::List(list) = collection
    {
        return list.items.as_mut().map(|items| &mut items[position]).ok_or_else(dangling_reference_error);
    }
    ops::element_mut(collection, index)
}

/// Attribute `index` of the instance `value`.
#[inline(always)]
fn field(value: &Value, index: u16) -> Result<&Value, Signal> {
    if let Value::Struct(instance) = value
        && let Some(fields) = &instance.fields
        && let Some((_, value)) = fields.get(index as usize)
    {
        return Ok(value);
    }
    Err(field_error(value, index))
}

fn step_to<'a>(value: &'a Value, step: &ReferenceStep) -> Result<&'a Value, Signal> {
    match (step, value) {
        (ReferenceStep::Item(index), Value::List(list)) => list.items.as_ref().and_then(|items| items.get(*index)),
        (ReferenceStep::Key(key), Value::Dict(dict)) => dict.entries.as_ref().and_then(|entries| entries.get(key)),
        _ => None,
    }
    .ok_or_else(|| missing_step_error(step))
}

fn dereference_error(value: &Value) -> Signal {
    if value.is_null() {
        Signal::null_operation_error("*")
    } else {
        Signal::error(errors::DEREFERENCE_ERROR, "Cannot dereference non-reference")
    }
}
