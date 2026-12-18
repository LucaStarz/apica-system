//! Collisions, moves, paths and spatial grids.

use std::collections::HashSet;
use apica_common::bytecodes::{BuiltinFunctionBytecode, TypeBytecode};
use apica_common::constants::errors;
use apica_common::constants::geometry::move_result::{MOVE_RESULT_FIELDS, MOVE_RESULT_STRUCT_NAME};
use apica_common::operations::builtins::functions::{
    arg, extract_f64, extract_u64, float_args, uint_value,
};
use apica_common::results::{Element, OperationResult, Signal};
use apica_common::values::{ListValue, StructValue, Text, TypeValue, Value};
use crate::host::{Host, geometry};
use crate::host::geometry::grid::{MAX_GRIDS, SpatialGrid};
use crate::host::render::images::{PlacedFrame, frames_collide};
use super::arguments::{
    bool_value, finite, invalid, list_items, list_of, null, positive, shape_lengths, uint,
};
use super::shapes::polygon_points;
use super::sprites::frame_of;

/// `APICA::MoveResult` instance.
pub(crate) fn move_result_value(moved: geometry::Moved) -> Value {
    let values = [
        Value::Float(Some(moved.x)),
        Value::Float(Some(moved.y)),
        Value::Boolean(Some(moved.hit_left)),
        Value::Boolean(Some(moved.hit_right)),
        Value::Boolean(Some(moved.hit_top)),
        Value::Boolean(Some(moved.hit_bottom)),
    ];
    let fields = MOVE_RESULT_FIELDS.iter().zip(values).map(|(&(name, _), value)| (Text::from(name), value)).collect();
    Value::Struct(Box::new(StructValue { name: MOVE_RESULT_STRUCT_NAME.into(), fields: Some(fields) }))
}

/// Arguments of a collision builtin: `coords` lists the `(first, count)` runs of
/// coordinates (any float); the other arguments are sizes or radii, never negative.
pub(crate) fn collision_args<const N: usize>(
    args: &[Element],
    coords: &[(usize, usize)],
    names: [&str; N],
    func_name: &str,
) -> Result<[f64; N], Signal> {
    let mut values = [0.0; N];
    for (i, value) in values.iter_mut().enumerate() {
        let v = extract_f64(arg(args, i, func_name)?, func_name)?;
        let is_coord = coords.iter().any(|&(first, count)| (first..first + count).contains(&i));
        if !is_coord && (v.is_nan() || v < 0.0) {
            return Err(Signal::error(
                errors::ARGUMENT_ERROR,
                format!("Invalid {} `{v}` in `APICA::{func_name}`: expected a positive number", names[i]),
            ));
        }
        *value = v;
    }
    Ok(values)
}

