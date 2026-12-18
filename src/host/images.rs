//! Images kept in memory by the host: those an application creates and changes pixel by pixel
//! (`APICA::CreateImage`), and the images of the spritesheets once read for
//! `APICA::GetPixelColor` and `APICA::DoSpritesCollide`.

use crate::host::types::Rgba;
use std::path::Path;

/// Largest side of an image created by an application, in pixels.
pub const MAX_IMAGE_SIZE: u32 = 4096;
/// Most images an application creates.
pub const MAX_IMAGES: usize = 64;

/// RGBA pixels, row by row from the top-left corner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Picture {
    /// A transparent image.
    pub fn transparent(width: u32, height: u32) -> Self {
        Self { width, height, pixels: vec![0; width as usize * height as usize * 4] }
    }

    /// Reads an image file.
    pub fn open(path: &Path) -> Result<Self, String> {
        let image = image::open(path).map_err(|e| e.to_string())?.to_rgba8();
        let (width, height) = image.dimensions();
        Ok(Self { width, height, pixels: image.into_raw() })
    }

    fn offset(&self, x: u64, y: u64) -> Option<usize> {
        (x < u64::from(self.width) && y < u64::from(self.height))
            .then(|| (y as usize * self.width as usize + x as usize) * 4)
    }

    /// The pixel at `(x, y)`, `None` outside the image.
    pub fn pixel(&self, x: u64, y: u64) -> Option<Rgba> {
        let i = self.offset(x, y)?;
        Some((self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]))
    }

    /// Changes the pixel at `(x, y)`; `false` outside the image.
    pub fn set_pixel(&mut self, x: u64, y: u64, (r, g, b, a): Rgba) -> bool {
        let Some(i) = self.offset(x, y) else {
            return false;
        };
        self.pixels[i..i + 4].copy_from_slice(&[r, g, b, a]);
        true
    }

    /// Where the frame `frame` of a grid of `columns` x `rows` frames is: x, y, width and
    /// height in pixels. `None` for a frame the grid does not have.
    pub fn frame_rect(&self, columns: u64, rows: u64, frame: u64) -> Option<[u32; 4]> {
        if columns == 0 || rows == 0 || frame >= columns.saturating_mul(rows) {
            return None;
        }
        let width = u64::from(self.width) / columns;
        let height = u64::from(self.height) / rows;
        let x = frame % columns * width;
        let y = frame / columns * height;
        Some([x, y, width, height].map(|v| v as u32))
    }

    /// Whether the pixel `(x, y)` of the frame `rect` is not fully transparent.
    fn is_solid(&self, rect: [u32; 4], x: u32, y: u32) -> bool {
        self.pixel(u64::from(rect[0] + x), u64::from(rect[1] + y)).is_some_and(|p| p.3 > 0)
    }
}

/// A frame of an image, drawn with its top-left corner at `position` at its own size.
pub struct PlacedFrame<'a> {
    pub picture: &'a Picture,
    pub rect: [u32; 4],
    pub position: (f64, f64),
}

/// Whether two frames have a pixel that is not fully transparent at the same place.
pub fn frames_collide(first: &PlacedFrame, second: &PlacedFrame) -> bool {
    let left = first.position.0.max(second.position.0);
    let top = first.position.1.max(second.position.1);
    let right = (first.position.0 + f64::from(first.rect[2])).min(second.position.0 + f64::from(second.rect[2]));
    let bottom = (first.position.1 + f64::from(first.rect[3])).min(second.position.1 + f64::from(second.rect[3]));
    if !(left < right && top < bottom) {
        return false;
    }
    // Pixel centres of the shared area.
    let (mut y, end_y) = (top.floor(), bottom.ceil());
    while y < end_y {
        let (mut x, end_x) = (left.floor(), right.ceil());
        while x < end_x {
            let (cx, cy) = (x + 0.5, y + 0.5);
            let inside = |frame: &PlacedFrame| -> Option<(u32, u32)> {
                let (fx, fy) = ((cx - frame.position.0).floor(), (cy - frame.position.1).floor());
                (fx >= 0.0 && fy >= 0.0 && fx < f64::from(frame.rect[2]) && fy < f64::from(frame.rect[3]))
                    .then_some((fx as u32, fy as u32))
            };
            if let (Some(a), Some(b)) = (inside(first), inside(second))
                && first.picture.is_solid(first.rect, a.0, a.1)
                && second.picture.is_solid(second.rect, b.0, b.1)
            {
                return true;
            }
            x += 1.0;
        }
        y += 1.0;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 4x2 image of two 2x2 frames: the first has a solid top-left pixel, the second a solid
    /// bottom-right one.
    fn frames() -> Picture {
        let mut picture = Picture::transparent(4, 2);
        assert!(picture.set_pixel(0, 0, (255, 0, 0, 255)));
        assert!(picture.set_pixel(3, 1, (0, 255, 0, 255)));
        assert!(!picture.set_pixel(4, 0, (0, 0, 0, 255)));
        picture
    }

    #[test]
    fn pixels_and_frames() {
        let picture = frames();
        assert_eq!(picture.pixel(0, 0), Some((255, 0, 0, 255)));
        assert_eq!(picture.pixel(1, 0), Some((0, 0, 0, 0)));
        assert_eq!(picture.pixel(0, 2), None);
        assert_eq!(picture.frame_rect(2, 1, 1), Some([2, 0, 2, 2]));
        assert_eq!(picture.frame_rect(2, 1, 2), None);
    }

    #[test]
    fn only_solid_pixels_collide() {
        let picture = frames();
        let first = picture.frame_rect(2, 1, 0).unwrap();
        let second = picture.frame_rect(2, 1, 1).unwrap();
        let at = |rect, position| PlacedFrame { picture: &picture, rect, position };
        // The solid pixel of the second frame (1, 1) on the one of the first (0, 0).
        assert!(frames_collide(&at(first, (10.0, 10.0)), &at(second, (9.0, 9.0))));
        // The frames overlap, not their solid pixels.
        assert!(!frames_collide(&at(first, (10.0, 10.0)), &at(second, (10.0, 10.0))));
        // Apart.
        assert!(!frames_collide(&at(first, (0.0, 0.0)), &at(second, (5.0, 0.0))));
    }
}
