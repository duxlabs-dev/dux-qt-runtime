//! How far a list's drawing reaches, to pass over one that is out of sight without a look inside.
//!
//! Lists don't change, so that holds for as long as there is the list. It is only worked out for those that turned out
//! to draw nothing: one that is seen has to be walked anyway.

use dux_scene::{Affine, Cmd, DisplayList, Rect};

use super::batch::Area;
use super::flatten::{drawn_box, rect_of};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Reach {
    #[default]
    Unknown,
    /// It draws a texture, which others may show, or doesn't tell how far it goes.
    Anywhere,
    /// It draws nothing at all.
    Nothing,
    /// Left, top, right and bottom in its own space. Edges are soft, so it can pass these by a pixel.
    Within([f64; 4]),
}

impl Reach {
    /// `known` tells it of the lists in this one that were walked before.
    pub fn of(list: &DisplayList, known: &dyn Fn(&DisplayList) -> Reach) -> Self {
        reach(list, known).unwrap_or(Self::Anywhere)
    }

    /// Where it is on the target, for a list mapped by `m`, if nothing of it is in `clip`.
    pub fn out_of(&self, clip: &Area, m: Affine) -> Option<Option<Rect>> {
        match self {
            Self::Unknown | Self::Anywhere => None,
            Self::Nothing => Some(None),
            Self::Within(r) => {
                let r = m.map_rect(rect(*r));
                is_out(r, clip).then_some(Some(r))
            }
        }
    }
}

/// Whether the box in device pixels is clear of the clip, with a pixel to spare for soft edges.
pub(super) fn is_out(r: Rect, clip: &Area) -> bool {
    r.right() < f64::from(clip[0]) - 1.0
        || r.bottom() < f64::from(clip[1]) - 1.0
        || r.x > f64::from(clip[2]) + 1.0
        || r.y > f64::from(clip[3]) + 1.0
}

