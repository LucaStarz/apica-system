//! Fonts: the TrueType and OpenType files `APICA::LoadFont` reads, and the characters
//! drawn in place of those a font does not have.

use ab_glyph::{Font, FontVec, GlyphId, OutlinedGlyph};
use std::path::Path;
use std::sync::Arc;

/// Whether `path` names a TrueType or OpenType file, rather than an image of glyphs.
pub fn is_vector_font_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ttf") || extension.eq_ignore_ascii_case("otf"))
}

/// A TrueType or OpenType font. Drawn at `size`, its tallest letters and its descenders
/// fit in `size` logical pixels. Copies share the same data.
#[derive(Clone)]
pub struct VectorFont(Arc<FontVec>);

impl VectorFont {
    pub fn parse(data: Vec<u8>) -> Result<Self, String> {
        let font = FontVec::try_from_vec(data).map_err(|_| "not a valid TrueType or OpenType font".to_string())?;
        let height = font.height_unscaled();
        if !(height.is_finite() && height > 0.0) {
            return Err("the font has no height".to_string());
        }
        Ok(Self(Arc::new(font)))
    }

    /// Glyph of `ch`, or of the closest character the font has.
    pub fn glyph(&self, ch: char) -> GlyphId {
        let simple = simplified(ch);
        [ch, simple, base_letter(simple), '?']
            .into_iter()
            .map(|c| self.0.glyph_id(c))
            .find(|id| id.0 != 0)
            .unwrap_or_default()
    }

    /// Distance from `ch` to the next character at `size`.
    pub fn advance(&self, ch: char, size: f64) -> f64 {
        let advance = f64::from(self.0.h_advance_unscaled(self.glyph(ch)));
        advance.max(0.0) * size / f64::from(self.0.height_unscaled())
    }

    /// Distance from the top of a line to its baseline at `size`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn ascent(&self, size: f64) -> f64 {
        f64::from(self.0.ascent_unscaled()) * size / f64::from(self.0.height_unscaled())
    }

    /// Outline of `glyph` at `size`, its origin being at `(0, 0)` on the baseline; `None`
    /// for a blank.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn outline(&self, glyph: GlyphId, size: f32) -> Option<OutlinedGlyph> {
        self.0.outline_glyph(glyph.with_scale(size))
    }
}

impl PartialEq for VectorFont {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for VectorFont {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "VectorFont({} glyphs)", self.0.glyph_count())
    }
}

/// The ASCII character a typographic one stands for, `ch` itself for the others.
pub fn simplified(ch: char) -> char {
    match ch {
        '\t' | '\u{A0}' | '\u{2009}' | '\u{202F}' => ' ',
        '‘' | '’' | '‚' | '′' => '\'',
        '“' | '”' | '„' | '″' => '"',
        '‐' | '‑' | '‒' | '–' | '—' | '−' => '-',
        '…' => '.',
        '•' => '·',
        _ => ch,
    }
}

/// Letters with the one they are drawn as when a font does not have them.
const BASE_LETTERS: &[(char, &str)] = &[
    ('A', "ÀÁÂÃÄÅĀĂĄÆ"),
    ('C', "ÇĆĈĊČ"),
    ('D', "ÐĎĐ"),
    ('E', "ÈÉÊËĒĔĖĘĚ"),
    ('G', "ĜĞĠĢ"),
    ('H', "ĤĦ"),
    ('I', "ÌÍÎÏĨĪĬĮİ"),
    ('J', "Ĵ"),
    ('K', "Ķ"),
    ('L', "ĹĻĽĿŁ"),
    ('N', "ÑŃŅŇŊ"),
    ('O', "ÒÓÔÕÖØŌŎŐŒ"),
    ('R', "ŔŖŘ"),
    ('S', "ŚŜŞŠȘẞ"),
    ('T', "ŢŤŦȚ"),
    ('U', "ÙÚÛÜŨŪŬŮŰŲ"),
    ('W', "Ŵ"),
    ('Y', "ÝŶŸ"),
    ('Z', "ŹŻŽ"),
    ('i', "ı"),
    ('s', "ß"),
];

