//! The cases of one engine, which run one after another.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;
use std::time::Instant;

use dux_engine::builtin::Level;
use dux_engine::{Atom, Engine, Error, Obj, Value, WeakObj};
use dux_scene::{Point, TouchPhase};

use crate::report::Report;

pub struct Session {
    pub report: Rc<Report>,
    /// Whether Qt's `windowShown` is true.
    shown: Cell<bool>,
    /// Without a runner, or once it says so.
    started: Cell<bool>,
    running: Cell<bool>,
    cases: RefCell<Vec<WeakObj>>,
    ready: RefCell<VecDeque<WeakObj>>,
    results: RefCell<Vec<WeakObj>>,
    pub(crate) fingers: RefCell<BTreeMap<u64, (TouchPhase, Point)>>,
    pub(crate) next_fingers: RefCell<BTreeMap<u64, (TouchPhase, Point)>>,
    began: Instant,
    /// How far the clock of the events is ahead, for clicks not to become double ones.
    ahead: Cell<u64>,
}

impl Session {
    /// For a runner, which calls [`Self::start`] once the window is there.
    pub fn new(report: Rc<Report>) -> Self {
        Self {
            report,
            shown: Cell::default(),
            started: Cell::default(),
            running: Cell::default(),
            cases: RefCell::default(),
            ready: RefCell::default(),
            results: RefCell::default(),
            fingers: RefCell::default(),
            next_fingers: RefCell::default(),
            began: Instant::now(),
            ahead: Cell::default(),
        }
    }

    pub(crate) fn of(e: &Engine) -> Rc<Self> {
        e.provided_or(|| {
            let session = Self::new(Rc::new(Report::silent()));
            session.started.set(true);
            session
        })
    }

    pub(crate) fn is_shown(&self) -> bool {
        self.shown.get()
    }

    pub(crate) fn follow(&self, result: &Obj) {
        self.results.borrow_mut().push(result.downgrade());
    }

    pub fn is_started(&self) -> bool {
        self.started.get()
    }

    pub fn start(&self, e: &Engine) {
        if self.started.replace(true) {
            return;
        }
        self.next(e);
        self.shown.set(true);
        let all = std::mem::take(&mut *self.results.borrow_mut());
        for result in all.iter().filter_map(WeakObj::upgrade) {
            result.set(crate::result::result::WINDOW_SHOWN, true);
        }
    }

    /// A case is complete.
    pub(crate) fn join(&self, case: &Obj) {
        self.cases.borrow_mut().push(case.downgrade());
        self.offer(case);
    }

    /// Queues a case that joined when its `when` is true.
    pub(crate) fn offer(&self, case: &Obj) {
        let is_it = |c: &WeakObj| c.is(case);
        let waits = flag(case, "when") && !flag(case, "completed") && !flag(case, "running");
        if waits && self.cases.borrow().iter().any(is_it) && !self.ready.borrow().iter().any(is_it) {
            self.ready.borrow_mut().push_back(case.downgrade());
            self.next(case.engine());
        }
    }

    fn next(&self, e: &Engine) {
        if !self.started.get() || self.running.get() {
            return;
        }
        let Some(case) = std::iter::from_fn(|| self.ready.borrow_mut().pop_front()).find_map(|c| c.upgrade()) else {
            return;
        };
        self.running.set(true);
        let engine = e.downgrade();
        e.later(move || {
            let Some(e) = engine.upgrade() else { return };
            let run = case.member(Atom::new("qtest_run")).map(|m| e.js().member_function(&case, m));
            match run.filter(|_| !case.is_destroyed()) {
                Some(run) => e.run(&run, &Value::Object(case.clone()), &[]),
                None => Self::of(&e).finished(&e),
            }
        });
    }

    pub(crate) fn finished(&self, e: &Engine) {
        self.running.set(false);
        self.next(e);
        if self.report.is_silent() && self.is_done() {
            e.quit(0);
        }
    }

    /// Whether nothing runs and no case is left that has to.
    pub fn is_done(&self) -> bool {
        let open = |c: &Obj| !c.is_ending() && !flag(c, "completed") && !flag(c, "optional");
        self.is_idle() && !self.cases.borrow().iter().filter_map(WeakObj::upgrade).any(|c| open(&c))
    }

    pub fn is_idle(&self) -> bool {
        !self.running.get() && self.ready.borrow().is_empty()
    }

    /// What `console` prints.
    pub fn log(&self, e: &Engine, category: &str, level: Level, text: &str) {
        let kind = match level {
            Level::Debug => "QDEBUG",
            Level::Info => "QINFO",
            Level::Warning => "QWARN",
            Level::Error => "QCRITICAL",
        };
        let place = e.script_places().into_iter().next().unwrap_or_default();
        self.report.message(kind, &format!("{category}: {text}"), &place, |p| fits(e, p, text));
    }

    pub fn warning(&self, e: &Engine, error: &Error) {
        let text = error.to_string();
        self.report.message("QWARN", &text, "", |p| fits(e, p, &text));
    }

    /// The time of an event now.
    pub(crate) fn clock(&self) -> u64 {
        self.began.elapsed().as_millis() as u64 + self.ahead.get()
    }

    pub(crate) fn skip_double_click(&self, ms: u64) {
        self.ahead.set(self.ahead.get() + ms);
    }
}

fn flag(o: &Obj, name: &str) -> bool {
    o.get_named(name).is_some_and(|v| v.truthy())
}

/// Whether a message is the text a test gave, or matches its expression.
fn fits(e: &Engine, pattern: &Value, text: &str) -> bool {
    let Value::Js(r) = pattern else { return *pattern.text() == *text };
    let test = e.js().get(r, "test");
    e.call(&test, pattern, &[Value::str(text)]).is_ok_and(|v| v.truthy())
}
