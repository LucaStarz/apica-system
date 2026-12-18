//! Methods that call a function on each element, and `foreach`.

use apica_common::operations as ops;
use apica_common::bytecodes::{BuiltinMethodBytecode, TypeBytecode};
use apica_common::constants::errors;
use apica_common::operations::builtins::read_methods::{dict_key_order, group_by_keys};
use apica_common::results::{Element, Signal};
use apica_common::values::{ListValue, ReferenceStep, ReferenceValue, TypeValue, Value};
use apica_common::values::dict_value::DictKey;
use crate::vm::program::reader::VmError;
use super::VirtualMachine;
use super::calls::{CallResult, null_function_call_error};

/// A list method calling its function on each element (`map`, `filter`, `sortBy`…).
/// Each call is an ordinary call frame, so that fuel, exceptions and the call depth work
/// as everywhere else; its return goes on with the next element.
pub(super) struct Iteration {
    pub(super) method: BuiltinMethodBytecode,
    pub(super) items: Vec<Value>,
    /// Elements of the other list (`zip`).
    others: Vec<Value>,
    /// Result so far (`reduce`).
    accumulator: Value,
    /// Type of the elements of the list.
    element_type: TypeValue,
    /// Index of the element the function is called on.
    pub(super) index: usize,
    /// Elements of the new list (`map`, `filter`, `zip`) or keys (`sortBy`, `groupBy`).
    output: Vec<Value>,
    /// First instruction of the function, its parameter and return types.
    pub(super) address: usize,
    parameter_types: Vec<TypeValue>,
    result_type: TypeValue,
    /// Instruction after the method call.
    pub(super) return_pc: usize,
    /// Number of call frames under the calls to the function.
    pub(super) call_depth: usize,
    /// The list `sortBy`, `sort` and `removeWhere` modify.
    pub(super) target: Option<ReferenceValue>,
    /// `sort` with a function: the sorted elements are in `output`, and the place of the
    /// element `index` is searched between `low` and `high`.
    low: usize,
    high: usize,
}

