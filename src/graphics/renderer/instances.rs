//! What the GPU draws: the instances of the sprites and of the shapes, and their batches.

use apica_common::constants::graphics::blend_mode::ApicaBlendMode;
use bytemuck::{Pod, Zeroable};
use crate::graphics::fonts::glyph_cache::{CachedGlyph, raster_size};
use crate::host::{Camera, Rgba, Shape, ShapeKind};
use crate::host::render::effects::multiply;
use crate::host::types::{Clip, Gradient};
use super::colors::linear_color;
use super::textures::surface_channel;

/// Logical pixels the tiles of a map overlap by when the camera is turned.
pub(super) const SEAM: f32 = 0.02;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct SpriteInstance {
    pub(super) pos_size: [f32; 4],
    pub(super) uv_rect: [f32; 4],
    /// Angle, then unused: see `InstanceInput` in `prelude.wgsl`.
    pub(super) params: [f32; 4],
    /// One minus the tint.
    pub(super) fade: [f32; 4],
    /// Corners of a triangle drawn in place of the quad, as fractions of `pos_size` (unorm):
    /// a and b, then c and 1 to draw the triangle (see `InstanceInput`).
    pub(super) triangle_ab: [u16; 4],
    pub(super) triangle_c: [u16; 4],
}

impl SpriteInstance {
    /// An untinted sprite turned by `angle` radians.
    pub(super) fn turned(pos_size: [f32; 4], uv_rect: [f32; 4], angle: f64) -> Self {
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
    pub(super) fn triangle(pos_size: [f32; 4], uv_rect: [f32; 4], angle: f64, corners: [[f32; 2]; 3]) -> Self {
        let unorm = |v: f32| (v.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16;
        let [a, b, c] = corners;
        Self {
            triangle_ab: [unorm(a[0]), unorm(a[1]), unorm(b[0]), unorm(b[1])],
            triangle_c: [unorm(c[0]), unorm(c[1]), u16::MAX, 0],
            ..Self::turned(pos_size, uv_rect, angle)
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct ShapeInstance {
    pub(super) rect: [f32; 4],
    pub(super) color: [f32; 4],
    /// Kind, outlined (0 or 1), outline width, angle: see `shape.wgsl`.
    pub(super) params: [f32; 4],
    /// Corners of a triangle: a and b, then c, then the radius of a rectangle's corners
    /// and the inner edges of a polygon. A rectangle's gradient uses them too.
    pub(super) corners_ab: [f32; 4],
    pub(super) corner_c: [f32; 4],
}

/// What a draw call draws: instances sharing a pipeline and a texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Content {
    /// `params`: index of the parameters of the shader (see `ParamSnapshots`).
    Sprites { shader: u64, params: u32, sheet: u64, range: std::ops::Range<u32> },
    Shapes(std::ops::Range<u32>),
}

/// How a draw call is drawn, set by `SetBlendMode` and `SetClip`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) struct DrawState {
    pub(super) blend: ApicaBlendMode,
    pub(super) clip: Option<Clip>,
}

/// One draw call.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Batch {
    pub(super) content: Content,
    pub(super) state: DrawState,
}

/// How logical pixels map to the pixels of a target: `logical * scale + offset`, inside
/// `size`.
#[derive(Clone, Copy)]
pub(super) struct TargetSpace {
    pub(super) scale: (f32, f32),
    pub(super) offset: (f32, f32),
    pub(super) size: (u32, u32),
}

impl TargetSpace {
    /// `clip` as a scissor rectangle (x, y, width, height), `None` when it lets nothing
    /// through.
    pub(super) fn scissor(&self, clip: Option<Clip>) -> Option<[u32; 4]> {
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
pub(super) fn visible_cells(origin: f64, tile: f64, count: u32, (from, to): (f64, f64)) -> std::ops::Range<u32> {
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
pub(super) fn cut_region(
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
pub(super) struct InstanceBuffer {
    pub(super) label: &'static str,
    pub(super) buffer: wgpu::Buffer,
    pub(super) capacity: usize,
}

impl InstanceBuffer {
    pub(super) fn new<T>(device: &wgpu::Device, label: &'static str, capacity: usize) -> Self {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: (capacity * std::mem::size_of::<T>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { label, buffer, capacity }
    }

    pub(super) fn upload<T: Pod>(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, instances: &[T]) {
        if instances.len() > self.capacity {
            *self = Self::new::<T>(device, self.label, instances.len().next_power_of_two());
        }
        if !instances.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(instances));
        }
    }
}

/// Draws going to the screen (`target` `None`) or to a canvas, in one render pass.
pub(super) struct Pass {
    pub(super) target: Option<u64>,
    /// Colour the target is filled with first; `None` keeps what it shows (the screen
    /// is always cleared by its first pass).
    pub(super) clear: Option<wgpu::Color>,
    pub(super) batches: Vec<Batch>,
}

/// Where a glyph rasterized at `raster` pixels is drawn at `size`, its region included:
/// logical position and size, before the rotation of the view. `space`: scale and offset
/// of the physical pixels.
pub(super) fn place_glyph(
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

/// Adds sprite instance `idx` to the last draw call when it draws sprites with the
/// same shader (with its parameters), spritesheet and state, or starts a new one.
pub(super) fn push_sprite(batches: &mut Vec<Batch>, state: DrawState, (shader, params): (u64, u32), sheet: u64, idx: u32) {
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
pub(super) fn turned_around(sprite: SpriteInstance, origin: (f64, f64), angle: f32) -> SpriteInstance {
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
pub(super) fn tinted_shape(shape: Shape, tint: Rgba) -> Shape {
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
pub(super) fn triangle_box(corners: &[[f32; 2]; 3]) -> Option<([f32; 4], [[f32; 2]; 3])> {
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
pub(super) fn push_shape(batches: &mut Vec<Batch>, state: DrawState, idx: u32) {
    if let Some(Batch { content: Content::Shapes(range), state: last_state }) = batches.last_mut()
        && *last_state == state && range.end == idx {
            range.end += 1;
            return;
        }
    batches.push(Batch { content: Content::Shapes(idx..idx + 1), state });
}

/// Instance of `shape`, `None` when it covers nothing (empty or not finite).
/// `srgb_surface`: the surface expects linear colours, which `color` is converted to.
pub(super) fn shape_instance(shape: &Shape, srgb_surface: bool) -> Option<ShapeInstance> {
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

/// `SpriteInstance::fade` of a tint: the frame is sampled as linear colours, so the
/// tint (sRGB, as the application wrote it) is made linear too.
pub(super) fn tint_fade(tint: Rgba) -> [f32; 4] {
    linear_color(tint).map(|c| 1.0 - c)
}
