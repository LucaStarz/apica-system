//! What is drawn: sprites, texts, shapes, particles, the camera.

use std::fs;
use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use apica_common::constants::input::keys::ApicaKey;
use apica_common::constants::input::mouse_buttons::ApicaMouseButton;
use crate::host::{DrawHost, WindowHost};
use crate::host::render::font::{VectorFont, is_vector_font_path};
use crate::host::render::particles::{DrawnParticle, ParticleSettings, Particles};
use crate::host::storage::files;
use crate::host::storage::paths::is_safe_asset_path;
use crate::host::types::{Camera, CameraSetup, Clip, NO_TINT, RenderCommand, Rgba, Shape};
use crate::host::ui::{UiDraw, UiInput, Widget, WidgetResult};
use super::HeadlessHost;

/// A screen shake: random moves of at most `intensity` logical pixels, fading out over
/// `duration` seconds.
#[derive(Debug, Clone, Copy)]
pub(super) struct Shake {
    intensity: f64,
    duration: f64,
    remaining: f64,
}

impl HeadlessHost {
    pub(super) fn stop_shake(&mut self) {
        if self.shake.take().is_some() {
            self.render_commands.push(RenderCommand::SetShake { x: 0.0, y: 0.0 });
        }
    }

    /// Tells the renderer which clip is in place.
    pub(super) fn sync_clip(&mut self) {
        self.render_commands.push(RenderCommand::SetClip(self.clips.last().copied()));
    }

    /// Moves the screen for this frame while a shake lasts.
    pub(super) fn update_shake(&mut self, delta_time: f64) {
        let Some(shake) = &mut self.shake else {
            return;
        };
        shake.remaining -= delta_time;
        if shake.remaining <= 0.0 {
            self.stop_shake();
            return;
        }
        let amplitude = shake.intensity * shake.remaining / shake.duration;
        let x = (self.rng.unit_f64() * 2.0 - 1.0) * amplitude;
        let y = (self.rng.unit_f64() * 2.0 - 1.0) * amplitude;
        self.render_commands.push(RenderCommand::SetShake { x: x as f32, y: y as f32 });
    }

    /// The commands of the frame, the effects on the whole screen at their end.
    #[cfg(feature = "gui")]
    pub fn take_render_commands(&mut self) -> Vec<RenderCommand> {
        self.finish_frame();
        for &id in &self.watched_canvases {
            self.render_commands.push(RenderCommand::ReadCanvas { id });
        }
        std::mem::take(&mut self.render_commands)
    }

    /// The widget drawn on the screen, and what the user did with it.
    pub fn run_widget(&mut self, widget: Widget) -> Result<WidgetResult, String> {
        let left = ApicaMouseButton::Left as u64;
        let left_state = self.mouse_buttons.get(&left).copied().unwrap_or_default();
        let key = |key: ApicaKey| self.input.is_key_repeated(key as u64, self.keys.get(&(key as u64)));
        let screen = self.get_renderer_size();
        let input = UiInput {
            mouse: self.mouse_position,
            press: self.input.drag_start,
            left_pressed: left_state.pressed,
            left_just_pressed: left_state.just_pressed,
            left_just_released: left_state.just_released,
            wheel: self.mouse_wheel,
            typed: self.input.typed_text.clone(),
            erase: key(ApicaKey::Backspace),
            leave: key(ApicaKey::Enter) || key(ApicaKey::Escape),
            delta_time: self.real_delta_time,
            clock: self.elapsed_time,
            screen: (f64::from(screen.0), f64::from(screen.1)),
        };
        let mut draws = Vec::new();
        let result = self.extras.ui.run(widget, &input, &mut draws)?;
        let camera = self.camera;
        if camera != Camera::IDENTITY {
            self.render_commands.push(RenderCommand::SetCamera(Camera::IDENTITY));
        }
        for draw in draws {
            match draw {
                UiDraw::Shape(shape) => self.render_commands.push(RenderCommand::DrawShape(shape)),
                UiDraw::Text { text, x, y, color } => self.render_commands.push(RenderCommand::DisplayText {
                    font: crate::host::BUILTIN_FONT_ID,
                    text,
                    x: x as f32,
                    y: y as f32,
                    size: crate::host::ui::TEXT_SIZE as f32,
                    color,
                    angle: 0.0,
                }),
                // On the screen: the camera does not move it.
                UiDraw::BeginClip([x, y, width, height]) => {
                    let clip = Clip { x, y, width, height };
                    self.clips.push(self.clips.last().map_or(clip, |outer| clip.intersect(*outer)));
                    self.sync_clip();
                }
                UiDraw::EndClip => self.end_clip(),
            }
        }
        if camera != Camera::IDENTITY {
            self.render_commands.push(RenderCommand::SetCamera(camera));
        }
        Ok(result)
    }
}

