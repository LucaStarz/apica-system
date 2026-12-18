use std::sync::Arc;
use std::time::{Duration, Instant};
use apica_common::constants::enums::{ApicaCursorShape, ApicaInputDevice, ApicaScalingMode};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, KeyEvent, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, ModifiersState, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{
    CursorGrabMode, CursorIcon, CustomCursor, Fullscreen, Icon, UserAttentionType, Window, WindowId,
};
use crate::graphics::audio::AudioPlayer;
use crate::graphics::input::gamepad::GamepadInput;
use crate::graphics::input::keymap::{
    PIXELS_PER_WHEEL_LINE, logical_to_window, map_winit_keycode, map_winit_mouse_button,
    window_to_logical,
};
use crate::graphics::renderer::GpuRenderer;
use crate::host::{AppsHost, LogLevel};
use crate::host::desktop::clipboard::SystemClipboard;
use crate::host::desktop::dialogs::{KEEP_AWAKE_SECONDS, keep_screen_awake};
use crate::host::render::images::Picture;
use crate::host::window::{Monitor, WindowMode, WindowPrefs};
use crate::runtime::SystemRuntime;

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
    cursor_space: ((u32, u32), (u32, u32), ApicaScalingMode),
    last_frame_instant: Instant,
    applied_title: String,
    applied_size: (u32, u32),
    applied_fullscreen: bool,
    applied_cursor_visible: bool,
    /// What the application chose for the window, as applied.
    applied_prefs: WindowPrefs,
    /// When the screen was last kept awake, and the monitors last listed.
    last_awake: Instant,
    last_monitors: Instant,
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
            cursor_space: ((0, 0), (0, 0), ApicaScalingMode::Fit),
            last_frame_instant: Instant::now(),
            applied_title,
            applied_size,
            applied_fullscreen: false,
            applied_cursor_visible: true,
            applied_prefs: WindowPrefs::default(),
            last_awake: Instant::now(),
            last_monitors: Instant::now(),
            startup_error: None,
        }
    }

    /// Stores the cursor position in logical coordinates in the host.
    fn update_mouse_position(&mut self) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let space = ((size.width, size.height), self.runtime.host.logical_size, self.scaling_mode());
        self.runtime.host.mouse_position = window_to_logical(self.cursor_position, space.0, space.1, space.2);
        // The coordinates changed, not the mouse (`APICA::GetMouseDeltaX`).
        if space != self.cursor_space {
            self.cursor_space = space;
            self.runtime.host.reset_mouse_delta();
        }
    }

    fn scaling_mode(&self) -> ApicaScalingMode {
        self.runtime.host.extras.window.scaling_mode
    }

    fn sync_window_props(&mut self, event_loop: &ActiveEventLoop) {
        let prefs = self.runtime.host.extras.window.clone();
        if let Some(renderer) = &mut self.renderer {
            renderer.set_logical_size(self.runtime.host.logical_size);
            renderer.set_scaling_mode(prefs.scaling_mode);
            renderer.set_vsync(prefs.vsync);
        }
        self.apply_requests();
        self.apply_prefs(prefs, event_loop);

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

    /// Carries out what the application asked of the window during the frame.
    fn apply_requests(&mut self) {
        let Some(window) = &self.window else { return };
        let requests = std::mem::take(&mut self.runtime.host.window.requests);
        if let Some((x, y)) = requests.position {
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        if requests.center
            && let Some(monitor) = window.current_monitor()
        {
            let (screen, origin, size) = (monitor.size(), monitor.position(), window.outer_size());
            let x = origin.x + (screen.width as i32 - size.width as i32) / 2;
            let y = origin.y + (screen.height as i32 - size.height as i32) / 2;
            window.set_outer_position(PhysicalPosition::new(x, y));
        }
        match requests.mode {
            Some(WindowMode::Minimized) => window.set_minimized(true),
            Some(WindowMode::Maximized) => window.set_maximized(true),
            Some(WindowMode::Restored) => {
                window.set_minimized(false);
                window.set_maximized(false);
            }
            None => {}
        }
        if requests.attention {
            window.request_user_attention(Some(UserAttentionType::Informational));
        }
        if let Some(position) = requests.mouse_position {
            let size = window.inner_size();
            let host = &self.runtime.host;
            let (x, y) = logical_to_window(position, (size.width, size.height), host.logical_size, host.extras.window.scaling_mode);
            if window.set_cursor_position(PhysicalPosition::new(x, y)).is_ok() {
                self.cursor_position = (x, y);
                self.update_mouse_position();
                self.runtime.host.reset_mouse_delta();
            }
        }
    }

    /// Applies what the application chose for the window, when it changed.
    fn apply_prefs(&mut self, prefs: WindowPrefs, event_loop: &ActiveEventLoop) {
        let Some(window) = &self.window else { return };
        let applied = &self.applied_prefs;
        if prefs.mouse_locked != applied.mouse_locked {
            let grab = if prefs.mouse_locked {
                // Wayland locks, X11 confines.
                window.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
            } else {
                window.set_cursor_grab(CursorGrabMode::None)
            };
            if let Err(err) = grab {
                self.runtime.host.log(LogLevel::Warning, &format!("The cursor cannot be locked: {err}"), true);
            }
        }
        let cursor_changed = prefs.cursor != applied.cursor || !same_picture(&prefs.cursor_image, &applied.cursor_image);
        if cursor_changed {
            let custom = prefs.cursor_image.as_deref().and_then(|picture| {
                let source = CustomCursor::from_rgba(picture.pixels.clone(), picture.width as u16, picture.height as u16, 0, 0).ok()?;
                Some(event_loop.create_custom_cursor(source))
            });
            match custom {
                Some(cursor) => window.set_cursor(cursor),
                None => window.set_cursor(cursor_icon(prefs.cursor)),
            }
        }
        if !same_picture(&prefs.icon, &applied.icon) {
            let icon = prefs.icon.as_deref().and_then(|picture| Icon::from_rgba(picture.pixels.clone(), picture.width, picture.height).ok());
            window.set_window_icon(icon);
        }
        self.applied_prefs = prefs;
    }

    /// Gives the host what the user changed in the window: leaving the full screen, moving
    /// it, minimizing it.
    fn sync_from_window(&mut self) {
        let Some(window) = &self.window else { return };
        let fullscreen = window.fullscreen().is_some();
        if fullscreen != self.applied_fullscreen {
            self.runtime.host.fullscreen = fullscreen;
            self.applied_fullscreen = fullscreen;
        }
        let state = &mut self.runtime.host.window;
        if let Ok(position) = window.outer_position() {
            state.position = (position.x, position.y);
        }
        state.minimized = window.is_minimized().unwrap_or(false);
        state.maximized = window.is_maximized();
        state.dpi_scale = window.scale_factor();
        state.mouse_inside = self.cursor_inside;
        // The screens change rarely: listed again each second.
        if state.monitors.is_empty() || self.last_monitors.elapsed() >= Duration::from_secs(1) {
            self.last_monitors = Instant::now();
            state.monitors = window
                .available_monitors()
                .map(|monitor| {
                    let PhysicalSize { width, height } = monitor.size();
                    let refresh_rate = monitor.refresh_rate_millihertz().map_or(0, |rate| (rate + 500) / 1000);
                    Monitor { width, height, refresh_rate }
                })
                .collect();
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
                self.runtime.host.input.last_device = ApicaInputDevice::Mouse;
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
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (f64::from(x), f64::from(y)),
                    MouseScrollDelta::PixelDelta(p) => (p.x / PIXELS_PER_WHEEL_LINE, p.y / PIXELS_PER_WHEEL_LINE),
                };
                self.runtime.host.mouse_wheel += y;
                self.runtime.host.input.mouse_wheel_x += x;
                self.runtime.host.input.last_device = ApicaInputDevice::Mouse;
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
                        self.sync_window_props(event_loop);
                        let commands = self.runtime.host.take_render_commands();
                        let mut errors = Vec::new();
                        if let Some(renderer) = &mut self.renderer {
                            errors.extend(renderer.render(&commands));
                            for (id, picture) in renderer.take_canvas_reads() {
                                self.runtime.host.canvas_pixels.insert(id, Arc::new(picture));
                            }
                        }
                        if self.runtime.host.extras.window.keep_screen_on
                            && self.last_awake.elapsed().as_secs_f64() >= KEEP_AWAKE_SECONDS
                        {
                            self.last_awake = Instant::now();
                            keep_screen_awake();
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
                        // At most the frames per second the application asked for.
                        let target_fps = self.runtime.host.extras.window.target_fps;
                        if target_fps > 0 {
                            let frame = Duration::from_secs_f64(1.0 / f64::from(target_fps));
                            if let Some(rest) = frame.checked_sub(self.last_frame_instant.elapsed()) {
                                std::thread::sleep(rest);
                            }
                        }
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

/// Whether two images of the window are the same one.
fn same_picture(a: &Option<Arc<Picture>>, b: &Option<Arc<Picture>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

fn cursor_icon(shape: ApicaCursorShape) -> CursorIcon {
    match shape {
        ApicaCursorShape::Default => CursorIcon::Default,
        ApicaCursorShape::Pointer => CursorIcon::Pointer,
        ApicaCursorShape::Text => CursorIcon::Text,
        ApicaCursorShape::Crosshair => CursorIcon::Crosshair,
        ApicaCursorShape::Move => CursorIcon::Move,
        ApicaCursorShape::ResizeHorizontal => CursorIcon::EwResize,
        ApicaCursorShape::ResizeVertical => CursorIcon::NsResize,
        ApicaCursorShape::NotAllowed => CursorIcon::NotAllowed,
        ApicaCursorShape::Wait => CursorIcon::Wait,
    }
}
