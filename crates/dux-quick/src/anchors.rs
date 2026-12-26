//! Anchor targets are in the item's parent coordinates. Use a zero origin for the parent itself.
use dux_scene::{Insets, Point, Rect};
#[derive(Clone, Copy, Debug)]
pub enum Anchor {
    Left(f64),
    Right(f64),
    HorizontalCenter(f64),
    Top(f64),
    Bottom(f64),
    VerticalCenter(f64),
    Baseline(f64),
    Fill(Rect),
    CenterIn(Point),
}
#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub margins: Insets,
    pub center_offset: Point,
    /// Distance of the item's own baseline from its top.
    pub baseline: f64,
    pub baseline_offset: f64,
    pub align_when_centered: bool,
}
pub fn center(rect: Rect) -> Point {
    Point::new(rect.x + half(rect.w, true), rect.y + half(rect.h, true))
}
pub(crate) fn half(size: f64, aligned: bool) -> f64 {
    if aligned { (size * 0.5).round() } else { size * 0.5 }
}

#[derive(Default)]
struct Axis {
    start: Option<f64>,
    end: Option<f64>,
    mid: Option<f64>,
}
impl Axis {
    fn count(&self) -> usize {
        self.start.is_some() as usize + self.end.is_some() as usize + self.mid.is_some() as usize
    }
    fn apply(&self, pos: &mut f64, len: &mut f64, align: bool) {
        match (self.start, self.end, self.mid) {
            (Some(a), Some(b), _) => {
                *pos = a;
                *len = b - a
            }
            (Some(a), _, Some(c)) => {
                *pos = a;
                *len = (c - a) * 2.
            }
            (_, Some(b), Some(c)) => {
                *len = (b - c) * 2.;
                *pos = b - *len
            }
            (Some(a), _, _) => *pos = a,
            (_, Some(b), _) => *pos = b - *len,
            (_, _, Some(c)) => *pos = c - half(*len, align),
            _ => {}
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Solution {
    pub rect: Rect,
    pub first_rejected: Option<usize>,
}
/// The last constraint that would overdetermine an axis is ignored.
/// Fill takes precedence over centerIn, which overrides individual lines.
pub fn solve(mut rect: Rect, anchors: &[Anchor], opt: Options) -> Solution {
    use Anchor::*;
    let m = opt.margins;
    let offset = opt.center_offset;
    let (mut x, mut y) = (Axis::default(), Axis::default());
    let (mut fill, mut mid, mut baseline, mut rejected) = (None, None, None, None);
    for (i, &a) in anchors.iter().enumerate() {
        let invalid = match a {
            Left(_) | Right(_) | HorizontalCenter(_) => x.count() == 2,
            Top(_) | Bottom(_) | VerticalCenter(_) => y.count() == 2 || baseline.is_some(),
            Baseline(_) => y.count() != 0,
            _ => false,
        };
        if invalid {
            rejected.get_or_insert(i);
            continue;
        }
        match a {
            Left(v) => x.start = Some(v + m.left),
            Right(v) => x.end = Some(v - m.right),
            HorizontalCenter(v) => x.mid = Some(v + offset.x),
            Top(v) => y.start = Some(v + m.top),
            Bottom(v) => y.end = Some(v - m.bottom),
            VerticalCenter(v) => y.mid = Some(v + offset.y),
            Baseline(v) => baseline = Some(v + opt.baseline_offset - opt.baseline),
            CenterIn(p) => mid = Some(p),
            Fill(r) => fill = Some(r),
        }
    }
    if let Some(r) = fill {
        rect = Rect::new(r.x + m.left, r.y + m.top, r.w - m.left - m.right, r.h - m.top - m.bottom)
    } else if let Some(p) = mid {
        rect.x = p.x + offset.x - half(rect.w, opt.align_when_centered);
        rect.y = p.y + offset.y - half(rect.h, opt.align_when_centered)
    } else {
        x.apply(&mut rect.x, &mut rect.w, opt.align_when_centered);
        y.apply(&mut rect.y, &mut rect.h, opt.align_when_centered);
        if let Some(v) = baseline {
            rect.y = v
        }
    }
    Solution { rect, first_rejected: rejected }
}
#[test]
fn qt_anchors() {
    use Anchor::*;
    for row in include_str!("../tests/data/anchors.txt").lines() {
        let mut cols = row.split_whitespace();
        let order = cols.next().unwrap();
        let align = cols.next() == Some("1");
        let target = Rect::new(11., 13., 101., 53.);
        let mid = center(target);
        let anchors: Vec<_> = order
            .chars()
            .map(|ch| match ch {
                'l' => Left(target.x),
                'r' => Right(target.right()),
                'c' => HorizontalCenter(mid.x),
                't' => Top(target.y),
                'b' => Bottom(target.bottom()),
                'v' => VerticalCenter(mid.y),
                'a' => Baseline(33.),
                'm' => CenterIn(mid),
                'f' => Fill(target),
                _ => unreachable!(),
            })
            .collect();
        let result = solve(
            Rect::new(2., 4., 21., 11.),
            &anchors,
            Options {
                margins: Insets { left: 3., right: 5., top: 2., bottom: 8. },
                center_offset: Point::new(4., -1.),
                baseline: 4.,
                baseline_offset: 3.,
                align_when_centered: align,
            },
        );
        let mut n = || cols.next().unwrap().parse().unwrap();
        assert_eq!(result.rect, Rect::new(n(), n(), n(), n()), "{row}");
        assert_eq!(result.first_rejected.is_some(), matches!(order, "lrc" | "clr" | "ta" | "at"));
    }
}