fn rect([x0, y0, x1, y1]: [f64; 4]) -> Rect {
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn edges(r: Rect) -> [f64; 4] {
    [r.x, r.y, r.right(), r.bottom()]
}

/// `None` for anywhere.
fn reach(list: &DisplayList, known: &dyn Fn(&DisplayList) -> Reach) -> Option<Reach> {
    let (mut saves, mut clips) = (Vec::new(), Vec::new());
    let (mut m, mut clip) = (Affine::IDENTITY, None);
    let mut all: Option<[f64; 4]> = None;
    for cmd in &list.cmds {
        let (r, m) = match cmd {
            Cmd::Save { transform, .. } => {
                saves.push(m);
                m = m.then_inner(*transform);
                continue;
            }
            // Where there is none, the walk has a problem to tell.
            Cmd::Restore => {
                m = saves.pop()?;
                continue;
            }
            Cmd::PushClip(c) => {
                clips.push(clip);
                clip = Some(within(edges(m.map_rect(c.rect)), clip));
                continue;
            }
            Cmd::PopClip => {
                clip = clips.pop()?;
                continue;
            }
            Cmd::List(l) | Cmd::Group(l) => (inside(l, known)?, m),
            Cmd::Child { transform, list, .. } => (inside(list, known)?, m.then_inner(*transform)),
            // How far an effect goes is known once its source is.
            Cmd::Texture(_) | Cmd::Effect(_) => return None,
            // A vertex shader moves what it draws.
            Cmd::Shader(s) if s.program.vertex.is_some() => return None,
            Cmd::Shader(s) => (solid(s.rect), m),
            // The ink takes a while to find.
            Cmd::Text(t) if t.selection.is_none() => (solid(near(t)), m),
            _ => (solid(drawn_box(cmd)?), m),
        };
        let Some(r) = r else { continue };
        let r = within(edges(m.map_rect(rect(r))), clip);
        if !r.iter().all(|v| v.is_finite()) {
            return None;
        }
        all = Some(all.map_or(r, |a| [a[0].min(r[0]), a[1].min(r[1]), a[2].max(r[2]), a[3].max(r[3])]));
    }
    Some(all.map_or(Reach::Nothing, Reach::Within))
}

fn solid(r: Rect) -> Option<[f64; 4]> {
    (!r.is_empty()).then(|| edges(r))
}

/// Of a list in another one.
fn inside(list: &DisplayList, known: &dyn Fn(&DisplayList) -> Reach) -> Option<Option<[f64; 4]>> {
    let r = match known(list) {
        Reach::Unknown => reach(list, known)?,
        r => r,
    };
    match r {
        Reach::Unknown | Reach::Anywhere => None,
        Reach::Nothing => Some(None),
        Reach::Within(r) => Some(Some(r)),
    }
}

/// `r` cut by the clip. What is beside it stays, flat, on the clip's edge: the clip rounds to whole pixels, which can
/// show the soft edge of what only just misses it.
fn within(r: [f64; 4], clip: Option<[f64; 4]>) -> [f64; 4] {
    let Some(c) = clip else { return r };
    let cut = |v: f64, i: usize| v.max(c[i]).min(c[i + 2]);
    [cut(r[0], 0), cut(r[1], 1), cut(r[2], 0), cut(r[3], 1)]
}

/// What a text without a selection draws into at most, from its lines alone.
pub(super) fn near(t: &dux_scene::TextCmd) -> Rect {
    let line = t.layout.lines().first().map_or(0.0, |l| l.rect.h);
    let r = rect_of(t);
    Rect::new(t.origin.x, t.origin.y, r.w, r.h).inflate(2.0 * line + 2.0)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use dux_scene::*;

    use super::*;

    fn boxed(x: f64, y: f64, w: f64, h: f64) -> Cmd {
        Cmd::from(RectCmd {
            rect: Rect::new(x, y, w, h),
            radii: [0.0; 4],
            fill: Paint::Solid(Color::WHITE),
            border: 0.0,
            border_color: Color::WHITE,
            antialias: true,
        })
    }

    fn list(cmds: Vec<Cmd>) -> Rc<DisplayList> {
        Rc::new(DisplayList { cmds })
    }

    fn of(cmds: Vec<Cmd>) -> Reach {
        Reach::of(&list(cmds), &|_| Reach::Unknown)
    }

    #[test]
    fn a_list_reaches_as_far_as_what_is_in_it() {
        let clip = |x, y, w, h| Cmd::PushClip(Clip { rect: Rect::new(x, y, w, h), radii: [0.0; 4] });
        let save = |transform| Cmd::Save { transform, opacity: 1.0 };
        let child = |x, y, l| Cmd::Child { transform: Affine::translate(x, y), opacity: 1.0, list: l };
        assert_eq!(of(vec![]), Reach::Nothing);
        assert_eq!(of(vec![boxed(5.0, 5.0, 0.0, 9.0)]), Reach::Nothing);
        let inner = list(vec![boxed(-5.0, 1.0, 10.0, 10.0)]);
        let all = of(vec![boxed(0.0, 0.0, 4.0, 4.0), child(100.0, 50.0, inner.clone()), child(0.0, 0.0, list(vec![]))]);
        assert_eq!(all, Reach::Within([0.0, 0.0, 105.0, 61.0]));
        let turned = vec![save(Affine::rotate(90.0)), Cmd::List(inner.clone()), Cmd::Restore];
        assert_eq!(of(turned), Reach::Within([-11.0, -5.0, -1.0, 5.0]));
        // Cut by its clips, and on their edge where it is beside them.
        let cut = vec![clip(0.0, 0.0, 50.0, 50.0), clip(20.0, 0.0, 90.0, 9.0), boxed(0.0, 4.0, 100.0, 100.0)];
        assert_eq!(of(cut), Reach::Within([20.0, 4.0, 50.0, 9.0]));
        assert_eq!(
            of(vec![clip(20.0, 0.0, 9.0, 9.0), boxed(0.0, 0.0, 5.0, 5.0)]),
            Reach::Within([20.0, 0.0, 20.0, 5.0])
        );
        let after = vec![clip(20.0, 0.0, 9.0, 9.0), Cmd::PopClip, boxed(0.0, 0.0, 5.0, 5.0)];
        assert_eq!(of(after), Reach::Within([0.0, 0.0, 5.0, 5.0]));
        // What isn't told apart is walked.
        for odd in [vec![Cmd::Restore], vec![Cmd::PopClip], vec![boxed(f64::NAN, 0.0, 1.0, 1.0)]] {
            assert_eq!(of(vec![child(0.0, 0.0, list(odd))]), Reach::Anywhere);
        }
        // What is known of a list isn't worked out again.
        let known = Reach::of(&list(vec![child(1.0, 0.0, inner)]), &|_| Reach::Within([0.0, 0.0, 1.0, 1.0]));
        assert_eq!(known, Reach::Within([1.0, 0.0, 2.0, 1.0]));
    }

    #[test]
    fn a_reach_is_out_with_a_pixel_to_spare() {
        let r = Reach::Within([0.0, 0.0, 10.0, 10.0]);
        let clip = [0.0, 0.0, 100.0, 100.0];
        let out = |x, y| r.out_of(&clip, Affine::translate(x, y).then_inner(Affine::scale(2.0, 2.0))).is_some();
        assert!(out(-21.5, 0.0) && out(0.0, 101.5) && !out(-20.5, 0.0) && !out(0.0, 100.5) && !out(50.0, 50.0));
        assert_eq!(Reach::Nothing.out_of(&clip, Affine::IDENTITY), Some(None));
        assert_eq!(Reach::Anywhere.out_of(&clip, Affine::translate(900.0, 0.0)), None);
    }
}
