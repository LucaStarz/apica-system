use crate::host::text;
use crate::graphics::font_atlas::{
    FONT_ATLAS_COLS, FONT_ATLAS_HEIGHT, FONT_ATLAS_ROWS, FONT_ATLAS_WIDTH, ascii_to_glyph_frame,
    generate_builtin_font_rgba,
};
use crate::host::types::{BUILTIN_SHADER_ID, DEFAULT_CLEAR_COLOR};
use crate::host::{Camera, HeadlessHost, RenderCommand, Rgba, Shape, ShapeKind};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use winit::window::Window;

const BUILTIN_FONT_SHEET_ID: u64 = 0;

const SHADER_PRELUDE: &str = include_str!("shader_prelude.wgsl");
const BUILTIN_SHADER: &str = include_str!("builtin_shader.wgsl");
const SHAPE_SHADER: &str = include_str!("shape_shader.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ScreenUniform {
    resolution: [f32; 2],
    scale: [f32; 2],
    offset: [f32; 2],
    time: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SpriteInstance {
    pos_size: [f32; 4],
    uv_rect: [f32; 4],
    /// Angle, then unused: see `InstanceInput` in `shader_prelude.wgsl`.
    params: [f32; 4],
    /// One minus the tint.
    fade: [f32; 4],
}

impl SpriteInstance {
    /// An upright, untinted sprite.
    fn plain(pos_size: [f32; 4], uv_rect: [f32; 4]) -> Self {
        Self { pos_size, uv_rect, params: [0.0; 4], fade: [0.0; 4] }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShapeInstance {
    rect: [f32; 4],
    color: [f32; 4],
    /// Kind, outlined (0 or 1), outline width, angle: see `shape_shader.wgsl`.
    params: [f32; 4],
    /// Corners of a triangle: a and b, then c, then the radius of a rectangle's corners
    /// and an unused value.
    corners_ab: [f32; 4],
    corner_c: [f32; 4],
}

/// One draw call: instances drawn with the same pipeline and texture.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Batch {
    Sprites { shader: u64, sheet: u64, range: std::ops::Range<u32> },
    Shapes(std::ops::Range<u32>),
}

/// Growable GPU vertex buffer of instances of `T`.
struct InstanceBuffer {
    label: &'static str,
    buffer: wgpu::Buffer,
    capacity: usize,
}

impl InstanceBuffer {
    fn new<T>(device: &wgpu::Device, label: &'static str, capacity: usize) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (capacity * std::mem::size_of::<T>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { label, buffer, capacity }
    }

    fn upload<T: Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, instances: &[T]) {
        if instances.len() > self.capacity {
            *self = Self::new::<T>(device, self.label, instances.len().next_power_of_two());
        }
        if !instances.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(instances));
        }
    }
}

/// Draws going to the screen (`target` `None`) or to a canvas, in one render pass.
struct Pass {
    target: Option<u64>,
    /// Colour the target is filled with first; `None` keeps what it shows (the screen
    /// is always cleared by its first pass).
    clear: Option<wgpu::Color>,
    batches: Vec<Batch>,
}

/// A canvas: a texture drawn on (`RenderCommand::SetTarget`), then drawn like the
/// one-frame spritesheet of the same id.
struct GpuCanvas {
    view: wgpu::TextureView,
    size: (u32, u32),
    /// Screen uniform of the draws on the canvas: one logical pixel per texel.
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

struct GpuSpritesheet {
    bind_group: wgpu::BindGroup,
    frame_width: f32,
    frame_height: f32,
    columns: u64,
    rows: u64,
}

pub struct GpuRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    format: wgpu::TextureFormat,
    pipeline_layout: wgpu::PipelineLayout,
    builtin_module: wgpu::ShaderModule,
    /// Built-in pipeline (`BUILTIN_SHADER_ID`).
    pipeline: wgpu::RenderPipeline,
    /// Pipelines of the shaders loaded by applications.
    shader_pipelines: HashMap<u64, wgpu::RenderPipeline>,
    active_shader: u64,
    start_instant: Instant,
    screen_buffer: wgpu::Buffer,
    screen_bind_group: wgpu::BindGroup,
    screen_bind_group_layout: wgpu::BindGroupLayout,
    canvases: HashMap<u64, GpuCanvas>,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    instance_buffer: InstanceBuffer,
    shape_pipeline: wgpu::RenderPipeline,
    shape_buffer: InstanceBuffer,
    spritesheets: HashMap<u64, GpuSpritesheet>,
    fonts: HashMap<u64, u64>,
    logical_size: (u32, u32),
    clear_color: wgpu::Color,
    /// Camera of the next draws, set by `RenderCommand::SetCamera`.
    camera: Camera,
    /// Move of the screen set by `RenderCommand::SetShake`, added to the camera.
    shake: (f64, f64),
}

