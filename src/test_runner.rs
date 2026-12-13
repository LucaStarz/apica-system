//! `Apica --test <file.apb>`: runs a single bytecode file headlessly
//! (`init`, then `update` until `QuitApp()`, then `quit`) with `Menu` rights.
//!
//! The run fails (exit code 1) on any unhandled exception, on any logged
//! error (scripts report failed assertions through `APICA::LognError`), or
//! if `update` never requests to quit.

use crate::host::HeadlessHost;
use crate::host::types::LogLevel;
use crate::vm::machine::VirtualMachine;
use crate::vm::rights::VmRights;
use apica_common::bytecodes::EntrypointBytecode;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const MAX_UPDATE_TICKS: usize = 10_000;

pub fn run_test_file(path: &Path) -> ExitCode {
    match run(path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("\x1b[31m{msg}\x1b[0m");
            ExitCode::from(1)
        }
    }
}

/// Seconds between two `update` calls of a test run (60 frames per second).
const TEST_DELTA_TIME: f64 = 1.0 / 60.0;

fn run(path: &Path) -> Result<(), String> {
    let bytecode =
        std::fs::read(path).map_err(|e| format!("Failed to read `{}`: {e}", path.display()))?;

    let mut host = HeadlessHost::new();
    let abort_flag = Arc::new(AtomicBool::new(false));

    // Like an installed application, the script works in the directory of its `.apb`.
    host.current_app_dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };

    host.app_name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    host.app_version = crate::runtime::version_of(&bytecode);

    let mut vm = VirtualMachine::load(bytecode, VmRights::Menu, &mut host, abort_flag)
        .map_err(|e| format!("Failed to load VM:\n{e:?}"))?;
    host.app_icon = vm.specs.icon.clone();

    vm.run_entrypoint(EntrypointBytecode::Init, &mut host)
        .map_err(|e| format!("Unhandled exception in `init`:\n{e:?}"))?;

    let mut ticks = 0usize;
    while !host.quit_requested {
        ticks += 1;
        if ticks > MAX_UPDATE_TICKS {
            return Err(format!(
                "`update` did not call `QuitApp()` within {MAX_UPDATE_TICKS} ticks"
            ));
        }
        host.begin_frame(TEST_DELTA_TIME);
        vm.run_entrypoint(EntrypointBytecode::Update, &mut host)
            .map_err(|e| format!("Unhandled exception in `update`:\n{e:?}"))?;
        host.end_frame_inputs();
    }

    vm.run_entrypoint(EntrypointBytecode::Quit, &mut host)
        .map_err(|e| format!("Unhandled exception in `quit`:\n{e:?}"))?;

    let errors: Vec<&str> = host
        .logs
        .iter()
        .filter(|(level, _)| matches!(level, LogLevel::Error))
        .map(|(_, msg)| msg.as_str())
        .collect();

    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("Errors logged during execution:\n{}", errors.join("")))
    }
}
