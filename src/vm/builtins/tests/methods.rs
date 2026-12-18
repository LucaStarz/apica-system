//! Methods of the values.

use apica_common::bytecodes::BuiltinMethodBytecode;
use apica_common::constants::errors;
use apica_common::operations::repr;
use apica_common::operations::builtins::read_methods::string_list;
use apica_common::results::{Element, OperationResult};
use apica_common::values::{ListValue, TypeValue, Value};
use apica_common::values::dict_value::DictKey;
use crate::host::HeadlessHost;
use super::{error_name, int, method, s, text_of, u};
use super::super::{eval_member_access, iterator_items};

#[test]
fn iterated_collections() {
    let texts = |value: Value, with_keys| {
        iterator_items(value, with_keys).map(|mut items| {
            items.reverse();
            items.into_iter().map(|v| repr(&Element::init(v))).collect::<Vec<_>>().join(" ")
        })
    };
    assert_eq!(texts(Value::string("hé"), false).unwrap(), "h é");
    assert_eq!(texts(Value::string("hé"), true).unwrap(), "0 h 1 é");
    assert_eq!(texts(Value::string(""), true).unwrap(), "");
    for null in [Value::Null, Value::String(None)] {
        assert_eq!(error_name(texts(null, false).map(|_| Element::init(Value::Null))), errors::NULL_OPERATION_ERROR);
    }
    assert_eq!(error_name(texts(Value::Integer(Some(3)), false).map(|_| Element::init(Value::Null))), errors::TYPE_ERROR);
}