impl VirtualMachine {
    /// The values a `foreach` over a reference goes through (see `iterator_items`):
    /// references to the elements of the collection.
    pub(super) fn reference_items(&mut self, reference: &ReferenceValue, with_keys: bool) -> Result<Vec<Value>, Signal> {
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

    /// Starts `method` on `receiver` (the list itself, or a reference to it for the
    /// methods that modify it), which calls its last argument on each element.
    pub(super) fn start_iteration(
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
                    format!("Method `{name}` is only available on {}", ops::builtins::methods::receivers(method)),
                ));
            }
        };
        use BuiltinMethodBytecode as M;
        // `reduce` also takes its first value, and `zip` the other list.
        let expected = if matches!(method, M::Reduce | M::Zip) { 2 } else { 1 };
        // The function of `sort` compares two elements.
        let arity = if method == M::SortWith { 2 } else { expected };
        let function = match args.last() {
            Some(Element { value: Value::Function(function), .. }) if args.len() == expected => function,
            Some(last) if args.len() == expected && last.value.is_null() => return Err(null_function_call_error()),
            _ => return Err(Signal::error(errors::ARGUMENT_ERROR, format!("Method `{name}` takes a function"))),
        };
        let Some(address) = function.address else {
            return Err(null_function_call_error());
        };
        if function.arity() != arity {
            return Err(Signal::error(
                errors::ARGUMENT_ERROR,
                format!(
                    "Method `{name}` takes a function of {arity} argument(s), got {}",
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
            M::CountWhere => Value::UnsignedInteger(Some(0)),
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
            low: 0,
            high: 0,
        })
    }

    /// Calls the function of the innermost iteration on its current element, or ends the
    /// iteration with its result after the last one.
    fn advance_iteration(&mut self, pc: &mut usize) -> Result<(), VmError> {
        let Some(iteration) = self.iterations.last() else {
            return Err(VmError::CorruptedBytecode("Return to a list method that is over"));
        };
        *pc = iteration.return_pc;
        if iteration.method == BuiltinMethodBytecode::SortWith {
            self.place_sorted_elements();
        }
        let Some(iteration) = self.iterations.last() else {
            return Err(VmError::CorruptedBytecode("Return to a list method that is over"));
        };
        if let Some(item) = iteration.items.get(iteration.index) {
            let address = iteration.address;
            use BuiltinMethodBytecode as M;
            let arguments = match iteration.method {
                M::Reduce => vec![iteration.accumulator.clone(), item.clone()],
                M::SortWith => {
                    let middle = (iteration.low + iteration.high) / 2;
                    vec![item.clone(), iteration.output[middle].clone()]
                }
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
        let removed = items.len() - output.len();
        let result = match method {
            M::RemoveWhere | M::SortWith => match target {
                Some(reference) => self.resolve_ref_target(&reference).and_then(|list| match list {
                    Value::List(list) if list.items.as_ref().map(Vec::len) == Some(items.len()) => {
                        list.items = Some(output);
                        Ok(if method == M::RemoveWhere { Value::UnsignedInteger(Some(removed as u64)) } else { Value::Null })
                    }
                    _ => Err(Signal::error(
                        errors::METHOD_ERROR,
                        format!("The function given to `{}` changed the list", method.source_name()),
                    )),
                }),
                None => Err(Signal::error(
                    errors::METHOD_ERROR,
                    format!("Method `{}` needs a variable to modify", method.source_name()),
                )),
            },
            M::CountWhere => Ok(accumulator),
            M::FindIndex => Ok(Value::UnsignedInteger(None)),
            M::FindLast => match output.last() {
                Some(found) => Ok(found.clone()),
                None => {
                    let nullable = TypeValue { is_nullable: true, ..element_type.clone() };
                    ops::convert(&Element::init(Value::Null), &nullable, true).map(|e| e.value)
                }
            },
            M::Map | M::Zip => Ok(list(output, result_type)),
            M::Reduce => Ok(accumulator),
            M::GroupBy => group_by_keys(items, output, element_type, result_type),
            M::Filter => Ok(list(output, element_type)),
            M::Any => Ok(Value::Boolean(Some(false))),
            M::All => Ok(Value::Boolean(Some(true))),
            M::SortBy => match target {
                Some(reference) => self
                    .resolve_ref_target(&reference)
                    .and_then(|list| ops::builtins::methods::sort_by_keys(list, output))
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

    /// `sort` with a function: places the elements whose place is found in the sorted ones,
    /// until one needs another comparison.
    fn place_sorted_elements(&mut self) {
        let Some(iteration) = self.iterations.last_mut() else {
            return;
        };
        while let Some(item) = iteration.items.get(iteration.index) {
            if iteration.low < iteration.high {
                return;
            }
            iteration.output.insert(iteration.low, item.clone());
            iteration.index += 1;
            iteration.low = 0;
            iteration.high = iteration.output.len();
        }
    }

    /// Takes what the function of the innermost iteration returned for its current
    /// element, then goes on.
    pub(super) fn resume_iteration(&mut self, returned: Element, pc: &mut usize) -> Result<(), VmError> {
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
            M::SortWith => {
                let order = match returned.value {
                    Value::Integer(Some(i)) => Some(i < 0),
                    Value::UnsignedInteger(Some(_)) => Some(false),
                    Value::Float(Some(f)) if !f.is_nan() => Some(f < 0.0),
                    _ => None,
                };
                match order {
                    Some(before) => {
                        let middle = (iteration.low + iteration.high) / 2;
                        if before {
                            iteration.high = middle;
                        } else {
                            iteration.low = middle + 1;
                        }
                        // `advance_iteration` goes on with the same element.
                        return self.advance_iteration(pc);
                    }
                    None => Err(Signal::error(
                        errors::TYPE_ERROR,
                        format!("The function given to `sort` must return a number, got {}", ops::repr(&returned)),
                    )),
                }
            }
            _ => match returned.value {
                Value::Boolean(Some(accepted)) => Ok(match method {
                    M::Filter | M::FindLast if accepted => {
                        iteration.output.push(iteration.items[iteration.index].clone());
                        None
                    }
                    M::RemoveWhere if !accepted => {
                        iteration.output.push(iteration.items[iteration.index].clone());
                        None
                    }
                    M::CountWhere if accepted => {
                        if let Value::UnsignedInteger(Some(count)) = &mut iteration.accumulator {
                            *count += 1;
                        }
                        None
                    }
                    M::FindIndex if accepted => Some(Value::UnsignedInteger(Some(iteration.index as u64))),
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
}
