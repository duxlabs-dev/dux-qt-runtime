//! One timeline per engine. A window supplies presentation times. A single
//! watchdog keeps time moving when there are no frames (including headless QML).
//! While nobody sees a window, it only wakes for what comes to an end.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

use dux_engine::{Engine, WeakEngine};

const FRAME: Duration = Duration::from_millis(16);
/// How long windows may take for a frame before time moves on without them. Longer than a frame at 24 Hz.
pub(crate) const STALLED: Duration = Duration::from_millis(48);

/// Follows the timeline.
trait Listener {
    fn tick(&self, now: Instant);
    /// When it has to be told the time even if nobody sees a window.
    fn due(&self, tick: Instant) -> Option<Instant>;
}

struct Closures<F, D>(F, D);

impl<F: Fn(Instant), D: Fn(Instant) -> Option<Instant>> Listener for Closures<F, D> {
    fn tick(&self, now: Instant) {
        (self.0)(now);
    }

    fn due(&self, tick: Instant) -> Option<Instant> {
        (self.1)(tick)
    }
}

#[cfg(not(test))]
fn read() -> Instant {
    Instant::now()
}

#[cfg(not(test))]
fn is_frozen() -> bool {
    false
}

#[cfg(test)]
fn is_frozen() -> bool {
    FROZEN.get().is_some()
}

#[cfg(test)]
fn read() -> Instant {
    FROZEN.get().unwrap_or_else(Instant::now)
}

#[cfg(test)]
thread_local! {
    static FROZEN: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Stops the clock on this thread until it is dropped, so that only a test's own ticks move the time.
#[cfg(test)]
pub(crate) struct Frozen(pub Instant);

#[cfg(test)]
impl Frozen {
    pub fn new() -> Self {
        let now = Instant::now();
        FROZEN.set(Some(now));
        Self(now)
    }
}

#[cfg(test)]
impl Drop for Frozen {
    fn drop(&mut self) {
        FROZEN.set(None);
    }
}

#[derive(Default)]
struct Clock {
    entries: RefCell<Vec<Weak<dyn Listener>>>,
    count: Cell<usize>,
    timer: Cell<Option<u64>>,
    /// When the timer's last tick should have been. The next follows that, or each one's delay would add to the rest.
    due: Cell<Option<Instant>>,
    now: Cell<Option<Instant>>,
    last: Cell<Option<Instant>>,
    /// The windows were asked for a frame and gave none.
    unseen: Cell<bool>,
    /// The scene whose frames move the time, and when its last was.
    leader: Cell<Option<(usize, Instant)>>,
}

pub struct Subscription {
    engine: WeakEngine,
    clock: Rc<Clock>,
    _call: Rc<dyn Listener>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        let c = &self.clock;
        c.count.set(c.count.get() - 1);
        if c.count.get() == 0 {
            if let (Some(id), Some(e)) = (c.timer.take(), self.engine.upgrade()) {
                e.cancel(id);
            }
            c.due.set(None);
            c.unseen.set(false);
            if c.now.get().is_none() {
                c.entries.borrow_mut().clear();
                c.last.set(None);
            }
        }
    }
}

/// For what moves for as long as it needs, seen or not.
pub fn subscribe(e: &Engine, f: impl Fn(Instant) + 'static) -> Subscription {
    subscribe_due(e, f, Some)
}

/// For what only matters to who looks at it, and goes on where it would be once someone does.
pub fn subscribe_seen(e: &Engine, f: impl Fn(Instant) + 'static) -> Subscription {
    subscribe_due(e, f, |_| None)
}

/// `due` says when it has to be called while nobody sees a window, given when the next frame would be.
pub fn subscribe_due(
    e: &Engine,
    f: impl Fn(Instant) + 'static,
    due: impl Fn(Instant) -> Option<Instant> + 'static,
) -> Subscription {
    let clock = e.provided_or(Clock::default);
    let call: Rc<dyn Listener> = Rc::new(Closures(f, due));
    clock.entries.borrow_mut().push(Rc::downgrade(&call));
    clock.count.set(clock.count.get() + 1);
    if clock.unseen.get() {
        // One that is seen may be among the windows by now.
        crate::scene::ask_for_frames(e);
    }
    clock.look_again(e);
    Subscription { engine: e.downgrade(), clock, _call: call }
}

impl Subscription {
    /// It is due at another time than it said.
    pub fn moved(&self) {
        if let Some(e) = self.engine.upgrade() {
            self.clock.look_again(&e);
        }
    }
}

