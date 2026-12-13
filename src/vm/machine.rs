pub use crate::vm::specs::AppSpecs;

use crate::host::Host;
use crate::vm::builtins::{
    VmRights, clamp_dimension, eval_builtin_function, eval_builtin_method, eval_member_access,
    iterator_items,
};
use crate::vm::timers::{self, Due, Timers, is_timer_function};
use crate::vm::discovery::{discover_functions, read_spec_value};
use crate::vm::reader::{BytecodeReader, HIDDEN_CALLS_MARK, VmError, VmFailure};
use apica_common::bytecodes::debug::DebugInfo;
use apica_common::bytecodes::{
    ApicaBytecode, BuiltinFunctionBytecode, BuiltinMethodBytecode, EntrypointBytecode, OperandKind,
    SpecificationBytecode, TypeBytecode,
};
use apica_common::operations as ops;
use apica_common::operations::numbers::{Number, NumberResult, calculate};
use apica_common::operations::read_methods::{dict_key_order, group_by_keys};
use apica_common::results::{Element, ElementModifier, OperationResult, Signal};
use apica_common::utils::boolean_state;
use apica_common::values::dict_value::{DictKey, DictValue};
use apica_common::values::{
    ErrorValue, FunctionValue, ListValue, ReferenceStep, ReferenceValue, StructValue, Text, TypeValue, Value,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use apica_common::bytecodes::format::BYTECODE_VERSION;
use apica_common::constants::errors;

pub const DEFAULT_FRAME_FUEL: u64 = 5_000_000;
const MAX_STACK_SIZE: usize = 16_384;
/// Minimum number of local slots reserved for each call frame. A frame that uses more
/// slots grows, and its callees get their frame after its last used slot.
const LOCAL_SLOTS_PER_FRAME: usize = 256;
/// Maximum number of nested calls, so that runaway recursion fails cleanly instead of
/// exhausting the host memory.
const MAX_CALL_DEPTH: usize = 8_192;
/// Calls shown at each end of a stack trace; those in between are only counted.
const TRACE_INNER_CALLS: usize = 16;
const TRACE_OUTER_CALLS: usize = 4;
/// Tag bit of a reference to a global slot. References are stored as `u32`.
const GLOBAL_REF_TAG: u32 = 1 << 31;

#[derive(Debug, Clone, Copy)]
struct CallFrame {
    return_pc: usize,
    locals_base: usize,
    /// Height of the stack under the arguments: the return drops whatever the callee
    /// left above it.
    stack_base: usize,
    result: CallResult,
}

/// What a call leaves on the caller's stack when it returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CallResult {
    /// `Call`: whatever the callee returns (nothing after a blank return).
    AsReturned,
    /// `CallValue` used as a value: exactly one value, `null` after a blank return.
    Value,
    /// `CallValue` used as a statement: nothing, a returned value is dropped.
    Nothing,
    /// A call made by a list method (`Iteration`), which takes the returned value.
    Iteration,
}

/// An operand of a fused instruction: a variable, read where it is, or a value.
enum Operand {
    Local(usize),
    Global(usize),
    Value(Element),
}

const UNKNOWN_OPERATOR: VmError = VmError::CorruptedBytecode("Unknown operator in a fused instruction");

/// A list method calling its function on each element (`map`, `filter`, `sortBy`…).
/// Each call is an ordinary call frame, so that fuel, exceptions and the call depth work
/// as everywhere else; its return goes on with the next element.
struct Iteration {
    method: BuiltinMethodBytecode,
    items: Vec<Value>,
    /// Elements of the other list (`zip`).
    others: Vec<Value>,
    /// Result so far (`reduce`).
    accumulator: Value,
    /// Type of the elements of the list.
    element_type: TypeValue,
    /// Index of the element the function is called on.
    index: usize,
    /// Elements of the new list (`map`, `filter`, `zip`) or keys (`sortBy`, `groupBy`).
    output: Vec<Value>,
    /// First instruction of the function, its parameter and return types.
    address: usize,
    parameter_types: Vec<TypeValue>,
    result_type: TypeValue,
    /// Instruction after the method call.
    return_pc: usize,
    /// Number of call frames under the calls to the function.
    call_depth: usize,
    /// The list `sortBy` modifies.
    target: Option<ReferenceValue>,
}

#[derive(Debug, Clone, Copy)]
struct TryFrame {
    /// First instruction of the protected body: the handler only covers
    /// `start_pc..catch_pc`, at depth `call_depth`.
    start_pc: usize,
    catch_pc: usize,
    stack_depth: usize,
    call_depth: usize,
}

pub struct VirtualMachine {
    pub code: Vec<u8>,
    /// Names and lines of the code, when the bytecode has them.
    debug: Option<DebugInfo>,
    pub specs: AppSpecs,
    pub rights: VmRights,
    pub entrypoints: [Option<(usize, usize)>; 3],
    pub functions: HashMap<u16, usize>,

    pub stack: Vec<Element>,
    pub globals: Vec<Element>,
    pub locals: Vec<Element>,
    call_frames: Vec<CallFrame>,
    try_frames: Vec<TryFrame>,
    /// Texts of the program (`TextTable`).
    texts: Vec<Text>,
    timers: Timers,
    /// List methods waiting for the function they called, the innermost last.
    iterations: Vec<Iteration>,

    pub fuel_budget: u64,
    pub abort_flag: Arc<AtomicBool>,
}

impl VirtualMachine {
    pub fn load(
        mut bytecode: Vec<u8>,
        rights: VmRights,
        host: &mut dyn Host,
        abort_flag: Arc<AtomicBool>,
    ) -> Result<Self, VmFailure> {
        let mut reader = BytecodeReader::new(&bytecode, 0);
        let version = reader.read_u64()?;
        if version > BYTECODE_VERSION {
            return Err(VmError::UnsupportedVersion(version).into());
        }
        let start_pc = reader.pc;

        let (code_length, debug) = DebugInfo::split(&bytecode);
        bytecode.truncate(code_length);
        let functions = discover_functions(&bytecode, start_pc);

        let mut vm = Self {
            code: bytecode,
            debug,
            specs: AppSpecs::default(),
            rights,
            entrypoints: [None; 3],
            functions,
            stack: Vec::with_capacity(256),
            globals: vec![Element::init(Value::Null); 256],
            locals: vec![Element::init(Value::Null); LOCAL_SLOTS_PER_FRAME],
            call_frames: Vec::with_capacity(64),
            try_frames: Vec::with_capacity(16),
            texts: Vec::new(),
            timers: Timers::default(),
            iterations: Vec::new(),
            fuel_budget: DEFAULT_FRAME_FUEL,
            abort_flag,
        };

        vm.execute_range(start_pc, vm.code.len(), host)?;
        Ok(vm)
    }

    pub fn run_entrypoint(
        &mut self,
        entry: EntrypointBytecode,
        host: &mut dyn Host,
    ) -> Result<(), VmFailure> {
        if entry == EntrypointBytecode::Update {
            self.advance_timers(host)?;
        }
        let Some((start_pc, end_pc)) = self.entrypoints[entry as usize] else {
            return Ok(());
        };
        self.clear_execution();
        self.execute_range(start_pc, end_pc, host)
    }

