//! Layout of the text drawn by `APICA::DisplayTextAt`, shared by the renderer and
//! `APICA::MeasureTextWidth` / `MeasureTextHeight`. Every glyph of the built-in font and
//! of a font loaded from an image is a `size` x `size` square; those of a
//! [`VectorFont`] have their own width. `\n` starts a new line `size * LINE_SPACING`
//! lower.

use crate::host::render::font::VectorFont;
use apica_common::constants::graphics::text_align::ApicaTextAlign;

/// Distance between two lines, in glyph sizes.
pub const LINE_SPACING: f64 = 1.2;

/// Part of the size of a glyph a line can be wider than its limit by: sums of floats are
/// not exact.
const WIDTH_TOLERANCE: f64 = 1e-6;

/// Size of a glyph drawn at `size` (never below one logical pixel).
#[inline]
pub fn glyph_size(size: f64) -> f64 {
    size.max(1.0)
}

/// Distance from `ch` to the next character, drawn at `size` with `font` (`None`: a font
/// of square glyphs).
pub fn advance(font: Option<&VectorFont>, ch: char, size: f64) -> f64 {
    let size = glyph_size(size);
    font.map_or(size, |font| font.advance(ch, size))
}

/// Width of `line`, which has no line break.
fn line_width(font: Option<&VectorFont>, line: &str, size: f64) -> f64 {
    match font {
        None => line.chars().count() as f64 * glyph_size(size),
        Some(_) => line.chars().map(|c| advance(font, c, size)).sum(),
    }
}

/// Width and height of `text` drawn at `size`, in logical pixels: the longest line,
/// and the lines from the top of the first to the bottom of the last. An empty text
/// is one empty line: `(0, size)`.
pub fn measure_text(font: Option<&VectorFont>, text: &str, size: f64) -> (f64, f64) {
    let glyph = glyph_size(size);
    let mut lines = 0usize;
    let mut longest = 0.0f64;
    for line in text.split('\n') {
        lines += 1;
        longest = longest.max(line_width(font, line, size));
    }
    (longest, glyph + (lines - 1) as f64 * glyph * LINE_SPACING)
}

/// What ends a text cut by [`truncate_text`].
pub const ELLIPSIS: &str = "...";

