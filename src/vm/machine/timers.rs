//! Timers of the applications: `APICA::After`, `APICA::Every` and `APICA::Tween`. The virtual
//! machine advances them before each `update`, and calls the functions that are due.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::graphics::easing::ApicaEasing;
use apica_common::constants::errors;
use apica_common::operations as ops;
use apica_common::operations::builtins::functions::{arg, extract_f64, extract_u64};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{FunctionValue, ReferenceValue, Value};

/// Most timers of an application at once: more are created by mistake, each frame.
const MAX_TIMERS: usize = 10_000;
/// Most calls of an `APICA::Every` function in one frame, after which the time left is dropped.
const MAX_CALLS_PER_FRAME: usize = 16;

#[derive(Debug, Clone, Default)]
pub struct Timers {
    timers: Vec<Timer>,
    last_id: u64,
}

#[derive(Debug, Clone)]
struct Timer {
    id: u64,
    kind: TimerKind,
    /// Stopped by `APICA::PauseTimer`, until `APICA::ResumeTimer`.
    paused: bool,
}

#[derive(Debug, Clone)]
enum TimerKind {
    /// Calls `address` once, in `remaining` seconds.
    After { remaining: f64, address: usize },
    /// Calls `address` each `interval` seconds, the next time in `remaining` seconds.
    Every { remaining: f64, interval: f64, address: usize },
    Tween { elapsed: f64, duration: f64, target: ReferenceValue, from: f64, to: f64, easing: ApicaEasing },
}

/// What a timer asks of the virtual machine in a frame.
pub enum Due {
    /// Calls the function `address`, `times` times.
    Call { address: usize, times: usize },
    /// Stores a number in the variable; the timer is cancelled if it no longer exists.
    Store { target: ReferenceValue, value: f64 },
}

/// Whether the function is one of those of this module.
pub const fn is_timer_function(bytecode: BuiltinFunctionBytecode) -> bool {
    use BuiltinFunctionBytecode as B;
    matches!(
        bytecode,
        B::After | B::Every | B::Tween | B::CancelTimer | B::IsTimerActive | B::PauseTimer | B::ResumeTimer | B::GetTimerRemaining
    )
}

