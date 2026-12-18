//! Numbers, random numbers and collisions.

use apica_common::bytecodes::{BuiltinFunctionBytecode, BuiltinMethodBytecode};
use apica_common::constants::errors;
use apica_common::operations::repr;
use apica_common::operations::builtins::functions::{parse_float, parse_int, parse_uint};
use apica_common::results::Element;
use apica_common::values::{ListValue, TypeValue, Value};
use crate::host::HeadlessHost;
use crate::vm::builtins::rights::VmRights;
use super::{call, error_name, f, float, floats, int, method, run, s, u};
use super::super::eval_builtin_function;
use super::super::texts::format_number;

#[test]
fn moves_in_a_tilemap() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let tiles = |items: &[i64]| Element::init(Value::List(Box::new(ListValue {
        items: Some(items.iter().map(|v| Value::Integer(Some(*v))).collect()),
        r#type: TypeValue::new(apica_common::bytecodes::TypeBytecode::Int, false),
    })));
    // A floor of 1 and 2, a wall of 1 on the right; 3 is not solid.
    let map = [-1, -1, 3, 1, -1, -1, 3, 1, 1, 2, 1, 1];
    let args = |at: (f64, f64), by: (f64, f64), map: &[i64], columns, tile: f64, solid: &[i64]| {
        [float(at.0), float(at.1), u(8), u(8), float(by.0), float(by.1), tiles(map), u(columns), float(tile), u(16), tiles(solid)]
    };
    let mut go = |at, by, solid: &[i64]| {
        let Value::Struct(moved) = run(&mut host, B::MoveRectInTilemap, &args(at, by, &map, 4, 16.0, solid)) else {
            panic!("expected a structure");
        };
        moved.fields.unwrap().into_iter().map(|(_, v)| repr(&Element::init(v))).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(go((2.0, 2.0), (100.0, 100.0), &[1, 2]), "40.0 24.0 false true false true");
    assert_eq!(go((2.0, 24.0), (5.0, 1.0), &[1, 2]), "7.0 24.0 false false false true", "slides over the floor tiles");
    assert_eq!(go((18.0, 20.0), (0.0, 100.0), &[1]), "18.0 120.0 false false false false", "2 is a hole");
    assert_eq!(go((2.0, 2.0), (-100.0, -50.0), &[1, 2]), "-98.0 -48.0 false false false false", "nothing solid outside");
    assert_eq!(go((2.0, 2.0), (100.0, 0.0), &[]), "102.0 2.0 false false false false");
    for bad in [
        args((0.0, 0.0), (1.0, 1.0), &map, 0, 16.0, &[1]),
        args((0.0, 0.0), (1.0, 1.0), &map, 5, 16.0, &[1]),
        args((0.0, 0.0), (1.0, 1.0), &map, 4, 0.0, &[1]),
        args((0.0, 0.0), (f64::NAN, 1.0), &map, 4, 16.0, &[1]),
    ] {
        assert_eq!(error_name(eval_builtin_function(B::MoveRectInTilemap, &bad, VmRights::App, &mut host)), errors::ARGUMENT_ERROR);
    }
}

