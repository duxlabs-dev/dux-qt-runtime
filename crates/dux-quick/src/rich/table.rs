//! Reading tables, of HTML and of Markdown.

use dux_scene::Color;

use super::html::{Tag, alignment, css_color, declarations, length};
use super::{Block, Builder, Cell, INDENT, Length, OpenList, Stand, Table};

/// A table being read.
pub(super) struct Open {
    index: usize,
    /// Those around it.
    lists: Vec<OpenList>,
    row: Option<Row>,
    rows: usize,
    /// Down to which row a cell above reaches, by column.
    taken: Vec<usize>,
    pub in_cell: bool,
}

/// What a row gives its cells.
#[derive(Default)]
pub(super) struct Row {
    background: Option<Color>,
    stand: Option<Stand>,
}

pub(super) fn cell() -> Cell {
    Cell { blocks: 0..0, row: 0, column: 0, rows: 1, columns: 1, padding: [None; 4], background: None, stand: None }
}

pub(super) const BORDER: Color = Color { r: 128.0 / 255.0, g: 128.0 / 255.0, b: 128.0 / 255.0, a: 1.0 };

fn plain() -> Table {
    Table {
        blocks: 0..0,
        cells: Vec::new(),
        rows: 0,
        columns: Vec::new(),
        width: None,
        height: 0.0,
        border: 0.0,
        border_color: BORDER,
        collapse: false,
        spacing: 2.0,
        padding: 0.0,
        margins: [0.0; 4],
        align: None,
        background: None,
    }
}

pub(super) fn markdown() -> Table {
    Table { border: 1.0, collapse: true, spacing: 0.0, padding: 4.0, ..plain() }
}

fn share(s: &str) -> Option<Length> {
    match s.strip_suffix('%') {
        Some(n) => n.trim().parse().ok().map(|n: f64| Length::Part(n / 100.0)),
        None => length(s).map(Length::Pixels),
    }
}

/// Whether an element is part of a table, which [`start`] reads then.
pub(super) fn reads(name: &str) -> bool {
    matches!(name, "table" | "tr" | "td" | "th")
}

pub(super) fn start(b: &mut Builder, tag: &Tag) {
    let styles: Vec<_> = declarations(tag).collect();
    let styled = |key: &str| styles.iter().rfind(|(k, _)| k == key).map(|(_, v)| &**v);
    let background = ["background-color", "background"].iter().find_map(|k| styled(k)).or(tag.get("bgcolor"));
    let background = background.and_then(css_color);
    let number = |name| tag.get(name).and_then(length);
    let stand = match styled("vertical-align").or(tag.get("valign")) {
        Some("top") => Some(Stand::Top),
        Some("middle") => Some(Stand::Middle),
        Some("bottom") => Some(Stand::Bottom),
        _ => None,
    };
    // Top, right, bottom and left, each by itself or all by one.
    let sides = |key: &str| {
        let all = styled(key).and_then(length);
        ["top", "right", "bottom", "left"].map(|s| styled(&format!("{key}-{s}")).and_then(length).or(all))
    };
    match &*tag.name {
        "table" => {
            let t = plain();
            let shorthand = styled("border").and_then(|b| b.split_whitespace().find_map(length));
            let color = styled("border-color").or(tag.get("bordercolor")).and_then(css_color);
            b.start_table(Table {
                width: styled("width").or(tag.get("width")).and_then(share),
                height: number("height").unwrap_or(0.0),
                border: styled("border-width").and_then(length).or(shorthand).or(number("border")).unwrap_or(0.0),
                border_color: color.unwrap_or(t.border_color),
                collapse: styled("border-collapse") == Some("collapse"),
                spacing: number("cellspacing").unwrap_or(t.spacing),
                padding: number("cellpadding").unwrap_or(0.0),
                margins: sides("margin").map(Option::unwrap_or_default),
                align: tag.get("align").and_then(alignment).or(b.style.align),
                background,
                ..t
            });
        }
        "tr" => b.start_row(Row { background, stand }),
        _ => {
            let span = |name| tag.get(name).and_then(|n| n.trim().parse().ok()).unwrap_or(1).clamp(1, 1000);
            b.start_cell(Cell {
                rows: span("rowspan"),
                columns: span("colspan"),
                padding: sides("padding"),
                background,
                stand,
                ..cell()
            });
            let width = tag.get("width").and_then(share);
            b.widen_column(width);
        }
    }
}

impl Builder {
    /// Starts a table, after the paragraph at hand.
    pub(super) fn start_table(&mut self, mut table: Table) {
        // One that starts the text or a cell has an empty paragraph before it.
        let first = self.open_tables.last().and_then(|t| self.tables[t.index].cells.last());
        if self.due || self.blocks.len() == first.map_or(0, |c| c.blocks.start) {
            let gap = std::mem::take(&mut self.gap);
            self.block();
            self.gap = gap;
        }
        self.end(0.0);
        let lists = std::mem::take(&mut self.lists);
        table.margins[3] += self.style.left + INDENT * lists.last().map_or(0, |l| l.depth) as f64;
        table.margins[1] += self.style.right;
        (self.style.left, self.style.right, self.style.align) = (0.0, 0.0, None);
        table.blocks.start = self.blocks.len();
        let index = self.tables.len();
        self.tables.push(table);
        self.open_tables.push(Open { index, lists, row: None, rows: 0, taken: Vec::new(), in_cell: false });
    }

