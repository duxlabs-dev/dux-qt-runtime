//! The keyboard's focus. Every focus scope remembers which item in it has the focus. The item keys go to is found by
//! following these from the scene's content item down, as far as they are enabled.

use std::cell::{Cell, RefCell};

use dux_engine::{Engine, Error, Obj, Value, WeakObj, class};

use crate::item::{ITEM, children, item as i, parent_item};
use crate::scene::{self, Scene, SceneChange, station};

// `Qt.FocusReason`.
pub const BY_MOUSE: u32 = 0;
pub const TAB: u32 = 1;
pub const BACKTAB: u32 = 2;
pub const ACTIVE_WINDOW: u32 = 3;
pub const POPUP: u32 = 4;
pub const SHORTCUT: u32 = 5;
pub const OTHER: u32 = 7;

// `Qt.FocusPolicy`.
pub const BY_TAB: u32 = 1;
pub const BY_CLICK: u32 = 2;
pub const BY_WHEEL: u32 = 4;

class! {
    pub FOCUS_SCOPE "FocusScope": ITEM, mod focus_scope {
        state: |_| std::rc::Rc::new(Scope);
    }
}

struct Scope;

impl dux_engine::Native for Scope {
    fn begin(&self, o: &Obj) {
        set_scope(o);
    }
}

/// Of a scene.
#[derive(Default)]
pub struct Focus {
    /// From the content item down to the one that gets the keys.
    path: RefCell<Vec<WeakObj>>,
}

impl Focus {
    pub fn item(&self) -> Option<Obj> {
        self.path.borrow().last().and_then(WeakObj::upgrade)
    }
}

/// Of an item.
#[derive(Default)]
pub struct Place {
    /// The focused item of a scope. The top of a tree without a scene keeps one too, until it is put into a scope.
    sub: RefCell<WeakObj>,
    reason: Cell<u32>,
    fence: Cell<bool>,
}

/// Makes an item a focus scope. For `Native::begin`.
pub fn set_scope(o: &Obj) {
    crate::item::state(o).focus_scope.set(true);
}

pub fn is_scope(o: &Obj) -> bool {
    crate::item::state(o).focus_scope.get()
}

/// Keeps Tab inside of an item once it is there: popups.
pub fn set_fence(o: &Obj, on: bool) {
    station(o).focus.fence.set(on);
}

/// Whether it shows where the focus went for this reason: the keyboard sent it there.
pub fn is_seen(reason: u32) -> bool {
    matches!(reason, TAB | BACKTAB | SHORTCUT)
}

fn fenced(o: &Obj) -> bool {
    crate::item::state(o).station.get().is_some_and(|s| s.focus.fence.get())
}

/// Why the item last got the focus or lost it, as a `Qt.FocusReason`.
pub fn reason(o: &Obj) -> u32 {
    crate::item::state(o).station.get().map_or(0, |s| s.focus.reason.get())
}

fn set_sub(o: &Obj, to: Option<&Obj>) {
    *station(o).focus.sub.borrow_mut() = to.map(Obj::downgrade).unwrap_or_default();
}

/// The focused item in a scope, whether the scope is active or not.
pub fn scoped_item(scope: &Obj) -> Option<Obj> {
    crate::item::state(scope).station.get()?.focus.sub.borrow().upgrade()
}

/// The scope that `o` itself or an item above it is, or the top of its tree.
fn scope_from(o: &Obj) -> Obj {
    let mut at = o.clone();
    while !is_scope(&at) {
        let Some(p) = parent_item(&at) else { break };
        at = p;
    }
    at
}

pub fn scope_of(o: &Obj) -> Option<Obj> {
    parent_item(o).map(|p| scope_from(&p))
}