#[test]
fn random() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let draws = |host: &mut HeadlessHost| -> Vec<String> {
        (0..20).map(|_| repr(&Element::init(run(host, B::RandomInt, &[int(-5), int(5)])))).collect()
    };
    run(&mut host, B::SetRandomSeed, &[u(1234)]);
    let first = draws(&mut host);
    run(&mut host, B::SetRandomSeed, &[u(1234)]);
    assert_eq!(draws(&mut host), first, "the same seed gives the same values");

    for _ in 0..200 {
        let Value::Integer(Some(v)) = run(&mut host, B::RandomInt, &[int(-5), int(5)]) else { panic!() };
        assert!((-5..=5).contains(&v));
        let Value::UnsignedInteger(Some(v)) = run(&mut host, B::RandomUint, &[u(3), u(4)]) else { panic!() };
        assert!((3..=4).contains(&v));
        let Value::Float(Some(v)) = run(&mut host, B::RandomFloat, &[]) else { panic!() };
        assert!((0.0..1.0).contains(&v));
        let Value::Float(Some(v)) = run(&mut host, B::RandomFloatRange, &[float(-1.0), float(1.0)]) else { panic!() };
        assert!((-1.0..1.0).contains(&v));
        assert!(matches!(run(&mut host, B::RandomBool, &[]), Value::Boolean(Some(_))));
    }
    assert!(matches!(run(&mut host, B::RandomInt, &[int(7), int(7)]), Value::Integer(Some(7))));
    assert!(matches!(run(&mut host, B::RandomFloatRange, &[float(2.0), float(2.0)]), Value::Float(Some(2.0))));
    assert!(matches!(run(&mut host, B::Chance, &[float(0.0)]), Value::Boolean(Some(false))));
    assert!(matches!(run(&mut host, B::Chance, &[float(1.0)]), Value::Boolean(Some(true))));

    let call = |host: &mut HeadlessHost, bytecode, args: &[Element]| {
        eval_builtin_function(bytecode, args, VmRights::Mod, host)
    };
    assert_eq!(error_name(call(&mut host, B::RandomInt, &[int(2), int(1)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::RandomUint, &[u(2), u(1)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::RandomFloatRange, &[float(1.0), float(0.0)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::RandomFloatRange, &[float(0.0), float(f64::INFINITY)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, B::Chance, &[float(f64::NAN)])), errors::ARGUMENT_ERROR);
}

#[test]
fn numeric_builtins_keep_the_type_of_their_arguments() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let mut v = |bytecode, args: &[Element]| run(&mut host, bytecode, args);

    assert!(matches!(v(B::Abs, &[int(-3)]), Value::Integer(Some(3))));
    assert!(matches!(v(B::Abs, &[u(3)]), Value::UnsignedInteger(Some(3))));
    assert!(matches!(v(B::Abs, &[float(-1.5)]), Value::Float(Some(1.5))));
    assert!(matches!(v(B::Abs, &[int(i64::MIN)]), Value::Integer(Some(i64::MIN))), "wraps like `-`");
    assert!(matches!(v(B::Sign, &[int(-9)]), Value::Integer(Some(-1))));
    assert!(matches!(v(B::Sign, &[u(9)]), Value::UnsignedInteger(Some(1))));
    assert!(matches!(v(B::Sign, &[u(0)]), Value::UnsignedInteger(Some(0))));
    assert!(matches!(v(B::Sign, &[float(0.0)]), Value::Float(Some(0.0))));
    assert!(matches!(v(B::Sign, &[float(-0.5)]), Value::Float(Some(-1.0))));

    // `float` wins over `int`, `int` over `uint`.
    assert!(matches!(v(B::Min, &[u(2), u(5)]), Value::UnsignedInteger(Some(2))));
    assert!(matches!(v(B::Min, &[u(2), int(-5)]), Value::Integer(Some(-5))));
    assert!(matches!(v(B::Max, &[u(2), float(0.5)]), Value::Float(Some(2.0))));
    assert!(matches!(v(B::Max, &[int(-2), int(-1)]), Value::Integer(Some(-1))));

    assert!(matches!(v(B::Clamp, &[int(15), u(0), u(10)]), Value::Integer(Some(10))));
    assert!(matches!(v(B::Clamp, &[u(5), u(0), u(10)]), Value::UnsignedInteger(Some(5))));
    assert!(matches!(v(B::Clamp, &[float(-1.0), u(0), u(1)]), Value::Float(Some(0.0))));
    let call = |host: &mut HeadlessHost, args: &[Element]| {
        eval_builtin_function(B::Clamp, args, VmRights::Mod, host)
    };
    assert_eq!(error_name(call(&mut host, &[u(1), u(10), u(0)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, &[float(1.0), float(f64::NAN), u(0)])), errors::ARGUMENT_ERROR);
    assert_eq!(error_name(call(&mut host, &[s("1"), u(0), u(1)])), errors::ARGUMENT_ERROR);
}

#[test]
fn float_math() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let mut f = |bytecode, args: &[Element]| match run(&mut host, bytecode, args) {
        Value::Float(Some(v)) => v,
        other => panic!("{bytecode:?} returned {other:?}"),
    };
    let close = |a: f64, b: f64| (a - b).abs() < 1e-12;

    assert_eq!(f(B::Sqrt, &[u(16)]), 4.0);
    assert_eq!(f(B::Pow, &[u(2), int(-1)]), 0.5);
    assert_eq!(f(B::Floor, &[float(-1.5)]), -2.0);
    assert_eq!(f(B::Ceil, &[float(-1.5)]), -1.0);
    assert_eq!(f(B::Round, &[float(2.5)]), 3.0);
    assert_eq!(f(B::Round, &[float(-2.5)]), -3.0);
    assert_eq!(f(B::Lerp, &[u(10), u(20), float(0.25)]), 12.5);
    assert!(close(f(B::Sin, &[float(std::f64::consts::FRAC_PI_2)]), 1.0));
    assert!(close(f(B::Cos, &[u(0)]), 1.0));
    assert!(close(f(B::Tan, &[float(std::f64::consts::FRAC_PI_4)]), 1.0));
    assert!(close(f(B::Atan2, &[u(1), u(0)]), std::f64::consts::FRAC_PI_2));
    assert!(close(f(B::ToRadians, &[u(180)]), std::f64::consts::PI));
    assert!(close(f(B::ToDegrees, &[float(std::f64::consts::PI)]), 180.0));
    assert_eq!(f(B::Distance, &[u(0), u(0), u(3), u(4)]), 5.0);
    assert!(close(f(B::Angle, &[u(0), u(0), u(0), u(1)]), std::f64::consts::FRAC_PI_2));

    let result = eval_builtin_function(B::Sqrt, &[int(-1)], VmRights::Mod, &mut host);
    assert_eq!(error_name(result), errors::NEGATIVE_OPERAND_ERROR);
}

#[test]
fn conversions() {
    assert_eq!(parse_int("42"), Some(42));
    assert_eq!(parse_int("  -42 "), Some(-42));
    assert_eq!(parse_int("+7"), Some(7));
    assert_eq!(parse_int("0xFF"), Some(255));
    assert_eq!(parse_int("-0b101"), Some(-5));
    assert_eq!(parse_int("0o17"), Some(15));
    assert_eq!(parse_int("-9223372036854775808"), Some(i64::MIN));
    assert_eq!(parse_int("9223372036854775808"), None);
    for bad in ["", "-", "0x", "1.5", "12a", "--1", "-+1", "0x-1", "one"] {
        assert_eq!(parse_int(bad), None, "{bad:?}");
    }
    assert_eq!(parse_uint("18446744073709551615"), Some(u64::MAX));
    assert_eq!(parse_uint("0x10"), Some(16));
    assert_eq!(parse_uint("-1"), None);
    assert_eq!(parse_float("1.5"), Some(1.5));
    assert_eq!(parse_float(" -2 "), Some(-2.0));
    assert_eq!(parse_float("3e2"), Some(300.0));
    for bad in ["", "abc", "inf", "NaN", "1e400", "1,5"] {
        assert_eq!(parse_float(bad), None, "{bad:?}");
    }

    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    assert!(matches!(run(&mut host, B::ParseInt, &[s("x")]), Value::Integer(None)));
    assert!(matches!(run(&mut host, B::ParseUint, &[s("8")]), Value::UnsignedInteger(Some(8))));
    assert!(matches!(run(&mut host, B::ParseFloat, &[s("0.5")]), Value::Float(Some(0.5))));
}

#[test]
fn collisions() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let mut hit = |bytecode, values: &[f64]| {
        let args: Vec<Element> = values.iter().map(|v| float(*v)).collect();
        match run(&mut host, bytecode, &args) {
            Value::Boolean(Some(b)) => b,
            other => panic!("{other:?}"),
        }
    };
    assert!(hit(B::CheckRectsCollision, &[0.0, 0.0, 10.0, 10.0, 5.0, 5.0, 10.0, 10.0]));
    assert!(!hit(B::CheckRectsCollision, &[0.0, 0.0, 10.0, 10.0, 10.0, 0.0, 10.0, 10.0]), "touching edges");
    assert!(hit(B::CheckRectsCollision, &[-5.0, -5.0, 6.0, 6.0, 0.0, 0.0, 1.0, 1.0]));
    assert!(hit(B::CheckCirclesCollision, &[0.0, 0.0, 5.0, 8.0, 0.0, 4.0]));
    assert!(!hit(B::CheckCirclesCollision, &[0.0, 0.0, 5.0, 10.0, 0.0, 5.0]), "touching circles");
    assert!(hit(B::CheckCircleRectCollision, &[15.0, 5.0, 6.0, 0.0, 0.0, 10.0, 10.0]));
    assert!(!hit(B::CheckCircleRectCollision, &[14.0, 14.0, 5.0, 0.0, 0.0, 10.0, 10.0]), "near the corner");
    assert!(hit(B::CheckCircleRectCollision, &[5.0, 5.0, 1.0, 0.0, 0.0, 10.0, 10.0]), "centre inside");
    assert!(hit(B::IsPointInRect, &[0.0, 0.0, 0.0, 0.0, 10.0, 10.0]));
    assert!(!hit(B::IsPointInRect, &[10.0, 5.0, 0.0, 0.0, 10.0, 10.0]), "the right edge is outside");
    assert!(hit(B::IsPointInCircle, &[3.0, 4.0, 0.0, 0.0, 5.0]));
    assert!(!hit(B::IsPointInCircle, &[3.0, 4.1, 0.0, 0.0, 5.0]));

    let result = eval_builtin_function(
        B::IsPointInRect,
        &[float(0.0), float(0.0), float(0.0), float(0.0), float(-1.0), float(1.0)],
        VmRights::Mod,
        &mut host,
    );
    assert_eq!(error_name(result), errors::ARGUMENT_ERROR);
}

#[test]
fn moving_rectangles() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let args = |dx: f64, obstacles: &[f64]| [f(0.0), f(0.0), f(8.0), f(8.0), f(dx), f(2.0), floats(obstacles)];
    let Value::Struct(result) = run(&mut host, B::MoveRect, &args(100.0, &[20.0, 0.0, 4.0, 30.0])) else {
        panic!("expected a structure");
    };
    assert_eq!(result.name.as_ref(), "APICA::MoveResult");
    let fields: Vec<String> =
        result.fields.unwrap().into_iter().map(|(name, value)| format!("{name}={}", repr(&Element::init(value)))).collect();
    assert_eq!(fields, ["x=12.0", "y=2.0", "hit_left=false", "hit_right=true", "hit_top=false", "hit_bottom=false"]);
    for bad in [
        args(f64::NAN, &[]),
        args(1.0, &[0.0, 0.0, 1.0]),
        args(1.0, &[0.0, 0.0, -1.0, 1.0]),
        args(1.0, &[0.0, f64::INFINITY, 1.0, 1.0]),
    ] {
        assert_eq!(error_name(call(&mut host, B::MoveRect, &bad)), errors::ARGUMENT_ERROR, "{bad:?}");
    }
}