impl Clock {
    fn look_again(&self, e: &Engine) {
        if self.unseen.get()
            && let Some(id) = self.timer.take()
        {
            e.cancel(id);
        }
        self.arm(e);
    }

    fn arm(&self, e: &Engine) {
        if self.timer.get().is_some() || self.count.get() == 0 {
            return;
        }
        let now = Instant::now();
        let tick = next(self.due.get(), now);
        let Some(due) = self.first_due(tick) else { return };
        self.due.set(Some(tick));
        self.wait(e, due);
    }

    fn first_due(&self, tick: Instant) -> Option<Instant> {
        if !self.unseen.get() {
            return Some(tick);
        }
        let entries = self.entries.borrow();
        entries.iter().filter_map(Weak::upgrade).filter_map(|l| l.due(tick)).min().map(|due| due.max(tick))
    }

    fn wait(&self, e: &Engine, due: Instant) {
        let id = e.at(due, Duration::ZERO, |e| {
            let Some(clock) = e.provided::<Clock>() else { return };
            clock.timer.set(None);
            if is_frozen() {
                return clock.arm(e);
            }
            let now = read();
            let unseen = clock.unseen.get();
            e.frame_callbacks(|| advance(&clock, now, |l| !unseen || l.due(now).is_some_and(|due| due <= now)));
            if !unseen && crate::scene::ask_for_frames(e) {
                clock.unseen.set(true);
            }
            clock.arm(e);
        });
        self.timer.set(Some(id));
    }
}

/// The tick after `now` of a timer whose last was due at `last`. One that was missed isn't made up for.
fn next(last: Option<Instant>, now: Instant) -> Instant {
    let Some(last) = last else { return now + FRAME };
    let late = now.saturating_duration_since(last).as_nanos() % FRAME.as_nanos();
    last.max(now) + FRAME - Duration::from_nanos(late as u64)
}

pub fn now(e: &Engine) -> Instant {
    let Some(c) = e.provided::<Clock>() else { return read() };
    c.now.get().unwrap_or_else(|| {
        let now = read();
        c.last.get().map_or(now, |last| last.max(now))
    })
}

pub fn active(e: &Engine) -> bool {
    e.provided::<Clock>().is_some_and(|c| c.count.get() != 0)
}

/// Whether a scene should go on with another frame after one at `now` that had something new to show or not. A single
/// one that does moves the time for all: the frames of the others would only cut it finer.
pub(crate) fn leads(e: &Engine, scene: usize, now: Instant, is_new: bool) -> bool {
    let Some(c) = e.provided::<Clock>().filter(|c| c.count.get() != 0) else { return false };
    let follows = |(of, at): (usize, Instant)| of != scene && now.saturating_duration_since(at) < STALLED;
    if !is_new && c.leader.get().is_some_and(follows) {
        return false;
    }
    c.leader.set(Some((scene, now)));
    true
}

/// Advances all current animations once. A handler can drop a subscription
/// or append a new one. The latter starts at this instant and ticks next frame.
pub fn tick(e: &Engine, now: Instant) {
    if let Some(c) = e.provided::<Clock>() {
        c.unseen.set(false);
        e.frame_callbacks(|| advance(&c, now, |_| true));
        // Frames keep the time, so the timer has nothing to do while they come.
        match c.timer.get() {
            Some(id) => e.postpone(id, STALLED),
            None if c.count.get() != 0 => c.wait(e, Instant::now() + STALLED),
            None => {}
        }
    }
}

