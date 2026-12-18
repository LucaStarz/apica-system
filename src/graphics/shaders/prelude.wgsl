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

// What the application gives to the shader with `APICA::SetShaderFloat` and
// `APICA::SetShaderColor`: zeros until then. Read it with the two functions below.
struct ShaderParams {
    floats: array<vec4<f32>, 4>,
    colors: array<vec4<f32>, 8>,
};

@group(2) @binding(0)
var<uniform> shader_params: ShaderParams;

// Number `index` (0 to 15) of `APICA::SetShaderFloat`.
fn shader_float(index: u32) -> f32 {
    let i = min(index, 15u);
    return shader_params.floats[i / 4u][i % 4u];
}

// Colour `index` (0 to 7) of `APICA::SetShaderColor`: linear like the colours sampled
// from `t_diffuse`, not multiplied by its alpha.
fn shader_color(index: u32) -> vec4<f32> {
    return shader_params.colors[min(index, 7u)];
}

struct InstanceInput {
    // Logical position (xy, top-left corner before rotation) and size (zw) of the sprite.
    @location(0) pos_size: vec4<f32>,
    // Frame rectangle in the spritesheet, in UV coordinates (negative sizes mirror it).
    @location(1) uv_rect: vec4<f32>,
    // x: angle in radians around the centre of the sprite; y, z, w: unused.
    @location(2) params: vec4<f32>,
    // One minus the tint the frame is multiplied by: zero draws it unchanged.
    @location(3) fade: vec4<f32>,
    // A triangle in place of the quad when `triangle_c.z` is 1: its corners a, b (xy, zw) and
    // c (xy) as fractions of the rectangle `pos_size`, which the frame covers.
    @location(4) triangle_ab: vec4<f32>,
    @location(5) triangle_c: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // One minus the tint (see `tinted`): left to zero, the frame is unchanged.
    @location(1) fade: vec4<f32>,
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

// Vertex of a sprite as the built-in shader draws it: turned around its centre, with
// its tint. A vertex shader can return it, or start from it.
fn sprite_vertex(vertex_idx: u32, instance: InstanceInput) -> VertexOutput {
    var corner = quad_corner(vertex_idx);
    if (instance.triangle_c.z > 0.5) {
        // The fourth vertex repeats the third: the second triangle of the strip is empty.
        if (vertex_idx == 0u) {
            corner = instance.triangle_ab.xy;
        } else if (vertex_idx == 1u) {
            corner = instance.triangle_ab.zw;
        } else {
            corner = instance.triangle_c.xy;
        }
    }
    let half_size = instance.pos_size.zw * 0.5;
    let from_centre = corner * instance.pos_size.zw - half_size;
    let c = cos(instance.params.x);
    let s = sin(instance.params.x);
    let turned = vec2<f32>(from_centre.x * c - from_centre.y * s, from_centre.x * s + from_centre.y * c);
    var out: VertexOutput;
    out.clip_position = logical_to_clip(instance.pos_size.xy + half_size + turned);
    out.uv = instance.uv_rect.xy + corner * instance.uv_rect.zw;
    out.fade = instance.fade;
    return out;
}

// `color` multiplied by the tint of the sprite.
fn tinted(color: vec4<f32>, vertex: VertexOutput) -> vec4<f32> {
    return color * (vec4<f32>(1.0) - vertex.fade);
}
