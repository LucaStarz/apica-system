//! The instructions on numbers that loops are made of, run by a small loop of their own: it keeps
//! no more than it needs at hand, which the main one, with every instruction, cannot do.

use crate::vm::machine::places::Memory;
use apica_common::bytecodes::{ApicaBytecode, OperandKind};
use apica_common::operations::numbers::{Number, NumberResult, TypedOperator, calculate};
use apica_common::results::Element;
use apica_common::utils::boolean_state;
use apica_common::values::Value;

const OPERATION: u8 = ApicaBytecode::Operation as u8;
const JUMP_ON_OPERATION: u8 = ApicaBytecode::JumpOnOperation as u8;
const UPDATE_VARIABLE: u8 = ApicaBytecode::UpdateVariable as u8;
const COMPUTE: u8 = ApicaBytecode::Compute as u8;
const STEP_LOOP: u8 = ApicaBytecode::StepLoop as u8;
const JUMP: u8 = ApicaBytecode::Jump as u8;
const LOOP_BACK: u8 = ApicaBytecode::LoopBack as u8;

const STACK: u8 = OperandKind::Stack as u8;
const LOCAL: u8 = OperandKind::Local as u8;
const GLOBAL: u8 = OperandKind::Global as u8;
const SMALL_UINT: u8 = OperandKind::SmallUint as u8;
const UINT: u8 = OperandKind::Uint as u8;
const INT: u8 = OperandKind::Int as u8;
const SMALL_INT: u8 = OperandKind::SmallInt as u8;
const FLOAT: u8 = OperandKind::Float as u8;
const PLACE: u8 = OperandKind::Place as u8;

/// High half of the typed operators (see `TypedOperator`).
const INTS: u8 = 0x80;
const UINTS: u8 = 0x90;
const FLOATS: u8 = 0xA0;

/// What the instructions work on.
pub struct Registers<'a> {
    pub code: &'a [u8],
    /// The variables of the function being run.
    pub locals: &'a mut [Element],
    pub globals: &'a mut [Element],
    pub stack: &'a mut Vec<Element>,
    pub max_stack: usize,
}

/// An operand: its kind, the offset of its bytes, and the number of operands on the stack over it.
type Place = (u8, usize, usize);

#[inline(always)]
fn read_u16(code: &[u8], at: usize) -> Option<u16> {
    code.get(at..at + 2).and_then(|bytes| bytes.try_into().ok()).map(u16::from_le_bytes)
}

#[inline(always)]
fn read_u32(code: &[u8], at: usize) -> Option<usize> {
    code.get(at..at + 4).and_then(|bytes| bytes.try_into().ok()).map(|bytes| u32::from_le_bytes(bytes) as usize)
}

#[inline(always)]
fn read_u64(code: &[u8], at: usize) -> Option<u64> {
    code.get(at..at + 8).and_then(|bytes| bytes.try_into().ok()).map(u64::from_le_bytes)
}

