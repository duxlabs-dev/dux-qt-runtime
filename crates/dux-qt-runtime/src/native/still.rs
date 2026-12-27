use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use dux_native::{Ask, Print, Sheet};
use dux_rune::text::Residency;

use super::*;

/// What a snapshot keeps instead of a tree.
pub(super) struct Still<S> {
    state: RefCell<Option<S>>,
    residency: RefCell<Option<Rc<Residency>>>,
    ready: RefCell<Option<Ready>>,
    is_waiting: Cell<bool>,
    /// Something in it takes a tree of its own.
    is_apart: Cell<bool>,
}

struct Ready {
    room: Size,
    size: Size,
    scale: f64,
    print: Print,
}

impl<S> Default for Still<S> {
    fn default() -> Self {
        Self {
            state: RefCell::default(),
            residency: RefCell::default(),
            ready: RefCell::default(),
            is_waiting: Cell::default(),
            is_apart: Cell::default(),
        }
    }
}

/// All snapshots of one type.
struct Stills<S: 'static> {
    sheet: RefCell<Option<Sheet<S>>>,
    waiting: RefCell<Vec<WeakObj>>,
}

impl<S> Default for Stills<S> {
    fn default() -> Self {
        Self { sheet: RefCell::default(), waiting: RefCell::default() }
    }
}

struct Asked {
    object: Obj,
    room: Size,
    size: Size,
    is_open: bool,
}

impl Asked {
    fn new(object: &Obj, room: Size, is_open: bool) -> Self {
        Self { object: object.clone(), room, size: room, is_open }
    }

    fn fit(&mut self, asks: Size) {
        let rect = item::local_rect(&self.object);
        let side = |is_set, set: f64, asks| if is_set { set.max(0.) } else { asks };
        self.size.w = side(item::has_width(&self.object), rect.w, asks.w);
        self.size.h = side(item::has_height(&self.object), rect.h, asks.h);
    }
}

impl<S: View> Mount<S> {
    pub(super) fn is_still(&self) -> bool {
        S::SNAPSHOT && !self.still.is_apart.get() && !self.is_mirrored.get() && self.parts.is_empty()
    }

    pub(super) fn still_wait(&self, o: &Obj) {
        if !self.still.is_waiting.replace(true) {
            o.engine().provided_or(Stills::<S>::default).waiting.borrow_mut().push(o.downgrade());
        }
    }

    pub(super) fn still_changed(&self, o: &Obj, slot: Slot) {
        self.still.ready.take();
        self.access.take();
        let Some(mut state) = self.still.state.take() else { return };
        self.dispatching.set(true);
        let mut next = Some(slot);
        while let Some(slot) = next {
            state.changed(o, slot);
            next = self.pending.borrow_mut().pop_front();
        }
        self.dispatching.set(false);
        self.still.state.replace(Some(state));
    }

    pub(super) fn still_redraw(&self) {
        self.still.ready.take();
    }

    pub(super) fn still_drop(&self) {
        self.still.state.take();
        self.still.ready.take();
        self.still.residency.take();
    }

    fn residency(&self, o: &Obj) -> Rc<Residency> {
        let make = || Self::resources(o).residency(Self::waker(o));
        self.still.residency.borrow_mut().get_or_insert_with(make).clone()
    }

    fn still_state(o: &Obj) -> S {
        Self::of(o).still.state.take().unwrap_or_else(|| S::new(o))
    }

    /// The view in `room`, or at the size it asks for where `is_open`.
    fn still_print(&self, o: &Obj, room: Size, is_open: bool, scale: f64) -> Option<Ready> {
        let is_ready = |r: &Ready| r.room == room && r.scale == scale;
        for _ in 0..2 {
            if let Some(ready) = self.still.ready.take().filter(is_ready) {
                return Some(ready);
            }
            // The second time alone.
            Self::print_waiting(Asked::new(o, room, is_open), scale);
        }
        self.still.ready.take()
    }

    fn print_waiting(first: Asked, scale: f64) {
        let stills = first.object.engine().provided_or(Stills::<S>::default);
        Self::of(&first.object).still.is_waiting.set(false);
        let mut asked = vec![first];
        for o in stills.waiting.take().iter().filter_map(WeakObj::upgrade).filter(|o| Self::is_due(o, scale)) {
            let is_open = Self::of(&o).measure.get();
            asked.push(Asked::new(&o, Self::room(&o, is_open), is_open));
        }
        while !asked.is_empty() {
            let fits = Sheet::<S>::fitting(asked.iter().map(|a| a.size), scale);
            let rest = asked.split_off(fits);
            Self::print_sheet(&stills, asked, scale);
            asked = rest;
        }
    }

