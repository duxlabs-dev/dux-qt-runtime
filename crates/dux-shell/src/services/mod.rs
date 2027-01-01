//! QML owns the objects. Service workers send snapshots and ordered changes through the engine's waker.
use super::{Engine, Error, Native, Obj, Rc, RefCell, Slot, Value, arg, class, models, values};
#[cfg(target_os = "linux")]
use crate::config;
use dux_engine::Class;
#[cfg(target_os = "linux")]
use dux_engine::WeakObj;
use std::cell::Cell;
type ResultValue = Result<Value, Error>;

pub(crate) fn model(o: &Obj, slot: Slot) {
    let m = child(o, &models::OBJECT);
    o.set(slot, m);
}
pub(crate) fn child(parent: &Obj, class: &'static Class) -> Obj {
    let o = Obj::of(parent.engine(), class);
    o.set_parent(Some(parent));
    o
}
pub(crate) fn rows(o: &Obj, slot: Slot) -> Vec<Obj> {
    let Some(m) = o.get(slot).as_object() else { return vec![] };
    values(&m, &m.get(crate::models::object::VALUES)).iter().filter_map(Value::as_object).collect()
}
fn named(o: &Obj, slot: Slot, name: &str) -> ResultValue {
    Ok(rows(o, slot)
        .into_iter()
        .find(|r| r.get_named("name").is_some_and(|v| v.to_string() == name))
        .map_or(Value::Null, Value::from))
}
fn monitor_for(o: &Obj, a: &[Value], monitors: Slot) -> ResultValue {
    let Some(s) = arg(a, 0).as_object() else { return Ok(Value::Null) };
    named(o, monitors, &s.get_named("name").unwrap_or_default().to_string())
}
fn update(o: &Obj, slot: Slot, item: &Obj, at: Option<usize>) {
    let Some(m) = o.get(slot).as_object() else { return };
    update_model(&m, item, at);
}
/// Puts something new into a model, or takes it out if there is no index.
fn update_model(m: &Obj, item: &Obj, at: Option<usize>) {
    use crate::models::object::{AFTER, BEFORE, POST, PRE, VALUES};
    let is_item = |v: &Value| matches!(v, Value::Object(o) if o == item);
    // Nothing may hold on to the list, or it is copied to be changed.
    let place = || {
        let Value::Array(list) = m.get(VALUES) else { return at.map(|_| 0) };
        debug_assert!(at.is_none() || !list.iter().any(is_item), "the model has it already");
        at.map_or_else(|| list.iter().position(is_item), |i| Some(i.min(list.len())))
    };
    let Some(i) = place() else { return };
    let args = [item.clone().into(), (i as i32).into()];
    let (before, after) = if at.is_some() { (PRE, POST) } else { (BEFORE, AFTER) };
    let is_heard = m.is_heard(before);
    m.emit(before, &args);
    // A handler may have changed the model.
    let Some(i) = (if is_heard { place() } else { Some(i) }) else { return };
    crate::models::change_one(m, i, at.map(|_| item));
    m.emit(after, &args);
}
pub(crate) fn append(o: &Obj, slot: Slot, item: &Obj) {
    update(o, slot, item, Some(usize::MAX))
}
pub(crate) fn remove(o: &Obj, slot: Slot, item: &Obj) {
    update(o, slot, item, None)
}
// A backend acknowledgement must not run a writable property's setter again.
fn publish(o: &Obj, slot: Slot, value: impl Into<Value>) {
    let value = value.into();
    if !o.get(slot).same(&value) {
        o.set_quiet(slot, value);
        o.announce(slot);
    }
}
fn has_rows(o: &Obj, slot: Slot, list: &[Value]) -> bool {
    let old = values(o, &o.get(slot));
    old.len() == list.len() && old.iter().zip(list).all(|(a, b)| a.same(b))
}
fn assign_list(o: &Obj, slot: Slot, list: Vec<Value>) {
    if !has_rows(o, slot, &list) {
        o.set(slot, list)
    }
}

