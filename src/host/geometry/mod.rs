//! Collisions of segments and polygons (`APICA::CheckLinesCollision`…) and moves stopped
//! by rectangles (`APICA::MoveRect`).

pub mod grid;

use std::collections::VecDeque;

type Point = (f64, f64);

/// Whether two segments share a point, their ends included.
pub fn segments_cross([a1, a2]: [Point; 2], [b1, b2]: [Point; 2]) -> bool {
    // Side of the line `p`-`q` the point `r` is on.
    let side = |p: Point, q: Point, r: Point| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let in_box = |p: Point, q: Point, r: Point| {
        (p.0.min(q.0)..=p.0.max(q.0)).contains(&r.0) && (p.1.min(q.1)..=p.1.max(q.1)).contains(&r.1)
    };
    let (d1, d2) = (side(b1, b2, a1), side(b1, b2, a2));
    let (d3, d4) = (side(a1, a2, b1), side(a1, a2, b2));
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0)) {
        return true;
    }
    // An end of a segment on the other one (segments on the same line included).
    (d1 == 0.0 && in_box(b1, b2, a1))
        || (d2 == 0.0 && in_box(b1, b2, a2))
        || (d3 == 0.0 && in_box(a1, a2, b1))
        || (d4 == 0.0 && in_box(a1, a2, b2))
}

/// Whether the segment goes inside the rectangle `(x, y, width, height)`; following an
/// edge or touching a corner is not inside.
pub fn segment_enters_rect([a, b]: [Point; 2], (x, y, width, height): (f64, f64, f64, f64)) -> bool {
    // Part of the segment (0 at `a`, 1 at `b`) between the edges, axis by axis.
    let (mut start, mut end) = (0.0f64, 1.0f64);
    for (from, to, low, high) in [(a.0, b.0, x, x + width), (a.1, b.1, y, y + height)] {
        let length = to - from;
        if length == 0.0 {
            if !(low < from && from < high) {
                return false;
            }
        } else {
            let (t1, t2) = ((low - from) / length, (high - from) / length);
            start = start.max(t1.min(t2));
            end = end.min(t1.max(t2));
        }
    }
    start < end
}

/// Whether `point` is inside the polygon of `corners` (concave or not): a line from it
/// crosses the sides an odd number of times.
pub fn polygon_contains(corners: &[[f32; 2]], (px, py): Point) -> bool {
    let corner = |i: usize| (f64::from(corners[i][0]), f64::from(corners[i][1]));
    let mut inside = false;
    for i in 0..corners.len() {
        let (x1, y1) = corner(i);
        let (x2, y2) = corner((i + 1) % corners.len());
        if (y1 > py) != (y2 > py) && px < (x2 - x1) * (py - y1) / (y2 - y1) + x1 {
            inside = !inside;
        }
    }
    inside
}

/// Overlaps and gaps up to this size are contacts: sums of floats are not exact.
const CONTACT: f64 = 1e-6;

/// Where `move_rect` leaves the rectangle, and the sides an obstacle stopped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moved {
    pub x: f64,
    pub y: f64,
    pub hit_left: bool,
    pub hit_right: bool,
    pub hit_top: bool,
    pub hit_bottom: bool,
}

/// Moves the rectangle `(x, y, width, height)` by `(dx, dy)`, horizontally then
/// vertically, up to the first of the `obstacles` on its way: it never goes through
/// one, and slides along it. An obstacle it already overlaps does not stop it.
pub fn move_rect((x, y, width, height): (f64, f64, f64, f64), (dx, dy): (f64, f64), obstacles: &[[f64; 4]]) -> Moved {
    let (new_x, hit_x) = slide(x, width, dx, obstacles.iter().filter(|o| overlap((y, height), (o[1], o[3]))).map(|o| (o[0], o[2])));
    let (new_y, hit_y) =
        slide(y, height, dy, obstacles.iter().filter(|o| overlap((new_x, width), (o[0], o[2]))).map(|o| (o[1], o[3])));
    Moved {
        x: new_x,
        y: new_y,
        hit_left: hit_x && dx < 0.0,
        hit_right: hit_x && dx > 0.0,
        hit_top: hit_y && dy < 0.0,
        hit_bottom: hit_y && dy > 0.0,
    }
}