/// `ch` without its accent (`é` gives `e`), `ch` itself when it has none.
pub fn base_letter(ch: char) -> char {
    let find = |ch: char| BASE_LETTERS.iter().find(|(_, letters)| letters.contains(ch)).map(|(base, _)| *base);
    if let Some(base) = find(ch) {
        return base;
    }
    let mut upper = ch.to_uppercase();
    match (upper.next().and_then(find), upper.next()) {
        (Some(base), None) if !ch.is_ascii() => base.to_ascii_lowercase(),
        _ => ch,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A TrueType font of 1000 units per em, 800 above the baseline and 200 below: `A`
    /// (600 wide) is a full square of 500, `i` (300 wide) and the space (250) are blank,
    /// and the missing glyph is 1000 wide.
    pub(crate) fn font_bytes() -> Vec<u8> {
        fn be16(values: &[i32]) -> Vec<u8> {
            values.iter().flat_map(|v| (*v as u16).to_be_bytes()).collect()
        }
        // A square from (50, 0) to (550, 500).
        let mut glyf = be16(&[1, 50, 0, 550, 500, 3, 0]);
        glyf.extend([1, 1, 1, 1]);
        glyf.extend(be16(&[50, 0, 500, 0, 0, 500, 0, -500]));
        // Glyphs: 0 missing, 1 `A`, 2 `i`, 3 space; only `A` has an outline.
        let loca = be16(&[0, 0, (glyf.len() / 2) as i32, (glyf.len() / 2) as i32, (glyf.len() / 2) as i32]);
        let head = [be16(&[1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, 1000]), vec![0; 16], be16(&[0, 0, 600, 500, 0, 8, 2, 0, 0])].concat();
        let hhea = be16(&[1, 0, 800, -200, 0, 1000, 0, 0, 1000, 1, 0, 0, 0, 0, 0, 0, 0, 4]);
        let hmtx = be16(&[1000, 0, 600, 50, 300, 0, 250, 0]);
        let maxp = be16(&[1, 0, 4, 4, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
        // Format 4: a segment for each character, then the last one.
        let cmap = be16(&[
            0, 1, 3, 1, 0, 12, 4, 48, 0, 8, 8, 2, 0, 32, 65, 105, 0xFFFF, 0, 32, 65, 105, 0xFFFF, 3 - 32, 1 - 65,
            2 - 105, 1, 0, 0, 0, 0,
        ]);
        let tables = [
            (b"cmap", cmap),
            (b"glyf", glyf),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
            (b"maxp", maxp),
        ];
        let mut font = be16(&[1, 0, tables.len() as i32, 64, 2, 48]);
        let mut offset = 12 + 16 * tables.len();
        for (tag, data) in &tables {
            font.extend(*tag);
            font.extend([0; 4]);
            font.extend((offset as u32).to_be_bytes());
            font.extend((data.len() as u32).to_be_bytes());
            offset += data.len().next_multiple_of(4);
        }
        for (_, mut data) in tables {
            data.resize(data.len().next_multiple_of(4), 0);
            font.extend(data);
        }
        font
    }

    #[test]
    fn font_files() {
        assert!(is_vector_font_path("fonts/a.ttf") && is_vector_font_path("a.OTF"));
        assert!(!is_vector_font_path("a.png") && !is_vector_font_path("ttf") && !is_vector_font_path("a.ttf/b"));

        let font = VectorFont::parse(font_bytes()).unwrap();
        assert_eq!(font.clone(), font);
        assert_eq!([font.advance('A', 10.0), font.advance('i', 10.0), font.advance(' ', 10.0)], [6.0, 3.0, 2.5]);
        assert_eq!(font.ascent(10.0), 8.0);
        assert_eq!(font.advance('É', 10.0), 10.0, "neither É, E nor ?: the missing glyph");
        assert_eq!(font.glyph('À'), font.glyph('A'));
        assert_eq!(font.glyph('\u{A0}'), font.glyph(' '));
        let bounds = font.outline(font.glyph('A'), 100.0).unwrap().px_bounds();
        assert_eq!([bounds.min.x, bounds.min.y, bounds.max.x, bounds.max.y], [5.0, -50.0, 55.0, 0.0]);
        assert!(font.outline(font.glyph('i'), 100.0).is_none());

        assert!(VectorFont::parse(b"not a font".to_vec()).is_err());
        assert!(VectorFont::parse(Vec::new()).is_err());
        assert!(VectorFont::parse(font_bytes()[..100].to_vec()).is_err());
    }

    #[test]
    fn replaced_characters() {
        let bases: String = "éÀçÑœßŁşẞaZ?語".chars().map(base_letter).collect();
        assert_eq!(bases, "eAcNosLsSaZ?語");
        let simple: String = "l’été—…«".chars().map(simplified).collect();
        assert_eq!(simple, "l'été-.«");
    }
}
