// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use std::sync::mpsc::{self, Receiver, Sender};
type Task = Box<dyn FnOnce(&Obj) + Send>;
type Message = (u64, Task);
struct Queue {
    tx: Sender<Message>,
    rx: Receiver<Message>,
    objects: RefCell<std::collections::HashMap<u64, dux_engine::WeakObj>>,
}
#[derive(Clone)]
pub struct Target {
    tx: Sender<Message>,
    id: u64,
    wake: dux_scene::Waker,
}
impl Target {
    pub fn post(&self, task: impl FnOnce(&Obj) + Send + 'static) {
        if self.tx.send((self.id, Box::new(task))).is_ok() {
            (self.wake)()
        }
    }
}
pub fn target(o: &Obj) -> Target {
    let e = o.engine();
    let q = e.provided_or(|| {
        let (tx, rx) = mpsc::channel();
        e.on_poll(poll);
        Queue { tx, rx, objects: Default::default() }
    });
    q.objects.borrow_mut().insert(o.id(), o.downgrade());
    Target { tx: q.tx.clone(), id: o.id(), wake: e.waker() }
}
fn poll(e: &Engine) {
    let Some(q) = e.provided::<Queue>() else { return };
    q.objects.borrow_mut().retain(|_, w| w.upgrade().is_some());
    for (id, task) in q.rx.try_iter() {
        let obj = q.objects.borrow().get(&id).cloned();
        if let Some(w) = obj {
            e.later(move || {
                if let Some(o) = w.upgrade() {
                    task(&o)
                }
            })
        }
    }
}
