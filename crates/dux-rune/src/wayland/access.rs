//! `Accessible` data for AT-SPI, through Rune's accessibility bridge. Rune talks to the bus on a thread of its own.
//! What it hears there is noted for our loop, and a window has a tree only while the desktop wants one.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dux_scene::{AccessTree, WindowEvent};
use rune_a11y::linux::Adapter;
use rune_a11y::{ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, TreeUpdate};

use super::RunePlatform;
use super::wake::Wake;
use crate::access;

/// What Rune's thread has for ours.
#[derive(Clone)]
struct Word {
    wake: Arc<Wake>,
    on: Arc<AtomicBool>,
    asked: Arc<Mutex<Vec<ActionRequest>>>,
}

impl Word {
    fn adapter(wake: &Arc<Wake>) -> (Self, Adapter) {
        let word = Self { wake: wake.clone(), on: Arc::default(), asked: Arc::default() };
        let adapter = Adapter::new(word.clone(), word.clone(), word.clone());
        (word, adapter)
    }

    fn turn(&self, on: bool) {
        self.on.store(on, Ordering::Release);
        self.wake.wake();
    }

    fn is_on(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }
}

impl ActivationHandler for Word {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        // Only our thread can make it, and gives it once awake.
        self.turn(true);
        None
    }
}

impl DeactivationHandler for Word {
    fn deactivate_accessibility(&mut self) {
        self.turn(false);
    }
}

impl ActionHandler for Word {
    fn do_action(&mut self, request: ActionRequest) {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).push(request);
        self.wake.wake();
    }
}

/// Hears whether the desktop wants trees at all. It has none itself.
#[derive(Default)]
pub(super) struct Sentinel {
    hears: RefCell<Option<(Word, Adapter)>>,
    /// Whether windows may have a tree.
    given: Cell<bool>,
}

impl Sentinel {
    pub fn listen(&self, wake: &Arc<Wake>) {
        self.hears.borrow_mut().get_or_insert_with(|| Word::adapter(wake));
    }

    fn is_on(&self) -> bool {
        self.hears.borrow().as_ref().is_some_and(|s| s.0.is_on())
    }
}

/// A window as assistive technology sees it.
pub(super) struct Access {
    word: Word,
    adapter: RefCell<Adapter>,
    tree: RefCell<Rc<AccessTree>>,
    given: Cell<bool>,
    focused: Cell<bool>,
}

impl Access {
    pub fn new(wake: &Arc<Wake>, tree: Rc<AccessTree>) -> Self {
        let (word, adapter) = Word::adapter(wake);
        let (given, focused) = Default::default();
        Self { word, adapter: RefCell::new(adapter), tree: RefCell::new(tree), given, focused }
    }

    pub fn set(&self, tree: Rc<AccessTree>, title: &str) {
        self.tree.replace(tree);
        self.update(title);
    }

    pub fn update(&self, title: &str) {
        self.adapter.borrow_mut().update_if_active(|| {
            let tree = self.tree.borrow();
            rune_a11y::linux::set_application_name(&tree.application_name);
            access::update(&tree, 1.0, Some(title))
        });
    }

    pub fn set_focused(&self, on: bool) {
        if self.focused.replace(on) != on {
            self.adapter.borrow_mut().update_window_focus_state(on);
        }
    }

    /// Gives the tree once the bus is ready for it, and says what was asked meanwhile.
    pub fn hear(&self, title: &str) -> Vec<WindowEvent> {
        let on = self.word.is_on();
        if self.given.replace(on) != on && on {
            self.update(title);
        }
        let asked = std::mem::take(&mut *self.word.asked.lock().unwrap_or_else(|e| e.into_inner()));
        asked.into_iter().filter_map(|r| access::asked(r, &self.tree.borrow())).collect()
    }
}

impl RunePlatform {
    /// Gives the windows on screen a tree while one is wanted.
    pub(super) fn settle_access(&self) {
        let on = self.sentinel.is_on();
        if self.sentinel.given.replace(on) || on {
            self.windows().iter().for_each(|w| w.settle_access(on));
        }
    }

    pub(super) fn hear_access(&self) {
        if self.sentinel.given.get() {
            self.windows().iter().for_each(|w| w.hear_access());
        }
    }
}