impl Registers<'_> {
    #[inline(always)]
    fn size(&self, kind: u8, at: usize) -> Option<usize> {
        Some(match kind {
            LOCAL | GLOBAL | SMALL_UINT | SMALL_INT => 2,
            STACK => 0,
            UINT | INT | FLOAT => 8,
            PLACE => 1 + *self.code.get(at)? as usize,
            _ => return None,
        })
    }

    /// The operand as a value, when it is one.
    #[inline(always)]
    fn value(&self, (kind, at, above): Place) -> Option<&Value> {
        let element = match kind {
            LOCAL => self.locals.get(read_u16(self.code, at)? as usize)?,
            STACK => self.stack.get(self.stack.len().checked_sub(above + 1)?)?,
            GLOBAL => self.globals.get(read_u16(self.code, at)? as usize)?,
            _ => return None,
        };
        Some(&element.value)
    }

    #[inline(always)]
    fn int(&self, operand: Place) -> Option<i64> {
        match operand.0 {
            SMALL_INT => read_u16(self.code, operand.1).map(|v| i64::from(v as i16)),
            SMALL_UINT => read_u16(self.code, operand.1).map(i64::from),
            INT | UINT => read_u64(self.code, operand.1).map(|v| v as i64),
            PLACE => self.read_other(operand)?.as_int(),
            _ => match self.value(operand)? {
                Value::Integer(Some(v)) => Some(*v),
                Value::UnsignedInteger(Some(v)) => Some(*v as i64),
                _ => None,
            },
        }
    }

    #[inline(always)]
    fn uint(&self, operand: Place) -> Option<u64> {
        match operand.0 {
            SMALL_UINT => read_u16(self.code, operand.1).map(u64::from),
            UINT => read_u64(self.code, operand.1),
            PLACE => self.read_other(operand)?.as_uint(),
            _ => match self.value(operand)? {
                Value::UnsignedInteger(Some(v)) => Some(*v),
                _ => None,
            },
        }
    }

    #[inline(always)]
    fn float(&self, operand: Place) -> Option<f64> {
        match operand.0 {
            FLOAT => read_u64(self.code, operand.1).map(f64::from_bits),
            SMALL_UINT | SMALL_INT | UINT | INT | PLACE => self.read_other(operand).map(Number::as_f64),
            _ => match self.value(operand)? {
                Value::Float(Some(v)) => Some(*v),
                value => Number::from_value(value).map(Number::as_f64),
            },
        }
    }

    #[inline(never)]
    fn read_other(&self, (kind, at, above): Place) -> Option<Number> {
        match kind {
            SMALL_UINT => read_u16(self.code, at).map(|v| Number::Uint(v.into())),
            SMALL_INT => read_u16(self.code, at).map(|v| Number::Int((v as i16).into())),
            UINT => read_u64(self.code, at).map(Number::Uint),
            INT => read_u64(self.code, at).map(|v| Number::Int(v as i64)),
            FLOAT => read_u64(self.code, at).map(|v| Number::Float(f64::from_bits(v))),
            PLACE => {
                let memory = Memory {
                    code: self.code,
                    frame: self.locals,
                    // A reference can designate another frame, and a text index needs the table:
                    // both are left to the main loop.
                    locals: None,
                    globals: self.globals,
                    stack: self.stack,
                    texts: &[],
                };
                Number::from_value(memory.place(at, above).ok()?.ok()?)
            }
            _ => Number::from_value(self.value((kind, at, above))?),
        }
    }

    /// Result of an operator that is not typed.
    #[inline(never)]
    fn calculate(&self, operator: u8, left: Place, right: Place) -> Option<NumberResult> {
        if TypedOperator::is_typed(operator) {
            return None;
        }
        calculate(ApicaBytecode::from_u8(operator)?, self.read_other(left)?, self.read_other(right)?)
    }

    /// Truth of `left operator right`.
    #[inline(always)]
    fn truth(&self, operator: u8, left: Place, right: Place) -> Option<bool> {
        match operator & 0xF0 {
            INTS => TypedOperator::compare(operator, self.int(left)?, self.int(right)?),
            UINTS => TypedOperator::compare(operator, self.uint(left)?, self.uint(right)?),
            FLOATS => TypedOperator::compare(operator, self.float(left)?, self.float(right)?),
            _ => match self.calculate(operator, left, right)? {
                NumberResult::Truth(truth) => Some(truth),
                NumberResult::Number(number) => Some(boolean_state(&number.into())),
            },
        }
    }

    /// `variable = left operator right`, when the variable is a number of the type of the result,
    /// which it nearly always is.
    #[inline(always)]
    fn store(&mut self, operator: u8, is_global: bool, slot: usize, left: Place, right: Place) -> Option<()> {
        macro_rules! store {
            ($variant:ident, $read:ident) => {{
                let result = TypedOperator::$read(operator, self.$read(left)?, self.$read(right)?)?;
                let target = if is_global { self.globals.get_mut(slot)? } else { self.locals.get_mut(slot)? };
                match &mut target.value {
                    Value::$variant(Some(value)) if !target.modifier.constant => *value = result,
                    _ => return None,
                }
                Some(())
            }};
        }
        match operator & 0xF0 {
            INTS => store!(Integer, int),
            UINTS => store!(UnsignedInteger, uint),
            FLOATS => store!(Float, float),
            _ => {
                let result = self.calculate(operator, left, right)?;
                let target = if is_global { self.globals.get_mut(slot)? } else { self.locals.get_mut(slot)? };
                store(target, result)
            }
        }
    }

    /// The operands `<u8 kinds> <left> <right>` at `at`, and the offset after them.
    #[inline(always)]
    fn operands(&self, at: usize) -> Option<(Place, Place, usize)> {
        let kinds = *self.code.get(at)?;
        let (left, right) = (kinds & 0x0F, kinds >> 4);
        let left_at = at + 1;
        let right_at = left_at + self.size(left, left_at)?;
        let end = right_at + self.size(right, right_at)?;
        Some(((left, left_at, usize::from(right == STACK)), (right, right_at, 0), end))
    }

    /// Removes the operands that were on the stack.
    #[inline(always)]
    fn pop(&mut self, left: Place, right: Place) {
        let count = usize::from(left.0 == STACK) + usize::from(right.0 == STACK);
        if count > 0 {
            self.stack.truncate(self.stack.len() - count);
        }
    }
}

