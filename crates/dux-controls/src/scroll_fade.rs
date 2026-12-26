//! A style's scroll bar shows while it is used, and goes a moment later.
use std::{
    cell::{Cell, RefCell},
    time::Duration,
};

use dux_engine::{Obj, Slot};
use dux_quick::clock::{self, Subscription};
use dux_quick::item::{self, item as i};

use crate::{
    Style,
    control::{basic, c},
    scroll::{INDICATOR, bar},
    style,
};

#[derive(Default)]
pub(crate) struct Fade {
    is_on: Cell<bool>,
    /// The opacity, which the bar draws by. Its parts have it too, once something asks for them.
    level: Cell<f64>,
    timer: Cell<Option<u64>>,
    frames: RefCell<Option<Subscription>>,
}

/// Opacity at its fullest, how long that takes, how long it stays, and how long it takes to go.
struct Look(f64, u64, u64, u64);

fn look(o: &Obj) -> Look {
    match style::of(o) {
        Style::Material if fades_any(o) => Look(1., 250, 2450, 250),
        _ => Look(0.75, 0, 450, 200),
    }
}

impl Fade {
    fn stop(&self, o: &Obj) {
        if let Some(id) = self.timer.take() {
            o.engine().cancel(id)
        }
        self.frames.take();
    }

    pub fn level(&self) -> f64 {
        self.level.get()
    }

    /// To be called when the bar's look can have changed.
    pub fn update(&self, o: &Obj) {
        if o.state::<crate::Styled>().is_none() || !o.is_complete() && fades_any(o) {
            return;
        }
        let is_on = if o.is_class(&INDICATOR) {
            o.flag(bar::ACTIVE)
        } else {
            o.num(bar::POLICY) == 2. || o.flag(bar::ACTIVE) && o.num(bar::SIZE) < 1.
        };
        let Look(full, enter, stay, leave) = look(o);
        if !o.is_complete() {
            self.is_on.set(is_on);
            return self.paint(o, |_| if is_on { full } else { 0. });
        }
        if self.is_on.replace(is_on) == is_on {
            return;
        }
        self.stop(o);
        if is_on {
            return self.run(o, full, enter);
        }
        self.paint(o, |_| full);
        let me = o.downgrade();
        self.timer.set(Some(o.engine().after(Duration::from_millis(stay), move || {
            let Some(o) = me.upgrade() else { return };
            let fade = crate::scroll::fade(&o);
            fade.timer.set(None);
            fade.run(&o, 0., leave)
        })));
    }

    /// The bar got a part.
    pub fn joined(&self, o: &Obj, part: Slot) {
        if o.state::<crate::Styled>().is_some()
            && basic(o, part)
            && let Some(p) = o.obj(part)
        {
            p.set(i::OPACITY, self.level())
        }
    }

    fn run(&self, o: &Obj, to: f64, ms: u64) {
        if ms == 0 {
            return self.paint(o, |_| to);
        }
        let from = PARTS.map(|part| o.obj(part).map_or(self.level(), |p| p.num(i::OPACITY)));
        let from = [self.level(), from[0], from[1]];
        let (me, start, ms) = (o.downgrade(), clock::now(o.engine()), ms as f64);
        let frames = clock::subscribe(o.engine(), move |now| {
            let Some(o) = me.upgrade() else { return };
            let done = (now.saturating_duration_since(start).as_secs_f64() * 1000. / ms).min(1.);
            let fade = crate::scroll::fade(&o);
            fade.paint(&o, |n| from[n] + (to - from[n]) * done);
            if done == 1. {
                fade.frames.take();
            }
        });
        *self.frames.borrow_mut() = Some(frames);
    }

    /// Gives the bar and its parts, in this order, their opacity.
    fn paint(&self, o: &Obj, level: impl Fn(usize) -> f64) {
        self.level.set(level(0));
        for (n, part) in PARTS.into_iter().enumerate() {
            if (fades_any(o) || basic(o, part))
                && let Some(p) = o.obj(part)
            {
                p.set(i::OPACITY, level(n + 1))
            }
        }
        item::update(o)
    }
}

const PARTS: [Slot; 2] = [c::CONTENT, c::BACKGROUND];

/// Whether what stands in for the style's own parts fades too.
fn fades_any(o: &Obj) -> bool {
    style::of(o) == Style::Material && !o.is_class(&INDICATOR)
}
