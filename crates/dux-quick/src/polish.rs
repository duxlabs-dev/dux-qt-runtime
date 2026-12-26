//! Layout put off to right before a frame, so that many changes cost one pass.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use dux_engine::{Engine, Obj, WeakObj};

use crate::{item, scene};

#[derive(Default)]
struct Queue {
    waiting: RefCell<Vec<WeakObj>>,
    reveal: RefCell<Vec<WeakObj>>,
    running: Cell<bool>,
}

// Each parent counts a dirty branch once, regardless of how many items
// await polish inside it. Stop as soon as its own parent sees no change.
fn propagate(mut parent: Option<Obj>, add: bool) {
    while let Some(o) = parent {
        let pending = &item::state(&o).unpolished;
        let n = pending.get();
        let next = if add { n + 2 } else { n - 2 };
        pending.set(next);
        if n != 0 && next != 0 {
            break;
        }
        parent = item::parent_item(&o);
    }
}

pub(crate) fn move_branch(old: Option<Obj>, new: Option<Obj>) {
    propagate(old, false);
    propagate(new, true);
}

/// Asks for the item to be laid out before the next frame. Without a window it waits for one.
pub fn request(o: &Obj) {
    if o.is_ending() {
        return;
    }
    let pending = &item::state(o).unpolished;
    let n = pending.get();
    if n & 1 != 0 {
        return;
    }
    pending.set(n | 1);
    if n == 0 {
        propagate(item::parent_item(o), true);
    }
    if scene::of(o).is_some() {
        queue(o);
    }
}

fn clear(o: &Obj) {
    let pending = &item::state(o).unpolished;
    let n = pending.get();
    pending.set(n & !1);
    if n == 1 {
        propagate(item::parent_item(o), false);
    }
}

/// The item has a window now.
pub(crate) fn entered(o: &Obj) {
    if is_requested(o) {
        queue(o);
    }
}

fn queue(o: &Obj) {
    o.engine().provided_or(Queue::default).waiting.borrow_mut().push(o.downgrade());
    // Asks the window for a frame.
    item::restack(o);
}

pub(crate) fn reveal_loaded(o: &Obj) {
    if scene::of(o).is_some()
        && std::iter::successors(item::parent_item(o), item::parent_item).any(|p| is_requested(&p))
    {
        o.engine().provided_or(Queue::default).reveal.borrow_mut().push(o.downgrade());
        return;
    }
    item::hide(o, false);
}

pub fn is_requested(o: &Obj) -> bool {
    item::state(o).unpolished.get() & 1 != 0
}

/// Does it now if it was asked for: an item's children before the item.
pub fn ensure(o: &Obj) {
    match item::state(o).unpolished.get() {
        0 => return,
        1 => (),
        _ => item::present_children(o).iter().for_each(ensure),
    }
    if is_requested(o) {
        run(o);
    }
}

/// Lays the item out, asked for or not.
pub fn run(o: &Obj) {
    clear(o);
    if let Some(v) = item::visual(o) {
        v.polish(o);
    }
}

/// How often each item may ask for itself again before one frame. Others may ask for it as often as they like: a column
/// is asked by each of its rows.
const ROUNDS: usize = 100;
/// What one frame may lay out, for layouts that go on making others. As many as in Qt.
const MOST: usize = 100_000;

/// Does all that was asked for. For whoever draws the frame.
pub fn flush(e: &Engine) {
    let Some(q) = e.provided::<Queue>() else { return };
    if q.running.replace(true) {
        return;
    }
    let mut rounds = HashMap::<u64, usize>::new();
    // The last asked for goes first: contents before what holds them, and what one of them asks for before the others.
    for _ in 0..MOST {
        let Some(next) = q.waiting.borrow_mut().pop() else { break };
        let Some(o) = next.upgrade().filter(|o| !o.is_ending() && is_requested(o) && scene::of(o).is_some()) else {
            continue;
        };
        run(&o);
        if !is_requested(&o) {
            continue;
        }
        let n = rounds.entry(o.id()).or_default();
        *n += 1;
        if *n >= ROUNDS {
            clear(&o);
            if *n == ROUNDS {
                o.warn("Polish loop detected");
            }
        }
    }
    for o in q.waiting.take().iter().filter_map(WeakObj::upgrade) {
        clear(&o);
        o.warn("Polish loop detected");
    }
    for o in q.reveal.take().iter().filter_map(WeakObj::upgrade) {
        item::hide(&o, false);
    }
    q.running.set(false);
}

#[test]
fn pending_subtrees_follow_reparenting_and_multiple_requests() {
    let root = crate::fixture::create("import QtQuick\nItem { Item { Item {} Item {} } Item {} }");
    let branches = item::children(&root);
    let leaves = item::children(&branches[0]);
    for child in &leaves {
        request(child);
        request(child);
    }
    assert_eq!(item::state(&root).unpolished.get(), 2);
    assert!(!is_requested(&root));
    item::set_parent_item(&branches[0], None);
    assert_eq!(item::state(&root).unpolished.get(), 0);
    ensure(&root);
    assert!(is_requested(&leaves[1]));
    item::set_parent_item(&branches[0], Some(&branches[1]));
    run(&leaves[0]);
    assert_eq!(item::state(&root).unpolished.get(), 2);
    ensure(&root);
    assert!(!is_requested(&leaves[1]));
    assert_eq!(item::state(&root).unpolished.get(), 0);
}

#[test]
fn child_polish_can_request_another_pass() {
    struct Again;
    impl item::Visual for Again {
        fn polish(&self, o: &Obj) {
            let parent = item::parent_item(o).unwrap();
            assert!(is_requested(&parent));
            request(o);
        }
    }
    let root = crate::fixture::create("import QtQuick\nItem { Item {} }");
    let child = &item::children(&root)[0];
    item::set_visual(child, &Again);
    request(&root);
    request(child);
    ensure(&root);
    assert!(!is_requested(&root));
    assert!(is_requested(child));
    assert_eq!(item::state(&root).unpolished.get(), 2);
    child.destroy();
    assert_eq!(item::state(&root).unpolished.get(), 0);
}
