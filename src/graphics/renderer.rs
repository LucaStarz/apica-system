use crate::host::text;
use crate::graphics::font_atlas::{
    BUILTIN_FONT_HEIGHT, BUILTIN_FONT_ROWS, FONT_ATLAS_COLS, FONT_ATLAS_ROWS, FONT_ATLAS_WIDTH,
    generate_builtin_font_rgba, glyph_frame,
};
use crate::graphics::glyph_cache::{CachedGlyph, GlyphCache, PAGE_SIZE, raster_size};
use crate::host::font::VectorFont;
use crate::host::types::{BUILTIN_SHADER_ID, Clip, DEFAULT_CLEAR_COLOR, Gradient};
use crate::host::effects::multiply;
use crate::host::images::Picture;
use crate::host::window::logical_viewport;
use crate::host::{Camera, RenderCommand, Rgba, Shape, ShapeKind};
use apica_common::constants::enums::ApicaScalingMode;
use apica_common::constants::blend_mode::{ALL_BLEND_MODES, ApicaBlendMode};
use apica_common::constants::shader_params::{SHADER_COLOR_COUNT, SHADER_FLOAT_COUNT};
use bytemuck::{Pod, Zeroable};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use winit::window::Window;

const BUILTIN_FONT_SHEET_ID: u64 = 0;

/// Marks the ids of the sheets that are not those of an application: the image of a font,
/// and a page of glyphs.
const FONT_SHEET_FLAG: u64 = 1 << 63;
const GLYPH_PAGE_FLAG: u64 = 1 << 62;

/// Logical pixels the tiles of a map overlap by when the camera is turned.
const SEAM: f32 = 0.02;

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
    /// Corners of a triangle drawn in place of the quad, as fractions of `pos_size` (unorm):
    /// a and b, then c and 1 to draw the triangle (see `InstanceInput`).
    triangle_ab: [u16; 4],
    triangle_c: [u16; 4],
}

impl SpriteInstance {
    /// An untinted sprite turned by `angle` radians.
    fn turned(pos_size: [f32; 4], uv_rect: [f32; 4], angle: f64) -> Self {
        Self {
            pos_size,
            uv_rect,
            params: [angle as f32, 0.0, 0.0, 0.0],
            fade: [0.0; 4],
            triangle_ab: [0; 4],
            triangle_c: [0; 4],
        }
    }

    /// The triangle of `corners` (fractions of `pos_size`) in place of the quad.
    fn triangle(pos_size: [f32; 4], uv_rect: [f32; 4], angle: f64, corners: [[f32; 2]; 3]) -> Self {
        let unorm = |v: f32| (v.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16;
        let [a, b, c] = corners;
        Self {
            triangle_ab: [unorm(a[0]), unorm(a[1]), unorm(b[0]), unorm(b[1])],
            triangle_c: [unorm(c[0]), unorm(c[1]), u16::MAX, 0],
            ..Self::turned(pos_size, uv_rect, angle)
        }
    }
}

/// Parameters of a shader (`APICA::SetShaderFloat`, `APICA::SetShaderColor`): see
/// `ShaderParams` in `shader_prelude.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
struct ShaderParams {
    floats: [f32; SHADER_FLOAT_COUNT as usize],
    colors: [[f32; 4]; SHADER_COLOR_COUNT as usize],
}

/// The parameters of the shaders, and the values the draws of the current frame use.
struct ParamSnapshots {
    current: HashMap<u64, ShaderParams>,
    /// Values read by the draws of the frame; the first one is all zeros.
    used: Vec<ShaderParams>,
    /// Index in `used` of the current values of a shader, once a draw used them.
    indices: HashMap<u64, u32>,
}

impl ParamSnapshots {
    fn new() -> Self {
        Self { current: HashMap::new(), used: vec![ShaderParams::zeroed()], indices: HashMap::new() }
    }

    fn begin_frame(&mut self) {
        self.used.truncate(1);
        self.indices.clear();
    }

    /// Parameters of `shader`, to change them for the next draws.
    fn change(&mut self, shader: u64) -> &mut ShaderParams {
        self.indices.remove(&shader);
        self.current.entry(shader).or_insert_with(ShaderParams::zeroed)
    }

    fn forget(&mut self, shader: u64) {
        self.current.remove(&shader);
        self.indices.remove(&shader);
    }