    /// Whether it waited, and will be drawn before the next frame.
    fn is_due(o: &Obj, scale: f64) -> bool {
        let mount = Self::of(o);
        mount.still.is_waiting.replace(false)
            && !o.is_ending()
            && !mount.failed.get()
            && mount.is_still()
            && polish::is_requested(o)
            && o.flag(item::item::VISIBLE)
            && scene::of(o).is_some_and(|s| s.is_visible() && s.scale() == scale)
    }

    fn print_sheet(stills: &Stills<S>, mut asked: Vec<Asked>, scale: f64) {
        let Some(mut prints) = Self::print(stills, &asked, scale) else { return };
        for (a, print) in asked.iter_mut().zip(&prints).filter(|(a, _)| a.is_open) {
            a.fit(print.implicit);
        }
        if asked.iter().any(|a| a.size != a.room) {
            if Sheet::<S>::fitting(asked.iter().map(|a| a.size), scale) < asked.len() {
                return;
            }
            let Some(sized) = Self::print(stills, &asked, scale) else { return };
            prints.iter_mut().zip(sized).for_each(|(a, b)| a.paint = b.paint);
        }
        for (Asked { object, room, size, .. }, print) in asked.into_iter().zip(prints) {
            Self::of(&object).still.ready.replace(Some(Ready { room, size, scale, print }));
        }
    }

    fn print(stills: &Stills<S>, asked: &[Asked], scale: f64) -> Option<Vec<Print>> {
        let first = &asked[0].object;
        let states: Vec<_> = asked.iter().map(|a| Self::still_state(&a.object)).collect();
        let look = |s: &S| (s.dark(), s.reduced_motion());
        let shared = look(&states[0]);
        let looks_alike = states.iter().all(|s| look(s) == shared);
        let asks = asked.iter().zip(states).map(|(a, state)| Ask {
            state,
            size: a.size,
            residency: Self::of(&a.object).residency(&a.object),
        });
        if !looks_alike {
            asked.iter().zip(asks).for_each(|(a, ask)| drop(Self::of(&a.object).still.state.replace(Some(ask.state))));
            return None;
        }
        let asks = asks.collect();
        let mut sheet = stills.sheet.take().unwrap_or_else(|| Sheet::new(Self::resources(first), S::view));
        let now = clock::now(first.engine());
        let printed = catch_unwind(AssertUnwindSafe(|| sheet.print(now, asks, shared, scale)));
        let (states, prints) = match printed {
            Ok(done) => done,
            Err(panic) if asked.len() == 1 => resume_unwind(panic),
            Err(_) => return None,
        };
        for (a, state) in asked.iter().zip(states) {
            Self::of(&a.object).still.state.replace(Some(state));
        }
        if prints.is_some() {
            stills.sheet.replace(Some(sheet));
        }
        prints
    }

    /// `false` where it takes a tree of its own.
    pub(super) fn draw_still(&self, o: &Obj, scale: f64) -> bool {
        let is_open = self.measure.replace(false);
        let ready = self.still_print(o, Self::room(o, is_open), is_open, scale);
        let Some(ready) = ready else { return self.part_from_still() };
        self.ask(o, ready.print.implicit);
        if o.is_ending() {
            return true;
        }
        let size = Self::room(o, false);
        let ready = if size == ready.size { Some(ready) } else { self.still_print(o, size, false, scale) };
        let Some(ready) = ready else { return self.part_from_still() };
        let events = self.still.state.borrow_mut().as_mut().map(S::events);
        self.access.take();
        self.show(o, ready.print.paint);
        events.unwrap_or_default().deliver(o);
        true
    }

    fn part_from_still(&self) -> bool {
        self.still.is_apart.set(true);
        self.measure.set(true);
        self.still_drop();
        false
    }

    pub(super) fn still_size(&self, o: &Obj, scale: f64) -> Option<Size> {
        Some(self.still_print(o, Self::room(o, true), true, scale)?.print.implicit)
    }

    pub(super) fn still_access(&self, o: &Obj, scale: f64) -> Option<dux_scene::AccessTree> {
        let stills = o.engine().provided_or(Stills::<S>::default);
        Self::print(&stills, &[Asked::new(o, Self::room(o, false), false)], scale)?;
        access::subtree(stills.sheet.borrow().as_ref()?.accessibility())
    }
}
