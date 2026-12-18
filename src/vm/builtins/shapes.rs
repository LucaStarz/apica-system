//! Shapes and curves.

use apica_common::bytecodes::BuiltinFunctionBytecode;
use apica_common::constants::errors;
use apica_common::operations::builtins::functions::{arg, extract_color, extract_f64};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::Value;
use crate::host::{Host, Shape, ShapeKind};
use crate::host::render::drawing;
use crate::host::types::Gradient;
use super::arguments::{
    angle_arg, boolean, color, extract_bool, finite, invalid, length, list_items, null, points,
    positive, shape_args, shape_lengths,
};
use super::camera::visible_world;

/// Rectangles, circles, lines, polygons…
pub(super) fn shape_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::DrawRectangleAt => {
            let ([x, y, w, h], color) =
                shape_args(args, 2, ["x", "y", "width", "height"], "DrawRectangleAt")?;
            host.draw_shape(Shape::boxed(ShapeKind::Rectangle, x, y, w, h, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawRectangleOutlineAt => {
            let ([x, y, w, h, t], color) =
                shape_args(args, 2, ["x", "y", "width", "height", "thickness"], "DrawRectangleOutlineAt")?;
            host.draw_shape(Shape::boxed(ShapeKind::Rectangle, x, y, w, h, color).outlined(t));
            Ok(Element::init(Value::Null))
        }
        B::DrawCircleAt => {
            let ([x, y, r], color) = shape_args(args, 2, ["x", "y", "radius"], "DrawCircleAt")?;
            host.draw_shape(Shape::ellipse(x, y, r, r, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawCircleOutlineAt => {
            let ([x, y, r, t], color) =
                shape_args(args, 2, ["x", "y", "radius", "thickness"], "DrawCircleOutlineAt")?;
            host.draw_shape(Shape::ellipse(x, y, r, r, color).outlined(t));
            Ok(Element::init(Value::Null))
        }
        B::DrawEllipseAt => {
            let ([x, y, rx, ry], color) =
                shape_args(args, 2, ["x", "y", "radius_x", "radius_y"], "DrawEllipseAt")?;
            host.draw_shape(Shape::ellipse(x, y, rx, ry, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawEllipseOutlineAt => {
            let ([x, y, rx, ry, t], color) = shape_args(
                args,
                2,
                ["x", "y", "radius_x", "radius_y", "thickness"],
                "DrawEllipseOutlineAt",
            )?;
            host.draw_shape(Shape::ellipse(x, y, rx, ry, color).outlined(t));
            Ok(Element::init(Value::Null))
        }
        B::DrawLineAt => {
            let ([x1, y1, x2, y2, t], color) =
                shape_args(args, 4, ["x1", "y1", "x2", "y2", "thickness"], "DrawLineAt")?;
            host.draw_shape(Shape::line(x1, y1, x2, y2, t, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawTriangleAt => {
            let ([x1, y1, x2, y2, x3, y3], color) =
                shape_args(args, 6, ["x1", "y1", "x2", "y2", "x3", "y3"], "DrawTriangleAt")?;
            host.draw_shape(Shape::triangle([[x1, y1], [x2, y2], [x3, y3]], color));
            Ok(Element::init(Value::Null))
        }
        B::DrawTriangleOutlineAt => {
            let ([x1, y1, x2, y2, x3, y3, t], color) = shape_args(
                args,
                6,
                ["x1", "y1", "x2", "y2", "x3", "y3", "thickness"],
                "DrawTriangleOutlineAt",
            )?;
            host.draw_shape(Shape::triangle([[x1, y1], [x2, y2], [x3, y3]], color).outlined(t));
            Ok(Element::init(Value::Null))
        }
        B::DrawRoundedRectangleAt => {
            let ([x, y, w, h, r], color) =
                shape_args(args, 2, ["x", "y", "width", "height", "radius"], "DrawRoundedRectangleAt")?;
            host.draw_shape(Shape::rounded(x, y, w, h, r, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawRoundedRectangleOutlineAt => {
            let ([x, y, w, h, r, t], color) = shape_args(
                args,
                2,
                ["x", "y", "width", "height", "radius", "thickness"],
                "DrawRoundedRectangleOutlineAt",
            )?;
            host.draw_shape(Shape::rounded(x, y, w, h, r, color).outlined(t));
            Ok(Element::init(Value::Null))
        }

        B::DrawPixelAt => {
            let ([x, y], color) = shape_args(args, 2, ["x", "y"], "DrawPixelAt")?;
            host.draw_shape(Shape::boxed(ShapeKind::Rectangle, x, y, 1.0, 1.0, color));
            Ok(Element::init(Value::Null))
        }
        B::DrawPolygonAt => {
            let points = polygon_points(arg(args, 0, "DrawPolygonAt")?, "DrawPolygonAt")?;
            let color = extract_color(arg(args, 1, "DrawPolygonAt")?, "DrawPolygonAt")?;
            let parts = crate::host::render::polygon::triangulate(&points).map_err(|reason| {
                Signal::error(errors::ARGUMENT_ERROR, format!("Invalid polygon in `APICA::DrawPolygonAt`: {reason}"))
            })?;
            for (corners, inner_edges) in parts {
                host.draw_shape(Shape::polygon_part(corners, inner_edges, color));
            }
            Ok(Element::init(Value::Null))
        }
        B::DrawPolygonOutlineAt => {
            let name = "DrawPolygonOutlineAt";
            let points = polygon_points(arg(args, 0, name)?, name)?;
            let [thickness] = shape_lengths(args, 1, 0, ["thickness"], name)?;
            let color = extract_color(arg(args, 2, name)?, name)?;
            if points.len() > crate::host::render::polygon::MAX_POLYGON_POINTS {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid polygon in `APICA::{name}`: too many corners ({}, at most {})", points.len(), crate::host::render::polygon::MAX_POLYGON_POINTS),
                ));
            }
            let t = thickness as f32;
            for (i, &[x1, y1]) in points.iter().enumerate() {
                let [x2, y2] = points[(i + 1) % points.len()];
                host.draw_shape(Shape::line(x1, y1, x2, y2, t, color));
                // Round corners join the sides.
                host.draw_shape(Shape::ellipse(x1, y1, t / 2.0, t / 2.0, color));
            }
            Ok(Element::init(Value::Null))
        }
        B::DrawArcAt | B::DrawSectorAt => {
            let name = if bytecode == B::DrawArcAt { "DrawArcAt" } else { "DrawSectorAt" };
            let [x, y, radius] = shape_lengths(args, 0, 2, ["x", "y", "radius"], name)?;
            let start = angle_arg(args, 3, "start_angle", name)?;
            let end = angle_arg(args, 4, "end_angle", name)?;
            let (thickness, color_index) = if bytecode == B::DrawArcAt {
                (shape_lengths(args, 5, 0, ["thickness"], name)?[0], 6)
            } else {
                (0.0, 5)
            };
            let color = extract_color(arg(args, color_index, name)?, name)?;
            let (start, end) = (start as f32, end as f32);
            let shape = if bytecode == B::DrawArcAt {
                Shape::arc(x as f32, y as f32, radius as f32, start, end, thickness as f32, color)
            } else {
                Shape::arc(x as f32, y as f32, radius as f32 / 2.0, start, end, radius as f32, color)
            };
            host.draw_shape(shape);
            Ok(Element::init(Value::Null))
        }
        B::DrawGradientRectangleAt => {
            let name = "DrawGradientRectangleAt";
            let ([x, y, width, height], from) = shape_args(args, 2, ["x", "y", "width", "height"], name)?;
            let to = extract_color(arg(args, 5, name)?, name)?;
            let vertical = extract_bool(arg(args, 6, name)?, name)?;
            host.draw_shape(Shape::shaded(x, y, width, height, from, Gradient { to, vertical }));
            Ok(Element::init(Value::Null))
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// Corners of a polygon: the list `[x1, y1, x2, y2…]` of finite numbers.
pub(super) fn polygon_points(el: &Element, func_name: &str) -> Result<Vec<[f32; 2]>, Signal> {
    let invalid = |reason: &str| {
        Signal::error(errors::ARGUMENT_ERROR, format!("Invalid points in `APICA::{func_name}`: {reason}"))
    };
    let items = list_items(el, "points", func_name)?;
    if items.len() % 2 != 0 {
        return Err(invalid("expected an x and a y for each corner"));
    }
    let mut points = Vec::with_capacity(items.len() / 2);
    for pair in items.chunks(2) {
        let x = extract_f64(&Element::init(pair[0].clone()), func_name)?;
        let y = extract_f64(&Element::init(pair[1].clone()), func_name)?;
        if !(x.is_finite() && y.is_finite()) {
            return Err(invalid("expected finite numbers"));
        }
        points.push([x as f32, y as f32]);
    }
    Ok(points)
}

/// Most lines of `APICA::DrawGrid` on each axis.
const MAX_GRID_LINES: f64 = 4096.0;

fn draw_shapes(host: &mut dyn Host, shapes: Vec<Shape>) {
    for shape in shapes {
        host.draw_shape(shape);
    }
}

/// Lines through points, curves, rings, arrows, grids.
pub(super) fn curve_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {

        // Drawing.
        B::DrawPolylineAt | B::DrawSplineAt => {
            let points = points(args, 0, name)?;
            let thickness = length(args, 1, "thickness", name)?;
            let color = color(args, 2, name)?;
            let (points, closed) = if bytecode == B::DrawSplineAt {
                (drawing::spline_points(&points), false)
            } else {
                (points, boolean(args, 3, name)?)
            };
            draw_shapes(host, drawing::polyline(&points, thickness, color, closed));
            null()
        }
        B::DrawDashedLineAt => {
            let [x1, y1, x2, y2, thickness, dash, gap] =
                shape_lengths(args, 0, 4, ["x1", "y1", "x2", "y2", "thickness", "dash", "gap"], name)?;
            if dash <= 0.0 {
                return Err(invalid("dash", "expected a length above 0", name));
            }
            let color = color(args, 7, name)?;
            draw_shapes(host, drawing::dashed_line((x1, y1), (x2, y2), thickness, (dash, gap), color));
            null()
        }
        B::DrawBezierAt => {
            let [x1, y1, cx, cy, x2, y2, thickness] =
                shape_lengths(args, 0, 6, ["x1", "y1", "control x", "control y", "x2", "y2", "thickness"], name)?;
            let color = color(args, 7, name)?;
            let curve = drawing::bezier_points((x1, y1), (cx, cy), (x2, y2));
            draw_shapes(host, drawing::polyline(&curve, thickness, color, false));
            null()
        }
        B::DrawRingAt => {
            let [x, y, inner, outer] = shape_lengths(args, 0, 2, ["x", "y", "inner radius", "outer radius"], name)?;
            let (start, end) = (finite(args, 4, "start angle", name)?, finite(args, 5, "end angle", name)?);
            let color = color(args, 6, name)?;
            host.draw_shape(drawing::ring((x, y), (inner, outer), (start, end), color));
            null()
        }
        B::DrawArrowAt => {
            let [x1, y1, x2, y2, thickness, head] =
                shape_lengths(args, 0, 4, ["x1", "y1", "x2", "y2", "thickness", "head size"], name)?;
            let color = color(args, 6, name)?;
            draw_shapes(host, drawing::arrow((x1, y1), (x2, y2), thickness, head, color));
            null()
        }
        B::DrawGrid => {
            let cell = positive(args, 0, "cell", name)?;
            let color = color(args, 1, name)?;
            let [x, y, width, height] = visible_world(host);
            if width / cell > MAX_GRID_LINES || height / cell > MAX_GRID_LINES {
                return Err(invalid("cell", format!("{cell} draws too many lines on the screen: expected larger cells"), name));
            }
            // One pixel wide on the screen.
            let thickness = (1.0 / host.get_camera().zoom) as f32;
            let mut line = (x / cell).floor() * cell;
            while line <= x + width {
                host.draw_shape(Shape::line(line as f32, y as f32, line as f32, (y + height) as f32, thickness, color));
                line += cell;
            }
            let mut line = (y / cell).floor() * cell;
            while line <= y + height {
                host.draw_shape(Shape::line(x as f32, line as f32, (x + width) as f32, line as f32, thickness, color));
                line += cell;
            }
            null()
        }
        B::DrawGradientCircleAt => {
            let [x, y, radius] = shape_lengths(args, 0, 2, ["x", "y", "radius"], name)?;
            let (inner, outer) = (color(args, 3, name)?, color(args, 4, name)?);
            draw_shapes(host, drawing::gradient_disc((x, y), radius, inner, outer));
            null()
        }
        _ => unreachable!("routed by the caller"),
    }
}
