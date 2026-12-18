//! Spatial grids (`APICA::CreateSpatialGrid`): rectangles sorted by the cells they cover, to
//! find those near a place without going through all of them.

use std::collections::HashMap;

/// Most grids an application keeps.
pub const MAX_GRIDS: usize = 64;
/// Most rectangles in a grid.
pub const MAX_GRID_ITEMS: usize = 1 << 20;
/// Most cells a rectangle covers: a larger one asks for larger cells.
pub const MAX_CELLS_PER_ITEM: i64 = 1 << 16;

#[derive(Debug, Clone, Default)]
pub struct SpatialGrid {
    cell: f64,
    /// Rectangle of each identifier: x, y, width, height.
    items: HashMap<u64, [f64; 4]>,
    cells: HashMap<(i64, i64), Vec<u64>>,
}

/// The cells `[left, right] x [top, bottom]` a rectangle covers.
type CellRange = (i64, i64, i64, i64);

impl SpatialGrid {
    /// A grid of square cells of side `cell`, a finite positive number.
    pub fn new(cell: f64) -> Self {
        Self { cell, items: HashMap::new(), cells: HashMap::new() }
    }

    fn cell_range(&self, [x, y, width, height]: [f64; 4]) -> Result<CellRange, String> {
        let cell = |v: f64| (v / self.cell).floor();
        let (left, top, right, bottom) = (cell(x), cell(y), cell(x + width), cell(y + height));
        let limit = i64::MAX as f64 / 4.0;
        if [left, top, right, bottom].iter().any(|v| !v.is_finite() || v.abs() > limit) {
            return Err(String::from("the rectangle is too far for the cells of the grid"));
        }
        let range = (left as i64, top as i64, right as i64, bottom as i64);
        let count = (range.2 - range.0 + 1).saturating_mul(range.3 - range.1 + 1);
        if count > MAX_CELLS_PER_ITEM {
            return Err(format!(
                "the rectangle covers {count} cells (at most {MAX_CELLS_PER_ITEM}): give the grid larger cells"
            ));
        }
        Ok(range)
    }

    fn cells_of(range: CellRange) -> impl Iterator<Item = (i64, i64)> {
        let (left, top, right, bottom) = range;
        (top..=bottom).flat_map(move |row| (left..=right).map(move |column| (column, row)))
    }

    /// Puts the rectangle `id` in the grid, in place of the one it had.
    pub fn insert(&mut self, id: u64, rect: [f64; 4]) -> Result<(), String> {
        if rect.iter().any(|v| !v.is_finite()) || rect[2] < 0.0 || rect[3] < 0.0 {
            return Err(String::from("expected finite numbers and a positive size"));
        }
        let range = self.cell_range(rect)?;
        if !self.items.contains_key(&id) && self.items.len() >= MAX_GRID_ITEMS {
            return Err(format!("the grid holds {MAX_GRID_ITEMS} rectangles already"));
        }
        self.remove(id);
        for cell in Self::cells_of(range) {
            self.cells.entry(cell).or_default().push(id);
        }
        self.items.insert(id, rect);
        Ok(())
    }

    pub fn remove(&mut self, id: u64) {
        let Some(rect) = self.items.remove(&id) else {
            return;
        };
        // The range was valid when the rectangle went in.
        if let Ok(range) = self.cell_range(rect) {
            for cell in Self::cells_of(range) {
                if let Some(ids) = self.cells.get_mut(&cell) {
                    ids.retain(|&other| other != id);
                    if ids.is_empty() {
                        self.cells.remove(&cell);
                    }
                }
            }
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.cells.clear();
    }

    /// The identifiers of the rectangles that touch `rect`, in increasing order.
    pub fn query(&self, rect: [f64; 4]) -> Result<Vec<u64>, String> {
        if rect.iter().any(|v| !v.is_finite()) || rect[2] < 0.0 || rect[3] < 0.0 {
            return Err(String::from("expected finite numbers and a positive size"));
        }
        let range = self.cell_range(rect)?;
        let [x, y, width, height] = rect;
        let mut found: Vec<u64> = Self::cells_of(range)
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .copied()
            .filter(|id| {
                let [ox, oy, ow, oh] = self.items[id];
                ox <= x + width && x <= ox + ow && oy <= y + height && y <= oy + oh
            })
            .collect();
        found.sort_unstable();
        found.dedup();
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rectangles_are_found_by_place() {
        let mut grid = SpatialGrid::new(10.0);
        grid.insert(1, [0.0, 0.0, 5.0, 5.0]).unwrap();
        grid.insert(2, [8.0, 8.0, 15.0, 4.0]).unwrap();
        grid.insert(3, [100.0, 100.0, 1.0, 1.0]).unwrap();
        assert_eq!(grid.query([0.0, 0.0, 20.0, 20.0]).unwrap(), vec![1, 2]);
        assert_eq!(grid.query([20.0, 9.0, 1.0, 1.0]).unwrap(), vec![2]);
        // In the cells of a rectangle, not on it.
        assert_eq!(grid.query([6.0, 0.0, 1.0, 1.0]).unwrap(), Vec::<u64>::new());
        // Moved: replaced.
        grid.insert(1, [100.0, 100.0, 2.0, 2.0]).unwrap();
        assert_eq!(grid.query([99.0, 99.0, 5.0, 5.0]).unwrap(), vec![1, 3]);
        grid.remove(3);
        assert_eq!(grid.query([99.0, 99.0, 5.0, 5.0]).unwrap(), vec![1]);
        grid.clear();
        assert!(grid.query([0.0, 0.0, 200.0, 200.0]).unwrap().is_empty());
    }

    #[test]
    fn invalid_rectangles() {
        let mut grid = SpatialGrid::new(1.0);
        assert!(grid.insert(1, [0.0, 0.0, -1.0, 1.0]).is_err());
        assert!(grid.insert(1, [f64::NAN, 0.0, 1.0, 1.0]).is_err());
        assert!(grid.insert(1, [0.0, 0.0, 1000.0, 1000.0]).is_err());
    }
}
