use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use winit::event_loop::EventLoopProxy;
use crate::utils::commands::{SystemToVMCommand, VMToSystemCommand};
use crate::utils::status::VMApicaStatus;
use crate::vm::evaluator::evaluator::Evaluator;
use crate::vm::reader::BytecodeReader;

const FRAME_TIME: Duration = Duration::from_nanos(1_000_000_000 / 60);
const MAX_DELTA_TIME: f64 = 0.1;

pub fn vm_loop(receiver: Receiver<SystemToVMCommand>, sender: EventLoopProxy<VMToSystemCommand>, status: VMApicaStatus) {
    // Create VM components
    let mut evaluator = Evaluator::new(sender, status);
    let mut reader = BytecodeReader::new();

    // Wait until VM is started
    while !evaluator.is_vm_running() {}

    // Load main menu
    evaluator.read_next_app(&mut reader);

    let mut last_frame = Instant::now();
    let mut next_frame = last_frame + FRAME_TIME;

    loop {
        // Handle System commands
        while let Ok(command) = receiver.try_recv() {
            match command {
                SystemToVMCommand::QuitCurrentApp => evaluator.quit(),
                SystemToVMCommand::LoadNextApp => evaluator.read_next_app(&mut reader),
                SystemToVMCommand::NewInputs(inputs) => evaluator.mut_snapshots().mut_inputs().set_data(inputs),
            }
        }

        // Check if system is still running
        if !evaluator.is_system_running() { break; }

        // Calculate delta-time and elapsed time
        let frame_start = Instant::now();
        let delta_time = frame_start.duration_since(last_frame).as_secs_f64().min(MAX_DELTA_TIME);
        last_frame = frame_start;

        // Evaluate the node tree
        evaluator.set_delta_time(delta_time);
        evaluator.evaluate(&reader);
        evaluator.sender().send_event(VMToSystemCommand::FrameFinished).unwrap_or(());

        // Limit VM to 60 FPS
        let now = Instant::now();
        if now < next_frame {
            std::thread::sleep(next_frame - now);
        }

        next_frame += FRAME_TIME;
        if next_frame <= Instant::now() {
            next_frame = Instant::now() + FRAME_TIME;
        }
    }
}