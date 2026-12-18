//! The spritesheets, the images, the canvases and the shaders.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use crate::host::ImageHost;
use crate::host::render::images::Picture;
use crate::host::storage::files;
use crate::host::storage::paths::is_safe_asset_path;
use crate::host::types::{BUILTIN_SHADER_ID, RenderCommand, Rgba, SpritesheetMeta};
use super::{HeadlessHost, MAX_CANVASES, MAX_CANVAS_SIZE};

fn unknown_canvas(id: u64) -> String {
    format!("Unknown canvas `{id}`: create it with `APICA::CreateCanvas`")
}

impl HeadlessHost {
    /// Registers a spritesheet of the current application loaded from `full_path`.
    pub(super) fn register_spritesheet(&mut self, full_path: PathBuf, columns: u64, rows: u64) -> u64 {
        let id = self.alloc_id();
        self.spritesheets.insert(
            id,
            SpritesheetMeta {
                columns,
                rows,
                frames: columns.saturating_mul(rows),
                path: Some(full_path.clone()),
            },
        );
        self.render_commands.push(RenderCommand::LoadSpritesheet2D {
            id,
            full_path,
            columns,
            rows,
        });
        id
    }

    pub(super) fn select_shader(&mut self, id: u64) {
        self.active_shader = id;
        self.render_commands
            .push(RenderCommand::UseShader { shader: id });
    }

    /// Source of one shader stage, read from the application directory.
    fn read_shader_source(&self, path: &str) -> Result<String, String> {
        if !is_safe_asset_path(path) {
            return Err(format!("Invalid or unsafe shader path `{path}`"));
        }
        fs::read_to_string(self.current_app_dir.join(path))
            .map_err(|e| format!("Failed to read shader `{path}`: {e}"))
    }

    /// The image of the spritesheet `id`: one the application made, or its file read on first
    /// use. `None` for an unknown spritesheet or an image that cannot be read.
    pub fn picture(&mut self, id: u64) -> Option<Arc<Picture>> {
        if let Some(image) = self.extras.images.get(&id) {
            return Some(Arc::new(image.clone()));
        }
        if let Some(picture) = self.pictures.get(&id) {
            return Some(picture.clone());
        }
        let path = self.spritesheets.get(&id)?.path.clone()?;
        let picture = Arc::new(Picture::open(&path).ok()?);
        self.pictures.insert(id, picture.clone());
        Some(picture)
    }
}

impl ImageHost for HeadlessHost {
    fn load_spritesheet_2d(&mut self, path: &str, columns: u64, rows: u64) -> Option<u64> {
        if !is_safe_asset_path(path) || columns == 0 || rows == 0 {
            return None;
        }
        let full_path = self.current_app_dir.join(path);
        Some(self.register_spritesheet(full_path, columns, rows))
    }

    fn unload_spritesheet_2d(&mut self, id: u64) {
        // Only the owner of a spritesheet may unload it.
        if self.spritesheets.remove(&id).is_none() {
            return;
        }
        self.pictures.remove(&id);
        self.extras.images.remove(&id);
        self.render_commands
            .push(RenderCommand::UnloadSpritesheet2D { id });
    }

    fn get_spritesheet_2d_columns(&self, id: u64) -> u64 {
        self.spritesheets.get(&id).map_or(0, |s| s.columns)
    }

    fn get_spritesheet_2d_rows(&self, id: u64) -> u64 {
        self.spritesheets.get(&id).map_or(0, |s| s.rows)
    }

    fn get_spritesheet_2d_frames(&self, id: u64) -> u64 {
        self.spritesheets.get(&id).map_or(0, |s| s.frames)
    }

    fn load_shader(
        &mut self,
        vertex_path: Option<&str>,
        fragment_path: Option<&str>,
    ) -> Result<u64, String> {
        if vertex_path.is_none() && fragment_path.is_none() {
            return Err(String::from("At least one shader path is required"));
        }
        let vertex_source = vertex_path.map(|p| self.read_shader_source(p)).transpose()?;
        let fragment_source = fragment_path.map(|p| self.read_shader_source(p)).transpose()?;

        let id = self.alloc_id();
        self.shaders.insert(id);
        self.render_commands.push(RenderCommand::LoadShader {
            id,
            vertex_source,
            fragment_source,
        });
        Ok(id)
    }

    fn unload_shader(&mut self, id: u64) {
        // Only the owner of a shader may unload it.
        if !self.shaders.remove(&id) {
            return;
        }
        self.render_commands.push(RenderCommand::UnloadShader { id });
        if self.active_shader == id {
            self.select_shader(BUILTIN_SHADER_ID);
        }
    }

    fn use_shader(&mut self, id: u64) -> bool {
        if id != BUILTIN_SHADER_ID && !self.shaders.contains(&id) {
            return false;
        }
        self.select_shader(id);
        true
    }

    fn set_shader_float(&mut self, id: u64, index: usize, value: f64) -> bool {
        if !self.shaders.contains(&id) {
            return false;
        }
        self.render_commands.push(RenderCommand::SetShaderFloat { shader: id, index, value: value as f32 });
        true
    }

    fn set_shader_color(&mut self, id: u64, index: usize, color: Rgba) -> bool {
        if !self.shaders.contains(&id) {
            return false;
        }
        self.render_commands.push(RenderCommand::SetShaderColor { shader: id, index, color });
        true
    }

