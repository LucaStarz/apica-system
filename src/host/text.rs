//! Layout of the text drawn by `APICA::DisplayTextAt`, shared by the renderer and
//! `APICA::MeasureTextWidth` / `MeasureTextHeight`: every glyph is a `size` x `size`
//! square, and `\n` starts a new line `size * LINE_SPACING` lower.

/// Distance between two lines, in glyph sizes.
pub const LINE_SPACING: f64 = 1.2;

/// Size of a glyph drawn at `size` (never below one logical pixel).
#[inline]
pub fn glyph_size(size: f64) -> f64 {
    size.max(1.0)
}

/// Width and height of `text` drawn at `size`, in logical pixels: the longest line,
/// and the lines from the top of the first to the bottom of the last. An empty text
/// is one empty line: `(0, size)`.
pub fn measure_text(text: &str, size: f64) -> (f64, f64) {
    let glyph = glyph_size(size);
    let mut lines = 0usize;
    let mut longest = 0usize;
    for line in text.split('\n') {
        lines += 1;
        longest = longest.max(line.chars().count());
    }
    (longest as f64 * glyph, glyph + (lines - 1) as f64 * glyph * LINE_SPACING)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_the_longest_line_and_every_line() {
        assert_eq!(measure_text("SCORE", 8.0), (40.0, 8.0));
        assert_eq!(measure_text("ab\nabcd\n", 10.0), (40.0, 10.0 + 2.0 * 12.0));
        assert_eq!(measure_text("", 8.0), (0.0, 8.0));
        assert_eq!(measure_text("é!", 0.5), (2.0, 1.0), "chars, and at least one pixel");
    }
}
