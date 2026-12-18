//! The spritesheets, the canvases, the glyphs, and what is read back from them.

use std::path::Path;
use crate::graphics::fonts::font_atlas::glyph_frame;
use crate::graphics::fonts::glyph_cache::{CachedGlyph, PAGE_SIZE, raster_size};
use crate::host::Camera;
use crate::host::render::text;
use crate::host::render::font::VectorFont;
use crate::host::render::images::Picture;
use crate::host::window::logical_viewport;
use super::GpuRenderer;
use super::instances::{SpriteInstance, place_glyph};
use super::shaders::ScreenUniform;

pub(super) const BUILTIN_FONT_SHEET_ID: u64 = 0;

/// Marks the ids of the sheets that are not those of an application: the image of a font,
/// and a page of glyphs.
pub(super) const FONT_SHEET_FLAG: u64 = 1 << 63;
pub(super) const GLYPH_PAGE_FLAG: u64 = 1 << 62;

/// Copy of the screen made while the frame is drawn, for `RenderCommand::Screenshot`.
pub(super) struct ScreenCopy {
    pub(super) texture: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
}

impl ScreenCopy {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat, (width, height): (u32, u32)) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screenshot_texture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self { texture, view }
    }

    /// Reads the pixels of `area` (x, y, width, height) back from the GPU, as rows of
    /// opaque RGB pixels.
    fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue, area: [u32; 4]) -> Result<Vec<u8>, String> {
        let rgba = read_texture(device, queue, &self.texture, area)?;
        Ok(rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, _]| [r, g, b]).collect())
    }
}