impl Timers {
    /// Runs a function of this module. `read` gives the value a reference designates, when the
    /// reference still holds between two frames.
    pub fn call(
        &mut self,
        bytecode: BuiltinFunctionBytecode,
        args: &[Element],
        read: impl FnOnce(&ReferenceValue) -> Result<Value, Signal>,
    ) -> OperationResult {
        use BuiltinFunctionBytecode as B;
        let name = format!("{bytecode:?}");
        let kind = match bytecode {
            B::After => {
                let remaining = seconds(args, 0, "delay", &name)?;
                TimerKind::After { remaining, address: function(args, 1, &name)? }
            }
            B::Every => {
                let interval = seconds(args, 0, "interval", &name)?;
                TimerKind::Every { remaining: interval, interval, address: function(args, 1, &name)? }
            }
            B::Tween => {
                let Value::Reference(target) = &arg(args, 0, &name)?.value else {
                    return Err(invalid("target", "expected a reference to a number", &name));
                };
                let from = match read(target)? {
                    Value::Integer(Some(v)) => v as f64,
                    Value::UnsignedInteger(Some(v)) => v as f64,
                    Value::Float(Some(v)) => v,
                    _ => return Err(invalid("target", "expected a reference to a non-null number", &name)),
                };
                let to = extract_f64(arg(args, 1, &name)?, &name)?;
                if !to.is_finite() {
                    return Err(invalid("end value", "expected a finite number", &name));
                }
                let duration = seconds(args, 2, "duration", &name)?;
                let easing = extract_u64(arg(args, 3, &name)?, &name)?;
                let easing = ApicaEasing::from_u64(easing)
                    .ok_or_else(|| invalid("easing", "expected a member of `APICA::Easing`", &name))?;
                // The last animation of a variable replaces the one it had.
                self.timers.retain(|timer| match &timer.kind {
                    TimerKind::Tween { target: other, .. } => other.index != target.index || other.path != target.path,
                    _ => true,
                });
                TimerKind::Tween { elapsed: 0.0, duration, target: (**target).clone(), from, to, easing }
            }
            B::CancelTimer => {
                let id = extract_u64(arg(args, 0, &name)?, &name)?;
                self.timers.retain(|timer| timer.id != id);
                return Ok(Element::init(Value::Null));
            }
            B::PauseTimer | B::ResumeTimer => {
                let id = extract_u64(arg(args, 0, &name)?, &name)?;
                if let Some(timer) = self.timers.iter_mut().find(|timer| timer.id == id) {
                    timer.paused = bytecode == B::PauseTimer;
                }
                return Ok(Element::init(Value::Null));
            }
            B::GetTimerRemaining => {
                let id = extract_u64(arg(args, 0, &name)?, &name)?;
                let remaining = self.timers.iter().find(|timer| timer.id == id).map(|timer| match &timer.kind {
                    TimerKind::After { remaining, .. } | TimerKind::Every { remaining, .. } => remaining.max(0.0),
                    TimerKind::Tween { elapsed, duration, .. } => (duration - elapsed).max(0.0),
                });
                return Ok(Element::init(Value::Float(remaining)));
            }
            _ => {
                let id = extract_u64(arg(args, 0, &name)?, &name)?;
                let is_active = self.timers.iter().any(|timer| timer.id == id);
                return Ok(Element::init(Value::Boolean(Some(is_active))));
            }
        };
        if self.timers.len() >= MAX_TIMERS {
            return Err(Signal::error(
                errors::ARGUMENT_ERROR,
                format!("Too many timers in `APICA::{name}`: {MAX_TIMERS} are already running"),
            ));
        }
        self.last_id += 1;
        self.timers.push(Timer { id: self.last_id, kind, paused: false });
        Ok(Element::init(Value::UnsignedInteger(Some(self.last_id))))
    }

    /// The timers to advance in this frame: not those that a function called meanwhile creates.
    pub fn ids(&self) -> Vec<u64> {
        self.timers.iter().map(|timer| timer.id).collect()
    }

    pub fn cancel(&mut self, id: u64) {
        self.timers.retain(|timer| timer.id != id);
    }

    /// Advances a timer, forgotten once it is over.
    pub fn advance(&mut self, id: u64, delta_time: f64) -> Option<Due> {
        let index = self.timers.iter().position(|timer| timer.id == id && !timer.paused)?;
        let (due, is_over) = match &mut self.timers[index].kind {
            TimerKind::After { remaining, address } => {
                *remaining -= delta_time;
                let is_over = is_elapsed(*remaining);
                (is_over.then_some(Due::Call { address: *address, times: 1 }), is_over)
            }
            TimerKind::Every { remaining, interval, address } => {
                *remaining -= delta_time;
                let mut times = 0;
                while is_elapsed(*remaining) && times < MAX_CALLS_PER_FRAME {
                    times += 1;
                    *remaining += *interval;
                    // `Every(0, f)`: once a frame.
                    if *interval == 0.0 {
                        break;
                    }
                }
                if is_elapsed(*remaining) {
                    *remaining = *interval;
                }
                ((times > 0).then_some(Due::Call { address: *address, times }), false)
            }
            TimerKind::Tween { elapsed, duration, target, from, to, easing } => {
                *elapsed += delta_time;
                let is_over = is_elapsed(*duration - *elapsed);
                let value =
                    if is_over { *to } else { *from + (*to - *from) * easing.apply(*elapsed / *duration) };
                (Some(Due::Store { target: target.clone(), value }), is_over)
            }
        };
        if is_over {
            self.timers.remove(index);
        }
        due
    }
}

