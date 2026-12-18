//! The shapes and their geometry.

use apica_common::operations::builtins::functions::Rgba;
use super::camera::Camera;

/// Outline of a shape drawn by the `Draw…At` shape builtins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeKind {
    Rectangle,
    Ellipse,
    /// The triangle of `Shape::points`.
    Triangle,
    /// A ring of radius `points[1][0]` and width `outline`, centred in the box, from
    /// the angle `points[0][0]` to `points[0][1]` (radians, clockwise on the screen).
    Arc,
}

/// Second colour of a rectangle (`APICA::DrawGradientRectangleAt`), `Shape::color` being
/// the first one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gradient {
    pub to: Rgba,
    /// From the top to the bottom rather than from the left to the right.
    pub vertical: bool,
}

/// A coloured shape: the rectangle (with corners rounded by `radius`) or the ellipse
/// inscribed in the box at `(x, y)` of size `width` x `height`, turned by `angle`
/// radians around the box's centre, or the triangle of `points` inside that box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    pub kind: ShapeKind,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub angle: f32,
    /// Width of the outline in logical pixels, `None` for a filled shape.
    pub outline: Option<f32>,
    pub color: Rgba,
    /// Corners of a triangle, from the box's top-left corner; zero for other shapes.
    pub points: [[f32; 2]; 3],
    /// Radius of the corners of a rectangle (at most half its smaller side when drawn).
    pub radius: f32,
    /// Edges of a triangle drawn without anti-aliasing, as bits (1: from the first
    /// corner to the second, 2: second to third, 4: third to first): the edges inside a
    /// polygon, shared by two of its triangles.
    pub inner_edges: u8,
    /// Gradient of a filled rectangle without rounded corners.
    pub gradient: Option<Gradient>,
}

/// Space left around a triangle in its box, so that its anti-aliased edges are not cut.
const TRIANGLE_MARGIN: f32 = 1.0;

impl Shape {
    /// Axis-aligned shape filling the box at `(x, y)`.
    pub const fn boxed(kind: ShapeKind, x: f32, y: f32, width: f32, height: f32, color: Rgba) -> Self {
        Self {
            kind,
            x,
            y,
            width,
            height,
            angle: 0.0,
            outline: None,
            color,
            points: [[0.0; 2]; 3],
            radius: 0.0,
            inner_edges: 0,
            gradient: None,
        }
    }

    /// Rectangle at `(x, y)` whose corners are rounded by `radius`.
    pub const fn rounded(x: f32, y: f32, width: f32, height: f32, radius: f32, color: Rgba) -> Self {
        Self { radius, ..Self::boxed(ShapeKind::Rectangle, x, y, width, height, color) }
    }

    /// Rectangle at `(x, y)` going from `color` to the colour of `gradient`.
    pub const fn shaded(x: f32, y: f32, width: f32, height: f32, color: Rgba, gradient: Gradient) -> Self {
        Self { gradient: Some(gradient), ..Self::boxed(ShapeKind::Rectangle, x, y, width, height, color) }
    }

    /// Ellipse of radii `rx` and `ry` centred on `(cx, cy)`.
    pub const fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, color: Rgba) -> Self {
        Self::boxed(ShapeKind::Ellipse, cx - rx, cy - ry, 2.0 * rx, 2.0 * ry, color)
    }

    /// Triangle of corners `corners`, in a box that holds it with a margin.
    pub fn triangle(corners: [[f32; 2]; 3], color: Rgba) -> Self {
        let min_x = corners.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min) - TRIANGLE_MARGIN;
        let min_y = corners.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min) - TRIANGLE_MARGIN;
        let max_x = corners.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max) + TRIANGLE_MARGIN;
        let max_y = corners.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max) + TRIANGLE_MARGIN;
        Self {
            points: corners.map(|[px, py]| [px - min_x, py - min_y]),
            ..Self::boxed(ShapeKind::Triangle, min_x, min_y, max_x - min_x, max_y - min_y, color)
        }
    }

    /// A triangle of a polygon, whose `inner_edges` are shared with other triangles.
    pub fn polygon_part(corners: [[f32; 2]; 3], inner_edges: u8, color: Rgba) -> Self {
        Self { inner_edges, ..Self::triangle(corners, color) }
    }

    /// Ring of radius `radius` and width `thickness` around `(cx, cy)`, from
    /// `start` to `end` radians (clockwise on the screen). A sector is the arc of
    /// half its radius, as wide as its radius.
    pub fn arc(cx: f32, cy: f32, radius: f32, start: f32, end: f32, thickness: f32, color: Rgba) -> Self {
        let outer = radius + thickness / 2.0 + TRIANGLE_MARGIN;
        let mut shape = Self::boxed(ShapeKind::Arc, cx - outer, cy - outer, 2.0 * outer, 2.0 * outer, color);
        shape.outline = Some(thickness);
        shape.points = [[start, end], [radius, 0.0], [0.0, 0.0]];
        shape
    }

    /// Whether the shape covers no area (a flat triangle), drawn as nothing.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn is_flat(&self) -> bool {
        let [a, b, c] = self.points;
        self.kind == ShapeKind::Triangle
            && ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() < f32::EPSILON
    }

    /// The shape seen through `camera`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn through(self, camera: &Camera) -> Self {
        let zoom = camera.zoom as f32;
        if self.kind == ShapeKind::Triangle && camera.angle != 0.0 {
            // The box of a triangle stays upright, and the triangles of a polygon keep
            // the same corners.
            let corners = self.points.map(|[px, py]| {
                let (x, y) = camera.to_screen(f64::from(self.x) + f64::from(px), f64::from(self.y) + f64::from(py));
                [x as f32, y as f32]
            });
            return Self {
                outline: self.outline.map(|t| t * zoom),
                inner_edges: self.inner_edges,
                ..Self::triangle(corners, self.color)
            };
        }
        let [x, y, width, height] = [self.x, self.y, self.width, self.height].map(f64::from);
        let [x, y, width, height] = camera.box_to_screen([x, y, width, height]);
        Self {
            x,
            y,
            width,
            height,
            angle: self.angle - camera.angle as f32,
            outline: self.outline.map(|t| t * zoom),
            // The angles of an arc do not change, its radius does.
            points: if self.kind == ShapeKind::Arc {
                [self.points[0], [self.points[1][0] * zoom, 0.0], [0.0, 0.0]]
            } else {
                self.points.map(|[px, py]| [px * zoom, py * zoom])
            },
            radius: self.radius * zoom,
            ..self
        }
    }

    /// Segment from `(x1, y1)` to `(x2, y2)`: a rectangle `thickness` wide, turned
    /// along the segment.
    pub fn line(x1: f32, y1: f32, x2: f32, y2: f32, thickness: f32, color: Rgba) -> Self {
        let (dx, dy) = (x2 - x1, y2 - y1);
        let length = dx.hypot(dy);
        let (cx, cy) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
        Self {
            angle: dy.atan2(dx),
            ..Self::boxed(ShapeKind::Rectangle, cx - length / 2.0, cy - thickness / 2.0, length, thickness, color)
        }
    }

    pub const fn outlined(self, thickness: f32) -> Self {
        Self { outline: Some(thickness), ..self }
    }
}
