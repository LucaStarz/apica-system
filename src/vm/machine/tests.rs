use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use apica_common::bytecodes::{ApicaBytecode, EntrypointBytecode};
use apica_common::bytecodes::debug::{DebugFunction, DebugInfo, DebugLine};
use apica_common::bytecodes::format::{BYTECODE_VERSION, expand};
use crate::host::HeadlessHost;
use crate::vm::builtins::VmRights;
use crate::vm::program::reader::{VmError, VmFailure};
use super::VirtualMachine;

/// A program whose `update` runs `body`, on line 7 of `src/main.apc`.
fn failure_of(body: &[u8], with_debug_info: bool) -> VmFailure {
    let mut code = BYTECODE_VERSION.to_le_bytes().to_vec();
    code.extend_from_slice(&[ApicaBytecode::Entrypoint as u8, EntrypointBytecode::Update as u8]);
    code.extend_from_slice(&(body.len() as u32).to_le_bytes());
    let start = code.len() as u32;
    code.extend_from_slice(body);
    let end = code.len() as u32;
    code.push(ApicaBytecode::Halt as u8);
    if with_debug_info {
        DebugInfo {
            files: vec!["src/main.apc".to_string()],
            functions: vec![DebugFunction { name: "entry update".to_string(), start, end }],
            lines: vec![DebugLine { offset: 8, file: 0, line: 6 }, DebugLine { offset: start, file: 0, line: 7 }],
        }
        .append_to(&mut code);
    }
    let mut host = HeadlessHost::new();
    let mut vm = VirtualMachine::load(code, VmRights::App, &mut host, Arc::new(AtomicBool::new(false))).unwrap();
    assert_eq!(vm.code.len(), end as usize + 1, "the debug information is not code");
    vm.run_entrypoint(EntrypointBytecode::Update, &mut host).unwrap_err()
}

#[test]
fn failures_are_located() {
    let throw = [ApicaBytecode::LoadTrue as u8, ApicaBytecode::Throw as u8];
    assert_eq!(
        failure_of(&throw, true).to_string(),
        "Unhandled exception `true`: true\n    at entry update (src/main.apc:7)"
    );
    assert_eq!(failure_of(&throw, false).to_string(), "Unhandled exception `true`: true");

    let endless = failure_of(&[ApicaBytecode::LoopBack as u8, 5, 0, 0, 0], true);
    assert_eq!(endless.error, VmError::FuelExhausted);
    assert_eq!(endless.stack_trace, ["entry update (src/main.apc:7)"]);

    let invalid = failure_of(&[ApicaBytecode::Pop as u8], true);
    assert_eq!(invalid.error, VmError::StackUnderflow);
    assert_eq!(invalid.stack_trace, ["entry update (src/main.apc:7)"]);
}

/// Runs the entrypoints of `code`; what matters is that nothing panics.
fn run_whatever(code: Vec<u8>) {
    let mut host = HeadlessHost::new();
    let interrupted = Arc::new(AtomicBool::new(false));
    let Ok(mut vm) = VirtualMachine::load(code, VmRights::App, &mut host, interrupted) else {
        return;
    };
    if vm.run_entrypoint(EntrypointBytecode::Init, &mut host).is_ok() {
        let _ = vm.run_entrypoint(EntrypointBytecode::Update, &mut host);
    }
}

#[test]
fn altered_bytecode_never_panics() {
    for script in [
        "optimizations/fused.apb",
        "optimizations/loops.apb",
        "declarations/statics.apb",
        "operations/places.apb",
        "control_flow/switch_tables.apb",
    ] {
        let path = format!("{}/tests/apb/{script}", env!("CARGO_MANIFEST_DIR"));
        let code = expand(&std::fs::read(path).unwrap()).unwrap().into_owned();
        run_whatever(code.clone());
        // A sample: an altered loop can run until its fuel is exhausted.
        for index in (BYTECODE_VERSION.to_le_bytes().len()..code.len()).step_by(23) {
            let mut code = code.clone();
            code[index] = [code[index].wrapping_add(1), code[index] ^ 0x80, 0xFF][index % 3];
            run_whatever(code);
        }
    }
}
