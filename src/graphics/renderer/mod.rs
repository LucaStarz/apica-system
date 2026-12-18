mod colors;
mod frame;
mod instances;
mod shaders;
mod textures;

use crate::graphics::fonts::font_atlas::{
    BUILTIN_FONT_HEIGHT, BUILTIN_FONT_ROWS, FONT_ATLAS_COLS, FONT_ATLAS_WIDTH,
    generate_builtin_font_rgba,
};
use crate::graphics::fonts::glyph_cache::GlyphCache;
use crate::host::types::{BUILTIN_SHADER_ID, DEFAULT_CLEAR_COLOR};
use crate::host::render::images::Picture;
use crate::host::window::logical_viewport;
use crate::host::{Camera, Rgba};
use apica_common::constants::enums::ApicaScalingMode;
use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use winit::window::Window;
use colors::rgb_to_color;
use instances::{InstanceBuffer, ShapeInstance, SpriteInstance};
use shaders::{
    BUILTIN_SHADER, BlendedPipelines, ParamBuffer, ParamSnapshots, SHADER_PRELUDE, SHAPE_SHADER,
    ScreenUniform, create_pipeline, create_shape_pipeline,
};
use textures::{BUILTIN_FONT_SHEET_ID, GpuCanvas, GpuFont, GpuSpritesheet};

pub struct GpuRenderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    format: wgpu::TextureFormat,
    pipeline_layout: wgpu::PipelineLayout,
    builtin_module: wgpu::ShaderModule,
    /// Built-in pipeline (`BUILTIN_SHADER_ID`).
    pipeline: BlendedPipelines,
    /// Pipelines of the shaders loaded by applications.
    shader_pipelines: HashMap<u64, BlendedPipelines>,
    active_shader: u64,
    start_instant: Instant,
    screen_buffer: wgpu::Buffer,
    screen_bind_group: wgpu::BindGroup,
    screen_bind_group_layout: wgpu::BindGroupLayout,
    canvases: HashMap<u64, GpuCanvas>,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: ParamSnapshots,
    param_buffer: ParamBuffer,
    instance_buffer: InstanceBuffer,
    shape_pipeline: BlendedPipelines,
    shape_buffer: InstanceBuffer,
    spritesheets: HashMap<u64, GpuSpritesheet>,
    fonts: HashMap<u64, GpuFont>,
    glyphs: GlyphCache,
    /// Textures of the glyph pages, which are drawn like spritesheets.
    glyph_pages: HashMap<u64, wgpu::Texture>,
    /// Smooth sampler of the glyph pages.
    glyph_sampler: wgpu::Sampler,
    logical_size: (u32, u32),
    clear_color: wgpu::Color,
    /// Camera of the next draws, set by `RenderCommand::SetCamera`.
    camera: Camera,
    /// Move of the screen set by `RenderCommand::SetShake`, added to the camera.
    shake: (f64, f64),
    /// Blend mode of the next draws, set by `RenderCommand::SetBlendMode`.
    blend_mode: ApicaBlendMode,
    /// Multiplies the colour of every draw, set by `RenderCommand::SetGlobalTint`.
    global_tint: Rgba,
    /// How the logical area fills the window.
    scaling_mode: ApicaScalingMode,
    /// Pixels of the canvases read for `RenderCommand::ReadCanvas`, until taken.
    canvas_reads: Vec<(u64, Picture)>,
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

        let (sx, sy, ox, oy) = logical_viewport((width, height), initial_logical_size, ApicaScalingMode::Fit);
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

        let glyph_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("apica_glyph_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let param_buffer = ParamBuffer::new(&device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("apica_pipeline_layout"),
            bind_group_layouts: &[
                Some(&screen_bind_group_layout),
                Some(&texture_bind_group_layout),
                Some(&param_buffer.layout),
            ],
            immediate_size: 0,
        });

        let pipeline = BlendedPipelines::new(|blend| {
            create_pipeline(
                &device,
                &pipeline_layout,
                (format, blend),
                &builtin_module,
                &builtin_module,
                "apica_2d_pipeline",
            )
        });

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
        let shape_pipeline = BlendedPipelines::new(|blend| {
            create_shape_pipeline(&device, &shape_layout, (format, blend), &shape_module)
        });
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
            params: ParamSnapshots::new(),
            param_buffer,
            instance_buffer,
            shape_pipeline,
            shape_buffer,
            spritesheets: HashMap::new(),
            fonts: HashMap::new(),
            glyphs: GlyphCache::default(),
            glyph_pages: HashMap::new(),
            glyph_sampler,
            logical_size: initial_logical_size,
            clear_color: rgb_to_color(DEFAULT_CLEAR_COLOR, format.is_srgb()),
            camera: Camera::IDENTITY,
            shake: (0.0, 0.0),
            blend_mode: ApicaBlendMode::default(),
            global_tint: crate::host::types::NO_TINT,
            scaling_mode: ApicaScalingMode::Fit,
            canvas_reads: Vec::new(),
        };

        let font_rgba = generate_builtin_font_rgba();
        renderer.upload_rgba_sheet(
            BUILTIN_FONT_SHEET_ID,
            &font_rgba,
            FONT_ATLAS_WIDTH,
            BUILTIN_FONT_HEIGHT,
            FONT_ATLAS_COLS,
            BUILTIN_FONT_ROWS,
        );

        Ok(renderer)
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

    pub fn set_scaling_mode(&mut self, mode: ApicaScalingMode) {
        if self.scaling_mode != mode {
            self.scaling_mode = mode;
            self.update_screen_uniform();
        }
    }

    /// Waits for the screen between two frames (`true`), or shows them at once.
    pub fn set_vsync(&mut self, vsync: bool) {
        let mode = if vsync {
            wgpu::PresentMode::Fifo
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        if self.config.present_mode != mode {
            self.config.present_mode = mode;
            self.surface.configure(&self.device, &self.config);
        }
    }
}

#[cfg(test)]
mod tests;
