//! What a reference designates.

use apica_common::constants::errors;
use apica_common::results::{Element, Signal};
use apica_common::values::{ReferenceStep, ReferenceValue, Value};
use super::VirtualMachine;
use super::data::step_mut;

/// Tag bit of a reference to a global slot. References are stored as `u32`.
pub(crate) const GLOBAL_REF_TAG: u32 = 1 << 31;

impl VirtualMachine {
    /// Resolves a reference index. `None` when it designates a local slot that no
    /// longer exists (reference to a variable of a function that returned).
    pub(super) fn resolve_ref_mut(&mut self, abs_index: u32) -> Option<&mut Element> {
        if (abs_index & GLOBAL_REF_TAG) != 0 {
            let slot = (abs_index & !GLOBAL_REF_TAG) as u16;
            self.get_global_mut(slot).ok()
        } else {
            self.locals.get_mut(abs_index as usize)
        }
    }

    /// Value a reference designates: its slot, then each step of its path.
    pub(super) fn resolve_ref_target(&mut self, reference: &ReferenceValue) -> Result<&mut Value, Signal> {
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
    pub(super) fn resolve_mutable_target(&mut self, reference: &ReferenceValue) -> Result<&mut Value, Signal> {
        let is_element = reference.path.iter().any(|step| !matches!(step, ReferenceStep::Field(_)));
        if is_element
            && let Some(index) = reference.index
            && self.resolve_ref_mut(index).is_some_and(|el| el.modifier.constant)
        {
            return Err(Signal::constant_operation_error("="));
        }
        self.resolve_ref_target(reference)
    }
}

pub(crate) fn dangling_reference_error() -> Signal {
    Signal::error(
        errors::DEREFERENCE_ERROR,
        "Dangling reference: the referenced variable no longer exists",
    )
}