    /// Index in `used` of the parameters a draw with `shader` reads now.
    fn index_for(&mut self, shader: u64) -> u32 {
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
struct ParamBuffer {
    layout: wgpu::BindGroupLayout,
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    capacity: usize,
    stride: u32,
}

impl ParamBuffer {
    fn new(device: &wgpu::Device) -> Self {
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

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, params: &[ShaderParams]) {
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

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShapeInstance {
    rect: [f32; 4],
    color: [f32; 4],
    /// Kind, outlined (0 or 1), outline width, angle: see `shape_shader.wgsl`.
    params: [f32; 4],
    /// Corners of a triangle: a and b, then c, then the radius of a rectangle's corners
    /// and the inner edges of a polygon. A rectangle's gradient uses them too.
    corners_ab: [f32; 4],
    corner_c: [f32; 4],
}

/// What a draw call draws: instances sharing a pipeline and a texture.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Content {
    /// `params`: index of the parameters of the shader (see `ParamSnapshots`).
    Sprites { shader: u64, params: u32, sheet: u64, range: std::ops::Range<u32> },
    Shapes(std::ops::Range<u32>),
}

/// How a draw call is drawn, set by `SetBlendMode` and `SetClip`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct DrawState {
    blend: ApicaBlendMode,
    clip: Option<Clip>,
}

/// One draw call.
#[derive(Debug, Clone, PartialEq)]
struct Batch {
    content: Content,
    state: DrawState,
}

/// A pipeline for each blend mode, in the order of `ALL_BLEND_MODES`.
struct BlendedPipelines(Vec<wgpu::RenderPipeline>);

impl BlendedPipelines {
    fn new(create: impl Fn(wgpu::BlendState) -> wgpu::RenderPipeline) -> Self {
        Self(ALL_BLEND_MODES.iter().map(|mode| create(blend_state(*mode))).collect())
    }

    fn get(&self, mode: ApicaBlendMode) -> &wgpu::RenderPipeline {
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

/// How logical pixels map to the pixels of a target: `logical * scale + offset`, inside
/// `size`.
#[derive(Clone, Copy)]
struct TargetSpace {
    scale: (f32, f32),
    offset: (f32, f32),
    size: (u32, u32),
}

impl TargetSpace {
    /// `clip` as a scissor rectangle (x, y, width, height), `None` when it lets nothing
    /// through.
    fn scissor(&self, clip: Option<Clip>) -> Option<[u32; 4]> {
        let Some(clip) = clip else {
            return Some([0, 0, self.size.0, self.size.1]);
        };
        let edge = |v: f64, scale: f32, offset: f32, size: u32| {
            (v * f64::from(scale) + f64::from(offset)).round().clamp(0.0, f64::from(size)) as u32
        };
        let left = edge(clip.x, self.scale.0, self.offset.0, self.size.0);
        let right = edge(clip.x + clip.width, self.scale.0, self.offset.0, self.size.0);
        let top = edge(clip.y, self.scale.1, self.offset.1, self.size.1);
        let bottom = edge(clip.y + clip.height, self.scale.1, self.offset.1, self.size.1);
        (left < right && top < bottom).then(|| [left, top, right - left, bottom - top])
    }
}

/// Cells of a tilemap row (or column) to draw: those of `count` cells of size `tile`,
/// the first one starting at `origin`, that may show between 0 and `visible`, all on the
/// same axis. One more cell is kept on each side, for the vertex shaders that move
/// sprites a little.
fn visible_cells(origin: f64, tile: f64, count: u32, (from, to): (f64, f64)) -> std::ops::Range<u32> {
    if !(tile > 0.0 && tile.is_finite() && origin.is_finite()) {
        return 0..0;
    }
    // Conversions to integers saturate.
    let first = (((from - origin) / tile).floor() - 1.0) as u32;
    let end = (((to - origin) / tile).ceil() + 1.0) as u32;
    first.min(count)..end.min(count)
}

/// The part `source` (x, y, width, height in pixels) of an `image` drawn in the box
/// `dest`, cut to the image: its UV rectangle and its box, `None` when nothing is left.
fn cut_region(
    [sx, sy, sw, sh]: [f32; 4],
    [x, y, w, h]: [f32; 4],
    (image_w, image_h): (f32, f32),
) -> Option<([f32; 4], [f32; 4])> {
    let (left, top) = (sx.max(0.0), sy.max(0.0));
    let (right, bottom) = ((sx + sw).min(image_w), (sy + sh).min(image_h));
    if !(left < right && top < bottom && [sx, sy, sw, sh, x, y, w, h].iter().all(|v| v.is_finite())) {
        return None;
    }
    let (scale_x, scale_y) = (w / sw, h / sh);
    Some((
        [left / image_w, top / image_h, (right - left) / image_w, (bottom - top) / image_h],
        [x + (left - sx) * scale_x, y + (top - sy) * scale_y, (right - left) * scale_x, (bottom - top) * scale_y],
    ))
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

/// Copy of the screen made while the frame is drawn, for `RenderCommand::Screenshot`.
struct ScreenCopy {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl ScreenCopy {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, (width, height): (u32, u32)) -> Self {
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
fn rgba_rows(data: &[u8], width: usize, row_bytes: usize, swapped: bool) -> Vec<u8> {
    data.chunks(row_bytes)
        .flat_map(|row| row[..4 * width].as_chunks::<4>().0)
        .flat_map(|&[a, b, c, d]| if swapped { [c, b, a, d] } else { [a, b, c, d] })
        .collect()
}

/// A canvas: a texture drawn on (`RenderCommand::SetTarget`), then drawn like the
/// one-frame spritesheet of the same id.
struct GpuCanvas {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    /// Screen uniform of the draws on the canvas: one logical pixel per texel.
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

struct GpuSpritesheet {
    bind_group: wgpu::BindGroup,
    /// What `bind_group` samples, kept to sample it otherwise (`SetTextureFilter`).
    view: wgpu::TextureView,
    /// Sampled smoothly rather than with sharp pixels.
    smooth: bool,
    frame_width: f32,
    frame_height: f32,
    columns: u64,
    rows: u64,
}

/// How the text of a font is drawn.
enum GpuFont {
    /// Square glyphs, from the grid of this sheet.
    Grid(u64),
    Vector(VectorFont),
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

    fn update_screen_uniform(&mut self) {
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

    fn pipeline_for(&self, shader: u64, blend: ApicaBlendMode) -> &wgpu::RenderPipeline {
        self.shader_pipelines.get(&shader).unwrap_or(&self.pipeline).get(blend)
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
    fn texture_bind_group(&self, view: &wgpu::TextureView, sampler: &wgpu::Sampler) -> wgpu::BindGroup {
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

    /// The glyphs of `text` drawn on `target` with the font `font_id`, each with its sheet.
    fn text_sprites(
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

    /// The camera with the shake of the screen.
    fn view(&self) -> Camera {
        self.camera.shifted(self.shake)
    }

    /// Applies `commands` and draws the frame. Returns the errors to report to the
    /// current application (shaders that failed to compile, screenshots not saved).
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
        let mut clip: Option<Clip> = None;
        let srgb = self.format.is_srgb();
        let mut screenshots: Vec<&PathBuf> = Vec::new();
        let mut saved_canvases: Vec<(u64, &PathBuf)> = Vec::new();
        let mut read_canvases: Vec<u64> = Vec::new();
        self.params.begin_frame();
        for page in self.glyphs.begin_frame() {
            self.glyph_pages.remove(&page);
            self.spritesheets.remove(&(GLYPH_PAGE_FLAG | page));
        }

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
                    // A mirrored frame is read from its other side.
                    let (u, uv_w) = if flip_x { (col * uv_w + uv_w, -uv_w) } else { (col * uv_w, uv_w) };
                    let (v, uv_h) = if flip_y { (row * uv_h + uv_h, -uv_h) } else { (row * uv_h, uv_h) };

                    let idx = instances.len() as u32;
                    instances.push(SpriteInstance {
                        pos_size: view.box_to_screen([x, y, width, height].map(f64::from)),
                        uv_rect: [u, v, uv_w, uv_h],
                        params: [angle - view.angle as f32, 0.0, 0.0, 0.0],
                        fade: tint_fade(multiply(tint, self.global_tint)),
                        triangle_ab: [0; 4],
                        triangle_c: [0; 4],
                    });

                    let state = DrawState { blend: self.blend_mode, clip };
                    let shader = (self.active_shader, self.params.index_for(self.active_shader));
                    push_sprite(&mut batches, state, shader, spritesheet, idx);
                }
                RenderCommand::DrawTilemap { spritesheet, tiles, columns, x, y, tile_width, tile_height } => {
                    if target == Some(*spritesheet) {
                        continue;
                    }
                    let Some(sheet) = self.spritesheets.get(spritesheet) else {
                        continue;
                    };
                    let view = self.view_for(target);
                    let (mut visible_x, mut visible_y) = self.visible_area(target);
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
                    let state = DrawState { blend: self.blend_mode, clip };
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
                            let idx = instances.len() as u32;
                            let mut drawn = [x0, y0, x1 - x0, y1 - y0];
                            if is_turned {
                                let [x, y, w, h] = view.box_to_screen(drawn.map(f64::from));
                                // Slightly larger: turned edges do not meet exactly.
                                drawn = [x - SEAM / 2.0, y - SEAM / 2.0, w + SEAM, h + SEAM];
                            }
                            instances.push(SpriteInstance { fade, ..SpriteInstance::turned(drawn, [u, v, uv_w, uv_h], -view.angle) });
                            push_sprite(&mut batches, state, shader, *spritesheet, idx);
                        }
                    }
                }
                &RenderCommand::DrawSpriteRegion { spritesheet, source, x, y, size } => {
                    if target == Some(spritesheet) {
                        continue;
                    }
                    let Some(sheet) = self.spritesheets.get(&spritesheet) else {
                        continue;
                    };
                    let image = (sheet.frame_width * sheet.columns as f32, sheet.frame_height * sheet.rows as f32);
                    let Some((uv_rect, [x, y, width, height])) = cut_region(source, [x, y, size.0, size.1], image)
                    else {
                        continue;
                    };
                    let view = self.view_for(target);
                    let idx = instances.len() as u32;
                    let drawn = view.box_to_screen([x, y, width, height].map(f64::from));
                    let fade = tint_fade(self.global_tint);
                    instances.push(SpriteInstance { fade, ..SpriteInstance::turned(drawn, uv_rect, -view.angle) });
                    let state = DrawState { blend: self.blend_mode, clip };
                    let shader = (self.active_shader, self.params.index_for(self.active_shader));
                    push_sprite(&mut batches, state, shader, spritesheet, idx);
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
                    let state = DrawState { blend: self.blend_mode, clip };
                    let shader = (self.active_shader, self.params.index_for(self.active_shader));
                    let position = (f64::from(*x), f64::from(*y));
                    let origin = self.view_for(target).to_screen(position.0, position.1);
                    for (sheet, sprite) in self.text_sprites(target, *font, text, position, f64::from(*size)) {
                        let idx = instances.len() as u32;
                        let sprite = if *angle == 0.0 { sprite } else { turned_around(sprite, origin, *angle) };
                        instances.push(SpriteInstance { fade, ..sprite });
                        push_sprite(&mut batches, state, shader, sheet, idx);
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
                    let (dx, dy) = if target.is_some() { (0.0, 0.0) } else { self.shake };
                    clip = next.map(|c| Clip { x: c.x + dx, y: c.y + dy, ..c });
                }
                &RenderCommand::SetShake { x, y } => {
                    self.shake = (f64::from(x), f64::from(y));
                }
                RenderCommand::DrawShape(shape) => {
                    let shape = tinted_shape(*shape, self.global_tint);
                    if let Some(instance) = shape_instance(&shape.through(&self.view_for(target)), srgb) {
                        let idx = shapes.len() as u32;
                        shapes.push(instance);
                        push_shape(&mut batches, DrawState { blend: self.blend_mode, clip }, idx);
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
                    // The host gives the clip of the screen again after a canvas.
                    clip = None;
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
                RenderCommand::Screenshot { full_path } => screenshots.push(full_path),
                &RenderCommand::SetGlobalTint(tint) => {
                    self.global_tint = tint;
                }
                RenderCommand::LoadImage { id, width, height, pixels } => {
                    // New pixels of the image drawn on: what was drawn before goes first.
                    passes.push(Pass { target, clear: clear.take(), batches: std::mem::take(&mut batches) });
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
                RenderCommand::DrawTexturedTriangles { spritesheet, frame, triangles, bounds, tint } => {
                    if target == Some(*spritesheet) {
                        continue;
                    }
                    let Some(sheet) = self.spritesheets.get(spritesheet) else {
                        continue;
                    };
                    if *frame >= sheet.columns.saturating_mul(sheet.rows) || bounds[2] <= 0.0 || bounds[3] <= 0.0 {
                        continue;
                    }
                    let (uv_w, uv_h) = (1.0 / sheet.columns as f32, 1.0 / sheet.rows as f32);
                    let (u, v) = ((frame % sheet.columns) as f32 * uv_w, (frame / sheet.columns) as f32 * uv_h);
                    let view = self.view_for(target);
                    let fade = tint_fade(multiply(*tint, self.global_tint));
                    let state = DrawState { blend: self.blend_mode, clip };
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
                        let idx = instances.len() as u32;
                        instances.push(SpriteInstance { fade, ..SpriteInstance::triangle(drawn, uv_rect, -view.angle, fractions) });
                        push_sprite(&mut batches, state, shader, *spritesheet, idx);
                    }
                }
                RenderCommand::SaveCanvas { id, full_path } => saved_canvases.push((*id, full_path)),
                &RenderCommand::ReadCanvas { id } => read_canvases.push(id),
            }
        }
        passes.push(Pass { target, clear, batches });

        self.instance_buffer.upload(&self.device, &self.queue, &instances);
        self.shape_buffer.upload(&self.device, &self.queue, &shapes);
        self.param_buffer.upload(&self.device, &self.queue, &self.params.used);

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

    /// The pixels of the canvases read since the last call.
    pub fn take_canvas_reads(&mut self) -> Vec<(u64, Picture)> {
        std::mem::take(&mut self.canvas_reads)
    }

    /// The pixels of the canvas `id`, as straight RGBA colours like the application wrote them.
    fn read_canvas(&self, id: u64) -> Result<Picture, String> {
        let canvas = self.canvases.get(&id).ok_or("the canvas no longer exists")?;
        let (width, height) = canvas.size;
        let data = read_texture(&self.device, &self.queue, &canvas.texture, [0, 0, width, height])?;
        // An sRGB texture keeps its colours encoded: as the application wrote them.
        Ok(Picture { width, height, pixels: data })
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

    /// Writes the pixels `area` of `copy` as the PNG file `path`.
    fn save_screenshot(&self, copy: &ScreenCopy, area: Option<[u32; 4]>, path: &Path) -> Result<(), String> {
        let area = area.ok_or("the window is too small")?;
        let pixels = copy.read(&self.device, &self.queue, area)?;
        image::save_buffer_with_format(path, &pixels, area[2], area[3], image::ColorType::Rgb8, image::ImageFormat::Png)
            .map_err(|e| e.to_string())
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

/// Where a glyph rasterized at `raster` pixels is drawn at `size`, its region included:
/// logical position and size, before the rotation of the view. `space`: scale and offset
/// of the physical pixels.
fn place_glyph(
    glyph: &CachedGlyph,
    raster: u32,
    origin: (f64, f64),
    size: f64,
    view: Camera,
    [scale, offset]: [(f64, f64); 2],
) -> [f32; 4] {
    let [_, _, width, height] = glyph.region.map(f64::from);
    let (left, top) = (f64::from(glyph.offset.0), f64::from(glyph.offset.1));
    let physical = size * view.zoom * scale.1;
    if view.angle == 0.0 && raster_size(physical) == raster && physical < f64::from(raster) + 1.0 {
        // A texel for each pixel: the text is sharp.
        let (x, y) = view.to_screen(origin.0, origin.1);
        let x = (x * scale.0 + offset.0).round() + left;
        let y = (y * scale.1 + offset.1).round() + top;
        return [(x - offset.0) / scale.0, (y - offset.1) / scale.1, width / scale.0, height / scale.1].map(|v| v as f32);
    }
    let texel = size / f64::from(raster);
    view.box_to_screen([origin.0 + left * texel, origin.1 + top * texel, width * texel, height * texel])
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

/// Lines added before an application shader (the prelude and a line break).
fn prelude_line_count() -> usize {
    SHADER_PRELUDE.lines().count() + 1
}

/// Adds sprite instance `idx` to the last draw call when it draws sprites with the
/// same shader (with its parameters), spritesheet and state, or starts a new one.
fn push_sprite(batches: &mut Vec<Batch>, state: DrawState, (shader, params): (u64, u32), sheet: u64, idx: u32) {
    if let Some(Batch {
        content: Content::Sprites { shader: last_shader, params: last_params, sheet: last_sheet, range },
        state: last_state,
    }) = batches.last_mut()
        && *last_state == state
        && (*last_shader, *last_params) == (shader, params)
        && *last_sheet == sheet
        && range.end == idx
    {
        range.end += 1;
        return;
    }
    batches.push(Batch { content: Content::Sprites { shader, params, sheet, range: idx..idx + 1 }, state });
}

/// `sprite` (on the screen) turned by `angle` radians around the point `origin` of the screen.
fn turned_around(sprite: SpriteInstance, origin: (f64, f64), angle: f32) -> SpriteInstance {
    let [x, y, width, height] = sprite.pos_size;
    let (sin, cos) = f64::from(angle).sin_cos();
    let centre = (f64::from(x + width / 2.0) - origin.0, f64::from(y + height / 2.0) - origin.1);
    let turned = (origin.0 + centre.0 * cos - centre.1 * sin, origin.1 + centre.0 * sin + centre.1 * cos);
    SpriteInstance {
        pos_size: [turned.0 as f32 - width / 2.0, turned.1 as f32 - height / 2.0, width, height],
        params: [sprite.params[0] + angle, sprite.params[1], sprite.params[2], sprite.params[3]],
        ..sprite
    }
}

/// `shape` with its colours multiplied by `tint`.
fn tinted_shape(shape: Shape, tint: Rgba) -> Shape {
    if tint == crate::host::types::NO_TINT {
        return shape;
    }
    Shape {
        color: multiply(shape.color, tint),
        gradient: shape.gradient.map(|gradient| Gradient { to: multiply(gradient.to, tint), ..gradient }),
        ..shape
    }
}

/// The rectangle around a triangle (x, y, width, height) and its corners as fractions of it;
/// `None` for a flat triangle.
fn triangle_box(corners: &[[f32; 2]; 3]) -> Option<([f32; 4], [[f32; 2]; 3])> {
    let (min_x, max_x) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
    let (min_y, max_y) = corners.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.min(p[1]), hi.max(p[1])));
    let (width, height) = (max_x - min_x, max_y - min_y);
    if !(width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()) {
        return None;
    }
    let fractions = corners.map(|[x, y]| [(x - min_x) / width, (y - min_y) / height]);
    Some(([min_x, min_y, width, height], fractions))
}

/// Adds shape instance `idx` to the last draw call when it draws shapes with the same
/// state, or starts a new one.
fn push_shape(batches: &mut Vec<Batch>, state: DrawState, idx: u32) {
    if let Some(Batch { content: Content::Shapes(range), state: last_state }) = batches.last_mut()
        && *last_state == state && range.end == idx {
            range.end += 1;
            return;
        }
    batches.push(Batch { content: Content::Shapes(idx..idx + 1), state });
}

/// Instance of `shape`, `None` when it covers nothing (empty or not finite).
/// `srgb_surface`: the surface expects linear colours, which `color` is converted to.
fn shape_instance(shape: &Shape, srgb_surface: bool) -> Option<ShapeInstance> {
    let Shape { kind, x, y, width, height, angle, outline, color: (r, g, b, a), points, radius, inner_edges, gradient } = *shape;
    let values = [x, y, width, height, angle, outline.unwrap_or(0.0), radius];
    if values.iter().any(|v| !v.is_finite())
        || points.iter().flatten().any(|v| !v.is_finite())
        || width <= 0.0
        || height <= 0.0
        || outline == Some(0.0)
        || radius < 0.0
        || (a == 0 && gradient.is_none_or(|g| g.to.3 == 0))
        || shape.is_flat()
    {
        return None;
    }
    // The two colours of a gradient are mixed as the application wrote them, then
    // converted by the shader.
    let channel = |c| surface_channel(c, srgb_surface && gradient.is_none());
    let kind = match kind {
        ShapeKind::Rectangle => 0.0,
        ShapeKind::Ellipse => 1.0,
        ShapeKind::Triangle => 2.0,
        ShapeKind::Arc => 3.0,
    };
    let [p0, p1, p2] = points;
    let rect = [x, y, width, height];
    let color = [channel(r), channel(g), channel(b), f32::from(a) / 255.0];
    let params = [kind, f32::from(u8::from(outline.is_some())), outline.unwrap_or(0.0), angle];
    if let Some(Gradient { to: (r, g, b, a), vertical }) = gradient {
        let axis = if vertical { [0.0, 1.0] } else { [1.0, 0.0] };
        return Some(ShapeInstance {
            rect,
            color,
            params,
            corners_ab: [channel(r), channel(g), channel(b), f32::from(a) / 255.0],
            corner_c: [axis[0], axis[1], 0.0, f32::from(u8::from(srgb_surface))],
        });
    }
    Some(ShapeInstance {
        rect,
        color,
        params,
        corners_ab: [p0[0], p0[1], p1[0], p1[1]],
        // A rectangle's corners are rounded by at most half its smaller side.
        corner_c: [p2[0], p2[1], radius.min(width.min(height) / 2.0), f32::from(inner_edges)],
    })
}

/// A colour given to a shader: linear, like the colours it samples.
fn linear_color((r, g, b, a): Rgba) -> [f32; 4] {
    let linear = |c| surface_channel(c, true);
    [linear(r), linear(g), linear(b), f32::from(a) / 255.0]
}

/// `SpriteInstance::fade` of a tint: the frame is sampled as linear colours, so the
/// tint (sRGB, as the application wrote it) is made linear too.
fn tint_fade(tint: Rgba) -> [f32; 4] {
    linear_color(tint).map(|c| 1.0 - c)
}

fn create_shape_pipeline(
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

fn create_pipeline(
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
        // An application shader reading its parameters.
        validate(
            "@fragment fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
                return mix(textureSample(t_diffuse, s_diffuse, in.uv), shader_color(1), shader_float(0));
            }",
        );
    }

    #[test]
    fn shader_parameters() {
        // The layout of `ShaderParams` in the prelude: four then eight `vec4<f32>`.
        assert_eq!(std::mem::size_of::<ShaderParams>(), (4 + 8) * 16);
        let mut params = ParamSnapshots::new();
        assert_eq!(params.index_for(7), 0, "zeros until a parameter is given");
        params.change(7).floats[2] = 1.5;
        assert_eq!((params.index_for(7), params.index_for(7), params.index_for(8)), (1, 1, 0));
        params.change(7).colors[0] = [1.0; 4];
        assert_eq!(params.index_for(7), 2, "the draws before the change keep the old values");
        assert_eq!(params.used[1].colors[0], [0.0; 4]);
        assert_eq!((params.used[2].floats[2], params.used[2].colors[0]), (1.5, [1.0; 4]));
        // The values stay from one frame to the next, until the shader is unloaded.
        params.begin_frame();
        assert_eq!(params.index_for(7), 1);
        assert_eq!(params.used[1].floats[2], 1.5);
        params.forget(7);
        assert_eq!(params.index_for(7), 0);
    }

    #[test]
    fn tilemap_cells_on_the_screen() {
        // 100 cells of 16 pixels on a screen of 320.
        let cells = |origin| visible_cells(origin, 16.0, 100, (0.0, 320.0));
        assert_eq!(cells(0.0), 0..21, "the visible cells and one more");
        assert_eq!(cells(-160.0), 9..31);
        assert_eq!(cells(-8.0), 0..22);
        assert_eq!(cells(5000.0), 0..0);
        assert_eq!(cells(-5000.0).len(), 0);
        assert_eq!(visible_cells(0.0, 16.0, 5, (-40.0, 360.0)), 0..5);
        // Sizes that draw nothing.
        for tile in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(visible_cells(0.0, tile, 5, (0.0, 320.0)), 0..0);
        }
        assert_eq!(visible_cells(f64::NAN, 16.0, 5, (0.0, 320.0)), 0..0);
    }

    #[test]
    fn regions_of_an_image() {
        let image = (64.0, 32.0);
        let cut = |source, dest| cut_region(source, dest, image);
        assert_eq!(
            cut([16.0, 8.0, 32.0, 16.0], [10.0, 20.0, 64.0, 32.0]),
            Some(([0.25, 0.25, 0.5, 0.5], [10.0, 20.0, 64.0, 32.0]))
        );
        // What sticks out of the image is not drawn, the rest stays in place.
        assert_eq!(
            cut([-16.0, 0.0, 32.0, 32.0], [0.0, 0.0, 64.0, 32.0]),
            Some(([0.0, 0.0, 0.25, 1.0], [32.0, 0.0, 32.0, 32.0]))
        );
        assert_eq!(cut([48.0, 0.0, 32.0, 32.0], [0.0, 0.0, 32.0, 32.0]), Some(([0.75, 0.0, 0.25, 1.0], [0.0, 0.0, 16.0, 32.0])));
        for source in [[64.0, 0.0, 8.0, 8.0], [0.0, 0.0, 0.0, 8.0], [-8.0, 0.0, 8.0, 8.0], [f32::NAN, 0.0, f32::NAN, 8.0]] {
            assert_eq!(cut(source, [0.0, 0.0, 8.0, 8.0]), None, "{source:?}");
        }
    }

    #[test]
    fn gradient_instances() {
        let shade = |from, to, vertical| Shape::shaded(1.0, 2.0, 30.0, 40.0, from, Gradient { to, vertical });
        let (red, clear) = ((255, 0, 0, 255), (0, 128, 255, 0));
        let down = shape_instance(&shade(red, clear, true), true).unwrap();
        assert_eq!(down.color, [1.0, 0.0, 0.0, 1.0]);
        // Kept in sRGB, the shader converts the mix.
        assert_eq!(down.corners_ab, [0.0, 128.0 / 255.0, 1.0, 0.0]);
        assert_eq!(down.corner_c, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(shape_instance(&shade(red, clear, false), false).unwrap().corner_c, [1.0, 0.0, 0.0, 0.0]);
        assert!(shape_instance(&shade(clear, red, true), false).is_some(), "from nothing to a colour");
        assert!(shape_instance(&shade(clear, clear, true), false).is_none());
    }

    #[test]
    fn screenshot_pixels() {
        // Two rows of one pixel, padded to 8 bytes.
        let data = [1, 2, 3, 4, 0, 0, 0, 0, 5, 6, 7, 8, 0, 0, 0, 0];
        assert_eq!(rgba_rows(&data, 1, 8, false), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(rgba_rows(&data, 1, 8, true), [3, 2, 1, 4, 7, 6, 5, 8]);
    }

    #[test]
    fn textured_triangles() {
        let (rect, corners) = triangle_box(&[[10.0, 10.0], [30.0, 10.0], [10.0, 20.0]]).unwrap();
        assert_eq!(rect, [10.0, 10.0, 20.0, 10.0]);
        assert_eq!(corners, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
        assert!(triangle_box(&[[0.0, 0.0], [1.0, 1.0], [2.0, 2.0]]).is_some_and(|(r, _)| r[2] > 0.0));
        assert!(triangle_box(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]).is_none());
        let sprite = SpriteInstance::triangle([0.0; 4], [0.0; 4], 0.0, corners);
        assert_eq!(sprite.triangle_ab, [0, 0, u16::MAX, 0]);
        assert_eq!(sprite.triangle_c, [0, u16::MAX, u16::MAX, 0]);
    }

    #[test]
    fn turned_text() {
        let glyph = SpriteInstance::turned([10.0, -1.0, 2.0, 2.0], [0.0; 4], 0.0);
        // A quarter turn around the origin: from the right to below.
        let turned = turned_around(glyph, (0.0, 0.0), std::f32::consts::FRAC_PI_2);
        assert!((turned.pos_size[0] - -1.0).abs() < 1e-5 && (turned.pos_size[1] - 10.0).abs() < 1e-5);
        assert_eq!(turned.params[0], std::f32::consts::FRAC_PI_2);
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
        let camera = Camera { zoom: 2.0, ..Camera::IDENTITY };
        assert_eq!(Shape::rounded(0.0, 0.0, 40.0, 20.0, 6.0, white).through(&camera).radius, 12.0);
    }

    #[test]
    fn clips_as_scissors() {
        // A 320x180 application in a 1000x360 window: twice as big, centred.
        let space = TargetSpace { scale: (2.0, 2.0), offset: (180.0, 0.0), size: (1000, 360) };
        let clip = |x, y, width, height| Some(Clip { x, y, width, height });
        assert_eq!(space.scissor(None), Some([0, 0, 1000, 360]));
        assert_eq!(space.scissor(clip(10.0, 20.0, 30.0, 40.0)), Some([200, 40, 60, 80]));
        // Cut to the target; nothing is left of an empty clip or one out of it.
        assert_eq!(space.scissor(clip(-500.0, 170.0, 5000.0, 50.0)), Some([0, 340, 1000, 20]));
        assert_eq!(space.scissor(clip(0.0, 0.0, 0.0, 10.0)), None);
        assert_eq!(space.scissor(clip(0.0, 400.0, 10.0, 10.0)), None);
        assert_eq!(space.scissor(clip(f64::NAN, 0.0, 10.0, 10.0)), None);
        assert_eq!(space.scissor(clip(f64::NEG_INFINITY, 0.0, f64::INFINITY, 10.0)), None);
    }

    #[test]
    fn draw_calls_share_their_state() {
        let plain = DrawState::default();
        let glow = DrawState { blend: ApicaBlendMode::Additive, ..plain };
        let mut batches = Vec::new();
        push_shape(&mut batches, plain, 0);
        push_shape(&mut batches, plain, 1);
        push_shape(&mut batches, glow, 2);
        push_sprite(&mut batches, glow, (0, 0), 1, 0);
        push_sprite(&mut batches, glow, (0, 0), 1, 1);
        push_sprite(&mut batches, plain, (0, 0), 1, 2);
        // The same shader with other parameters.
        push_sprite(&mut batches, plain, (4, 1), 1, 3);
        push_sprite(&mut batches, plain, (4, 2), 1, 4);
        let contents: Vec<_> = batches.iter().map(|b| (b.content.clone(), b.state.blend)).collect();
        assert_eq!(
            contents,
            [
                (Content::Shapes(0..2), ApicaBlendMode::Alpha),
                (Content::Shapes(2..3), ApicaBlendMode::Additive),
                (Content::Sprites { shader: 0, params: 0, sheet: 1, range: 0..2 }, ApicaBlendMode::Additive),
                (Content::Sprites { shader: 0, params: 0, sheet: 1, range: 2..3 }, ApicaBlendMode::Alpha),
                (Content::Sprites { shader: 4, params: 1, sheet: 1, range: 3..4 }, ApicaBlendMode::Alpha),
                (Content::Sprites { shader: 4, params: 2, sheet: 1, range: 4..5 }, ApicaBlendMode::Alpha),
            ]
        );
    }

    #[test]
    fn shapes_through_a_turned_camera() {
        use std::f64::consts::FRAC_PI_2;
        let setup = crate::host::CameraSetup { view: Some((100.0, 50.0, 2.0)), angle: FRAC_PI_2, ..Default::default() };
        let camera = setup.camera((400, 300));
        let white = (255, 255, 255, 255);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        // The world turns the other way around the centre of the screen.
        let rect = Shape::boxed(ShapeKind::Rectangle, 100.0, 50.0, 20.0, 10.0, white).through(&camera);
        assert!(near(rect.x, 190.0) && near(rect.y, 120.0) && near(rect.width, 40.0) && near(rect.height, 20.0), "{rect:?}");
        assert!(near(rect.angle, -FRAC_PI_2 as f32));
        let part = Shape::polygon_part([[100.0, 50.0], [110.0, 50.0], [100.0, 60.0]], 5, white).through(&camera);
        assert_eq!((part.angle, part.inner_edges), (0.0, 5));
        let corners = part.points.map(|[x, y]| [x + part.x, y + part.y]);
        for (corner, expected) in corners.iter().zip([[200.0, 150.0], [200.0, 130.0], [220.0, 150.0]]) {
            assert!(near(corner[0], expected[0]) && near(corner[1], expected[1]), "{corners:?}");
        }
    }

    #[test]
    fn glyph_places() {
        let glyph = CachedGlyph { page: 1, region: [0, 0, 12, 14], offset: (-1.0, -11.0) };
        let camera = Camera::IDENTITY;
        // Twice as many physical pixels, after bars of 3 pixels: on whole pixels.
        let space = [(2.0, 2.0), (3.0, 0.0)];
        let drawn = place_glyph(&glyph, 20, (10.1, 30.2), 10.0, camera, space);
        assert_eq!(drawn, [9.5, 24.5, 6.0, 7.0]);
        // Stretched when it is drawn bigger than it is rasterized.
        let big = place_glyph(&glyph, 256, (0.0, 0.0), 512.0, camera, [(1.0, 1.0), (0.0, 0.0)]);
        assert_eq!(big, [-2.0, -22.0, 24.0, 28.0]);
    }

    #[test]
    fn shaken_camera() {
        let camera = Camera { zoom: 2.0, offset: (10.0, 20.0), angle: 0.0 }.shifted((3.0, -4.0));
        assert_eq!(camera, Camera { zoom: 2.0, offset: (13.0, 16.0), angle: 0.0 });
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
