// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{WeakObj, flag};
use dux_quick::settling;
use std::collections::BTreeMap;
#[derive(Default)]
struct Generation {
    complete: Cell<bool>,
    /// The windows in the order they show: as written, each after those in it.
    windows: RefCell<Vec<WeakObj>>,
    singletons: RefCell<BTreeMap<String, WeakObj>>,
    pending: RefCell<Vec<WeakObj>>,
}
fn generation(e: &Engine) -> Rc<Generation> {
    e.provided_or(Generation::default)
}
pub use settling::{after, ready};
pub struct Singleton;
impl Native for Singleton {
    fn complete(&self, o: &Obj) {
        if o.parent().is_none()
            && let Some(ctx) = o.ctx()
        {
            generation(o.engine()).singletons.borrow_mut().insert(ctx.doc().url().to_string(), o.downgrade());
        }
    }
}
pub struct Persistent(pub Cell<bool>);
impl Native for Persistent {
    fn complete(&self, o: &Obj) {
        enrol(o)
    }
}
/// Has the object given what its equal in the config before kept, or told that there is none.
pub fn enrol(o: &Obj) {
    let g = generation(o.engine());
    if g.complete.get() {
        let w = o.downgrade();
        o.engine().later(move || {
            if let Some(o) = w.upgrade() {
                take_over(&o, None)
            }
        })
    } else {
        g.pending.borrow_mut().push(o.downgrade())
    }
}
fn take_over(o: &Obj, old: Option<&Obj>) {
    if o.is_class(&models::LAZY) {
        models::reload(o, false)
    } else if o.is_class(&lock::LOCK) {
        lock::reload(o, old)
    } else if o.is_class(&socket::SERVER) {
        socket::reload(o, old)
    } else {
        restore(o, old)
    }
}
fn restore(o: &Obj, old: Option<&Obj>) {
    if o.state::<Persistent>().unwrap().0.replace(true) {
        return;
    }
    let old = old.filter(|x| x.is_class(&PERSIST));
    if let Some(prev) = old {
        for i in o.ty().declared().filter(|i| !o.ty().props[*i].has(flag::READONLY)) {
            let name = o.ty().props[i].name;
            let Some(j) = prev.ty().slot(name) else { continue };
            let value = prev.get(j);
            // Never move a JS reference into another generation's heap.
            let value = match value {
                Value::Object(_) | Value::List(_) | Value::Type(_) | Value::Edge(..) | Value::Undefined => continue,
                Value::Js(ref r) if let Some(ms) = prev.engine().js().date(r) => o.engine().js().date_object(ms),
                Value::Array(_) | Value::Js(_) => json::decode(o, &json::encode(prev, value, 0)),
                v => v,
            };
            if let Err(err) = o.write(i, value) {
                o.engine().warn(&err)
            }
        }
    }
    o.emit(persist::LOADED, &[]);
    if old.is_some() {
        o.emit(persist::RELOADED, &[])
    }
}
fn find(scope: &Obj, id: &str) -> Option<Obj> {
    for child in scope.owned_children() {
        if child.is_class(&RELOADABLE) {
            if child.string(reloadable::ID).as_ref() == id {
                return Some(child);
            }
        } else if let Some(found) = find(&child, id) {
            return Some(found);
        }
    }
    None
}
fn visit(o: &Obj, old: Option<&Obj>) {
    if o.is_class(&PERSIST) || o.is_class(&lock::LOCK) || o.is_class(&socket::SERVER) {
        take_over(o, old);
        return;
    }
    if o.is_class(&models::LAZY) {
        let prev = old.filter(|v| v.is_class(&models::LAZY)).and_then(|v| v.stored_obj(models::lazy::ITEM));
        models::reload(o, prev.is_some());
        if let Some(item) = o.stored_obj(models::lazy::ITEM) {
            visit(&item, prev.as_ref())
        }
        return;
    }
    if o.is_class(&models::VARIANTS) {
        let before = old.filter(|x| x.is_class(&models::VARIANTS)).map(models::instances).unwrap_or_default();
        for (key, item) in models::instances(o) {
            let prev = before.iter().find(|(v, _)| v.same(&key)).map(|(_, c)| c);
            visit(&item, prev)
        }
        return;
    }
    let direct = o.is_class(&SCOPE);
    let children = |o: &Obj| {
        if direct && o.is_class(&SCOPE) {
            values(o, &o.get(scope::CHILDREN)).iter().filter_map(Value::as_object).collect()
        } else {
            o.owned_children()
        }
    };
    let before = old.map(children).unwrap_or_default();
    for (i, child) in children(o).iter().enumerate() {
        if child.is_class(&RELOADABLE) {
            let id = child.string(reloadable::ID);
            let matched = if !id.is_empty() {
                old.and_then(|p| find(p, &id))
            } else if direct {
                before.get(i).cloned()
            } else {
                None
            };
            visit(child, matched.as_ref())
        } else {
            visit(child, old)
        }
    }
    if o.is_class(&window::WINDOW) {
        generation(o.engine()).windows.borrow_mut().push(o.downgrade())
    }
}
/// After create/finish, while the previous root and its singletons are still alive.
pub fn reload(new_root: &Obj, old_root: Option<&Obj>) {
    reload_with_roots(new_root, old_root, [])
}

