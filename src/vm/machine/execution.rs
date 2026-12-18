//! The loop that runs the instructions.

use std::sync::atomic::Ordering;
use apica_common::operations as ops;
use apica_common::bytecodes::{
    ApicaBytecode, EntrypointBytecode, OperandKind, SpecificationBytecode, TypeBytecode,
};
use apica_common::operations::numbers::{Number, TypedOperator, calculate};
use apica_common::results::{Element, ElementModifier, OperationResult, Signal};
use apica_common::utils::boolean_state;
use apica_common::values::{ReferenceValue, Text, Value};
use crate::host::Host;
use crate::vm::builtins::clamp_dimension;
use crate::vm::machine::numbers::Registers;
use crate::vm::machine::places::Change;
use crate::vm::machine::switch_table::SwitchTable;
use crate::vm::program::discovery::read_spec_value;
use crate::vm::program::reader::{BytecodeReader, VmError, VmFailure};
use super::{MAX_STACK_SIZE, Operand, UNKNOWN_OPERATOR, VirtualMachine};
use super::calls::CallResult;
use super::references::dangling_reference_error;

/// Whether `numbers::run` can run `op`.
#[inline(always)]
const fn is_on_numbers(op: ApicaBytecode) -> bool {
    matches!(
        op,
        ApicaBytecode::Operation
            | ApicaBytecode::JumpOnOperation
            | ApicaBytecode::UpdateVariable
            | ApicaBytecode::Compute
            | ApicaBytecode::StepLoop
            | ApicaBytecode::LoopBack
    )
}

impl VirtualMachine {
    /// Stores a number in the global variable (or what it holds) that `target` designates.
    pub(super) fn store_number(&mut self, target: &ReferenceValue, value: f64) -> OperationResult {
        if target.path.is_empty() {
            let element = target.index.and_then(|index| self.resolve_ref_mut(index));
            return super::timers::store(element.ok_or_else(dangling_reference_error)?, value);
        }
        let place = self.resolve_mutable_target(target)?;
        let mut element = Element::init(std::mem::replace(place, Value::Null));
        let result = super::timers::store(&mut element, value);
        *place = element.value;
        result
    }

    /// A text of the table, shared.
    #[inline(always)]
    pub(super) fn text(&self, index: u16) -> Result<Text, VmError> {
        self.texts.get(index as usize).cloned().ok_or(VmError::CorruptedBytecode("Unknown text"))
    }

    /// Reads the operands of a fused instruction: `pc` is the byte before their kinds, then the
    /// one after them.
    #[inline]
    fn read_operands(&mut self, pc: &mut usize) -> Result<Result<(Operand, Operand), Signal>, VmError> {
        let mut r = BytecodeReader::new(&self.code, *pc + 1);
        let (left, right) = r.read_operand_kinds()?;
        let left_at = r.pc;
        let right_at = left_at + r.operand_size(left, left_at)?;
        *pc = right_at + r.operand_size(right, right_at)?;
        // The right operand is on top of the stack.
        let right = self.read_operand(right, right_at)?;
        let left = self.read_operand(left, left_at)?;
        Ok(left.and_then(|left| right.map(|right| (left, right))))
    }

    /// `local = left operator right`, whatever the values are.
    fn compute(&mut self, operator: u8, slot: u16, operands: &(Operand, Operand)) -> Result<Result<(), Signal>, VmError> {
        let result = self.operate(operator, operands)?;
        let target = self.get_local_mut(slot)?;
        Ok(result.and_then(|result| {
            if matches!(target.value, Value::Null) {
                target.value = result.value;
                return Ok(());
            }
            ops::assign_owned(target, result)
        }))
    }

