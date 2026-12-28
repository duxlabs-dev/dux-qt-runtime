use std::rc::Rc;

use dux_qt_runtime::native::engine::{Obj, Value};
use dux_qt_runtime::native::{QmlObject, Record};

#[derive(QmlObject)]
#[qml(method fn arrange(tiles: Rc<[Record]>, columns: i32, width: f64, gap: f64, short: f64, rtl: bool) -> Value)]
pub struct PanelGrid {}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    index: usize,
    row: usize,
    col: usize,
    span: usize,
    small: bool,
}

impl Cell {
    fn shares_columns(&self, other: &Self) -> bool {
        self.col < other.col + other.span && other.col < self.col + self.span
    }
}

#[derive(Default)]
struct Page {
    cells: Vec<Cell>,
}

impl Page {
    fn add(&mut self, steps: usize, index: usize, span: usize, small: bool, position: Option<(usize, usize)>) {
        let overlaps =
            |cell: &Cell| self.cells.iter().any(|other| cell.row.abs_diff(other.row) < 2 && cell.shares_columns(other));
        let mut cell = Cell { index, row: 0, col: 0, span, small };
        if let Some((col, row)) = position {
            cell.col = col.min(steps - span);
            cell.row = row;
            while overlaps(&cell) {
                cell.row += 1;
            }
            self.cells.push(cell);
            return;
        }
        while overlaps(&cell) {
            cell.col += 1;
            if cell.col + span > steps {
                cell.col = 0;
                cell.row += 1;
            }
        }
        self.cells.push(cell);
    }

    fn settle(&mut self) -> Vec<bool> {
        self.cells.sort_by_key(|cell| (cell.row, cell.col));
        let mut full = Vec::new();
        for i in 0..self.cells.len() {
            let (above, rest) = self.cells.split_at_mut(i);
            let cell = &mut rest[0];
            cell.row =
                above.iter().filter(|other| cell.shares_columns(other)).map(|other| other.row + 1).max().unwrap_or(0);
            if cell.row == full.len() {
                full.push(false);
            }
            full[cell.row] |= !cell.small;
        }
        self.cells.sort_by_key(|cell| cell.index);
        full
    }
}

impl PanelGrid {
    fn arrange(object: &Obj, tiles: Rc<[Record]>, columns: i32, width: f64, gap: f64, short: f64, rtl: bool) -> Value {
        let js = object.engine().js();
        let columns = columns.max(1);
        let steps = columns as usize * 2;
        let pitch = (width + gap) / f64::from(columns);
        let mut pages = vec![Page::default()];
        for (index, tile) in tiles.iter().enumerate() {
            let page = tile.get::<i32>("page").max(0) as usize;
            if page >= pages.len() {
                pages.resize_with(page + 1, Page::default);
            }
            let span = ((tile.get::<f64>("w") * 2.) as usize).clamp(1, steps);
            let position = tile.get::<bool>("placed").then(|| {
                let half = |field| (tile.get::<f64>(field) * 2.).round().clamp(0., f64::from(i32::MAX)) as usize;
                (half("col"), half("row"))
            });
            pages[page].add(steps, index, span, tile.get("small"), position);
        }
        let mut height = 0_f64;
        let mut grids = Vec::new();
        for mut page in pages {
            let mut y = 0.;
            let mut bands = Vec::new();
            for full in page.settle() {
                let h = if full { pitch - gap } else { short };
                bands.push((y, h));
                y += h + gap;
            }
            let base = (y - gap).max(0.);
            height = height.max(base);
            let mut slots = Vec::new();
            for Cell { index, row, col, span, .. } in page.cells {
                let (top, h) = bands[row];
                let w = span as f64 * pitch / 2. - gap;
                let x = col as f64 * pitch / 2.;
                let left = if rtl { width - x - w } else { x };
                slots.push(js.object(&[
                    ("tile", Value::Number(index as f64)),
                    ("x", left.into()),
                    ("y", top.into()),
                    ("w", w.into()),
                    ("h", h.into()),
                ]));
            }
            grids.push(js.object(&[("height", base.into()), ("cells", js.array(&slots))]));
        }
        js.object(&[("height", height.into()), ("pages", js.array(&grids))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_columns_fill_earlier_gaps_before_the_next_row() {
        let mut page = Page::default();
        for (i, span) in [7, 8, 7, 6].into_iter().enumerate() {
            page.add(14, i, span, true, None);
        }
        page.settle();
        assert_eq!((page.cells[2].row, page.cells[2].col), (0, 7));
        assert_eq!((page.cells[3].row, page.cells[3].col), (1, 8));
    }

    #[test]
    fn only_a_row_of_small_tiles_shrinks() {
        let mut page = Page::default();
        page.add(14, 0, 7, true, None);
        page.add(14, 1, 7, false, None);
        page.add(14, 2, 7, true, None);
        assert_eq!(page.settle(), [true, false]);
    }

    #[test]
    fn saved_positions_drop_below_collisions_then_close_empty_rows() {
        let mut page = Page::default();
        page.add(14, 0, 7, true, Some((8, 8)));
        page.add(14, 1, 7, false, Some((7, 7)));
        page.add(14, 2, 7, true, None);
        assert_eq!(page.settle(), [false, true]);
        assert_eq!((page.cells[0].row, page.cells[0].col), (0, 7));
        assert_eq!((page.cells[1].row, page.cells[1].col), (1, 7));
        assert_eq!((page.cells[2].row, page.cells[2].col), (0, 0));
    }
}
