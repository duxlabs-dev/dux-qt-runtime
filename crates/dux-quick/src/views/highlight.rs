//! The highlight, and the view that keeps it in sight.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use dux_engine::{Obj, Value};

use crate::clock::{self, Subscription};
use crate::item::{self, ITEM, item as i};
use crate::motion::{SmoothState, Smoothed};
use crate::polish;
use crate::views::list::{is_list, list_view};
use crate::views::place::Shape;
use crate::views::scroll::{self, Axis, viewport};
use crate::views::view::{Reason, State, has_no_size, state, view};

pub struct Highlight {
    pub item: Obj,
    pos: Cell<f64>,
    /// Where it is or goes.
    goal: Cell<f64>,
    /// Along the way, across it, and the size along it.
    motion: Cell<[SmoothState; 3]>,
    ticking: RefCell<Option<Subscription>>,
    last: Cell<Option<Instant>>,
}

impl Highlight {
    fn size(&self, sh: &Shape) -> f64 {
        sh.size(&self.item)
    }
}

impl State {
    fn highlight(&self) -> Option<Rc<Highlight>> {
        self.highlight.borrow().clone()
    }

    pub fn stop_highlight(&self) {
        if let Some(h) = self.highlight() {
            h.ticking.take();
        }
    }

    /// The highlight is on its way, and the view goes along.
    pub fn is_following(&self) -> bool {
        self.reason.get() == Reason::Current && self.highlight().is_some_and(|h| h.ticking.borrow().is_some())
    }

    pub fn make_highlight(&self, o: &Obj) {
        let old = self.highlight.take();
        let had = old.is_some();
        if let Some(h) = old {
            h.ticking.take();
            item::set_parent_item(&h.item, None);
            h.item.retire();
        }
        let current = self.current.borrow().clone();
        let Some(c) = current else {
            if had {
                o.set(view::HIGHLIGHT_ITEM, Value::Null);
            }
            return;
        };
        let made = match o.obj(view::HIGHLIGHT) {
            Some(c) => self.make_item(o, &c, 0.0),
            None => {
                let plain = Obj::of(o.engine(), &ITEM);
                plain.set_parent(Some(o));
                item::set_parent_item(&plain, Some(&scroll::content(o)));
                plain.mark_complete();
                Some(plain)
            }
        };
        let Some(item) = made else {
            o.set(view::HIGHLIGHT_ITEM, Value::Null);
            return;
        };
        let sh = Shape::of(o);
        let h = Rc::new(Highlight {
            item: item.clone(),
            pos: Cell::new(0.0),
            goal: Cell::new(0.0),
            motion: Cell::default(),
            ticking: RefCell::default(),
            last: Cell::default(),
        });
        *self.highlight.borrow_mut() = Some(h.clone());
        if o.flag(view::FOLLOWS) {
            let to = [c.pos.get(), self.across(&sh, &c.item), sh.size(&c.item)];
            h.motion.set(to.map(SmoothState::new));
            h.goal.set(to[0]);
            self.put_highlight(&sh, &h);
        }
        o.set(view::HIGHLIGHT_ITEM, item);
    }

    fn across(&self, sh: &Shape, item: &Obj) -> f64 {
        item.num(if sh.axis == Axis::X { i::Y } else { i::X })
    }

    /// Sends the highlight to the current item.
    pub fn update_highlight(&self, o: &Obj) {
        let current = self.current.borrow().clone();
        if current.is_some() != self.highlight.borrow().is_some() {
            self.make_highlight(o);
        }
        let (Some(c), Some(h)) = (current, self.highlight()) else { return };
        let sh = Shape::of(o);
        if o.flag(view::FOLLOWS) {
            let cross = if sh.axis == Axis::X { i::HEIGHT } else { i::WIDTH };
            if h.item.num(cross) == 0.0 {
                h.item.set(cross, sh.cross_size(&c.item));
            }
            let to = [c.pos.get(), self.across(&sh, &c.item), sh.size(&c.item)];
            self.send(o, &h, to);
        }
        self.follow_highlight(o);
    }

    /// The highlight is at the current item at once, and may leave its range.
    pub fn is_instant(&self, o: &Obj) -> bool {
        o.num(view::MOVE_DURATION) == 0.0 && o.flag(view::FOLLOWS) && !matches!(self.range(o), Some((_, _, true)))
    }