#[test]
fn maths_text_and_time() {
    use BuiltinFunctionBytecode as B;
    use BuiltinMethodBytecode as M;
    let mut host = HeadlessHost::new();
    let value = |host: &mut HeadlessHost, b, args: &[Element]| call(host, b, args).unwrap().value;
    assert_eq!(value(&mut host, B::SmoothStep, &[f(0.0), f(1.0), f(0.5)]), Value::Float(Some(0.5)));
    assert_eq!(value(&mut host, B::SmoothStep, &[f(0.0), f(1.0), f(2.0)]), Value::Float(Some(1.0)));
    assert_eq!(value(&mut host, B::SmoothStep, &[f(1.0), f(1.0), f(0.0)]), Value::Float(Some(0.0)));
    assert_eq!(value(&mut host, B::Fract, &[f(-1.25)]), Value::Float(Some(0.75)));
    assert_eq!(value(&mut host, B::Hypot, &[f(3.0), f(4.0)]), Value::Float(Some(5.0)));
    assert_eq!(value(&mut host, B::Remap, &[f(5.0), f(0.0), f(10.0), f(100.0), f(200.0)]), Value::Float(Some(150.0)));
    assert_eq!(error_name(call(&mut host, B::Remap, &[f(5.0), f(1.0), f(1.0), f(0.0), f(1.0)])), errors::ARGUMENT_ERROR);
    assert_eq!(value(&mut host, B::FormatFloat, &[f(1.23456), u(2)]), Value::string("1.23"));
    assert_eq!(value(&mut host, B::FormatFloat, &[f(2.5), u(0)]), Value::string("2"));
    assert_eq!(error_name(call(&mut host, B::FormatFloat, &[f(1.0), u(21)])), errors::ARGUMENT_ERROR);
    let Value::UnsignedInteger(Some(now)) = value(&mut host, B::GetActualTimestamp, &[]) else { panic!("a timestamp") };
    assert!(now > 1_700_000_000);

    assert_eq!(method(&mut host, Value::string(" -12 "), M::ToInt, &[]).unwrap().value, Value::Integer(Some(-12)));
    assert_eq!(method(&mut host, Value::string("-12"), M::ToUint, &[]).unwrap().value, Value::UnsignedInteger(None));
    assert_eq!(method(&mut host, Value::string("1.5"), M::ToFloat, &[]).unwrap().value, Value::Float(Some(1.5)));
    assert_eq!(method(&mut host, Value::string("abc"), M::ToInt, &[]).unwrap().value, Value::Integer(None));
}

