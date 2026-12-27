use std::cell::RefCell;
use std::sync::{Arc, Mutex, Weak};

use dux_engine::Engine;
use dux_scene::Waker;
pub use dux_services::io::{Io, Mailbox, Source, WeakMailbox};

pub fn io(engine: &Engine) -> Option<Io> {
    Some(engine.provided::<dux_shell::ShellConfig>()?.env.io().clone())
}

#[derive(Default)]
struct Updates(RefCell<Vec<Box<dyn Fn(&Engine) -> bool>>>);

/// Latest snapshot for one generation. An unpublished intermediate value needs no wake.
pub struct Publisher<T> {
    latest: Weak<Mutex<Option<T>>>,
    wake: Waker,
}

impl<T> Publisher<T> {
    pub fn publish(&self, snapshot: T) -> bool {
        let Some(latest) = self.latest.upgrade() else { return false };
        let old = latest.lock().unwrap().replace(snapshot);
        if old.is_none() {
            (self.wake)();
        }
        true
    }
}

pub fn subscribe<T: Send + 'static>(engine: &Engine, apply: impl Fn(&Engine, T) + 'static) -> Publisher<T> {
    let latest = Arc::new(Mutex::new(None));
    let sender = Publisher { latest: Arc::downgrade(&latest), wake: engine.waker() };
    engine.provided_or(Updates::default).0.borrow_mut().push(Box::new(move |engine| {
        let snapshot = latest.lock().unwrap().take();
        if let Some(value) = snapshot {
            apply(engine, value);
        }
        Arc::weak_count(&latest) != 0
    }));
    engine.on_poll(drain);
    sender
}

fn drain(engine: &Engine) {
    let Some(updates) = engine.provided::<Updates>() else { return };
    let mut list = updates.0.take();
    list.retain(|apply| apply(engine));
    updates.0.borrow_mut().extend(list);
}
