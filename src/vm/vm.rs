use std::sync::Arc;
use std::sync::atomic::AtomicU8;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use winit::event_loop::EventLoopProxy;
use crate::utils::commands::{SystemToVMCommand, VMToSystemCommand};
use crate::vm::evaluator::Evaluator;
use crate::vm::reader::BytecodeReader;

const FRAME_TIME: Duration = Duration::from_nanos(1_000_000_000 / 60);

pub fn vm_loop(receiver: Receiver<SystemToVMCommand>, sender: EventLoopProxy<VMToSystemCommand>, status: Arc<AtomicU8>) {
    // Create VM components
    let mut evaluator = Evaluator::new(sender, status);
    let mut reader = BytecodeReader::new();

    // Load main menu
    evaluator.read_next_app(&mut reader);

    loop {
        // Calculate frame duration
        let frame_start = Instant::now();

        // Handle System commands
        while let Ok(command) = receiver.try_recv() {
            match command {
                SystemToVMCommand::ForceQuitCurrentApp => evaluator.quit(),
                SystemToVMCommand::LoadNextApp => evaluator.read_next_app(&mut reader),
                SystemToVMCommand::NewInputs(inputs) => evaluator.set_inputs(inputs),
            }
        }

        // Check if system is still running
        if !evaluator.is_system_running() { break; }

        // Evaluate the node tree
        evaluator.evaluate(&reader);
        evaluator.sender().send_event(VMToSystemCommand::FrameFinished).unwrap_or(());

        // Limit VM to 60 FPS
        let elapsed = frame_start.elapsed();
        if elapsed < FRAME_TIME {
            std::thread::sleep(FRAME_TIME - elapsed);
        }
    }
}