    /// Runs what the timers have to do in this frame, in the order of their creation.
    fn advance_timers(&mut self, host: &mut dyn Host) -> Result<(), VmFailure> {
        let delta_time = host.get_delta_time();
        for id in self.timers.ids() {
            // `None`: not due yet, or cancelled by a function called before.
            match self.timers.advance(id, delta_time) {
                Some(Due::Call { address, times }) => {
                    for _ in 0..times {
                        self.call_function(address, host)?;
                    }
                }
                // The element of a collection that was removed: nothing is left to animate.
                Some(Due::Store { target, value }) if self.store_number(&target, value).is_err() => {
                    self.timers.cancel(id);
                }
                Some(Due::Store { .. }) | None => {}
            }
        }
        Ok(())
    }

    /// Calls a function that takes nothing, outside any other code.
    fn call_function(&mut self, address: usize, host: &mut dyn Host) -> Result<(), VmFailure> {
        self.clear_execution();
        // It returns after the code, which ends the execution.
        let mut pc = self.code.len();
        self.enter_function(&mut pc, address, 0, CallResult::Nothing)?;
        self.execute_at_depth(pc, 0, 0, host)
    }

    /// Stores a number in the global variable (or what it holds) that `target` designates.
    fn store_number(&mut self, target: &ReferenceValue, value: f64) -> OperationResult {
        if target.path.is_empty() {
            let element = target.index.and_then(|index| self.resolve_ref_mut(index));
            return timers::store(element.ok_or_else(dangling_reference_error)?, value);
        }
        let place = self.resolve_mutable_target(target)?;
        let mut element = Element::init(std::mem::replace(place, Value::Null));
        let result = timers::store(&mut element, value);
        *place = element.value;
        result
    }

