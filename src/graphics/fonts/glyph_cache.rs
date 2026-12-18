//! Glyphs of the vector fonts, rasterized at the size they are drawn at and kept in
//! textures (the pages). The cache decides where a glyph goes; the renderer owns the
//! textures.

use crate::host::render::font::VectorFont;
use ab_glyph::GlyphId;
use std::collections::HashMap;

/// Side of a page, in pixels.
pub const PAGE_SIZE: u32 = 1024;
/// Largest size a glyph is rasterized at: a bigger one is stretched.
const MAX_RASTER_SIZE: f64 = 256.0;
/// Pages kept from a frame to the next: above, the glyphs are rasterized again.
const MAX_PAGES: usize = 4;
/// Empty pixels around a glyph, so that its edges are smooth and its neighbours never
/// show.
const PADDING: u32 = 1;

/// Size in pixels a glyph `size` pixels high is rasterized at.
pub fn raster_size(size: f64) -> u32 {
    size.round().clamp(1.0, MAX_RASTER_SIZE) as u32
}

/// Where a glyph is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedGlyph {
    /// Number of the page, never used again for another one.
    pub page: u64,
    /// x, y, width and height in the page, the padding included.
    pub region: [u32; 4],
    /// Top-left corner of the region from the origin of the glyph, in pixels.
    pub offset: (f32, f32),
}

/// Pixels to write in a page.
pub struct Upload {
    /// The page has to be created.
    pub is_new_page: bool,
    /// Coverage of each pixel of the region, row by row.
    pub coverage: Vec<u8>,
}

#[derive(Default)]
pub struct GlyphCache {
    /// By font, glyph and raster size; `None` for a blank.
    glyphs: HashMap<(u64, GlyphId, u32), Option<CachedGlyph>>,
    /// The pages in use, the last one being filled.
    pages: Vec<u64>,
    next_page: u64,
    /// Next free place on the current row of the last page, and the height of that row.
    cursor: (u32, u32),
    row_height: u32,
}

impl GlyphCache {
    /// Forgets every glyph when there are too many pages, and returns the pages to
    /// delete. Not during a frame: what is already drawn needs them.
    pub fn begin_frame(&mut self) -> Vec<u64> {
        if self.pages.len() <= MAX_PAGES {
            return Vec::new();
        }
        self.glyphs.clear();
        std::mem::take(&mut self.pages)
    }

    /// Forgets the glyphs of a font. Their place is free again with the page.
    pub fn forget_font(&mut self, font: u64) {
        self.glyphs.retain(|(id, ..), _| *id != font);
    }

    /// The `glyph` of `font` at the raster size `size`, `None` when there is nothing to
    /// draw; `upload` is called when the glyph was not in the cache yet.
    pub fn get(
        &mut self,
        (font_id, font): (u64, &VectorFont),
        glyph: GlyphId,
        size: u32,
        upload: impl FnOnce(&CachedGlyph, Upload),
    ) -> Option<CachedGlyph> {
        if let Some(cached) = self.glyphs.get(&(font_id, glyph, size)) {
            return *cached;
        }
        let cached = self.rasterize(font, glyph, size).map(|(cached, new)| {
            upload(&cached, new);
            cached
        });
        self.glyphs.insert((font_id, glyph, size), cached);
        cached
    }

