//! Gives back memory once a config is still again after much was made or let go: garbage, spare room in lists, and what
//! was linked for a window that closed.
//!
//! How much is told by the objects that came and went, so a config that only shows the time never wakes for it. The work
//! is done in the platform's idle moments, a few milliseconds at a time, and starts over when more comes in between.
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_engine::{Engine, Tidy, WeakObj};

/// After a window closed. Gives closing animations and queued disposals time to finish.
pub const SETTLE: Duration = seconds(2);
/// After the last objects came or went.
const QUIET: Duration = seconds(3);
/// Fewer than these are never much.
const FEW: u64 = 1000;
/// Or than this part of all there are.
const PART: usize = 4;
/// So many in a second add up to nothing: a clock, or figures asked for again and again.
const TRICKLE: u64 = 100;
/// As many are something new, not what the tick of a clock brings.
const NEWS: u64 = 100;
/// What a window left behind goes by then, even where something always moves.
const LATE: Duration = seconds(20);

const fn seconds(n: u64) -> Duration {
    Duration::from_millis(if cfg!(test) { n * 20 } else { n * 1000 })
}

/// What is not a [`Tidy`] can't stop halfway and may take longer than a frame, so each has an idle moment of its own: a
/// popup may be opening by then.
enum Step {
    Closed,
    /// The idle moments collect garbage first.
    Garbage,
    Tidy(Tidy),
    /// The next of [`Rest::done`].
    Done(usize),
}

/// Something to do last, with whether a window closed.
pub type Last = Box<dyn Fn(&Engine, bool)>;

pub struct Rest {
    root: Rc<OnceCell<WeakObj>>,
    collects: bool,
    /// What to do first when a window closed.
    closed: Box<dyn Fn(&Engine)>,
    done: Vec<Last>,
    /// The start has settled.
    started: Cell<bool>,
    /// [`Engine::work`] at the last look, and when that was.
    seen: Cell<(u64, Instant)>,
    /// How much came and went lately, or since the timer last began to wait.
    recent: Cell<u64>,
    timer: Cell<Option<u64>>,
    /// When the last news came while the timer waited. It looks when it is due: moving it would wake the event loop.
    news: Cell<Option<Instant>>,
    late: Cell<Option<u64>>,
    has_closed: Cell<bool>,
    step: RefCell<Option<Step>>,
    /// The platform has idle moments. One that never drew has none.
    idles: Cell<bool>,
}

impl Rest {
    pub fn new(
        root: Rc<OnceCell<WeakObj>>,
        collects: bool,
        closed: impl Fn(&Engine) + 'static,
        done: Vec<Last>,
    ) -> Rc<Self> {
        Rc::new(Self {
            root,
            collects,
            closed: Box::new(closed),
            done,
            started: Cell::default(),
            seen: Cell::new((0, Instant::now())),
            recent: Cell::default(),
            timer: Cell::default(),
            news: Cell::default(),
            late: Cell::default(),
            has_closed: Cell::default(),
            step: RefCell::default(),
            idles: Cell::default(),
        })
    }

    /// A window closed, something large ended, or the start is over, after which much was linked for once.
    pub fn window_closed(self: &Rc<Self>, engine: &Engine) {
        self.has_closed.set(true);
        self.wait(engine, SETTLE);
        if self.late.get().is_none() {
            self.late.set(self.after(engine, LATE, |this, e| {
                this.late.take();
                if this.step.borrow().is_none() {
                    this.step.replace(Some(Step::Closed));
                }
                this.finish(e)
            }))
        }
    }

