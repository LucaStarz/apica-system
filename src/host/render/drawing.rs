//! Drawings made of the shapes the renderer knows (`Shape`): lines through points, dashed
//! lines, curves, arrows, rings, discs going from one colour to another.

use crate::host::render::effects::mix;
use crate::host::types::{Rgba, Shape};

/// Most segments of a drawing: a longer one is cut short.
pub const MAX_SEGMENTS: usize = 100_000;
/// Segments of a curve between two of its points.
const CURVE_STEPS: usize = 24;
/// Rings of a disc going from one colour to another.
const GRADIENT_RINGS: usize = 32;

type Point = (f64, f64);

/// The segments from point to point, with a disc on each joint so that the line has no gap
/// where it turns.
pub fn polyline(points: &[Point], thickness: f64, color: Rgba, closed: bool) -> Vec<Shape> {
    let mut shapes = Vec::new();
    if points.len() < 2 {
        return shapes;
    }
    let pairs = points.windows(2).map(|pair| (pair[0], pair[1]));
    let closing = closed.then(|| (points[points.len() - 1], points[0]));
    let radius = (thickness / 2.0) as f32;
    for (i, (a, b)) in pairs.chain(closing).take(MAX_SEGMENTS).enumerate() {
        shapes.push(Shape::line(a.0 as f32, a.1 as f32, b.0 as f32, b.1 as f32, thickness as f32, color));
        // The joints only: the ends of an open line stay square.
        if (i > 0 || closed) && radius > 1.0 {
            shapes.push(Shape::ellipse(a.0 as f32, a.1 as f32, radius, radius, color));
        }
    }
    shapes
}

/// Dashes `dash` long, `gap` apart, from `a` to `b`.
pub fn dashed_line(a: Point, b: Point, thickness: f64, (dash, gap): (f64, f64), color: Rgba) -> Vec<Shape> {
    let length = (b.0 - a.0).hypot(b.1 - a.1);
    if length == 0.0 || dash <= 0.0 {
        return Vec::new();
    }
    let direction = ((b.0 - a.0) / length, (b.1 - a.1) / length);
    let at = |d: f64| (a.0 + direction.0 * d, a.1 + direction.1 * d);
    let mut shapes = Vec::new();
    let mut start = 0.0;
    while start < length && shapes.len() < MAX_SEGMENTS {
        let (from, to) = (at(start), at((start + dash).min(length)));
        shapes.push(Shape::line(from.0 as f32, from.1 as f32, to.0 as f32, to.1 as f32, thickness as f32, color));
        start += dash + gap;
    }
    shapes
}

/// The points of the quadratic Bézier curve from `a` to `b` pulled towards `control`.
pub fn bezier_points(a: Point, control: Point, b: Point) -> Vec<Point> {
    (0..=CURVE_STEPS)
        .map(|i| {
            let t = i as f64 / CURVE_STEPS as f64;
            let u = 1.0 - t;
            (
                u * u * a.0 + 2.0 * u * t * control.0 + t * t * b.0,
                u * u * a.1 + 2.0 * u * t * control.1 + t * t * b.1,
            )
        })
        .collect()
}

/// The points of the smooth curve through `points` (Catmull-Rom).
pub fn spline_points(points: &[Point]) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let at = |i: isize| points[i.clamp(0, points.len() as isize - 1) as usize];
    let mut curve = Vec::with_capacity(points.len() * CURVE_STEPS);
    for i in 0..points.len() as isize - 1 {
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        for step in 0..CURVE_STEPS {
            let t = step as f64 / CURVE_STEPS as f64;
            let (t2, t3) = (t * t, t * t * t);
            let blend = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (3.0 * b - a - 3.0 * c + d) * t3)
            };
            curve.push((blend(p0.0, p1.0, p2.0, p3.0), blend(p0.1, p1.1, p2.1, p3.1)));
        }
        if curve.len() >= MAX_SEGMENTS {
            break;
        }
    }
    curve.push(points[points.len() - 1]);
    curve
}

