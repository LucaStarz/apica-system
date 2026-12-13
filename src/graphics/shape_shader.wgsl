// Built-in shape shader (compiled after `shader_prelude.wgsl`): rectangles (with rounded
// corners or not) and ellipses, filled or outlined, turned around their centre,
// triangles (alone or parts of a polygon) and arcs. Edges are anti-aliased over one
// pixel, except the edges inside a polygon.

const SHAPE_RECTANGLE: f32 = 0.0;
const SHAPE_TRIANGLE: f32 = 2.0;
const SHAPE_ARC: f32 = 3.0;
const PI: f32 = 3.14159265;
const TAU: f32 = 6.28318531;

struct ShapeInput {
    // Logical position (xy, top-left corner before rotation) and size (zw) of the box.
    @location(0) rect: vec4<f32>,
    @location(1) color: vec4<f32>,
    // x: kind (0 rectangle, 1 ellipse, 2 triangle, 3 arc), y: 1 for an outline, z:
    // outline width (the width of an arc), w: angle.
    @location(2) params: vec4<f32>,
    // Corners of a triangle from the box's top-left corner: a (xy) and b (zw), then c
    // (xy); z: radius of a rectangle's corners (at most half its smaller side); w: the
    // edges of a triangle inside a polygon (bits 1: a to b, 2: b to c, 4: c to a).
    // An arc: start and end angles (xy) and radius (z).
    // A rectangle with a gradient: its second colour (the four values), then the axis
    // of the gradient (xy: (1, 0) or (0, 1), zero without gradient); w: 1 when the two
    // colours are sRGB and the surface expects linear ones.
    @location(3) corners_ab: vec4<f32>,
    @location(4) corner_c: vec4<f32>,
};

struct ShapeOutput {
    @builtin(position) clip_position: vec4<f32>,
    // Position in the box, in logical pixels from its top-left corner.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) size: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) corners_ab: vec4<f32>,
    @location(5) @interpolate(flat) corner_c: vec4<f32>,
    // Top-left corner of the box, in logical pixels.
    @location(6) @interpolate(flat) origin: vec2<f32>,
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
    out.corners_ab = shape.corners_ab;
    out.corner_c = shape.corner_c;
    out.origin = shape.rect.xy;
    return out;
}

// Signed distance from `p` to the triangle `a`, `b`, `c`: negative inside.
fn triangle_distance(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    let e0 = b - a;
    let e1 = c - b;
    let e2 = a - c;
    let v0 = p - a;
    let v1 = p - b;
    let v2 = p - c;
    let q0 = v0 - e0 * clamp(dot(v0, e0) / max(dot(e0, e0), 1e-6), 0.0, 1.0);
    let q1 = v1 - e1 * clamp(dot(v1, e1) / max(dot(e1, e1), 1e-6), 0.0, 1.0);
    let q2 = v2 - e2 * clamp(dot(v2, e2) / max(dot(e2, e2), 1e-6), 0.0, 1.0);
    // Orientation of the triangle, so that both windings work.
    let s = sign(e0.x * e2.y - e0.y * e2.x);
    let d = min(
        min(
            vec2<f32>(dot(q0, q0), s * (v0.x * e0.y - v0.y * e0.x)),
            vec2<f32>(dot(q1, q1), s * (v1.x * e1.y - v1.y * e1.x)),
        ),
        vec2<f32>(dot(q2, q2), s * (v2.x * e2.y - v2.y * e2.x)),
    );
    return -sqrt(d.x) * sign(d.y);
}

// Linear value of an sRGB colour.
fn srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    let low = color / 12.92;
    let high = pow((color + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, color <= vec3<f32>(0.04045));
}

// Coverage (0 to 1) of the pixel by the inside of an edge whose signed distance,
// in pixels, is `distance` (positive inside).
fn coverage(distance: f32) -> f32 {
    return clamp(distance + 0.5, 0.0, 1.0);
}

// Distance from `p` to the line through `a` and `b`, positive on the side where the
// triangle is (`orientation`: the sign of its area).
fn edge_distance(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, orientation: f32) -> f32 {
    let e = b - a;
    return orientation * (e.x * (p.y - a.y) - e.y * (p.x - a.x)) / max(length(e), 1e-6);
}

// Normal of the edge from `a` to `b`, towards the triangle (`orientation`: the sign
// of its area).
fn edge_normal(a: vec2<f32>, b: vec2<f32>, orientation: f32) -> vec2<f32> {
    let e = b - a;
    return orientation * vec2<f32>(-e.y, e.x) / max(length(e), 1e-6);
}

