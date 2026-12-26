//! What is alive, for finding what grows in a process that runs for weeks. Only built with the feature `census`.

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::engine::Engine;
use crate::object::{Obj, Trace};

#[derive(Default)]
struct Born {
    all: Vec<Trace>,
    /// How many there may be before those that are gone are left out.
    room: usize,
}

thread_local! {
    // Of the thread and not of the engine: what matters most is what keeps an engine that should be gone.
    static BORN: RefCell<Born> = RefCell::default();
}

#[derive(Default, Debug)]
pub struct Census {
    /// More than one says that a reload left something behind.
    pub engines: usize,
    pub objects: usize,
    /// Destroyed, and still held by someone.
    pub held: usize,
    pub bindings: usize,
    pub connections: usize,
    pub timers: usize,
    pub js_bytes: usize,
    /// By document and place in it, or by class. The held ones are marked.
    pub kinds: BTreeMap<String, usize>,
}

pub(crate) fn born(o: &Obj) {
    BORN.with_borrow_mut(|b| {
        if b.all.len() >= b.room {
            b.all.retain(Trace::is_there);
            b.room = (b.all.len() * 2).max(1 << 12);
        }
        b.all.push(o.trace());
    });
}

/// Counts after a collection, so that garbage isn't taken for growth.
pub fn take(current: &Engine) -> Census {
    current.js().collect_garbage();
    let there: Vec<Obj> = BORN.with_borrow_mut(|b| {
        // A dead trace still pins the Rc allocation until we drop its weak
        // reference. Clear it before the allocator reports live bytes.
        b.all.retain(Trace::is_there);
        b.all.iter().filter_map(Trace::object).collect()
    });
    let mut census = Census::default();
    let mut engines = vec![current.clone()];
    for o in &there {
        if !engines.iter().any(|e| e.is(o.engine())) {
            engines.push(o.engine().clone());
        }
        let (bindings, connections) = o.relations();
        census.bindings += bindings;
        census.connections += connections;
        let mut kind = o.ty().place();
        if !o.engine().is(current) {
            kind.insert_str(0, "old engine: ");
        }
        if o.is_destroyed() {
            census.held += 1;
            kind.insert_str(0, "destroyed: ");
        }
        *census.kinds.entry(kind).or_default() += 1;
    }
    census.objects = there.len() - census.held;
    census.engines = engines.len();
    census.timers = engines.iter().map(Engine::timer_count).sum();
    census.js_bytes = current.js().heap_bytes();
    census
}

#[test]
fn the_census_releases_dead_allocations_but_reports_held_objects() {
    let engine = Engine::new(crate::engine::tests::Empty);
    let obj = Obj::of(&engine, &crate::builtin::QT_OBJECT);
    obj.destroy();
    assert_eq!(take(&engine).held, 1);
    drop(obj);
    assert_eq!(take(&engine).held, 0);
    BORN.with_borrow(|b| assert!(b.all.iter().all(Trace::is_there)));
    engine.shut_down();
}