/// `target = result` when the variable is a number of the same type, which it nearly always is.
#[inline(always)]
fn store(target: &mut Element, result: NumberResult) -> Option<()> {
    if target.modifier.constant {
        return None;
    }
    match (&mut target.value, result) {
        (Value::Integer(Some(value)), NumberResult::Number(Number::Int(result))) => *value = result,
        (Value::UnsignedInteger(Some(value)), NumberResult::Number(Number::Uint(result))) => *value = result,
        (Value::Float(Some(value)), NumberResult::Number(Number::Float(result))) => *value = result,
        _ => return None,
    }
    Some(())
}

/// Runs instructions from `pc` to `end` until one that is not on numbers, or that has to be run by
/// the main loop: it fails, or the time left has to be checked. Returns its offset.
#[inline(never)]
pub fn run(registers: &mut Registers, mut pc: usize, end: usize, fuel: &mut u64) -> usize {
    while pc < end && *fuel != 0 && *fuel & 0x3FF != 1 {
        let Some(next) = step(registers, pc) else {
            break;
        };
        pc = next;
        *fuel -= 1;
    }
    pc
}

/// Runs the instruction at `pc` and returns the offset of the next one. `None`, changing nothing,
/// when the main loop has to run it.
#[inline(always)]
fn step(registers: &mut Registers, pc: usize) -> Option<usize> {
    let code = registers.code;
    match *code.get(pc)? {
        STEP_LOOP => {
            // Operator, slot, comparison, kinds, step, limit, distance.
            let (operator, comparison) = (*code.get(pc + 1)?, *code.get(pc + 4)?);
            let slot = read_u16(code, pc + 2)? as usize;
            let (step, limit, distance_at) = registers.operands(pc + 5)?;
            let after = distance_at + 4;
            let start = after.checked_sub(read_u32(code, distance_at)?)?;
            let variable = (LOCAL, pc + 2, 0);
            let before = Number::from_value(&registers.locals.get(slot)?.value)?;
            registers.store(operator, false, slot, variable, step)?;
            match registers.truth(comparison, variable, limit) {
                Some(true) => Some(start),
                Some(false) => Some(after),
                // The main loop does it all again.
                None => {
                    registers.locals.get_mut(slot)?.value = before.into();
                    None
                }
            }
        }
        JUMP_ON_OPERATION => {
            let (left, right, at) = registers.operands(pc + 3)?;
            let truth = registers.truth(*code.get(pc + 1)?, left, right)?;
            let distance = read_u32(code, at)?;
            registers.pop(left, right);
            Some(at + 4 + if truth == (*code.get(pc + 2)? != 0) { distance } else { 0 })
        }
        UPDATE_VARIABLE => {
            let is_global = *code.get(pc + 2)? != 0;
            let slot = read_u16(code, pc + 3)? as usize;
            let right = (*code.get(pc + 5)?, pc + 6, 0);
            let after = pc + 6 + registers.size(right.0, right.1)?;
            let left = (if is_global { GLOBAL } else { LOCAL }, pc + 3, 0);
            registers.store(*code.get(pc + 1)?, is_global, slot, left, right)?;
            registers.pop(left, right);
            Some(after)
        }
        COMPUTE => {
            let slot = read_u16(code, pc + 2)? as usize;
            let (left, right, after) = registers.operands(pc + 4)?;
            registers.store(*code.get(pc + 1)?, false, slot, left, right)?;
            registers.pop(left, right);
            Some(after)
        }
        OPERATION => {
            let operator = *code.get(pc + 1)?;
            let (left, right, after) = registers.operands(pc + 2)?;
            let value = match operator & 0xF0 {
                INTS if !TypedOperator::is_comparison(operator) => {
                    Value::Integer(TypedOperator::int(operator, registers.int(left)?, registers.int(right)?))
                }
                FLOATS if !TypedOperator::is_comparison(operator) => {
                    Value::Float(TypedOperator::float(operator, registers.float(left)?, registers.float(right)?))
                }
                UINTS if !TypedOperator::is_comparison(operator) => {
                    Value::UnsignedInteger(TypedOperator::uint(operator, registers.uint(left)?, registers.uint(right)?))
                }
                INTS | UINTS | FLOATS => Value::Boolean(registers.truth(operator, left, right)),
                _ => registers.calculate(operator, left, right)?.into(),
            };
            // The main loop gives the result that the typed operator does not.
            if value.is_null() || registers.stack.len() >= registers.max_stack {
                return None;
            }
            registers.pop(left, right);
            registers.stack.push(Element::init(value));
            Some(after)
        }
        JUMP => Some(pc + 5 + read_u32(code, pc + 1)?),
        LOOP_BACK => (pc + 5).checked_sub(read_u32(code, pc + 1)?),
        _ => None,
    }
}