// Coverage by one edge of a polygon's triangle, `distance` in physical pixels: an
// edge inside the polygon is not anti-aliased, so that the triangles sharing it leave
// no seam. A pixel centre on the edge goes to one triangle only: the one whose normal
// points right (or down when the edge is horizontal); the two triangles have opposite
// normals.
fn edge_coverage(distance: f32, normal: vec2<f32>, inner: bool) -> f32 {
    if !inner {
        return coverage(distance);
    }
    if abs(distance) < 1e-3 {
        let owns = normal.x > 1e-4 || (abs(normal.x) <= 1e-4 && normal.y > 0.0);
        return select(0.0, 1.0, owns);
    }
    return select(0.0, 1.0, distance > 0.0);
}

@fragment
fn fs_shape(in: ShapeOutput) -> @location(0) vec4<f32> {
    let half_size = in.size * 0.5;
    let outlined = in.params.y > 0.5;
    let thickness = in.params.z;
    // Derivatives are taken before any branch (uniform control flow).
    let pixel = max(0.5 * (fwidth(in.local.x) + fwidth(in.local.y)), 1e-6);

    // Rectangle: distance to the nearest side, measured to the rounded corners.
    let radius = in.corner_c.z;
    let q = abs(in.local - half_size) - (half_size - vec2<f32>(radius));
    let to_side = radius - length(max(q, vec2<f32>(0.0))) - min(max(q.x, q.y), 0.0);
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

    // Triangle: distance to its nearest edge, positive inside.
    let to_edge = -triangle_distance(in.local, in.corners_ab.xy, in.corners_ab.zw, in.corner_c.xy);
    var triangle_outer = coverage(to_edge / pixel);
    let triangle_inner = coverage((to_edge - thickness) / pixel);
    let inner_edges = u32(in.corner_c.w + 0.5);
    if inner_edges != 0u {
        // Measured from the exact pixel centre, in physical pixels: the position
        // interpolated in the box is not precise enough to share the inner edges.
        let p = in.clip_position.xy;
        let a = screen.offset + (in.origin + in.corners_ab.xy) * screen.scale;
        let b = screen.offset + (in.origin + in.corners_ab.zw) * screen.scale;
        let c = screen.offset + (in.origin + in.corner_c.xy) * screen.scale;
        let orientation = sign((b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x));
        triangle_outer = edge_coverage(edge_distance(p, a, b, orientation), edge_normal(a, b, orientation), (inner_edges & 1u) != 0u)
            * edge_coverage(edge_distance(p, b, c, orientation), edge_normal(b, c, orientation), (inner_edges & 2u) != 0u)
            * edge_coverage(edge_distance(p, c, a, orientation), edge_normal(c, a, orientation), (inner_edges & 4u) != 0u);
    }

    // Arc: inside the ring, then between the start and end angles.
    let from_centre = in.local - half_size;
    let distance = length(from_centre);
    let ring = in.corners_ab.z;
    let half_width = thickness * 0.5;
    var arc_alpha = coverage((ring + half_width - distance) / pixel);
    if ring - half_width > 0.0 {
        arc_alpha = arc_alpha * coverage((distance - (ring - half_width)) / pixel);
    }
    let sweep = abs(in.corners_ab.y - in.corners_ab.x);
    if sweep < TAU {
        let start = min(in.corners_ab.x, in.corners_ab.y);
        let ds = vec2<f32>(cos(start), sin(start));
        let de = vec2<f32>(cos(start + sweep), sin(start + sweep));
        let after_start = coverage((ds.x * from_centre.y - ds.y * from_centre.x) / pixel);
        let before_end = coverage((from_centre.x * de.y - from_centre.y * de.x) / pixel);
        arc_alpha = arc_alpha * select(max(after_start, before_end), min(after_start, before_end), sweep <= PI);
    }

    var alpha = ellipse_outer;
    var hole = ellipse_inner;
    if in.params.x == SHAPE_RECTANGLE {
        alpha = rect_outer;
        hole = rect_inner;
    } else if in.params.x == SHAPE_TRIANGLE {
        alpha = triangle_outer;
        hole = triangle_inner;
    } else if in.params.x == SHAPE_ARC {
        alpha = arc_alpha;
        hole = 0.0;
    }
    if outlined {
        alpha = alpha * (1.0 - hole);
    }
    if alpha <= 0.0 {
        discard;
    }
    var color = in.color;
    if in.params.x == SHAPE_RECTANGLE && in.corner_c.x + in.corner_c.y > 0.5 {
        // Mixed as sRGB colours, like `APICA::LerpColor`.
        let t = clamp(dot(in.local / in.size, in.corner_c.xy), 0.0, 1.0);
        color = mix(in.color, in.corners_ab, t);
        if in.corner_c.w > 0.5 {
            color = vec4<f32>(srgb_to_linear(color.rgb), color.a);
        }
    }
    return vec4<f32>(color.rgb, color.a * alpha);
}