    /// Whether a cell here is one of a table.
    pub(super) fn takes_cells(&self) -> bool {
        self.open_tables.last().is_some_and(|t| !t.in_cell)
    }

    pub(super) fn start_row(&mut self, row: Row) {
        if let Some(t) = self.open_tables.last_mut() {
            t.row = Some(row);
            t.rows += 1;
        }
    }

    pub(super) fn end_row(&mut self) {
        if let Some(t) = self.open_tables.last_mut() {
            t.row = None;
        }
    }

    /// Gives the cell's column.
    pub(super) fn start_cell(&mut self, mut cell: Cell) -> usize {
        if self.open_tables.last().is_some_and(|t| t.row.is_none()) {
            self.start_row(Row::default());
        }
        let Some(t) = self.open_tables.last_mut() else { return 0 };
        let row = t.rows - 1;
        let column = t.taken.iter().position(|r| *r <= row).unwrap_or(t.taken.len());
        // One that reaches down into its way makes it narrower.
        let free = t.taken[column..].iter().take_while(|r| **r <= row).count();
        if column + free < t.taken.len() {
            cell.columns = cell.columns.min(free);
        }
        t.taken.resize(t.taken.len().max(column + cell.columns), 0);
        t.taken[column..column + cell.columns].fill(row + cell.rows);
        if let Some(r) = &t.row {
            cell.background = cell.background.or(r.background);
            cell.stand = cell.stand.or(r.stand);
        }
        let at = self.blocks.len();
        (cell.row, cell.column, cell.blocks) = (row, column, at..at);
        t.in_cell = true;
        let columns = &mut self.tables[t.index].columns;
        columns.resize(columns.len().max(column + cell.columns), None);
        self.tables[t.index].cells.push(cell);
        (self.open, self.blank, self.due, self.top) = (false, true, false, 0.0);
        column
    }

    /// The first width that is given to a column holds.
    fn widen_column(&mut self, width: Option<Length>) {
        let Some(t) = self.open_tables.last().map(|t| &mut self.tables[t.index]) else { return };
        let (Some(width), Some(c)) = (width, t.cells.last()) else { return };
        let each = match width {
            Length::Pixels(n) => Length::Pixels(n / c.columns as f64),
            Length::Part(n) => Length::Part(n / c.columns as f64),
        };
        for w in &mut t.columns[c.column..c.column + c.columns] {
            w.get_or_insert(each);
        }
    }

    pub(super) fn end_cell(&mut self) {
        let Some(t) = self.open_tables.last_mut().filter(|t| t.in_cell) else { return };
        t.in_cell = false;
        let index = t.index;
        let start = self.tables[index].cells.last().map_or(0, |c| c.blocks.start);
        if self.blocks.len() == start || self.due {
            self.open = false;
            self.block();
        }
        if let Some(c) = self.tables[index].cells.last_mut() {
            c.blocks.end = self.blocks.len();
        }
        (self.open, self.blank, self.due, self.top) = (false, true, false, 0.0);
        self.lists.clear();
    }

    pub(super) fn end_table(&mut self) {
        self.end_cell();
        let Some(t) = self.open_tables.pop() else { return };
        self.lists = t.lists;
        if self.tables[t.index].cells.is_empty() {
            return;
        }
        self.fill_gaps(t.index, t.rows);
        self.tables[t.index].blocks.end = self.blocks.len();
        // What follows in the same paragraph has nothing of its format.
        self.blocks.push(Block::default());
        (self.open, self.blank, self.due, self.top) = (true, true, false, 0.0);
    }

    /// Puts empty cells where rows are short.
    fn fill_gaps(&mut self, index: usize, rows: usize) {
        let columns = self.tables[index].columns.len();
        self.tables[index].rows = rows;
        let mut covered = vec![false; rows * columns];
        for c in &mut self.tables[index].cells {
            c.rows = c.rows.min(rows - c.row);
            for row in c.row..c.row + c.rows {
                covered[row * columns + c.column..][..c.columns].fill(true);
            }
        }
        let gaps = covered.iter().enumerate().filter(|(_, c)| !**c);
        let mut all = std::mem::take(&mut self.tables[index].cells);
        for at in gaps.map(|(i, _)| i) {
            let (row, column) = (at / columns, at % columns);
            let place = all.iter().position(|c| (c.row, c.column) > (row, column)).unwrap_or(all.len());
            let block = place.checked_sub(1).map_or(self.tables[index].blocks.start, |i| all[i].blocks.end);
            self.blocks.insert(block, Block::default());
            for c in &mut all[place..] {
                c.blocks = c.blocks.start + 1..c.blocks.end + 1;
            }
            for t in self.tables[index + 1..].iter_mut().filter(|t| t.blocks.start >= block) {
                t.blocks = t.blocks.start + 1..t.blocks.end + 1;
                for c in &mut t.cells {
                    c.blocks = c.blocks.start + 1..c.blocks.end + 1;
                }
            }
            all.insert(place, Cell { blocks: block..block + 1, row, column, ..cell() });
        }
        self.tables[index].cells = all;
    }
}
