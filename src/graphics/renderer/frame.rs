//! Drawing a frame.

use std::path::PathBuf;
use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use crate::graphics::fonts::font_atlas::{FONT_ATLAS_COLS, FONT_ATLAS_ROWS};
use crate::host::Camera;
use crate::host::render::effects::multiply;
use crate::host::types::{Clip, RenderCommand};
use crate::host::window::logical_viewport;
use super::GpuRenderer;
use super::colors::{linear_color, rgb_to_color, rgba_to_color};
use super::instances::{
    Batch, Content, DrawState, Pass, SEAM, ShapeInstance, SpriteInstance, TargetSpace, cut_region,
    push_shape, push_sprite, shape_instance, tint_fade, tinted_shape, triangle_box, turned_around,
    visible_cells,
};
use super::shaders::{ScreenUniform, prelude_line_count};
use super::textures::{FONT_SHEET_FLAG, GLYPH_PAGE_FLAG, GpuFont, ScreenCopy};

/// What a frame holds so far: the passes to draw and the images to read back.
#[derive(Default)]
struct Scene<'c> {
    pub(super) instances: Vec<SpriteInstance>,
    shapes: Vec<ShapeInstance>,
    /// The draws of the current pass; earlier passes are in `passes`.
    pub(super) batches: Vec<Batch>,
    passes: Vec<Pass>,
    /// Every frame starts on the screen.
    pub(super) target: Option<u64>,
    pub(super) clear: Option<wgpu::Color>,
    pub(super) clip: Option<Clip>,
    srgb: bool,
    errors: Vec<String>,
    screenshots: Vec<&'c PathBuf>,
    saved_canvases: Vec<(u64, &'c PathBuf)>,
    read_canvases: Vec<u64>,
}

impl GpuRenderer {
    /// The camera of the draws on `target`: the screen shakes, a canvas does not.
    pub(super) fn view_for(&self, target: Option<u64>) -> Camera {
        if target.is_some() { self.camera } else { self.view() }
    }

    /// The camera with the shake of the screen.
    pub(super) fn view(&self) -> Camera {
        self.camera.shifted(self.shake)
    }

    /// Applies `commands` and draws the frame. Returns the errors to report to the
    /// current application (shaders that failed to compile, screenshots not saved).
    pub fn render(&mut self, commands: &[RenderCommand]) -> Vec<String> {
        let mut scene = Scene { srgb: self.format.is_srgb(), ..Scene::default() };
        self.params.begin_frame();
        for page in self.glyphs.begin_frame() {
            self.glyph_pages.remove(&page);
            self.spritesheets.remove(&(GLYPH_PAGE_FLAG | page));
        }

        for command in commands {
            self.record(command, &mut scene);
        }
        let batches = std::mem::take(&mut scene.batches);
        scene.passes.push(Pass { target: scene.target, clear: scene.clear, batches });

        self.instance_buffer.upload(&self.device, &self.queue, &scene.instances);
        self.shape_buffer.upload(&self.device, &self.queue, &scene.shapes);
        self.param_buffer.upload(&self.device, &self.queue, &self.params.used);
        self.present(scene)
    }