/// Reads the pixels of `area` (x, y, width, height) of `texture` back from the GPU, as rows of
/// RGBA pixels.
fn read_texture(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture, [x, y, width, height]: [u32; 4]) -> Result<Vec<u8>, String> {
    use wgpu::TextureFormat as F;
    let swapped = match texture.format() {
        F::Rgba8Unorm | F::Rgba8UnormSrgb => false,
        F::Bgra8Unorm | F::Bgra8UnormSrgb => true,
        other => return Err(format!("the format {other:?} is not supported")),
    };
    let row_bytes = (4 * width).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_buffer"),
        size: u64::from(row_bytes) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("readback_encoder"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit(std::iter::once(encoder.finish()));
    let (sender, receiver) = std::sync::mpsc::channel();
    buffer.map_async(wgpu::MapMode::Read, .., move |result| {
        let _ = sender.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
    receiver.recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
    let data = buffer.get_mapped_range(..).map_err(|e| e.to_string())?;
    Ok(rgba_rows(&data, width as usize, row_bytes as usize, swapped))
}

/// The RGBA pixels of `data`, rows of `width` pixels of 4 bytes padded to `row_bytes`,
/// red and blue being `swapped` or not.
pub(super) fn rgba_rows(data: &[u8], width: usize, row_bytes: usize, swapped: bool) -> Vec<u8> {
    data.chunks(row_bytes)
        .flat_map(|row| row[..4 * width].as_chunks::<4>().0)
        .flat_map(|&[a, b, c, d]| if swapped { [c, b, a, d] } else { [a, b, c, d] })
        .collect()
}

/// A canvas: a texture drawn on (`RenderCommand::SetTarget`), then drawn like the
/// one-frame spritesheet of the same id.
pub(super) struct GpuCanvas {
    pub(super) texture: wgpu::Texture,
    pub(super) view: wgpu::TextureView,
    pub(super) size: (u32, u32),
    /// Screen uniform of the draws on the canvas: one logical pixel per texel.
    pub(super) uniform: wgpu::Buffer,
    pub(super) bind_group: wgpu::BindGroup,
}

pub(super) struct GpuSpritesheet {
    pub(super) bind_group: wgpu::BindGroup,
    /// What `bind_group` samples, kept to sample it otherwise (`SetTextureFilter`).
    pub(super) view: wgpu::TextureView,
    /// Sampled smoothly rather than with sharp pixels.
    pub(super) smooth: bool,
    pub(super) frame_width: f32,
    pub(super) frame_height: f32,
    pub(super) columns: u64,
    pub(super) rows: u64,
}

/// How the text of a font is drawn.
pub(super) enum GpuFont {
    /// Square glyphs, from the grid of this sheet.
    Grid(u64),
    Vector(VectorFont),
}

impl GpuRenderer {
    pub(super) fn upload_rgba_sheet(
        &mut self,
        id: u64,
        rgba: &[u8],
        w: u32,
        h: u32,
        columns: u64,
        rows: u64,
    ) -> bool {
        if w == 0 || h == 0 || columns == 0 || rows == 0 {
            return false;
        }
        // An oversized texture is a wgpu validation error, which panics.
        let max_dim = self.device.limits().max_texture_dimension_2d;
        if w > max_dim || h > max_dim {
            return false;
        }

        let size = wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("spritesheet_texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            size,
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        // New pixels of an image keep its filter.
        let smooth = self.spritesheets.get(&id).is_some_and(|sheet| sheet.smooth);
        let bind_group = self.texture_bind_group(&view, if smooth { &self.glyph_sampler } else { &self.sampler });

        self.spritesheets.insert(
            id,
            GpuSpritesheet {
                bind_group,
                view,
                smooth,
                frame_width: (w as f32) / (columns as f32),
                frame_height: (h as f32) / (rows as f32),
                columns,
                rows,
            },
        );
        true
    }

    /// Bind group sampling the texture `view` with `sampler`.
    pub(super) fn texture_bind_group(&self, view: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("spritesheet_bind_group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// Creates the transparent canvas `id`, drawable as the spritesheet `id`. A size
    /// the GPU does not take creates nothing: the canvas is then never drawn.
    pub(super) fn create_canvas(&mut self, id: u64, width: u32, height: u32) {
        let max_dim = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max_dim || height > max_dim {
            return;
        }
        // The format of the screen: what is drawn on a canvas looks the same once the
        // canvas is drawn on the screen, and the pipelines draw on both.
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canvas_texture"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("canvas_uniform_buffer"),
            size: std::mem::size_of::<ScreenUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("canvas_bind_group"),
            layout: &self.screen_bind_group_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let sheet = GpuSpritesheet {
            bind_group: self.texture_bind_group(&view, &self.sampler),
            view: view.clone(),
            smooth: false,
            frame_width: width as f32,
            frame_height: height as f32,
            columns: 1,
            rows: 1,
        };
        self.spritesheets.insert(id, sheet);
        self.canvases.insert(id, GpuCanvas { texture, view, size: (width, height), uniform, bind_group });
    }

    pub fn upload_spritesheet(
        &mut self,
        id: u64,
        full_path: &Path,
        columns: u64,
        rows: u64,
    ) -> bool {
        let Ok(img) = image::open(full_path) else {
            return false;
        };
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        self.upload_rgba_sheet(id, &rgba, w, h, columns, rows)
    }

    /// The glyphs of `text` drawn on `target` with the font `font_id`, each with its sheet.
    pub(super) fn text_sprites(
        &mut self,
        target: Option<u64>,
        font_id: u64,
        text: &str,
        (x, y): (f64, f64),
        size: f64,
    ) -> Vec<(u64, SpriteInstance)> {
        let view = self.view_for(target);
        let size = text::glyph_size(size);
        let lines = (0u32..).zip(text.split('\n'));
        let line_top = |line: u32| y + f64::from(line) * size * text::LINE_SPACING;
        let mut sprites = Vec::with_capacity(text.len());

        let sheet_id = match self.fonts.get(&font_id) {
            Some(GpuFont::Vector(font)) => {
                let font = font.clone();
                let space = self.pixel_scale(target);
                for (line, text) in lines {
                    let mut pen = x;
                    for ch in text.chars() {
                        let origin = (pen, line_top(line) + font.ascent(size));
                        sprites.extend(self.glyph_sprite((font_id, &font), ch, origin, size, view, space));
                        pen += font.advance(ch, size);
                    }
                }
                return sprites;
            }
            Some(GpuFont::Grid(sheet)) => *sheet,
            None => BUILTIN_FONT_SHEET_ID,
        };
        let Some(sheet) = self.spritesheets.get(&sheet_id) else {
            return sprites;
        };
        let (uv_w, uv_h) = (1.0 / sheet.columns as f32, 1.0 / sheet.rows as f32);
        for (line, text) in lines {
            for (column, ch) in (0u32..).zip(text.chars()) {
                let frame = glyph_frame(ch, sheet_id == BUILTIN_FONT_SHEET_ID);
                let (u, v) = ((frame % sheet.columns) as f32 * uv_w, (frame / sheet.columns) as f32 * uv_h);
                let drawn = view.box_to_screen([x + f64::from(column) * size, line_top(line), size, size]);
                sprites.push((sheet_id, SpriteInstance::turned(drawn, [u, v, uv_w, uv_h], -view.angle)));
            }
        }
        sprites
    }

    /// Physical pixels of a logical one on `target`, and where the first logical one is.
    fn pixel_scale(&self, target: Option<u64>) -> [(f64, f64); 2] {
        if target.is_some() {
            return [(1.0, 1.0), (0.0, 0.0)];
        }
        let window = (self.config.width, self.config.height);
        let (sx, sy, ox, oy) = logical_viewport(window, self.logical_size, self.scaling_mode);
        [(f64::from(sx), f64::from(sy)), (f64::from(ox), f64::from(oy))]
    }

    /// The glyph `ch` of a vector font, `origin` being the start of its baseline in the
    /// world; `None` for a blank.
    fn glyph_sprite(
        &mut self,
        (font_id, font): (u64, &VectorFont),
        ch: char,
        origin: (f64, f64),
        size: f64,
        view: Camera,
        space: [(f64, f64); 2],
    ) -> Option<(u64, SpriteInstance)> {
        let physical_size = size * view.zoom * space[0].1;
        if !(physical_size.is_finite() && physical_size > 0.0) {
            return None;
        }
        let raster = raster_size(physical_size);
        let cached = self.cached_glyph((font_id, font), font.glyph(ch), raster)?;
        let [u, v, width, height] = cached.region.map(|p| p as f32 / PAGE_SIZE as f32);
        let drawn = place_glyph(&cached, raster, origin, size, view, space);
        let sprite = SpriteInstance::turned(drawn, [u, v, width, height], -view.angle);
        Some((GLYPH_PAGE_FLAG | cached.page, sprite))
    }

    /// The glyph from the cache, written in its page first when it is new.
    fn cached_glyph(&mut self, font: (u64, &VectorFont), glyph: ab_glyph::GlyphId, size: u32) -> Option<CachedGlyph> {
        let mut new = None;
        let cached = self.glyphs.get(font, glyph, size, |_, upload| new = Some(upload))?;
        if let Some(upload) = new {
            if upload.is_new_page {
                self.create_glyph_page(cached.page);
            }
            let pixels: Vec<u8> = upload.coverage.iter().flat_map(|alpha| [255, 255, 255, *alpha]).collect();
            if let Some(page) = self.glyph_pages.get(&cached.page) {
                write_pixels(&self.queue, page, cached.region, &pixels);
            }
        }
        Some(cached)
    }

    /// Creates an empty page: transparent white, so that the edges of the glyphs do not
    /// darken.
    fn create_glyph_page(&mut self, page: u64) {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph_page_texture"),
            size: wgpu::Extent3d { width: PAGE_SIZE, height: PAGE_SIZE, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let empty = [255, 255, 255, 0].repeat((PAGE_SIZE * PAGE_SIZE) as usize);
        write_pixels(&self.queue, &texture, [0, 0, PAGE_SIZE, PAGE_SIZE], &empty);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sheet = GpuSpritesheet {
            bind_group: self.texture_bind_group(&view, &self.glyph_sampler),
            view,
            smooth: true,
            frame_width: PAGE_SIZE as f32,
            frame_height: PAGE_SIZE as f32,
            columns: 1,
            rows: 1,
        };
        self.spritesheets.insert(GLYPH_PAGE_FLAG | page, sheet);
        self.glyph_pages.insert(page, texture);
    }

    /// The pixels of the canvases read since the last call.
    pub fn take_canvas_reads(&mut self) -> Vec<(u64, Picture)> {
        std::mem::take(&mut self.canvas_reads)
    }

    /// The pixels of the canvas `id`, as straight RGBA colours like the application wrote them.
    pub(super) fn read_canvas(&self, id: u64) -> Result<Picture, String> {
        let canvas = self.canvases.get(&id).ok_or("the canvas no longer exists")?;
        let (width, height) = canvas.size;
        let data = read_texture(&self.device, &self.queue, &canvas.texture, [0, 0, width, height])?;
        // An sRGB texture keeps its colours encoded: as the application wrote them.
        Ok(Picture { width, height, pixels: data })
    }

    /// Writes the pixels `area` of `copy` as the PNG file `path`.
    pub(super) fn save_screenshot(&self, copy: &ScreenCopy, area: Option<[u32; 4]>, path: &Path) -> Result<(), String> {
        let area = area.ok_or("the window is too small")?;
        let pixels = copy.read(&self.device, &self.queue, area)?;
        image::save_buffer_with_format(path, &pixels, area[2], area[3], image::ColorType::Rgb8, image::ImageFormat::Png)
            .map_err(|e| e.to_string())
    }
}

/// Writes RGBA `pixels` in the region (x, y, width, height) of `texture`.
fn write_pixels(queue: &wgpu::Queue, texture: &wgpu::Texture, [x, y, width, height]: [u32; 4], pixels: &[u8]) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        pixels,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: Some(height) },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
}

/// Channel of a `0xRRGGBB` colour (sRGB, as the application wrote it) as the surface
/// expects it: an sRGB surface takes linear values and encodes them back.
pub(super) fn surface_channel(c: u8, srgb_surface: bool) -> f32 {
    let c = f32::from(c) / 255.0;
    if !srgb_surface {
        c
    } else if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
