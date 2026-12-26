//! Where rows go: positions run along the way the view scrolls, from the first row on, whichever way that points.

use dux_engine::Obj;
use dux_scene::Point;

use crate::item::{self, item as i};
use crate::views::grid::{GRID_VIEW, grid_view};
use crate::views::list::list_view;
use crate::views::scroll::{Axis, margins, viewport};
use crate::views::view::view;

/// How a view lays its rows out now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape {
    pub axis: Axis,
    /// The first row is at the bottom, or at the right.
    pub reversed: bool,
    /// Rows next to each other.
    pub lanes: usize,
    /// The distance of a grid's lines. A list's rows have their own sizes.
    pub pitch: Option<f64>,
    /// The distance of its lanes.
    pub cross: f64,
    /// The first lane ends here, and the others follow the other way.
    pub mirrored: Option<f64>,
    pub spacing: f64,
}

impl Shape {
    pub fn of(o: &Obj) -> Self {
        let rtl = o.num(view::EFFECTIVE_DIRECTION) == 1.0;
        let upwards = o.num(view::VERTICAL_DIRECTION) == 1.0;
        if !o.is_class(&GRID_VIEW) {
            let axis = if o.num(list_view::ORIENTATION) == 1.0 { Axis::X } else { Axis::Y };
            return Self {
                axis,
                reversed: if axis == Axis::X { rtl } else { upwards },
                lanes: 1,
                spacing: o.num(list_view::SPACING),
                ..Self::default()
            };
        }
        let (w, h) = (o.num(grid_view::CELL_WIDTH), o.num(grid_view::CELL_HEIGHT));
        // Lines run down and fill to the right, or the other way round.
        let columns = o.num(grid_view::FLOW) == 1.0;
        let (axis, pitch, cross, across) = if columns { (Axis::X, w, h, Axis::Y) } else { (Axis::Y, h, w, Axis::X) };
        let fit = ((viewport(o, across) - margins(o, across).iter().sum::<f64>()) / cross).floor();
        Self {
            axis,
            reversed: if columns { rtl } else { upwards },
            lanes: (fit as usize).max(1),
            pitch: Some(pitch),
            cross,
            mirrored: if columns { upwards.then_some(0.0) } else { rtl.then_some(fit * cross) },
            spacing: 0.0,
        }
    }

    /// The size of an item along the way.
    pub fn size(&self, item: &Obj) -> f64 {
        let rect = item::local_rect(item);
        if self.axis == Axis::X { rect.w } else { rect.h }
    }

    pub fn cross_size(&self, item: &Obj) -> f64 {
        item.num(if self.axis == Axis::X { i::HEIGHT } else { i::WIDTH })
    }

    /// The place of something of a size, in the content's coordinates.
    pub fn along(&self, pos: f64, size: f64) -> f64 {
        if self.reversed { -pos - size } else { pos }
    }

    /// The other way: the position of something at a place.
    pub fn position(&self, along: f64, size: f64) -> f64 {
        self.along(along, size)
    }

    /// Of an item with this size. A list leaves the other direction to its items.
    pub fn point(&self, item: &Obj, index: usize, pos: f64, size: f64) -> Point {
        let along = self.along(pos, size);
        let across = match self.pitch {
            Some(_) => {
                let lane = (index % self.lanes) as f64;
                self.mirrored.map_or(self.cross * lane, |end| end - self.cross * (lane + 1.0))
            }
            None => {
                let rect = item::geometry(item);
                if self.axis == Axis::X { rect.y } else { rect.x }
            }
        };
        if self.axis == Axis::X { Point::new(along, across) } else { Point::new(across, along) }
    }

    pub fn line(&self, index: usize) -> usize {
        index / self.lanes
    }

    /// The first line that holds none of `count` rows.
    pub fn lines(&self, count: usize) -> usize {
        count.div_ceil(self.lanes)
    }
}
