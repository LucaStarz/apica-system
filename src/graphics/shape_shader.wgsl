// Built-in shape shader (compiled after `shader_prelude.wgsl`): rectangles and ellipses,
// filled or outlined, turned around their centre. Edges are anti-aliased over one pixel.

const SHAPE_RECTANGLE: f32 = 0.0;

struct ShapeInput {
    // Logical position (xy, top-left corner before rotation) and size (zw) of the box.
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
    // x: kind (0 rectangle, 1 ellipse), y: 1 for an outline, z: outline width, w: angle.
    @location(2) params: vec4<f32>,
};

struct ShapeOutput {
    @builtin(position) clip_position: vec4<f32>,
    // Position in the box, in logical pixels from its top-left corner.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) size: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
};

@vertex
fn vs_shape(@builtin(vertex_index) vertex_idx: u32, shape: ShapeInput) -> ShapeOutput {
    let size = shape.rect.zw;
    let half_size = size * 0.5;
    let local = quad_corner(vertex_idx) * size;
    let from_centre = local - half_size;
    let c = cos(shape.params.w);
    let s = sin(shape.params.w);
    let turned = vec2<f32>(from_centre.x * c - from_centre.y * s, from_centre.x * s + from_centre.y * c);

    var out: ShapeOutput;
    out.clip_position = logical_to_clip(shape.rect.xy + half_size + turned);
    out.local = local;
    out.size = size;
    out.color = shape.color;
    out.params = shape.params;
    return out;
}

// Coverage (0 to 1) of the pixel by the inside of an edge whose signed distance,
// in pixels, is `distance` (positive inside).
fn coverage(distance: f32) -> f32 {
    return clamp(distance + 0.5, 0.0, 1.0);
}

@fragment
fn fs_shape(in: ShapeOutput) -> @location(0) vec4<f32> {
    let half_size = in.size * 0.5;
    let outlined = in.params.y > 0.5;
    let thickness = in.params.z;
    // Derivatives are taken before any branch (uniform control flow).
    let pixel = max(0.5 * (fwidth(in.local.x) + fwidth(in.local.y)), 1e-6);

    // Rectangle: distance to the nearest side.
    let to_side = min(min(in.local.x, in.size.x - in.local.x), min(in.local.y, in.size.y - in.local.y));
    let rect_outer = coverage(to_side / pixel);
    let rect_inner = coverage((to_side - thickness) / pixel);

    // Ellipse: `k` is 1 on the outline, the inner outline has radii reduced by `thickness`.
    let outer_k = length((in.local - half_size) / max(half_size, vec2<f32>(1e-6)));
    let inner_radii = half_size - vec2<f32>(thickness);
    let inner_k = length((in.local - half_size) / max(inner_radii, vec2<f32>(1e-6)));
    let ellipse_outer = coverage((1.0 - outer_k) / max(fwidth(outer_k), 1e-6));
    var ellipse_inner = coverage((1.0 - inner_k) / max(fwidth(inner_k), 1e-6));
    if inner_radii.x <= 0.0 || inner_radii.y <= 0.0 {
        ellipse_inner = 0.0;
    }

    var alpha = ellipse_outer;
    var hole = ellipse_inner;
    if in.params.x == SHAPE_RECTANGLE {
        alpha = rect_outer;
        hole = rect_inner;
    }
    if outlined {
        alpha = alpha * (1.0 - hole);
    }
    if alpha <= 0.0 {
        discard;
    }
    return vec4<f32>(in.color.rgb, in.color.a * alpha);
}
