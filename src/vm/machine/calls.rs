//! Calls: functions, builtin ones, methods, and the frames they stand on.

use apica_common::operations as ops;
use apica_common::bytecodes::{
    ApicaBytecode, BuiltinFunctionBytecode, BuiltinMethodBytecode, TypeBytecode,
};
use apica_common::constants::errors;
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{FunctionValue, TypeValue, Value};
use crate::host::Host;
use crate::vm::builtins::{
    eval_builtin_function, eval_builtin_method, eval_member_access, text_input,
};
use crate::vm::machine::timers::is_timer_function;
use crate::vm::program::reader::{BytecodeReader, VmError, VmFailure};
use super::{LOCAL_SLOTS_PER_FRAME, MAX_CALL_DEPTH, VirtualMachine};
use super::references::GLOBAL_REF_TAG;

#[derive(Debug, Clone, Copy)]
pub(super) struct CallFrame {
    pub(super) return_pc: usize,
    pub(super) locals_base: usize,
    /// Height of the stack under the arguments: the return drops whatever the callee
    /// left above it.
    stack_base: usize,
    pub(super) result: CallResult,
}

/// What a call leaves on the caller's stack when it returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CallResult {
    /// `Call`: whatever the callee returns (nothing after a blank return).
    AsReturned,
    /// `CallValue` used as a value: exactly one value, `null` after a blank return.
    Value,
    /// `CallValue` used as a statement: nothing, a returned value is dropped.
    Nothing,
    /// A call made by a list method (`Iteration`), which takes the returned value.
    Iteration,
}

impl VirtualMachine {
    /// Calls a function that takes nothing, outside any other code.
    pub(super) fn call_function(&mut self, address: usize, host: &mut dyn Host) -> Result<(), VmFailure> {
        self.clear_execution();
        // It returns after the code, which ends the execution.
        let mut pc = self.code.len();
        self.enter_function(&mut pc, address, 0, CallResult::Nothing)?;
        self.execute_at_depth(pc, 0, 0, host)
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

    /// `APICA::TextInput`, which changes the text its reference designates.
    fn call_text_input(&mut self, args: &[Element], host: &mut dyn Host) -> OperationResult {
        let name = "TextInput";
        let Some(Value::Reference(target)) = args.get(4).map(|arg| &arg.value) else {
            return Err(Signal::error(errors::ARGUMENT_ERROR, format!("Invalid text in `APICA::{name}`: expected a reference to a text")));
        };
        let place = self.resolve_mutable_target(target)?;
        let Value::String(Some(text)) = place else {
            return Err(Signal::error(errors::ARGUMENT_ERROR, format!("Invalid text in `APICA::{name}`: expected a reference to a non-null text")));
        };
        let current = text.to_string();
        let (new_text, changed) = text_input(args, &current, host)?;
        if changed {
            *self.resolve_mutable_target(target)? = Value::String(Some(new_text.as_str().into()));
        }
        Ok(Element::init(Value::Boolean(Some(changed))))
    }

    /// Runs `read` on the value that `target`, a reference, designates, without copying it.
    pub(super) fn through_reference(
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

    pub(super) fn return_from_call(&mut self) -> Option<(usize, CallResult)> {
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
    pub(super) fn enter_function(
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

    /// Functions, builtin ones and methods.
    pub(super) fn run_call(&mut self, op: ApicaBytecode, pc: &mut usize, host: &mut dyn Host) -> Result<(), VmError> {
        match op {
            ApicaBytecode::BuiltinMethodCallThrough => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let id_raw = r.read_u32()?;
                let argc = r.read_u8()? as usize;
                *pc = r.pc;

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
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::LoadFunction => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let func_idx = r.read_u16()?;
                let signature = r.read_type_value(0)?;
                *pc = r.pc;

                let address = *self
                    .functions
                    .get(&func_idx)
                    .ok_or(VmError::UndefinedFunction(func_idx))?;
                self.push(Element::init(function_value(address, signature)?))?;
            }

            ApicaBytecode::Lambda => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let signature = r.read_type_value(0)?;
                let body_len = r.read_u32()? as usize;
                let body_start = r.pc;
                let body_end = body_start.saturating_add(body_len);
                if body_end > self.code.len() {
                    return Err(VmError::CorruptedBytecode("Lambda body out of bounds"));
                }
                self.push(Element::init(function_value(body_start, signature)?))?;
                *pc = body_end;
            }

            ApicaBytecode::CallValue => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let argc = r.read_u8()? as usize;
                let wants_value = r.read_bool()?;
                *pc = r.pc;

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
                            self.dispatch_signal(signal, pc)?;
                            return Ok(());
                        }
                        Some(address) => address as usize,
                        None => {
                            self.stack.truncate(self.stack.len() - argc);
                            self.dispatch_signal(null_function_call_error(), pc)?;
                            return Ok(());
                        }
                    },
                    Value::Null => {
                        self.stack.truncate(self.stack.len() - argc);
                        self.dispatch_signal(null_function_call_error(), pc)?;
                        return Ok(());
                    }
                    _ => {
                        self.stack.truncate(self.stack.len() - argc);
                        let signal = Signal::error(
                            errors::TYPE_ERROR,
                            "Only a function value can be called",
                        );
                        self.dispatch_signal(signal, pc)?;
                        return Ok(());
                    }
                };

                let result = if wants_value { CallResult::Value } else { CallResult::Nothing };
                self.enter_function(pc, target_pc, argc, result)?;
            }