impl GpuRenderer {
    pub fn new(window: Arc<Window>, initial_logical_size: (u32, u32)) -> Result<Self, String> {
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let instance = wgpu::Instance::default();
        let surface = instance
            .create_surface(window)
            .map_err(|e| format!("Failed to create wgpu surface: {e}"))?;

        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
            .map_err(|e| format!("No suitable GPU adapter found: {e}"))?;

        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .map_err(|e| format!("Failed to request GPU device: {e}"))?;

        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| "Surface incompatible with adapter".to_string())?;
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&device, &config);

        let format = config.format;

        let builtin_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("apica_builtin_shader"),
            source: wgpu::ShaderSource::Wgsl(format!("{SHADER_PRELUDE}\n{BUILTIN_SHADER}").into()),
        });

        let (sx, sy, ox, oy) =
            HeadlessHost::compute_logical_viewport((width, height), initial_logical_size);
        let screen_uniform = ScreenUniform {
            resolution: [width as f32, height as f32],
            scale: [sx, sy],
            offset: [ox, oy],
            time: 0.0,
            _pad: 0.0,
        };
        let screen_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen_uniform_buffer"),
            size: std::mem::size_of::<ScreenUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&screen_buffer, 0, bytemuck::bytes_of(&screen_uniform));

        let screen_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("screen_bind_group_layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let screen_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("screen_bind_group"),
            layout: &screen_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen_buffer.as_entire_binding(),
            }],
        });

        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("texture_bind_group_layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("apica_sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("apica_pipeline_layout"),
            bind_group_layouts: &[
                Some(&screen_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let pipeline = create_pipeline(
            &device,
            &pipeline_layout,
            format,
            &builtin_module,
            &builtin_module,
            "apica_2d_pipeline",
        );

        let instance_buffer =
            InstanceBuffer::new::<SpriteInstance>(&device, "sprite_instance_buffer", 1024);

        let shape_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("apica_shape_shader"),
            source: wgpu::ShaderSource::Wgsl(format!("{SHADER_PRELUDE}\n{SHAPE_SHADER}").into()),
        });
        let shape_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("apica_shape_pipeline_layout"),
            bind_group_layouts: &[Some(&screen_bind_group_layout)],
            immediate_size: 0,
        });
        let shape_pipeline = create_shape_pipeline(&device, &shape_layout, format, &shape_module);
        let shape_buffer = InstanceBuffer::new::<ShapeInstance>(&device, "shape_instance_buffer", 256);

        let mut renderer = Self {
            surface,
            device,
            queue,
            config,
            format,
            pipeline_layout,
            builtin_module,
            pipeline,
            shader_pipelines: HashMap::new(),
            active_shader: BUILTIN_SHADER_ID,
            start_instant: Instant::now(),
            screen_buffer,
            screen_bind_group,
            screen_bind_group_layout,
            canvases: HashMap::new(),
            texture_bind_group_layout,
            sampler,
            instance_buffer,
            shape_pipeline,
            shape_buffer,
            spritesheets: HashMap::new(),
            fonts: HashMap::new(),
            logical_size: initial_logical_size,
            clear_color: rgb_to_color(DEFAULT_CLEAR_COLOR, format.is_srgb()),
            camera: Camera::IDENTITY,
            shake: (0.0, 0.0),
        };

        let font_rgba = generate_builtin_font_rgba();
        renderer.upload_rgba_sheet(
            BUILTIN_FONT_SHEET_ID,
            &font_rgba,
            FONT_ATLAS_WIDTH,
            FONT_ATLAS_HEIGHT,
            FONT_ATLAS_COLS,
            FONT_ATLAS_ROWS,
        );

        Ok(renderer)
    }

    fn update_screen_uniform(&mut self) {
        let win_size = (self.config.width, self.config.height);
        let (sx, sy, ox, oy) = HeadlessHost::compute_logical_viewport(win_size, self.logical_size);
        let uniform = ScreenUniform {
            resolution: [self.config.width as f32, self.config.height as f32],
            scale: [sx, sy],
            offset: [ox, oy],
            time: self.start_instant.elapsed().as_secs_f32(),
            _pad: 0.0,
        };
        self.queue
            .write_buffer(&self.screen_buffer, 0, bytemuck::bytes_of(&uniform));
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.update_screen_uniform();
    }

    pub fn set_logical_size(&mut self, logical_size: (u32, u32)) {
        if self.logical_size != logical_size {
            self.logical_size = logical_size;
            self.update_screen_uniform();
        }
    }

    /// Compiles an application shader. A stage without source uses the built-in one.
    /// On failure (invalid WGSL, missing entry point, incompatible interface), the
    /// shader is not registered and the reason is returned.
    fn load_shader(
        &mut self,
        id: u64,
        vertex_source: Option<&str>,
        fragment_source: Option<&str>,
    ) -> Result<(), String> {
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let compile = |label: &str, source: &str| {
            self.device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Wgsl(format!("{SHADER_PRELUDE}\n{source}").into()),
                })
        };
        let vertex_module = vertex_source.map(|src| compile("apica_app_vertex_shader", src));
        let fragment_module = fragment_source.map(|src| compile("apica_app_fragment_shader", src));
        let pipeline = create_pipeline(
            &self.device,
            &self.pipeline_layout,
            self.format,
            vertex_module.as_ref().unwrap_or(&self.builtin_module),
            fragment_module.as_ref().unwrap_or(&self.builtin_module),
            "apica_app_pipeline",
        );
        if let Some(err) = pollster::block_on(scope.pop()) {
            return Err(err.to_string());
        }
        self.shader_pipelines.insert(id, pipeline);
        Ok(())
    }

    fn pipeline_for(&self, shader: u64) -> &wgpu::RenderPipeline {
        self.shader_pipelines.get(&shader).unwrap_or(&self.pipeline)
    }

    fn upload_rgba_sheet(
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
        let bind_group = self.texture_bind_group(&view);

        self.spritesheets.insert(
            id,
            GpuSpritesheet {
                bind_group,
                frame_width: (w as f32) / (columns as f32),
                frame_height: (h as f32) / (rows as f32),
                columns,
                rows,
            },
        );
        true
    }

    /// Bind group sampling the texture `view`.
    fn texture_bind_group(&self, view: &wgpu::TextureView) -> wgpu::BindGroup {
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
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Creates the transparent canvas `id`, drawable as the spritesheet `id`. A size
    /// the GPU does not take creates nothing: the canvas is then never drawn.
    fn create_canvas(&mut self, id: u64, width: u32, height: u32) {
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
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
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
            bind_group: self.texture_bind_group(&view),
            frame_width: width as f32,
            frame_height: height as f32,
            columns: 1,
            rows: 1,
        };
        self.spritesheets.insert(id, sheet);
        self.canvases.insert(id, GpuCanvas { view, size: (width, height), uniform, bind_group });
    }

    /// The camera of the draws on `target`: the screen shakes, a canvas does not.
    fn view_for(&self, target: Option<u64>) -> Camera {
        if target.is_some() { self.camera } else { self.view() }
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

    /// The camera with the shake of the screen.
    fn view(&self) -> Camera {
        self.camera.shifted(self.shake)
    }

    /// Applies `commands` and draws the frame. Returns the errors to report to the
    /// current application (shaders that failed to compile).
    pub fn render(&mut self, commands: &[RenderCommand]) -> Vec<String> {
        let mut errors = Vec::new();
        let mut instances = Vec::new();
        let mut shapes = Vec::new();
        // The draws of the current pass; earlier passes are in `passes`.
        let mut batches: Vec<Batch> = Vec::new();
        let mut passes: Vec<Pass> = Vec::new();
        // Every frame starts on the screen.
        let mut target: Option<u64> = None;
        let mut clear: Option<wgpu::Color> = None;
        let srgb = self.format.is_srgb();

        for cmd in commands {
            match cmd {
                &RenderCommand::ClearColor { r, g, b } => {
                    self.clear_color = rgb_to_color((r, g, b), srgb);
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
                    if target == Some(spritesheet) {
                        continue;
                    }
                    let Some(sheet) = self.spritesheets.get(&spritesheet) else {
                        continue;
                    };
                    if frame >= sheet.columns.saturating_mul(sheet.rows) {
                        continue;
                    }
                    let col = (frame % sheet.columns) as f32;
                    let row = (frame / sheet.columns) as f32;
                    let uv_w = 1.0 / (sheet.columns as f32);
                    let uv_h = 1.0 / (sheet.rows as f32);

                    let (width, height) = size.unwrap_or((sheet.frame_width, sheet.frame_height));
                    let view = self.view_for(target);
                    let (sx, sy) = view.to_screen(f64::from(x), f64::from(y));
                    let zoom = view.zoom as f32;
                    // A mirrored frame is read from its other side.
                    let (u, uv_w) = if flip_x { (col * uv_w + uv_w, -uv_w) } else { (col * uv_w, uv_w) };
                    let (v, uv_h) = if flip_y { (row * uv_h + uv_h, -uv_h) } else { (row * uv_h, uv_h) };

                    let idx = instances.len() as u32;
                    instances.push(SpriteInstance {
                        pos_size: [sx as f32, sy as f32, width * zoom, height * zoom],
                        uv_rect: [u, v, uv_w, uv_h],
                        params: [angle, 0.0, 0.0, 0.0],
                        fade: tint_fade(tint),
                    });

                    push_sprite(&mut batches, self.active_shader, spritesheet, idx);
                }
                RenderCommand::LoadFont { id, full_path } => {
                    let custom_sheet_id = 0x8000_0000_0000_0000 | *id;
                    if self.upload_spritesheet(
                        custom_sheet_id,
                        full_path,
                        FONT_ATLAS_COLS,
                        FONT_ATLAS_ROWS,
                    ) {
                        self.fonts.insert(*id, custom_sheet_id);
                    } else {
                        self.fonts.insert(*id, BUILTIN_FONT_SHEET_ID);
                    }
                }
                RenderCommand::UnloadFont { id } => {
                    if let Some(sheet_id) = self.fonts.remove(id)
                        && sheet_id != BUILTIN_FONT_SHEET_ID {
                            self.spritesheets.remove(&sheet_id);
                        }
                }
                RenderCommand::DisplayText {
                    font,
                    text,
                    x,
                    y,
                    size,
                    color,
                } => {
                    let sheet_id = self
                        .fonts
                        .get(font)
                        .copied()
                        .unwrap_or(BUILTIN_FONT_SHEET_ID);
                    let Some(sheet) = self.spritesheets.get(&sheet_id) else {
                        continue;
                    };
                    let uv_w = 1.0 / (sheet.columns as f32);
                    let uv_h = 1.0 / (sheet.rows as f32);
                    let view = self.view_for(target);
                    let zoom = view.zoom as f32;
                    let glyph_size = text::glyph_size(f64::from(*size)) as f32 * zoom;
                    let line_height = glyph_size * text::LINE_SPACING as f32;
                    let (start_x, start_y) = view.to_screen(f64::from(*x), f64::from(*y));
                    let fade = tint_fade(*color);
                    let start_x = start_x as f32;

                    let mut cursor_x = start_x;
                    let mut cursor_y = start_y as f32;
                    for ch in text.chars() {
                        if ch == '\n' {
                            cursor_x = start_x;
                            cursor_y += line_height;
                            continue;
                        }
                        if let Some(frame) = ascii_to_glyph_frame(ch) {
                            let col = (frame % sheet.columns) as f32;
                            let row = (frame / sheet.columns) as f32;
                            let idx = instances.len() as u32;
                            instances.push(SpriteInstance {
                                fade,
                                ..SpriteInstance::plain(
                                    [cursor_x, cursor_y, glyph_size, glyph_size],
                                    [col * uv_w, row * uv_h, uv_w, uv_h],
                                )
                            });

                            push_sprite(&mut batches, self.active_shader, sheet_id, idx);
                        }
                        cursor_x += glyph_size;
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
                        errors.push(format!(
                            "Failed to compile shader `{id}` (line numbers count the {} lines \
                             of the shader prelude): {err}",
                            prelude_line_count()
                        ));
                    }
                }
                RenderCommand::UnloadShader { id } => {
                    self.shader_pipelines.remove(id);
                }
                &RenderCommand::UseShader { shader } => {
                    self.active_shader = shader;
                }
                &RenderCommand::SetCamera(camera) => {
                    self.camera = camera;
                }
                &RenderCommand::SetShake { x, y } => {
                    self.shake = (f64::from(x), f64::from(y));
                }
                RenderCommand::DrawShape(shape) => {
                    if let Some(instance) = shape_instance(&shape.through(&self.view_for(target)), srgb) {
                        let idx = shapes.len() as u32;
                        shapes.push(instance);
                        push_shape(&mut batches, idx);
                    }
                }
                &RenderCommand::CreateCanvas { id, width, height } => {
                    self.create_canvas(id, width, height);
                }
                RenderCommand::UnloadCanvas { id } => {
                    self.canvases.remove(id);
                    self.spritesheets.remove(id);
                }
                &RenderCommand::SetTarget(next) => {
                    if next != target {
                        passes.push(Pass { target, clear: clear.take(), batches: std::mem::take(&mut batches) });
                        target = next;
                    }
                }
                &RenderCommand::ClearCanvas { id, color } => {
                    // What was drawn before is drawn first, then the canvas is cleared.
                    passes.push(Pass { target, clear: clear.take(), batches: std::mem::take(&mut batches) });
                    if target == Some(id) {
                        clear = Some(rgba_to_color(color, srgb));
                    } else {
                        passes.push(Pass { target: Some(id), clear: Some(rgba_to_color(color, srgb)), batches: Vec::new() });
                    }
                }
            }
        }
        passes.push(Pass { target, clear, batches });

        self.instance_buffer.upload(&self.device, &self.queue, &instances);
        self.shape_buffer.upload(&self.device, &self.queue, &shapes);

        let output = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                self.surface.configure(&self.device, &self.config);
                t
            }
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return errors;
            }
            _ => return errors,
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

        let mut screen_cleared = false;
        for pass in &passes {
            let (view, screen_group, load) = match pass.target {
                None => {
                    // The first pass on the screen clears it.
                    let load = if screen_cleared { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(self.clear_color) };
                    screen_cleared = true;
                    (&screen_view, &self.screen_bind_group, load)
                }
                Some(id) => {
                    let Some(canvas) = self.canvases.get(&id) else {
                        continue;
                    };
                    if pass.batches.is_empty() && pass.clear.is_none() {
                        continue;
                    }
                    (&canvas.view, &canvas.bind_group, pass.clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear))
                }
            };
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
            self.draw_batches(&mut rpass, screen_group, &pass.batches);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        drop(screen_view);
        self.queue.present(output);
        errors
    }

    /// Draws `batches` in `rpass`, `screen_group` giving the size of its target.
    fn draw_batches(&self, rpass: &mut wgpu::RenderPass<'_>, screen_group: &wgpu::BindGroup, batches: &[Batch]) {
        if batches.is_empty() {
            return;
        }
        rpass.set_bind_group(0, screen_group, &[]);
        // `None`: the shape pipeline is bound.
        let mut bound_shader = Some(u64::MAX);
        for batch in batches {
            match batch {
                Batch::Sprites { shader, sheet, range } => {
                    let Some(sheet) = self.spritesheets.get(sheet) else {
                        continue;
                    };
                    if bound_shader != Some(*shader) {
                        // An unknown (unloaded or failed) shader draws with the built-in one.
                        rpass.set_pipeline(self.pipeline_for(*shader));
                        rpass.set_vertex_buffer(0, self.instance_buffer.buffer.slice(..));
                        bound_shader = Some(*shader);
                    }
                    rpass.set_bind_group(1, &sheet.bind_group, &[]);
                    rpass.draw(0..4, range.clone());
                }
                Batch::Shapes(range) => {
                    if bound_shader.is_some() {
                        rpass.set_pipeline(&self.shape_pipeline);
                        rpass.set_vertex_buffer(0, self.shape_buffer.buffer.slice(..));
                        bound_shader = None;
                    }
                    rpass.draw(0..4, range.clone());
                }
            }
        }
    }
}

