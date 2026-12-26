//! Between the scene's units and the compositor's, which `QT_SCALE_FACTOR` sets apart.

use dux_scene::{Point, Size};

use crate::zoom::whole;
pub(crate) use crate::zoom::{times, zoom};

pub(crate) fn place(x: f64, y: f64) -> Point {
    Point::new(x / zoom(), y / zoom())
}

pub(crate) fn outside(s: Size) -> Size {
    Size::new(whole(s.w * zoom(), zoom()), whole(s.h * zoom(), zoom()))
}

/// A side the compositor gives a window that would like `own`.
pub(crate) fn inside(given: i32, own: f64) -> f64 {
    within(given.into(), own, zoom())
}

fn within(given: f64, own: f64, k: f64) -> f64 {
    if whole(own * k, k) == given { own } else { whole(given / k, k) }
}

#[test]
fn a_side_that_was_granted_stays_as_it_was_asked_for() {
    for k in [0.5, 0.75, 1.0, 1.25, 1.5, 1.7] {
        assert!((1..500).map(f64::from).all(|own| within(whole(own * k, k), own, k) == own));
    }
    assert_eq!([(1000.0, 1.5), (100.0, 1.0), (1151.0, 1.25)].map(|(n, k)| within(n, 7.0, k)), [667.0, 100.0, 921.0]);
}