impl DrawHost for HeadlessHost {
    fn draw_sprite_2d_scaled_at(&mut self, id: u64, frame: u64, x: f64, y: f64, width: f64, height: f64) {
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame,
            x: x as f32,
            y: y as f32,
            size: Some((width as f32, height as f32)),
            angle: 0.0,
            flip_x: false,
            flip_y: false,
            tint: NO_TINT,
        });
    }

    fn draw_sprite_2d_ex_at(
        &mut self,
        id: u64,
        frame: u64,
        position: (f64, f64),
        size: (f64, f64),
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    ) {
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame,
            x: position.0 as f32,
            y: position.1 as f32,
            size: Some((size.0 as f32, size.1 as f32)),
            angle: angle as f32,
            flip_x: flip.0,
            flip_y: flip.1,
            tint,
        });
    }

    fn draw_sprite_2d_at(&mut self, id: u64, frame: u64, x: f64, y: f64) {
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame,
            x: x as f32,
            y: y as f32,
            size: None,
            angle: 0.0,
            flip_x: false,
            flip_y: false,
            tint: NO_TINT,
        });
    }

    fn draw_tilemap(
        &mut self,
        id: u64,
        tiles: Vec<i32>,
        columns: u32,
        position: (f64, f64),
        tile_size: (f64, f64),
    ) {
        self.render_commands.push(RenderCommand::DrawTilemap {
            spritesheet: id,
            tiles,
            columns,
            x: position.0 as f32,
            y: position.1 as f32,
            tile_width: tile_size.0 as f32,
            tile_height: tile_size.1 as f32,
        });
    }

    fn draw_sprite_region(&mut self, id: u64, source: [f64; 4], position: (f64, f64), size: (f64, f64)) {
        self.render_commands.push(RenderCommand::DrawSpriteRegion {
            spritesheet: id,
            source: source.map(|v| v as f32),
            x: position.0 as f32,
            y: position.1 as f32,
            size: (size.0 as f32, size.1 as f32),
        });
    }

    fn save_screenshot(&mut self, path: &str) -> Result<(), String> {
        let full_path = self.writable_app_file(path)?;
        if !full_path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png")) {
            return Err(format!("Invalid screenshot path `{path}`: expected a `.png` file"));
        }
        files::prepare_destination(&full_path, path)?;
        self.render_commands.push(RenderCommand::Screenshot { full_path });
        Ok(())
    }

    fn load_font(&mut self, path: &str) -> Result<u64, String> {
        if !is_safe_asset_path(path) {
            return Err(format!("Invalid or unsafe asset path `{path}`"));
        }
        let full_path = self.current_app_dir.join(path);
        let font = if is_vector_font_path(path) {
            let data = fs::read(&full_path).map_err(|e| format!("Failed to read font `{path}`: {e}"))?;
            Some(VectorFont::parse(data).map_err(|e| format!("Invalid font `{path}`: {e}"))?)
        } else {
            None
        };
        let id = self.alloc_id();
        self.render_commands.push(match font.clone() {
            Some(font) => RenderCommand::LoadVectorFont { id, font },
            None => RenderCommand::LoadFont { id, full_path },
        });
        self.fonts.insert(id, font);
        Ok(id)
    }

    fn get_vector_font(&self, id: u64) -> Option<&VectorFont> {
        self.fonts.get(&id)?.as_ref()
    }

    fn unload_font(&mut self, id: u64) {
        if self.fonts.remove(&id).is_none() {
            return;
        }
        self.render_commands.push(RenderCommand::UnloadFont { id });
    }

    fn display_text_at(&mut self, font: u64, text: &str, position: (f64, f64), size: f64, color: Rgba) {
        self.render_commands.push(RenderCommand::DisplayText {
            font,
            text: text.to_string(),
            x: position.0 as f32,
            y: position.1 as f32,
            size: size as f32,
            color,
            angle: 0.0,
        });
    }

    fn draw_shape(&mut self, shape: Shape) {
        self.render_commands.push(RenderCommand::DrawShape(shape));
    }

    fn emit_particles(&mut self, position: (f64, f64), settings: &ParticleSettings) {
        self.particles.emit(position, settings);
    }

    fn draw_particles(&mut self) {
        self.render_commands.extend(self.particles.drawn().map(|particle| {
            let DrawnParticle { position: (x, y), size, color, sprite, angle } = particle;
            match sprite {
                Some((spritesheet, frame)) => RenderCommand::DrawSprite2D {
                    spritesheet,
                    frame,
                    x: (x - size / 2.0) as f32,
                    y: (y - size / 2.0) as f32,
                    size: Some((size as f32, size as f32)),
                    angle: angle as f32,
                    flip_x: false,
                    flip_y: false,
                    tint: color,
                },
                None => {
                    let radius = (size / 2.0) as f32;
                    RenderCommand::DrawShape(Shape::ellipse(x as f32, y as f32, radius, radius, color))
                }
            }
        }));
    }

    fn clear_particles(&mut self) {
        self.particles.clear();
    }

    fn particle_count(&self) -> usize {
        self.particles.len()
    }

    fn set_camera(&mut self, camera: Camera) {
        self.camera = camera;
        self.render_commands.push(RenderCommand::SetCamera(camera));
    }

    fn get_camera(&self) -> Camera {
        self.camera
    }

    fn set_up_camera(&mut self, setup: CameraSetup) {
        self.camera_setup = setup;
        self.set_camera(setup.camera(self.get_renderer_size()));
    }

    fn get_camera_setup(&self) -> CameraSetup {
        self.camera_setup
    }

    fn set_blend_mode(&mut self, mode: ApicaBlendMode) {
        self.blend_mode = mode;
        self.render_commands.push(RenderCommand::SetBlendMode(mode));
    }

    fn begin_clip(&mut self, x: f64, y: f64, width: f64, height: f64) {
        // A turned rectangle is clipped by the upright one around it.
        let [x, y, width, height] = if self.camera.angle == 0.0 {
            let (left, top) = self.camera.to_screen(x, y);
            [left, top, width * self.camera.zoom, height * self.camera.zoom]
        } else {
            Camera::bounding_box([x, y, width, height], |x, y| self.camera.to_screen(x, y))
        };
        let clip = Clip { x, y, width, height };
        self.clips.push(self.clips.last().map_or(clip, |outer| clip.intersect(*outer)));
        self.sync_clip();
    }

    fn end_clip(&mut self) {
        if self.clips.pop().is_some() {
            self.sync_clip();
        }
    }

    fn shake_camera(&mut self, intensity: f64, duration: f64) {
        if intensity <= 0.0 || duration <= 0.0 {
            self.stop_shake();
            return;
        }
        self.shake = Some(Shake { intensity, duration, remaining: duration });
    }

    fn push_render_command(&mut self, command: RenderCommand) {
        self.render_commands.push(command);
    }

    fn particles_mut(&mut self) -> &mut Particles {
        &mut self.particles
    }

    fn run_widget(&mut self, widget: Widget) -> Result<WidgetResult, String> {
        HeadlessHost::run_widget(self, widget)
    }
}