/// Collisions, moves stopped by obstacles, paths.
pub(super) fn collision_functions(
    bytecode: BuiltinFunctionBytecode,
    args: &[Element],
    _host: &mut dyn Host,
) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    match bytecode {

        B::CheckRectsCollision => {
            let [x1, y1, w1, h1, x2, y2, w2, h2] = collision_args(
                args,
                &[(0, 2), (4, 2)],
                ["x1", "y1", "width1", "height1", "x2", "y2", "width2", "height2"],
                "CheckRectsCollision",
            )?;
            bool_value(x1 < x2 + w2 && x2 < x1 + w1 && y1 < y2 + h2 && y2 < y1 + h1)
        }
        B::CheckCirclesCollision => {
            let [x1, y1, r1, x2, y2, r2] = collision_args(
                args,
                &[(0, 2), (3, 2)],
                ["x1", "y1", "radius1", "x2", "y2", "radius2"],
                "CheckCirclesCollision",
            )?;
            bool_value((x2 - x1).hypot(y2 - y1) < r1 + r2)
        }
        B::CheckCircleRectCollision => {
            let [cx, cy, r, x, y, w, h] = collision_args(
                args,
                &[(0, 2), (3, 2)],
                ["cx", "cy", "radius", "x", "y", "width", "height"],
                "CheckCircleRectCollision",
            )?;
            // Distance from the centre to the closest point of the rectangle.
            let (nx, ny) = (cx.clamp(x, x + w), cy.clamp(y, y + h));
            bool_value((cx - nx).hypot(cy - ny) < r)
        }
        B::IsPointInRect => {
            let [px, py, x, y, w, h] =
                collision_args(args, &[(0, 4)], ["px", "py", "x", "y", "width", "height"], "IsPointInRect")?;
            bool_value(x <= px && px < x + w && y <= py && py < y + h)
        }
        B::IsPointInCircle => {
            let [px, py, cx, cy, r] =
                collision_args(args, &[(0, 4)], ["px", "py", "cx", "cy", "radius"], "IsPointInCircle")?;
            bool_value((px - cx).hypot(py - cy) <= r)
        }

        B::CheckLinesCollision => {
            let [ax1, ay1, ax2, ay2, bx1, by1, bx2, by2] = float_args(args, "CheckLinesCollision")?;
            bool_value(geometry::segments_cross([(ax1, ay1), (ax2, ay2)], [(bx1, by1), (bx2, by2)]))
        }
        B::CheckLineRectCollision => {
            let [x1, y1, x2, y2, x, y, w, h] = collision_args(
                args,
                &[(0, 6)],
                ["x1", "y1", "x2", "y2", "x", "y", "width", "height"],
                "CheckLineRectCollision",
            )?;
            bool_value(geometry::segment_enters_rect([(x1, y1), (x2, y2)], (x, y, w, h)))
        }
        B::IsPointInPolygon => {
            let name = "IsPointInPolygon";
            let px = extract_f64(arg(args, 0, name)?, name)?;
            let py = extract_f64(arg(args, 1, name)?, name)?;
            let points = polygon_points(arg(args, 2, name)?, name)?;
            bool_value(geometry::polygon_contains(&points, (px, py)))
        }
        B::MoveRect => {
            let name = "MoveRect";
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let dx = extract_f64(arg(args, 4, name)?, name)?;
            let dy = extract_f64(arg(args, 5, name)?, name)?;
            if ![x, y, width, height, dx, dy].iter().all(|v| v.is_finite()) {
                return Err(Signal::error(
                    errors::ARGUMENT_ERROR,
                    format!("Invalid move in `APICA::{name}`: expected finite numbers"),
                ));
            }
            let obstacles = rectangles(arg(args, 6, name)?, "obstacles", name)?;
            let moved = geometry::move_rect((x, y, width, height), (dx, dy), &obstacles);
            Ok(Element::init(move_result_value(moved)))
        }

        B::MoveRectInTilemap => {
            let name = "MoveRectInTilemap";
            let [x, y, width, height] = shape_lengths(args, 0, 2, ["x", "y", "width", "height"], name)?;
            let dx = extract_f64(arg(args, 4, name)?, name)?;
            let dy = extract_f64(arg(args, 5, name)?, name)?;
            let tiles = list_items(arg(args, 6, name)?, "tiles", name)?;
            let columns = extract_u64(arg(args, 7, name)?, name)?;
            let tile_width = extract_f64(arg(args, 8, name)?, name)?;
            let tile_height = extract_f64(arg(args, 9, name)?, name)?;
            let solid = list_items(arg(args, 10, name)?, "solid tiles", name)?;
            let invalid = |reason: String| {
                Signal::error(errors::ARGUMENT_ERROR, format!("Invalid move in `APICA::{name}`: {reason}"))
            };
            if ![x, y, width, height, dx, dy].iter().all(|v| v.is_finite()) {
                return Err(invalid("expected finite numbers".to_string()));
            }
            if ![tile_width, tile_height].iter().all(|v| v.is_finite() && *v > 0.0) {
                return Err(invalid(format!("the tiles cannot be {tile_width} x {tile_height}")));
            }
            if columns == 0 {
                return Err(invalid("expected at least one column".to_string()));
            }
            if !(tiles.len() as u64).is_multiple_of(columns) {
                return Err(invalid(format!("{} tiles do not fill rows of {columns}", tiles.len())));
            }
            let solid = solid.iter().map(|v| tile(v, name)).collect::<Result<HashSet<i128>, Signal>>()?;
            let map = geometry::TileGrid {
                columns: columns as usize,
                rows: (tiles.len() as u64 / columns) as usize,
                tile: (tile_width, tile_height),
            };
            let mut obstacles = Vec::new();
            for (index, rectangle) in map.cells_on_the_way((x, y, width, height), (dx, dy)) {
                if solid.contains(&tile(&tiles[index], name)?) {
                    obstacles.push(rectangle);
                }
            }
            let moved = geometry::move_rect((x, y, width, height), (dx, dy), &obstacles);
            Ok(Element::init(move_result_value(moved)))
        }
        B::FindPath => {
            let name = "FindPath";
            let tiles = list_items(arg(args, 0, name)?, "tiles", name)?;
            let columns = extract_u64(arg(args, 1, name)?, name)?;
            let start = extract_u64(arg(args, 2, name)?, name)?;
            let end = extract_u64(arg(args, 3, name)?, name)?;
            let solid = list_items(arg(args, 4, name)?, "solid tiles", name)?;
            let invalid = |reason: String| {
                Signal::error(errors::ARGUMENT_ERROR, format!("Invalid path in `APICA::{name}`: {reason}"))
            };
            if columns == 0 {
                return Err(invalid("expected at least one column".to_string()));
            }
            if !(tiles.len() as u64).is_multiple_of(columns) {
                return Err(invalid(format!("{} tiles do not fill rows of {columns}", tiles.len())));
            }
            let cell = |index: u64| {
                usize::try_from(index)
                    .ok()
                    .filter(|&i| i < tiles.len())
                    .ok_or_else(|| invalid(format!("there is no tile `{index}` among the {} tiles", tiles.len())))
            };
            let ends = (cell(start)?, cell(end)?);
            let solid = solid.iter().map(|v| tile(v, name)).collect::<Result<HashSet<i128>, Signal>>()?;
            let is_solid: Vec<bool> = tiles
                .iter()
                .map(|value| Ok(solid.contains(&tile(value, name)?)))
                .collect::<Result<_, Signal>>()?;
            let path = geometry::find_path(columns as usize, tiles.len(), ends, |i| is_solid[i]);
            Ok(Element::init(Value::List(Box::new(ListValue {
                items: Some(path.unwrap_or_default().into_iter().map(|i| Value::UnsignedInteger(Some(i as u64))).collect()),
                r#type: TypeValue::new(TypeBytecode::UnsignedInt, false),
            }))))
        }
        _ => unreachable!("routed by the caller"),
    }
}

