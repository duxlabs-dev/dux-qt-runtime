//! Where a popup goes, by the rules of `xdg_positioner`.

use dux_scene::{Point, PopupAnchor, Rect, Size};

const SLIDE: u32 = 1;
const FLIP: u32 = 4;
const RESIZE: u32 = 16;

/// The popup's box on the screen, for a parent whose content starts at `parent`.
pub(crate) fn place(a: &PopupAnchor, parent: Point, size: Size, screen: Rect) -> Rect {
    // `Qt.Edges`: top 1, left 2, right 4, bottom 8. Two opposite ones cancel out.
    let toward = |bits: u32, low: u32, high: u32| f64::from(bits & high != 0) - f64::from(bits & low != 0);
    let axis = |start: f64, len: f64, low, high, size: f64, from: f64, to: f64, adjust: u32| {
        let (edge, gravity) = (toward(a.edges, low, high), toward(a.gravity, low, high));
        let at = |side: f64| start + len * (side * edge + 1.0) / 2.0 + size * (side * gravity - 1.0) / 2.0;
        let fits = |p: f64| p >= from && p + size <= to;
        let (mut p, mut size) = (at(1.0), size);
        if fits(p) {
            return (p, size);
        }
        if adjust & FLIP != 0 && fits(at(-1.0)) {
            return (at(-1.0), size);
        }
        if adjust & SLIDE != 0 {
            // The start stays in sight if there isn't room for all of it.
            p = p.min(to - size).max(from);
        }
        if adjust & RESIZE != 0 {
            let end = (p + size).min(to);
            p = p.max(from).min(to - 1.0);
            size = (end - p).max(1.0);
        }
        (p, size)
    };
    let (r, on_y) = (a.rect, a.adjustment >> 1);
    let (x, w) = axis(parent.x + r.x, r.w, 2, 4, size.w, screen.x, screen.right(), a.adjustment);
    let (y, h) = axis(parent.y + r.y, r.h, 1, 8, size.h, screen.y, screen.bottom(), on_y);
    Rect::new(x, y, w, h)
}

/// Where a window with a title bar goes, so that its bar can still be grabbed: the place asked for may be from a screen
/// that isn't there any more.
pub(crate) fn reachable(w: Rect, bar: f64, screens: &[Rect]) -> Point {
    const GRIP: f64 = 40.0;
    let to = |s: &Rect| {
        let x = w.x.clamp((s.x + GRIP - w.w).min(s.right() - GRIP), s.right() - GRIP);
        Point::new(x, w.y.clamp(s.y, (s.bottom() - bar).max(s.y)))
    };
    let far = |p: &Point| (p.x - w.x).abs() + (p.y - w.y).abs();
    screens.iter().map(to).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(Point::new(w.x, w.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: u32 = 1;
    const LEFT: u32 = 2;
    const RIGHT: u32 = 4;
    const BOTTOM: u32 = 8;
    const SCREEN: Rect = Rect::new(0.0, 25.0, 1000.0, 700.0);

    fn at(x: f64, y: f64, edges: u32, gravity: u32, adjustment: u32) -> [f64; 4] {
        let a = PopupAnchor { rect: Rect::new(x, y, 80.0, 20.0), edges, gravity, adjustment };
        let r = place(&a, Point::new(100.0, 100.0), Size::new(200.0, 300.0), SCREEN);
        [r.x, r.y, r.w, r.h]
    }

    #[test]
    fn hangs_from_its_anchor() {
        assert_eq!(at(10.0, 10.0, BOTTOM | LEFT, BOTTOM | RIGHT, 0), [110.0, 130.0, 200.0, 300.0]);
        assert_eq!(at(300.0, 10.0, BOTTOM | RIGHT, BOTTOM | LEFT, 0), [280.0, 130.0, 200.0, 300.0]);
        // Centered where neither side is named, or both.
        assert_eq!(at(300.0, 10.0, BOTTOM, BOTTOM, 0), [340.0, 130.0, 200.0, 300.0]);
        assert_eq!(at(300.0, 200.0, 0, LEFT | RIGHT, 0), [340.0, 160.0, 200.0, 300.0]);
    }

    #[test]
    fn stays_on_the_screen() {
        let down = |adjust| at(10.0, 500.0, BOTTOM | LEFT, BOTTOM | RIGHT, adjust);
        assert_eq!(down(0), [110.0, 620.0, 200.0, 300.0]);
        assert_eq!(down(2), [110.0, 425.0, 200.0, 300.0]);
        assert_eq!(down(8), [110.0, 300.0, 200.0, 300.0]);
        assert_eq!(down(32), [110.0, 620.0, 200.0, 105.0]);
        assert_eq!(down(2 | 8), down(8));
        // The x bits leave y alone.
        assert_eq!(down(1 | 4 | 16), down(0));
        let right = |adjust| at(800.0, 10.0, TOP | RIGHT, BOTTOM | RIGHT, adjust);
        assert_eq!(right(1), [800.0, 110.0, 200.0, 300.0]);
        assert_eq!(right(4), [700.0, 110.0, 200.0, 300.0]);
        assert_eq!(right(16), [980.0, 110.0, 20.0, 300.0]);
    }

    #[test]
    fn flips_only_where_it_then_fits() {
        // 300 high, with room for it neither above nor below.
        let r = at(10.0, 200.0, BOTTOM, BOTTOM, 8);
        assert_eq!(r[1], 320.0);
        let a = PopupAnchor { rect: Rect::new(0.0, 200.0, 80.0, 20.0), edges: BOTTOM, gravity: BOTTOM, adjustment: 8 };
        let tall = place(&a, Point::new(100.0, 100.0), Size::new(200.0, 600.0), SCREEN);
        assert_eq!(tall.y, 320.0);
        let slid = place(&PopupAnchor { adjustment: 2 | 8, ..a }, Point::default(), Size::new(200.0, 900.0), SCREEN);
        assert_eq!((slid.y, slid.h), (25.0, 900.0));
    }

    #[test]
    fn a_title_bar_stays_in_reach() {
        let screens = [Rect::new(0.0, 25.0, 1000.0, 700.0), Rect::new(1000.0, 0.0, 800.0, 600.0)];
        let at = |x, y| {
            let p = reachable(Rect::new(x, y, 400.0, 300.0), 28.0, &screens);
            (p.x, p.y)
        };
        assert_eq!(at(100.0, 100.0), (100.0, 100.0));
        assert_eq!(at(1700.0, 50.0), (1700.0, 50.0));
        assert_eq!(at(-5000.0, 9000.0), (-360.0, 697.0));
        assert_eq!(at(4000.0, -300.0), (1760.0, 0.0));
    }
}