    /// An instant one, for a current item that has the size it had.
    pub fn jumps(&self, o: &Obj) -> bool {
        let current = self.current.borrow().clone();
        let (Some(c), Some(h)) = (current, self.highlight()) else { return false };
        let sh = Shape::of(o);
        self.is_instant(o) && h.motion.get()[2].target() == sh.size(&c.item)
    }

    /// The highlight was sent to where the current item isn't.
    pub fn is_highlight_elsewhere(&self, o: &Obj) -> bool {
        let place = self.current.borrow().as_ref().map(|c| c.pos.get());
        let is_elsewhere = self.highlight.borrow().as_ref().zip(place).is_some_and(|(h, place)| h.goal.get() != place);
        is_elsewhere && o.flag(view::FOLLOWS)
    }

    /// The highlight is where the current item is, and as large. Then a view that gets smaller doesn't go back to it.
    pub fn is_settled(&self, o: &Obj) -> bool {
        let current = self.current.borrow().clone();
        let (Some(c), Some(h)) = (current, self.highlight()) else { return false };
        let is_resting = h.ticking.borrow().is_none();
        is_resting && h.pos.get() == c.pos.get() && h.motion.get()[2].target() == Shape::of(o).size(&c.item)
    }

    /// The current item's place was a guess while it was out of sight.
    pub fn correct_highlight(&self, o: &Obj) {
        if self.is_highlight_elsewhere(o) {
            if self.is_instant(o) {
                // Ahead of the next frame, for all the rows that come until then.
                self.guessed.set(true);
                return polish::request(o);
            }
            self.update_highlight(o);
        }
    }

    /// Whoever places the view ends the way of the highlight: it is at the current item at once. Only its size goes on.
    pub fn land_highlight(&self, o: &Obj) {
        let current = self.current.borrow().clone();
        let (Some(c), Some(h)) = (current, self.highlight()) else { return };
        if o.flag(view::FOLLOWS) {
            let sh = Shape::of(o);
            let [.., size] = h.motion.get();
            h.motion.set([SmoothState::new(c.pos.get()), SmoothState::new(self.across(&sh, &c.item)), size]);
            self.put_highlight(&sh, &h);
            self.update_highlight(o);
        }
    }

    fn send(&self, o: &Obj, h: &Rc<Highlight>, to: [f64; 3]) {
        h.goal.set(to[0]);
        let duration_ms = o.num(view::MOVE_DURATION) as i32;
        let of = |velocity, duration_ms| Smoothed { velocity, duration_ms, ..Smoothed::default() };
        // A grid's takes the same time for any way, and its cells have one size.
        let rules = if is_list(o) {
            let resize = of(o.num(list_view::RESIZE_VELOCITY), o.num(list_view::RESIZE_DURATION) as i32);
            [of(o.num(list_view::MOVE_VELOCITY), duration_ms), of(-1.0, 0), resize]
        } else {
            [of(-1.0, duration_ms), of(-1.0, duration_ms), of(-1.0, 0)]
        };
        let mut m = h.motion.get();
        let mut moving = false;
        for ((m, rule), to) in m.iter_mut().zip(rules).zip(to) {
            if m.value != to {
                m.retarget(rule, to);
                moving |= m.value != to;
            } else if h.ticking.borrow().is_some() {
                *m = SmoothState::new(to);
            }
        }
        h.motion.set(m);
        if !moving {
            h.ticking.take();
            self.move_and_follow(o, h);
        } else if h.ticking.borrow().is_none() {
            h.last.set(Some(clock::now(o.engine())));
            let me = o.downgrade();
            let s = clock::subscribe(o.engine(), move |now| {
                if let Some(o) = me.upgrade() {
                    state(&o).tick(&o, now);
                }
            });
            *h.ticking.borrow_mut() = Some(s);
        }
    }

    fn tick(&self, o: &Obj, now: Instant) {
        let Some(h) = self.highlight() else { return };
        let ms = h.last.replace(Some(now)).map_or(0, |l| now.saturating_duration_since(l).as_millis() as u32);
        let mut m = h.motion.get();
        // All of them go on, also after one that isn't done.
        let done = m.iter_mut().filter_map(|m| (!m.advance(ms)).then_some(())).count() == 0;
        h.motion.set(m);
        if done {
            h.ticking.take();
        }
        self.move_and_follow(o, &h);
        self.follow_highlight(o);
    }