    #[inline]
    fn read_operand(&mut self, kind: OperandKind, at: usize) -> Result<Result<Operand, Signal>, VmError> {
        let mut r = BytecodeReader::new(&self.code, at);
        Ok(Ok(match kind {
            OperandKind::Stack => Operand::Value(self.pop()?),
            OperandKind::Local => {
                let slot = r.read_u16()?;
                self.get_local_mut(slot)?;
                Operand::Local(self.locals_base() + slot as usize)
            }
            OperandKind::Global => {
                let slot = r.read_u16()?;
                self.get_global_mut(slot)?;
                Operand::Global(slot as usize)
            }
            OperandKind::Place => {
                return Ok(self.memory().place(at, 0)?.map(|value| Operand::Value(Element::init(value.clone()))));
            }
            _ => Operand::Value(self.memory().constant(kind, at)?),
        }))
    }

    /// Result of the operator whose opcode is `operator`.
    #[inline]
    pub(super) fn operate(&self, operator: u8, (left, right): &(Operand, Operand)) -> Result<OperationResult, VmError> {
        let element = |operand| match operand {
            &Operand::Local(index) => &self.locals[index],
            &Operand::Global(index) => &self.globals[index],
            Operand::Value(element) => element,
        };
        TypedOperator::opcode(operator)
            .and_then(|operator| ops::binary(operator, element(left), element(right)))
            .ok_or(UNKNOWN_OPERATOR)
    }

    pub(super) fn execute_range(
        &mut self,
        start_pc: usize,
        end_pc: usize,
        host: &mut dyn Host,
    ) -> Result<(), VmFailure> {
        self.execute_at_depth(start_pc, end_pc, self.call_frames.len(), host)
    }

    pub(super) fn execute_at_depth(
        &mut self,
        start_pc: usize,
        end_pc: usize,
        base_depth: usize,
        host: &mut dyn Host,
    ) -> Result<(), VmFailure> {
        let mut instruction = start_pc;
        self.execute(start_pc, end_pc, base_depth, &mut instruction, host).map_err(|error| match error {
            VmError::UnhandledException { .. } => error.into(),
            _ => VmFailure { error, stack_trace: self.stack_trace(instruction) },
        })
    }

