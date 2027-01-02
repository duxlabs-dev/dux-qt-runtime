//! State changes save entry bindings, not only their last values. A direct
//! switch between states carries the original entries across common changes.

use dux_engine::{
    Atom, CustomValue, Engine, Error, Handler, Native, Obj, SigId, Slot, Value, WeakObj,
    binding::{Binding, Source},
    builtin::QT_OBJECT,
    class, coerce,
    create::Pos,
    flag, valuetype,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::{
    anchor_lines,
    animation::{Change, SCRIPT_STRING, Script, is_readonly, reparent, resolve},
    item::{self, item as i},
    view_transition::{self, Runner, transition as t},
};

class! {
    pub STATE "State": QT_OBJECT, mod state {
        default: "changes";
        props {
            NAME "name": Ty::String;
            WHEN "when": Ty::Bool;
            EXTEND "extend": Ty::String;
            CHANGES "changes": Ty::List("StateOperation"), flag::DEFER_CHILDREN;
        }
        signals { COMPLETED "completed"; }
    }
}
class! {
    pub OPERATION "StateOperation": QT_OBJECT, mod operation { kind: Kind::Abstract(""); }
}
class! {
    pub PROPERTY_CHANGES "PropertyChanges": OPERATION, mod property {
        state: |_| Rc::new(Changes::default());
        custom: true;
        props {
            TARGET "target": Ty::Object("");
            RESTORE "restoreEntryValues": Ty::Bool => Def::Bool(true);
            EXPLICIT "explicit": Ty::Bool;
        }
        notify {
            "objectChanged" => "target";
            "isExplicitChanged" => "explicit";
        }
    }
}
class! {
    pub STATE_SCRIPT "StateChangeScript": OPERATION, mod script {
        props {
            SCRIPT "script": Ty::Group(&SCRIPT_STRING), flag::DEFERRED;
            NAME "name": Ty::String;
        }
    }
}
class! {
    pub PARENT_CHANGE "ParentChange": OPERATION, mod parent {
        props {
            TARGET "target": Ty::Object("Item");
            PARENT "parent": Ty::Object("Item");
            X "x": Ty::Group(&SCRIPT_STRING), flag::DEFERRED;
            Y "y": Ty::Group(&SCRIPT_STRING), flag::DEFERRED;
            WIDTH "width": Ty::Group(&SCRIPT_STRING), flag::DEFERRED;
            HEIGHT "height": Ty::Group(&SCRIPT_STRING), flag::DEFERRED;
            SCALE "scale": Ty::Group(&SCRIPT_STRING), flag::DEFERRED;
            ROTATION "rotation": Ty::Group(&SCRIPT_STRING), flag::DEFERRED;
        }
    }
}
class! {
    pub ANCHOR_CHANGES "AnchorChanges": OPERATION, mod anchor {
        props {
            TARGET "target": Ty::Object("Item");
            ANCHORS "anchors": Ty::Group(&ANCHOR_SET), flag::READONLY;
        }
    }
}
class! {
    ANCHOR_SET "QQuickAnchorSet", mod lines {
        kind: Kind::Abstract("");
        props {
            LEFT "left": Ty::Group(&SCRIPT_STRING), flag::DEFERRED | flag::FINAL;
            RIGHT "right": Ty::Group(&SCRIPT_STRING), flag::DEFERRED | flag::FINAL;
            HCENTER "horizontalCenter": Ty::Group(&SCRIPT_STRING), flag::DEFERRED | flag::FINAL;
            TOP "top": Ty::Group(&SCRIPT_STRING), flag::DEFERRED | flag::FINAL;
            BOTTOM "bottom": Ty::Group(&SCRIPT_STRING), flag::DEFERRED | flag::FINAL;
            VCENTER "verticalCenter": Ty::Group(&SCRIPT_STRING), flag::DEFERRED | flag::FINAL;
            BASELINE "baseline": Ty::Group(&SCRIPT_STRING), flag::DEFERRED | flag::FINAL;
        }
    }
}
class! {
    pub STATE_GROUP "StateGroup": QT_OBJECT, mod group {
        state: |_| Rc::new(Group);
        default: "states";
        props {
            STATE "state": Ty::String;
            STATES "states": Ty::List("State");
            TRANSITIONS "transitions": Ty::List("Transition");
        }
    }
}
struct Group;
impl Native for Group {
    fn renew(&mut self) -> bool {
        true
    }

    dux_engine::filter_slots! {
        |self, o, slot, value| {
            group::STATE if refuses(o, &value) => { return None; }
        }
    }

    fn complete(&self, o: &Obj) {
        initialize(o)
    }
    fn list_changed(&self, o: &Obj, s: Slot) {
        if o.is_complete() && s == group::STATES {
            initialize(o)
        }
    }
}

#[derive(Default)]
struct Changes {
    properties: RefCell<Vec<(Atom, Rc<CustomValue>, Pos)>>,
    attached: RefCell<Vec<(&'static dux_engine::Class, SigId, Handler)>>,
}
impl Native for Changes {
    dux_engine::renew!();

    fn attached_handler(&self, class: &'static dux_engine::Class, signal: SigId, handler: &Handler) -> bool {
        self.attached.borrow_mut().push((class, signal, handler.clone()));
        true
    }

    fn custom_at(&self, _: &Obj, name: Atom, v: CustomValue, pos: Pos) {
        self.properties.borrow_mut().push((name, Rc::new(v), pos));
    }
}

// Created lazily: items with no states don't need any of this storage.
class! {
    STORAGE "StateStorage", mod storage { state: |_| Rc::new(Manager::default()); }
}
#[derive(Default)]
struct Manager {
    name: RefCell<Rc<str>>,
    previous: RefCell<Vec<Assignment>>,
    handlers: RefCell<Vec<Replaced>>,
    automatic: Cell<bool>,
    changing: Cell<bool>,
    /// The state that was reached while it was still being applied.
    completed: RefCell<Option<Obj>>,
    initialized: Cell<bool>,
    when: RefCell<Vec<(WeakObj, u64)>>,
    runner: Rc<Runner>,
    anchored: RefCell<Vec<WeakObj>>,
}
impl Native for Manager {
    dux_engine::renew!();

    fn leaving(&self, _: &Obj) {
        self.runner.stop();
        self.disconnect();
        self.release_anchors();
    }
}
fn slots(o: &Obj) -> (Slot, Slot, Slot) {
    if item::is_item(o) {
        (i::STATE, i::STATES, i::TRANSITIONS)
    } else {
        (group::STATE, group::STATES, group::TRANSITIONS)
    }
}

pub(crate) fn initialize(o: &Obj) {
    let (slot, states, _) = slots(o);
    let all = if o.has_list(states) { o.objects(states) } else { Vec::new() };
    if all.is_empty() && o.attached_if(&STORAGE).is_none() {
        return;
    }
    let storage = o.attached(&STORAGE);
    let manager = storage.state::<Manager>().unwrap();
    let first = !manager.initialized.replace(true);
    manager.disconnect();
    for (index, state) in all.iter().enumerate() {
        if state.string(state::NAME).is_empty() {
            state.set(state::NAME, Value::str(format!("anonymousState{}", index + 1)));
        }
        let weak = o.downgrade();
        let id = state.on(SigId::changed(state::WHEN), move |_, _| {
            if let Some(o) = weak.upgrade() {
                select(&o)
            }
        });
        manager.when.borrow_mut().push((state.downgrade(), id));
    }
    // QML sees the new name and the old values in onStateChanged.
    if first {
        o.on(SigId::changed(slot), |o, _| apply(o, true));
    }
    if !o.string(slot).is_empty() { apply(o, !first) } else { select(o) }
}

fn select(o: &Obj) {
    let (slot, states, _) = slots(o);
    let storage = o.attached(&STORAGE);
    let manager = storage.state::<Manager>().unwrap();
    if let Some(s) = o.objects(states).iter().find(|s| s.flag(state::WHEN)) {
        manager.automatic.set(true);
        o.set(slot, s.get(state::NAME));
    } else if manager.automatic.replace(false) {
        o.set(slot, Value::str(""));
    }
}

/// Whether another state would be part of a change that isn't done.
pub(crate) fn refuses(o: &Obj, value: &Value) -> bool {
    let Some(storage) = o.attached_if(&STORAGE) else { return false };
    let m = storage.state::<Manager>().unwrap();
    let name = o.string(slots(o).0);
    // Handlers of the new name run before its changes are applied.
    let ahead = m.initialized.get() && *m.name.borrow() != name;
    if !(ahead || m.changing.get()) || value.text() == name {
        return false;
    }
    o.warn("Can't apply a state change as part of a state definition.");
    true
}

fn apply(o: &Obj, animate: bool) {
    let storage = o.attached(&STORAGE);
    let m = storage.state::<Manager>().unwrap();
    if m.changing.replace(true) {
        return;
    }
    o.engine().untracked(|| {
        m.apply(o, animate);
        m.changing.set(false);
        if let Some(state) = m.completed.take() {
            state.emit(state::COMPLETED, &[]);
        }
    });
}

fn transition(o: &Obj, from: &str, to: &str) -> Option<(Obj, bool)> {
    fn score(pattern: &str, name: &str) -> Option<u8> {
        let mut wild = false;
        for s in pattern.split(',').map(str::trim) {
            if s == name {
                return Some(1);
            }
            wild |= s == "*";
        }
        wild.then_some(0)
    }
    let mut best = None;
    let mut high = None;
    for tr in o.objects(slots(o).2).into_iter().filter(|t| t.flag(t::ENABLED)) {
        for reverse in [false, true] {
            if reverse && !tr.flag(t::REVERSIBLE) {
                continue;
            }
            let (a, b) = if reverse { (to, from) } else { (from, to) };
            if let (Some(x), Some(y)) = (score(&tr.string(t::FROM), a), score(&tr.string(t::TO), b))
                && high.is_none_or(|n| x + y > n)
            {
                high = Some(x + y);
                best = Some((tr.clone(), reverse));
            }
        }
    }
    best
}

struct Replaced {
    target: WeakObj,
    signal: SigId,
    connection: u64,
    old: Vec<Handler>,
}

struct Assignment {
    target: Obj,
    slot: Slot,
    field: Option<Atom>,
    value: Value,
    binding: Option<Rc<Binding>>,
    restore: bool,
    parent: bool,
    anchor: bool,
}

impl Assignment {
    fn literal(target: &Obj, slot: Slot, value: Value) -> Self {
        Self {
            target: target.clone(),
            slot,
            field: None,
            value,
            binding: None,
            restore: true,
            parent: false,
            anchor: false,
        }
    }
    fn same(&self, b: &Self) -> bool {
        self.target == b.target && self.slot == b.slot && self.field == b.field
    }
    fn entry(&self) -> Self {
        let o = &self.target;
        let mut value = o.get(self.slot);
        if let Some(f) = self.field {
            value = valuetype::get(&value, f).unwrap_or_default();
        }
        if item::is_item(o)
            && ((self.slot == i::WIDTH && !item::has_width(o)) || (self.slot == i::HEIGHT && !item::has_height(o)))
        {
            value = Value::Undefined;
        }
        Self {
            target: o.clone(),
            slot: self.slot,
            field: self.field,
            value,
            // Writing one field can displace a binding on the whole value.
            binding: o.binding_at(self.slot, self.field).or_else(|| o.binding(self.slot)),
            restore: false,
            parent: self.parent,
            anchor: self.anchor,
        }
    }
    fn write(&self) {
        let o = &self.target;
        if o.is_destroyed() {
            return;
        }
        if let Some(b) = &self.binding {
            b.restore();
            return;
        }
        if self.parent {
            reparent(o, self.value.as_object().as_ref());
            return;
        }
        let result = if let Some(f) = self.field {
            o.assign_field(self.slot, f, self.value.clone())
        } else {
            o.assign(self.slot, self.value.clone())
        };
        if let Err(e) = result {
            o.warn(&e.message)
        }
    }
    fn endpoint(&self) -> Value {
        let v = self.binding.as_ref().and_then(|b| b.preview().ok()).unwrap_or_else(|| self.value.clone());
        if let Some(field) = self.field {
            return valuetype::get(&v, field).unwrap_or(v);
        }
        coerce::to(self.target.engine(), &self.target.ty().props[self.slot].ty, v)
            .unwrap_or_else(|_| self.target.get(self.slot))
    }
}

#[derive(Default)]
struct Plan {
    changes: Vec<Assignment>,
    scripts: Vec<Obj>,
    geometry: Vec<Obj>,
}

impl Plan {
    fn put(&mut self, a: Assignment) {
        if let Some(old) = self.changes.iter_mut().find(|x| x.same(&a)) { *old = a } else { self.changes.push(a) }
    }
    fn collect(&mut self, m: &Manager, operation: &Obj) {
        if operation.is_class(&STATE_SCRIPT) {
            self.scripts.push(operation.clone());
            return;
        }
        let property = operation.is_class(&PROPERTY_CHANGES);
        let explicit = property && operation.flag(property::EXPLICIT);
        let restore = !property || operation.flag(property::RESTORE);
        let target = operation.obj(property::TARGET);
        if operation.is_class(&PARENT_CHANGE)
            && let Some(o) = &target
        {
            let mut a = Assignment::literal(o, i::PARENT, operation.get(parent::PARENT));
            a.parent = true;
            self.put(a);
        }
        if operation.is_class(&ANCHOR_CHANGES)
            && let Some(o) = &target
        {
            self.geometry.push(o.clone());
        }
        let declarations = if let Some(changes) = operation.state::<Changes>() {
            if let Some(target) = &target {
                for (class, signal, handler) in changes.attached.borrow().iter() {
                    let attached = target.attached(class);
                    let connection = attached.connect(*signal, handler.clone());
                    if restore {
                        m.handlers.borrow_mut().push(Replaced {
                            target: attached.downgrade(),
                            signal: *signal,
                            connection,
                            old: Vec::new(),
                        });
                    }
                }
            }
            changes.properties.borrow().iter().rev().cloned().collect::<Vec<_>>()
        } else {
            let (owner, prefix) = if operation.is_class(&ANCHOR_CHANGES) {
                let Some(anchors) = operation.group(anchor::ANCHORS) else { return };
                (anchors, "anchors.")
            } else {
                (operation.clone(), "")
            };
            owner
                .ty()
                .props
                .iter()
                .enumerate()
                .filter_map(|(slot, info)| {
                    if !info.has(flag::DEFERRED) {
                        return None;
                    }
                    let (value, pos) = Script::declaration(&owner, slot)?;
                    Some((Atom::new(&format!("{prefix}{}", info.name)), value, pos))
                })
                .collect()
        };
        for (name, value, pos) in &declarations {
            let path = name.str();
            let (obj, path) = if let Some((id, rest)) = path.split_once('.')
                && let Some(found) =
                    operation.ctx().and_then(|ctx| ctx.chain().find_map(|c| c.id_named(Atom::new(id)))).flatten()
            {
                (found, rest)
            } else if let Some(t) = &target {
                (t.clone(), path)
            } else {
                operation.warn(&format!("Cannot assign to non-existent property \"{path}\""));
                continue;
            };
            if let Some(signal) = obj.ty().handler_signal(path)
                && let CustomValue::Script { scope, func } = &**value
            {
                let mut old = Vec::new();
                obj.disconnect_where(|s, _, h| {
                    if s == signal && matches!(h, Handler::Qml { .. }) {
                        old.push(h.clone());
                        true
                    } else {
                        false
                    }
                });
                let connection = obj.connect(signal, Handler::Qml { scope: obj.scope(&scope.ctx), func: *func });
                if restore {
                    m.handlers.borrow_mut().push(Replaced { target: obj.downgrade(), signal, connection, old });
                }
                continue;
            }
            let Some((o, slot, field)) = resolve(&obj, path) else {
                operation.warn(&format!("Cannot assign to non-existent property \"{path}\""));
                continue;
            };
            if property && is_readonly(&obj, path, &o, slot) {
                operation.warn(&format!("Cannot assign to read-only property \"{path}\""));
                continue;
            }
            let mut a = Assignment::literal(&o, slot, Value::Undefined);
            a.field = field;
            a.restore = restore;
            a.anchor = operation.is_class(&ANCHOR_CHANGES);
            match &**value {
                CustomValue::Value(v) => a.value = v.clone(),
                CustomValue::Object(o) => a.value = o.clone().into(),
                CustomValue::Script { scope, func } => {
                    let scope = obj.scope(&scope.ctx);
                    if explicit {
                        match scope.eval(*func) {
                            Ok(v) => a.value = v,
                            Err(e) => {
                                o.engine().warn(&scope.place(e, *func));
                                continue;
                            }
                        }
                    } else {
                        a.binding = Some(Binding::new(&o, slot, field, Source::Code { scope, func: *func }));
                    }
                }
            }
            let info = &o.ty().props[slot];
            if a.binding.is_none()
                && matches!(a.value, Value::Undefined)
                && !info.has(flag::RESET)
                && !matches!(info.ty, dux_engine::types::PropTy::Native(dux_engine::Ty::Var))
            {
                let mut e =
                    Error::new(format!("QML {}: Unable to assign [undefined] to \"{}\"", o.type_name(), info.name));
                if let Some(ctx) = operation.ctx() {
                    e = e.at(ctx.doc().url(), *pos);
                }
                o.engine().warn(&e);
                continue;
            }
            self.put(a);
        }
    }
}

impl Manager {
    /// Its handlers may ask for the next state, so they wait until this one is applied.
    fn complete(&self, state: Obj) {
        if self.changing.get() {
            self.completed.replace(Some(state));
        } else {
            state.emit(state::COMPLETED, &[]);
        }
    }
    fn disconnect(&self) {
        for (o, id) in self.when.take() {
            o.disconnect(id);
        }
    }
    fn release_anchors(&self) {
        for item in self.anchored.take() {
            if let Some(item) = item.upgrade() {
                anchor_lines::animating(&item, false);
            }
        }
    }
    fn apply(&self, o: &Obj, animate: bool) {
        let (slot, states, _) = slots(o);
        let name = o.string(slot);
        let old = self.name.replace(name.clone());
        if name == old {
            return;
        }
        self.runner.stop();
        self.release_anchors();
        for h in self.handlers.take() {
            if let Some(o) = h.target.upgrade() {
                o.disconnect(h.connection);
                for old in h.old {
                    o.connect(h.signal, old);
                }
            }
        }
        let all = o.objects(states);
        let find = |n: &str| all.iter().find(|s| &*s.string(state::NAME) == n).cloned();
        let selected = find(&name);
        let mut chain = Vec::new();
        let mut next = selected.clone();
        while let Some(s) = next {
            if chain.contains(&s) {
                s.warn("Circular state extension");
                break;
            }
            next = find(&s.string(state::EXTEND));
            chain.push(s);
        }
        let mut plan = Plan::default();
        for s in chain.iter().rev() {
            s.execute_deferred();
            for op in s.objects(state::CHANGES) {
                plan.collect(self, &op);
            }
        }
        let mut previous = self.previous.take();
        let mut saved = Vec::new();
        for a in &plan.changes {
            let entry = previous.iter().position(|x| x.same(a)).map(|n| previous.remove(n));
            if a.restore {
                saved.push(entry.unwrap_or_else(|| a.entry()));
            }
        }
        for item in &plan.geometry {
            for s in [i::X, i::Y, i::WIDTH, i::HEIGHT] {
                let mut a = Assignment::literal(item, s, item.get(s)).entry();
                a.anchor = true;
                if !saved.iter().any(|x| x.same(&a)) {
                    saved.push(a);
                }
            }
        }
        self.previous.replace(saved);
        plan.changes.extend(previous);
        plan.changes.retain(|a| !a.target.is_destroyed());
        // Release old lines before setting new ones, or a move briefly stretches the item.
        plan.changes.sort_by_key(|a| !(a.anchor && a.binding.is_none() && matches!(a.value, Value::Undefined)));
        for a in &plan.changes {
            a.target.unbind(a.slot, a.field);
        }
        let tr = animate.then(|| transition(o, &old, &name)).flatten();
        if let Some((tr, reverse)) = tr {
            self.animate(o, plan, &tr, reverse, selected);
        } else {
            for a in plan.changes {
                a.write();
            }
            for s in plan.scripts {
                Script::run(&s);
            }
            if let Some(s) = selected {
                self.complete(s);
            }
        }
    }

    fn animate(&self, o: &Obj, mut plan: Plan, tr: &Obj, reverse: bool, selected: Option<Obj>) {
        for a in &plan.changes {
            if a.anchor && item::is_item(&a.target) && !plan.geometry.contains(&a.target) {
                plan.geometry.push(a.target.clone());
            }
        }
        let before: Vec<_> = plan.geometry.iter().map(item::geometry).collect();
        plan.changes.retain(|a| {
            if a.anchor {
                a.write();
                false
            } else {
                true
            }
        });
        for (o, old) in plan.geometry.iter().zip(before) {
            let new = item::geometry(o);
            anchor_lines::animating(o, true);
            self.anchored.borrow_mut().push(o.downgrade());
            for (slot, from, to) in
                [(i::X, old.x, new.x), (i::Y, old.y, new.y), (i::WIDTH, old.w, new.w), (i::HEIGHT, old.h, new.h)]
            {
                if from != to {
                    o.set(slot, from);
                    let mut a = Assignment::literal(o, slot, to.into());
                    a.anchor = true;
                    plan.changes.push(a);
                }
            }
        }
        let mut changes: Vec<_> = plan
            .changes
            .iter()
            .map(|a| {
                let mut c = Change::new(&a.target, a.slot, a.endpoint());
                c.field = a.field;
                c.anchor = a.anchor;
                c
            })
            .collect();
        for script in &plan.scripts {
            changes.push(Change::new(script, script::NAME, script.get(script::NAME)));
        }
        let job = view_transition::build(tr, &mut changes, None, reverse);
        let mut immediate = Vec::new();
        let mut pending = Vec::new();
        let scripts = changes.split_off(plan.changes.len());
        for (a, c) in plan.changes.into_iter().zip(changes) {
            if c.used {
                if a.binding.is_some() {
                    pending.push(a);
                }
            } else {
                immediate.push(a);
            }
        }
        let selected = selected.map(|s| s.downgrade());
        let anchors = self.anchored.borrow().clone();
        let storage = o.attached(&STORAGE).downgrade();
        self.runner.start(tr, job, move || {
            for a in pending {
                a.write();
            }
            for o in anchors {
                if let Some(o) = o.upgrade() {
                    anchor_lines::animating(&o, false);
                }
            }
            if let Some((storage, s)) = storage.upgrade().zip(selected.and_then(|s| s.upgrade())) {
                storage.state::<Manager>().unwrap().complete(s);
            }
        });
        for a in immediate {
            a.write();
        }
        for script in scripts {
            if !script.used {
                Script::run(&script.target);
            }
        }
    }
}

pub(crate) fn register(e: &Engine) {
    e.register(
        "QtQuick",
        &[],
        &[
            ("State", &STATE),
            ("StateGroup", &STATE_GROUP),
            ("PropertyChanges", &PROPERTY_CHANGES),
            ("ParentChange", &PARENT_CHANGE),
            ("AnchorChanges", &ANCHOR_CHANGES),
            ("StateChangeScript", &STATE_SCRIPT),
        ],
    );
}

#[test]
fn an_items_state_change_is_not_interrupted() {
    let o = crate::fixture::create(
        "import QtQuick
Item {
    id: root
    property int v
    property int w
    states: [
        State { name: 'a'; PropertyChanges { root.v: 1 } StateChangeScript { script: root.state = 'b' } },
        State { name: 'b'; PropertyChanges { root.w: 1 } }
    ]
}",
    );
    let warnings = Rc::new(RefCell::new(Vec::new()));
    let seen = warnings.clone();
    o.engine().on_warning(move |w| seen.borrow_mut().push(w.to_string()));
    let read = |name| o.get_named(name).unwrap().number();
    o.set(i::STATE, Value::str("a"));
    assert_eq!((&*o.string(i::STATE), read("v"), read("w")), ("a", 1., 0.));
    assert_eq!(
        *warnings.borrow(),
        ["file:///Case.qml:2:1: QML Case: Can't apply a state change as part of a state definition."]
    );
    o.set(i::STATE, Value::str("b"));
    assert_eq!((read("v"), read("w")), (0., 1.));
}