/// A tile of a map: an integer.
pub(super) fn tile(value: &Value, func_name: &str) -> Result<i128, Signal> {
    match value {
        Value::Integer(Some(v)) => Ok(i128::from(*v)),
        Value::UnsignedInteger(Some(v)) => Ok(i128::from(*v)),
        _ => Err(Signal::error(
            errors::ARGUMENT_ERROR,
            format!("Invalid tile in `APICA::{func_name}`: expected tiles that are integers"),
        )),
    }
}

/// The rectangles of the list argument `what`: `[x, y, width, height, x…]`, finite
/// numbers.
pub(crate) fn rectangles(el: &Element, what: &str, func_name: &str) -> Result<Vec<[f64; 4]>, Signal> {
    let invalid = |reason: &str| {
        Signal::error(errors::ARGUMENT_ERROR, format!("Invalid {what} in `APICA::{func_name}`: {reason}"))
    };
    let items = list_items(el, what, func_name)?;
    if items.len() % 4 != 0 {
        return Err(invalid("expected an x, a y, a width and a height for each rectangle"));
    }
    let mut rectangles = Vec::with_capacity(items.len() / 4);
    for chunk in items.chunks(4) {
        let mut rectangle = [0.0; 4];
        for (value, item) in rectangle.iter_mut().zip(chunk) {
            *value = extract_f64(&Element::init(item.clone()), func_name)?;
        }
        if !rectangle.iter().all(|v| v.is_finite()) {
            return Err(invalid("expected finite numbers"));
        }
        if rectangle[2] < 0.0 || rectangle[3] < 0.0 {
            return Err(invalid("expected positive widths and heights"));
        }
        rectangles.push(rectangle);
    }
    Ok(rectangles)
}