            ApicaBytecode::Unpack => {
                let count = self.code.get(*pc).copied().ok_or(VmError::CorruptedBytecode("Truncated Unpack"))? as usize;
                *pc += 1;
                if count + 1 > self.stack.len() {
                    return Err(VmError::StackUnderflow);
                }
                let types: Vec<Element> = self.stack.drain(self.stack.len() - count..).collect();
                let list = self.pop()?;
                match unpack(list.value, &types) {
                    Ok(items) => {
                        for item in items {
                            self.push(item)?;
                        }
                    }
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::BuiltinFunctionCall | ApicaBytecode::BuiltinFunctionCallSpread => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let id_raw = r.read_u32()?;
                let argc = r.read_u8()? as usize;
                *pc = r.pc;

                let builtin = BuiltinFunctionBytecode::from_u32(id_raw)
                    .ok_or(VmError::CorruptedBytecode("Unknown BuiltinFunctionBytecode"))?;
                if argc > self.stack.len() {
                    return Err(VmError::StackUnderflow);
                }
                let split = self.stack.len() - argc;
                let mut args: Vec<Element> = self.stack.drain(split..).collect();
                if op == ApicaBytecode::BuiltinFunctionCallSpread {
                    // The last argument holds the others.
                    let spread = args.pop().ok_or(VmError::StackUnderflow)?;
                    match spread_items(spread.value, builtin) {
                        Ok(items) => args.extend(items.into_iter().map(Element::init)),
                        Err(signal) => {
                            self.dispatch_signal(signal, pc)?;
                            return Ok(());
                        }
                    }
                }

                let result = if is_timer_function(builtin) {
                    self.call_timer_function(builtin, &args)
                } else if builtin == BuiltinFunctionBytecode::TextInput {
                    self.call_text_input(&args, host)
                } else {
                    eval_builtin_function(builtin, &args, self.rights, host)
                };
                match result {
                    Ok(result) => {
                        if !matches!(result.value, Value::Null) {
                            self.push(result)?;
                        }
                    }
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::BuiltinMethodCall => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let id_raw = r.read_u32()?;
                *pc = r.pc;

                let method = BuiltinMethodBytecode::from_u32(id_raw)
                    .ok_or(VmError::CorruptedBytecode("Unknown BuiltinMethodBytecode"))?;
                let receiver = self.pop()?;
                match eval_builtin_method(&receiver, method, &[], host) {
                    Ok(result) => self.push(result)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::BuiltinMethodCallWithArguments => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let id_raw = r.read_u32()?;
                let argc = r.read_u8()? as usize;
                *pc = r.pc;

                let method = BuiltinMethodBytecode::from_u32(id_raw)
                    .ok_or(VmError::CorruptedBytecode("Unknown BuiltinMethodBytecode"))?;
                if argc + 1 > self.stack.len() {
                    return Err(VmError::StackUnderflow);
                }
                let split = self.stack.len() - argc;
                let args: Vec<Element> = self.stack.drain(split..).collect();
                let receiver = self.pop()?;
                if method.takes_function() {
                    self.start_iteration(method, receiver, &args, pc)?;
                    return Ok(());
                }
                match eval_builtin_method(&receiver, method, &args, host) {
                    Ok(result) => self.push(result)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::BuiltinMethodCallOnPlace => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let id_raw = r.read_u32()?;
                let argc = r.read_u8()? as usize;
                *pc = r.pc;

                let method = BuiltinMethodBytecode::from_u32(id_raw)
                    .ok_or(VmError::CorruptedBytecode("Unknown BuiltinMethodBytecode"))?;
                if argc + 1 > self.stack.len() {
                    return Err(VmError::StackUnderflow);
                }
                let split = self.stack.len() - argc;
                let args: Vec<Element> = self.stack.drain(split..).collect();
                let receiver = self.pop()?;
                if method.takes_function() {
                    self.start_iteration(method, receiver, &args, pc)?;
                    return Ok(());
                }
                let result = match &receiver.value {
                    Value::Reference(reference) => {
                        let reference = (**reference).clone();
                        self.resolve_mutable_target(&reference).and_then(|target| {
                            if method == BuiltinMethodBytecode::Shuffle {
                                // The generator of the system, so that `SetRandomSeed` applies.
                                ops::builtins::methods::shuffle(target, |n| host.rng().below(n))
                            } else {
                                ops::builtins::methods::call_on_place(target, method, &args)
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
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }

            ApicaBytecode::MemberAccess | ApicaBytecode::ConditionalMemberAccess => {
                let receiver = self.pop()?;
                let eval_res = {
                    let mut r = BytecodeReader::new(&self.code, *pc);
                    let member = r.read_str()?;
                    *pc = r.pc;

                    if op == ApicaBytecode::ConditionalMemberAccess && receiver.value.is_null()
                    {
                        Ok(Element::init(Value::Null))
                    } else {
                        eval_member_access(&receiver, member)
                    }
                };

                match eval_res {
                    Ok(result) => self.push(result)?,
                    Err(signal) => self.dispatch_signal(signal, pc)?,
                }
            }
            _ => unreachable!("routed by the caller"),
        }
        Ok(())
    }
}

pub(super) fn null_function_call_error() -> Signal {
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

/// The elements of the list `f(...values)` spreads.
fn spread_list(value: Value) -> Result<Vec<Value>, Signal> {
    match value {
        Value::List(list) => list.items.ok_or_else(|| Signal::null_operation_error("...")),
        value if value.is_null() => Err(Signal::null_operation_error("...")),
        _ => Err(Signal::error(errors::TYPE_ERROR, "`...` spreads a list")),
    }
}

/// The elements of the last argument of `APICA::Name(…, ...values)`.
fn spread_items(value: Value, builtin: BuiltinFunctionBytecode) -> Result<Vec<Value>, Signal> {
    /// More arguments than a builtin function can use.
    const MAX_SPREAD_ARGUMENTS: usize = 65_536;
    let items = spread_list(value)?;
    if items.len() > MAX_SPREAD_ARGUMENTS {
        return Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Too many arguments for `APICA::{builtin:?}`: {} (at most {MAX_SPREAD_ARGUMENTS})", items.len()),
        ));
    }
    Ok(items)
}

/// The arguments `f(...values)` gives: the elements of the list, as many as `types`, each
/// converted to its type.
fn unpack(value: Value, types: &[Element]) -> Result<Vec<Element>, Signal> {
    let items = spread_list(value)?;
    if items.len() != types.len() {
        return Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("`...` spreads {} element(s) where {} argument(s) are expected", items.len(), types.len()),
        ));
    }
    items
        .into_iter()
        .zip(types)
        .map(|(item, ty)| match &ty.value {
            Value::Type(ty) => ops::convert(&Element::init(item), ty, true),
            _ => Err(Signal::error(errors::TYPE_ERROR, "`Unpack` expects types")),
        })
        .collect()
}