    /// Carries a command out, or adds what it draws to the scene.
    fn record<'c>(&mut self, command: &'c RenderCommand, scene: &mut Scene<'c>) {
        match command {
            &RenderCommand::ClearColor { r, g, b } => {
                self.clear_color = rgb_to_color((r, g, b), scene.srgb);
            }
            RenderCommand::LoadSpritesheet2D {
                id,
                full_path,
                columns,
                rows,
            } => {
                self.upload_spritesheet(*id, full_path, *columns, *rows);
            }
            RenderCommand::UnloadSpritesheet2D { id } => {
                self.spritesheets.remove(id);
            }
            RenderCommand::LoadFont { id, full_path } => {
                let custom_sheet_id = FONT_SHEET_FLAG | *id;
                if self.upload_spritesheet(
                    custom_sheet_id,
                    full_path,
                    FONT_ATLAS_COLS,
                    FONT_ATLAS_ROWS,
                ) {
                    self.fonts.insert(*id, GpuFont::Grid(custom_sheet_id));
                }
            }
            RenderCommand::LoadVectorFont { id, font } => {
                self.fonts.insert(*id, GpuFont::Vector(font.clone()));
            }
            RenderCommand::UnloadFont { id } => {
                match self.fonts.remove(id) {
                    Some(GpuFont::Grid(sheet_id)) => {
                        self.spritesheets.remove(&sheet_id);
                    }
                    Some(GpuFont::Vector(_)) => self.glyphs.forget_font(*id),
                    None => {}
                }
            }
            RenderCommand::LoadShader {
                id,
                vertex_source,
                fragment_source,
            } => {
                if let Err(err) =
                    self.load_shader(*id, vertex_source.as_deref(), fragment_source.as_deref())
                {
                    scene.errors.push(format!(
                        "Failed to compile shader `{id}` (line numbers count the {} lines \
                         of the shader prelude): {err}",
                        prelude_line_count()
                    ));
                }
            }
            RenderCommand::UnloadShader { id } => {
                self.shader_pipelines.remove(id);
                self.params.forget(*id);
            }
            &RenderCommand::SetShaderFloat { shader, index, value } => {
                if let Some(float) = self.params.change(shader).floats.get_mut(index) {
                    *float = value;
                }
            }
            &RenderCommand::SetShaderColor { shader, index, color } => {
                if let Some(slot) = self.params.change(shader).colors.get_mut(index) {
                    *slot = linear_color(color);
                }
            }
            &RenderCommand::UseShader { shader } => {
                self.active_shader = shader;
            }
            &RenderCommand::SetCamera(camera) => {
                self.camera = camera;
            }
            &RenderCommand::SetBlendMode(mode) => {
                self.blend_mode = mode;
            }
            &RenderCommand::SetClip(next) => {
                // A clip of the screen shakes with what it holds.
                let (dx, dy) = if scene.target.is_some() { (0.0, 0.0) } else { self.shake };
                scene.clip = next.map(|c| Clip { x: c.x + dx, y: c.y + dy, ..c });
            }
            &RenderCommand::SetShake { x, y } => {
                self.shake = (f64::from(x), f64::from(y));
            }
            &RenderCommand::CreateCanvas { id, width, height } => {
                self.create_canvas(id, width, height);
            }
            RenderCommand::UnloadCanvas { id } => {
                self.canvases.remove(id);
                self.spritesheets.remove(id);
            }
            &RenderCommand::SetTarget(next) => {
                if next != scene.target {
                    scene.passes.push(Pass { target: scene.target, clear: scene.clear.take(), batches: std::mem::take(&mut scene.batches) });
                    scene.target = next;
                }
                // The host gives the clip of the screen again after a canvas.
                scene.clip = None;
            }
            &RenderCommand::ClearCanvas { id, color } => {
                // What was drawn before is drawn first, then the canvas is cleared.
                scene.passes.push(Pass { target: scene.target, clear: scene.clear.take(), batches: std::mem::take(&mut scene.batches) });
                if scene.target == Some(id) {
                    scene.clear = Some(rgba_to_color(color, scene.srgb));
                } else {
                    scene.passes.push(Pass { target: Some(id), clear: Some(rgba_to_color(color, scene.srgb)), batches: Vec::new() });
                }
            }
            RenderCommand::Screenshot { full_path } => scene.screenshots.push(full_path),
            &RenderCommand::SetGlobalTint(tint) => {
                self.global_tint = tint;
            }
            RenderCommand::LoadImage { id, width, height, pixels } => {
                // New pixels of the image drawn on: what was drawn before goes first.
                scene.passes.push(Pass { target: scene.target, clear: scene.clear.take(), batches: std::mem::take(&mut scene.batches) });
                self.upload_rgba_sheet(*id, pixels, *width, *height, 1, 1);
            }
            &RenderCommand::SetTextureFilter { id, smooth } => {
                if let Some(sheet) = self.spritesheets.get(&id) {
                    let sampler = if smooth { &self.glyph_sampler } else { &self.sampler };
                    let bind_group = self.texture_bind_group(&sheet.view, sampler);
                    if let Some(sheet) = self.spritesheets.get_mut(&id) {
                        sheet.bind_group = bind_group;
                        sheet.smooth = smooth;
                    }
                }
            }
            RenderCommand::DrawSprite2D { .. } | RenderCommand::DrawTilemap { .. }
            | RenderCommand::DrawSpriteRegion { .. } | RenderCommand::DisplayText { .. }
            | RenderCommand::DrawShape(_) | RenderCommand::DrawTexturedTriangles { .. } => self.record_draw(command, scene),
            RenderCommand::SaveCanvas { id, full_path } => scene.saved_canvases.push((*id, full_path)),
            &RenderCommand::ReadCanvas { id } => scene.read_canvases.push(id),
        }
    }

    /// Adds a drawing to the frame.
    fn record_draw<'c>(&mut self, command: &'c RenderCommand, scene: &mut Scene<'c>) {
        match command {
            &RenderCommand::DrawSprite2D {
                spritesheet,
                frame,
                x,
                y,
                size,
                angle,
                flip_x,
                flip_y,
                tint,
            } => {
                // A canvas is not drawn on itself.
                if scene.target == Some(spritesheet) {
                    return;
                }
                let Some(sheet) = self.spritesheets.get(&spritesheet) else {
                    return;
                };
                if frame >= sheet.columns.saturating_mul(sheet.rows) {
                    return;
                }
                let col = (frame % sheet.columns) as f32;
                let row = (frame / sheet.columns) as f32;
                let uv_w = 1.0 / (sheet.columns as f32);
                let uv_h = 1.0 / (sheet.rows as f32);

                let (width, height) = size.unwrap_or((sheet.frame_width, sheet.frame_height));
                let view = self.view_for(scene.target);
                // A mirrored frame is read from its other side.
                let (u, uv_w) = if flip_x { (col * uv_w + uv_w, -uv_w) } else { (col * uv_w, uv_w) };
                let (v, uv_h) = if flip_y { (row * uv_h + uv_h, -uv_h) } else { (row * uv_h, uv_h) };

                let idx = scene.instances.len() as u32;
                scene.instances.push(SpriteInstance {
                    pos_size: view.box_to_screen([x, y, width, height].map(f64::from)),
                    uv_rect: [u, v, uv_w, uv_h],
                    params: [angle - view.angle as f32, 0.0, 0.0, 0.0],
                    fade: tint_fade(multiply(tint, self.global_tint)),
                    triangle_ab: [0; 4],
                    triangle_c: [0; 4],
                });

                let state = DrawState { blend: self.blend_mode, clip: scene.clip };
                let shader = (self.active_shader, self.params.index_for(self.active_shader));
                push_sprite(&mut scene.batches, state, shader, spritesheet, idx);
            }
            RenderCommand::DrawTilemap { spritesheet, tiles, columns, x, y, tile_width, tile_height } => {
                if scene.target == Some(*spritesheet) {
                    return;
                }
                let Some(sheet) = self.spritesheets.get(spritesheet) else {
                    return;
                };
                let view = self.view_for(scene.target);
                let (mut visible_x, mut visible_y) = self.visible_area(scene.target);
                // Where the cells are laid out: on the screen, or in the world when
                // the camera is turned, each cell being turned after that.
                let is_turned = view.angle != 0.0;
                let ((left, top), scale) = if is_turned {
                    let area = [visible_x.0, visible_y.0, visible_x.1 - visible_x.0, visible_y.1 - visible_y.0];
                    let [area_x, area_y, width, height] = Camera::bounding_box(area, |x, y| view.to_world(x, y));
                    (visible_x, visible_y) = ((area_x, area_x + width), (area_y, area_y + height));
                    ((f64::from(*x), f64::from(*y)), 1.0)
                } else {
                    (view.to_screen(f64::from(*x), f64::from(*y)), view.zoom)
                };
                let tile_w = f64::from(*tile_width) * scale;
                let tile_h = f64::from(*tile_height) * scale;
                let rows = (tiles.len() / (*columns).max(1) as usize) as u32;
                let (uv_w, uv_h) = (1.0 / sheet.columns as f32, 1.0 / sheet.rows as f32);
                let frames = sheet.columns.saturating_mul(sheet.rows);
                let fade = tint_fade(self.global_tint);
                let state = DrawState { blend: self.blend_mode, clip: scene.clip };
                let shader = (self.active_shader, self.params.index_for(self.active_shader));
                for row in visible_cells(top, tile_h, rows, visible_y) {
                    for column in visible_cells(left, tile_w, *columns, visible_x) {
                        let tile = tiles[row as usize * *columns as usize + column as usize];
                        let Ok(frame) = u64::try_from(tile) else {
                            continue;
                        };
                        if frame >= frames {
                            continue;
                        }
                        // Both edges of a cell are computed like those of its
                        // neighbours, so that no gap shows between them.
                        let edge = |origin: f64, size: f64, i: u32| (origin + size * f64::from(i)) as f32;
                        let (x0, x1) = (edge(left, tile_w, column), edge(left, tile_w, column + 1));
                        let (y0, y1) = (edge(top, tile_h, row), edge(top, tile_h, row + 1));
                        let u = (frame % sheet.columns) as f32 * uv_w;
                        let v = (frame / sheet.columns) as f32 * uv_h;
                        let idx = scene.instances.len() as u32;
                        let mut drawn = [x0, y0, x1 - x0, y1 - y0];
                        if is_turned {
                            let [x, y, w, h] = view.box_to_screen(drawn.map(f64::from));
                            // Slightly larger: turned edges do not meet exactly.
                            drawn = [x - SEAM / 2.0, y - SEAM / 2.0, w + SEAM, h + SEAM];
                        }
                        scene.instances.push(SpriteInstance { fade, ..SpriteInstance::turned(drawn, [u, v, uv_w, uv_h], -view.angle) });
                        push_sprite(&mut scene.batches, state, shader, *spritesheet, idx);
                    }
                }
            }
            &RenderCommand::DrawSpriteRegion { spritesheet, source, x, y, size } => {
                if scene.target == Some(spritesheet) {
                    return;
                }
                let Some(sheet) = self.spritesheets.get(&spritesheet) else {
                    return;
                };
                let image = (sheet.frame_width * sheet.columns as f32, sheet.frame_height * sheet.rows as f32);
                let Some((uv_rect, [x, y, width, height])) = cut_region(source, [x, y, size.0, size.1], image)
                else {
                    return;
                };
                let view = self.view_for(scene.target);
                let idx = scene.instances.len() as u32;
                let drawn = view.box_to_screen([x, y, width, height].map(f64::from));
                let fade = tint_fade(self.global_tint);
                scene.instances.push(SpriteInstance { fade, ..SpriteInstance::turned(drawn, uv_rect, -view.angle) });
                let state = DrawState { blend: self.blend_mode, clip: scene.clip };
                let shader = (self.active_shader, self.params.index_for(self.active_shader));
                push_sprite(&mut scene.batches, state, shader, spritesheet, idx);
            }
            RenderCommand::DisplayText {
                font,
                text,
                x,
                y,
                size,
                color,
                angle,
            } => {
                let fade = tint_fade(multiply(*color, self.global_tint));
                let state = DrawState { blend: self.blend_mode, clip: scene.clip };
                let shader = (self.active_shader, self.params.index_for(self.active_shader));
                let position = (f64::from(*x), f64::from(*y));
                let origin = self.view_for(scene.target).to_screen(position.0, position.1);
                for (sheet, sprite) in self.text_sprites(scene.target, *font, text, position, f64::from(*size)) {
                    let idx = scene.instances.len() as u32;
                    let sprite = if *angle == 0.0 { sprite } else { turned_around(sprite, origin, *angle) };
                    scene.instances.push(SpriteInstance { fade, ..sprite });
                    push_sprite(&mut scene.batches, state, shader, sheet, idx);
                }
            }
            RenderCommand::DrawShape(shape) => {
                let shape = tinted_shape(*shape, self.global_tint);
                if let Some(instance) = shape_instance(&shape.through(&self.view_for(scene.target)), scene.srgb) {
                    let idx = scene.shapes.len() as u32;
                    scene.shapes.push(instance);
                    push_shape(&mut scene.batches, DrawState { blend: self.blend_mode, clip: scene.clip }, idx);
                }
            }
            RenderCommand::DrawTexturedTriangles { spritesheet, frame, triangles, bounds, tint } => {
                if scene.target == Some(*spritesheet) {
                    return;
                }
                let Some(sheet) = self.spritesheets.get(spritesheet) else {
                    return;
                };
                if *frame >= sheet.columns.saturating_mul(sheet.rows) || bounds[2] <= 0.0 || bounds[3] <= 0.0 {
                    return;
                }
                let (uv_w, uv_h) = (1.0 / sheet.columns as f32, 1.0 / sheet.rows as f32);
                let (u, v) = ((frame % sheet.columns) as f32 * uv_w, (frame / sheet.columns) as f32 * uv_h);
                let view = self.view_for(scene.target);
                let fade = tint_fade(multiply(*tint, self.global_tint));
                let state = DrawState { blend: self.blend_mode, clip: scene.clip };
                let shader = (self.active_shader, self.params.index_for(self.active_shader));
                for corners in triangles {
                    let Some((box_, fractions)) = triangle_box(corners) else {
                        continue;
                    };
                    // The part of the frame under the box of the triangle.
                    let [bx, by, bw, bh] = *bounds;
                    let uv_rect = [
                        u + (box_[0] - bx) / bw * uv_w,
                        v + (box_[1] - by) / bh * uv_h,
                        box_[2] / bw * uv_w,
                        box_[3] / bh * uv_h,
                    ];
                    let drawn = view.box_to_screen(box_.map(f64::from));
                    let idx = scene.instances.len() as u32;
                    scene.instances.push(SpriteInstance { fade, ..SpriteInstance::triangle(drawn, uv_rect, -view.angle, fractions) });
                    push_sprite(&mut scene.batches, state, shader, *spritesheet, idx);
                }
            }
            _ => {},
        }
    }

    /// Draws the passes of the frame on their canvases and on the screen, then reads back what was
    /// asked: the errors met.
    fn present(&mut self, scene: Scene) -> Vec<String> {
        let Scene { passes, mut errors, screenshots, saved_canvases, read_canvases, .. } = scene;
        let screenshot_error = |reason: &str| format!("Failed to save a screenshot: {reason}");
        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                self.surface.configure(&self.device, &self.config);
                t
            }
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                errors.extend(screenshots.iter().map(|_| screenshot_error("the window is not ready")));
                return errors;
            }
            _ => {
                errors.extend(screenshots.iter().map(|_| screenshot_error("the window is not visible")));
                return errors;
            }
        };
        // Keeps `screen.time` up to date for application shaders.
        self.update_screen_uniform();
        let time = self.start_instant.elapsed().as_secs_f32();
        for canvas in self.canvases.values() {
            let (w, h) = (canvas.size.0 as f32, canvas.size.1 as f32);
            let uniform = ScreenUniform { resolution: [w, h], scale: [1.0, 1.0], offset: [0.0, 0.0], time, _pad: 0.0 };
            self.queue.write_buffer(&canvas.uniform, 0, bytemuck::bytes_of(&uniform));
        }

        let screen_view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("apica_render_encoder"),
            });

        // The texture may not have the size of the configuration while the window resizes.
        let screen_size = (output.texture.width(), output.texture.height());
        let (sx, sy, ox, oy) =
            logical_viewport((self.config.width, self.config.height), self.logical_size, self.scaling_mode);
        let screen_space = TargetSpace { scale: (sx, sy), offset: (ox, oy), size: screen_size };
        // The texture of the window cannot be read: what goes to it is drawn on a copy too.
        let copy = (!screenshots.is_empty()).then(|| ScreenCopy::new(&self.device, self.format, screen_size));
        let mut screen_cleared = false;
        for pass in &passes {
            let (views, screen_group, load, space) = match pass.target {
                None => {
                    // The first pass on the screen clears it.
                    let load = if screen_cleared { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(self.clear_color) };
                    screen_cleared = true;
                    ([Some(&screen_view), copy.as_ref().map(|c| &c.view)], &self.screen_bind_group, load, screen_space)
                }
                Some(id) => {
                    let Some(canvas) = self.canvases.get(&id) else {
                        continue;
                    };
                    if pass.batches.is_empty() && pass.clear.is_none() {
                        continue;
                    }
                    let load = pass.clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear);
                    let space = TargetSpace { scale: (1.0, 1.0), offset: (0.0, 0.0), size: canvas.size };
                    ([Some(&canvas.view), None], &canvas.bind_group, load, space)
                }
            };
            for view in views.into_iter().flatten() {
                let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("apica_pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                self.draw_batches(&mut rpass, screen_group, space, &pass.batches);
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        drop(screen_view);
        self.queue.present(output);
        if let Some(copy) = copy {
            // Without the bars around the logical area.
            let (width, height) = self.drawn_size();
            let whole = Clip { x: 0.0, y: 0.0, width, height };
            for path in screenshots {
                if let Err(reason) = self.save_screenshot(&copy, screen_space.scissor(Some(whole)), path) {
                    errors.push(screenshot_error(&reason));
                }
            }
        }
        for (id, path) in saved_canvases {
            let saved = self.read_canvas(id).and_then(|picture| {
                image::save_buffer_with_format(
                    path,
                    &picture.pixels,
                    picture.width,
                    picture.height,
                    image::ColorType::Rgba8,
                    image::ImageFormat::Png,
                )
                .map_err(|e| e.to_string())
            });
            if let Err(reason) = saved {
                errors.push(format!("Failed to save the canvas `{id}`: {reason}"));
            }
        }
        for id in read_canvases {
            if let Ok(picture) = self.read_canvas(id) {
                self.canvas_reads.push((id, picture));
            }
        }
        errors
    }

    /// Size of the logical area: the window's when the application declares none.
    fn drawn_size(&self) -> (f64, f64) {
        let side = |logical: u32, window: u32| f64::from(if logical == 0 { window } else { logical });
        (side(self.logical_size.0, self.config.width), side(self.logical_size.1, self.config.height))
    }

    /// Ranges of logical x and y that show on `target`: those of the screen include the
    /// bars around the logical area.
    fn visible_area(&self, target: Option<u64>) -> ((f64, f64), (f64, f64)) {
        if let Some(canvas) = target.and_then(|id| self.canvases.get(&id)) {
            return ((0.0, f64::from(canvas.size.0)), (0.0, f64::from(canvas.size.1)));
        }
        let window = (self.config.width, self.config.height);
        let (sx, sy, ox, oy) = logical_viewport(window, self.logical_size, self.scaling_mode);
        let range = |scale: f32, offset: f32, size: u32| {
            let (scale, offset) = (f64::from(scale), f64::from(offset));
            (-offset / scale, (f64::from(size) - offset) / scale)
        };
        (range(sx, ox, window.0), range(sy, oy, window.1))
    }

    /// Draws `batches` in `rpass`, `screen_group` and `space` giving the size of its
    /// target.
    fn draw_batches(
        &self,
        rpass: &mut wgpu::RenderPass<'_>,
        screen_group: &wgpu::BindGroup,
        space: TargetSpace,
        batches: &[Batch],
    ) {
        if batches.is_empty() {
            return;
        }
        rpass.set_bind_group(0, screen_group, &[]);
        // The bound pipeline: its shader (`None` for the shape pipeline) and blend mode.
        let mut bound: Option<(Option<u64>, ApicaBlendMode)> = None;
        // A pass starts without a scissor rectangle.
        let mut scissor = space.scissor(None);
        for Batch { content, state: DrawState { blend, clip } } in batches {
            let Some(rect) = space.scissor(*clip) else {
                continue;
            };
            if scissor != Some(rect) {
                rpass.set_scissor_rect(rect[0], rect[1], rect[2], rect[3]);
                scissor = Some(rect);
            }
            match content {
                Content::Sprites { shader, params, sheet, range } => {
                    let Some(sheet) = self.spritesheets.get(sheet) else {
                        continue;
                    };
                    if bound != Some((Some(*shader), *blend)) {
                        // An unknown (unloaded or failed) shader draws with the built-in one.
                        rpass.set_pipeline(self.pipeline_for(*shader, *blend));
                        rpass.set_vertex_buffer(0, self.instance_buffer.buffer.slice(..));
                        bound = Some((Some(*shader), *blend));
                    }
                    rpass.set_bind_group(1, &sheet.bind_group, &[]);
                    rpass.set_bind_group(2, &self.param_buffer.bind_group, &[params * self.param_buffer.stride]);
                    rpass.draw(0..4, range.clone());
                }
                Content::Shapes(range) => {
                    if bound != Some((None, *blend)) {
                        rpass.set_pipeline(self.shape_pipeline.get(*blend));
                        rpass.set_vertex_buffer(0, self.shape_buffer.buffer.slice(..));
                        bound = Some((None, *blend));
                    }
                    rpass.draw(0..4, range.clone());
                }
            }
        }
    }
}
