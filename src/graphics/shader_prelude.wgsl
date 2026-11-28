// Prelude prepended to the built-in shader and to every application shader.
// Application vertex shaders define `vs_main`, fragment shaders define `fs_main`.

struct ScreenUniform {
    // Window size in physical pixels.
    resolution: vec2<f32>,
    // Logical-to-physical scale and letterbox offset.
    scale: vec2<f32>,
    offset: vec2<f32>,
    // Seconds since the runtime started.
    time: f32,
    _pad: f32,
};

@group(0) @binding(0)
var<uniform> screen: ScreenUniform;

@group(1) @binding(0)
var t_diffuse: texture_2d<f32>;
@group(1) @binding(1)
var s_diffuse: sampler;

struct InstanceInput {
    // Logical position (xy) and size (zw) of the sprite.
    @location(0) pos_size: vec4<f32>,
    // Frame rectangle in the spritesheet, in UV coordinates.
    @location(1) uv_rect: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

// Corner of the sprite quad (0 or 1 on each axis) drawn by `vertex_idx`.
fn quad_corner(vertex_idx: u32) -> vec2<f32> {
    return vec2<f32>(f32(vertex_idx & 1u), f32((vertex_idx >> 1u) & 1u));
}

// Logical position (in renderer pixels) to clip space.
fn logical_to_clip(logical_pos: vec2<f32>) -> vec4<f32> {
    let pixel_pos = screen.offset + logical_pos * screen.scale;
    let ndc = vec2<f32>(
        (pixel_pos.x / screen.resolution.x) * 2.0 - 1.0,
        1.0 - (pixel_pos.y / screen.resolution.y) * 2.0,
    );
    return vec4<f32>(ndc, 0.0, 1.0);
}
