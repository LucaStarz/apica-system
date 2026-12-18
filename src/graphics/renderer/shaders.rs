//! The shaders, their parameters and the pipelines.

use std::collections::HashMap;
use apica_common::constants::graphics::blend_mode::{ALL_BLEND_MODES, ApicaBlendMode};
use apica_common::constants::graphics::shader_params::{SHADER_COLOR_COUNT, SHADER_FLOAT_COUNT};
use bytemuck::{Pod, Zeroable};
use crate::host::window::logical_viewport;
use super::GpuRenderer;
use super::instances::{ShapeInstance, SpriteInstance};

pub(super) const SHADER_PRELUDE: &str = include_str!("../shaders/prelude.wgsl");
pub(super) const BUILTIN_SHADER: &str = include_str!("../shaders/builtin.wgsl");
pub(super) const SHAPE_SHADER: &str = include_str!("../shaders/shape.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct ScreenUniform {
    pub(super) resolution: [f32; 2],
    pub(super) scale: [f32; 2],
    pub(super) offset: [f32; 2],
    pub(super) time: f32,
    pub(super) _pad: f32,
}

/// Parameters of a shader (`APICA::SetShaderFloat`, `APICA::SetShaderColor`): see
/// `ShaderParams` in `prelude.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(super) struct ShaderParams {
    pub(super) floats: [f32; SHADER_FLOAT_COUNT as usize],
    pub(super) colors: [[f32; 4]; SHADER_COLOR_COUNT as usize],
}

/// The parameters of the shaders, and the values the draws of the current frame use.
pub(super) struct ParamSnapshots {
    current: HashMap<u64, ShaderParams>,
    /// Values read by the draws of the frame; the first one is all zeros.
    pub(super) used: Vec<ShaderParams>,
    /// Index in `used` of the current values of a shader, once a draw used them.
    indices: HashMap<u64, u32>,
}

impl ParamSnapshots {
    pub(super) fn new() -> Self {
        Self { current: HashMap::new(), used: vec![ShaderParams::zeroed()], indices: HashMap::new() }
    }

    pub(super) fn begin_frame(&mut self) {
        self.used.truncate(1);
        self.indices.clear();
    }

    /// Parameters of `shader`, to change them for the next draws.
    pub(super) fn change(&mut self, shader: u64) -> &mut ShaderParams {
        self.indices.remove(&shader);
        self.current.entry(shader).or_insert_with(ShaderParams::zeroed)
    }

    pub(super) fn forget(&mut self, shader: u64) {
        self.current.remove(&shader);
        self.indices.remove(&shader);
    }

    /// Index in `used` of the parameters a draw with `shader` reads now.
    pub(super) fn index_for(&mut self, shader: u64) -> u32 {
        let Some(params) = self.current.get(&shader) else {
            return 0;
        };
        *self.indices.entry(shader).or_insert_with(|| {
            self.used.push(*params);
            self.used.len() as u32 - 1
        })
    }
}

/// Uniform buffer holding `ParamSnapshots::used`, each value at a multiple of `stride`.
pub(super) struct ParamBuffer {
    pub(super) layout: wgpu::BindGroupLayout,
    pub(super) buffer: wgpu::Buffer,
    pub(super) bind_group: wgpu::BindGroup,
    pub(super) capacity: usize,
    pub(super) stride: u32,
}

impl ParamBuffer {
    pub(super) fn new(device: &wgpu::Device) -> Self {
        let size = std::mem::size_of::<ShaderParams>() as u32;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shader_params_bind_group_layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: wgpu::BufferSize::new(u64::from(size)),
                },
                count: None,
            }],
        });
        let stride = size.next_multiple_of(device.limits().min_uniform_buffer_offset_alignment);
        let capacity = 16;
        let (buffer, bind_group) = Self::allocate(device, &layout, stride, capacity);
        Self { layout, buffer, bind_group, capacity, stride }
    }

    fn allocate(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        stride: u32,
        capacity: usize,
    ) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("shader_params_buffer"),
            size: u64::from(stride) * capacity as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shader_params_bind_group"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(std::mem::size_of::<ShaderParams>() as u64),
                }),
            }],
        });
        (buffer, bind_group)
    }

    pub(super) fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, params: &[ShaderParams]) {
        if params.len() > self.capacity {
            self.capacity = params.len().next_power_of_two();
            (self.buffer, self.bind_group) = Self::allocate(device, &self.layout, self.stride, self.capacity);
        }
        let mut bytes = vec![0; params.len() * self.stride as usize];
        for (slot, params) in bytes.chunks_mut(self.stride as usize).zip(params) {
            let params = bytemuck::bytes_of(params);
            slot[..params.len()].copy_from_slice(params);
        }
        queue.write_buffer(&self.buffer, 0, &bytes);
    }
}

