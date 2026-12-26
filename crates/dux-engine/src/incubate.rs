//! Making objects a little at a time, between other events: what `Loader`, `Repeater`, views and `incubateObject` do.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use crate::create::Making;
use crate::engine::{Engine, WeakEngine};
use crate::error::Error;
use crate::object::Obj;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Done when the call returns.
    Now,
    /// From the event loop.
    Later,
    /// As part of what is being made around it: later when that is, and that one is only ready with this one.
    Nested,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// Cancelled.
    Null = 0,
    Ready = 1,
    Loading = 2,
    Error = 3,
}

type Make = Box<dyn FnOnce() -> Result<Making, Error>>;
type Done = Box<dyn FnOnce(Result<Obj, Error>)>;

/// One object being made. Dropping it changes nothing: [`Self::cancel`] stops it.
#[derive(Clone)]
pub struct Incubator(Rc<Inner>);

struct Inner {
    engine: WeakEngine,
    later: bool,
    delegate: Cell<bool>,
    status: Cell<Status>,
    /// `run` is further up the stack.
    busy: Cell<bool>,
    // The owner can still supply an input in itemChanged or loaded.
    publishing: Cell<bool>,
    make: RefCell<Option<Make>>,
    making: RefCell<Option<Making>>,
    /// Kept while others are waited for.
    result: RefCell<Option<Result<Obj, Error>>>,
    done: RefCell<Option<Done>>,
    /// Those started inside of it.
    waiting: RefCell<Vec<Incubator>>,
    around: Weak<Inner>,
}

impl PartialEq for Incubator {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

impl Engine {
    /// Loader and views need a handle only while construction is deferred.
    /// Keep nested work on the stack when the caller is synchronous.
    pub fn incubate_item(
        &self,
        mode: Mode,
        make: impl FnOnce() -> Result<Making, Error> + 'static,
        done: impl FnOnce(Result<Obj, Error>) + 'static,
    ) -> Option<Incubator> {
        if mode == Mode::Later || self.incubating().is_some_and(|i| i.0.later) {
            let pending = self.incubate(mode, make, done);
            return (pending.status() == Status::Loading).then_some(pending);
        }
        // Qt reports only errors still outstanding after the owner publishes
        // the item, including changes made synchronously by its handlers.
        self.making_starts();
        let result = make().and_then(|mut m| {
            if m.complete_enough() {
                m.go_on(&|| true);
            }
            m.end()
        });
        done(result);
        self.making_ends();
        None
    }

    /// Runs `make`, which starts an object and sets its initial properties, then finishes the object and calls
    /// `done`. With [`Mode::Now`] all of that happens in here.
    pub fn incubate(
        &self,
        mode: Mode,
        make: impl FnOnce() -> Result<Making, Error> + 'static,
        done: impl FnOnce(Result<Obj, Error>) + 'static,
    ) -> Incubator {
        let around = self.incubating().filter(|i| mode == Mode::Nested && i.0.later);
        let i = Incubator(Rc::new(Inner {
            engine: self.downgrade(),
            later: mode == Mode::Later || around.is_some(),
            delegate: Cell::new(false),
            status: Cell::new(Status::Loading),
            busy: Cell::new(false),
            publishing: Cell::new(false),
            make: RefCell::new(Some(Box::new(make))),
            making: RefCell::default(),
            result: RefCell::default(),
            done: RefCell::new(Some(Box::new(done))),
            waiting: RefCell::default(),
            around: around.as_ref().map(|a| Rc::downgrade(&a.0)).unwrap_or_default(),
        }));
        // Errors of bindings wait for its end too, even for its start: what they lack may be there by then.
        self.making_starts();
        i.0.publishing.set(true);
        if let Some(a) = around {
            a.0.waiting.borrow_mut().push(i.clone());
        }
        if i.0.later {
            self.add_incubator(&i);
        } else {
            i.run(&|| true);
        }
        i
    }
}

impl Incubator {
    pub(crate) fn mark_delegate(&self) {
        self.0.delegate.set(true);
    }