/// Lines added before an application shader (the prelude and a line break).
fn prelude_line_count() -> usize {
    SHADER_PRELUDE.lines().count() + 1
}

/// Adds sprite instance `idx` to the last draw call when it draws sprites with the
/// same shader and spritesheet, or starts a new one.
fn push_sprite(batches: &mut Vec<Batch>, shader: u64, sheet: u64, idx: u32) {
    if let Some(Batch::Sprites { shader: last_shader, sheet: last_sheet, range }) = batches.last_mut()
        && *last_shader == shader && *last_sheet == sheet && range.end == idx {
            range.end += 1;
            return;
        }
    batches.push(Batch::Sprites { shader, sheet, range: idx..idx + 1 });
}

/// Adds shape instance `idx` to the last draw call when it draws shapes, or starts a
/// new one.
fn push_shape(batches: &mut Vec<Batch>, idx: u32) {
    if let Some(Batch::Shapes(range)) = batches.last_mut()
        && range.end == idx {
            range.end += 1;
            return;
        }
    batches.push(Batch::Shapes(idx..idx + 1));
}

/// Instance of `shape`, `None` when it covers nothing (empty or not finite).
/// `srgb_surface`: the surface expects linear colours, which `color` is converted to.
fn shape_instance(shape: &Shape, srgb_surface: bool) -> Option<ShapeInstance> {
    let Shape { kind, x, y, width, height, angle, outline, color: (r, g, b, a), points, radius, inner_edges } = *shape;
    let values = [x, y, width, height, angle, outline.unwrap_or(0.0), radius];
    if values.iter().any(|v| !v.is_finite())
        || points.iter().flatten().any(|v| !v.is_finite())
        || width <= 0.0
        || height <= 0.0
        || outline == Some(0.0)
        || radius < 0.0
        || a == 0
        || shape.is_flat()
    {
        return None;
    }
    let channel = |c| surface_channel(c, srgb_surface);
    let kind = match kind {
        ShapeKind::Rectangle => 0.0,
        ShapeKind::Ellipse => 1.0,
        ShapeKind::Triangle => 2.0,
        ShapeKind::Arc => 3.0,
    };
    let [p0, p1, p2] = points;
    Some(ShapeInstance {
        rect: [x, y, width, height],
        color: [channel(r), channel(g), channel(b), f32::from(a) / 255.0],
        params: [kind, f32::from(u8::from(outline.is_some())), outline.unwrap_or(0.0), angle],
        corners_ab: [p0[0], p0[1], p1[0], p1[1]],
        // A rectangle's corners are rounded by at most half its smaller side.
        corner_c: [p2[0], p2[1], radius.min(width.min(height) / 2.0), f32::from(inner_edges)],
    })
}

