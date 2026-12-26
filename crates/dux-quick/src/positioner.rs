//! Row, Column, Grid and Flow. Keep each Child with its item when reordering.
use dux_scene::{Insets, Point, Size};
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Row,
    Column,
    Grid,
    Flow,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Positioner {
    pub kind: Kind,
    pub spacing: f64,
    pub padding: Insets,
    pub rtl: bool,
    pub top_to_bottom: bool,
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// Zero denotes unspecified. Grid defaults to four columns.
    pub columns: usize,
    pub rows: usize,
    pub column_spacing: Option<f64>,
    pub row_spacing: Option<f64>,
    /// Cell alignment fractions (0=start, 0.5=center, 1=end).
    pub alignment: Point,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Transition {
    #[default]
    None,
    Populate,
    Add,
    Move,
}
#[derive(Clone, Copy, Debug)]
pub struct Child {
    pub size: Size,
    pub visible: bool,
    /// Original, unpadded position on the unmanaged axis of a Row or Column.
    pub offset: Point,
    pub position: Point,
    pub(crate) previous: Point,
    pub index: Option<usize>,
    pub transition: Transition,
}
impl Child {
    pub fn new(size: Size) -> Self {
        Self {
            size,
            visible: true,
            offset: Point::default(),
            position: Point::default(),
            previous: Point::default(),
            index: None,
            transition: Transition::None,
        }
    }
    /// Negative sizes take part, as a width bound to a parent that has none yet is.
    pub fn included(&self) -> bool {
        self.visible && self.size.w != 0. && self.size.h != 0.
    }
}
#[derive(Default)]
pub struct Scratch {
    tracks: Vec<(f64, f64)>,
}
impl Positioner {
    /// Returns the implicit size including padding. First layout uses populate,
    /// subsequent arrivals (including newly visible children) use add.
    pub fn arrange(&self, items: &mut [Child], initial: bool, scratch: &mut Scratch) -> Size {
        let p = self.padding;
        let gap = self.spacing;
        let mut size = Size::default();
        let count = items.iter().filter(|i| i.included()).count();
        let grid = self.kind == Kind::Grid;
        let vertical = self.kind == Kind::Column || self.kind == Kind::Flow && self.top_to_bottom;
        let extent =
            if vertical { self.height.map(|v| v - p.top - p.bottom) } else { self.width.map(|v| v - p.left - p.right) };
        let (mut cols, mut rows) = (self.columns, self.rows);
        if cols == 0 && rows == 0 {
            cols = 4
        }
        if cols == 0 {
            cols = count.div_ceil(rows)
        }
        if rows == 0 {
            rows = count.div_ceil(cols)
        }
        let capacity = if grid { cols.saturating_mul(rows) } else { count };
        let cell = |i: usize| if self.top_to_bottom { (i / rows, i % rows) } else { (i % cols, i / cols) };
        let tracks = &mut scratch.tracks;
        if grid && cols > 0 && rows > 0 {
            tracks.clear();
            tracks.resize(cols.saturating_add(rows), (0., 0.));
            for (i, item) in items.iter().filter(|i| i.included()).take(capacity).enumerate() {
                let (x, y) = cell(i);
                tracks[x].1 = tracks[x].1.max(item.size.w);
                tracks[cols + y].1 = tracks[cols + y].1.max(item.size.h)
            }
            // Along the flow a track no item got to doesn't count, but the space before the first of them does.
            let sum = |tracks: &mut [(f64, f64)], spacing: f64, along: bool| {
                let last = tracks.len() - 1;
                let mut pos = 0.;
                for (i, (start, len)) in tracks.iter_mut().enumerate().take(if along { count } else { usize::MAX }) {
                    *start = pos;
                    pos += *len + if i < last { spacing } else { 0. }
                }
                pos
            };
            size.w = sum(&mut tracks[..cols], self.column_spacing.unwrap_or(gap), !self.top_to_bottom);
            size.h = sum(&mut tracks[cols..], self.row_spacing.unwrap_or(gap), self.top_to_bottom);
        }
        let (mut along, mut cross, mut breadth) = (0., 0., 0_f64);
        let mut index = 0;
        for child in items.iter_mut() {
            child.transition = Transition::None;
            if !child.included() || index >= capacity {
                child.index = None;
                continue;
            }
            let old = child.position;
            child.previous = old;
            let mut pos = if grid {
                let (x, y) = cell(index);
                let (left, w) = tracks[x];
                let (top, h) = tracks[cols + y];
                Point::new(left + (w - child.size.w) * self.alignment.x, top + (h - child.size.h) * self.alignment.y)
            } else {
                let (main, minor) = if vertical { (child.size.h, child.size.w) } else { (child.size.w, child.size.h) };
                if self.kind == Kind::Flow && along > 0. && extent.is_some_and(|v| along + main > v) {
                    cross += breadth + gap;
                    along = 0.;
                    breadth = 0.;
                }
                let pos = if vertical { Point::new(cross, along) } else { Point::new(along, cross) };
                size.w = size.w.max(pos.x + child.size.w);
                size.h = size.h.max(pos.y + child.size.h);
                breadth = breadth.max(minor);
                along += main + gap;
                pos
            };
            if self.kind == Kind::Row {
                pos.y += child.offset.y
            }
            if self.kind == Kind::Column {
                pos.x += child.offset.x
            }
            pos.x += p.left;
            pos.y += p.top;
            child.position = pos;
            child.transition = if initial {
                Transition::Populate
            } else if child.index.is_none() {
                Transition::Add
            } else if old != pos {
                Transition::Move
            } else {
                Transition::None
            };
            child.index = Some(index);
            index += 1;
        }
        // A line is as long as it goes in the end, also when a negative size took some of it back.
        if index > 0 {
            match self.kind {
                Kind::Row => size.w = along - gap,
                Kind::Column => size.h = along - gap,
                _ => {}
            }
        }
        size.w += p.left + p.right;
        size.h += p.top + p.bottom;
        if self.rtl && self.kind != Kind::Column {
            let width = self.width.unwrap_or(size.w);
            // As in Qt, a grid starts from its last whole pixel.
            let width = if self.kind == Kind::Grid { width.trunc() } else { width };
            for item in items.iter_mut().filter(|i| i.index.is_some()) {
                item.position.x = width - p.right - (item.position.x - p.left) - item.size.w;
                if matches!(item.transition, Transition::None | Transition::Move) {
                    item.transition = if item.position == item.previous { Transition::None } else { Transition::Move };
                }
            }
        }
        size
    }
}
#[test]
fn qt_positioners() {
    for row in include_str!("../tests/data/positioner.txt").lines() {
        let mut w = row.split_whitespace();
        let kind = match w.next().unwrap() {
            "Row" => Kind::Row,
            "Column" => Kind::Column,
            "Grid" => Kind::Grid,
            _ => Kind::Flow,
        };
        let top_to_bottom = w.next() == Some("1");
        let rtl = w.next() == Some("1");
        let mask = w.next().unwrap().parse::<u8>().unwrap();
        let p = Positioner {
            kind,
            top_to_bottom,
            rtl,
            spacing: 3.,
            width: Some(62.),
            height: Some(44.),
            padding: Insets { left: 4., right: 8., top: 2., bottom: 6. },
            columns: 2,
            rows: 2,
            column_spacing: Some(4.),
            row_spacing: Some(6.),
            ..Default::default()
        };
        let mut children = [(22., 11.), (25., 16.), (30., 15.)].map(|(w, h)| Child::new(Size::new(w, h)));
        children[0].visible = mask & 1 == 0;
        children[2].visible = mask & 4 == 0;
        if mask & 2 != 0 {
            children[1].size.w = 0.
        }
        let mut n = || w.next().unwrap().parse().unwrap();
        assert_eq!(p.arrange(&mut children, true, &mut Scratch::default()), Size::new(n(), n()), "{row}");
        for child in children {
            assert_eq!(child.position, Point::new(n(), n()), "{row}")
        }
    }
}
#[test]
fn qt_transitions() {
    let mut children = [Child::new(Size::new(10., 10.)); 3];
    let mut log = String::new();
    let mut scratch = Scratch::default();
    for (step, expected) in include_str!("../tests/data/positioner.transitions").lines().enumerate() {
        children[1].visible = step == 1;
        Positioner::default().arrange(&mut children, step == 0, &mut scratch);
        for child in children {
            log.push_str(match child.transition {
                Transition::Move => "M",
                Transition::Add => "A",
                Transition::Populate => "P",
                Transition::None => "",
            });
        }
        assert_eq!(log, expected)
    }
}
