//! Vector paths, for `Shape`, `Canvas` and text outlines.

use crate::{Color, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathEl {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path(pub Vec<PathEl>);

impl Path {
    /// The box of the points and control points: never smaller than the drawn shape.
    pub fn control_box(&self) -> Rect {
        let mut b: Option<(f64, f64, f64, f64)> = None;
        let mut add = |p: Point| {
            let (x0, y0, x1, y1) = b.unwrap_or((p.x, p.y, p.x, p.y));
            b = Some((x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)));
        };
        for el in &self.0 {
            match *el {
                PathEl::Move(p) | PathEl::Line(p) => add(p),
                PathEl::Quad(a, p) => [a, p].into_iter().for_each(&mut add),
                PathEl::Cubic(a, c, p) => [a, c, p].into_iter().for_each(&mut add),
                PathEl::Close => {}
            }
        }
        b.map_or(Rect::default(), |(x0, y0, x1, y1)| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FillRule {
    #[default]
    OddEven,
    NonZero,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cap {
    Flat,
    #[default]
    Square,
    Round,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Join {
    Miter,
    #[default]
    Bevel,
    Round,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub width: f64,
    pub cap: Cap,
    pub join: Join,
    pub miter_limit: f64,
    /// In units of the stroke width, as Qt's `dashPattern`. Empty for a solid line.
    pub dash: Vec<f64>,
    pub dash_offset: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spread {
    #[default]
    Pad,
    Repeat,
    Reflect,
}

/// Offsets ascend in `0..=1`. There is always at least one stop.
#[derive(Clone, Debug, PartialEq)]
pub struct Stops(pub Vec<(f32, Color)>);

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Solid(Color),
    Linear {
        from: Point,
        to: Point,
        stops: Stops,
        spread: Spread,
    },
    Radial {
        center: Point,
        radius: f64,
        focal: Point,
        focal_radius: f64,
        stops: Stops,
        spread: Spread,
    },
    /// Counter-clockwise from `angle` degrees, as Qt's conical gradient.
    Conical {
        center: Point,
        angle: f64,
        stops: Stops,
    },
}