/// Collisions of images, moves of circles, spatial grids.
pub(super) fn grid_functions(bytecode: BuiltinFunctionBytecode, args: &[Element], host: &mut dyn Host) -> OperationResult {
    use BuiltinFunctionBytecode as B;
    let name = &format!("{bytecode:?}");
    match bytecode {

        // Collisions and grids.
        B::DoSpritesCollide => {
            let (first, first_frame) = (uint(args, 0, name)?, uint(args, 1, name)?);
            let position = (finite(args, 2, "x1", name)?, finite(args, 3, "y1", name)?);
            let (second, second_frame) = (uint(args, 4, name)?, uint(args, 5, name)?);
            let other_position = (finite(args, 6, "x2", name)?, finite(args, 7, "y2", name)?);
            let (picture, rect) = frame_of(host, first, first_frame, name)?;
            let (other, other_rect) = frame_of(host, second, second_frame, name)?;
            let a = PlacedFrame { picture: &picture, rect, position };
            let b = PlacedFrame { picture: &other, rect: other_rect, position: other_position };
            bool_value(frames_collide(&a, &b))
        }
        B::CreateSpatialGrid => {
            let cell = positive(args, 0, "cell", name)?;
            if host.app_extras().grids.len() >= MAX_GRIDS {
                return Err(invalid("call", format!("too many grids (at most {MAX_GRIDS})"), name));
            }
            let id = host.alloc_id();
            host.app_extras_mut().grids.insert(id, SpatialGrid::new(cell));
            uint_value(id)
        }
        B::GridInsert | B::GridRemove | B::GridClear | B::QueryGrid => {
            let id = uint(args, 0, name)?;
            let grid = host.app_extras_mut().grids.get_mut(&id).ok_or_else(|| {
                invalid("grid", format!("unknown grid `{id}`: create it with `APICA::CreateSpatialGrid`"), name)
            })?;
            match bytecode {
                B::GridInsert => {
                    let item = uint(args, 1, name)?;
                    let rect = shape_lengths(args, 2, 2, ["x", "y", "width", "height"], name)?;
                    grid.insert(item, rect).map_err(|reason| invalid("rectangle", reason, name))?;
                    null()
                }
                B::GridRemove => {
                    grid.remove(uint(args, 1, name)?);
                    null()
                }
                B::GridClear => {
                    grid.clear();
                    null()
                }
                _ => {
                    let rect = shape_lengths(args, 1, 2, ["x", "y", "width", "height"], name)?;
                    let found = grid.query(rect).map_err(|reason| invalid("rectangle", reason, name))?;
                    list_of(TypeBytecode::UnsignedInt, found.into_iter().map(|id| Value::UnsignedInteger(Some(id))).collect())
                }
            }
        }
        B::MoveCircle => {
            let [x, y, radius] = shape_lengths(args, 0, 2, ["x", "y", "radius"], name)?;
            let (dx, dy) = (finite(args, 3, "dx", name)?, finite(args, 4, "dy", name)?);
            if !(x.is_finite() && y.is_finite() && radius.is_finite()) {
                return Err(invalid("move", "expected finite numbers", name));
            }
            let obstacles = rectangles(arg(args, 5, name)?, "obstacles", name)?;
            Ok(Element::init(move_result_value(geometry::move_circle((x, y), radius, (dx, dy), &obstacles))))
        }
        _ => unreachable!("routed by the caller"),
    }
}
