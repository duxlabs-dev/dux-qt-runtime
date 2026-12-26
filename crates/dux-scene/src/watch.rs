//! What else a main loop can wait for besides its windows.

use std::cell::RefCell;
use std::os::fd::BorrowedFd;
use std::rc::{Rc, Weak};

pub trait Source {
    fn descriptor(&self) -> BorrowedFd<'_>;
    /// Whether it waits to write as well as to read.
    fn writes(&self) -> bool {
        false
    }
    /// Called from the loop when the descriptor is ready or broken. It must not block.
    fn ready(&self);
}

/// The sources of a loop, each until its owner lets it go.
#[derive(Default)]
pub struct Watched(RefCell<Vec<Weak<dyn Source>>>);

impl Watched {
    pub fn add(&self, source: &Rc<impl Source + 'static>) {
        let source: Weak<dyn Source> = Rc::downgrade(&(source.clone() as Rc<dyn Source>));
        self.0.borrow_mut().push(source);
    }

    pub fn sources(&self) -> Vec<Rc<dyn Source>> {
        let mut all = self.0.borrow_mut();
        all.retain(|s| s.strong_count() > 0);
        all.iter().filter_map(Weak::upgrade).collect()
    }
}