#[test]
fn animation_and_maths_utilities() {
    use BuiltinFunctionBytecode as B;
    let mut host = HeadlessHost::new();
    let f = |host: &mut HeadlessHost, bytecode, args: &[Element]| match run(host, bytecode, args) {
        Value::Float(Some(v)) => v,
        other => panic!("{other:?}"),
    };
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
    for bytecode in [B::EaseIn, B::EaseOut, B::EaseInOut] {
        assert_eq!(f(&mut host, bytecode, &[u(0)]), 0.0);
        assert_eq!(f(&mut host, bytecode, &[u(1)]), 1.0);
        assert_eq!(f(&mut host, bytecode, &[u(2)]), 1.0, "t is clamped");
    }
    assert!(close(f(&mut host, B::EaseIn, &[float(0.5)]), 0.125));
    assert!(close(f(&mut host, B::EaseOut, &[float(0.5)]), 0.875));
    assert!(close(f(&mut host, B::EaseInOut, &[float(0.5)]), 0.5));
    assert!(close(f(&mut host, B::EaseInOut, &[float(0.25)]), 0.0625));

    // Wrap keeps the type of its arguments, like Clamp.
    assert_eq!(run(&mut host, B::Wrap, &[int(-1), u(0), u(5)]), Value::Integer(Some(4)));
    assert_eq!(run(&mut host, B::Wrap, &[u(12), u(10), u(13)]), Value::UnsignedInteger(Some(12)));
    assert_eq!(run(&mut host, B::Wrap, &[u(2), u(10), u(13)]), Value::UnsignedInteger(Some(11)));
    assert_eq!(run(&mut host, B::Wrap, &[int(i64::MAX), int(i64::MIN), int(i64::MAX)]), Value::Integer(Some(i64::MIN)));
    assert_eq!(run(&mut host, B::Wrap, &[float(370.0), u(0), u(360)]), Value::Float(Some(10.0)));
    assert_eq!(run(&mut host, B::Wrap, &[float(-0.5), u(0), u(1)]), Value::Float(Some(0.5)));
    assert_eq!(run(&mut host, B::Wrap, &[float(-1e-20), u(0), u(1)]), Value::Float(Some(0.0)), "never max");

    assert_eq!(f(&mut host, B::MoveTowards, &[u(0), u(10), u(3)]), 3.0);
    assert_eq!(f(&mut host, B::MoveTowards, &[u(10), u(0), u(3)]), 7.0);
    assert_eq!(f(&mut host, B::MoveTowards, &[u(9), u(10), u(3)]), 10.0, "does not go past the target");

    assert!(close(f(&mut host, B::Asin, &[u(1)]), std::f64::consts::FRAC_PI_2));
    assert!(close(f(&mut host, B::Acos, &[int(-1)]), std::f64::consts::PI));
    assert!(close(f(&mut host, B::Log, &[float(std::f64::consts::E)]), 1.0));
    assert!(close(f(&mut host, B::Exp, &[u(0)]), 1.0));
    let n = f(&mut host, B::Noise2D, &[float(1.5), float(2.25), u(7)]);
    assert!((-1.0..=1.0).contains(&n));
    assert_eq!(f(&mut host, B::Noise2D, &[float(1.5), float(2.25), u(7)]), n);

    for (bytecode, args) in [
        (B::Wrap, vec![u(1), u(5), u(5)]),
        (B::Wrap, vec![float(1.0), u(5), u(0)]),
        (B::MoveTowards, vec![u(0), u(1), int(-1)]),
        (B::Asin, vec![float(1.5)]),
        (B::Acos, vec![int(-2)]),
        (B::Log, vec![u(0)]),
        (B::Noise2D, vec![float(f64::NAN), u(0), u(0)]),
    ] {
        let result = eval_builtin_function(bytecode, &args, VmRights::App, &mut host);
        assert_eq!(error_name(result), errors::ARGUMENT_ERROR, "{bytecode:?} {args:?}");
    }
}

#[test]
fn numbers_by_language() {
    assert_eq!(format_number(1234567.891, 2, "en"), "1,234,567.89");
    assert_eq!(format_number(1234567.891, 2, "fr"), "1 234 567,89");
    assert_eq!(format_number(-1234.6, 0, "de"), "-1.235");
    assert_eq!(format_number(999.0, 1, "en"), "999.0");
    assert_eq!(format_number(-0.001, 2, "en"), "0.00");
    assert_eq!(format_number(f64::NAN, 2, "en"), "NaN");
}
