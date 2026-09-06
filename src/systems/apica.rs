use std::sync::Arc;
use std::sync::mpsc::Sender;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::{KeyCode, ModifiersState};
use winit::window::{Window, WindowId};
use crate::systems::fonts::FontsSystem;
use crate::systems::inputs::InputsSystem;
use crate::systems::logger::LoggerSystem;
use crate::systems::renderer::draw_info::DrawInfo;
use crate::systems::renderer::renderer::RendererSystem;
use crate::systems::spritesheets::SpritesheetsSystem;
use crate::utils::commands::{SystemToVMCommand, VMToSystemCommand};
use crate::utils::status::SystemApicaStatus;

pub struct ApicaSystem {
    apica_status: SystemApicaStatus,
    sender: Sender<SystemToVMCommand>,

    logger: LoggerSystem,
    window: Option<Arc<Window>>,
    inputs: InputsSystem,

    renderer: Option<RendererSystem>,
    spritesheets: SpritesheetsSystem,
    fonts: Option<FontsSystem>,
}

impl ApicaSystem {
    pub fn new(apica_status: SystemApicaStatus, sender: Sender<SystemToVMCommand>) -> ApicaSystem {
        ApicaSystem {
            apica_status,
            sender,
            
            logger: LoggerSystem::new(),
            window: None,
            inputs: InputsSystem::new(),

            renderer: None,
            spritesheets: SpritesheetsSystem::new(),
            fonts: None,
        }
    }
    
    pub fn clear_all(&mut self) {
        self.logger.close_log_file();
        self.spritesheets.clear();
        if let Some(fonts) = &mut self.fonts {
            fonts.clear();
        }

        self.sender.send(SystemToVMCommand::LoadNextApp).unwrap_or(());
    }

    pub fn handle_frame_finished(&mut self) {
        self.inputs.send_data(&self.sender);
        if let Some(renderer) = self.renderer.as_mut() {
            let mut draw_info = match DrawInfo::new(renderer) {
                Ok(draw_info) => draw_info,
                Err(_) => return,
            };
            
            let sprites = self.spritesheets.sprites();
            renderer.draw_sprites(&mut draw_info, self.spritesheets.spritesheets(), sprites);
            if let Some(fonts) = &mut self.fonts {
                renderer.draw_texts(&mut draw_info, fonts);
            }
            
            renderer.submit(draw_info);
        }
    }
}

impl ApplicationHandler<VMToSystemCommand> for ApicaSystem {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
        let window = Arc::new(match event_loop.create_window(Window::default_attributes()) {
            Ok(window) => window,
            Err(_) => return,
        });

        let renderer = match pollster::block_on(RendererSystem::new(window.clone())) {
            Some(renderer) => {
                self.fonts = Some(FontsSystem::new(&renderer));
                renderer
            },
            None => {
                self.logger.system_logn_error(String::from("Failed to create a renderer"));
                self.apica_status.set_finished();
                return;
            },
        };

        self.window = Some(window);
        self.renderer = Some(renderer);
        self.apica_status.set_vm_running();
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: VMToSystemCommand) {
        match event {
            VMToSystemCommand::MainMenuLoadingFailed => self.apica_status.set_finished(),
            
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

            VMToSystemCommand::FrameFinished => self.handle_frame_finished(),

            VMToSystemCommand::LoadSpritesheet(name, image, sprite_width, sprite_height, is_linear) => if let Some(renderer) = &self.renderer {
                self.spritesheets.load_spritesheet(renderer, name, image, sprite_width, sprite_height, is_linear);
            },

            VMToSystemCommand::UnloadSpritesheet(name) => self.spritesheets.unload_spritesheet(name),
            VMToSystemCommand::DrawSpriteAt(spritesheet, frame, x, y) => self.spritesheets.draw_sprite_at(spritesheet, frame, x, y),

            VMToSystemCommand::SetClearColor(color) => if let Some(renderer) = self.renderer.as_mut() {
                renderer.set_clear_color(color);
            },

            VMToSystemCommand::SetWindowSize(width, height) => {
                if let Some(window) = &self.window {
                    let width = if width > 0 { width } else { window.inner_size().width };
                    let height = if height > 0 { height } else { window.inner_size().height };
                    let _ = window.request_inner_size(winit::dpi::LogicalSize::new(width, height));
                }
            },
            
            VMToSystemCommand::LoadFont(name, path) => if let Some(fonts) = &mut self.fonts {
                fonts.load_font(&mut self.logger, name, path);  
            },
            
            VMToSystemCommand::UnloadFont(name) => if let Some(fonts) = &mut self.fonts {
                fonts.unload_font(name);
            },
            
            VMToSystemCommand::DisplayTextAt(font, text, size, x, y) => if let Some(fonts) = &mut self.fonts {
                fonts.display_text_at(font, text, size, x, y);
            },
        }

        // Check if System is still running
        if !self.apica_status.is_system_running() {
            event_loop.exit();
            return;
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _window_id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.sender.send(SystemToVMCommand::QuitCurrentApp).unwrap_or(()),
            WindowEvent::ModifiersChanged(modifiers) => self.inputs.handle_modifiers(modifiers),

            WindowEvent::Resized(size) => if let Some(renderer) = &mut self.renderer {
                renderer.resize(size.width, size.height);
                if let Some(fonts) = &mut self.fonts {
                    fonts.resize(renderer, size.width, size.height);
                }
            },

            WindowEvent::KeyboardInput { device_id: _, event, is_synthetic: _ } => {
                if event.physical_key == KeyCode::Escape && !event.repeat && self.inputs.modifiers().contains(ModifiersState::CONTROL) {
                    self.logger.system_logn_error("Application was forced to quit".into());
                    self.logger.close_log_file();
                    self.sender.send(SystemToVMCommand::QuitCurrentApp).unwrap_or(());
                }

                self.inputs.handle_keyboard_input(event);
            },

            WindowEvent::CursorMoved { device_id: _, position } => self.inputs.handle_mouse_position(position.x, position.y),

            _ => {}
        }

        // Check if System is still running
        if !self.apica_status.is_system_running() {
            event_loop.exit();
            return;
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Check if System is still running
        if !self.apica_status.is_system_running() {
            event_loop.exit();
            return;
        }
    }
}