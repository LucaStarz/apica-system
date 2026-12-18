//! Colours as the GPU takes them.

use crate::host::Rgba;
use super::textures::surface_channel;

/// A colour given to a shader: linear, like the colours it samples.
pub(super) fn linear_color((r, g, b, a): Rgba) -> [f32; 4] {
    let linear = |c| surface_channel(c, true);
    [linear(r), linear(g), linear(b), f32::from(a) / 255.0]
}

/// A `ClearCanvas` colour, with its alpha.
pub(super) fn rgba_to_color((r, g, b, a): Rgba, srgb_surface: bool) -> wgpu::Color {
    wgpu::Color { a: f64::from(a) / 255.0, ..rgb_to_color((r, g, b), srgb_surface) }
}

pub(super) fn rgb_to_color((r, g, b): (u8, u8, u8), srgb_surface: bool) -> wgpu::Color {
    let channel = |c| f64::from(surface_channel(c, srgb_surface));
    wgpu::Color {
        r: channel(r),
        g: channel(g),
        b: channel(b),
        a: 1.0,
    }
}