/// Sets `focus`: the item is the focused one of its scope, or isn't any more.
pub fn set(o: &Obj, on: bool, reason: u32) {
    if o.flag(i::FOCUS) == on {
        return;
    }
    if on {
        crate::item::mark_path(Some(o.clone()), crate::item::FOCUS_USED);
    }
    let mut changed = Vec::new();
    if let Some(scope) = scope_of(o) {
        let old = scoped_item(&scope).filter(|s| s != o);
        if on {
            if let Some(old) = old {
                old.set_quiet(i::FOCUS, false);
                changed.push(old);
            }
            set_sub(&scope, Some(o));
        } else if old.is_none() {
            set_sub(&scope, None);
        }
    }
    o.set_quiet(i::FOCUS, on);
    changed.push(o.clone());
    let of_window = scene::of(o).filter(|s| s.content() == o);
    settle(scene::of(o).as_ref(), changed, reason, of_window.is_some());
}

/// The keyboard is elsewhere, so what gets the focus here waits for the window to have it.
fn is_kept_out(s: &Scene) -> bool {
    let elsewhere = || scene::with_keyboard(s.engine()).is_some_and(|other| other != *s);
    s.grabbed() || !s.client().content_attached() || elsewhere()
}

/// `forceActiveFocus`: the item and all scopes it is in.
pub fn force(o: &Obj, reason: u32) {
    set(o, true, reason);
    let mut at = parent_item(o);
    while let Some(p) = at {
        if is_scope(&p) {
            if p.is_class(&scene::ROOT_ITEM) && scene::of(&p).is_none_or(|s| is_kept_out(&s)) {
                break;
            }
            set(&p, true, reason);
        }
        at = parent_item(&p);
    }
    if matches!(reason, TAB | BACKTAB) {
        tell_around(o);
    }
}

fn tell_around(o: &Obj) {
    for around in std::iter::successors(parent_item(o), parent_item) {
        if let Some(input) = scene::input(&around) {
            input.tabbed_into(&around, o);
        }
    }
}

/// Whether the item may have the focus at all is up to the items above it too: `enabled` holds both.
fn path(s: &Scene) -> Vec<Obj> {
    let mut path = Vec::new();
    let mut at = s.content().clone();
    if !at.flag(i::FOCUS) {
        return path;
    }
    loop {
        let next = if is_scope(&at) { scoped_item(&at).filter(|n| n.flag(i::ENABLED)) } else { None };
        path.push(at);
        let Some(next) = next else { return path };
        at = next;
    }
}

/// Finds who has the active focus now, and tells everyone: the scene first, then those who lost it from the innermost
/// out, then those who got it from the outermost in. `changed` are the items whose `focus` did.
fn settle(s: Option<&Scene>, mut changed: Vec<Obj>, reason: u32, inward: bool) {
    let (mut lost, mut got) = (Vec::new(), Vec::new());
    if let Some(s) = s {
        let new = path(s);
        let old: Vec<Obj> = s.0.focus.path.borrow().iter().filter_map(WeakObj::upgrade).collect();
        lost = old.iter().rev().filter(|o| !new.contains(o)).cloned().collect();
        got = new.iter().filter(|o| !old.contains(o)).cloned().collect();
        let moved = old.last() != new.last();
        *s.0.focus.path.borrow_mut() = new.iter().map(Obj::downgrade).collect();
        for (list, on) in [(&lost, false), (&got, true)] {
            for o in list {
                station(o).focus.reason.set(reason);
                o.set_quiet(i::ACTIVE_FOCUS, on);
            }
        }
        for o in lost.iter().chain(&got) {
            if let Some(input) = scene::input(o) {
                input.focus_reason(o, reason)
            }
        }
        if moved {
            s.tell(SceneChange::FocusItem);
        }
        // Qt goes the other way when the window as a whole gets the keyboard.
        if inward {
            got.reverse();
        }
    }
    for (list, on) in [(&lost, false), (&got, true)] {
        list.iter().for_each(|o| {
            if let Some(input) = scene::input(o) {
                input.focusing(o, on, reason)
            }
        });
    }
    let mut told = lost.clone();
    // Of two items of a scope that isn't active, the one that lost it hears first.
    told.extend(changed.iter().filter(|c| !lost.contains(c) && !got.contains(c)).cloned());
    told.extend(got.iter().cloned());
    for o in told {
        if let Some(at) = changed.iter().position(|c| *c == o) {
            changed.remove(at);
            o.announce(i::FOCUS);
        }
        let on = got.contains(&o);
        if !on && !lost.contains(&o) {
            continue;
        }
        if let Some(input) = scene::input(&o) {
            input.focused(&o, on, reason);
        }
        o.announce(i::ACTIVE_FOCUS);
    }
    if let Some(s) = s {
        s.update_ime();
    }
}