/// A pipeline for each blend mode, in the order of `ALL_BLEND_MODES`.
pub(super) struct BlendedPipelines(pub(super) Vec<wgpu::RenderPipeline>);

impl BlendedPipelines {
    pub(super) fn new(create: impl Fn(wgpu::BlendState) -> wgpu::RenderPipeline) -> Self {
        Self(ALL_BLEND_MODES.iter().map(|mode| create(blend_state(*mode))).collect())
    }

    pub(super) fn get(&self, mode: ApicaBlendMode) -> &wgpu::RenderPipeline {
        &self.0[ALL_BLEND_MODES.iter().position(|m| *m == mode).unwrap_or(0)]
    }
}

/// The colours drawn are not multiplied by their alpha: the blending does it.
fn blend_state(mode: ApicaBlendMode) -> wgpu::BlendState {
    use wgpu::{BlendComponent, BlendFactor, BlendOperation};
    let light = |operation| BlendComponent {
        src_factor: BlendFactor::SrcAlpha,
        dst_factor: BlendFactor::One,
        operation,
    };
    match mode {
        ApicaBlendMode::Alpha => wgpu::BlendState::ALPHA_BLENDING,
        // The alpha grows like with `Alpha`, so that a light shows on a transparent canvas.
        ApicaBlendMode::Additive => {
            wgpu::BlendState { color: light(BlendOperation::Add), ..wgpu::BlendState::ALPHA_BLENDING }
        }
        // The alpha does not change: there is nothing to remove from a transparent canvas.
        ApicaBlendMode::Subtract => wgpu::BlendState {
            color: light(BlendOperation::ReverseSubtract),
            alpha: BlendComponent {
                src_factor: BlendFactor::Zero,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
        },
        // `src * dst` where the draw is opaque, `dst` where it is transparent.
        ApicaBlendMode::Multiply => wgpu::BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::Dst,
                dst_factor: BlendFactor::OneMinusSrcAlpha,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::Zero,
                dst_factor: BlendFactor::One,
                operation: BlendOperation::Add,
            },
        },
    }
}

impl GpuRenderer {
    pub(super) fn update_screen_uniform(&mut self) {
        let win_size = (self.config.width, self.config.height);
        let (sx, sy, ox, oy) = logical_viewport(win_size, self.logical_size, self.scaling_mode);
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

    /// Compiles an application shader. A stage without source uses the built-in one.
    /// On failure (invalid WGSL, missing entry point, incompatible interface), the
    /// shader is not registered and the reason is returned.
    pub(super) fn load_shader(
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
        let pipeline = BlendedPipelines::new(|blend| {
            create_pipeline(
                &self.device,
                &self.pipeline_layout,
                (self.format, blend),
                vertex_module.as_ref().unwrap_or(&self.builtin_module),
                fragment_module.as_ref().unwrap_or(&self.builtin_module),
                "apica_app_pipeline",
            )
        });
        if let Some(err) = pollster::block_on(scope.pop()) {
            return Err(err.to_string());
        }
        self.shader_pipelines.insert(id, pipeline);
        Ok(())
    }

    pub(super) fn pipeline_for(&self, shader: u64, blend: ApicaBlendMode) -> &wgpu::RenderPipeline {
        self.shader_pipelines.get(&shader).unwrap_or(&self.pipeline).get(blend)
    }
}

/// Lines added before an application shader (the prelude and a line break).
pub(super) fn prelude_line_count() -> usize {
    SHADER_PRELUDE.lines().count() + 1
}

pub(super) fn create_shape_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    (format, blend): (wgpu::TextureFormat, wgpu::BlendState),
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
                blend: Some(blend),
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

pub(super) fn create_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    (format, blend): (wgpu::TextureFormat, wgpu::BlendState),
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
                    wgpu::VertexAttribute {
                        offset: 64,
                        shader_location: 4,
                        format: wgpu::VertexFormat::Unorm16x4,
                    },
                    wgpu::VertexAttribute {
                        offset: 72,
                        shader_location: 5,
                        format: wgpu::VertexFormat::Unorm16x4,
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
                blend: Some(blend),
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
