//! Layout of the text drawn by `APICA::DisplayTextAt`, shared by the renderer and
//! `APICA::MeasureTextWidth` / `MeasureTextHeight`: every glyph is a `size` x `size`
//! square, and `\n` starts a new line `size * LINE_SPACING` lower.

use apica_common::constants::text_align::ApicaTextAlign;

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

/// `text` with line breaks added so that no line is wider than `max_width` at `size`:
/// between words when possible, inside a word wider than a line otherwise (a line holds
/// at least one character). The spaces where a line breaks are dropped.
pub fn wrap_text(text: &str, max_width: f64, size: f64) -> String {
    let columns = ((max_width / glyph_size(size)) as usize).max(1);
    let mut wrapped = String::with_capacity(text.len());
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            wrapped.push('\n');
        }
        // Characters on the current line, and spaces waiting for the next word.
        let mut used = 0;
        let mut spaces = 0;
        for (j, word) in line.split(' ').enumerate() {
            spaces += usize::from(j > 0);
            let length = word.chars().count();
            if length == 0 {
                continue;
            }
            if used + spaces + length <= columns {
                wrapped.extend(std::iter::repeat_n(' ', spaces));
                used += spaces;
            } else if used > 0 {
                wrapped.push('\n');
                used = 0;
            }
            for c in word.chars() {
                if used == columns {
                    wrapped.push('\n');
                    used = 0;
                }
                wrapped.push(c);
                used += 1;
            }
            spaces = 0;
        }
    }
    wrapped
}

/// The lines of `text`, each with its top-left corner from the point the text is aligned
/// on.
pub fn align_lines(text: &str, size: f64, align: ApicaTextAlign) -> impl Iterator<Item = (f64, f64, &str)> {
    let glyph = glyph_size(size);
    text.split('\n').enumerate().map(move |(i, line)| {
        let width = line.chars().count() as f64 * glyph;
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

    #[test]
    fn wraps_between_words() {
        assert_eq!(wrap_text("the quick brown fox", 80.0, 8.0), "the quick\nbrown fox");
        assert_eq!(wrap_text("one two", 56.0, 8.0), "one two", "a line exactly as wide");
        assert_eq!(wrap_text("a  b", 100.0, 8.0), "a  b", "spaces inside a line are kept");
        assert_eq!(wrap_text("ab   cd", 24.0, 8.0), "ab\ncd");
        assert_eq!(wrap_text("abcdefgh ij", 24.0, 8.0), "abc\ndef\ngh\nij", "a word wider than a line is cut");
        assert_eq!(wrap_text("a\n\nbc d", 16.0, 8.0), "a\n\nbc\nd", "the line breaks of the text are kept");
        assert_eq!(wrap_text("abc", 0.0, 8.0), "a\nb\nc", "at least one character a line");
        assert_eq!(wrap_text("", 80.0, 8.0), "");
        assert_eq!(wrap_text("éà ü", 16.0, 8.0), "éà\nü");
    }

    #[test]
    fn aligns_every_line() {
        let lines = |align| align_lines("abcd\nab", 10.0, align).collect::<Vec<_>>();
        assert_eq!(lines(ApicaTextAlign::Left), [(0.0, 0.0, "abcd"), (0.0, 12.0, "ab")]);
        assert_eq!(lines(ApicaTextAlign::Center), [(-20.0, 0.0, "abcd"), (-10.0, 12.0, "ab")]);
        assert_eq!(lines(ApicaTextAlign::Right), [(-40.0, 0.0, "abcd"), (-20.0, 12.0, "ab")]);
    }

    #[test]
    fn measures_the_longest_line_and_every_line() {
        assert_eq!(measure_text("SCORE", 8.0), (40.0, 8.0));
        assert_eq!(measure_text("ab\nabcd\n", 10.0), (40.0, 10.0 + 2.0 * 12.0));
        assert_eq!(measure_text("", 8.0), (0.0, 8.0));
        assert_eq!(measure_text("é!", 0.5), (2.0, 1.0), "chars, and at least one pixel");
    }
}