    /// The view goes along with the place first, for which it gets its rows, and then with the size.
    fn move_and_follow(&self, o: &Obj, h: &Rc<Highlight>) {
        let sh = Shape::of(o);
        let [pos, across, size] = h.motion.get().map(|m| m.value);
        if pos != h.pos.get() && size != h.size(&sh) {
            let place = || self.current.borrow().as_ref().map(|c| c.pos.get());
            let guess = place();
            h.pos.set(pos);
            self.move_highlight(&sh, h, across);
            self.follow_highlight(o);
            self.put_highlight(&sh, h);
            if place() != guess {
                // The rows that came put it where it is, and are there already.
                let was = self.following.replace(true);
                self.follow_highlight(o);
                self.following.set(was);
            }
            return;
        }
        self.put_highlight(&sh, h);
    }

    fn put_highlight(&self, sh: &Shape, h: &Highlight) {
        let [pos, across, size] = h.motion.get().map(|m| m.value);
        h.pos.set(pos);
        h.item.set(if sh.axis == Axis::X { i::WIDTH } else { i::HEIGHT }, size);
        self.move_highlight(sh, h, across);
    }

    fn move_highlight(&self, sh: &Shape, h: &Highlight, across: f64) {
        let along = sh.along(h.pos.get(), h.size(sh));
        let at = if sh.axis == Axis::X { (along, across) } else { (across, along) };
        item::set_position(&h.item, dux_scene::Point::new(at.0, at.1));
    }

    /// Scrolls so that the highlight is in sight, or in its range.
    fn follow_highlight(&self, o: &Obj) {
        let current = self.current.borrow().clone();
        let (Some(c), Some(h)) = (current, self.highlight()) else { return };
        if self.reason.get() != Reason::Current || has_no_size(o) {
            return;
        }
        let sh = Shape::of(o);
        let (now, view) = (self.position(o, &sh), viewport(o, sh.axis));
        let (start, size) = (h.pos.get(), sh.pitch.unwrap_or_else(|| h.size(&sh)));
        let to = if let Some((begin, end, strict)) = self.range(o) {
            let to = now.max(start - end + size).min(start - begin);
            if strict { to } else { self.within(o, &sh, to) }
        } else if !o.flag(view::FOLLOWS) {
            // Neither the highlight nor the view goes there on its own.
            return;
        } else {
            // The header comes with the first row and the footer with the last, as do the margins.
            let [before, after] = self.margins(o, &sh);
            let line = c.index.get().map(|i| sh.line(i));
            let by = match line {
                Some(0) => -self.header_size(o, &sh) - before,
                Some(l) if l + 1 == sh.lines(self.count_now()) => self.footer_size(o, &sh) + after,
                _ => 0.0,
            };
            let (start, own, len) = (start + by, c.pos.get() + by, sh.pitch.unwrap_or_else(|| sh.size(&c.item)));
            let (mut to, end) = (now, now + view);
            if start + size >= end && own + len >= end {
                // Of a row that is larger than the view the beginning is shown.
                let (last, first, all) =
                    if start + size <= own + len { (start + size, start, size) } else { (own + len, own, len) };
                to = if all > view { first } else { last - view };
            }
            if start < to && own < to { start.max(own) } else { to }
        };
        if to != now {
            self.scroll_to(o, &sh, to);
        }
    }

    /// With a strict range the highlight stays in it while the content moves, and what is under it is current.
    pub fn hold_highlight(&self, o: &Obj, sh: &Shape) {
        let (Some((begin, end, true)), Some(h)) = (self.range(o), self.highlight()) else { return };
        let now = self.position(o, sh);
        let size = sh.pitch.unwrap_or_else(|| h.size(sh));
        let to = h.pos.get().min(now + end - size).max(now + begin);
        if to != h.pos.get() {
            h.ticking.take();
            let mut m = h.motion.get();
            m[0] = SmoothState::new(to);
            h.motion.set(m);
            h.pos.set(to);
            self.move_highlight(sh, &h, m[1].value);
        }
        let current = self.current.borrow().as_ref().and_then(|c| c.index.get());
        if let Some(i) = self.row_near(sh, to, current.unwrap_or(0))
            && current != Some(i)
        {
            self.choose_current(o, i);
        }
    }
}