fn advance(c: &Clock, now: Instant, wants: impl Fn(&dyn Listener) -> bool) {
    if c.count.get() == 0 || c.now.get().is_some() || c.last.get().is_some_and(|t| t >= now) {
        return;
    }
    c.now.set(Some(now));
    let end = c.entries.borrow().len();
    for i in 0..end {
        let call = c.entries.borrow()[i].upgrade();
        if let Some(call) = call.filter(|l| wants(&**l)) {
            call.tick(now);
        }
    }
    c.now.set(None);
    c.last.set((c.count.get() != 0).then_some(now));
    let mut entries = c.entries.borrow_mut();
    if entries.len() != c.count.get() {
        entries.retain(|f| f.strong_count() > 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        animation::{NUMBER_ANIMATION, animation as a, property as p},
        fixture,
        item::{ITEM, item as i},
    };
    use dux_engine::{Obj, Value};

    #[test]
    fn ticks_keep_to_their_times() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(next(None, at(5)), at(5) + FRAME);
        for (last, now, then) in [(16, 16, 32), (16, 21, 32), (16, 31, 32), (16, 32, 48), (16, 70, 80), (16, 10, 32)] {
            assert_eq!(next(Some(at(last)), at(now)), at(then), "{last} {now}");
        }
    }

    #[test]
    fn mutations_during_a_frame() {
        let o = fixture::create("import QtQuick\nItem {}");
        let engine = o.engine();
        let start = Instant::now();
        let later = Rc::new(RefCell::new(None));
        let other = later.clone();
        let count = Rc::new(Cell::new(0));
        let n = count.clone();
        let e = engine.clone();
        let first = subscribe(engine, move |t| {
            assert_eq!(t, now(&e));
            let n = n.clone();
            let next = subscribe(&e, move |_| n.set(n.get() + 1));
            other.replace(Some(next));
        });
        later.replace(Some(subscribe(engine, |_| panic!("cancelled earlier in this frame"))));
        tick(engine, start);
        assert_eq!(count.get(), 0);
        drop(first);
        tick(engine, start + FRAME);
        assert_eq!(count.get(), 1);
        later.take();
        assert!(!active(engine));
        assert!(engine.next_due().is_none());
        o.destroy();
    }

    #[test]
    fn the_timer_rests_while_frames_come() {
        let o = fixture::create("import QtQuick\nItem {}");
        let e = o.engine();
        let kept = subscribe(e, |_| {});
        let alone = e.next_due().unwrap();
        tick(e, Instant::now());
        let before = Instant::now();
        let due = e.next_due().unwrap();
        assert!(due > alone && due > before + FRAME * 2);
        drop(kept);
        assert!(e.next_due().is_none());
        o.destroy();
    }

    /// A window that is covered in the middle of an animation gets no more frames.
    #[test]
    fn an_animation_ends_without_the_frames_it_began_with() {
        let o = fixture::create("import QtQuick\nItem { NumberAnimation on x { to: 10; duration: 100 } }");
        let e = o.engine();
        tick(e, Instant::now());
        tick(e, Instant::now() + FRAME);
        let begin = Instant::now();
        while active(e) && begin.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(e.next_due().unwrap().saturating_duration_since(Instant::now()));
            e.poll();
        }
        assert_eq!(o.num(i::X), 10.);
        o.destroy();
    }

    /// Runs what comes due for as long, and says how often that was.
    fn wakes(e: &Engine, during: Duration) -> usize {
        let end = Instant::now() + during;
        let mut wakes = 0;
        while let Some(due) = e.next_due().filter(|due| *due < end) {
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            e.poll();
            wakes += 1;
        }
        wakes
    }

    #[test]
    fn what_never_ends_rests_while_nobody_sees_it() {
        let o = fixture::create(
            "import QtQuick
            Item {
                NumberAnimation on x { from: 0; to: 10; duration: 40; loops: Animation.Infinite }
                SequentialAnimation on y { loops: -1; NumberAnimation { to: 9 } PauseAnimation { duration: 7 } }
                FrameAnimation { running: true }
            }",
        );
        let e = o.engine();
        let scene = crate::scene::Scene::new(e);
        scene.set_visibility(2);
        assert!(wakes(e, FRAME * 4) <= 2);
        assert!(active(e) && e.next_due().is_none());
        // A frame shows where they would be, and has the time kept until it is sure that none follow.
        tick(e, Instant::now());
        assert!(e.next_due().is_some());
        assert!(wakes(e, FRAME * 8) <= 2);
        assert!(e.next_due().is_none());
        o.destroy();
    }

    #[test]
    fn what_ends_or_acts_does_so_unseen() {
        let begin = Instant::now();
        let o = fixture::create(
            "import QtQuick
            Item {
                property int steps
                NumberAnimation on x { to: 10; duration: 300 }
                SequentialAnimation {
                    running: true; loops: Animation.Infinite
                    PauseAnimation { duration: 100 }
                    ScriptAction { script: ++steps }
                }
            }",
        );
        let e = o.engine();
        let scene = crate::scene::Scene::new(e);
        scene.set_visibility(2);
        let count = wakes(e, Duration::from_millis(500));
        assert!(count <= 8, "{count}");
        assert_eq!(o.num(i::X), 10.);
        let steps = o.num(o.ty().slot(dux_engine::Atom::new("steps")).unwrap());
        // A busy machine wakes late. Steps it missed meanwhile are left out.
        let most = (begin.elapsed().as_secs_f64() * 10.).max(5.);
        assert!((1. ..=most).contains(&steps), "{steps} of {most}");
        o.destroy();
    }

    #[derive(Default)]
    struct Asked(Cell<bool>);

    impl crate::scene::Client for Asked {
        fn request_frame(&self) {
            self.0.set(true);
        }
    }

    #[test]
    fn one_window_leads_even_when_what_moves_subscribes_anew() {
        let o = fixture::create("import QtQuick\nItem {}");
        let (e, start) = (o.engine(), Instant::now());
        let kept = subscribe(e, |_| {});
        tick(e, start);
        drop(kept);
        let kept = subscribe(e, |_| {});
        assert!(leads(e, 1, start, true));
        assert!(!leads(e, 2, start + FRAME, false));
        assert!(leads(e, 1, start + FRAME, false));
        let stalled = start + FRAME + STALLED;
        assert!(leads(e, 2, stalled, false) && !leads(e, 3, stalled, false));
        assert!(leads(e, 1, stalled, true) && !leads(e, 2, stalled, false));
        drop(kept);
        assert!(!leads(e, 1, start + FRAME, true));
        o.destroy();
    }

    #[test]
    fn a_window_where_nothing_moves_leaves_the_frames_to_the_one_where_it_does() {
        let o = fixture::create("import QtQuick\nItem { Rectangle { width: 9; height: 9 } }");
        let e = o.engine();
        let [moving, resting] = [(); 2].map(|_| {
            let scene = crate::scene::Scene::new(e);
            scene.set_visibility(2);
            let asked = Rc::new(Asked::default());
            scene.set_client(asked.clone());
            scene.frame(Instant::now());
            (scene, asked)
        });
        crate::item::set_parent_item(&o, Some(moving.0.content()));
        let slot = crate::item::children(&o)[0].clone();
        let steps = Rc::new(Cell::new(0));
        let (count, is_still) = (steps.clone(), Rc::new(Cell::new(false)));
        let still = is_still.clone();
        let kept = subscribe(e, move |_| {
            count.set(count.get() + 1);
            if !still.get() {
                slot.set(i::X, f64::from(count.get()));
            }
        });
        let mut now = Instant::now();
        let mut frames = |of: &(crate::scene::Scene, Rc<Asked>)| {
            now += Duration::from_millis(4);
            let is_asked = of.1.0.replace(false);
            is_asked.then(|| of.0.frame(now));
            is_asked
        };
        crate::scene::ask_for_frames(e);
        assert!(frames(&moving) && frames(&resting));
        let before = steps.get();
        for _ in 0..10 {
            assert!(frames(&moving));
            assert!(!frames(&resting));
        }
        assert_eq!(steps.get(), before + 10);
        // Neither shows a change, and either may be the one that still gets frames.
        is_still.set(true);
        crate::scene::ask_for_frames(e);
        assert!(frames(&resting));
        now += STALLED;
        resting.1.0.set(true);
        resting.0.frame(now);
        assert!(resting.1.0.get());
        drop(kept);
        o.destroy();
    }

    #[test]
    fn thousands_of_number_animations() {
        let o = fixture::create("import QtQuick\nItem {}");
        let e = o.engine();
        let mut pairs = Vec::new();
        for _ in 0..if cfg!(miri) { 16 } else { 4096 } {
            let item = Obj::of(e, &ITEM);
            let anim = Obj::of(e, &NUMBER_ANIMATION);
            anim.set(p::TARGET, item.clone());
            anim.set(p::PROPERTY, Value::str("x"));
            anim.set(p::TO, 2000.);
            anim.set(p::DURATION, 2000);
            pairs.push((item, anim));
        }
        let pairs = Rc::new(pairs);
        let all = pairs.clone();
        let start = Instant::now();
        let trigger = subscribe(e, move |_| {
            for (_, anim) in all.iter() {
                anim.set(a::RUNNING, true);
            }
        });
        tick(e, start);
        drop(trigger);
        let c = e.provided::<Clock>().unwrap();
        let capacity = c.entries.borrow().capacity();
        let timer = c.timer.get().unwrap();
        for frame in 1..=100 {
            tick(e, start + FRAME * frame);
        }
        assert_eq!(c.entries.borrow().capacity(), capacity);
        assert_eq!(c.timer.get(), Some(timer));
        assert!(pairs.iter().all(|(item, _)| item.num(i::X) == 1600.));
        tick(e, start + Duration::from_secs(2));
        assert!(pairs.iter().all(|(item, _)| item.num(i::X) == 2000.));
        assert!(!active(e));
        assert!(e.next_due().is_none());
        o.destroy();
    }
}