/// `text` cut so that its longest line is not wider than `max_width` at `size`, with
/// [`ELLIPSIS`] at the end of the lines that were cut. A line too narrow even for the
/// ellipsis keeps what fits of it.
pub fn truncate_text(font: Option<&VectorFont>, text: &str, max_width: f64, size: f64) -> String {
    let limit = max_width + glyph_size(size) * WIDTH_TOLERANCE;
    let lines = text.split('\n').map(|line| {
        if line_width(font, line, size) <= limit {
            return line.to_string();
        }
        let ellipsis = line_width(font, ELLIPSIS, size);
        let (mark, room) = if ellipsis <= limit { (ELLIPSIS, limit - ellipsis) } else { ("", limit) };
        let mut kept = String::new();
        let mut width = 0.0;
        for c in line.chars() {
            width += advance(font, c, size);
            if width > room {
                break;
            }
            kept.push(c);
        }
        // No space before the ellipsis.
        let kept = kept.trim_end();
        format!("{kept}{mark}")
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// `text` with line breaks added so that no line is wider than `max_width` at `size`:
/// between words when possible, inside a word wider than a line otherwise (a line holds
/// at least one character). The spaces where a line breaks are dropped.
pub fn wrap_text(font: Option<&VectorFont>, text: &str, max_width: f64, size: f64) -> String {
    let limit = max_width + glyph_size(size) * WIDTH_TOLERANCE;
    let space = advance(font, ' ', size);
    let mut wrapped = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            wrapped.push('\n');
        }
        // Width of the current line, and spaces waiting for the next word.
        let mut used = 0.0;
        let mut is_empty = true;
        let mut spaces = 0;
        for (j, word) in line.split(' ').enumerate() {
            spaces += usize::from(j > 0);
            if word.is_empty() {
                continue;
            }
            let gap = spaces as f64 * space;
            if used + gap + line_width(font, word, size) <= limit {
                wrapped.extend(std::iter::repeat_n(' ', spaces));
                used += gap;
            } else if !is_empty {
                wrapped.push('\n');
                used = 0.0;
                is_empty = true;
            }
            for c in word.chars() {
                let width = advance(font, c, size);
                if !is_empty && used + width > limit {
                    wrapped.push('\n');
                    used = 0.0;
                }
                wrapped.push(c);
                used += width;
                is_empty = false;
            }
            spaces = 0;
        }
    }
    wrapped
}

/// The lines of `text`, each with its top-left corner from the point the text is aligned
/// on.
pub fn align_lines<'a>(
    font: Option<&VectorFont>,
    text: &'a str,
    size: f64,
    align: ApicaTextAlign,
) -> impl Iterator<Item = (f64, f64, &'a str)> {
    let glyph = glyph_size(size);
    text.split('\n').enumerate().map(move |(i, line)| {
        let width = line_width(font, line, size);
        let x = match align {
            ApicaTextAlign::Left => 0.0,
            ApicaTextAlign::Center => -width / 2.0,
            ApicaTextAlign::Right => -width,
        };
        (x, i as f64 * glyph * LINE_SPACING, line)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vector_font() -> VectorFont {
        VectorFont::parse(crate::host::render::font::tests::font_bytes()).unwrap()
    }

    #[test]
    fn wraps_between_words() {
        let wrap = |text, max_width| wrap_text(None, text, max_width, 8.0);
        assert_eq!(wrap("the quick brown fox", 80.0), "the quick\nbrown fox");
        assert_eq!(wrap("one two", 56.0), "one two", "a line exactly as wide");
        assert_eq!(wrap("a  b", 100.0), "a  b", "spaces inside a line are kept");
        assert_eq!(wrap("ab   cd", 24.0), "ab\ncd");
        assert_eq!(wrap("abcdefgh ij", 24.0), "abc\ndef\ngh\nij", "a word wider than a line is cut");
        assert_eq!(wrap("a\n\nbc d", 16.0), "a\n\nbc\nd", "the line breaks of the text are kept");
        assert_eq!(wrap("abc", 0.0), "a\nb\nc", "at least one character a line");
        assert_eq!(wrap("", 80.0), "");
        assert_eq!(wrap("éà ü", 16.0), "éà\nü");
        assert_eq!(wrap_text(None, "0123456789", 10.0 * 8.1, 8.1), "0123456789", "sums of floats are not exact");
    }

    #[test]
    fn aligns_every_line() {
        let lines = |align| align_lines(None, "abcd\nab", 10.0, align).collect::<Vec<_>>();
        assert_eq!(lines(ApicaTextAlign::Left), [(0.0, 0.0, "abcd"), (0.0, 12.0, "ab")]);
        assert_eq!(lines(ApicaTextAlign::Center), [(-20.0, 0.0, "abcd"), (-10.0, 12.0, "ab")]);
        assert_eq!(lines(ApicaTextAlign::Right), [(-40.0, 0.0, "abcd"), (-20.0, 12.0, "ab")]);
    }

    #[test]
    fn measures_the_longest_line_and_every_line() {
        assert_eq!(measure_text(None, "SCORE", 8.0), (40.0, 8.0));
        assert_eq!(measure_text(None, "ab\nabcd\n", 10.0), (40.0, 10.0 + 2.0 * 12.0));
        assert_eq!(measure_text(None, "", 8.0), (0.0, 8.0));
        assert_eq!(measure_text(None, "é!", 0.5), (2.0, 1.0), "chars, and at least one pixel");
    }

    #[test]
    fn vector_fonts_have_their_own_widths() {
        let font = vector_font();
        let font = Some(&font);
        // `A` is 6 wide at size 10, `i` 3 and a space 2.5.
        assert_eq!(measure_text(font, "iA i\nAA", 10.0), (14.5, 22.0));
        assert_eq!(measure_text(font, "i", 0.1), (0.3, 1.0), "at least one pixel high");
        assert_eq!(wrap_text(font, "ii ii A", 14.5, 10.0), "ii ii\nA");
        assert_eq!(wrap_text(font, "AAii", 12.0, 10.0), "AA\nii");
        let lines: Vec<_> = align_lines(font, "AA\ni", 10.0, ApicaTextAlign::Right).collect();
        assert_eq!(lines, [(-12.0, 0.0, "AA"), (-3.0, 12.0, "i")]);
    }

    #[test]
    fn truncated_texts() {
        // Squares of 10 pixels.
        assert_eq!(truncate_text(None, "Hello", 50.0, 10.0), "Hello");
        assert_eq!(truncate_text(None, "Hello world", 80.0, 10.0), "Hello...");
        assert_eq!(truncate_text(None, "Hello world\nab", 70.0, 10.0), "Hell...\nab");
        assert_eq!(truncate_text(None, "Hello", 20.0, 10.0), "He");
    }
}