    fn create_canvas(&mut self, width: u32, height: u32) -> Result<u64, String> {
        if width == 0 || height == 0 || width > MAX_CANVAS_SIZE || height > MAX_CANVAS_SIZE {
            return Err(format!(
                "Invalid canvas size {width}x{height}: expected 1 to {MAX_CANVAS_SIZE} pixels on each side"
            ));
        }
        if self.canvases.len() >= MAX_CANVASES {
            return Err(format!(
                "Too many canvases (at most {MAX_CANVASES}): unload some with `APICA::UnloadCanvas`"
            ));
        }
        let id = self.alloc_id();
        self.canvases.insert(id, (width, height));
        self.render_commands.push(RenderCommand::CreateCanvas { id, width, height });
        Ok(id)
    }

    fn unload_canvas(&mut self, id: u64) {
        // Only the owner of a canvas may unload it.
        if self.canvases.remove(&id).is_none() {
            return;
        }
        self.watched_canvases.remove(&id);
        self.canvas_pixels.remove(&id);
        if self.canvas_target == Some(id) {
            self.end_canvas();
        }
        self.render_commands.push(RenderCommand::UnloadCanvas { id });
    }

    fn begin_canvas(&mut self, id: u64) -> Result<(), String> {
        if !self.canvases.contains_key(&id) {
            return Err(unknown_canvas(id));
        }
        // The clips of the screen wait for its return; a canvas starts without one.
        if self.canvas_target.replace(id).is_none() {
            self.screen_clips = std::mem::take(&mut self.clips);
        }
        self.clips.clear();
        self.render_commands.push(RenderCommand::SetTarget(Some(id)));
        Ok(())
    }

    fn end_canvas(&mut self) {
        if self.canvas_target.take().is_some() {
            self.clips = std::mem::take(&mut self.screen_clips);
            self.render_commands.push(RenderCommand::SetTarget(None));
            if !self.clips.is_empty() {
                self.sync_clip();
            }
        }
    }

    fn clear_canvas(&mut self, id: u64, color: Rgba) -> Result<(), String> {
        if !self.canvases.contains_key(&id) {
            return Err(unknown_canvas(id));
        }
        self.render_commands.push(RenderCommand::ClearCanvas { id, color });
        Ok(())
    }

    fn draw_canvas(
        &mut self,
        id: u64,
        position: (f64, f64),
        size: Option<(f64, f64)>,
        angle: f64,
        flip: (bool, bool),
        tint: Rgba,
    ) -> Result<(), String> {
        let Some(&(width, height)) = self.canvases.get(&id) else {
            return Err(unknown_canvas(id));
        };
        if self.canvas_target == Some(id) {
            return Err(format!("Canvas `{id}` cannot be drawn on itself: call `APICA::EndCanvas` first"));
        }
        let size = size.unwrap_or((f64::from(width), f64::from(height)));
        self.render_commands.push(RenderCommand::DrawSprite2D {
            spritesheet: id,
            frame: 0,
            x: position.0 as f32,
            y: position.1 as f32,
            size: Some((size.0 as f32, size.1 as f32)),
            angle: angle as f32,
            flip_x: flip.0,
            flip_y: flip.1,
            tint,
        });
        Ok(())
    }

    fn picture(&mut self, id: u64) -> Option<Arc<Picture>> {
        HeadlessHost::picture(self, id)
    }

    fn read_picture(&self, path: &str) -> Result<Picture, String> {
        let full = self.app_file(path, false)?;
        Picture::open(&full).map_err(|e| format!("Failed to read the image `{path}`: {e}"))
    }

    fn create_image(&mut self, width: u32, height: u32) -> Result<u64, String> {
        use crate::host::render::images::{MAX_IMAGE_SIZE, MAX_IMAGES};
        if width == 0 || height == 0 || width > MAX_IMAGE_SIZE || height > MAX_IMAGE_SIZE {
            return Err(format!(
                "Invalid image size {width}x{height}: expected 1 to {MAX_IMAGE_SIZE} pixels on each side"
            ));
        }
        if self.extras.images.len() >= MAX_IMAGES {
            return Err(format!("Too many images (at most {MAX_IMAGES}): unload some with `APICA::UnloadSpritesheet2D`"));
        }
        let id = self.alloc_id();
        let picture = Picture::transparent(width, height);
        self.spritesheets.insert(id, SpritesheetMeta { columns: 1, rows: 1, frames: 1, path: None });
        self.render_commands.push(RenderCommand::LoadImage { id, width, height, pixels: picture.pixels.clone().into() });
        self.extras.images.insert(id, picture);
        Ok(id)
    }

    fn update_image(&mut self, id: u64) -> Result<(), String> {
        let picture = self
            .extras
            .images
            .get(&id)
            .ok_or_else(|| format!("Unknown image `{id}`: create it with `APICA::CreateImage`"))?;
        let (width, height, pixels) = (picture.width, picture.height, picture.pixels.clone().into());
        self.render_commands.push(RenderCommand::LoadImage { id, width, height, pixels });
        Ok(())
    }

    fn canvas_pixel(&mut self, id: u64, x: u64, y: u64) -> Result<Option<Rgba>, String> {
        if !self.canvases.contains_key(&id) {
            return Err(unknown_canvas(id));
        }
        // Read from now on, after each frame.
        self.watched_canvases.insert(id);
        Ok(self.canvas_pixels.get(&id).and_then(|picture| picture.pixel(x, y)))
    }

    fn save_canvas(&mut self, id: u64, path: &str) -> Result<(), String> {
        if !self.canvases.contains_key(&id) {
            return Err(unknown_canvas(id));
        }
        let full_path = self.writable_app_file(path)?;
        if !full_path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("png")) {
            return Err(format!("Invalid canvas path `{path}`: expected a `.png` file"));
        }
        files::prepare_destination(&full_path, path)?;
        self.render_commands.push(RenderCommand::SaveCanvas { id, full_path });
        Ok(())
    }
}