    /// Runs the code from `start_pc` to `end_pc`; `instruction` follows the offset of the one being
    /// run. `end_pc` bounds the code being run, not the functions it calls: a function (or a lambda)
    /// can be emitted after it, so the range only ends at `base_depth`, its own number of calls.
    fn execute(
        &mut self,
        start_pc: usize,
        end_pc: usize,
        base_depth: usize,
        instruction: &mut usize,
        host: &mut dyn Host,
    ) -> Result<(), VmError> {
        let mut pc = start_pc;
        let mut fuel = self.fuel_budget;

        while pc < end_pc || self.call_frames.len() > base_depth {
            *instruction = pc;
            if fuel == 0 {
                return Err(VmError::FuelExhausted);
            }
            fuel -= 1;

            if (fuel & 0x3FF) == 0 && self.abort_flag.load(Ordering::Relaxed) {
                return Err(VmError::Aborted);
            }

            let raw_op = {
                let mut r = BytecodeReader::new(&self.code, pc);
                let b = r.read_u8()?;
                pc = r.pc;
                b
            };

            let op = ApicaBytecode::from_u8(raw_op)
                .ok_or(VmError::CorruptedBytecode("Unknown ApicaBytecode"))?;

            if is_on_numbers(op) {
                let end = if self.call_frames.len() > base_depth { self.code.len() } else { end_pc };
                let base = self.locals_base();
                let mut registers = Registers {
                    code: &self.code,
                    locals: self.locals.get_mut(base..).unwrap_or_default(),
                    globals: &mut self.globals,
                    stack: &mut self.stack,
                    max_stack: MAX_STACK_SIZE,
                };
                let next = super::numbers::run(&mut registers, *instruction, end, &mut fuel);
                if next != *instruction {
                    pc = next;
                    continue;
                }
            }

            match op {
                ApicaBytecode::Halt => break,
                ApicaBytecode::NoOperation
                | ApicaBytecode::EnterScope
                | ApicaBytecode::ExitScope => {}

                ApicaBytecode::Specification => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let spec = SpecificationBytecode::from_u16(r.read_u16()?)
                        .ok_or(VmError::CorruptedBytecode("Unknown SpecificationBytecode"))?;
                    read_spec_value(spec, &mut r, &mut self.specs)?;
                    let specs = &self.specs;
                    match spec {
                        SpecificationBytecode::Title => host.set_window_title(&specs.title),
                        SpecificationBytecode::WindowWidth | SpecificationBytecode::WindowHeight => host
                            .set_window_size(clamp_dimension(specs.window_width), clamp_dimension(specs.window_height)),
                        SpecificationBytecode::RendererWidth | SpecificationBytecode::RendererHeight => host
                            .set_logical_size(clamp_dimension(specs.renderer_width), clamp_dimension(specs.renderer_height)),
                        SpecificationBytecode::Id
                        | SpecificationBytecode::Version
                        | SpecificationBytecode::LoggerActivation
                        | SpecificationBytecode::Icon => {}
                    }
                    pc = r.pc;
                }

                ApicaBytecode::Entrypoint => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let entry_raw = r.read_u8()?;
                    let entry = EntrypointBytecode::from_u8(entry_raw)
                        .ok_or(VmError::CorruptedBytecode("Unknown EntrypointBytecode"))?;
                    let body_len = r.read_u32()? as usize;
                    let body_start = r.pc;
                    let body_end = body_start + body_len;
                    if body_end > self.code.len() {
                        return Err(VmError::CorruptedBytecode("Entrypoint body out of bounds"));
                    }
                    self.entrypoints[entry as usize] = Some((body_start, body_end));
                    pc = body_end;
                }

                ApicaBytecode::LoadNull => self.push(Element::init(Value::Null))?,
                ApicaBytecode::LoadTrue => {
                    self.push(Element::init(Value::Boolean(Some(true))))?
                }
                ApicaBytecode::LoadFalse => {
                    self.push(Element::init(Value::Boolean(Some(false))))?
                }

                ApicaBytecode::LoadConst => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let ty_raw = r.read_u8()?;
                    let ty = TypeBytecode::from_u8(ty_raw)
                        .ok_or(VmError::CorruptedBytecode("Unknown constant TypeBytecode"))?;
                    let val = match ty {
                        TypeBytecode::Int => Value::Integer(Some(r.read_u64()? as i64)),
                        TypeBytecode::UnsignedInt => Value::UnsignedInteger(Some(r.read_u64()?)),
                        TypeBytecode::Float => Value::Float(Some(r.read_f64()?)),
                        TypeBytecode::Char => Value::Character(Some(r.read_u32()?)),
                        TypeBytecode::String => Value::string(r.read_str()?),
                        _ => return Err(VmError::CorruptedBytecode("Invalid LoadConst type")),
                    };
                    pc = r.pc;
                    self.push(Element::init(val))?;
                }

