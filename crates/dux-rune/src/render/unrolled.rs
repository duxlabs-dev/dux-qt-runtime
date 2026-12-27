//! Lists that move, as one run of what they draw.
//!
//! What moves by parts of a pixel, or changes its size, has to be drawn anew. Items leave a few lists each, nearly all
//! of them out of sight in a list that scrolls: this finds what is in sight without walking them, and what it draws
//! goes without marks, as all of it is damage anyway.

use std::rc::Rc;

use dux_scene::{Affine, Cmd, DisplayList, Rect};

use super::batch::{Area, size, union};
use super::damage::{BOXES, Mark, mix};
use super::flatten::{ClipState, Flatten, drawn_box};

/// Holds for any place, scale and opacity of the list.
#[derive(Default)]
pub(super) struct Unrolled {
    /// The list and those in it.
    lists: Vec<Rc<DisplayList>>,
    places: Vec<Place>,
    clips: Vec<At>,
    draws: Vec<Draw>,
}

/// A command: its list, its number there, its place, and the number of the clip around it and 1.
#[derive(Clone, Copy)]
struct At {
    list: u32,
    cmd: u32,
    place: u32,
    clip: u32,
}

#[derive(Clone, Copy, PartialEq)]
struct Place {
    m: Affine,
    opacity: f32,
}

struct Draw {
    at: At,
    /// What it may touch, in the whole list. Without one it is always drawn.
    bound: Option<Rect>,
}

impl Unrolled {
    /// `None` for a list with more ends than starts, which is told of where it is drawn.
    pub fn new(list: &Rc<DisplayList>) -> Option<Self> {
        let mut all = Self::default();
        all.add(list, Place { m: Affine::IDENTITY, opacity: 1.0 }, 0)?;
        Some(all)
    }

    fn place(&mut self, p: Place) -> u32 {
        if self.places.last() != Some(&p) {
            self.places.push(p);
        }
        self.places.len() as u32 - 1
    }

    fn add(&mut self, list: &Rc<DisplayList>, mut p: Place, mut clip: u32) -> Option<()> {
        let number = self.lists.len() as u32;
        self.lists.push(list.clone());
        let (mut saves, mut clips) = (Vec::new(), Vec::new());
        let inner = |p: Place, m: Affine, opacity: f32| Place { m: p.m.then_inner(m), opacity: p.opacity * opacity };
        for (i, cmd) in list.cmds.iter().enumerate() {
            let at = |all: &mut Self| At { list: number, cmd: i as u32, place: all.place(p), clip };
            match cmd {
                Cmd::Save { transform, opacity } => {
                    saves.push(p);
                    p = inner(p, *transform, *opacity);
                }
                Cmd::Restore => p = saves.pop()?,
                Cmd::PushClip(_) => {
                    clips.push(clip);
                    let at = at(self);
                    self.clips.push(at);
                    clip = self.clips.len() as u32;
                }
                Cmd::PopClip => clip = clips.pop()?,
                Cmd::List(l) => self.add(l, p, clip)?,
                Cmd::Child { transform, opacity, list } => self.add(list, inner(p, *transform, *opacity), clip)?,
                _ => {
                    let at = at(self);
                    let bound = drawn_box(cmd).map(|r| p.m.map_rect(r));
                    self.draws.push(Draw { at, bound });
                }
            }
        }
        Some(())
    }

    fn cmd(&self, at: At) -> &Cmd {
        &self.lists[at.list as usize].cmds[at.cmd as usize]
    }
}

impl Flatten<'_> {
    /// Draws the list where [`Flatten`] is, as [`Flatten::list`] would.
    pub(super) fn unrolled(&mut self, all: &Unrolled) {
        let (m, opacity, clip) = (self.m, self.opacity, self.clip);
        let mut clips = vec![None; all.clips.len() + 1];
        clips[0] = Some(clip);
        let mut touched = Vec::new();
        self.touched = None;
        for d in &all.draws {
            if d.bound.is_some_and(|b| self.is_out(m.map_rect(b))) {
                continue;
            }
            let c = self.clip_of(all, d.at.clip, (m, clip), &mut clips);
            let p = all.places[d.at.place as usize];
            (self.m, self.opacity, self.clip) = (m.then_inner(p.m), opacity * p.opacity, c);
            match all.cmd(d.at) {
                // These have marks of their own.
                Cmd::Texture(def) => self.texture(def),
                Cmd::Group(l) => self.group(l),
                _ if self.opacity <= 0.0 || c.is_empty() => {}
                cmd => {
                    self.one(cmd, false);
                    self.gather(&mut touched);
                }
            }
            self.clip = clip;
        }
        (self.m, self.opacity) = (m, opacity);
        for area in touched {
            // Like no other: it moved.
            let key = mix(self.lists.clock(), self.marks.all.len() as u64);
            self.marks.all.push(Mark { key, area, inner: 0, far: 0 });
        }
    }

    /// Adds what was drawn without a mark to a few boxes.
    fn gather(&mut self, all: &mut Vec<Area>) {
        let Some(area) = self.touched.take().filter(|a| size(*a) > 0.0) else { return };
        let full = all.len() == BOXES;
        match all.last_mut() {
            Some(last) if full || size(union(*last, area)) <= 1.5 * (size(*last) + size(area)) => {
                *last = union(*last, area);
            }
            _ => all.push(area),
        }
    }

    fn clip_of(
        &mut self,
        all: &Unrolled,
        n: u32,
        base: (Affine, ClipState),
        known: &mut [Option<ClipState>],
    ) -> ClipState {
        if let Some(c) = known[n as usize] {
            return c;
        }
        let at = all.clips[n as usize - 1];
        let around = self.clip_of(all, at.clip, base, known);
        let before = (self.m, self.clip);
        (self.m, self.clip) = (base.0.then_inner(all.places[at.place as usize].m), around);
        if let Cmd::PushClip(c) = all.cmd(at) {
            self.push_clip(c);
        }
        let c = self.clip;
        (self.m, self.clip) = before;
        known[n as usize] = Some(c);
        c
    }
}
