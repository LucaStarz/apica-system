mod calls;
mod data;
mod errors;
mod execution;
mod iterations;
pub mod numbers;
mod operators;
pub mod places;
mod references;
pub mod switch_table;
pub mod timers;

pub use crate::vm::program::specs::AppSpecs;
use crate::host::Host;
use crate::vm::builtins::VmRights;
use crate::vm::machine::switch_table::SwitchTable;
use crate::vm::machine::timers::{Due, Timers};
use crate::vm::program::discovery::discover_functions;
use crate::vm::program::reader::{BytecodeReader, VmError, VmFailure};
use apica_common::bytecodes::debug::DebugInfo;
use apica_common::bytecodes::EntrypointBytecode;
use apica_common::results::Element;
use apica_common::values::{Text, Value};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use apica_common::bytecodes::format::{BYTECODE_VERSION, expand};
use calls::CallFrame;
use errors::TryFrame;
use iterations::Iteration;

pub(crate) use data::{field_error, field_mut, missing_step_error, step_mut};
pub(crate) use references::{GLOBAL_REF_TAG, dangling_reference_error};

pub const DEFAULT_FRAME_FUEL: u64 = 5_000_000;
const MAX_STACK_SIZE: usize = 16_384;
/// Minimum number of local slots reserved for each call frame. A frame that uses more
/// slots grows, and its callees get their frame after its last used slot.
const LOCAL_SLOTS_PER_FRAME: usize = 256;
/// Maximum number of nested calls, so that runaway recursion fails cleanly instead of
/// exhausting the host memory.
const MAX_CALL_DEPTH: usize = 8_192;

/// An operand of a fused instruction: a variable, read where it is, or a value.
enum Operand {
    Local(usize),
    Global(usize),
    Value(Element),
}

pub(crate) const UNKNOWN_OPERATOR: VmError = VmError::CorruptedBytecode("Unknown operator in a fused instruction");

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
    pub(crate) texts: Vec<Text>,
    timers: Timers,
    /// The `SwitchTable`s, by number, decoded when they first run.
    switch_tables: Vec<Option<SwitchTable>>,
    /// List methods waiting for the function they called, the innermost last.
    iterations: Vec<Iteration>,

    pub fuel_budget: u64,
    pub abort_flag: Arc<AtomicBool>,
}

impl VirtualMachine {
    pub fn load(
        file: Vec<u8>,
        rights: VmRights,
        host: &mut dyn Host,
        abort_flag: Arc<AtomicBool>,
    ) -> Result<Self, VmFailure> {
        let mut bytecode = expand(&file).ok_or(VmError::DamagedFile)?.into_owned();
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
            switch_tables: Vec::new(),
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
    pub(crate) fn locals_base(&self) -> usize {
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
}

#[cfg(test)]
mod tests;
