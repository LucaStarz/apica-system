//! Errors: `try`, `throw`, and the calls being run.

use apica_common::operations as ops;
use apica_common::bytecodes::ApicaBytecode;
use apica_common::results::{Element, Signal};
use apica_common::values::{ErrorValue, Value};
use crate::vm::program::reader::{BytecodeReader, HIDDEN_CALLS_MARK, VmError};
use super::VirtualMachine;

/// Calls shown at each end of a stack trace; those in between are only counted.
const TRACE_INNER_CALLS: usize = 16;
const TRACE_OUTER_CALLS: usize = 4;

#[derive(Debug, Clone, Copy)]
pub(super) struct TryFrame {
    /// First instruction of the protected body: the handler only covers
    /// `start_pc..catch_pc`, at depth `call_depth`.
    pub(super) start_pc: usize,
    catch_pc: usize,
    stack_depth: usize,
    pub(super) call_depth: usize,
}

impl VirtualMachine {
    /// The calls being run when the instruction containing `at` fails, the innermost
    /// first: `Enemy.hit (src/enemy.apc:42)`. Empty without debug information.
    pub(super) fn stack_trace(&self, at: usize) -> Vec<String> {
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

    pub(super) fn dispatch_signal(&mut self, signal: Signal, pc: &mut usize) -> Result<(), VmError> {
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

    /// `try`, `throw` and the errors.
    pub(super) fn run_error(&mut self, op: ApicaBytecode, pc: &mut usize) -> Result<(), VmError> {
        match op {

            ApicaBytecode::TryBegin => {
                let mut r = BytecodeReader::new(&self.code, *pc);
                let dist = r.read_u32()? as usize;
                let catch_pc = r.pc + dist;
                *pc = r.pc;
                self.prune_inactive_handlers(*pc);
                self.try_frames.push(TryFrame {
                    start_pc: *pc,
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
                        top.call_depth == depth && (top.start_pc..top.catch_pc).contains(&*pc);
                    self.try_frames.pop();
                    if closes_current {
                        break;
                    }
                }
            }
            ApicaBytecode::Throw => {
                let thrown = self.pop()?;
                self.unwind_exception(thrown, pc)?;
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
            _ => unreachable!("routed by the caller"),
        }
        Ok(())
    }
}