#[test]
fn string_methods() {
    use BuiltinMethodBytecode as M;
    let mut host = HeadlessHost::new();
    let h = &mut host;
    let text = || Value::string("  Héllo, World  ");
    let c = |ch: char| Element::init(Value::Character(Some(ch as u32)));
    assert_eq!(text_of(method(h, text(), M::Trim, &[])), "Héllo, World");
    assert_eq!(text_of(method(h, text(), M::ToUpper, &[])), "  HÉLLO, WORLD  ");
    assert_eq!(text_of(method(h, text(), M::ToLower, &[])), "  héllo, world  ");
    assert_eq!(text_of(method(h, text(), M::Contains, &[s("World")])), "true");
    assert_eq!(text_of(method(h, text(), M::Contains, &[c('z')])), "false");
    assert_eq!(text_of(method(h, Value::string("abc"), M::StartsWith, &[s("ab")])), "true");
    assert_eq!(text_of(method(h, Value::string("abc"), M::EndsWith, &[c('c')])), "true");
    assert_eq!(text_of(method(h, Value::string("a,b,,c"), M::Split, &[c(',')])), "[a, b, , c]");
    assert_eq!(text_of(method(h, Value::string("éa"), M::Split, &[s("")])), "[é, a]");
    assert_eq!(text_of(method(h, Value::string("a-b-c"), M::Replace, &[s("-"), s("+")])), "a+b+c");
    assert_eq!(text_of(method(h, Value::string("héllo"), M::Substring, &[u(1), u(3)])), "él");
    assert_eq!(text_of(method(h, Value::string("héllo"), M::Substring, &[int(-3), u(5)])), "llo");
    assert_eq!(text_of(method(h, Value::string("héllo"), M::IndexOf, &[c('l')])), "2", "a character index");
    assert_eq!(text_of(method(h, Value::string("héllo"), M::IndexOf, &[s("z")])), "null");

    assert_eq!(error_name(method(h, Value::string("abc"), M::Substring, &[u(2), u(1)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
    assert_eq!(error_name(method(h, Value::string("abc"), M::Substring, &[u(0), u(4)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
    assert_eq!(error_name(method(h, Value::string("abc"), M::Replace, &[s(""), s("x")])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(method(h, Value::string("abc"), M::Contains, &[u(1)])), errors::TYPE_ERROR);
    assert_eq!(error_name(method(h, Value::String(None), M::Trim, &[])), errors::NULL_METHOD_ERROR);
    assert_eq!(error_name(method(h, Value::Integer(Some(1)), M::Trim, &[])), errors::METHOD_ERROR);
}

#[test]
fn list_and_dict_methods() {
    use apica_common::bytecodes::TypeBytecode as T;
    use apica_common::values::dict_value::DictValue;
    use BuiltinMethodBytecode as M;
    let mut host = HeadlessHost::new();
    let list = |items: Vec<Value>| {
        Value::List(Box::new(ListValue { items: Some(items), r#type: TypeValue::new(T::Int, false) }))
    };
    let ints = || list(vec![Value::Integer(Some(4)), Value::Integer(Some(7)), Value::Integer(Some(4))]);
    assert_eq!(text_of(method(&mut host, ints(), M::Contains, &[u(7)])), "true");
    assert_eq!(text_of(method(&mut host, ints(), M::Contains, &[int(5)])), "false");
    assert_eq!(text_of(method(&mut host, ints(), M::IndexOf, &[int(4)])), "0");
    assert_eq!(text_of(method(&mut host, ints(), M::IndexOf, &[int(9)])), "null");
    for _ in 0..20 {
        let Value::Integer(Some(v)) = method(&mut host, ints(), M::RandomChoice, &[]).unwrap().value else { panic!() };
        assert!(v == 4 || v == 7);
    }
    assert_eq!(error_name(method(&mut host, list(vec![]), M::RandomChoice, &[])), errors::INDEX_OUT_OF_BOUNDS_ERROR);

    let mut entries = std::collections::HashMap::new();
    for (k, v) in [("b", 2), ("a", 1), ("c", 3)] {
        entries.insert(DictKey::String(k.into()), Value::Integer(Some(v)));
    }
    let dict = || Value::Dict(Box::new(DictValue {
        key_type: TypeValue::new(T::String, false),
        value_type: TypeValue::new(T::Int, false),
        entries: Some(entries.clone()),
    }));
    assert_eq!(text_of(method(&mut host, dict(), M::Keys, &[])), "[a, b, c]", "sorted keys");
    assert_eq!(text_of(method(&mut host, dict(), M::Values, &[])), "[1, 2, 3]", "in the order of the keys");
    assert_eq!(text_of(method(&mut host, dict(), M::HasKey, &[s("b")])), "true");
    assert_eq!(text_of(method(&mut host, dict(), M::HasKey, &[s("z")])), "false");
    assert_eq!(text_of(method(&mut host, dict(), M::HasKey, &[u(1)])), "false", "a key of another type");
    assert_eq!(error_name(method(&mut host, ints(), M::Keys, &[])), errors::METHOD_ERROR);

    // `length` as a property, through `MemberAccess`.
    assert_eq!(repr(&eval_member_access(&Element::init(ints()), "length").unwrap()), "3");
}

#[test]
fn serialized_values() {
    use BuiltinMethodBytecode as M;
    let mut host = HeadlessHost::new();
    let h = &mut host;
    let list = Value::List(Box::new(ListValue {
        items: Some(vec![Value::Integer(Some(1)), Value::Integer(Some(-2))]),
        r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, false),
    }));
    let text = method(h, list.clone(), M::Serialize, &[]).unwrap().value;
    assert_eq!(text, Value::string("list<int!>[1, -2]"));
    assert_eq!(method(h, text, M::Deserialize, &[]).unwrap().value, list);
    assert_eq!(text_of(method(h, Value::UnsignedInteger(None), M::Serialize, &[])), "null<uint>");
    assert_eq!(error_name(method(h, Value::string("list<int!>[1"), M::Deserialize, &[])), errors::SERIALIZATION_ERROR);
    assert_eq!(error_name(method(h, Value::String(None), M::Deserialize, &[])), errors::NULL_METHOD_ERROR);
    assert_eq!(error_name(method(h, Value::Integer(Some(1)), M::Deserialize, &[])), errors::METHOD_ERROR);
    let ty = Value::Type(Box::new(TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, false)));
    assert_eq!(error_name(method(h, ty, M::Serialize, &[])), errors::SERIALIZATION_ERROR);
}

#[test]
fn text_methods() {
    use BuiltinMethodBytecode as M;
    let mut host = HeadlessHost::new();
    let h = &mut host;
    let el = Element::init;
    let s = Value::string;
    let int = |i: i64| el(Value::Integer(Some(i)));
    let call = |h: &mut HeadlessHost, text: &str, m, args: &[Element]| method(h, Value::string(text), m, args);
    assert_eq!(text_of(call(h, "ab", M::Repeat, &[int(3)])), "ababab");
    assert_eq!(text_of(call(h, "ab", M::Repeat, &[int(0)])), "");
    assert_eq!(error_name(call(h, "ab", M::Repeat, &[int(-1)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(h, "ab", M::Repeat, &[int(i64::MAX)])), errors::ARGUMENT_ERROR);
    assert_eq!(text_of(call(h, "7", M::PadLeft, &[int(3), el(Value::Character(Some('0' as u32)))])), "007");
    assert_eq!(text_of(call(h, "été", M::PadRight, &[int(5), el(s("."))])), "été..");
    assert_eq!(text_of(call(h, "long", M::PadLeft, &[int(2), el(s(" "))])), "long");
    assert_eq!(error_name(call(h, "x", M::PadLeft, &[int(3), el(s("ab"))])), errors::ARGUMENT_ERROR);
    assert_eq!(method(h, s("héllo"), M::CharAt, &[int(1)]).unwrap().value, Value::Character(Some('é' as u32)));
    assert_eq!(method(h, s("héllo"), M::CharAt, &[int(-1)]).unwrap().value, Value::Character(Some('o' as u32)));
    assert_eq!(error_name(call(h, "abc", M::CharAt, &[int(3)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
    assert_eq!(error_name(call(h, "", M::CharAt, &[int(0)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
    let chars = method(h, s("aé"), M::Chars, &[]).unwrap();
    assert_eq!(apica_common::operations::repr(&chars), "[a, é]");
    assert_eq!(method(h, s("banana"), M::Count, &[el(s("an"))]).unwrap().value, Value::UnsignedInteger(Some(2)));
    assert_eq!(error_name(call(h, "a", M::Count, &[el(s(""))])), errors::ARGUMENT_ERROR);
    assert_eq!(method(h, s("éabab"), M::LastIndexOf, &[el(s("ab"))]).unwrap().value, Value::UnsignedInteger(Some(3)));
    assert_eq!(method(h, s("abc"), M::LastIndexOf, &[el(s("z"))]).unwrap().value, Value::UnsignedInteger(None));
    assert_eq!(method(h, s("0123"), M::IsDigit, &[]).unwrap().value, Value::Boolean(Some(true)));
    assert_eq!(method(h, s(""), M::IsDigit, &[]).unwrap().value, Value::Boolean(Some(false)));
    assert_eq!(method(h, s("Été"), M::IsAlpha, &[]).unwrap().value, Value::Boolean(Some(true)));
    assert_eq!(method(h, Value::Character(Some(' ' as u32)), M::IsWhitespace, &[]).unwrap().value, Value::Boolean(Some(true)));
    assert_eq!(method(h, Value::Character(Some('x' as u32)), M::IsDigit, &[]).unwrap().value, Value::Boolean(Some(false)));
    assert_eq!(error_name(method(h, Value::Character(None), M::IsAlpha, &[])), errors::NULL_METHOD_ERROR);
    assert_eq!(text_of(call(h, "  a  ", M::TrimStart, &[])), "a  ");
    assert_eq!(text_of(call(h, "  a  ", M::TrimEnd, &[])), "  a");

    let list = Value::List(Box::new(ListValue {
        items: Some(vec![Value::Integer(Some(1)), Value::Integer(None), Value::Integer(Some(3))]),
        r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, true),
    }));
    assert_eq!(text_of(method(h, list, M::Join, &[el(s(", "))])), "1, null, 3");
    let words = string_list(vec![s("a"), s("b")]);
    assert_eq!(text_of(method(h, words, M::Join, &[el(Value::Character(Some('-' as u32)))])), "a-b");
}

#[test]
fn list_and_dict_reading_methods() {
    use apica_common::bytecodes::TypeBytecode as T;
    use BuiltinMethodBytecode as M;
    let mut host = HeadlessHost::new();
    let h = &mut host;
    let el = Element::init;
    let int = |i: i64| el(Value::Integer(Some(i)));
    let list_of = |items: Vec<Value>, kind| {
        Value::List(Box::new(ListValue { items: Some(items), r#type: TypeValue::new(kind, false) }))
    };
    let ints = |values: &[i64]| list_of(values.iter().map(|&i| Value::Integer(Some(i))).collect(), T::Int);
    let repr = |result: OperationResult| apica_common::operations::repr(&result.unwrap());

    let l = ints(&[4, 1, 3, 1]);
    assert_eq!(repr(method(h, l.clone(), M::Slice, &[int(1), int(3)])), "[1, 3]");
    assert_eq!(repr(method(h, l.clone(), M::Slice, &[int(-2), int(4)])), "[3, 1]");
    assert_eq!(repr(method(h, l.clone(), M::Slice, &[int(2), int(2)])), "[]");
    assert_eq!(error_name(method(h, l.clone(), M::Slice, &[int(3), int(1)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
    assert_eq!(error_name(method(h, l.clone(), M::Slice, &[int(0), int(5)])), errors::INDEX_OUT_OF_BOUNDS_ERROR);
    assert_eq!(method(h, l.clone(), M::First, &[]).unwrap().value, Value::Integer(Some(4)));
    assert_eq!(method(h, l.clone(), M::Last, &[]).unwrap().value, Value::Integer(Some(1)));
    assert_eq!(method(h, l.clone(), M::Min, &[]).unwrap().value, Value::Integer(Some(1)));
    assert_eq!(method(h, l.clone(), M::Max, &[]).unwrap().value, Value::Integer(Some(4)));
    assert_eq!(method(h, l.clone(), M::Sum, &[]).unwrap().value, Value::Integer(Some(9)));
    assert_eq!(method(h, l.clone(), M::Count, &[int(1)]).unwrap().value, Value::UnsignedInteger(Some(2)));
    assert_eq!(method(h, l.clone(), M::LastIndexOf, &[int(1)]).unwrap().value, Value::UnsignedInteger(Some(3)));
    let empty = ints(&[]);
    assert_eq!(method(h, empty.clone(), M::First, &[]).unwrap().value, Value::Integer(None));
    assert_eq!(method(h, empty.clone(), M::Max, &[]).unwrap().value, Value::Integer(None));
    assert_eq!(method(h, empty, M::Sum, &[]).unwrap().value, Value::Integer(Some(0)));
    let floats = list_of(vec![Value::Float(Some(0.5)), Value::Float(Some(1.25))], T::Float);
    assert_eq!(method(h, floats, M::Sum, &[]).unwrap().value, Value::Float(Some(1.75)));
    // Like `+`, integers wrap around.
    assert_eq!(method(h, ints(&[i64::MAX, 1]), M::Sum, &[]).unwrap().value, Value::Integer(Some(i64::MIN)));
    let words = string_list(vec![Value::string("pear"), Value::string("apple")]);
    assert_eq!(method(h, words.clone(), M::Min, &[]).unwrap().value, Value::string("apple"));
    assert_eq!(error_name(method(h, words, M::Sum, &[])), errors::METHOD_ERROR);
    let mixed = list_of(vec![Value::Integer(Some(1)), Value::string("x")], T::Any);
    assert_eq!(error_name(method(h, mixed, M::Max, &[])), errors::TYPE_ERROR);

    let mut entries = std::collections::HashMap::new();
    entries.insert(DictKey::String("a".into()), Value::Integer(Some(1)));
    let dict = Value::Dict(Box::new(apica_common::values::dict_value::DictValue {
        key_type: TypeValue::new(T::String, false),
        value_type: TypeValue::new(T::Int, false),
        entries: Some(entries),
    }));
    assert_eq!(method(h, dict.clone(), M::Get, &[el(Value::string("a")), int(0)]).unwrap().value, Value::Integer(Some(1)));
    assert_eq!(method(h, dict.clone(), M::Get, &[el(Value::string("z")), int(0)]).unwrap().value, Value::Integer(Some(0)));
    assert_eq!(error_name(method(h, dict, M::Get, &[el(Value::string("z")), el(Value::string("x"))])), errors::TYPE_ERROR);
}
