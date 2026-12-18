//! Random numbers and noise.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::operations::builtins::functions::{
    arg, extract_u64, float_args, float_value, min_greater_than_max,
};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::Value;
use crate::host::Host;
use crate::host::random::noise_2d;
use super::arguments::extract_i64;

/// Random numbers and noise.
pub(super) fn random_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::RandomInt => {
            let min = extract_i64(arg(args, 0, "RandomInt")?, "RandomInt")?;
            let max = extract_i64(arg(args, 1, "RandomInt")?, "RandomInt")?;
            if min > max {
                return Err(min_greater_than_max(min, max, "RandomInt"));
            }
            Ok(Element::init(Value::Integer(Some(host.rng().range_i64(min, max)))))
        }
        B::RandomUint => {
            let min = extract_u64(arg(args, 0, "RandomUint")?, "RandomUint")?;
            let max = extract_u64(arg(args, 1, "RandomUint")?, "RandomUint")?;
            if min > max {
                return Err(min_greater_than_max(min, max, "RandomUint"));
            }
            Ok(Element::init(Value::UnsignedInteger(Some(host.rng().range_u64(min, max)))))
        }
        B::RandomFloat => float_value(host.rng().unit_f64()),
        B::RandomFloatRange => {
            let [min, max] = float_args(args, "RandomFloatRange")?;
            if !min.is_finite() || !max.is_finite() {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid range `{min}`..`{max}` in `APICA::RandomFloatRange`: expected finite numbers"),
                ));
            }
            if min > max {
                return Err(min_greater_than_max(min, max, "RandomFloatRange"));
            }
            let value = min + (max - min) * host.rng().unit_f64();
            // Rounding can reach `max`, excluded.
            float_value(if value < max { value } else { min })
        }
        B::RandomBool => Ok(Element::init(Value::Boolean(Some(host.rng().next_u64() >> 63 == 1)))),
        B::Chance => {
            let [probability] = float_args(args, "Chance")?;
            if probability.is_nan() {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    "Invalid probability `NaN` in `APICA::Chance`",
                ));
            }
            // Below 0: never, from 1: always.
            Ok(Element::init(Value::Boolean(Some(host.rng().unit_f64() < probability))))
        }
        B::SetRandomSeed => {
            let seed = extract_u64(arg(args, 0, "SetRandomSeed")?, "SetRandomSeed")?;
            *host.rng() = crate::host::random::Rng::from_seed(seed);
            Ok(Element::init(Value::Null))
        }

        B::Noise2D => {
            let [x, y] = float_args(args, "Noise2D")?;
            let seed = extract_u64(arg(args, 2, "Noise2D")?, "Noise2D")?;
            if !(x.is_finite() && y.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid point ({x}, {y}) in `APICA::Noise2D`: expected finite numbers"),
                ));
            }
            float_value(noise_2d(x, y, seed))
        }
        _ => unreachable!("routed by the caller"),
    }
}