pub fn reload_with_roots<'a>(
    new_root: &Obj,
    old_root: Option<&Obj>,
    extra: impl IntoIterator<Item = (&'a Obj, Option<&'a Obj>)>,
) {
    let e = new_root.engine();
    if generation(e).complete.get() {
        return;
    }
    hand_over(new_root, old_root, extra);
    if old_root.is_none() {
        post_reload(e)
    } else {
        let weak = e.downgrade();
        let old = old_root.map(Obj::downgrade);
        e.later(move || {
            if old.and_then(|w| w.upgrade()).is_none()
                && let Some(e) = weak.upgrade()
            {
                post_reload(&e)
            }
        })
    }
}

/// The first half of `reload_with_roots`. The caller ends the config before, also one that nothing is kept of, and then
/// calls `post_reload`.
pub fn hand_over<'a>(
    new_root: &Obj,
    old_root: Option<&Obj>,
    extra: impl IntoIterator<Item = (&'a Obj, Option<&'a Obj>)>,
) {
    let e = new_root.engine();
    let g = generation(e);
    if g.complete.get() {
        return;
    }
    #[cfg(target_os = "linux")]
    if let Some(old) = old_root {
        crate::notifications::handover(e, old.engine())
    }
    visit(new_root, old_root);
    for (root, previous) in extra {
        visit(root, previous);
    }
    let before = old_root.map(|o| generation(o.engine()).singletons.borrow().clone()).unwrap_or_default();
    let singletons = g.singletons.borrow().clone();
    for (url, w) in singletons {
        if let Some(o) = w.upgrade() {
            visit(&o, before.get(&url).and_then(WeakObj::upgrade).as_ref())
        }
    }
    g.complete.set(true);
    for w in g.pending.take() {
        if let Some(o) = w.upgrade() {
            take_over(&o, None)
        }
    }
}
/// Called after the old generation is destroyed, before its replacement handles external events.
pub fn post_reload(e: &Engine) {
    let g = generation(e);
    if let Some(mut hooks) = settling::release(e) {
        let windows = g.windows.take();
        hooks.sort_by_key(|(o, _)| windows.iter().position(|w| w.same(o)).unwrap_or(windows.len()));
        for (w, f) in hooks {
            if let Some(o) = w.upgrade() {
                f(&o)
            }
        }
    }
}
pub fn reload_finished(e: &Engine, result: Result<(), &str>) {
    if let Ok(o) = e.singleton(&e.native_type(&GLOBAL)) {
        match result {
            Ok(()) => o.emit(global::DONE, &[]),
            Err(s) => o.emit(global::FAILED, &[s.into()]),
        }
    }
}
