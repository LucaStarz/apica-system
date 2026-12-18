//! The methods of the values, the collections gone through by `foreach`, the attributes.

use apica_common::bytecodes::BuiltinMethodBytecode;
use apica_common::constants::errors;
use apica_common::operations::builtins::read_methods::{
    call_method, dict_key_order, eval_receiver_method, receiver_list,
};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{ListValue, Value};
use apica_common::values::dict_value::DictKey;
use crate::host::Host;

/// Calls `method`, which does not modify `receiver`, with `args`.
pub fn eval_builtin_method(
    receiver: &Element,
    method: BuiltinMethodBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    if method == BuiltinMethodBytecode::RandomChoice {
        let items = receiver_list(receiver, method)?.0;
        if items.is_empty() {
            return Err(Signal::error(
                errors::INDEX_OUT_OF_BOUNDS_ERROR,
                "Method `randomChoice` called on an empty list",
            ));
        }
        let index = host.rng().below(items.len() as u64) as usize;
        return Ok(Element::init(items[index].clone()));
    }
    if method == BuiltinMethodBytecode::Shuffled {
        let (items, r#type) = receiver_list(receiver, method)?;
        let mut copy = Value::List(Box::new(ListValue { items: Some(items.clone()), r#type: r#type.clone() }));
        apica_common::operations::builtins::methods::shuffle(&mut copy, |n| host.rng().below(n))?;
        return Ok(Element::init(copy));
    }
    call_method(receiver, method, args)
}

/// The values a `foreach` goes through, the next one last: the items of a list, the keys
/// of a dict (in order) or the characters of a string; `with_keys`, each one comes after
/// its index, or the value after its key for a dict.
pub fn iterator_items(collection: Value, with_keys: bool) -> Result<Vec<Value>, Signal> {
    let indexed = |items: Vec<Value>| {
        let mut items = if with_keys {
            let pairs = items.into_iter().enumerate();
            pairs.flat_map(|(i, item)| [Value::UnsignedInteger(Some(i as u64)), item]).collect()
        } else {
            items
        };
        items.reverse();
        items
    };
    match collection {
        Value::List(list) if list.items.is_some() => Ok(indexed(list.items.unwrap_or_default())),
        // In the order of the keys of a dictionary, numbered like a list.
        Value::Set(set) if set.items.is_some() => Ok(indexed(set.sorted_values().unwrap_or_default())),
        Value::String(Some(text)) => {
            Ok(indexed(text.chars().map(|c| Value::Character(Some(u32::from(c)))).collect()))
        }
        Value::Dict(dict) if dict.entries.is_some() => {
            let mut entries: Vec<(DictKey, Value)> = dict.entries.into_iter().flatten().collect();
            entries.sort_by(|a, b| dict_key_order(&b.0, &a.0));
            Ok(if with_keys {
                entries.into_iter().flat_map(|(key, value)| [value, key.to_value()]).collect()
            } else {
                entries.into_iter().map(|(key, _)| key.to_value()).collect()
            })
        }
        null if null.is_null() => Err(Signal::null_operation_error("foreach")),
        other => Err(Signal::error(
            errors::TYPE_ERROR,
            format!(
                "Cannot iterate over `{}`: expected a list, a dict, a set or a string",
                apica_common::operations::repr_value(&other)
            ),
        )),
    }
}

/// A property designated by its name, as `apic` compiled them until 0.12.0: the names are those
/// of that time.
pub fn eval_member_access(receiver: &Element, member: &str) -> OperationResult {
    match member {
        "name" => eval_receiver_method(receiver, BuiltinMethodBytecode::Name),
        "details" => eval_receiver_method(receiver, BuiltinMethodBytecode::Details),
        "stack_trace" => eval_receiver_method(receiver, BuiltinMethodBytecode::StackTrace),
        "length" => eval_receiver_method(receiver, BuiltinMethodBytecode::Length),
        "is_empty" => eval_receiver_method(receiver, BuiltinMethodBytecode::IsEmpty),
        _ => Err(Signal::error(
            errors::MEMBER_ACCESS_ERROR,
            format!("Unknown member `{member}`"),
        )),
    }
}
