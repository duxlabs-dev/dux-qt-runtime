//! Items that go to their new places, come and leave in transitions.

use std::ops::Range;
use std::rc::Rc;

use dux_engine::model::Change;
use dux_engine::{Obj, Slot};
use dux_scene::Point;

use crate::item;
use crate::view_transition as transition;
use crate::views::place::Shape;
use crate::views::view::{Shown, State, attached, state, view};

/// What became of the model's rows, in their indexes now.
#[derive(Default)]
pub struct Causes {
    /// The rows that are new where they are, in order, and whether they are new at all.
    new: Vec<(Range<usize>, bool)>,
    removed: bool,
    /// Items of removed rows that have a transition, and the rows they had.
    gone: Vec<(i32, Obj)>,
    going: Vec<Rc<Shown>>,
}

impl Causes {
    pub fn note(&mut self, c: &Change) {
        match *c {
            Change::Insert { at, count } => {
                self.open(at, count);
                self.new.push((at..at + count, true));
            }
            Change::Move { from, to, count } => {
                let taken = self.cut(from, count);
                self.open(to, count);
                let mut next = 0;
                for (r, is_added) in taken {
                    self.new.push((to + next..to + r.start, false));
                    next = r.end;
                    self.new.push((to + r.start..to + r.end, is_added));
                }
                self.new.push((to + next..to + count, false));
            }
            Change::Remove { at, count } => {
                self.cut(at, count);
                self.removed = true;
            }
            Change::Reset | Change::Data { .. } => {}
        }
        self.new.retain(|(r, _)| !r.is_empty());
        self.new.sort_by_key(|(r, _)| r.start);
        // Rows added one by one are one range.
        self.new.dedup_by(|(next, kind), (r, of)| {
            let joins = r.end == next.start && kind == of;
            if joins {
                r.end = next.end;
            }
            joins
        });
    }

    /// Takes rows out, and gives the new ones among them, counted from the first.
    fn cut(&mut self, at: usize, count: usize) -> Vec<(Range<usize>, bool)> {
        let end = at + count;
        let mut taken = Vec::new();
        for (r, is_added) in &mut self.new {
            let both = r.start.max(at)..r.end.min(end);
            if !both.is_empty() {
                taken.push((both.start - at..both.end - at, *is_added));
            }
            let map = |n: usize| if n >= end { n - count } else { n.min(at) };
            *r = map(r.start)..map(r.end);
        }
        taken
    }

    /// Makes room for rows.
    fn open(&mut self, at: usize, count: usize) {
        for i in 0..self.new.len() {
            let (r, is_added) = self.new[i].clone();
            if r.start >= at {
                self.new[i].0 = r.start + count..r.end + count;
            } else if r.end > at {
                self.new[i].0 = r.start..at;
                self.new.push((at + count..r.end + count, is_added));
            }
        }
    }

    /// Nothing is new where no row was before.
    pub fn start_over(&mut self) {
        self.new.clear();
    }

    /// How many of the rows before the one at `i` are new where they are.
    pub fn new_before(&self, i: usize) -> usize {
        self.new.iter().map(|(r, _)| r.end.min(i).saturating_sub(r.start)).sum()
    }

    fn contains(&self, i: usize, added: bool) -> bool {
        self.new.iter().any(|(r, is_added)| *is_added == added && r.contains(&i))
    }

    pub fn is_added(&self, i: usize) -> bool {
        self.contains(i, true)
    }

    fn is_moved(&self, i: usize) -> bool {
        self.contains(i, false)
    }

    /// It is where no row was before that kept its place.
    pub fn is_new(&self, i: usize) -> bool {
        self.new.iter().any(|(r, _)| r.contains(&i))
    }
}

fn targets(rows: &[Rc<Shown>], change: Option<(&Causes, bool)>) -> Vec<(i32, Obj)> {
    if change.is_some_and(|(causes, added)| !causes.new.iter().any(|(_, a)| *a == added)) {
        return Vec::new();
    }
    let mut targets = Vec::with_capacity(rows.len());
    for s in rows {
        let Some(i) = s.index.get() else { continue };
        if change.is_none_or(|(causes, added)| causes.contains(i, added)) {
            targets.push((i as i32, s.item.clone()));
        }
    }
    targets
}