    /// After each turn of the event loop.
    pub fn look(self: &Rc<Self>, engine: &Engine) {
        let work = engine.work();
        let (seen, at) = self.seen.get();
        if work == seen || !self.started.get() {
            return;
        }
        let now = Instant::now();
        self.seen.set((work, now));
        let waits = self.timer.get();
        let is_on = waits.is_some() || self.step.borrow().is_some();
        let gone = if is_on { 0 } else { now.saturating_duration_since(at).as_millis() as u64 * TRICKLE / 1000 };
        let recent = self.recent.get().saturating_sub(gone) + (work - seen);
        self.recent.set(recent);
        if recent < if is_on { NEWS } else { FEW.max((engine.objects() / PART) as u64) } {
            return;
        }
        if waits.is_some() {
            self.recent.set(0);
            self.news.set(Some(now))
        } else {
            self.wait(engine, QUIET)
        }
    }

    fn wait(self: &Rc<Self>, engine: &Engine, d: Duration) {
        self.stop(engine);
        self.timer.set(self.after(engine, d, |this, e| {
            this.timer.take();
            this.begin(e)
        }));
    }

    fn after(self: &Rc<Self>, engine: &Engine, d: Duration, f: fn(&Rc<Self>, &Engine)) -> Option<u64> {
        let this = Rc::downgrade(self);
        Some(engine.after_with_engine(d, move |e| {
            if let Some(this) = this.upgrade() {
                f(&this, e)
            }
        }))
    }

    /// The wait or the work, not when the latter is late.
    fn stop(&self, engine: &Engine) {
        self.recent.set(0);
        self.news.take();
        self.step.take();
        if let Some(id) = self.timer.take() {
            engine.cancel(id)
        }
    }

    fn begin(self: &Rc<Self>, engine: &Engine) {
        let left = self.news.get().map_or(Duration::ZERO, |at| QUIET.saturating_sub(at.elapsed()));
        if !left.is_zero() {
            return self.wait(engine, left);
        }
        if !self.has_closed.get() && (dux_quick::clock::active(engine) || engine.has_incubators()) {
            return self.wait(engine, QUIET);
        }
        if self.has_closed.get() {
            self.step.replace(Some(Step::Closed));
        } else {
            self.prepare(engine)
        }
        // At the start none may have come yet, and a popup may be opening. What a window left is done late then.
        if !self.idles.get() && !self.has_closed.get() {
            self.finish(engine)
        }
    }

    fn prepare(&self, engine: &Engine) {
        self.seen.set((engine.work(), Instant::now()));
        // What only the start called isn't called again.
        engine.forget_calls(!self.started.get());
        if self.idles.get() && (self.collects || !self.started.get()) {
            engine.js().want_collection()
        }
        self.step.replace(Some(Step::Garbage));
    }

    /// All that is left, at once.
    fn finish(&self, engine: &Engine) {
        while let Some(step) = self.step.take() {
            // Not in steps: who begins those has to go on.
            if matches!(step, Step::Garbage) && (self.collects || !self.started.get()) {
                engine.js().collect_garbage()
            }
            self.take(engine, step, || true);
        }
    }

    /// Does one step, or a part of the tidying, and says whether anything is left to do.
    fn take(&self, engine: &Engine, step: Step, more: impl Fn() -> bool) -> bool {
        let mut tidy = match step {
            Step::Closed => {
                (self.closed)(engine);
                self.prepare(engine);
                return true;
            }
            Step::Garbage => self.tidy(engine),
            Step::Tidy(tidy) => tidy,
            Step::Done(i) => {
                (self.done[i])(engine, self.has_closed.get());
                let is_left = i + 1 < self.done.len();
                if is_left {
                    self.step.replace(Some(Step::Done(i + 1)));
                } else {
                    self.end(engine)
                }
                return is_left;
            }
        };
        let next = if tidy.go_on(engine, more) { Step::Tidy(tidy) } else { Step::Done(0) };
        self.step.replace(Some(next));
        true
    }

    fn tidy(&self, engine: &Engine) -> Tidy {
        let root = self.root.get().and_then(WeakObj::upgrade);
        Tidy::new(engine, root.as_ref(), self.has_closed.get())
    }