/// Whether no time is left: sixty frames of a sixtieth of a second make a second, whatever the
/// rounding of their sum.
fn is_elapsed(remaining: f64) -> bool {
    remaining <= 1e-9
}

/// The number to store in a variable that holds `current`: rounded for an integer.
pub fn store(current: &mut Element, value: f64) -> OperationResult {
    let value = match current.value {
        Value::Integer(_) => Value::Integer(Some(value.round() as i64)),
        Value::UnsignedInteger(_) => Value::UnsignedInteger(Some(value.round() as u64)),
        _ => Value::Float(Some(value)),
    };
    ops::assign(current, &Element::init(value))
}

fn invalid(what: &str, reason: &str, name: &str) -> Signal {
    Signal::error(errors::ARGUMENT_ERROR, format!("Invalid {what} in `APICA::{name}`: {reason}"))
}

/// A time in seconds: finite, not negative.
fn seconds(args: &[Element], index: usize, what: &str, name: &str) -> Result<f64, Signal> {
    let value = extract_f64(arg(args, index, name)?, name)?;
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(what, "expected a positive number of seconds", name))
    }
}

/// First instruction of a function that takes nothing.
fn function(args: &[Element], index: usize, name: &str) -> Result<usize, Signal> {
    match &arg(args, index, name)?.value {
        Value::Function(function) => match &**function {
            FunctionValue { address: Some(address), .. } if function.arity() == 0 => Ok(*address as usize),
            FunctionValue { address: None, .. } => Err(invalid("function", "it is null", name)),
            _ => Err(invalid("function", "expected a function without parameters", name)),
        },
        _ => Err(invalid("function", "expected a function without parameters", name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apica_common::bytecodes::{BuiltinFunctionBytecode as B, TypeBytecode};
    use apica_common::values::TypeValue;

    fn float(value: f64) -> Element {
        Element::init(Value::Float(Some(value)))
    }

    /// A function without parameters whose code is at `address`.
    fn callback(address: u32, arity: usize) -> Element {
        let contained = vec![TypeValue::new(TypeBytecode::Int, false); arity + 1];
        let r#type = TypeValue::with_contained(TypeBytecode::Function, false, contained);
        Element::init(Value::Function(Box::new(FunctionValue { address: Some(address), r#type })))
    }

    fn reference(index: u32) -> Element {
        let r#type = TypeValue::new(TypeBytecode::Reference, false);
        Element::init(Value::Reference(Box::new(ReferenceValue { index: Some(index), r#type, path: Vec::new() })))
    }

    fn call(timers: &mut Timers, bytecode: B, args: &[Element]) -> Result<u64, Signal> {
        match timers.call(bytecode, args, |_| Ok(Value::Integer(Some(10))))?.value {
            Value::UnsignedInteger(Some(id)) => Ok(id),
            Value::Boolean(Some(is_active)) => Ok(u64::from(is_active)),
            _ => Ok(0),
        }
    }

    fn calls(due: Option<Due>) -> usize {
        match due {
            Some(Due::Call { times, .. }) => times,
            _ => 0,
        }
    }

    #[test]
    fn functions_are_called_in_time() {
        let mut timers = Timers::default();
        let after = call(&mut timers, B::After, &[float(0.25), callback(7, 0)]).unwrap();
        let every = call(&mut timers, B::Every, &[float(0.5), callback(8, 0)]).unwrap();
        let id = |id: u64| [Element::init(Value::UnsignedInteger(Some(id)))];
        assert_eq!(calls(timers.advance(after, 0.2)), 0);
        assert_eq!(call(&mut timers, B::IsTimerActive, &id(after)).unwrap(), 1);
        assert!(matches!(timers.advance(after, 0.05), Some(Due::Call { address: 7, times: 1 })));
        assert_eq!(call(&mut timers, B::IsTimerActive, &id(after)).unwrap(), 0);
        assert!(timers.advance(after, 1.0).is_none());

        // The time left is kept, and a long frame catches up.
        assert_eq!(calls(timers.advance(every, 0.6)), 1);
        assert_eq!(calls(timers.advance(every, 0.4)), 1);
        assert_eq!(calls(timers.advance(every, 1.5)), 3);
        assert_eq!(calls(timers.advance(every, 1000.0)), MAX_CALLS_PER_FRAME);
        call(&mut timers, B::CancelTimer, &id(every)).unwrap();
        assert!(timers.ids().is_empty());

        let each_frame = call(&mut timers, B::Every, &[float(0.0), callback(8, 0)]).unwrap();
        assert_eq!(calls(timers.advance(each_frame, 0.016)), 1);
    }

    #[test]
    fn tweens_end_on_their_value() {
        let mut timers = Timers::default();
        let linear = Element::init(Value::UnsignedInteger(Some(ApicaEasing::Linear as u64)));
        let args = |index| [reference(index), float(20.0), float(2.0), linear.clone()];
        let first = call(&mut timers, B::Tween, &args(3)).unwrap();
        let other = call(&mut timers, B::Tween, &args(4)).unwrap();
        // A new tween of the variable replaces the one it had.
        let second = call(&mut timers, B::Tween, &args(3)).unwrap();
        assert_eq!(timers.ids(), [other, second]);
        assert!(timers.advance(first, 1.0).is_none());
        let value = |due| match due {
            Some(Due::Store { value, .. }) => value,
            _ => f64::NAN,
        };
        assert_eq!(value(timers.advance(second, 1.0)), 15.0);
        assert_eq!(value(timers.advance(second, 5.0)), 20.0);
        assert_eq!(timers.ids(), [other]);

        let mut integer = Element::init(Value::Integer(Some(1)));
        store(&mut integer, 2.6).unwrap();
        assert!(matches!(integer.value, Value::Integer(Some(3))));
    }

    #[test]
    fn paused_timers_wait() {
        let mut timers = Timers::default();
        let id = call(&mut timers, B::After, &[float(1.0), callback(4, 0)]).unwrap();
        let remaining = |timers: &mut Timers| timers.call(B::GetTimerRemaining, &[Element::init(Value::UnsignedInteger(Some(id)))], |_| unreachable!()).unwrap().value;
        timers.call(B::PauseTimer, &[Element::init(Value::UnsignedInteger(Some(id)))], |_| unreachable!()).unwrap();
        assert_eq!(calls(timers.advance(id, 2.0)), 0);
        assert_eq!(remaining(&mut timers), Value::Float(Some(1.0)));
        timers.call(B::ResumeTimer, &[Element::init(Value::UnsignedInteger(Some(id)))], |_| unreachable!()).unwrap();
        assert_eq!(calls(timers.advance(id, 0.25)), 0);
        assert_eq!(remaining(&mut timers), Value::Float(Some(0.75)));
        assert_eq!(calls(timers.advance(id, 1.0)), 1);
        assert_eq!(remaining(&mut timers), Value::Float(None));
    }

    #[test]
    fn invalid_timers_are_refused() {
        let mut timers = Timers::default();
        for delay in [-1.0, f64::NAN, f64::INFINITY] {
            assert!(call(&mut timers, B::After, &[float(delay), callback(1, 0)]).is_err(), "{delay}");
        }
        assert!(call(&mut timers, B::After, &[float(1.0), callback(1, 1)]).is_err());
        assert!(call(&mut timers, B::After, &[float(1.0), float(1.0)]).is_err());
        let no_easing = Element::init(Value::UnsignedInteger(Some(999)));
        assert!(call(&mut timers, B::Tween, &[reference(1), float(1.0), float(1.0), no_easing]).is_err());
        for _ in 0..MAX_TIMERS {
            call(&mut timers, B::After, &[float(1.0), callback(1, 0)]).unwrap();
        }
        assert!(call(&mut timers, B::After, &[float(1.0), callback(1, 0)]).is_err());
    }
}
