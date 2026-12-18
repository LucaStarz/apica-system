//! What is drawn: sprites, texts, shapes, particles, the camera.

use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use crate::host::render::particles::ParticleSettings;
use crate::host::types::{Camera, CameraSetup, RenderCommand, Rgba, Shape};

/// What is drawn: sprites, texts, shapes, particles, the camera.
pub trait DrawHost {
    fn draw_sprite_2d_at(&mut self, id: u64, frame: u64, x: f64, y: f64);
    /// Draws the frame stretched to `width` x `height` logical pixels.
    fn draw_sprite_2d_scaled_at(&mut self, id: u64, frame: u64, x: f64, y: f64, width: f64, height: f64);
    /// Draws the frame stretched to `width` x `height`, turned by `angle` radians
    /// around its centre, mirrored, its colour multiplied by `tint`.
    #[allow(clippy::too_many_arguments)]
    fn draw_sprite_2d_ex_at(
        &mut self,
        id: u64,
        frame: u64,
        position: (f64, f64),
        size: (f64, f64),
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    );
    /// Draws `tiles` (a frame for each cell, row by row, an unknown one leaving the cell
    /// empty) in rows of `columns` cells from `position`.
    fn draw_tilemap(
        &mut self,
        id: u64,
        tiles: Vec<i32>,
        columns: u32,
        position: (f64, f64),
        tile_size: (f64, f64),
    );
    /// Draws the part `source` (x, y, width and height in pixels) of the image at
    /// `position`, stretched to `size`.
    fn draw_sprite_region(&mut self, id: u64, source: [f64; 4], position: (f64, f64), size: (f64, f64));
    /// Saves the screen at the end of the frame as the PNG file `path` of the
    /// application; `Err` holds the reason the path is refused.
    fn save_screenshot(&mut self, path: &str) -> Result<(), String>;

    /// Loads a TrueType or OpenType file, or an image of glyphs; `Err` holds the reason it
    /// cannot be loaded.
    fn load_font(&mut self, path: &str) -> Result<u64, String>;
    /// The font `id` if it has glyphs of their own widths, `None` for the others.
    fn get_vector_font(&self, id: u64) -> Option<&crate::host::render::font::VectorFont>;
    fn unload_font(&mut self, id: u64);
    /// Draws `text` at `position`, the colour of its glyphs multiplied by `color`.
    fn display_text_at(&mut self, font: u64, text: &str, position: (f64, f64), size: f64, color: Rgba);
    fn draw_shape(&mut self, shape: Shape);
    /// Makes particles appear at `position`; they then move on their own.
    fn emit_particles(&mut self, position: (f64, f64), settings: &ParticleSettings);
    fn draw_particles(&mut self);
    fn clear_particles(&mut self);
    fn particle_count(&self) -> usize;
    /// Camera of the following draws (`Camera::IDENTITY` to draw on the screen).
    fn set_camera(&mut self, camera: Camera);
    fn get_camera(&self) -> Camera;
    /// Computes the camera again from what the application asks of it.
    fn set_up_camera(&mut self, setup: CameraSetup);
    fn get_camera_setup(&self) -> CameraSetup;
    /// How the following draws mix with what is below them.
    fn set_blend_mode(&mut self, mode: ApicaBlendMode);
    /// Keeps the following draws inside the rectangle (and the one of the clip already
    /// in place), until `end_clip` or the end of the canvas or frame.
    fn begin_clip(&mut self, x: f64, y: f64, width: f64, height: f64);
    /// Goes back to the clip in place before the last `begin_clip`.
    fn end_clip(&mut self);
    /// Shakes the screen by up to `intensity` logical pixels, fading out over
    /// `duration` seconds; a zero intensity or duration stops the shake.
    fn shake_camera(&mut self, intensity: f64, duration: f64);
    /// Adds a command to the frame.
    fn push_render_command(&mut self, command: RenderCommand);
    fn particles_mut(&mut self) -> &mut crate::host::render::particles::Particles;
    /// The widget, drawn on the screen, and what the user did with it.
    fn run_widget(&mut self, widget: crate::host::ui::Widget) -> Result<crate::host::ui::WidgetResult, String>;
}
