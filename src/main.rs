use std::sync::{mpsc, Arc};
use std::sync::atomic::AtomicU8;
use std::thread;
use winit::event_loop::EventLoop;
use crate::systems::apica::ApicaSystem;
use crate::utils::commands::{SystemToVMCommand, VMToSystemCommand};
use crate::utils::status::ApicaStatus;
use crate::vm::vm::vm_loop;

pub mod vm;
pub mod utils;
pub mod systems;

fn main() {
    // System to VM channel
    let (command_system_to_vm_sender, command_system_to_vm_receiver) = mpsc::channel::<SystemToVMCommand>();

    // VM to system channel (proxy)
    let event_loop = EventLoop::<VMToSystemCommand>::with_user_event().build().unwrap();
    let proxy = event_loop.create_proxy();
    
    // Shared status
    let apica_status = Arc::new(AtomicU8::new(ApicaStatus::SYS_RUNNING.bits()));
    let apica_status_vm = Arc::clone(&apica_status);

    // Start VM thread and loop
    let vm_thread = thread::spawn(move || {
        vm_loop(command_system_to_vm_receiver, proxy, apica_status_vm);
    });

    // Start System loop
    let mut system = ApicaSystem::new(apica_status, command_system_to_vm_sender);
    event_loop.run_app(&mut system).unwrap_or(());

    // Wait for VM thread to end
    vm_thread.join().unwrap_or(());
}
