//! The spritesheets, the images, the canvases and the shaders.

use crate::host::types::Rgba;

/// The spritesheets, the images, the canvases and the shaders.
pub trait ImageHost {
    fn load_spritesheet_2d(&mut self, path: &str, columns: u64, rows: u64) -> Option<u64>;
    fn unload_spritesheet_2d(&mut self, id: u64);
    fn get_spritesheet_2d_columns(&self, id: u64) -> u64;
    fn get_spritesheet_2d_rows(&self, id: u64) -> u64;
    fn get_spritesheet_2d_frames(&self, id: u64) -> u64;

    // Canvases: images the application draws on, then draws. `Err` holds the reason
    // of a failure.

    fn create_canvas(&mut self, width: u32, height: u32) -> Result<u64, String>;
    fn unload_canvas(&mut self, id: u64);
    /// Sends the next draws to the canvas `id`, until `end_canvas` or the next frame.
    fn begin_canvas(&mut self, id: u64) -> Result<(), String>;
    fn end_canvas(&mut self);
    fn clear_canvas(&mut self, id: u64, color: Rgba) -> Result<(), String>;
    /// Draws the canvas `id` at `position`, stretched to `size` (its own size when
    /// `None`), turned by `angle` radians, mirrored, its colour multiplied by `tint`.
    fn draw_canvas(
        &mut self,
        id: u64,
        position: (f64, f64),
        size: Option<(f64, f64)>,
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    ) -> Result<(), String>;

    /// Reads the given WGSL stages from the application directory; `Err` holds the
    /// reason the shader cannot be loaded.
    fn load_shader(
        &mut self,
        vertex_path: Option<&str>,
        fragment_path: Option<&str>,
    ) -> Result<u64, String>;
    fn unload_shader(&mut self, id: u64);
    /// Selects the shader used by the next draws (`0` = built-in); `false` if the
    /// current application does not own `id`.
    fn use_shader(&mut self, id: u64) -> bool;
    /// Gives a shader its number `index`; `false` if the current application does not
    /// own `id`.
    fn set_shader_float(&mut self, id: u64, index: usize, value: f64) -> bool;
    /// Like `set_shader_float`, for a colour.
    fn set_shader_color(&mut self, id: u64, index: usize, color: Rgba) -> bool;
    /// The image of the spritesheet `id`, `None` when it is unknown or cannot be read.
    fn picture(&mut self, id: u64) -> Option<std::sync::Arc<crate::host::render::images::Picture>>;
    /// Reads an image file of the application.
    fn read_picture(&self, path: &str) -> Result<crate::host::render::images::Picture, String>;
    /// A transparent image the application changes pixel by pixel, drawn like a spritesheet
    /// of one frame.
    fn create_image(&mut self, width: u32, height: u32) -> Result<u64, String>;
    /// Draws the image `id` with the pixels it has now; `Err` for an unknown image.
    fn update_image(&mut self, id: u64) -> Result<(), String>;
    /// The pixel `(x, y)` of the canvas as the last frame left it: `Ok(None)` until it has been
    /// read once, or outside the canvas.
    fn canvas_pixel(&mut self, id: u64, x: u64, y: u64) -> Result<Option<Rgba>, String>;
    /// Saves the canvas as the PNG file `path` of the application once the frame is drawn.
    fn save_canvas(&mut self, id: u64, path: &str) -> Result<(), String>;
}
