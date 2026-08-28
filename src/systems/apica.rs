use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, ModifiersState};
use winit::window::{Window, WindowId};
use crate::systems::inputs::InputsSystem;
use crate::systems::logger::LoggerSystem;
use crate::utils::commands::{SystemToVMCommand, VMToSystemCommand};
use crate::utils::status::ApicaStatus;

pub struct ApicaSystem {
    apica_status: Arc<AtomicU8>,
    sender: Sender<SystemToVMCommand>,

    logger: LoggerSystem,
    window: Option<Window>,
    inputs: InputsSystem,
}

impl ApicaSystem {
    pub fn new(apica_status: Arc<AtomicU8>, sender: Sender<SystemToVMCommand>) -> ApicaSystem {
        ApicaSystem {
            apica_status, sender,
            
            logger: LoggerSystem::new(), window: None, inputs: InputsSystem::new(),
        }
    }
    
    pub fn clear_all(&mut self) {
        self.logger.close_log_file();
        self.sender.send(SystemToVMCommand::LoadNextApp).unwrap_or(());
    }

    fn is_system_running(&self) -> bool {
        let current_status = ApicaStatus::from_bits_truncate(self.apica_status.load(Ordering::Relaxed));
        current_status.contains(ApicaStatus::SYS_RUNNING)
    }
}

impl ApplicationHandler<VMToSystemCommand> for ApicaSystem {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
        let window = match event_loop.create_window(Window::default_attributes()) {
            Ok(window) => window,
            Err(_) => return,
        };

        self.window = Some(window);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: VMToSystemCommand) {
        match event {
            VMToSystemCommand::SetTitle(title) => if let Some(window) = &self.window {
                window.set_title(&title);
            },
            
            VMToSystemCommand::EnableResizable(enabled) => if let Some(window) = &self.window {
                window.set_resizable(enabled);
            },

            VMToSystemCommand::Log(info, coloration) => self.logger.log(info, coloration),
            VMToSystemCommand::ClearAll => self.clear_all(),

            VMToSystemCommand::EnableLoggerFor(app_name, enabled) => if enabled {
                self.logger.create_log_for(&app_name);
            } else {
                self.logger.close_log_file()
            },

            VMToSystemCommand::FrameFinished => {
                self.inputs.send_data(&self.sender);
            },
        }

        // Check if System is still running
        if !self.is_system_running() {
            event_loop.exit();
            return;
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.sender.send(SystemToVMCommand::LoadNextApp).unwrap_or(()),
            WindowEvent::ModifiersChanged(modifiers) => self.inputs.handle_modifiers(modifiers),

            WindowEvent::KeyboardInput { device_id: _, event, is_synthetic: _ } => {
                if event.physical_key == KeyCode::Escape && !event.repeat && self.inputs.modifiers().contains(ModifiersState::CONTROL) {
                    self.logger.system_logn_error("Application was forced to quit".into());
                    self.logger.close_log_file();
                    self.sender.send(SystemToVMCommand::ForceQuitCurrentApp).unwrap_or(());
                }

                self.inputs.handle_keyboard_input(event);
            },

            WindowEvent::CursorMoved { device_id: _, position } => self.inputs.handle_mouse_position(position.x, position.y),

            _ => {}
        }

        // Check if System is still running
        if !self.is_system_running() {
            event_loop.exit();
            return;
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Check if System is still running
        if !self.is_system_running() {
            event_loop.exit();
            return;
        }
    }
}