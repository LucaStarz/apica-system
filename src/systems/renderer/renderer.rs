use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;
use wgpu::SurfaceColorSpace;
use crate::systems::fonts::FontsSystem;
use crate::systems::renderer::draw_info::DrawInfo;
use crate::systems::renderer::screen_uniform::ScreenUniform2D;
use crate::systems::renderer::sprite_instance::SpriteInstance2D;
use crate::systems::renderer::vertex::Vertex2D;
use crate::systems::spritesheets::{DrawSprite, Spritesheet};

pub struct RendererSystem {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    sprite_pipeline: wgpu::RenderPipeline,

    screen_buffer: wgpu::Buffer,
    screen_bind_group: wgpu::BindGroup,

    texture_bind_group_layout: wgpu::BindGroupLayout,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,

    clear_color: wgpu::Color,
}


impl RendererSystem {
    pub async fn new(window: Arc<winit::window::Window>) -> Option<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            flags: Default::default(),
            memory_budget_thresholds: Default::default(),
            backend_options: Default::default(),
            display: None,
        });

        let surface = match instance.create_surface(window.clone()) {
            Ok(surface) => surface,
            Err(_) => return None,
        };

        let adapter = match instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }).await {
            Ok(adapter) => adapter,
            Err(_) => return None,
        };

        let (device, queue) = match adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Apica Renderer Service"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }).await {
            Ok(result) => result,
            Err(_) => return None,
        };

        let size = window.inner_size();
        let surface_caps = surface.get_capabilities(&adapter);

        let format = surface_caps.formats.iter().copied()
            .find(|format| format.is_srgb()).unwrap_or(surface_caps.formats[0]);

        let present_mode = surface_caps.present_modes.iter().copied()
            .find(|mode| *mode == wgpu::PresentMode::Fifo).unwrap_or(surface_caps.present_modes[0]);

        let alpha_mode = surface_caps.alpha_modes[0];

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            color_space: SurfaceColorSpace::Srgb,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let screen_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Screen Bind Group Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(size_of::<ScreenUniform2D>() as u64),
                },
                count: None,
            }],
        });

        let screen_uniform = ScreenUniform2D {
            size: [
                config.width as f32,
                config.height as f32,
            ],
        };

        let screen_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Screen Uniform Buffer"),
            contents: bytemuck::bytes_of(&screen_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let screen_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Screen Bind Group"),
            layout: &screen_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen_buffer.as_entire_binding(),
            }],
        });

        let texture_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Sprite Texture Bind Group Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float {
                            filterable:
                            true,
                        },
                    },
                    count: None,
                },

                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(
                        wgpu::SamplerBindingType::Filtering
                    ),
                    count: None,
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Sprite Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../../utils/builtin_shader.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Sprite Pipeline Layout"),
            bind_group_layouts: &[
                Some(&screen_bind_group_layout),
                Some(&texture_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let sprite_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Sprite Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module:
                &shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    Some(Vertex2D::layout()),
                    Some(SpriteInstance2D::layout()),
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module:
                &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let vertices = [
            Vertex2D {
                position: [0.0, 0.0],
                uv: [0.0, 0.0],
            },
            Vertex2D {
                position: [1.0, 0.0],
                uv: [1.0, 0.0],
            },
            Vertex2D {
                position: [1.0, 1.0],
                uv: [1.0, 1.0],
            },
            Vertex2D {
                position: [0.0, 1.0],
                uv: [0.0, 1.0],
            },
        ];

        let indices: [u16; 6] = [
            0, 1, 2,
            2, 3, 0,
        ];

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sprite Vertex Buffer"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sprite Index Buffer"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });

        Some(RendererSystem {
            surface,
            device,
            queue,
            config,
            sprite_pipeline,

            screen_buffer,
            screen_bind_group,

            texture_bind_group_layout,
            vertex_buffer,
            index_buffer,

            clear_color: wgpu::Color::BLACK,
        })
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    pub fn config(&self) -> &wgpu::SurfaceConfiguration {
        &self.config
    }

    pub fn surface(&self) -> &wgpu::Surface<'_> {
        &self.surface
    }

    pub fn surface_format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    pub fn resize(&mut self, width: u32, height: u32, ) {
        if width == 0 || height == 0 { return; }

        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);

        let screen_uniform = ScreenUniform2D {
            size: [
                width as f32,
                height as f32,
            ],
        };

        self.queue.write_buffer(
            &self.screen_buffer,
            0,
            bytemuck::bytes_of(&screen_uniform),
        );
    }

    pub fn set_clear_color(&mut self, color: wgpu::Color) {
        self.clear_color = color;
    }

    pub fn draw_sprites(&mut self, draw_info: &mut DrawInfo, spritesheets: &HashMap<String, Spritesheet>, sprites: Vec<DrawSprite>) {
        {
            let mut render_pass = draw_info.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Sprite Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &draw_info.view,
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
                ..Default::default()
            });

            render_pass.set_pipeline(&self.sprite_pipeline);
            render_pass.set_bind_group(0, &self.screen_bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            render_pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint16);

            let mut start = 0;
            while start < sprites.len() {
                let spritesheet_name = &sprites[start].spritesheet;

                let mut end = start + 1;
                while end < sprites.len() && sprites[end].spritesheet == *spritesheet_name {
                    end += 1;
                }

                let spritesheet = match spritesheets.get(spritesheet_name) {
                    Some(sheet) => sheet,
                    None => {
                        start = end;
                        continue;
                    }
                };

                let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Sprite Texture Bind Group"),
                    layout: &self.texture_bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&spritesheet.view),
                        },

                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(&spritesheet.sampler),
                        },
                    ],
                });

                render_pass.set_bind_group(1, &bind_group, &[]);

                let mut instances = Vec::with_capacity(end - start);
                for sprite in &sprites[start..end] {
                    let frame_count = spritesheet.columns * spritesheet.rows;
                    if frame_count == 0 { continue; }
                    if sprite.frame >= frame_count { continue; }

                    let column = sprite.frame % spritesheet.columns;
                    let row = sprite.frame / spritesheet.columns;

                    let u0 = (column * spritesheet.sprite_width) as f32 / spritesheet.width as f32;
                    let v0 = (row * spritesheet.sprite_height) as f32 / spritesheet.height as f32;

                    let u1 = ((column + 1) * spritesheet.sprite_width) as f32 / spritesheet.width as f32;
                    let v1 = ((row + 1) * spritesheet.sprite_height) as f32 / spritesheet.height as f32;

                    instances.push(SpriteInstance2D {
                        position: [sprite.x, sprite.y],
                        size: [sprite.width, sprite.height],
                        uv_min: [u0, v0],
                        uv_max: [u1, v1],
                    });
                }

                if !instances.is_empty() {
                    let instance_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Sprite Instance Buffer"),
                        contents: bytemuck::cast_slice(&instances),
                        usage: wgpu::BufferUsages::VERTEX, }
                    );

                    render_pass.set_vertex_buffer(1, instance_buffer.slice(..));
                    render_pass.draw_indexed(0..6, 0, 0..instances.len() as u32);
                }

                start = end;
            }
        }
    }

    pub fn draw_texts(&mut self, draw_info: &mut DrawInfo, fonts: &mut FontsSystem) {
        if !fonts.prepare(self) { return; }

        let mut render_pass = draw_info.encoder.begin_render_pass(
            &wgpu::RenderPassDescriptor {
                label: Some("Text Render Pass"),
                color_attachments: &[Some(
                    wgpu::RenderPassColorAttachment {
                        view: &draw_info.view,
                        depth_slice: None,
                        resolve_target: None,

                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    },
                )],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                ..Default::default()
            }
        );

        fonts.render(&mut render_pass);
    }

    pub fn submit(&self, draw_info: DrawInfo) {
        self.queue.submit(Some(draw_info.encoder.finish()));
        self.queue.present(draw_info.output);
    }
}