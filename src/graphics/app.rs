use crate::graphics::keymap::{
    PIXELS_PER_WHEEL_LINE, map_winit_keycode, map_winit_mouse_button, window_to_logical,
};
use crate::graphics::audio::AudioPlayer;
use crate::graphics::gamepad::GamepadInput;
use crate::host::clipboard::SystemClipboard;
use crate::graphics::renderer::GpuRenderer;
use crate::host::{Host, LogLevel};
use crate::runtime::SystemRuntime;
use std::sync::Arc;
use std::time::Instant;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, ModifiersState, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{Fullscreen, Window, WindowId};

pub struct ApicaWindowApp {
    runtime: SystemRuntime,
    window: Option<Arc<Window>>,
    renderer: Option<GpuRenderer>,
    /// Created with the window.
    audio: Option<AudioPlayer>,
    /// Created with the window; `None` when gamepads cannot be read.
    gamepads: Option<GamepadInput>,
    modifiers: ModifiersState,
    /// Last cursor position in physical window pixels, converted again when the
    /// window or the logical size changes.
    cursor_position: (f64, f64),
    /// Whether the last cursor event was inside the window.
    cursor_inside: bool,
    /// Window and logical sizes `mouse_position` was last computed with.
    cursor_space: ((u32, u32), (u32, u32)),
    last_frame_instant: Instant,
    applied_title: String,
    applied_size: (u32, u32),
    applied_fullscreen: bool,
    applied_cursor_visible: bool,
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
            audio: None,
            gamepads: None,
            modifiers: ModifiersState::empty(),
            cursor_position: (0.0, 0.0),
            cursor_inside: false,
            cursor_space: ((0, 0), (0, 0)),
            last_frame_instant: Instant::now(),
            applied_title,
            applied_size,
            applied_fullscreen: false,
            applied_cursor_visible: true,
            startup_error: None,
        }
    }

    /// Stores the cursor position in logical coordinates in the host.
    fn update_mouse_position(&mut self) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let space = ((size.width, size.height), self.runtime.host.logical_size);
        self.runtime.host.mouse_position = window_to_logical(self.cursor_position, space.0, space.1);
        // The coordinates changed, not the mouse (`APICA::GetMouseDeltaX`).
        if space != self.cursor_space {
            self.cursor_space = space;
            self.runtime.host.reset_mouse_delta();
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
            if let Some(physical) = window.request_inner_size(LogicalSize::new(w, h))
                && let Some(renderer) = &mut self.renderer {
                    renderer.resize(physical.width, physical.height);
                }
            self.applied_size = (w, h);
        }
        window.set_resizable(self.runtime.host.resizable);
        let host = &self.runtime.host;
        if host.fullscreen != self.applied_fullscreen {
            window.set_fullscreen(host.fullscreen.then_some(Fullscreen::Borderless(None)));
            self.applied_fullscreen = host.fullscreen;
        }
        if host.cursor_visible != self.applied_cursor_visible {
            window.set_cursor_visible(host.cursor_visible);
            self.applied_cursor_visible = host.cursor_visible;
        }
    }

    /// Gives the host what the user changed in the window: leaving the full screen.
    fn sync_from_window(&mut self) {
        let Some(window) = &self.window else { return };
        let fullscreen = window.fullscreen().is_some();
        if fullscreen != self.applied_fullscreen {
            self.runtime.host.fullscreen = fullscreen;
            self.applied_fullscreen = fullscreen;
        }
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
        let (audio, status) = AudioPlayer::new();
        if let Err(err) = status {
            // The applications run without sound.
            eprintln!("\x1b[33m{err}\x1b[0m");
        }
        self.audio = Some(audio);
        match GamepadInput::new(&mut self.runtime.host) {
            Ok(gamepads) => self.gamepads = Some(gamepads),
            // The applications run without gamepads.
            Err(err) => eprintln!("\x1b[33m{err}\x1b[0m"),
        }
        if let Some(clipboard) = SystemClipboard::open() {
            self.runtime.host.clipboard = Box::new(clipboard);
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
                // The user resized the window: `GetWindowWidth` follows, and the size
                // is not requested again.
                if let Some(window) = &self.window {
                    let logical = new_size.to_logical::<u32>(window.scale_factor());
                    let size = (logical.width.max(1), logical.height.max(1));
                    self.runtime.host.window_size = size;
                    self.applied_size = size;
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor_position = (position.x, position.y);
                self.update_mouse_position();
                if !self.cursor_inside {
                    self.cursor_inside = true;
                    self.runtime.host.reset_mouse_delta();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_inside = false;
            }
            WindowEvent::Focused(focused) => {
                self.runtime.host.focused = focused;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(apica_button) = map_winit_mouse_button(button) {
                    self.runtime
                        .host
                        .push_mouse_button_event(apica_button, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.runtime.host.mouse_wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(p) => p.y / PIXELS_PER_WHEEL_LINE,
                };
            }
            WindowEvent::ModifiersChanged(new_mods) => {
                self.modifiers = new_mods.state();
            }
            WindowEvent::KeyboardInput {
                event,
                ..
            } => {
                let label = event.key_without_modifiers();
                let KeyEvent { physical_key, state, text, .. } = event;
                let is_pressed = state == ElementState::Pressed;
                if let PhysicalKey::Code(code) = physical_key {
                    if is_pressed && code == KeyCode::Escape && self.modifiers.control_key() {
                        self.runtime.host.quit_requested = true;
                        return;
                    }
                    if let Some(apica_key) = map_winit_keycode(code) {
                        if let Key::Character(label) = label {
                            self.runtime.host.learn_key_label(apica_key, &label);
                        }
                        self.runtime.host.push_key_event(apica_key, is_pressed);
                    }
                }
                // What the key types, after the layout and dead keys (`APICA::GetCharPressed`).
                if is_pressed && let Some(text) = text {
                    for c in text.chars() {
                        self.runtime.host.push_typed_char(c);
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                self.runtime
                    .host
                    .begin_frame(now.duration_since(self.last_frame_instant).as_secs_f64());
                self.last_frame_instant = now;

                self.update_mouse_position();
                self.sync_from_window();
                if let Some(gamepads) = &mut self.gamepads {
                    gamepads.poll(&mut self.runtime.host);
                }
                match self.runtime.step_frame() {
                    Ok(true) => {
                        self.sync_window_props();
                        let commands = self.runtime.host.take_render_commands();
                        let mut errors = Vec::new();
                        if let Some(renderer) = &mut self.renderer {
                            errors.extend(renderer.render(&commands));
                        }
                        let vibrations = self.runtime.host.take_vibrations();
                        if let Some(gamepads) = &mut self.gamepads {
                            gamepads.vibrate(vibrations);
                        }
                        let audio_commands = self.runtime.host.take_audio_commands();
                        if let Some(audio) = &mut self.audio {
                            errors.extend(audio.apply(audio_commands));
                            // Without output, the status follows the commands.
                            if audio.has_output() {
                                self.runtime.host.audio_status = audio.status();
                            }
                        }
                        for err in errors {
                            // Without a log file, the error would be lost.
                            if !self.runtime.host.has_log_writer() {
                                eprintln!("\x1b[31m{err}\x1b[0m");
                            }
                            self.runtime.host.log(LogLevel::Error, &err, true);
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