/// Most steps of `move_circle`: a longer move goes by larger steps.
const MAX_CIRCLE_STEPS: f64 = 1024.0;

/// Moves the circle of centre `(x, y)` by `(dx, dy)`, in steps of at most half its radius so
/// that it never goes through one of the `obstacles`: one on its way pushes it back out, and it
/// slides along it. An obstacle it already overlaps does not stop it.
pub fn move_circle((x, y): Point, radius: f64, (dx, dy): (f64, f64), obstacles: &[[f64; 4]]) -> Moved {
    let closest = |(cx, cy): Point, [ox, oy, ow, oh]: [f64; 4]| (cx.clamp(ox, ox + ow), cy.clamp(oy, oy + oh));
    let overlaps = |centre: Point, obstacle: [f64; 4]| {
        let (px, py) = closest(centre, obstacle);
        (centre.0 - px).hypot(centre.1 - py) < radius - CONTACT
    };
    let solid: Vec<[f64; 4]> = obstacles.iter().copied().filter(|&o| !overlaps((x, y), o)).collect();
    let mut moved = Moved { x, y, hit_left: false, hit_right: false, hit_top: false, hit_bottom: false };
    let length = dx.hypot(dy);
    if length == 0.0 {
        return moved;
    }
    let steps = (length / (radius / 2.0).max(CONTACT)).ceil().clamp(1.0, MAX_CIRCLE_STEPS);
    let step = (dx / steps, dy / steps);
    for _ in 0..steps as usize {
        moved.x += step.0;
        moved.y += step.1;
        for &obstacle in &solid {
            let (px, py) = closest((moved.x, moved.y), obstacle);
            let (nx, ny) = (moved.x - px, moved.y - py);
            let distance = nx.hypot(ny);
            if distance >= radius {
                continue;
            }
            // The centre inside the obstacle: out by its nearest side.
            let (nx, ny) = if distance > 0.0 {
                (nx / distance, ny / distance)
            } else {
                let [ox, oy, ow, oh] = obstacle;
                let sides = [(moved.x - ox, (-1.0, 0.0)), (ox + ow - moved.x, (1.0, 0.0)), (moved.y - oy, (0.0, -1.0)), (oy + oh - moved.y, (0.0, 1.0))];
                sides.iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or((0.0, -1.0), |side| side.1)
            };
            let push = radius - distance;
            moved.x += nx * push;
            moved.y += ny * push;
            moved.hit_left |= nx > 0.5;
            moved.hit_right |= nx < -0.5;
            moved.hit_top |= ny > 0.5;
            moved.hit_bottom |= ny < -0.5;
        }
    }
    moved
}

/// A map of tiles of the same size, its top-left corner at the origin.
#[derive(Debug, Clone, Copy)]
pub struct TileGrid {
    pub columns: usize,
    pub rows: usize,
    /// Width and height of a tile, above zero.
    pub tile: (f64, f64),
}

impl TileGrid {
    /// The cells (index and rectangle) that a rectangle `(x, y, width, height)` moved by
    /// `(dx, dy)` may meet: those around everything it goes over.
    pub fn cells_on_the_way(
        self,
        (x, y, width, height): (f64, f64, f64, f64),
        (dx, dy): (f64, f64),
    ) -> impl Iterator<Item = (usize, [f64; 4])> {
        // One more cell on each side: a move also stops on what it only touches.
        let range = |start: f64, length: f64, delta: f64, tile: f64, count: usize| {
            // Conversions to integers saturate.
            let first = ((start.min(start + delta) / tile).floor() - 1.0) as usize;
            let end = ((start.max(start + delta) + length) / tile).ceil() + 1.0;
            first.min(count)..(end as usize).min(count)
        };
        let columns = range(x, width, dx, self.tile.0, self.columns);
        let rows = range(y, height, dy, self.tile.1, self.rows);
        rows.flat_map(move |row| {
            columns.clone().map(move |column| {
                let (tile_x, tile_y) = (column as f64 * self.tile.0, row as f64 * self.tile.1);
                (row * self.columns + column, [tile_x, tile_y, self.tile.0, self.tile.1])
            })
        })
    }
}