/// Writes to several objects before anyone hears of the first.
#[derive(Default)]
pub(crate) struct Together(Vec<(Obj, Slot)>);
impl Together {
    pub fn set(&mut self, o: &Obj, slot: Slot, value: impl Into<Value>) {
        let value = value.into();
        if !o.get(slot).same(&value) {
            o.set_quiet(slot, value);
            self.0.push((o.clone(), slot))
        }
    }
    pub fn list(&mut self, o: &Obj, slot: Slot, list: Vec<Value>) {
        if !has_rows(o, slot, &list) {
            o.set_quiet(slot, list);
            self.0.push((o.clone(), slot))
        }
    }
    pub fn tell(self) {
        for (o, slot) in self.0 {
            o.announce(slot)
        }
    }
}

#[cfg(target_os = "linux")]
mod bus {
    use super::*;
    use dux_services::{env::Env, log::Logger};
    pub(crate) fn environment(o: &Obj) -> (Env, Rc<Logger>) {
        let env = config(o).env.clone();
        let log = o.engine().provided_or(|| Logger::new(&env, Default::default()));
        (env, log)
    }
}
#[cfg(target_os = "linux")]
pub(crate) use bus::*;

// Each concrete service has one inbox per engine. No QML objects cross threads.
#[cfg(target_os = "linux")]
struct Inbox<T>(WeakObj, Rc<T>);
#[cfg(target_os = "linux")]
macro_rules! listen {
    ($o:expr,$ty:ty,$service:expr,$event:expr) => {{
        fn poll(e: &Engine) {
            let Some(inbox) = e.provided::<Inbox<$ty>>() else { return };
            for event in inbox.1.drain() {
                let weak = inbox.0.clone();
                e.later(move || {
                    if let Some(root) = weak.upgrade() {
                        $event(&root, event)
                    }
                });
            }
        }
        let e = $o.engine();
        let service: Rc<$ty> = $service;
        e.provide(service.clone());
        e.provide(Rc::new(Inbox($o.downgrade(), service)));
        e.on_poll(poll);
    }};
}

#[cfg(target_os = "linux")]
struct Objects<K: std::hash::Hash + Eq>(RefCell<std::collections::HashMap<K, WeakObj>>);
#[cfg(target_os = "linux")]
impl<K: std::hash::Hash + Eq> Default for Objects<K> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}
#[cfg(target_os = "linux")]
impl<K: std::hash::Hash + Eq> Objects<K> {
    fn insert(&self, key: K, o: &Obj) {
        self.0.borrow_mut().insert(key, o.downgrade());
    }
    fn get(&self, key: &K) -> Option<Obj> {
        self.0.borrow().get(key)?.upgrade()
    }
    fn take(&self, key: &K) -> Option<Obj> {
        self.0.borrow_mut().remove(key)?.upgrade()
    }
}

// A snapshot and its subsequent per-property events use the same conversion.
#[cfg(target_os = "linux")]
macro_rules! projection {
    ($init:ident, $change:ident, $data:ident, $event:ident, |$o:ident, $v:ident| {
        $($field:ident / $case:ident => $apply:expr;)+
    }) => {
        fn $init($o: &Obj, data: api::$data) {
            $( { let $v = data.$field; $apply; } )+
        }
        fn $change($o: &Obj, event: api::$event) {
            match event { $(api::$event::$case($v) => { $apply; })+ }
        }
    };
}

// Service commands have no receiver on platforms without the service.
macro_rules! command {
    ($o:ident, $a:ident, $api:ty, |$s:ident| $body:block) => {{
        #[cfg(target_os = "linux")]
        if let Some($s) = $o.engine().provided::<$api>() $body
        let _ = ($o, $a);
        Ok(Value::Undefined)
    }};
}

