use crate::graphics::font_atlas::{
    FONT_ATLAS_COLS, FONT_ATLAS_HEIGHT, FONT_ATLAS_ROWS, FONT_ATLAS_WIDTH, ascii_to_glyph_frame,
    generate_builtin_font_rgba,
};
use crate::host::types::{BUILTIN_SHADER_ID, DEFAULT_CLEAR_COLOR};
use crate::host::{HeadlessHost, RenderCommand};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use winit::window::Window;

const BUILTIN_FONT_SHEET_ID: u64 = 0;

const SHADER_PRELUDE: &str = include_str!("shader_prelude.wgsl");
const BUILTIN_SHADER: &str = include_str!("builtin_shader.wgsl");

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
    texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    spritesheets: HashMap<u64, GpuSpritesheet>,
    fonts: HashMap<u64, u64>,
    logical_size: (u32, u32),
    clear_color: wgpu::Color,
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

        let initial_cap = 1024;
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sprite_instance_buffer"),
            size: (initial_cap * std::mem::size_of::<SpriteInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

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
            texture_bind_group_layout,
            sampler,
            instance_buffer,
            instance_capacity: initial_cap,
            spritesheets: HashMap::new(),
            fonts: HashMap::new(),
            logical_size: initial_logical_size,
            clear_color: rgb_to_color(DEFAULT_CLEAR_COLOR),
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
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("spritesheet_bind_group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });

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

    /// Applies `commands` and draws the frame. Returns the errors to report to the
    /// current application (shaders that failed to compile).
    pub fn render(&mut self, commands: &[RenderCommand]) -> Vec<String> {
        let mut errors = Vec::new();
        let mut instances = Vec::new();
        // (shader, spritesheet, instances) of each draw call.
        let mut batches: Vec<(u64, u64, std::ops::Range<u32>)> = Vec::new();

        for cmd in commands {
            match cmd {
                &RenderCommand::ClearColor { r, g, b } => {
                    self.clear_color = rgb_to_color((r, g, b));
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
                } => {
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

                    let idx = instances.len() as u32;
                    instances.push(SpriteInstance {
                        pos_size: [x, y, sheet.frame_width, sheet.frame_height],
                        uv_rect: [col * uv_w, row * uv_h, uv_w, uv_h],
                    });

                    push_instance(&mut batches, self.active_shader, spritesheet, idx);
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
                    if let Some(sheet_id) = self.fonts.remove(id) {
                        if sheet_id != BUILTIN_FONT_SHEET_ID {
                            self.spritesheets.remove(&sheet_id);
                        }
                    }
                }
                RenderCommand::DisplayText {
                    font,
                    text,
                    x,
                    y,
                    size,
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
                    let glyph_size = (*size).max(1.0);

                    let mut cursor_x = *x;
                    let mut cursor_y = *y;
                    for ch in text.chars() {
                        if ch == '\n' {
                            cursor_x = *x;
                            cursor_y += glyph_size * 1.2;
                            continue;
                        }
                        if let Some(frame) = ascii_to_glyph_frame(ch) {
                            let col = (frame % sheet.columns) as f32;
                            let row = (frame / sheet.columns) as f32;
                            let idx = instances.len() as u32;
                            instances.push(SpriteInstance {
                                pos_size: [cursor_x, cursor_y, glyph_size, glyph_size],
                                uv_rect: [col * uv_w, row * uv_h, uv_w, uv_h],
                            });

                            push_instance(&mut batches, self.active_shader, sheet_id, idx);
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
            }
        }

        if instances.len() > self.instance_capacity {
            self.instance_capacity = instances.len().next_power_of_two();
            self.instance_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("sprite_instance_buffer"),
                size: (self.instance_capacity * std::mem::size_of::<SpriteInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }

        if !instances.is_empty() {
            self.queue.write_buffer(
                &self.instance_buffer,
                0,
                bytemuck::cast_slice(&instances),
            );
        }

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

        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("apica_render_encoder"),
            });

        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("apica_main_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(self.clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if !batches.is_empty() {
                rpass.set_bind_group(0, &self.screen_bind_group, &[]);
                rpass.set_vertex_buffer(0, self.instance_buffer.slice(..));

                let mut bound_shader = None;
                for (shader, sheet_id, range) in batches {
                    let Some(sheet) = self.spritesheets.get(&sheet_id) else {
                        continue;
                    };
                    if bound_shader != Some(shader) {
                        // An unknown (unloaded or failed) shader draws with the built-in one.
                        rpass.set_pipeline(self.pipeline_for(shader));
                        bound_shader = Some(shader);
                    }
                    rpass.set_bind_group(1, &sheet.bind_group, &[]);
                    rpass.draw(0..4, range);
                }
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        drop(view);
        self.queue.present(output);
        errors
    }
}

/// Lines added before an application shader (the prelude and a line break).
fn prelude_line_count() -> usize {
    SHADER_PRELUDE.lines().count() + 1
}

/// Adds instance `idx` to the last draw call when it uses the same shader and
/// spritesheet, or starts a new one.
fn push_instance(
    batches: &mut Vec<(u64, u64, std::ops::Range<u32>)>,
    shader: u64,
    sheet: u64,
    idx: u32,
) {
    if let Some((last_shader, last_sheet, range)) = batches.last_mut() {
        if *last_shader == shader && *last_sheet == sheet && range.end == idx {
            range.end += 1;
            return;
        }
    }
    batches.push((shader, sheet, idx..idx + 1));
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

fn rgb_to_color((r, g, b): (u8, u8, u8)) -> wgpu::Color {
    wgpu::Color {
        r: f64::from(r) / 255.0,
        g: f64::from(g) / 255.0,
        b: f64::from(b) / 255.0,
        a: 1.0,
    }
}