fn enabled(o: &Obj, slots: &[Slot]) -> Option<Obj> {
    let t = slots.iter().find_map(|s| o.obj(*s))?;
    t.flag(transition::transition::ENABLED).then_some(t)
}

impl State {
    /// Puts the items at their places after a layout.
    pub fn transit(&self, o: &Obj, sh: &Shape, causes: Causes) {
        let rows = self.shown();
        let added = targets(&rows, Some((&causes, true)));
        let moved = targets(&rows, Some((&causes, false)));
        for s in &rows {
            let Some(i) = s.index.get() else { continue };
            let to = self.target(sh, s, i);
            self.put_label(sh, s);
            if s.target.get().is_some_and(|t| t == to) {
                continue;
            }
            let there = item::geometry(&s.item);
            let in_place = there.x == to.x && there.y == to.y && s.target.get().is_none();
            let (slots, targets): (&[Slot], _) = if causes.is_added(i) {
                (&[view::ADD], &added)
            } else if causes.is_moved(i) {
                (&[view::MOVE], &moved)
            } else if in_place {
                continue;
            } else if causes.new.iter().any(|(_, is_added)| *is_added) {
                (&[view::ADD_DISPLACED, view::DISPLACED], &added)
            } else if !causes.new.is_empty() {
                (&[view::MOVE_DISPLACED, view::DISPLACED], &moved)
            } else if causes.removed {
                (&[view::REMOVE_DISPLACED, view::DISPLACED], &causes.gone)
            } else {
                (&[], &added)
            };
            match enabled(o, slots) {
                Some(t) => {
                    self.run(o, &t, s, i as i32, to, targets);
                }
                None if in_place => continue,
                None => {
                    if s.target.take().is_some() {
                        transition::cancel(&s.item);
                    }
                    item::set_position(&s.item, to);
                }
            }
        }
        for (s, (was, _)) in causes.going.iter().zip(&causes.gone) {
            if let Some(t) = enabled(o, &[view::REMOVE]) {
                let at = item::geometry(&s.item);
                self.run(o, &t, s, *was, Point::new(at.x, at.y), &causes.gone);
            }
        }
    }

    pub fn populate(&self, o: &Obj, sh: &Shape) {
        let Some(t) = enabled(o, &[view::POPULATE]) else { return };
        let rows = self.shown();
        let all = targets(&rows, None);
        for s in &rows {
            if let Some(i) = s.index.get() {
                self.run(o, &t, s, i as i32, self.target(sh, s, i), &all);
            }
        }
    }

    fn run(&self, o: &Obj, t: &Obj, s: &Rc<Shown>, index: i32, to: Point, targets: &[(i32, Obj)]) {
        s.target.set(Some(to));
        let (me, weak) = (o.downgrade(), Rc::downgrade(s));
        transition::run(t, &s.item, index, to, targets, move || {
            let Some(s) = weak.upgrade() else { return };
            s.target.set(None);
            if let Some(o) = me.upgrade()
                && s.index.get().is_none()
            {
                state(&o).let_leave(&o, &s.item);
            }
        });
    }

    /// Lets go of an item whose row is gone, or keeps it for as long as it leaves.
    pub fn dismiss(&self, o: &Obj, s: Rc<Shown>, was: usize, causes: &mut Causes) {
        let leaves = enabled(o, &[view::REMOVE]).is_some();
        if !leaves && !attached(o, &s.item).flag(crate::views::view::attached::DELAY) {
            self.release(o, &s);
            return;
        }
        self.leaving.borrow_mut().push(s.clone());
        if leaves {
            causes.gone.push((was as i32, s.item.clone()));
            causes.going.push(s);
        }
    }

    /// An item of a removed row has no reason left to stay, or has another one still.
    pub fn let_leave(&self, o: &Obj, i: &Obj) {
        let done = {
            let mut all = self.leaving.borrow_mut();
            let at = all.iter().position(|s| s.item == *i);
            at.filter(|at| all[*at].target.get().is_none()).map(|at| all.remove(at))
        };
        let Some(s) = done else { return };
        if !i.is_destroyed() && attached(o, i).flag(crate::views::view::attached::DELAY) {
            self.leaving.borrow_mut().push(s);
        } else {
            self.release(o, &s);
            self.free_space(o, i);
        }
    }
}