                ApicaBytecode::LoadSmall => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let ty = TypeBytecode::from_u8(r.read_u8()?);
                    let small = r.read_u16()? as i16;
                    pc = r.pc;
                    let value = match ty {
                        Some(TypeBytecode::Int) => Value::Integer(Some(small.into())),
                        Some(TypeBytecode::UnsignedInt) => Value::UnsignedInteger(Some(i64::from(small) as u64)),
                        Some(TypeBytecode::Float) => Value::Float(Some(small.into())),
                        Some(TypeBytecode::Char) => Value::Character(Some(i32::from(small) as u32)),
                        _ => return Err(VmError::CorruptedBytecode("Invalid LoadSmall type")),
                    };
                    self.push(Element::init(value))?;
                }

                ApicaBytecode::TextTable => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let count = r.read_u16()?;
                    self.texts.clear();
                    for _ in 0..count {
                        self.texts.push(r.read_str()?.into());
                    }
                    pc = r.pc;
                }
                ApicaBytecode::LoadText => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let index = r.read_u16()?;
                    pc = r.pc;
                    let text = self.text(index)?;
                    self.push(Element::init(Value::String(Some(text))))?;
                }

                ApicaBytecode::Operation => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let operator = r.read_u8()?;
                    let result = match self.read_operands(&mut pc)? {
                        Ok(operands) => self.operate(operator, &operands)?,
                        Err(signal) => Err(signal),
                    };
                    match result {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::JumpOnOperation => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let operator = r.read_u8()?;
                    let expected = r.read_bool()?;
                    pc += 1;
                    let operands = self.read_operands(&mut pc)?;
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let distance = r.read_u32()? as usize;
                    pc = r.pc;
                    let result = match operands {
                        Ok(operands) => self.operate(operator, &operands)?,
                        Err(signal) => Err(signal),
                    };
                    match result {
                        Ok(result) if boolean_state(&result.value) == expected => pc += distance,
                        Ok(_) => {}
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::UpdateVariable => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let operator = r.read_u8()?;
                    let is_global = r.read_bool()?;
                    let slot = r.read_u16()?;
                    let kind = OperandKind::from_u8(r.read_u8()?)
                        .ok_or(VmError::CorruptedBytecode("Unknown OperandKind"))?;
                    let right_at = r.pc;
                    pc = right_at + r.operand_size(kind, right_at)?;
                    let right = match self.read_operand(kind, right_at)? {
                        Ok(right) => right,
                        Err(signal) => {
                            self.dispatch_signal(signal, &mut pc)?;
                            continue;
                        }
                    };
                    let place = if is_global {
                        self.get_global_mut(slot)?;
                        Operand::Global(slot as usize)
                    } else {
                        self.get_local_mut(slot)?;
                        Operand::Local(self.locals_base() + slot as usize)
                    };
                    let operands = (place, right);
                    let result = self.operate(operator, &operands)?.and_then(|result| {
                        let target = match operands.0 {
                            Operand::Global(index) => &mut self.globals[index],
                            Operand::Local(index) => &mut self.locals[index],
                            Operand::Value(_) => return Ok(()),
                        };
                        ops::assign_owned(target, result)
                    });
                    if let Err(signal) = result {
                        self.dispatch_signal(signal, &mut pc)?;
                    }
                }

                ApicaBytecode::Compute => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let operator = r.read_u8()?;
                    let slot = r.read_u16()?;
                    pc = r.pc - 1;
                    let result = match self.read_operands(&mut pc)? {
                        Ok(operands) => self.compute(operator, slot, &operands)?,
                        Err(signal) => Err(signal),
                    };
                    if let Err(signal) = result {
                        self.dispatch_signal(signal, &mut pc)?;
                    }
                }
                ApicaBytecode::StepLoop => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let operator = r.read_u8()?;
                    let slot = r.read_u16()?;
                    let comparison = r.read_u8()?;
                    let (step_kind, limit_kind) = r.read_operand_kinds()?;
                    let step = (step_kind, r.pc);
                    let limit = (limit_kind, step.1 + r.operand_size(step_kind, step.1)?);
                    r.pc = limit.1 + r.operand_size(limit_kind, limit.1)?;
                    let distance = r.read_u32()? as usize;
                    pc = r.pc;
                    let start = pc.checked_sub(distance).ok_or(VmError::CorruptedBytecode("Invalid StepLoop distance"))?;
                    let result = match self.read_operand(step.0, step.1)? {
                        Ok(step) => {
                            self.get_local_mut(slot)?;
                            let operands = (Operand::Local(self.locals_base() + slot as usize), step);
                            self.compute(operator, slot, &operands)?
                        }
                        Err(signal) => Err(signal),
                    };
                    if let Err(signal) = result {
                        self.dispatch_signal(signal, &mut pc)?;
                        continue;
                    }
                    let result = match self.read_operand(limit.0, limit.1)? {
                        Ok(limit) => {
                            self.get_local_mut(slot)?;
                            self.operate(comparison, &(Operand::Local(self.locals_base() + slot as usize), limit))?
                        }
                        Err(signal) => Err(signal),
                    };
                    match result {
                        Ok(result) if boolean_state(&result.value) => pc = start,
                        Ok(_) => {}
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::LoadPlace => {
                    let at = pc;
                    pc += BytecodeReader::new(&self.code, at).operand_size(OperandKind::Place, at)?;
                    let value = self.memory().place(at, 0)?.cloned();
                    let stacked = self.stacked_indexes(at)?;
                    self.stack.truncate(self.stack.len() - stacked);
                    match value {
                        Ok(value) => self.push(Element::init(value))?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::StorePlace | ApicaBytecode::UpdatePlace => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let operator = match op {
                        ApicaBytecode::UpdatePlace => Some(TypedOperator::opcode(r.read_u8()?).ok_or(UNKNOWN_OPERATOR)?),
                        _ => None,
                    };
                    let at = r.pc;
                    r.pc += r.operand_size(OperandKind::Place, at)?;
                    let kind = OperandKind::from_u8(r.read_u8()?)
                        .ok_or(VmError::CorruptedBytecode("Unknown OperandKind"))?;
                    let right_at = r.pc;
                    pc = right_at + r.operand_size(kind, right_at)?;
                    let right = self.read_operand(kind, right_at)?.map(|operand| match operand {
                        Operand::Local(index) => Element::init(self.locals[index].value.clone()),
                        Operand::Global(index) => Element::init(self.globals[index].value.clone()),
                        Operand::Value(element) => element,
                    });
                    let result = match right {
                        Ok(right) => self.change_place(at, match operator {
                            Some(operator) => Change::Operation(operator, right),
                            None => Change::Value(right),
                        })?,
                        Err(signal) => Err(signal),
                    };
                    let stacked = self.stacked_indexes(at)?;
                    self.stack.truncate(self.stack.len() - stacked);
                    if let Err(signal) = result {
                        self.dispatch_signal(signal, &mut pc)?;
                    }
                }
                ApicaBytecode::ElementGet => {
                    let index = self.pop()?;
                    let target = self.pop()?;
                    let result = self.through_reference(&target, |collection| ops::index(collection, &index));
                    match result {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::Pop => {
                    let _ = self.pop()?;
                }
                ApicaBytecode::Dup => {
                    let top = self.stack.last().ok_or(VmError::StackUnderflow)?.clone();
                    self.push(top)?;
                }

                ApicaBytecode::DeclareVar | ApicaBytecode::DeclareConst => {
                    let is_const = op == ApicaBytecode::DeclareConst;
                    let (slot, is_global, next_pc) = {
                        let mut r = BytecodeReader::new(&self.code, pc);
                        let s = r.read_u16()?;
                        let g = r.read_bool()?;
                        (s, g, r.pc)
                    };
                    pc = next_pc;

                    let mut init_el = self.pop()?;
                    init_el.modifier = ElementModifier {
                        not_nullable: false,
                        constant: is_const,
                    };
                    if is_global {
                        *self.get_global_mut(slot)? = init_el;
                    } else {
                        *self.get_local_mut(slot)? = init_el;
                    }
                }

                ApicaBytecode::LoadVar => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let slot = r.read_u16()?;
                    pc = r.pc;
                    let el = self.get_local_mut(slot)?.clone();
                    self.push(el)?;
                }
                ApicaBytecode::StoreVar => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let slot = r.read_u16()?;
                    pc = r.pc;
                    let right = self.pop()?;
                    let target = self.get_local_mut(slot)?;
                    if matches!(target.value, Value::Null) {
                        // Not its modifiers: the variable is not constant like `right` may be.
                        target.value = right.value;
                    } else if let Err(signal) = ops::assign_owned(target, right) {
                        self.dispatch_signal(signal, &mut pc)?;
                    }
                }
                ApicaBytecode::LoadGlobal => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let slot = r.read_u16()?;
                    pc = r.pc;
                    let el = self.get_global_mut(slot)?.clone();
                    self.push(el)?;
                }
                ApicaBytecode::StoreGlobal => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let slot = r.read_u16()?;
                    pc = r.pc;
                    let right = self.pop()?;
                    let target = self.get_global_mut(slot)?;
                    if matches!(target.value, Value::Null) {
                        // Not its modifiers: the variable is not constant like `right` may be.
                        target.value = right.value;
                    } else if let Err(signal) = ops::assign_owned(target, right) {
                        self.dispatch_signal(signal, &mut pc)?;
                    }
                }

                ApicaBytecode::Call => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let func_idx = r.read_u16()?;
                    let arg_count = r.read_u8()? as usize;
                    pc = r.pc;

                    let target_pc = *self
                        .functions
                        .get(&func_idx)
                        .ok_or(VmError::UndefinedFunction(func_idx))?;

                    self.enter_function(&mut pc, target_pc, arg_count, CallResult::AsReturned)?;
                }

                ApicaBytecode::BlankReturn => {
                    if let Some((return_pc, result)) = self.return_from_call() {
                        pc = return_pc;
                        match result {
                            CallResult::Value => self.push(Element::init(Value::Null))?,
                            CallResult::Iteration => self.resume_iteration(Element::init(Value::Null), &mut pc)?,
                            CallResult::AsReturned | CallResult::Nothing => {}
                        }
                    } else {
                        break;
                    }
                }
                ApicaBytecode::FilledReturn => {
                    let ret_val = self.pop()?;
                    if let Some((return_pc, result)) = self.return_from_call() {
                        pc = return_pc;
                        match result {
                            CallResult::Nothing => {}
                            CallResult::Iteration => self.resume_iteration(ret_val, &mut pc)?,
                            CallResult::AsReturned | CallResult::Value => self.push(ret_val)?,
                        }
                    } else {
                        self.push(ret_val)?;
                        break;
                    }
                }

                ApicaBytecode::SwitchTable => {
                    let id = {
                        let mut r = BytecodeReader::new(&self.code, pc);
                        let id = r.read_u16()? as usize;
                        pc = r.pc;
                        id
                    };
                    if self.switch_tables.get(id).is_none_or(Option::is_none) {
                        let table = SwitchTable::decode(&self.code, pc, &self.texts)?;
                        if self.switch_tables.len() <= id {
                            self.switch_tables.resize_with(id + 1, || None);
                        }
                        self.switch_tables[id] = Some(table);
                    }
                    let value = self.pop()?;
                    let table = self.switch_tables[id].as_ref().ok_or(VmError::CorruptedBytecode("SwitchTable"))?;
                    pc += table.length + table.distance(&value.value) as usize;
                }
                ApicaBytecode::BuiltinMethodCallThrough | ApicaBytecode::LoadFunction
                | ApicaBytecode::Lambda | ApicaBytecode::CallValue | ApicaBytecode::Unpack
                | ApicaBytecode::BuiltinFunctionCall
                | ApicaBytecode::BuiltinFunctionCallSpread | ApicaBytecode::BuiltinMethodCall
                | ApicaBytecode::BuiltinMethodCallWithArguments
                | ApicaBytecode::BuiltinMethodCallOnPlace | ApicaBytecode::MemberAccess
                | ApicaBytecode::ConditionalMemberAccess => self.run_call(op, &mut pc, host)?,

                ApicaBytecode::Add
                | ApicaBytecode::Subtract
                | ApicaBytecode::Multiply
                | ApicaBytecode::Divide
                | ApicaBytecode::Modulo
                | ApicaBytecode::LeftShift
                | ApicaBytecode::RightShift
                | ApicaBytecode::BitwiseAnd
                | ApicaBytecode::BitwiseOr
                | ApicaBytecode::BitwiseXor
                | ApicaBytecode::Equals
                | ApicaBytecode::NotEquals
                | ApicaBytecode::LessThan
                | ApicaBytecode::LessOrEquals
                | ApicaBytecode::GreaterThan
                | ApicaBytecode::GreaterOrEquals => {
                    let right = self.pop()?;
                    let left = self.pop()?;
                    if let Some((left, right)) = Number::from_value(&left.value).zip(Number::from_value(&right.value))
                        && let Some(result) = calculate(op, left, right)
                    {
                        self.push(Element::init(result.into()))?;
                        continue;
                    }
                    match ops::binary(op, &left, &right).ok_or(UNKNOWN_OPERATOR)? {
                        Ok(el) => self.push(el)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::Assign | ApicaBytecode::IndexAccess
                | ApicaBytecode::IndexAssign | ApicaBytecode::Negate
                | ApicaBytecode::BitwiseNot | ApicaBytecode::LogicalNot
                | ApicaBytecode::LeftIncrement | ApicaBytecode::RightIncrement
                | ApicaBytecode::LeftDecrement | ApicaBytecode::RightDecrement
                | ApicaBytecode::AddAssignment | ApicaBytecode::SubtractAssignment
                | ApicaBytecode::MultiplyAssignment | ApicaBytecode::DivideAssignment
                | ApicaBytecode::ModuloAssignment | ApicaBytecode::LeftShiftAssignment
                | ApicaBytecode::RightShiftAssignment | ApicaBytecode::BitwiseAndAssignment
                | ApicaBytecode::BitwiseOrAssignment | ApicaBytecode::BitwiseXorAssignment
                | ApicaBytecode::Cast | ApicaBytecode::ReferenceOf
                | ApicaBytecode::Dereference => self.run_operator(op, &mut pc)?,

                ApicaBytecode::Typeof => {}

                ApicaBytecode::Jump => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let dist = r.read_u32()? as usize;
                    pc = r.pc + dist;
                }
                ApicaBytecode::JumpIfFalse => {
                    let (dist, next_pc) = {
                        let mut r = BytecodeReader::new(&self.code, pc);
                        (r.read_u32()? as usize, r.pc)
                    };
                    let cond = self.pop()?;
                    pc = if !boolean_state(&cond.value) {
                        next_pc + dist
                    } else {
                        next_pc
                    };
                }
                ApicaBytecode::JumpIfTrue => {
                    let (dist, next_pc) = {
                        let mut r = BytecodeReader::new(&self.code, pc);
                        (r.read_u32()? as usize, r.pc)
                    };
                    let cond = self.pop()?;
                    pc = if boolean_state(&cond.value) {
                        next_pc + dist
                    } else {
                        next_pc
                    };
                }
                ApicaBytecode::JumpIfNotNull => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let dist = r.read_u32()? as usize;
                    pc = r.pc;
                    if self.stack.last().ok_or(VmError::StackUnderflow)?.value.is_null() {
                        self.pop()?;
                    } else {
                        pc += dist;
                    }
                }
                ApicaBytecode::LoopBack => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let dist = r.read_u32()? as usize;
                    pc = r
                        .pc
                        .checked_sub(dist)
                        .ok_or(VmError::CorruptedBytecode("Invalid LoopBack distance"))?;
                }
                ApicaBytecode::TryBegin | ApicaBytecode::TryEnd | ApicaBytecode::Throw
                | ApicaBytecode::BuildError => self.run_error(op, &mut pc)?,
                ApicaBytecode::BuildType | ApicaBytecode::BuildList
                | ApicaBytecode::BuildStruct | ApicaBytecode::BuildNamedStruct
                | ApicaBytecode::FieldGet | ApicaBytecode::FieldRef
                | ApicaBytecode::ElementRef | ApicaBytecode::FieldSet
                | ApicaBytecode::BuildIterator | ApicaBytecode::NextElement
                | ApicaBytecode::BuildDict => self.run_data(op, &mut pc)?,
            }
        }

        Ok(())
    }
}
