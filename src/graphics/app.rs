use crate::graphics::keymap::map_winit_keycode;
use crate::graphics::renderer::GpuRenderer;
use crate::host::{Host, LogLevel};
use crate::runtime::SystemRuntime;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};

pub struct ApicaWindowApp {
    runtime: SystemRuntime,
    window: Option<Arc<Window>>,
    renderer: Option<GpuRenderer>,
    modifiers: ModifiersState,
    last_frame_instant: Instant,
    applied_title: String,
    applied_size: (u32, u32),
    /// Set when the window or the GPU renderer could not be created.
    startup_error: Option<String>,
}

impl ApicaWindowApp {
    pub fn new(runtime: SystemRuntime) -> Self {
        let applied_title = runtime.host.window_title.clone();
        let applied_size = runtime.host.window_size;
        Self {
            runtime,
            window: None,
            renderer: None,
            modifiers: ModifiersState::empty(),
            last_frame_instant: Instant::now(),
            applied_title,
            applied_size,
            startup_error: None,
        }
    }

    fn sync_window_props(&mut self) {
        if let Some(renderer) = &mut self.renderer {
            renderer.set_logical_size(self.runtime.host.logical_size);
        }

        let Some(window) = &self.window else { return };
        if self.runtime.host.window_title != self.applied_title {
            window.set_title(&self.runtime.host.window_title);
            self.applied_title = self.runtime.host.window_title.clone();
        }
        if self.runtime.host.window_size != self.applied_size {
            let (w, h) = self.runtime.host.window_size;
            // When the new size is applied immediately, no `Resized` event may follow.
            if let Some(physical) = window.request_inner_size(LogicalSize::new(w, h)) {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(physical.width, physical.height);
                }
            }
            self.applied_size = (w, h);
        }
        window.set_resizable(self.runtime.host.resizable);
    }
}

impl ApplicationHandler for ApicaWindowApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (w, h) = self.runtime.host.window_size;
        let attrs = Window::default_attributes()
            .with_title(self.runtime.host.window_title.clone())
            .with_inner_size(LogicalSize::new(w, h))
            .with_resizable(self.runtime.host.resizable);

        let win = match event_loop.create_window(attrs) {
            Ok(win) => Arc::new(win),
            Err(e) => {
                self.startup_error = Some(format!("Failed to create window: {e}"));
                event_loop.exit();
                return;
            }
        };
        match GpuRenderer::new(win.clone(), self.runtime.host.logical_size) {
            Ok(renderer) => self.renderer = Some(renderer),
            Err(e) => {
                self.startup_error = Some(e);
                event_loop.exit();
                return;
            }
        }
        self.last_frame_instant = Instant::now();
        win.request_redraw();
        self.window = Some(win);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
            }
            WindowEvent::Resized(new_size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(new_size.width, new_size.height);
                }
            }
            WindowEvent::ModifiersChanged(new_mods) => {
                self.modifiers = new_mods.state();
            }
            WindowEvent::KeyboardInput {
                event:
                KeyEvent {
                    physical_key: PhysicalKey::Code(code),
                    state,
                    ..
                },
                ..
            } => {
                let is_pressed = state == ElementState::Pressed;

                if is_pressed && code == KeyCode::Escape && self.modifiers.control_key() {
                    self.runtime.host.quit_requested = true;
                    return;
                }

                if let Some(apica_key) = map_winit_keycode(code) {
                    self.runtime.host.push_key_event(apica_key, is_pressed);
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                self.runtime.host.delta_time =
                    now.duration_since(self.last_frame_instant).as_secs_f64();
                self.last_frame_instant = now;

                match self.runtime.step_frame() {
                    Ok(true) => {
                        self.sync_window_props();
                        let commands = self.runtime.host.take_render_commands();
                        if let Some(renderer) = &mut self.renderer {
                            for err in renderer.render(&commands) {
                                // Without a log file, the error would be lost.
                                if !self.runtime.host.has_log_writer() {
                                    eprintln!("\x1b[31m{err}\x1b[0m");
                                }
                                self.runtime.host.log(LogLevel::Error, &err, true);
                            }
                        }
                        self.runtime.host.end_frame_inputs();
                        if let Some(win) = &self.window {
                            win.request_redraw();
                        }
                    }
                    Ok(false) => {
                        event_loop.exit();
                    }
                    Err(err) => {
                        eprintln!("\x1b[31mruntime error: {err:?}\x1b[0m");
                        event_loop.exit();
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn run_windowed(runtime: SystemRuntime) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("Failed to create EventLoop: {e}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = ApicaWindowApp::new(runtime);
    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("EventLoop error: {e}"))?;
    app.startup_error.map_or(Ok(()), Err)
}