/// Items became enabled or disabled.
pub(crate) fn refresh(o: &Obj) {
    if o.stored_flag(i::FOCUS)
        && let Some(s) = scene::of(o)
    {
        settle(Some(&s), Vec::new(), OTHER, false);
    }
}

/// Takes the focused item out of the scope `o` left. The first half of [`give`].
pub(crate) fn take(o: &Obj, old: Option<&Obj>) -> Option<Obj> {
    if !crate::item::inherits(o, crate::item::FOCUS_USED) {
        return None;
    }
    let scope = old.filter(|p| !p.is_destroyed()).map(scope_from);
    let found = match &scope {
        Some(s) => scoped_item(s).filter(|f| scene::is_within(f, o)),
        None if o.stored_flag(i::FOCUS) => Some(o.clone()),
        None if !is_scope(o) => scoped_item(o),
        None => None,
    };
    if let (Some(scope), Some(_)) = (&scope, &found) {
        set_sub(scope, None);
        settle(scene::of(scope).as_ref(), Vec::new(), OTHER, false);
    }
    found
}

/// Puts it into the scope `o` is in now, where it stays focused if no other item is.
pub(crate) fn give(o: &Obj, found: Option<Obj>) {
    let Some(f) = found.filter(|f| !f.is_destroyed()) else { return };
    let Some(scope) = scope_of(o) else {
        if f != *o {
            set_sub(o, Some(&f));
        }
        return;
    };
    if !is_scope(o) {
        set_sub(o, None);
    }
    let s = scene::of(&scope);
    // The top of a tree that isn't in a scope yet will be the focused item there itself.
    let top = !is_scope(&scope) && scope.stored_flag(i::FOCUS);
    if top || scoped_item(&scope).is_some_and(|other| other != f) {
        f.set_quiet(i::FOCUS, false);
        settle(s.as_ref(), vec![f], OTHER, false);
    } else {
        set_sub(&scope, Some(&f));
        settle(s.as_ref(), Vec::new(), OTHER, false);
    }
}

// Tab

/// Of `Accessible.Role`: Table, List and EditableText.
const TAB_ROLES: [f64; 3] = [24.0, 33.0, 42.0];

pub fn takes_tab(o: &Obj) -> bool {
    o.num(i::FOCUS_POLICY) as u32 & BY_TAB != 0 && usable(o) && (tab_to_all(o) || is_field_or_list(o))
}

/// Asked each time: the user can change it while the app runs.
pub fn tab_to_all(o: &Obj) -> bool {
    crate::host::platform(o.engine()).and_then(|p| p.style_hints().tab_to_all).unwrap_or(true)
}

fn is_field_or_list(o: &Obj) -> bool {
    let role = o.attached_if(&crate::attached::ACCESS).map_or(0.0, |a| a.num(crate::attached::access::ROLE));
    if role != 0.0 { TAB_ROLES.contains(&role) } else { scene::input(o).is_some_and(|input| input.takes_tab(o)) }
}

fn usable(o: &Obj) -> bool {
    o.flag(i::VISIBLE) && o.flag(i::ENABLED)
}