    /// `APICA::After`, `APICA::Every`…
    fn call_timer_function(&mut self, builtin: BuiltinFunctionBytecode, args: &[Element]) -> OperationResult {
        let mut timers = std::mem::take(&mut self.timers);
        let result = timers.call(builtin, args, |target| {
            if target.index.is_none_or(|index| index & GLOBAL_REF_TAG == 0) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid target in `APICA::{builtin:?}`: the variables of a function end with it, expected a global variable, or an attribute or an element of one"),
                ));
            }
            self.resolve_mutable_target(target).map(|value| value.clone())
        });
        self.timers = timers;
        result
    }

    fn clear_execution(&mut self) {
        self.stack.clear();
        self.call_frames.clear();
        self.try_frames.clear();
        self.iterations.clear();
        self.locals
            .resize(LOCAL_SLOTS_PER_FRAME, Element::init(Value::Null));
        for slot in &mut self.locals[..LOCAL_SLOTS_PER_FRAME] {
            *slot = Element::init(Value::Null);
        }
    }

    /// A text of the table, shared.
    #[inline(always)]
    fn text(&self, index: u16) -> Result<Text, VmError> {
        self.texts.get(index as usize).cloned().ok_or(VmError::CorruptedBytecode("Unknown text"))
    }

    /// Pops one value per name and pushes an instance of the structure `name`.
    fn build_struct(&mut self, name: Text, names: Vec<Text>) -> Result<(), VmError> {
        let Some(split) = self.stack.len().checked_sub(names.len()) else {
            return Err(VmError::StackUnderflow);
        };
        let fields = names.into_iter().zip(self.stack.drain(split..).map(|el| el.value)).collect();
        self.push(Element::init(Value::Struct(Box::new(StructValue { name, fields: Some(fields) }))))
    }

    /// Reads the operands of a fused instruction: `pc` is the byte before their kinds, then the
    /// one after them.
    #[inline]
    fn read_operands(&mut self, pc: &mut usize) -> Result<(Operand, Operand), VmError> {
        let mut r = BytecodeReader::new(&self.code, *pc + 1);
        let (left, right) = r.read_operand_kinds()?;
        let after_kinds = r.pc;
        *pc = after_kinds + left.size() + right.size();
        // The right operand is on top of the stack.
        let right = self.read_operand(right, after_kinds + left.size())?;
        let left = self.read_operand(left, after_kinds)?;
        Ok((left, right))
    }

    /// Result of a fused operation on two numbers, the most common one, read without copying them.
    /// `None`, leaving the stack as it is, for the others. `pc` is the byte before the kinds of the
    /// operands, then the one after them.
    #[inline(always)]
    fn fused_number(&mut self, operator: u8, pc: &mut usize) -> Option<NumberResult> {
        let (left_kind, right_kind) = BytecodeReader::new(&self.code, *pc + 1).read_operand_kinds().ok()?;
        let at = *pc + 2;
        let right_at = at + left_kind.size();
        let is_stacked = |kind| usize::from(matches!(kind, OperandKind::Stack));
        let right = self.number_operand(right_kind, right_at, 0)?;
        let left = self.number_operand(left_kind, at, is_stacked(right_kind))?;
        let result = calculate(ApicaBytecode::from_u8(operator)?, left, right)?;
        self.stack.truncate(self.stack.len() - is_stacked(left_kind) - is_stacked(right_kind));
        *pc = right_at + right_kind.size();
        Some(result)
    }

    /// The operand `kind` if it is a number; one on the stack has `above` others on it.
    #[inline(always)]
    fn number_operand(&self, kind: OperandKind, at: usize, above: usize) -> Option<Number> {
        let mut r = BytecodeReader::new(&self.code, at);
        let element = match kind {
            OperandKind::Stack => self.stack.get(self.stack.len().checked_sub(above + 1)?),
            OperandKind::Local => self.locals.get(self.locals_base() + r.read_u16().ok()? as usize),
            OperandKind::Global => self.globals.get(r.read_u16().ok()? as usize),
            OperandKind::SmallUint => return Some(Number::Uint(r.read_u16().ok()?.into())),
            OperandKind::Uint => return r.read_u64().ok().map(Number::Uint),
            OperandKind::Int => return r.read_u64().ok().map(|v| Number::Int(v as i64)),
            OperandKind::Float => return r.read_f64().ok().map(Number::Float),
            OperandKind::Text => return None,
        };
        Number::from_value(&element?.value)
    }

    /// `variable = variable operator operand` on numbers. `false`, doing nothing, otherwise.
    #[inline(always)]
    fn update_number(&mut self, operator: u8, is_global: bool, slot: u16, operand: (OperandKind, usize)) -> bool {
        let base = self.locals_base();
        let Some(right) = self.number_operand(operand.0, operand.1, 0) else {
            return false;
        };
        let target = if is_global {
            self.globals.get_mut(slot as usize)
        } else {
            self.locals.get_mut(base + slot as usize)
        };
        let Some(target) = target.filter(|target| !target.modifier.constant) else {
            return false;
        };
        let result = Number::from_value(&target.value)
            .zip(ApicaBytecode::from_u8(operator))
            .and_then(|(left, operator)| calculate(operator, left, right));
        match (&mut target.value, result) {
            (Value::Integer(Some(value)), Some(NumberResult::Number(Number::Int(result)))) => *value = result,
            (Value::UnsignedInteger(Some(value)), Some(NumberResult::Number(Number::Uint(result)))) => *value = result,
            (Value::Float(Some(value)), Some(NumberResult::Number(Number::Float(result)))) => *value = result,
            _ => return false,
        }
        if matches!(operand.0, OperandKind::Stack) {
            self.stack.pop();
        }
        true
    }

    #[inline]
    fn read_operand(&mut self, kind: OperandKind, at: usize) -> Result<Operand, VmError> {
        let mut r = BytecodeReader::new(&self.code, at);
        let value = match kind {
            OperandKind::Stack => return self.pop().map(Operand::Value),
            OperandKind::Local => {
                let slot = r.read_u16()?;
                self.get_local_mut(slot)?;
                return Ok(Operand::Local(self.locals_base() + slot as usize));
            }
            OperandKind::Global => {
                let slot = r.read_u16()?;
                self.get_global_mut(slot)?;
                return Ok(Operand::Global(slot as usize));
            }
            OperandKind::SmallUint => Value::UnsignedInteger(Some(r.read_u16()?.into())),
            OperandKind::Uint => Value::UnsignedInteger(Some(r.read_u64()?)),
            OperandKind::Int => Value::Integer(Some(r.read_u64()? as i64)),
            OperandKind::Float => Value::Float(Some(r.read_f64()?)),
            OperandKind::Text => Value::String(Some(self.text(r.read_u16()?)?)),
        };
        Ok(Operand::Value(Element::init(value)))
    }

    /// Result of the operator whose opcode is `operator`.
    #[inline]
    fn operate(&self, operator: u8, (left, right): &(Operand, Operand)) -> Result<OperationResult, VmError> {
        let element = |operand| match operand {
            &Operand::Local(index) => &self.locals[index],
            &Operand::Global(index) => &self.globals[index],
            Operand::Value(element) => element,
        };
        ApicaBytecode::from_u8(operator)
            .and_then(|operator| ops::binary(operator, element(left), element(right)))
            .ok_or(UNKNOWN_OPERATOR)
    }

    /// Runs `read` on the value that `target`, a reference, designates, without copying it.
    fn through_reference(
        &mut self,
        target: &Element,
        read: impl FnOnce(&Element) -> OperationResult,
    ) -> OperationResult {
        let Value::Reference(reference) = &target.value else {
            return Err(Signal::error(errors::DEREFERENCE_ERROR, "Cannot dereference non-reference"));
        };
        let place = self.resolve_ref_target(reference)?;
        let element = Element::init(std::mem::replace(place, Value::Null));
        let result = read(&element);
        *place = element.value;
        result
    }

    fn push(&mut self, elem: Element) -> Result<(), VmError> {
        if self.stack.len() >= MAX_STACK_SIZE {
            return Err(VmError::StackOverflow);
        }
        self.stack.push(elem);
        Ok(())
    }

    #[inline(always)]
    fn pop(&mut self) -> Result<Element, VmError> {
        self.stack.pop().ok_or(VmError::StackUnderflow)
    }

    #[inline(always)]
    fn locals_base(&self) -> usize {
        self.call_frames.last().map_or(0, |f| f.locals_base)
    }

    fn get_local_mut(&mut self, slot: u16) -> Result<&mut Element, VmError> {
        let index = self.locals_base() + slot as usize;
        if index >= self.locals.len() {
            self.locals.resize(index + 1, Element::init(Value::Null));
        }
        Ok(&mut self.locals[index])
    }

    fn get_global_mut(&mut self, slot: u16) -> Result<&mut Element, VmError> {
        let index = slot as usize;
        if index >= self.globals.len() {
            self.globals.resize(index + 1, Element::init(Value::Null));
        }
        Ok(&mut self.globals[index])
    }

    /// The calls being run when the instruction containing `at` fails, the innermost
    /// first: `Enemy.hit (src/enemy.apc:42)`. Empty without debug information.
    fn stack_trace(&self, at: usize) -> Vec<String> {
        let Some(debug) = &self.debug else {
            return Vec::new();
        };
        // A caller is inside its call, which ends where the callee returns.
        // The function of a timer is called by nothing.
        let calls = self
            .call_frames
            .iter()
            .rev()
            .filter(|frame| frame.return_pc < self.code.len())
            .map(|frame| frame.return_pc.saturating_sub(1));
        let offsets: Vec<usize> = std::iter::once(at).chain(calls).collect();
        let describe = |offsets: &[usize]| -> Vec<String> {
            offsets.iter().filter_map(|&offset| debug.describe(offset as u32)).collect()
        };
        if offsets.len() <= TRACE_INNER_CALLS + TRACE_OUTER_CALLS + 1 {
            return describe(&offsets);
        }
        let hidden = TRACE_INNER_CALLS..offsets.len() - TRACE_OUTER_CALLS;
        let mut trace = describe(&offsets[..hidden.start]);
        trace.push(format!("{HIDDEN_CALLS_MARK} {} more calls", hidden.len()));
        trace.extend(describe(&offsets[hidden.end..]));
        trace
    }

    fn dispatch_signal(&mut self, signal: Signal, pc: &mut usize) -> Result<(), VmError> {
        let err_elem = Element::init(signal.value);
        self.unwind_exception(err_elem, pc)
    }

    fn unwind_exception(&mut self, thrown: Element, pc: &mut usize) -> Result<(), VmError> {
        let mut error = match thrown.value {
            Value::Error(e) => e,
            other => {
                let text = ops::repr_value(&other);
                Box::new(ErrorValue::new(text.clone(), text))
            }
        };
        // An error thrown again keeps the place where it comes from. `pc` is already after
        // the instruction that fails.
        if error.stack_trace.is_empty() {
            error.stack_trace = self.stack_trace(pc.saturating_sub(1));
        }

        // Handlers left behind by a `return`, `break` or `continue` out of a `try` body
        // are not on the active path any more: they are discarded, never jumped to.
        let mut live_handler = None;
        while let Some(handler) = self.try_frames.pop() {
            if self.is_handler_active(&handler, *pc) {
                live_handler = Some(handler);
                break;
            }
        }

        if let Some(handler) = live_handler {
            self.stack.truncate(handler.stack_depth);
            if let Some(frame) = self.call_frames.get(handler.call_depth) {
                self.locals.truncate(frame.locals_base);
            }
            self.call_frames.truncate(handler.call_depth);
            // The methods whose function was left by the exception are over.
            while self.iterations.last().is_some_and(|i| i.call_depth >= handler.call_depth) {
                self.iterations.pop();
            }
            self.push(Element::init(Value::Error(error)))?;
            *pc = handler.catch_pc;
            Ok(())
        } else {
            Err(VmError::UnhandledException {
                name: error.name.unwrap_or_else(|| "Error".to_string()),
                details: error.details.unwrap_or_default(),
                stack_trace: error.stack_trace,
            })
        }
    }

    /// Whether `handler` still protects the code being executed: the instruction
    /// at its call depth (`pc`, or the pending call site of a deeper frame) must lie
    /// inside its `try` body.
    fn is_handler_active(&self, handler: &TryFrame, pc: usize) -> bool {
        let depth = self.call_frames.len();
        let at = match handler.call_depth.cmp(&depth) {
            std::cmp::Ordering::Greater => return false,
            std::cmp::Ordering::Equal => pc,
            std::cmp::Ordering::Less => self.call_frames[handler.call_depth].return_pc,
        };
        (handler.start_pc..handler.catch_pc).contains(&at)
    }

    /// Drops the handlers on top of the stack that no longer protect `pc`.
    fn prune_inactive_handlers(&mut self, pc: usize) {
        while let Some(top) = self.try_frames.last() {
            if self.is_handler_active(top, pc) {
                break;
            }
            self.try_frames.pop();
        }
    }

    /// Resolves a reference index. `None` when it designates a local slot that no
    /// longer exists (reference to a variable of a function that returned).
    fn resolve_ref_mut(&mut self, abs_index: u32) -> Option<&mut Element> {
        if (abs_index & GLOBAL_REF_TAG) != 0 {
            let slot = (abs_index & !GLOBAL_REF_TAG) as u16;
            self.get_global_mut(slot).ok()
        } else {
            self.locals.get_mut(abs_index as usize)
        }
    }

    /// Value a reference designates: its slot, then each step of its path.
    fn resolve_ref_target(&mut self, reference: &ReferenceValue) -> Result<&mut Value, Signal> {
        let Some(abs_index) = reference.index else {
            return Err(Signal::null_operation_error("*"));
        };
        let element = self.resolve_ref_mut(abs_index).ok_or_else(dangling_reference_error)?;
        let mut value = &mut element.value;
        for step in &reference.path {
            value = step_mut(value, step)?;
        }
        Ok(value)
    }

    /// Like `resolve_ref_target`, to modify the value: the elements of a constant
    /// collection are constant too.
    fn resolve_mutable_target(&mut self, reference: &ReferenceValue) -> Result<&mut Value, Signal> {
        let is_element = reference.path.iter().any(|step| !matches!(step, ReferenceStep::Field(_)));
        if is_element
            && let Some(index) = reference.index
            && self.resolve_ref_mut(index).is_some_and(|el| el.modifier.constant)
        {
            return Err(Signal::constant_operation_error("="));
        }
        self.resolve_ref_target(reference)
    }

    /// The values a `foreach` over a reference goes through (see `iterator_items`):
    /// references to the elements of the collection.
    fn reference_items(&mut self, reference: &ReferenceValue, with_keys: bool) -> Result<Vec<Value>, Signal> {
        if reference.index.is_none() {
            return Err(Signal::null_operation_error("foreach"));
        }
        // The keys, in order, as the loop gives them and as steps of a path.
        let (keys, steps): (Vec<Value>, Vec<ReferenceStep>) = match self.resolve_ref_target(reference)? {
            Value::List(list) if list.items.is_some() => (0..list.items.as_ref().map_or(0, Vec::len))
                .map(|i| (Value::UnsignedInteger(Some(i as u64)), ReferenceStep::Item(i)))
                .unzip(),
            Value::Dict(dict) if dict.entries.is_some() => {
                if !with_keys {
                    return Err(Signal::error(errors::TYPE_ERROR, "The keys of a dict cannot be referenced"));
                }
                let mut keys: Vec<DictKey> = dict.entries.iter().flatten().map(|(key, _)| key.clone()).collect();
                keys.sort_by(dict_key_order);
                keys.into_iter().map(|key| (key.to_value(), ReferenceStep::Key(key))).unzip()
            }
            value if value.is_null() => return Err(Signal::null_operation_error("foreach")),
            _ => {
                return Err(Signal::error(
                    errors::TYPE_ERROR,
                    "Cannot iterate over this reference: expected a reference to a list or a dict",
                ));
            }
        };
        let mut items = Vec::with_capacity(keys.len() * if with_keys { 2 } else { 1 });
        for (key, step) in keys.into_iter().zip(steps).rev() {
            let mut item = reference.clone();
            item.path.push(step);
            items.push(Value::Reference(Box::new(item)));
            if with_keys {
                items.push(key);
            }
        }
        Ok(items)
    }

    fn return_from_call(&mut self) -> Option<(usize, CallResult)> {
        let frame = self.call_frames.pop()?;
        self.locals.truncate(frame.locals_base);
        self.stack.truncate(frame.stack_base);
        let depth = self.call_frames.len();
        while self.try_frames.last().is_some_and(|t| t.call_depth > depth) {
            self.try_frames.pop();
        }
        Some((frame.return_pc, frame.result))
    }

    /// Enters the function at `target_pc`, its `argc` arguments on the stack.
    fn enter_function(
        &mut self,
        pc: &mut usize,
        target_pc: usize,
        argc: usize,
        result: CallResult,
    ) -> Result<(), VmError> {
        if self.call_frames.len() >= MAX_CALL_DEPTH {
            return Err(VmError::StackOverflow);
        }
        // The callee frame starts after every slot used by the caller, so a caller with
        // more than `LOCAL_SLOTS_PER_FRAME` locals is not clobbered.
        let caller_end = self.locals_base() + LOCAL_SLOTS_PER_FRAME;
        let new_base = self.locals.len().max(caller_end);
        self.locals
            .resize(new_base + LOCAL_SLOTS_PER_FRAME, Element::init(Value::Null));
        self.call_frames.push(CallFrame {
            return_pc: *pc,
            locals_base: new_base,
            stack_base: self.stack.len().saturating_sub(argc),
            result,
        });
        *pc = target_pc;
        Ok(())
    }

    /// Starts `method` on `receiver` (the list itself, or a reference to it for the
    /// methods that modify it), which calls its last argument on each element.
    fn start_iteration(
        &mut self,
        method: BuiltinMethodBytecode,
        receiver: Element,
        args: &[Element],
        pc: &mut usize,
    ) -> Result<(), VmError> {
        match self.prepare_iteration(method, receiver, args, *pc) {
            Ok(iteration) => {
                self.iterations.push(iteration);
                self.advance_iteration(pc)
            }
            Err(signal) => self.dispatch_signal(signal, pc),
        }
    }

    fn prepare_iteration(
        &mut self,
        method: BuiltinMethodBytecode,
        receiver: Element,
        args: &[Element],
        return_pc: usize,
    ) -> Result<Iteration, Signal> {
        let name = method.source_name();
        let (list, target) = match receiver.value {
            Value::Reference(reference) if method.modifies_receiver() => {
                (self.resolve_mutable_target(&reference)?.clone(), Some(*reference))
            }
            value => (value, None),
        };
        let (items, element_type) = match list {
            Value::List(list) => (list.items.ok_or_else(|| Signal::null_method_error(name))?, list.r#type),
            Value::Null => return Err(Signal::null_method_error(name)),
            _ => {
                return Err(Signal::error(
                    errors::METHOD_ERROR,
                    format!("Method `{name}` is only available on {}", ops::methods::receivers(method)),
                ));
            }
        };
        use BuiltinMethodBytecode as M;
        // `reduce` also takes its first value, and `zip` the other list.
        let expected = if matches!(method, M::Reduce | M::Zip) { 2 } else { 1 };
        let function = match args.last() {
            Some(Element { value: Value::Function(function), .. }) if args.len() == expected => function,
            Some(last) if args.len() == expected && last.value.is_null() => return Err(null_function_call_error()),
            _ => return Err(Signal::error(errors::ARGUMENT_ERROR, format!("Method `{name}` takes a function"))),
        };
        let Some(address) = function.address else {
            return Err(null_function_call_error());
        };
        if function.arity() != expected {
            return Err(Signal::error(
                errors::ARGUMENT_ERROR,
                format!(
                    "Method `{name}` takes a function of {expected} argument(s), got {}",
                    ops::repr_type(&function.r#type)
                ),
            ));
        }
        // A function that returns nothing gives `null`.
        let result_type = match function.return_type() {
            Some(ty) if ty.kind != TypeBytecode::Null => ty.clone(),
            _ => TypeValue::new(TypeBytecode::Any, true),
        };
        let parameter_types = function.r#type.contained[1..].to_vec();
        let accumulator = match method {
            M::Reduce => ops::convert(&args[0], &result_type, true)?.value,
            _ => Value::Null,
        };
        let others = match (method, &args[0].value) {
            (M::Zip, Value::List(other)) => other.items.clone().ok_or_else(|| Signal::null_method_error(name))?,
            (M::Zip, _) => return Err(Signal::error(errors::TYPE_ERROR, "Method `zip` takes a list")),
            _ => Vec::new(),
        };
        let mut items = items;
        if method == M::Zip {
            // Stops at the end of the shorter list.
            items.truncate(others.len());
        }
        Ok(Iteration {
            method,
            items,
            others,
            accumulator,
            element_type,
            index: 0,
            output: Vec::new(),
            address: address as usize,
            parameter_types,
            result_type,
            return_pc,
            call_depth: self.call_frames.len(),
            target,
        })
    }

    /// Calls the function of the innermost iteration on its current element, or ends the
    /// iteration with its result after the last one.
    fn advance_iteration(&mut self, pc: &mut usize) -> Result<(), VmError> {
        let Some(iteration) = self.iterations.last() else {
            return Err(VmError::CorruptedBytecode("Return to a list method that is over"));
        };
        *pc = iteration.return_pc;
        if let Some(item) = iteration.items.get(iteration.index) {
            let address = iteration.address;
            use BuiltinMethodBytecode as M;
            let arguments = match iteration.method {
                M::Reduce => vec![iteration.accumulator.clone(), item.clone()],
                M::Zip => vec![item.clone(), iteration.others[iteration.index].clone()],
                _ => vec![item.clone()],
            };
            let count = arguments.len();
            let converted: Result<Vec<Element>, Signal> = arguments
                .into_iter()
                .zip(&iteration.parameter_types)
                .map(|(value, ty)| ops::convert(&Element::init(value), ty, true))
                .collect();
            return match converted {
                Ok(arguments) => {
                    for argument in arguments {
                        self.push(Element::init(argument.value))?;
                    }
                    self.enter_function(pc, address, count, CallResult::Iteration)
                }
                Err(signal) => {
                    self.iterations.pop();
                    self.dispatch_signal(signal, pc)
                }
            };
        }

        let Some(Iteration { method, items, accumulator, element_type, output, result_type, target, .. }) =
            self.iterations.pop()
        else {
            return Ok(());
        };
        use BuiltinMethodBytecode as M;
        let list = |items, r#type| Value::List(Box::new(ListValue { items: Some(items), r#type }));
        let result = match method {
            M::Map | M::Zip => Ok(list(output, result_type)),
            M::Reduce => Ok(accumulator),
            M::GroupBy => group_by_keys(items, output, element_type, result_type),
            M::Filter => Ok(list(output, element_type)),
            M::Any => Ok(Value::Boolean(Some(false))),
            M::All => Ok(Value::Boolean(Some(true))),
            M::SortBy => match target {
                Some(reference) => self
                    .resolve_ref_target(&reference)
                    .and_then(|list| ops::methods::sort_by_keys(list, output))
                    .map(|done| done.value),
                None => Err(Signal::error(errors::METHOD_ERROR, "Method `sortBy` needs a variable to modify")),
            },
            // `find`: no element matched, `null` of the element type.
            _ => {
                let nullable = TypeValue { is_nullable: true, ..element_type };
                ops::convert(&Element::init(Value::Null), &nullable, true).map(|e| e.value)
            }
        };
        match result {
            Ok(value) => self.push(Element::init(value)),
            Err(signal) => self.dispatch_signal(signal, pc),
        }
    }

    /// Takes what the function of the innermost iteration returned for its current
    /// element, then goes on.
    fn resume_iteration(&mut self, returned: Element, pc: &mut usize) -> Result<(), VmError> {
        use BuiltinMethodBytecode as M;
        let Some(iteration) = self.iterations.last_mut() else {
            return Err(VmError::CorruptedBytecode("Return to a list method that is over"));
        };
        *pc = iteration.return_pc;
        let method = iteration.method;
        // `Some`: the result is known before the last element.
        let outcome = match method {
            M::Map | M::Zip | M::GroupBy => ops::convert(&returned, &iteration.result_type, true).map(|value| {
                iteration.output.push(value.value);
                None
            }),
            M::Reduce => ops::convert(&returned, &iteration.result_type, true).map(|value| {
                iteration.accumulator = value.value;
                None
            }),
            M::SortBy => {
                iteration.output.push(returned.value);
                Ok(None)
            }
            _ => match returned.value {
                Value::Boolean(Some(accepted)) => Ok(match method {
                    M::Filter if accepted => {
                        iteration.output.push(iteration.items[iteration.index].clone());
                        None
                    }
                    M::Find if accepted => Some(iteration.items[iteration.index].clone()),
                    M::Any if accepted => Some(Value::Boolean(Some(true))),
                    M::All if !accepted => Some(Value::Boolean(Some(false))),
                    _ => None,
                }),
                _ => Err(Signal::error(
                    errors::TYPE_ERROR,
                    format!(
                        "The function given to `{}` must return a <bool!>, got {}",
                        method.source_name(),
                        ops::repr(&returned)
                    ),
                )),
            },
        };
        match outcome {
            Ok(None) => {
                iteration.index += 1;
                self.advance_iteration(pc)
            }
            Ok(Some(result)) => {
                self.iterations.pop();
                self.push(Element::init(result))
            }
            Err(signal) => {
                self.iterations.pop();
                self.dispatch_signal(signal, pc)
            }
        }
    }

    fn execute_range(
        &mut self,
        start_pc: usize,
        end_pc: usize,
        host: &mut dyn Host,
    ) -> Result<(), VmFailure> {
        self.execute_at_depth(start_pc, end_pc, self.call_frames.len(), host)
    }

    fn execute_at_depth(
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
                    if let Some(result) = self.fused_number(operator, &mut pc) {
                        self.push(Element::init(result.into()))?;
                        continue;
                    }
                    let operands = self.read_operands(&mut pc)?;
                    match self.operate(operator, &operands)? {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::JumpOnOperation => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let operator = r.read_u8()?;
                    let expected = r.read_bool()?;
                    pc += 1;
                    if let Some(result) = self.fused_number(operator, &mut pc) {
                        let distance = BytecodeReader::new(&self.code, pc).read_u32()? as usize;
                        let truth = match result {
                            NumberResult::Truth(truth) => truth,
                            NumberResult::Number(number) => boolean_state(&number.into()),
                        };
                        pc += size_of::<u32>() + if truth == expected { distance } else { 0 };
                        continue;
                    }
                    let operands = self.read_operands(&mut pc)?;
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let distance = r.read_u32()? as usize;
                    pc = r.pc;
                    match self.operate(operator, &operands)? {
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
                    pc = r.pc + kind.size();
                    if self.update_number(operator, is_global, slot, (kind, pc - kind.size())) {
                        continue;
                    }
                    let right = self.read_operand(kind, pc - kind.size())?;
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
                        ops::assign(target, &result).map(|_| ())
                    });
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
                ApicaBytecode::BuiltinMethodCallThrough => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let id_raw = r.read_u32()?;
                    let argc = r.read_u8()? as usize;
                    pc = r.pc;

                    let method = BuiltinMethodBytecode::from_u32(id_raw)
                        .ok_or(VmError::CorruptedBytecode("Unknown BuiltinMethodBytecode"))?;
                    if argc + 1 > self.stack.len() {
                        return Err(VmError::StackUnderflow);
                    }
                    let split = self.stack.len() - argc;
                    let args: Vec<Element> = self.stack.drain(split..).collect();
                    let target = self.pop()?;
                    let result =
                        self.through_reference(&target, |receiver| eval_builtin_method(receiver, method, &args, host));
                    match result {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::BuildType => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let tv = r.read_type_payload(0)?;
                    pc = r.pc;
                    self.push(Element::init(Value::Type(Box::new(tv))))?;
                }

                ApicaBytecode::BuildList => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let count = r.read_u32()? as usize;
                    let elem_type = r.read_type_value(0)?;
                    pc = r.pc;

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
                        self.dispatch_signal(signal, &mut pc)?;
                    } else {
                        self.push(Element::init(Value::List(Box::new(ListValue {
                            items: Some(items),
                            r#type: elem_type,
                        }))))?;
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
                    } else if let Err(signal) = ops::assign(target, &right) {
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
                    } else if let Err(signal) = ops::assign(target, &right) {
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

                ApicaBytecode::LoadFunction => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let func_idx = r.read_u16()?;
                    let signature = r.read_type_value(0)?;
                    pc = r.pc;

                    let address = *self
                        .functions
                        .get(&func_idx)
                        .ok_or(VmError::UndefinedFunction(func_idx))?;
                    self.push(Element::init(function_value(address, signature)?))?;
                }

                ApicaBytecode::Lambda => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let signature = r.read_type_value(0)?;
                    let body_len = r.read_u32()? as usize;
                    let body_start = r.pc;
                    let body_end = body_start.saturating_add(body_len);
                    if body_end > self.code.len() {
                        return Err(VmError::CorruptedBytecode("Lambda body out of bounds"));
                    }
                    self.push(Element::init(function_value(body_start, signature)?))?;
                    pc = body_end;
                }

                ApicaBytecode::CallValue => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let argc = r.read_u8()? as usize;
                    let wants_value = r.read_bool()?;
                    pc = r.pc;

                    if argc >= self.stack.len() {
                        return Err(VmError::StackUnderflow);
                    }
                    let callee = self.stack.remove(self.stack.len() - argc - 1);
                    let target_pc = match &callee.value {
                        Value::Function(func) => match func.address {
                            Some(_) if func.arity() != argc => {
                                self.stack.truncate(self.stack.len() - argc);
                                let signal = Signal::error(
                                    errors::ARGUMENT_ERROR,
                                    format!(
                                        "Function {} expects {} argument(s), got {argc}",
                                        ops::repr_type(&func.r#type),
                                        func.arity()
                                    ),
                                );
                                self.dispatch_signal(signal, &mut pc)?;
                                continue;
                            }
                            Some(address) => address as usize,
                            None => {
                                self.stack.truncate(self.stack.len() - argc);
                                self.dispatch_signal(null_function_call_error(), &mut pc)?;
                                continue;
                            }
                        },
                        Value::Null => {
                            self.stack.truncate(self.stack.len() - argc);
                            self.dispatch_signal(null_function_call_error(), &mut pc)?;
                            continue;
                        }
                        _ => {
                            self.stack.truncate(self.stack.len() - argc);
                            let signal = Signal::error(
                                errors::TYPE_ERROR,
                                "Only a function value can be called",
                            );
                            self.dispatch_signal(signal, &mut pc)?;
                            continue;
                        }
                    };

                    let result = if wants_value { CallResult::Value } else { CallResult::Nothing };
                    self.enter_function(&mut pc, target_pc, argc, result)?;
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

                ApicaBytecode::BuiltinFunctionCall => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let id_raw = r.read_u32()?;
                    let argc = r.read_u8()? as usize;
                    pc = r.pc;

                    let builtin = BuiltinFunctionBytecode::from_u32(id_raw)
                        .ok_or(VmError::CorruptedBytecode("Unknown BuiltinFunctionBytecode"))?;
                    if argc > self.stack.len() {
                        return Err(VmError::StackUnderflow);
                    }
                    let split = self.stack.len() - argc;
                    let args: Vec<Element> = self.stack.drain(split..).collect();

                    let result = if is_timer_function(builtin) {
                        self.call_timer_function(builtin, &args)
                    } else {
                        eval_builtin_function(builtin, &args, self.rights, host)
                    };
                    match result {
                        Ok(result) => {
                            if !matches!(result.value, Value::Null) {
                                self.push(result)?;
                            }
                        }
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::BuiltinMethodCall => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let id_raw = r.read_u32()?;
                    pc = r.pc;

                    let method = BuiltinMethodBytecode::from_u32(id_raw)
                        .ok_or(VmError::CorruptedBytecode("Unknown BuiltinMethodBytecode"))?;
                    let receiver = self.pop()?;
                    match eval_builtin_method(&receiver, method, &[], host) {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::BuiltinMethodCallWithArguments => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let id_raw = r.read_u32()?;
                    let argc = r.read_u8()? as usize;
                    pc = r.pc;

                    let method = BuiltinMethodBytecode::from_u32(id_raw)
                        .ok_or(VmError::CorruptedBytecode("Unknown BuiltinMethodBytecode"))?;
                    if argc + 1 > self.stack.len() {
                        return Err(VmError::StackUnderflow);
                    }
                    let split = self.stack.len() - argc;
                    let args: Vec<Element> = self.stack.drain(split..).collect();
                    let receiver = self.pop()?;
                    if method.takes_function() {
                        self.start_iteration(method, receiver, &args, &mut pc)?;
                        continue;
                    }
                    match eval_builtin_method(&receiver, method, &args, host) {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::BuiltinMethodCallOnPlace => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let id_raw = r.read_u32()?;
                    let argc = r.read_u8()? as usize;
                    pc = r.pc;

                    let method = BuiltinMethodBytecode::from_u32(id_raw)
                        .ok_or(VmError::CorruptedBytecode("Unknown BuiltinMethodBytecode"))?;
                    if argc + 1 > self.stack.len() {
                        return Err(VmError::StackUnderflow);
                    }
                    let split = self.stack.len() - argc;
                    let args: Vec<Element> = self.stack.drain(split..).collect();
                    let receiver = self.pop()?;
                    if method.takes_function() {
                        self.start_iteration(method, receiver, &args, &mut pc)?;
                        continue;
                    }
                    let result = match &receiver.value {
                        Value::Reference(reference) => {
                            let reference = (**reference).clone();
                            self.resolve_mutable_target(&reference).and_then(|target| {
                                if method == BuiltinMethodBytecode::Shuffle {
                                    // The generator of the system, so that `SetRandomSeed` applies.
                                    ops::methods::shuffle(target, |n| host.rng().below(n))
                                } else {
                                    ops::methods::call_on_place(target, method, &args)
                                }
                            })
                        }
                        _ => Err(Signal::error(
                            errors::METHOD_ERROR,
                            format!("Method `{}` needs a variable to modify", method.source_name()),
                        )),
                    };
                    match result {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::MemberAccess | ApicaBytecode::ConditionalMemberAccess => {
                    let receiver = self.pop()?;
                    let eval_res = {
                        let mut r = BytecodeReader::new(&self.code, pc);
                        let member = r.read_str()?;
                        pc = r.pc;

                        if op == ApicaBytecode::ConditionalMemberAccess && receiver.value.is_null()
                        {
                            Ok(Element::init(Value::Null))
                        } else {
                            eval_member_access(&receiver, member)
                        }
                    };

                    match eval_res {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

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
                                    Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                                }
                            }
                            Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                        }
                    } else if let Value::Reference(ref_val) = left.value {
                        let Some(abs_index) = ref_val.index else {
                            let signal = Signal::null_operation_error("=");
                            self.dispatch_signal(signal, &mut pc)?;
                            continue;
                        };
                        let Some(target) = self.resolve_ref_mut(abs_index) else {
                            let signal = dangling_reference_error();
                            self.dispatch_signal(signal, &mut pc)?;
                            continue;
                        };
                        if matches!(target.value, Value::Null) {
                            target.value = right.value.clone();
                            self.push(right)?;
                        } else {
                            match ops::assign(target, &right) {
                                Ok(result) => self.push(result)?,
                                Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                            }
                        }
                    } else {
                        let mut left_mut = left;
                        match ops::assign(&mut left_mut, &right) {
                            Ok(result) => self.push(result)?,
                            Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                        }
                    }
                }

                ApicaBytecode::IndexAccess => {
                    let index = self.pop()?;
                    let target = self.pop()?;
                    match ops::index(&target, &index) {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::IndexAssign => {
                    let right = self.pop()?;
                    let index = self.pop()?;
                    let mut target = self.pop()?;
                    if let Err(signal) = ops::index_assign(&mut target, &index, &right) {
                        self.dispatch_signal(signal, &mut pc)?;
                        continue;
                    }

                    self.push(target)?;
                }

                ApicaBytecode::Negate => {
                    let operand = self.pop()?;
                    let zero = Element::init(Value::Integer(Some(0)));
                    match ops::subtract(&zero, &operand) {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::BitwiseNot => {
                    let operand = self.pop()?;
                    match ops::bitwise_not(&operand) {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::LogicalNot => {
                    let operand = self.pop()?;
                    match ops::logical_not(&operand) {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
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
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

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
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::Cast => {
                    let right_type = self.pop()?;
                    let left = self.pop()?;
                    let Value::Type(tv) = right_type.value else {
                        let signal =
                            Signal::error(errors::CAST_ERROR, "Right operand of `as` must be a Type");
                        self.dispatch_signal(signal, &mut pc)?;
                        continue;
                    };
                    match ops::convert(&left, &tv, false) {
                        Ok(result) => self.push(result)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::ReferenceOf => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let is_global = r.read_bool()?;
                    let slot = r.read_u16()?;
                    pc = r.pc;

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
                            Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                        }
                    } else if let Value::Reference(ref_val) = r.value {
                        if let Some(abs_index) = ref_val.index {
                            match self.resolve_ref_mut(abs_index).map(|el| el.clone()) {
                                Some(el) => self.push(el)?,
                                None => {
                                    let signal = dangling_reference_error();
                                    self.dispatch_signal(signal, &mut pc)?;
                                }
                            }
                        } else {
                            let signal = Signal::null_operation_error("*");
                            self.dispatch_signal(signal, &mut pc)?;
                        }
                    } else {
                        let signal =
                            Signal::error(errors::DEREFERENCE_ERROR, "Cannot dereference non-reference");
                        self.dispatch_signal(signal, &mut pc)?;
                    }
                }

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

                ApicaBytecode::TryBegin => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let dist = r.read_u32()? as usize;
                    let catch_pc = r.pc + dist;
                    pc = r.pc;
                    self.prune_inactive_handlers(pc);
                    self.try_frames.push(TryFrame {
                        start_pc: pc,
                        catch_pc,
                        stack_depth: self.stack.len(),
                        call_depth: self.call_frames.len(),
                    });
                }
                ApicaBytecode::TryEnd => {
                    // Pops the handler of the `try` being closed, and any handler left
                    // above it by a `break` / `continue` out of a nested `try`.
                    let depth = self.call_frames.len();
                    while let Some(top) = self.try_frames.last() {
                        if top.call_depth < depth {
                            break;
                        }
                        let closes_current =
                            top.call_depth == depth && (top.start_pc..top.catch_pc).contains(&pc);
                        self.try_frames.pop();
                        if closes_current {
                            break;
                        }
                    }
                }
                ApicaBytecode::Throw => {
                    let thrown = self.pop()?;
                    self.unwind_exception(thrown, &mut pc)?;
                }
                ApicaBytecode::BuildError => {
                    let details = self.pop()?;
                    let name = self.pop()?;
                    let name = match name.value {
                        Value::String(Some(s)) => s.to_string(),
                        other => ops::repr_value(&other),
                    };
                    let details = match details.value {
                        Value::String(s) => s.map(|s| s.to_string()),
                        Value::Null => None,
                        other => Some(ops::repr_value(&other)),
                    };
                    self.push(Element::init(Value::Error(Box::new(ErrorValue {
                        name: Some(name),
                        details,
                        stack_trace: Vec::new(),
                    }))))?;
                }

                ApicaBytecode::BuildStruct => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let name: Text = r.read_str()?.into();
                    let count = r.read_u16()? as usize;
                    let mut names = Vec::with_capacity(count);
                    for _ in 0..count {
                        names.push(Text::from(r.read_str()?));
                    }
                    pc = r.pc;
                    self.build_struct(name, names)?;
                }
                ApicaBytecode::BuildNamedStruct => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let name = self.text(r.read_u16()?)?;
                    let count = r.read_u16()? as usize;
                    let mut names = Vec::with_capacity(count);
                    for _ in 0..count {
                        names.push(self.text(r.read_u16()?)?);
                    }
                    pc = r.pc;
                    self.build_struct(name, names)?;
                }

                ApicaBytecode::FieldGet => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let field = r.read_u16()?;
                    pc = r.pc;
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
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::FieldRef => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let field = r.read_u16()?;
                    pc = r.pc;
                    let mut target = self.pop()?;
                    match &mut target.value {
                        Value::Reference(reference) if reference.index.is_some() => {
                            reference.path.push(ReferenceStep::Field(field));
                            self.push(target)?;
                        }
                        Value::Reference(_) | Value::Null => {
                            self.dispatch_signal(Signal::null_operation_error("."), &mut pc)?;
                        }
                        _ => {
                            let signal = Signal::error(
                                errors::TYPE_ERROR,
                                "Only a reference designates the field of an instance",
                            );
                            self.dispatch_signal(signal, &mut pc)?;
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
                        self.dispatch_signal(signal, &mut pc)?;
                        continue;
                    };
                    let step = self
                        .resolve_ref_target(reference)
                        .and_then(|collection| ops::element_step(collection, &index));
                    match step {
                        Ok(step) => {
                            reference.path.push(step);
                            self.push(target)?;
                        }
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::FieldSet => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let field = r.read_u16()?;
                    pc = r.pc;
                    let reference = self.pop()?;
                    let value = self.pop()?;
                    let Value::Reference(reference) = reference.value else {
                        let signal = Signal::error(
                            errors::TYPE_ERROR,
                            "Only a reference designates the field of an instance",
                        );
                        self.dispatch_signal(signal, &mut pc)?;
                        continue;
                    };
                    let stored = self
                        .resolve_mutable_target(&reference)
                        .and_then(|instance| field_mut(instance, field))
                        .map(|slot| *slot = value.value.clone());
                    match stored {
                        Ok(()) => self.push(value)?,
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }

                ApicaBytecode::BuildIterator => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let with_keys = r.read_u8()? == 2;
                    pc = r.pc;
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
                        Err(signal) => self.dispatch_signal(signal, &mut pc)?,
                    }
                }
                ApicaBytecode::NextElement => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let slot = r.read_u16()?;
                    let is_global = r.read_bool()?;
                    let count = r.read_u8()?;
                    let dist = r.read_u32()? as usize;
                    pc = r.pc;
                    for _ in 0..count {
                        // Taken out of the variable in place: a step costs the same
                        // whatever the size of the collection.
                        let iterator = if is_global { self.get_global_mut(slot)? } else { self.get_local_mut(slot)? };
                        let Value::List(list) = &mut iterator.value else {
                            return Err(VmError::CorruptedBytecode("`NextElement` without an iterator"));
                        };
                        let Some(value) = list.items.as_mut().and_then(Vec::pop) else {
                            pc += dist;
                            break;
                        };
                        self.push(Element::init(value))?;
                    }
                }

                ApicaBytecode::BuildDict => {
                    let mut r = BytecodeReader::new(&self.code, pc);
                    let count = r.read_u32()? as usize;
                    let key_type = r.read_type_value(0)?;
                    let value_type = r.read_type_value(0)?;
                    pc = r.pc;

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
                        self.dispatch_signal(signal, &mut pc)?;
                    } else {
                        self.push(Element::init(Value::Dict(Box::new(DictValue {
                            entries: Some(entries),
                            key_type,
                            value_type,
                        }))))?;
                    }
                }
            }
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

fn dangling_reference_error() -> Signal {
    Signal::error(
        errors::DEREFERENCE_ERROR,
        "Dangling reference: the referenced variable no longer exists",
    )
}

/// The value held by `value` that `step` designates.
fn step_mut<'a>(value: &'a mut Value, step: &ReferenceStep) -> Result<&'a mut Value, Signal> {
    let missing = |name: &str, what: String| Signal::error(name, format!("The referenced {what} no longer exists"));
    match (step, value) {
        (ReferenceStep::Field(field), value) => field_mut(value, *field),
        (ReferenceStep::Item(index), Value::List(list)) => list
            .items
            .as_mut()
            .and_then(|items| items.get_mut(*index))
            .ok_or_else(|| missing(errors::INDEX_OUT_OF_BOUNDS_ERROR, format!("element {index} of the list"))),
        (ReferenceStep::Key(key), Value::Dict(dict)) => dict
            .entries
            .as_mut()
            .and_then(|entries| entries.get_mut(key))
            .ok_or_else(|| missing(errors::KEY_ERROR, format!("value `{}` of the dict", ops::repr_value(&key.to_value())))),
        _ => Err(dangling_reference_error()),
    }
}

/// Field `field` of the instance `value`.
fn field_mut(value: &mut Value, field: u16) -> Result<&mut Value, Signal> {
    match value {
        Value::Struct(instance) => {
            let name = instance.plain_name().to_string();
            match &mut instance.fields {
                Some(fields) => fields.get_mut(field as usize).map(|(_, v)| v).ok_or_else(|| {
                    Signal::error(errors::TYPE_ERROR, format!("`{name}` has no field #{field}"))
                }),
                None => Err(Signal::null_operation_error(".")),
            }
        }
        Value::Null => Err(Signal::null_operation_error(".")),
        _ => Err(Signal::error(errors::TYPE_ERROR, "Only a structure instance has fields")),
    }
}

fn null_function_call_error() -> Signal {
    Signal::error(errors::NULL_OPERATION_ERROR, "Cannot call a null function")
}

/// Function value of signature `signature` whose body starts at `address`.
fn function_value(address: usize, mut signature: TypeValue) -> Result<Value, VmError> {
    if signature.kind != TypeBytecode::Function || signature.contained.is_empty() {
        return Err(VmError::CorruptedBytecode("Expected a function type"));
    }
    let address = u32::try_from(address)
        .map_err(|_| VmError::CorruptedBytecode("Function address out of range"))?;
    signature.is_nullable = false;
    Ok(Value::Function(Box::new(FunctionValue {
        address: Some(address),
        r#type: signature,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HeadlessHost;
    use apica_common::bytecodes::debug::{DebugFunction, DebugLine};

    /// A program whose `update` runs `body`, on line 7 of `src/main.apc`.
    fn failure_of(body: &[u8], with_debug_info: bool) -> VmFailure {
        let mut code = BYTECODE_VERSION.to_le_bytes().to_vec();
        code.extend_from_slice(&[ApicaBytecode::Entrypoint as u8, EntrypointBytecode::Update as u8]);
        code.extend_from_slice(&(body.len() as u32).to_le_bytes());
        let start = code.len() as u32;
        code.extend_from_slice(body);
        let end = code.len() as u32;
        code.push(ApicaBytecode::Halt as u8);
        if with_debug_info {
            DebugInfo {
                files: vec!["src/main.apc".to_string()],
                functions: vec![DebugFunction { name: "entry update".to_string(), start, end }],
                lines: vec![DebugLine { offset: 8, file: 0, line: 6 }, DebugLine { offset: start, file: 0, line: 7 }],
            }
            .append_to(&mut code);
        }
        let mut host = HeadlessHost::new();
        let mut vm = VirtualMachine::load(code, VmRights::App, &mut host, Arc::new(AtomicBool::new(false))).unwrap();
        assert_eq!(vm.code.len(), end as usize + 1, "the debug information is not code");
        vm.run_entrypoint(EntrypointBytecode::Update, &mut host).unwrap_err()
    }

    #[test]
    fn failures_are_located() {
        let throw = [ApicaBytecode::LoadTrue as u8, ApicaBytecode::Throw as u8];
        assert_eq!(
            failure_of(&throw, true).to_string(),
            "Unhandled exception `true`: true\n    at entry update (src/main.apc:7)"
        );
        assert_eq!(failure_of(&throw, false).to_string(), "Unhandled exception `true`: true");

        let endless = failure_of(&[ApicaBytecode::LoopBack as u8, 5, 0, 0, 0], true);
        assert_eq!(endless.error, VmError::FuelExhausted);
        assert_eq!(endless.stack_trace, ["entry update (src/main.apc:7)"]);

        let invalid = failure_of(&[ApicaBytecode::Pop as u8], true);
        assert_eq!(invalid.error, VmError::StackUnderflow);
        assert_eq!(invalid.stack_trace, ["entry update (src/main.apc:7)"]);
    }

    /// Runs the entrypoints of `code`; what matters is that nothing panics.
    fn run_whatever(code: Vec<u8>) {
        let mut host = HeadlessHost::new();
        let interrupted = Arc::new(AtomicBool::new(false));
        let Ok(mut vm) = VirtualMachine::load(code, VmRights::App, &mut host, interrupted) else {
            return;
        };
        if vm.run_entrypoint(EntrypointBytecode::Init, &mut host).is_ok() {
            let _ = vm.run_entrypoint(EntrypointBytecode::Update, &mut host);
        }
    }

    #[test]
    fn altered_bytecode_never_panics() {
        for script in ["optimizations/fused.apb", "optimizations/loops.apb", "declarations/statics.apb"] {
            let path = format!("{}/tests/apb/{script}", env!("CARGO_MANIFEST_DIR"));
            let code = std::fs::read(path).unwrap();
            run_whatever(code.clone());
            // A sample: an altered loop can run until its fuel is exhausted.
            for index in (BYTECODE_VERSION.to_le_bytes().len()..code.len()).step_by(23) {
                let mut code = code.clone();
                code[index] = [code[index].wrapping_add(1), code[index] ^ 0x80, 0xFF][index % 3];
                run_whatever(code);
            }
        }
    }
}