    fn end(&self, engine: &Engine) {
        self.stop(engine);
        if let Some(id) = self.late.take() {
            engine.cancel(id)
        }
        self.has_closed.set(false);
        self.started.set(true);
        self.seen.set((engine.work(), Instant::now()))
    }

    /// Goes on until then, once the idle moments have no garbage left. Says whether anything is left to do.
    pub fn go_on(&self, engine: &Engine, until: Instant, has_garbage: bool) -> bool {
        let more = || Instant::now() < until;
        self.idles.set(self.idles.get() || more());
        let Some(step) = self.step.take() else { return false };
        // Objects that ended since the last look went with the garbage, which is no news.
        self.seen.set((engine.work(), Instant::now()));
        if has_garbage || !more() {
            self.step.replace(Some(step));
            return true;
        }
        self.take(engine, step, more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_engine::{Obj, builtin::QT_OBJECT};
    use dux_services::env::Env;
    use std::path::Path;

    struct Case {
        engine: Engine,
        rest: Rc<Rest>,
        /// How often it was done, and how often of these after a window closed.
        done: Rc<Cell<(u32, u32)>>,
        objects: Vec<Obj>,
    }

    impl Case {
        fn new() -> Self {
            let docs = crate::documents::Documents::open(Path::new("/shell.qml"), None, Env::default(), None);
            let engine = Engine::new(docs);
            let done = Rc::new(Cell::default());
            let count = done.clone();
            let rest = Rest::new(
                Rc::default(),
                true,
                |_| {},
                vec![
                    Box::new(|_, _| {}),
                    Box::new(move |_, closed| {
                        let (n, c) = count.get();
                        count.set((n + 1, c + closed as u32));
                    }),
                ],
            );
            Self { engine, rest, done, objects: vec![] }
        }

        /// As the event loop does it, with idle moments if there are any.
        fn turns(&self, idles: bool, until: impl Fn(&Self) -> bool, longest: Duration) -> bool {
            let end = Instant::now() + longest;
            while Instant::now() < end {
                self.engine.poll();
                self.rest.look(&self.engine);
                if idles {
                    self.idle(Duration::from_millis(1));
                }
                if until(self) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            false
        }

        fn idle(&self, d: Duration) -> bool {
            let until = Instant::now() + d;
            let garbage = self.engine.js().collect_while(|| Instant::now() < until);
            self.rest.go_on(&self.engine, until, garbage)
        }

        fn started(idles: bool) -> Self {
            let case = Self::new();
            case.rest.window_closed(&case.engine);
            assert!(case.turns(idles, |c| c.done.get() == (1, 1), SETTLE * 20));
            assert!(case.engine.next_due().is_none());
            case
        }

        fn make(&mut self, n: usize) {
            self.objects.extend((0..n).map(|_| Obj::of(&self.engine, &QT_OBJECT)));
        }
    }

    #[test]
    fn the_start_waits_for_its_first_idle_moment() {
        let case = Case::new();
        case.rest.window_closed(&case.engine);
        assert!(case.turns(false, |c| c.rest.step.borrow().is_some(), SETTLE * 20));
        assert_eq!(case.done.get(), (0, 0));
        assert!(case.idle(Duration::from_millis(1)));
        assert_eq!(case.done.get(), (0, 0));
        assert!(case.turns(true, |c| c.done.get() == (1, 1), LATE / 2));
        case.engine.shut_down();
    }

    #[test]
    fn little_that_comes_and_goes_never_sets_a_timer() {
        let mut case = Case::started(true);
        for _ in 0..FEW / 10 {
            // As a clock and its texts would in many hours.
            case.make(5);
            case.objects.clear();
            let (seen, at) = case.rest.seen.get();
            case.rest.seen.set((seen, at - Duration::from_secs(1)));
            case.rest.look(&case.engine);
            assert!(case.engine.next_due().is_none());
        }
        assert_eq!(case.done.get(), (1, 1));
        case.engine.shut_down();
    }

    #[test]
    fn much_is_tidied_once_when_it_is_quiet_again() {
        let mut case = Case::started(true);
        case.make(FEW as usize);
        case.rest.look(&case.engine);
        let first = case.engine.next_due().unwrap();
        // More of it puts it off, without a word to the event loop.
        std::thread::sleep(QUIET / 2);
        case.make(NEWS as usize);
        case.rest.look(&case.engine);
        let news = Instant::now();
        assert_eq!(case.engine.next_due(), Some(first));
        assert!(case.turns(true, |c| c.done.get() == (2, 1), QUIET * 20));
        assert!(news.elapsed() >= QUIET - Duration::from_millis(2));
        assert!(case.engine.next_due().is_none());
        assert!(!case.idle(Duration::from_millis(1)));
        case.engine.shut_down();
    }

    #[test]
    fn news_stop_the_work_that_is_left() {
        let mut case = Case::started(true);
        case.make(FEW as usize);
        assert!(case.turns(false, |c| c.rest.step.borrow().is_some(), QUIET * 20));
        // No time at all does nothing, but says that there is something to do.
        assert!(case.idle(Duration::ZERO));
        case.make(NEWS as usize);
        case.rest.look(&case.engine);
        assert!(case.rest.step.borrow().is_none() && case.engine.next_due().is_some());
        assert_eq!(case.done.get(), (1, 1));
        assert!(case.turns(true, |c| c.done.get() == (2, 1), QUIET * 20));
        case.engine.shut_down();
    }

    #[test]
    fn what_cannot_stop_halfway_has_idle_moments_of_its_own() {
        let case = Case::started(true);
        case.rest.window_closed(&case.engine);
        assert!(case.turns(false, |c| c.rest.step.borrow().is_some(), SETTLE * 20));
        let mut seen = vec![];
        loop {
            let is = match case.rest.step.borrow().as_ref() {
                Some(Step::Closed) => "closed",
                Some(Step::Garbage) => "garbage",
                Some(Step::Tidy(_)) => "tidy",
                Some(Step::Done(i)) => ["rest", "trim"][*i],
                None => break,
            };
            if seen.last() != Some(&is) {
                seen.push(is);
            }
            assert_eq!(case.done.get(), (1, 1));
            case.idle(Duration::from_millis(1));
        }
        seen.retain(|s| *s != "tidy");
        assert_eq!(seen, ["closed", "garbage", "rest", "trim"]);
        assert_eq!(case.done.get(), (2, 2));
        case.engine.shut_down();
    }

    #[test]
    fn what_goes_with_the_garbage_does_not_stop_the_work() {
        let mut case = Case::started(true);
        case.make(FEW as usize);
        assert!(case.turns(false, |c| c.rest.step.borrow().is_some(), QUIET * 20));
        case.objects.truncate(FEW as usize - NEWS as usize);
        assert!(case.rest.go_on(&case.engine, Instant::now(), true));
        case.rest.look(&case.engine);
        assert!(case.rest.step.borrow().is_some());
        assert!(case.turns(true, |c| c.done.get() == (2, 1), QUIET * 20));
        case.engine.shut_down();
    }

    #[test]
    fn what_a_window_left_goes_without_an_idle_moment_and_while_things_move() {
        let mut case = Case::started(false);
        case.rest.window_closed(&case.engine);
        assert!(case.turns(false, |c| c.done.get() == (2, 2), SETTLE * 20));
        // From here on there would be some, but news keep coming.
        case.idle(Duration::from_millis(1));
        case.rest.window_closed(&case.engine);
        let end = Instant::now() + LATE * 20;
        while case.done.get() == (2, 2) {
            assert!(Instant::now() < end);
            case.make(NEWS as usize);
            case.turns(false, |_| false, Duration::from_millis(3));
        }
        assert_eq!(case.done.get(), (3, 3));
        case.engine.shut_down();
    }
}