/// Shortest path between two cells of a map of `columns` columns, from cell to cell of the same
/// row or column, outside those that `is_solid`: the index of every cell, both ends included.
/// `None` when there is none.
pub fn find_path(
    columns: usize,
    cells: usize,
    (start, end): (usize, usize),
    is_solid: impl Fn(usize) -> bool,
) -> Option<Vec<usize>> {
    if is_solid(end) {
        return None;
    }
    // The cell after each one on the way to the end: the search goes backwards.
    let mut next: Vec<Option<usize>> = vec![None; cells];
    next[end] = Some(end);
    let mut waiting = VecDeque::from([end]);
    while let Some(cell) = waiting.pop_front() {
        if cell == start {
            let mut path = vec![start];
            let mut at = start;
            while at != end {
                at = next[at]?;
                path.push(at);
            }
            return Some(path);
        }
        let column = cell % columns;
        let around = [
            (column + 1 < columns).then(|| cell + 1),
            column.checked_sub(1).map(|_| cell - 1),
            Some(cell + columns),
            cell.checked_sub(columns),
        ];
        for neighbour in around.into_iter().flatten().filter(|&neighbour| neighbour < cells) {
            // What moves may already be against a wall, or inside.
            if next[neighbour].is_none() && (neighbour == start || !is_solid(neighbour)) {
                next[neighbour] = Some(cell);
                waiting.push_back(neighbour);
            }
        }
    }
    None
}

/// Whether two ranges (start and length) share more than a contact.
fn overlap(a: (f64, f64), b: (f64, f64)) -> bool {
    a.0 + a.1 > b.0 + CONTACT && b.0 + b.1 > a.0 + CONTACT
}