mod bluetooth;
mod greetd;
pub mod hyprland;
mod i3;
mod mpris;
mod networking;
pub(crate) mod notifications;
mod pam;
#[cfg(target_os = "linux")]
mod pictures;
mod pipewire;
pub(crate) mod tray;
mod ui;
mod upower;
mod window_manager;

pub(super) fn register(e: &Engine) {
    bluetooth::register(e);
    greetd::register(e);
    hyprland::register(e);
    i3::register(e);
    mpris::register(e);
    networking::register(e);
    notifications::register(e);
    pam::register(e);
    pipewire::register(e);
    tray::register(e);
    ui::register(e);
    upower::register(e);
    window_manager::register(e);
}

pub fn reload_finished(e: &Engine, result: Result<(), &str>) {
    crate::reload::reload_finished(e, result);
    if let Some(c) = e.provided::<crate::ShellConfig>()
        && c.platform.is_some()
        && !c.inhibit_reload_popup.replace(false)
        && c.env.get("QS_NO_RELOAD_POPUP").is_none()
        && let Err(errors) = ui::popup(e, &c.instance_id, result.err())
    {
        for error in errors {
            e.warn(&error)
        }
    }
}

// A monitor can name its workspace before the workspace's Added event arrives.
// Reserve one object per (class, key) so those links keep their identity.
#[cfg(target_os = "linux")]
mod keyed {
    use super::*;
    use dux_services::{
        model::{Key, ModelEvent},
        service::Observed,
    };

    #[derive(Default)]
    struct Index(Objects<(&'static str, Key)>);

    pub(super) fn object(root: &Obj, class: &'static Class, key: Key) -> Obj {
        let index = root.engine().provided_or(Index::default);
        let id = (class.name, key);
        index.0.get(&id).unwrap_or_else(|| {
            let row = child(root, class);
            index.0.insert(id, &row);
            row
        })
    }

    pub(super) fn relation(o: &Obj, class: &'static Class, key: Option<Key>) -> Value {
        let root = o.parent().unwrap_or_else(|| o.clone());
        key.map_or(Value::Null, |key| object(&root, class, key).into())
    }

    pub(super) fn apply<T: Observed>(
        root: &Obj,
        slot: Slot,
        class: &'static Class,
        event: ModelEvent<T>,
        fill: fn(&Obj, T),
        change: fn(&Obj, T::Change),
    ) {
        use ModelEvent::*;
        let index = root.engine().provided_or(Index::default);
        match event {
            Added { index, key, value } => {
                let row = object(root, class, key);
                fill(&row, *value);
                update(root, slot, &row, Some(index));
            }
            Changed(key, v) => {
                if let Some(row) = index.0.get(&(class.name, key)) {
                    change(&row, v)
                }
            }
            Moved { index: at, key } => {
                if let Some(row) = index.0.get(&(class.name, key)) {
                    remove(root, slot, &row);
                    update(root, slot, &row, Some(at));
                }
            }
            Removed(key) => {
                if let Some(row) = index.0.take(&(class.name, key)) {
                    remove(root, slot, &row);
                    row.destroy_later();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::object;

    #[test]
    fn one_object_changes_a_model_without_copying_it() {
        let root = crate::tests::qml("Scope {}");
        let m = child(&root, &models::OBJECT);
        let rows: Vec<_> = (0..1000).map(|_| child(&root, &models::OBJECT)).collect();
        rows.iter().for_each(|row| update_model(&m, row, Some(usize::MAX)));
        let place = || match m.get(object::VALUES) {
            Value::Array(list) => list.as_ptr(),
            _ => unreachable!(),
        };
        let before = place();
        update_model(&m, &rows[500], None);
        assert_eq!(place(), before);
        update_model(&m, &rows[500], Some(500));
        assert_eq!(place(), before);
        assert!(m.get(object::VALUES).same(&rows.into_iter().map(Value::from).collect::<Vec<_>>().into()));
    }
}
