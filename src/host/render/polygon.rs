//! Triangles of a polygon (`APICA::DrawPolygonAt`), by ear clipping.

/// Most corners of a polygon.
pub const MAX_POLYGON_POINTS: usize = 256;

/// A triangle of a polygon and its edges inside the polygon, as `Shape::inner_edges`
/// bits (1: first corner to second, 2: second to third, 4: third to first).
pub type PolygonPart = ([[f32; 2]; 3], u8);

/// Twice the signed area of the triangle `a`, `b`, `c` (positive when it turns like
/// the x axis turns towards the y axis).
fn cross(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Splits the simple polygon `points` (concave or not, in either order) into
/// triangles; `Err` when it crosses itself or has too many corners. Repeated corners
/// and corners on a straight side are skipped; a polygon without area gives nothing.
pub fn triangulate(points: &[[f32; 2]]) -> Result<Vec<PolygonPart>, String> {
    if points.len() > MAX_POLYGON_POINTS {
        return Err(format!("too many corners ({}, at most {MAX_POLYGON_POINTS})", points.len()));
    }
    // Indices of the remaining corners, counter-clockwise (positive area).
    let mut ring: Vec<usize> = (0..points.len()).collect();
    ring.dedup_by(|b, a| points[*a] == points[*b]);
    while ring.len() > 1 && points[ring[0]] == points[ring[ring.len() - 1]] {
        ring.pop();
    }
    let area: f32 = (0..ring.len())
        .map(|i| {
            let (a, b) = (points[ring[i]], points[ring[(i + 1) % ring.len()]]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if area < 0.0 {
        ring.reverse();
    }
    // Sides of the polygon, as pairs of corners: the edges drawn anti-aliased. A
    // corner on a straight side joins its neighbours in a new side.
    let mut outline: std::collections::HashSet<(usize, usize)> =
        (0..ring.len()).map(|i| side(ring[i], ring[(i + 1) % ring.len()])).collect();

    let mut parts = Vec::with_capacity(ring.len().saturating_sub(2));
    let mut i = 0;
    let mut since_last_ear = 0;
    while ring.len() >= 3 {
        if since_last_ear > ring.len() {
            // What is left without area is drawn; anything else crosses itself.
            let n = ring.len();
            let flat = (0..n).all(|k| {
                let (a, b, c) = (points[ring[(k + n - 1) % n]], points[ring[k]], points[ring[(k + 1) % n]]);
                is_flat(a, b, c)
            });
            if flat {
                break;
            }
            return Err("the polygon crosses itself".to_string());
        }
        let n = ring.len();
        let (prev, current, next) = (ring[(i + n - 1) % n], ring[i % n], ring[(i + 1) % n]);
        let (a, b, c) = (points[prev], points[current], points[next]);
        let turn = cross(a, b, c);
        if is_flat(a, b, c) {
            // A corner on a straight side (or going back on it) gives no triangle. It
            // goes when its two sides are both outline or both inside the polygon:
            // the side joining its neighbours is then the same. Between an outline
            // side and an inner one, it stays until a triangle takes it.
            let (before, after) = (outline.contains(&side(prev, current)), outline.contains(&side(current, next)));
            if before == after {
                if before {
                    outline.insert(side(prev, next));
                }
                ring.remove(i % n);
                since_last_ear = 0;
            } else {
                i = (i + 1) % n;
                since_last_ear += 1;
            }
            continue;
        }
        let is_ear = turn > 0.0
            && ring.iter().all(|&k| {
                k == prev
                    || k == current
                    || k == next
                    || !(cross(a, b, points[k]) >= 0.0 && cross(b, c, points[k]) >= 0.0 && cross(c, a, points[k]) >= 0.0)
            });
        if is_ear {
            let mut inner = 0;
            for (bit, (x, y)) in [(1, (prev, current)), (2, (current, next)), (4, (next, prev))] {
                if !outline.contains(&side(x, y)) {
                    inner |= bit;
                }
            }
            parts.push(([a, b, c], inner));
            ring.remove(i % n);
            since_last_ear = 0;
        } else {
            i = (i + 1) % n;
            since_last_ear += 1;
        }
    }
    Ok(parts)
}

/// Whether `b` is on the line through `a` and `c` (or repeats one of them).
fn is_flat(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> bool {
    let scale = (b[0] - a[0]).abs() + (b[1] - a[1]).abs() + (c[0] - b[0]).abs() + (c[1] - b[1]).abs();
    cross(a, b, c).abs() <= f32::EPSILON * scale * scale
}

/// A side between two corners, whatever its direction.
fn side(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(parts: &[PolygonPart]) -> f32 {
        parts.iter().map(|([a, b, c], _)| cross(*a, *b, *c).abs() / 2.0).sum()
    }

    #[test]
    fn convex_and_concave_polygons() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let parts = triangulate(&square).unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(area(&parts), 100.0);
        // The diagonal is inside: one inner edge in each triangle.
        assert!(parts.iter().all(|(_, inner)| inner.count_ones() == 1));

        // The other way round, and an L shape (concave).
        let mut reversed = square;
        reversed.reverse();
        assert_eq!(area(&triangulate(&reversed).unwrap()), 100.0);
        let l = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [10.0, 10.0], [10.0, 20.0], [0.0, 20.0]];
        let parts = triangulate(&l).unwrap();
        assert_eq!(parts.len(), 4);
        assert_eq!(area(&parts), 300.0);

        let triangle = triangulate(&[[0.0, 0.0], [4.0, 0.0], [0.0, 3.0]]).unwrap();
        assert_eq!(triangle.len(), 1);
        assert_eq!(area(&triangle), 6.0);
        assert_eq!(triangle[0].1, 0, "a triangle has no inner edge");
    }

    #[test]
    fn degenerate_polygons() {
        // Repeated corners and a corner in the middle of a side.
        let parts = triangulate(&[[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 0.0]]).unwrap();
        assert_eq!(area(&parts), 50.0);
        // The sides on y = 0 are outline: no inner edge has both ends there.
        for ([a, b, c], inner) in &parts {
            for (bit, (p, q)) in [(1, (a, b)), (2, (b, c)), (4, (c, a))] {
                if p[1] == 0.0 && q[1] == 0.0 {
                    assert_eq!(inner & bit, 0, "{parts:?}");
                }
            }
        }
        assert!(triangulate(&[[0.0, 0.0], [5.0, 0.0], [10.0, 0.0]]).unwrap().is_empty());
        // A corner that the first triangle leaves on a straight line with its
        // neighbours, between an outline side and an inner one.
        let parts = triangulate(&[[10.0, 10.0], [70.0, 10.0], [70.0, 70.0], [40.0, 40.0], [10.0, 70.0]]).unwrap();
        assert_eq!(area(&parts), 2700.0);
        // An edge is inner exactly when two triangles share it.
        let edges: Vec<([[f32; 2]; 2], bool)> = parts
            .iter()
            .flat_map(|([a, b, c], inner)| [([*a, *b], inner & 1 != 0), ([*b, *c], inner & 2 != 0), ([*c, *a], inner & 4 != 0)])
            .collect();
        for ([p, q], inner) in &edges {
            let shared = edges.iter().filter(|([r, s], _)| (r == q && s == p) || (r == p && s == q)).count();
            assert_eq!(*inner, shared == 2, "{p:?} {q:?} in {parts:?}");
        }
        assert!(triangulate(&[]).unwrap().is_empty());
        // A bow tie crosses itself.
        assert!(triangulate(&[[0.0, 0.0], [10.0, 10.0], [10.0, 0.0], [0.0, 10.0]]).is_err());
        assert!(triangulate(&vec![[0.0, 0.0]; MAX_POLYGON_POINTS + 1]).is_err());
    }
}