pub enum TabEntry {
    Local {
        id: usize,
        active: bool,
    },
    Child(Obj),
    /// Something that is only made once Tab gets there, by `focus_tab`.
    Unmade {
        id: usize,
    },
}

struct Stop {
    item: Obj,
    local: Option<usize>,
    active: bool,
    is_made: bool,
}

impl Stop {
    fn takes_tab(&self) -> bool {
        if self.is_made { takes_tab(&self.item) } else { usable(&self.item) }
    }
}

pub fn next_in_chain(o: &Obj, forward: bool) -> Obj {
    next_stop(o, forward, false).map_or_else(|| o.clone(), |stop| stop.item)
}

fn next_stop(o: &Obj, forward: bool, with_unmade: bool) -> Option<Stop> {
    scene::of(o)?;
    let top = std::iter::successors(Some(o.clone()), |p| if fenced(p) { None } else { parent_item(p) }).last()?;
    let mut order = Vec::new();
    walk(&top, o, &mut order);
    order.retain(|stop| stop.is_made || with_unmade);
    let at = order.iter().position(|x| x.item == *o && x.active).or_else(|| order.iter().position(|x| x.item == *o))?;
    let n = order.len();
    let mut around = (1..n).map(|d| if forward { (at + d) % n } else { (at + n - d) % n });
    let leads_away = |x: &Obj| forward || !(is_scope(x) && scene::is_within(o, x));
    let idx = around.find(|&i| order[i].takes_tab() && leads_away(&order[i].item))?;
    Some(order.swap_remove(idx))
}

fn walk(o: &Obj, keep: &Obj, out: &mut Vec<Stop>) {
    if !usable(o) && !scene::is_within(keep, o) {
        return;
    }
    let entries = scene::input(o).and_then(|input| input.tab_order(o));
    let mut rest = children(o);
    if let Some(entries) = entries {
        for entry in entries {
            match entry {
                TabEntry::Local { id, active } => {
                    out.push(Stop { item: o.clone(), local: Some(id), active, is_made: true });
                }
                TabEntry::Unmade { id } => {
                    out.push(Stop { item: o.clone(), local: Some(id), active: false, is_made: false });
                }
                TabEntry::Child(c) => {
                    let Some(i) = rest.iter().position(|item| item == &c) else { continue };
                    rest.remove(i);
                    if !fenced(&c) {
                        walk(&c, keep, out);
                    }
                }
            }
        }
    } else {
        out.push(Stop { item: o.clone(), local: None, active: true, is_made: true });
    }
    for c in rest {
        if !fenced(&c) {
            walk(&c, keep, out);
        }
    }
}

pub fn step(o: &Obj, forward: bool) -> bool {
    next_stop(o, forward, true).is_some_and(|next| go(&next, forward))
}

/// To the first or the last stop in what `focus_tab` just made, or past it if it has none.
pub fn enter(made: &Obj, forward: bool) -> bool {
    let mut inside = Vec::new();
    walk(made, made, &mut inside);
    inside.retain(|stop| stop.is_made && stop.takes_tab());
    let end = if forward { 0 } else { inside.len().saturating_sub(1) };
    if end < inside.len() {
        return go(&inside.swap_remove(end), forward);
    }
    next_stop(made, forward, false).is_some_and(|next| go(&next, forward))
}

fn go(next: &Stop, forward: bool) -> bool {
    let reason = if forward { TAB } else { BACKTAB };
    if let Some(id) = next.local {
        return scene::input(&next.item).is_some_and(|input| input.focus_tab(&next.item, id, reason));
    }
    force(&next.item, reason);
    true
}

pub(crate) fn force_method(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    force(o, a.first().map_or(OTHER, |r| r.number() as u32));
    Ok(Value::Undefined)
}

pub(crate) fn next_method(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    Ok(Value::Object(next_in_chain(o, a.first().is_none_or(Value::truthy))))
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("FocusScope", &FOCUS_SCOPE)]);
}