/// Moves the range `(start, length)` by `delta` up to the first of the `obstacles`
/// (start and length) ahead: the new start, and whether an obstacle stopped it.
fn slide(start: f64, length: f64, delta: f64, obstacles: impl Iterator<Item = (f64, f64)>) -> (f64, bool) {
    let mut end = start + delta;
    let mut hit = false;
    for (from, size) in obstacles {
        if delta > 0.0 {
            let stop = from - length;
            if stop >= start - CONTACT && stop < end {
                end = stop.max(start);
                hit = true;
            }
        } else if delta < 0.0 {
            let stop = from + size;
            if stop <= start + CONTACT && stop > end {
                end = stop.min(start);
                hit = true;
            }
        }
    }
    (end, hit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_go_around_the_walls() {
        // 0 1 2
        // # # 5
        // 6 7 8
        let walls = [3, 4];
        let path = |ends| find_path(3, 9, ends, |cell| walls.contains(&cell));
        assert_eq!(path((0, 6)), Some(vec![0, 1, 2, 5, 8, 7, 6]));
        assert_eq!(path((1, 1)), Some(vec![1]));
        assert_eq!(path((0, 4)), None);
        assert_eq!(path((4, 7)), Some(vec![4, 7]), "a start inside a wall gets out");
        assert_eq!(find_path(3, 9, (0, 8), |cell| cell / 3 == 1), None);
        // The end of a row is not next to the start of the following one.
        assert_eq!(find_path(2, 4, (1, 2), |_| false).map(|path| path.len()), Some(3));
    }

    #[test]
    fn moves_stopped_by_obstacles() {
        let ground = [0.0, 100.0, 200.0, 10.0];
        let wall = [50.0, 0.0, 10.0, 100.0];
        let still = |x, y| Moved { x, y, hit_left: false, hit_right: false, hit_top: false, hit_bottom: false };
        let go = |x, y, dx, dy| move_rect((x, y, 10.0, 10.0), (dx, dy), &[ground, wall]);

        assert_eq!(go(0.0, 0.0, 5.0, 6.0), still(5.0, 6.0), "nothing on the way");
        assert_eq!(go(0.0, 85.0, 3.0, 20.0), Moved { hit_bottom: true, ..still(3.0, 90.0) }, "slides on the ground");
        assert_eq!(go(0.0, 0.0, 1000.0, 0.0), Moved { hit_right: true, ..still(40.0, 0.0) }, "never through a wall");
        assert_eq!(go(80.0, 0.0, -1000.0, 0.0), Moved { hit_left: true, ..still(60.0, 0.0) });
        assert_eq!(go(0.0, 200.0, 0.0, -1000.0), Moved { hit_top: true, ..still(0.0, 110.0) });
        assert_eq!(go(0.0, 0.0, 1000.0, 1000.0), Moved { hit_right: true, hit_bottom: true, ..still(40.0, 90.0) });

        // Standing on the ground does not stop a horizontal move, and is seen again.
        assert_eq!(go(0.0, 90.0, 7.0, 1.0), Moved { hit_bottom: true, ..still(7.0, 90.0) });
        assert_eq!(go(0.0, 90.0, 7.0, 0.0), still(7.0, 90.0), "no vertical move, no vertical hit");
        assert_eq!(go(0.0, 90.0, 0.0, -5.0), still(0.0, 85.0), "leaves the ground");
        // Against the wall, falling is free; so is leaving it.
        assert_eq!(go(40.0, 20.0, 1.0, 5.0), Moved { hit_right: true, ..still(40.0, 25.0) });
        assert_eq!(go(40.0, 20.0, -5.0, 0.0), still(35.0, 20.0));
        // An obstacle already overlapped does not hold the rectangle.
        assert_eq!(go(45.0, 20.0, 30.0, 0.0), still(75.0, 20.0));
        assert_eq!(move_rect((1.0, 2.0, 3.0, 4.0), (5.0, 6.0), &[]), still(6.0, 8.0));
    }

    #[test]
    fn cells_around_a_move() {
        let grid = TileGrid { columns: 5, rows: 4, tile: (10.0, 20.0) };
        let cells = |rect, by| grid.cells_on_the_way(rect, by).map(|(index, _)| index).collect::<Vec<_>>();
        assert_eq!(cells((21.0, 41.0, 8.0, 8.0), (0.0, 0.0)), [6, 7, 8, 11, 12, 13, 16, 17, 18]);
        assert_eq!(cells((21.0, 41.0, 8.0, 8.0), (-15.0, 0.0)), [5, 6, 7, 8, 10, 11, 12, 13, 15, 16, 17, 18]);
        assert_eq!(cells((-500.0, 0.0, 8.0, 8.0), (0.0, 0.0)), [], "outside the map");
        assert_eq!(cells((0.0, 900.0, 8.0, 8.0), (0.0, 5.0)), [], "below the map");
        assert_eq!(cells((-1e300, -1e300, 8.0, 8.0), (1.9e300, 1.9e300)).len(), 20, "never more than the map");
        assert_eq!(grid.cells_on_the_way((31.0, 1.0, 1.0, 1.0), (0.0, 0.0)).last(), Some((9, [40.0, 20.0, 10.0, 20.0])));
        let empty = TileGrid { rows: 0, ..grid };
        assert_eq!(empty.cells_on_the_way((0.0, 0.0, 8.0, 8.0), (1.0, 1.0)).count(), 0);
    }

    #[test]
    fn moves_do_not_drift_into_obstacles() {
        // Positions that have no exact float: the floor still holds, frame after frame.
        let floor = [-1000.0, 0.3, 2000.0, 1.0];
        let (mut x, mut y) = (0.1, 0.0);
        for _ in 0..9000 {
            let moved = move_rect((x, y, 0.1, 0.1), (0.1, 0.07), &[floor]);
            (x, y) = (moved.x, moved.y);
        }
        assert!((y - 0.2).abs() < 1e-5, "{y}");
        assert!((x - 900.1).abs() < 1e-5, "{x}");
        assert!(move_rect((x, y, 0.1, 0.1), (0.0, 0.07), &[[x, 0.3, 2.0, 1.0]]).hit_bottom);
    }

    #[test]
    fn segments() {
        let cross = |a, b| segments_cross(a, b) && segments_cross(b, a);
        assert!(cross([(0.0, 0.0), (4.0, 4.0)], [(0.0, 4.0), (4.0, 0.0)]));
        assert!(!segments_cross([(0.0, 0.0), (1.0, 1.0)], [(0.0, 4.0), (4.0, 0.0)]), "too short");
        assert!(cross([(0.0, 0.0), (2.0, 0.0)], [(2.0, 0.0), (2.0, 5.0)]), "a shared end");
        assert!(cross([(0.0, 0.0), (4.0, 0.0)], [(2.0, 0.0), (2.0, 5.0)]), "an end on the other segment");
        assert!(cross([(0.0, 0.0), (4.0, 0.0)], [(3.0, 0.0), (9.0, 0.0)]), "on the same line");
        assert!(!segments_cross([(0.0, 0.0), (4.0, 0.0)], [(5.0, 0.0), (9.0, 0.0)]));
        assert!(!segments_cross([(0.0, 0.0), (4.0, 0.0)], [(0.0, 1.0), (4.0, 1.0)]), "parallel");
        assert!(cross([(1.0, 1.0), (1.0, 1.0)], [(0.0, 0.0), (2.0, 2.0)]), "a point");
    }

    #[test]
    fn segments_and_rectangles() {
        let rect = (10.0, 10.0, 20.0, 10.0);
        let enters = |a, b| segment_enters_rect([a, b], rect);
        assert!(enters((0.0, 15.0), (40.0, 15.0)), "through");
        assert!(enters((12.0, 12.0), (14.0, 13.0)), "inside");
        assert!(enters((15.0, 15.0), (15.0, 15.0)), "a point inside");
        assert!(enters((0.0, 0.0), (20.0, 15.0)), "an end inside");
        assert!(!enters((0.0, 15.0), (9.0, 15.0)) && !enters((0.0, 15.0), (10.0, 15.0)), "stops before or on the edge");
        assert!(!enters((0.0, 10.0), (40.0, 10.0)), "along the edge");
        assert!(!enters((0.0, 20.0), (20.0, 0.0)), "touches the corner");
        assert!(!segment_enters_rect([(0.0, 0.0), (4.0, 4.0)], (2.0, 2.0, 0.0, 0.0)), "an empty rectangle");
    }

    #[test]
    fn points_in_polygons() {
        // An arrow: concave at (20, 20).
        let arrow = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [20.0, 20.0], [0.0, 40.0]];
        assert!(polygon_contains(&arrow, (20.0, 10.0)) && polygon_contains(&arrow, (2.0, 30.0)));
        assert!(!polygon_contains(&arrow, (20.0, 30.0)), "in the hollow");
        assert!(!polygon_contains(&arrow, (-1.0, 10.0)) && !polygon_contains(&arrow, (50.0, 0.0)));
        assert!(!polygon_contains(&[], (0.0, 0.0)) && !polygon_contains(&[[0.0, 0.0], [5.0, 5.0]], (1.0, 1.0)));
        let mut reversed = arrow;
        reversed.reverse();
        assert!(polygon_contains(&reversed, (20.0, 10.0)));
    }

    #[test]
    fn circles_slide_along_obstacles() {
        let ground = [0.0, 100.0, 200.0, 10.0];
        let moved = move_circle((10.0, 90.0), 5.0, (20.0, 50.0), &[ground]);
        assert!((moved.y - 95.0).abs() < 1e-9 && moved.hit_bottom && !moved.hit_top);
        assert!((moved.x - 30.0).abs() < 1e-9, "slides along: {}", moved.x);
        // Never through a thin wall.
        let wall = [50.0, 0.0, 1.0, 200.0];
        let moved = move_circle((10.0, 50.0), 5.0, (1000.0, 0.0), &[wall]);
        assert!((moved.x - 45.0).abs() < 1e-9 && moved.hit_right);
        // Already inside: not held.
        let moved = move_circle((50.0, 50.0), 5.0, (100.0, 0.0), &[wall]);
        assert!((moved.x - 150.0).abs() < 1e-9 && !moved.hit_right);
        assert_eq!(move_circle((1.0, 2.0), 3.0, (0.0, 0.0), &[ground]).x, 1.0);
    }
}