/// `SpriteInstance::fade` of a tint: the frame is sampled as linear colours, so the
/// tint (sRGB, as the application wrote it) is made linear too.
fn tint_fade((r, g, b, a): Rgba) -> [f32; 4] {
    let linear = |c| surface_channel(c, true);
    [1.0 - linear(r), 1.0 - linear(g), 1.0 - linear(b), 1.0 - f32::from(a) / 255.0]
}

fn create_shape_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    module: &wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
    let attribute = |location: u32| wgpu::VertexAttribute {
        offset: 16 * u64::from(location),
        shader_location: location,
        format: wgpu::VertexFormat::Float32x4,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("apica_shape_pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_shape"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<ShapeInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[attribute(0), attribute(1), attribute(2), attribute(3), attribute(4)],
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_shape"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    vertex_module: &wgpu::ShaderModule,
    fragment_module: &wgpu::ShaderModule,
    label: &str,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: vertex_module,
            entry_point: Some("vs_main"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<SpriteInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &[
                    wgpu::VertexAttribute {
                        offset: 0,
                        shader_location: 0,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 16,
                        shader_location: 1,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 32,
                        shader_location: 2,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 48,
                        shader_location: 3,
                        format: wgpu::VertexFormat::Float32x4,
                    },
                ],
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: fragment_module,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleStrip,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// Channel of a `0xRRGGBB` colour (sRGB, as the application wrote it) as the surface
/// expects it: an sRGB surface takes linear values and encodes them back.
fn surface_channel(c: u8, srgb_surface: bool) -> f32 {
    let c = f32::from(c) / 255.0;
    if !srgb_surface {
        c
    } else if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A `ClearCanvas` colour, with its alpha.
fn rgba_to_color((r, g, b, a): Rgba, srgb_surface: bool) -> wgpu::Color {
    wgpu::Color { a: f64::from(a) / 255.0, ..rgb_to_color((r, g, b), srgb_surface) }
}

fn rgb_to_color((r, g, b): (u8, u8, u8), srgb_surface: bool) -> wgpu::Color {
    let channel = |c| f64::from(surface_channel(c, srgb_surface));
    wgpu::Color {
        r: channel(r),
        g: channel(g),
        b: channel(b),
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Validates a WGSL module as the renderer builds it (prelude first).
    fn validate(source: &str) {
        let module = naga::front::wgsl::parse_str(&format!("{SHADER_PRELUDE}\n{source}"))
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::default())
            .validate(&module)
            .unwrap_or_else(|e| panic!("{e:?}"));
    }

    #[test]
    fn builtin_shaders_are_valid() {
        validate(BUILTIN_SHADER);
        validate(SHAPE_SHADER);
    }

    #[test]
    fn shape_instances() {
        let red = (255, 0, 0, 255);
        let rect = shape_instance(&Shape::boxed(ShapeKind::Rectangle, 1.0, 2.0, 3.0, 4.0, red), false).unwrap();
        assert_eq!(rect.rect, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(rect.color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(rect.params, [0.0, 0.0, 0.0, 0.0]);

        let ring = shape_instance(&Shape::ellipse(10.0, 10.0, 5.0, 2.0, red).outlined(1.5), false).unwrap();
        assert_eq!(ring.rect, [5.0, 8.0, 10.0, 4.0]);
        assert_eq!(ring.params, [1.0, 1.0, 1.5, 0.0]);

        // A vertical line: a rectangle as long as the segment, turned a quarter turn.
        let line = shape_instance(&Shape::line(0.0, 0.0, 0.0, 10.0, 2.0, red), false).unwrap();
        assert_eq!(line.rect, [-5.0, 4.0, 10.0, 2.0]);
        assert!((line.params[3] - std::f32::consts::FRAC_PI_2).abs() < 1e-6);

        // sRGB surfaces take linear values.
        let grey = shape_instance(&Shape::boxed(ShapeKind::Rectangle, 0.0, 0.0, 1.0, 1.0, (128, 255, 0, 255)), true).unwrap();
        assert!((grey.color[0] - 0.2158).abs() < 1e-3 && grey.color[1] == 1.0 && grey.color[2] == 0.0);

        // Shapes that cover nothing are dropped.
        assert!(shape_instance(&Shape::ellipse(0.0, 0.0, 0.0, 3.0, red), false).is_none());
        assert!(shape_instance(&Shape::boxed(ShapeKind::Rectangle, f32::NAN, 0.0, 1.0, 1.0, red), false).is_none());
        assert!(shape_instance(&Shape::line(1.0, 1.0, 1.0, 1.0, 2.0, red), false).is_none());
        assert!(shape_instance(&Shape::ellipse(0.0, 0.0, 3.0, 3.0, red).outlined(0.0), false).is_none());
        assert!(shape_instance(&Shape::boxed(ShapeKind::Rectangle, 0.0, 0.0, 1.0, 1.0, (255, 0, 0, 0)), false).is_none());
    }

    #[test]
    fn translucent_shapes_keep_their_alpha() {
        let half = shape_instance(&Shape::boxed(ShapeKind::Rectangle, 0.0, 0.0, 1.0, 1.0, (0, 0, 255, 51)), true).unwrap();
        assert_eq!(half.color, [0.0, 0.0, 1.0, 0.2]);
    }

    #[test]
    fn triangle_instances() {
        let white = (255, 255, 255, 255);
        let tri = shape_instance(&Shape::triangle([[10.0, 10.0], [20.0, 10.0], [10.0, 30.0]], white), false).unwrap();
        // The box holds the corners with a margin of one pixel.
        assert_eq!(tri.rect, [9.0, 9.0, 12.0, 22.0]);
        assert_eq!(tri.params[0], 2.0);
        assert_eq!(tri.corners_ab, [1.0, 1.0, 11.0, 1.0]);
        assert_eq!(tri.corner_c, [1.0, 21.0, 0.0, 0.0]);
        let outlined = Shape::triangle([[0.0, 0.0], [4.0, 0.0], [0.0, 4.0]], white).outlined(1.0);
        assert_eq!(shape_instance(&outlined, false).unwrap().params[1..3], [1.0, 1.0]);

        // Flat triangles cover nothing.
        let flat = Shape::triangle([[0.0, 0.0], [5.0, 5.0], [10.0, 10.0]], white);
        assert!(flat.is_flat());
        assert!(shape_instance(&flat, false).is_none());
        assert!(shape_instance(&Shape::triangle([[1.0, 1.0]; 3], white), false).is_none());
    }

    #[test]
    fn shapes_through_the_camera() {
        let camera = Camera::centred_on(100.0, 50.0, 2.0, (400, 300));
        assert_eq!(camera.to_screen(100.0, 50.0), (200.0, 150.0));
        assert_eq!(camera.to_world(200.0, 150.0), (100.0, 50.0));
        assert_eq!(camera.to_world(0.0, 0.0), (0.0, -25.0));

        let rect = Shape::boxed(ShapeKind::Rectangle, 100.0, 50.0, 10.0, 5.0, (0, 0, 0, 255)).outlined(1.0);
        let seen = rect.through(&camera);
        assert_eq!((seen.x, seen.y, seen.width, seen.height, seen.outline), (200.0, 150.0, 20.0, 10.0, Some(2.0)));
        let tri = Shape::triangle([[0.0, 0.0], [2.0, 0.0], [0.0, 2.0]], (0, 0, 0, 255)).through(&camera);
        assert_eq!(tri.points, [[2.0, 2.0], [6.0, 2.0], [2.0, 6.0]]);
        assert_eq!(rect.through(&Camera::IDENTITY), rect);
    }

    #[test]
    fn rounded_rectangles() {
        let white = (255, 255, 255, 255);
        let card = shape_instance(&Shape::rounded(0.0, 0.0, 40.0, 20.0, 6.0, white), false).unwrap();
        assert_eq!(card.params[0], 0.0);
        assert_eq!(card.corner_c[2], 6.0);
        // At most half the smaller side: a pill.
        let pill = shape_instance(&Shape::rounded(0.0, 0.0, 40.0, 20.0, 99.0, white), false).unwrap();
        assert_eq!(pill.corner_c[2], 10.0);
        assert!(shape_instance(&Shape::rounded(0.0, 0.0, 4.0, 4.0, -1.0, white), false).is_none());
        // The camera scales the corners too.
        let camera = Camera { zoom: 2.0, offset: (0.0, 0.0) };
        assert_eq!(Shape::rounded(0.0, 0.0, 40.0, 20.0, 6.0, white).through(&camera).radius, 12.0);
    }

    #[test]
    fn shaken_camera() {
        let camera = Camera { zoom: 2.0, offset: (10.0, 20.0) }.shifted((3.0, -4.0));
        assert_eq!(camera, Camera { zoom: 2.0, offset: (13.0, 16.0) });
        assert_eq!(camera.to_screen(1.0, 1.0), (15.0, 18.0));
    }

    #[test]
    fn tints() {
        // No tint leaves the frame as it is.
        assert_eq!(tint_fade(crate::host::types::NO_TINT), [0.0; 4]);
        let fade = tint_fade((255, 0, 128, 0));
        assert_eq!(fade[..2], [0.0, 1.0]);
        assert!((fade[2] - (1.0 - 0.2158)).abs() < 1e-3);
        assert_eq!(fade[3], 1.0);
    }
}