    fn rasterize(&mut self, font: &VectorFont, glyph: GlyphId, size: u32) -> Option<(CachedGlyph, Upload)> {
        let outline = font.outline(glyph, size as f32)?;
        let bounds = outline.px_bounds();
        let (width, height) = (bounds.width(), bounds.height());
        let largest = (PAGE_SIZE - 2 * PADDING) as f32;
        if !(width >= 1.0 && height >= 1.0 && width <= largest && height <= largest) {
            return None;
        }
        let (width, height) = (width as u32 + 2 * PADDING, height as u32 + 2 * PADDING);
        let mut coverage = vec![0; (width * height) as usize];
        outline.draw(|x, y, c| {
            let index = (y + PADDING) * width + x + PADDING;
            if let Some(pixel) = coverage.get_mut(index as usize) {
                *pixel = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        });
        let (page, x, y, is_new_page) = self.place(width, height);
        let offset = (bounds.min.x - PADDING as f32, bounds.min.y - PADDING as f32);
        Some((CachedGlyph { page, region: [x, y, width, height], offset }, Upload { is_new_page, coverage }))
    }

    /// Finds room for `width` x `height` pixels: the page, the place in it, and whether
    /// it is a new page. Glyphs are laid out in rows, as high as their tallest glyph.
    fn place(&mut self, width: u32, height: u32) -> (u64, u32, u32, bool) {
        if self.cursor.0 + width > PAGE_SIZE {
            self.cursor = (0, self.cursor.1 + self.row_height);
            self.row_height = 0;
        }
        let current = self.pages.last().copied().filter(|_| self.cursor.1 + height <= PAGE_SIZE);
        let page = current.unwrap_or_else(|| {
            self.next_page += 1;
            self.pages.push(self.next_page);
            self.cursor = (0, 0);
            self.row_height = 0;
            self.next_page
        });
        let (x, y) = self.cursor;
        self.cursor.0 += width;
        self.row_height = self.row_height.max(height);
        (page, x, y, current.is_none())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> VectorFont {
        VectorFont::parse(crate::host::render::font::tests::font_bytes()).unwrap()
    }

    #[test]
    fn glyphs_are_rasterized_once() {
        let (mut cache, font) = (GlyphCache::default(), font());
        let mut uploads = Vec::new();
        let mut get = |cache: &mut GlyphCache, c: char, size| {
            cache.get((7, &font), font.glyph(c), size, |glyph, upload| uploads.push((*glyph, upload)))
        };
        let glyph = get(&mut cache, 'A', 20).unwrap();
        // The square from (1, -10) to (11, 0), and a pixel around it.
        assert_eq!((glyph.region, glyph.offset), ([0, 0, 12, 12], (0.0, -11.0)));
        assert_eq!(get(&mut cache, 'A', 20), Some(glyph));
        assert_eq!(get(&mut cache, ' ', 20), None);
        let bigger = get(&mut cache, 'A', 40).unwrap();
        assert_eq!((bigger.page, bigger.region), (glyph.page, [12, 0, 22, 22]));
        cache.forget_font(8);
        assert_eq!(get(&mut cache, 'A', 20), Some(glyph));
        cache.forget_font(7);
        assert_ne!(get(&mut cache, 'A', 20), Some(glyph));

        assert_eq!(uploads.len(), 3);
        assert_eq!(uploads.iter().map(|(_, upload)| upload.is_new_page).collect::<Vec<_>>(), [true, false, false]);
        let coverage = &uploads[0].1.coverage;
        assert_eq!(coverage.len(), 144);
        assert_eq!([coverage[0], coverage[12 + 1], coverage[10 * 12 + 10], coverage[143]], [0, 255, 255, 0]);
    }

    #[test]
    fn pages_are_filled_then_dropped() {
        let mut cache = GlyphCache::default();
        assert_eq!(cache.place(1000, 10), (1, 0, 0, true));
        assert_eq!(cache.place(24, 30), (1, 1000, 0, false), "exactly the end of the row");
        assert_eq!(cache.place(10, 5), (1, 0, 30, false), "under the tallest of the row");
        assert_eq!(cache.place(500, 990), (1, 10, 30, false));
        assert_eq!(cache.place(500, 1000), (2, 0, 0, true));
        assert!(cache.begin_frame().is_empty());
        for _ in 0..MAX_PAGES {
            cache.place(PAGE_SIZE, PAGE_SIZE);
        }
        assert_eq!(cache.begin_frame(), [1, 2, 3, 4, 5, 6]);
        assert_eq!(cache.place(10, 10), (7, 0, 0, true), "a page number is never used again");
    }

    #[test]
    fn raster_sizes() {
        assert_eq!([raster_size(0.2), raster_size(15.6), raster_size(9000.0), raster_size(f64::NAN)], [1, 16, 256, 0]);
    }
}