/// A line from `a` to `b` ending with a head `head` long at `b`.
pub fn arrow(a: Point, b: Point, thickness: f64, head: f64, color: Rgba) -> Vec<Shape> {
    let length = (b.0 - a.0).hypot(b.1 - a.1);
    if length == 0.0 {
        return Vec::new();
    }
    let direction = ((b.0 - a.0) / length, (b.1 - a.1) / length);
    let normal = (-direction.1, direction.0);
    // The line stops where the head starts.
    let head = head.min(length);
    let base = (b.0 - direction.0 * head, b.1 - direction.1 * head);
    let half = head / 2.0;
    let corners = [
        [b.0 as f32, b.1 as f32],
        [(base.0 + normal.0 * half) as f32, (base.1 + normal.1 * half) as f32],
        [(base.0 - normal.0 * half) as f32, (base.1 - normal.1 * half) as f32],
    ];
    let mut shapes = Vec::with_capacity(2);
    if head < length {
        shapes.push(Shape::line(a.0 as f32, a.1 as f32, base.0 as f32, base.1 as f32, thickness as f32, color));
    }
    shapes.push(Shape::triangle(corners, color));
    shapes
}

/// The ring between `inner` and `outer` around `centre`, from `start` to `end` radians.
pub fn ring(centre: Point, (inner, outer): (f64, f64), (start, end): (f64, f64), color: Rgba) -> Shape {
    let (inner, outer) = (inner.min(outer), inner.max(outer));
    Shape::arc(
        centre.0 as f32,
        centre.1 as f32,
        ((inner + outer) / 2.0) as f32,
        start as f32,
        end as f32,
        (outer - inner) as f32,
        color,
    )
}

/// A disc going from `inner` at its centre to `outer` on its edge: rings that touch, each of
/// its own colour.
pub fn gradient_disc(centre: Point, radius: f64, inner: Rgba, outer: Rgba) -> Vec<Shape> {
    if radius <= 0.0 {
        return Vec::new();
    }
    let width = radius / GRADIENT_RINGS as f64;
    let full = std::f32::consts::TAU;
    (0..GRADIENT_RINGS)
        .map(|i| {
            let color = mix(inner, outer, (i as f64 + 0.5) / GRADIENT_RINGS as f64);
            if i == 0 {
                Shape::ellipse(centre.0 as f32, centre.1 as f32, width as f32, width as f32, color)
            } else {
                let middle = (i as f64 + 0.5) * width;
                Shape::arc(centre.0 as f32, centre.1 as f32, middle as f32, 0.0, full, width as f32, color)
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::types::ShapeKind;

    const WHITE: Rgba = (255, 255, 255, 255);

    #[test]
    fn lines_through_points() {
        let points = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)];
        let open = polyline(&points, 4.0, WHITE, false);
        assert_eq!(open.iter().filter(|s| s.kind == ShapeKind::Rectangle).count(), 2);
        assert_eq!(open.iter().filter(|s| s.kind == ShapeKind::Ellipse).count(), 1);
        let closed = polyline(&points, 4.0, WHITE, true);
        assert_eq!(closed.iter().filter(|s| s.kind == ShapeKind::Rectangle).count(), 3);
        assert!(polyline(&points[..1], 4.0, WHITE, false).is_empty());
    }

    #[test]
    fn dashes() {
        let dashes = dashed_line((0.0, 0.0), (25.0, 0.0), 1.0, (5.0, 5.0), WHITE);
        assert_eq!(dashes.len(), 3);
        assert_eq!(dashes[2].width, 5.0);
        assert!(dashed_line((0.0, 0.0), (0.0, 0.0), 1.0, (5.0, 5.0), WHITE).is_empty());
    }

    #[test]
    fn curves_go_through_their_ends() {
        let curve = bezier_points((0.0, 0.0), (5.0, 10.0), (10.0, 0.0));
        assert_eq!(curve.first(), Some(&(0.0, 0.0)));
        assert_eq!(curve.last(), Some(&(10.0, 0.0)));
        assert!((curve[CURVE_STEPS / 2].1 - 5.0).abs() < 1e-9);

        let points = [(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)];
        let spline = spline_points(&points);
        assert_eq!(spline[0], points[0]);
        assert_eq!(spline[CURVE_STEPS], points[1]);
        assert_eq!(spline.last(), Some(&points[2]));
    }

    #[test]
    fn arrows_and_rings() {
        let shapes = arrow((0.0, 0.0), (20.0, 0.0), 2.0, 6.0, WHITE);
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0].width, 14.0);
        assert_eq!(ring((0.0, 0.0), (10.0, 6.0), (0.0, 1.0), WHITE).outline, Some(4.0));
        let disc = gradient_disc((0.0, 0.0), 32.0, WHITE, (0, 0, 0, 0));
        assert_eq!(disc.len(), GRADIENT_RINGS);
        assert!(disc[0].color.3 > disc[GRADIENT_RINGS - 1].color.3);
    }
}