    pub fn status(&self) -> Status {
        self.0.status.get()
    }

    pub(crate) fn resume(mut self, more: &dyn Fn() -> bool) {
        // A paused ancestor may still have Connections to install.
        let mut around = self.0.around.upgrade();
        while let Some(parent) = around {
            around = parent.around.upgrade();
            if parent.making.borrow().is_some() {
                self = Self(parent);
            }
        }
        self.run(more);
    }

    /// Goes on for as long as `more` says so.
    pub(crate) fn run(&self, more: &dyn Fn() -> bool) {
        let s = &self.0;
        let Some(engine) = s.engine.upgrade() else { return };
        if s.busy.replace(true) {
            return;
        }
        let before = engine.set_incubating(Some(self.clone()));
        let mut go = true;
        let make = s.make.borrow_mut().take();
        if let Some(make) = make {
            match make() {
                Ok(mut m) => {
                    m.pause();
                    *s.making.borrow_mut() = Some(m);
                }
                Err(e) => *s.result.borrow_mut() = Some(Err(e)),
            }
            go = more();
        }
        // Outside of its cell while it runs: what it runs may cancel it.
        let making = if go { s.making.borrow_mut().take() } else { None };
        if let Some(mut m) = making {
            m.resume();
            // Unlike with `createObject`, nothing runs when a required property has no value.
            if !m.complete_enough() || m.go_on(more) {
                *s.result.borrow_mut() = Some(m.end());
            } else {
                m.pause();
                *s.making.borrow_mut() = Some(m);
            }
        }
        engine.set_incubating(before);
        if s.delegate.get() && self.status() == Status::Loading && !s.waiting.borrow().is_empty() {
            let built = s.result.take();
            if let Some(Ok(row)) = &built
                && let Some(done) = s.done.take()
            {
                done(Ok(row.clone()));
            }
            *s.result.borrow_mut() = built;
        }
        s.busy.set(false);
        if self.status() == Status::Null {
            self.clear();
        }
        self.settle();
    }

    /// Ends it when nothing is left to do.
    fn settle(&self) {
        let s = &self.0;
        if self.status() != Status::Loading || s.result.borrow().is_none() || !s.waiting.borrow().is_empty() {
            return;
        }
        let Some(result) = s.result.borrow_mut().take() else { return };
        s.status.set(if result.is_ok() { Status::Ready } else { Status::Error });
        self.leave();
        let done = s.done.borrow_mut().take();
        if let Some(done) = done {
            done(result);
        }
        self.finish_publication();
        self.tell_around();
    }

    fn finish_publication(&self) {
        if self.0.publishing.take()
            && let Some(e) = self.0.engine.upgrade()
        {
            e.making_ends();
        }
    }

    fn leave(&self) {
        if let Some(e) = self.0.engine.upgrade() {
            e.remove_incubator(self);
        }
    }

    fn tell_around(&self) {
        if let Some(a) = self.0.around.upgrade().map(Self) {
            a.0.waiting.borrow_mut().retain(|i| i != self);
            a.settle();
        }
    }

    /// Finishes now.
    pub fn force(&self) {
        while self.status() == Status::Loading {
            let next = self.0.waiting.borrow().first().cloned();
            match next {
                Some(i) => i.force(),
                // Asked for from inside of itself.
                None if self.0.busy.get() => return,
                None => self.run(&|| true),
            }
        }
    }

    /// Gives up. What exists already is destroyed, and nobody is told.
    pub fn cancel(&self) {
        if self.status() != Status::Loading {
            return;
        }
        self.0.status.set(Status::Null);
        self.leave();
        if !self.0.busy.get() {
            self.clear();
        }
        self.tell_around();
    }

    fn clear(&self) {
        let s = &self.0;
        let inside = s.waiting.take();
        inside.iter().for_each(Self::cancel);
        let gone = (s.make.take(), s.making.take(), s.done.take(), s.result.take());
        if let Some(Ok(o)) = &gone.3 {
            o.destroy();
        }
        drop(gone);
        self.finish_publication();
    }
}
