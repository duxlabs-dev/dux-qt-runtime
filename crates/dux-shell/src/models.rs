// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{
    Atom, Making, WeakObj,
    atom::known,
    builtin,
    js::Writes,
    model::{Change, Model, Watcher, Watchers},
    models::item_model::{self, ITEM_MODEL},
};
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
pub fn register(e: &Engine) {
    e.register(
        "Quickshell",
        &[],
        &[
            ("Variants", &VARIANTS),
            ("LazyLoader", &LAZY),
            ("ScriptModel", &SCRIPT),
            ("ObjectComparison", &COMPARE),
            ("ObjectModel", &OBJECT),
            ("ObjectRepeater", &REPEATER),
        ],
    );
}
class! {
    COMPARE "ObjectComparison", mod compare {
        kind: Kind::Abstract("enum");
        enums {
            "Enum" { Identity = 0, Structure = 1 }
        }
    }
}
class! {
    SCRIPT "ScriptModel": ITEM_MODEL, mod script {
        qt: "ScriptModel";
        state: |o| Rc::new(Rows::new(o));
        props {
            VALUES "values": Ty::Array;
            PROP "objectProp": Ty::String;
            MODE "comparisonMode": Ty::Enum("Enum") => Def::Num(1.);
        }
    }
}
class! {
    pub(super) OBJECT "ObjectModel": ITEM_MODEL, mod object {
        qt: "UntypedObjectModel";
        kind: Kind::Abstract("provided by a service");
        state: |o| Rc::new(Rows::new(o));
        props {
            VALUES "values": Ty::Array, flag::READONLY;
        }
        signals {
            PRE "objectInsertedPre"("object", "index");
            POST "objectInsertedPost"("object", "index");
            BEFORE "objectRemovedPre"("object", "index");
            AFTER "objectRemovedPost"("object", "index");
        }
        methods {
            "indexOf" => |o, a| {
                Ok(values(o, &o.read(object::VALUES))
                    .iter()
                    .position(|v| v.same(&arg(a, 0)))
                    .map_or(-1, |i| i as i32)
                    .into())
            };
        }
    }
}
const NONE: u32 = u32::MAX;
/// Of a short list and a long one, so many pairs are worth an index.
const MANY: usize = 200;
/// The rows that are left of both lists, by hash. Moves consume a contiguous range of the old suffix. The remaining
/// original indices are always sorted, even after inserts and moves.
struct Candidates {
    live: VecDeque<u32>,
    old: Buckets,
    new: Buckets,
    start: usize,
    /// Whether code wrote to JavaScript objects since.
    writes: Writes,
}
/// Lists of the rows with the same hash, linked in order.
struct Buckets {
    /// The number of each row's bucket. Equal hashes have the same one in both lists.
    of: Vec<u32>,
    first: Vec<Cell<u32>>,
    next: Vec<Cell<u32>>,
}
impl Buckets {
    fn new(of: Vec<u32>, count: usize) -> Self {
        let first = vec![Cell::new(NONE); count];
        let next = vec![Cell::new(NONE); of.len()];
        for (row, bucket) in of.iter().enumerate().rev() {
            next[row].set(first[*bucket as usize].replace(row as u32));
        }
        Self { of, first, next }
    }
    /// The first row of a bucket that matches. `place` says where a row is now. One that is nowhere never comes back,
    /// so it is unlinked: many equal rows would be passed over again and again.
    fn find(
        &self,
        bucket: u32,
        place: impl Fn(u32) -> Option<usize>,
        mut matches: impl FnMut(usize) -> bool,
    ) -> Option<usize> {
        let mut link = &self.first[bucket as usize];
        loop {
            let row = link.get();
            if row == NONE {
                return None;
            }
            let next = &self.next[row as usize];
            match place(row) {
                None => link.set(next.get()),
                Some(at) if matches(at) => return Some(at),
                Some(_) => link = next,
            }
        }
    }
}
impl Candidates {
    fn build(same: &Comparison, rows: &[Value], new: &[Value], start: usize, flat: bool) -> Option<Self> {
        let js = same.engine.js();
        let key = same.key.map(|k| k.str());
        let writes = js.watch_writes();
        let mut buckets = FxHashMap::<u64, u32>::with_capacity_and_hasher(rows.len(), Default::default());
        let mut sort = |values: &[Value]| {
            let bucket = |row| {
                let more = buckets.len() as u32;
                Some(*buckets.entry(js.row_fingerprint(row, key, flat)?).or_insert(more))
            };
            values.iter().map(bucket).collect::<Option<Vec<_>>>()
        };
        let (old, new) = (sort(rows)?, sort(new)?);
        let count = buckets.len();
        let live = (0..rows.len() as u32).collect();
        Some(Self { live, old: Buckets::new(old, count), new: Buckets::new(new, count), start, writes })
    }
    fn find(&self, i: usize, matches: impl FnMut(usize) -> bool) -> Option<usize> {
        self.old.find(self.new.of[i - self.start], |row| self.live.binary_search(&row).ok(), matches)
    }
    fn wanted(&self, j: usize, from: usize, matches: impl FnMut(usize) -> bool) -> bool {
        let place = |row| Some(row as usize + self.start).filter(|i| *i >= from);
        self.new.find(self.old.of[self.live[j] as usize], place, matches).is_some()
    }
}
struct Rows {
    me: WeakObj,
    watchers: Watchers,
    /// A list given while one is taken in waits for its turn.
    next: RefCell<Option<Vec<Value>>>,
    busy: Cell<bool>,
}
impl Rows {
    fn new(o: &Obj) -> Self {
        Self { me: o.downgrade(), watchers: Watchers::default(), next: RefCell::default(), busy: Cell::new(false) }
    }
    fn now(&self) -> Rc<Vec<Value>> {
        match self.me.upgrade().map(|o| o.get(script::VALUES)) {
            Some(Value::Array(a)) => a,
            _ => Rc::default(),
        }
    }
    /// Makes a change that `f` applies to the rows, and tells of it. What `f` takes out stays until all have heard.
    fn step<T>(&self, o: &Obj, c: Change, f: impl FnOnce(&mut Vec<Value>) -> T) {
        item_model::before(o, &c);
        // Taken out, the list is only copied for somebody who kept it. Nobody looks in between.
        let Value::Array(mut rows) = o.get(script::VALUES) else { return };
        o.set_quiet(script::VALUES, Value::Undefined);
        let list = Rc::make_mut(&mut rows);
        let _gone = f(list);
        if list.len() < list.capacity() / 4 {
            list.shrink_to(list.len() * 2);
        }
        o.set_quiet(script::VALUES, Value::Array(rows));
        item_model::after(o, &c);
        self.watchers.tell(&c);
    }
    /// Turns the rows into `new` by as few steps as Quickshell takes, so that views keep their items. Whether any was
    /// needed.
    fn update(&self, o: &Obj, new: &[Value]) -> bool {
        let same = Comparison::of(o);
        let (mut at, mut from, mut changed) = (0, 0, false);
        let mut candidates: Option<Candidates> = None;
        let mut attempted = false;
        loop {
            // A handler can end the model.
            if o.is_destroyed() {
                return changed;
            }
            let before = at;
            let rows = self.now();
            while from < new.len() && at < rows.len() && same.holds(&new[from], &rows[at]) {
                at += 1;
                from += 1;
            }

            let (left, more) = (rows.len() - at, new.len() - from);
            if more == 0 {
                drop(rows);
                if left > 0 {
                    self.step(o, Change::Remove { at, count: left }, |rows| rows.drain(at..).collect::<Vec<_>>());
                    changed = true;
                }
                break;
            }
            changed = true;
            if left == 0 {
                drop(rows);
                self.step(o, Change::Insert { at, count: more }, |rows| rows.extend_from_slice(&new[from..]));
                break;
            }
            let few = left.min(more) <= 10;
            // Handlers and views can edit keys on either side.
            if candidates.as_ref().is_some_and(|c| c.writes.any()) {
                candidates = None;
                attempted = false;
            }
            if let Some(c) = &mut candidates {
                c.live.drain(..at - before);
            } else if !attempted && (!few || left * more > MANY) {
                // A getter or host object makes even the order of comparisons observable.
                attempted = true;
                candidates = Candidates::build(&same, &rows[at..], &new[from..], from, few);
            }
            let find = |i: usize| {
                let matches = |j: usize| same.holds(&rows[at + j], &new[i]);
                match &candidates {
                    Some(c) => c.find(i, matches),
                    None => (0..rows.len() - at).find(|&j| matches(j)),
                }
                .map(|j| at + j)
            };
            let wanted = |j: usize| {
                let matches = |i: usize| same.holds(&new[i], &rows[j]);
                match &candidates {
                    Some(c) => c.wanted(j - at, from, matches),
                    None => (from..new.len()).any(matches),
                }
            };
            match find(from) {
                // Rows that go would only be moved around.
                Some(_) if !wanted(at) => {
                    let count = (at..rows.len()).take_while(|&j| !wanted(j)).count();
                    if let Some(c) = &mut candidates {
                        c.live.drain(..count);
                    }
                    drop(rows);
                    let take = |rows: &mut Vec<_>| rows.drain(at..at + count).collect::<Vec<_>>();
                    self.step(o, Change::Remove { at, count }, take);
                }
                Some(old) => {
                    let count = rows[old..].iter().zip(&new[from..]).take_while(|(a, b)| same.holds(a, b)).count();
                    if let Some(c) = &mut candidates {
                        c.live.drain(old - at..old - at + count);
                    }
                    drop(rows);
                    let turn = |rows: &mut Vec<_>| rows[at..old + count].rotate_right(count);
                    self.step(o, Change::Move { from: old, to: at, count }, turn);
                    at += count;
                    from += count;
                }
                None => {
                    let count = (from..new.len()).take_while(|&i| find(i).is_none()).count();
                    let more = &new[from..from + count];
                    drop(rows);
                    let put = |rows: &mut Vec<_>| drop(rows.splice(at..at, more.iter().cloned()));
                    self.step(o, Change::Insert { at, count }, put);
                    at += count;
                    from += count;
                }
            }
        }
        // Equal ones may still be other objects.
        let mut at = 0;
        while !o.is_destroyed() {
            let rows = self.now();
            let other = |&i: &usize| !rows[i].same(&new[i]);
            let Some(first) = (at..new.len()).find(other) else { break };
            let count = (first..new.len()).take_while(other).count();
            drop(rows);
            at = first + count;
            let c = Change::Data { at: first, count, roles: vec![known::MODEL_DATA] };
            self.step(o, c, |rows| {
                let put = |(row, new): (&mut Value, &Value)| std::mem::replace(row, new.clone());
                rows[first..at].iter_mut().zip(&new[first..at]).map(put).collect::<Vec<_>>()
            });
            changed = true;
        }
        changed
    }
    /// Takes in the lists that are waiting, and tells of the new one if anything `changed`.
    fn finish(&self, o: &Obj, mut changed: bool) {
        loop {
            let next = self.next.take();
            let Some(new) = next else { break };
            changed |= self.update(o, &new);
        }
        self.busy.set(false);
        if changed {
            o.announce(script::VALUES);
        }
    }
}
/// Puts one object into an `ObjectModel` at an index, or takes the one there out. It takes the same steps as setting the
/// whole list does, but compares nothing.
pub(super) fn change_one(o: &Obj, at: usize, new: Option<&Obj>) {
    let rows = o.state::<Rows>().unwrap();
    let change = |list: &mut Vec<Value>| match new {
        Some(new) => {
            list.insert(at, new.clone().into());
            None
        }
        None => Some(list.remove(at)),
    };
    if rows.busy.replace(true) {
        // Whoever was told of a step makes another, which waits for its turn.
        let mut list = rows.now().as_ref().clone();
        change(&mut list);
        rows.next.replace(Some(list));
        return;
    }
    let c = if new.is_some() { Change::Insert { at, count: 1 } } else { Change::Remove { at, count: 1 } };
    rows.step(o, c, change);
    rows.finish(o, true);
}
/// What `objectProp` and `comparisonMode` say makes two rows the same one.
struct Comparison {
    engine: Engine,
    key: Option<Atom>,
    structure: bool,
}
#[cfg(test)]
thread_local! { static COMPARISONS: Cell<usize> = const { Cell::new(0) }; }

impl Comparison {
    fn of(o: &Obj) -> Self {
        let script = o.is_class(&SCRIPT);
        let key = if script { o.string(script::PROP) } else { "".into() };
        Self {
            engine: o.engine().clone(),
            key: (!key.is_empty()).then(|| Atom::new(&key)),
            structure: script && o.num(script::MODE) == 1.0,
        }
    }
    fn holds(&self, a: &Value, b: &Value) -> bool {
        #[cfg(test)]
        COMPARISONS.set(COMPARISONS.get() + 1);
        if a.same(b) {
            return true;
        }
        let (a, b) = match self.key {
            Some(k) => (self.keyed(a, k), self.keyed(b, k)),
            None => (a.clone(), b.clone()),
        };
        a.same(&b) || self.structure && self.alike(&a, &b, &mut Vec::new())
    }
    /// A value without the property stands for itself.
    fn keyed(&self, v: &Value, key: Atom) -> Value {
        match v {
            Value::Js(r) => {
                let js = self.engine.js();
                let value = js.get(r, key.str());
                if matches!(value, Value::Undefined) && !js.has_property(v, key.str()) {
                    return v.clone();
                }
                value
            }
            Value::Object(o) => o.get_named(key.str()).unwrap_or_else(|| v.clone()),
            _ => v.clone(),
        }
    }
    /// Records and arrays with the same contents. Those that contain themselves are never alike.
    fn alike(&self, a: &Value, b: &Value, around: &mut Vec<(Value, Value)>) -> bool {
        if a.same(b) {
            return true;
        }
        let js = self.engine.js();
        let (Value::Js(x), Value::Js(y)) = (a, b) else { return false };
        if let Some(same) = js.same_record(x, y) {
            return same;
        }
        if js.is_function(a) || js.is_function(b) || js.is_array(x) != js.is_array(y) {
            return false;
        }
        // Dates and regular expressions only match by identity, checked above.
        // Their enumerable properties omit the timestamp or pattern.
        if js.date(x).is_some() || js.date(y).is_some() || js.is_regexp(x) || js.is_regexp(y) {
            return false;
        }
        if around.iter().any(|(p, q)| p.same(a) || q.same(b)) {
            return false;
        }
        let (xs, ys) = (js.own_properties(x), js.own_properties(y));
        if xs.len() != ys.len() {
            return false;
        }
        around.push((a.clone(), b.clone()));
        let alike = xs.iter().zip(&ys).all(|((name, v), (other, w))| {
            if name == other {
                return self.alike(v, w, around);
            }
            ys.iter().find(|(n, _)| n == name).is_some_and(|(_, w)| self.alike(v, w, around))
        });
        around.pop();
        alike
    }
}
impl Native for Rows {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s != script::VALUES {
            return Some(v);
        }
        self.next.replace(Some(values(o, &v)));
        if self.busy.replace(true) {
            return None;
        }
        self.finish(o, false);
        None
    }
}
impl Model for Rows {
    fn count(&self) -> usize {
        self.now().len()
    }
    fn roles(&self) -> Vec<Atom> {
        vec![known::MODEL_DATA]
    }
    fn data(&self, row: usize, _: Atom) -> Value {
        arg(&self.now(), row)
    }
    fn watch(&self, w: &Watcher) {
        self.watchers.add(w)
    }
    /// `Qt.UserRole`.
    fn first_role(&self) -> usize {
        256
    }
}

class! {
    pub(super) VARIANTS "Variants": RELOADABLE, mod variants {
        qt: "Variants";
        state: |_| Rc::new(Variants::default());
        default: "delegate";
        props {
            DELEGATE "delegate": Ty::Component;
            MODEL "model": Ty::Var;
            INSTANCES "instances": Ty::List(""), flag::READONLY;
        }
    }
}
class! {
    REPEATER "ObjectRepeater": VARIANTS, mod repeater {
        props {
            COUNT "count": Ty::Int, flag::READONLY;
        }
        signals {
            ADDED "objectAdded"("index", "object");
            REMOVED "objectRemoved"("index", "object");
        }
        methods {
            "objectAt" => |o, a| Ok(arg(&values(o, &o.read(variants::INSTANCES)), arg(a, 0).number() as i32 as usize));
        }
    }
}
#[derive(Default)]
struct Variants {
    items: RefCell<Vec<(Value, Obj)>>,
    revision: Cell<u64>,
    watcher: RefCell<Option<Watcher>>,
}
impl Native for Variants {
    fn complete(&self, o: &Obj) {
        self.update(o, false)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if o.is_complete() && matches!(s, variants::MODEL | variants::DELEGATE) {
            self.update(o, s == variants::DELEGATE)
        }
    }
}
impl Variants {
    fn update(&self, o: &Obj, reset: bool) {
        use variants::*;
        let revision = self.revision.get() + 1;
        self.revision.set(revision);
        let repeat = o.is_class(&REPEATER);
        let model = o.get(MODEL);
        let rows = if let Some(m) = model.as_object().and_then(|obj| {
            let m = obj.as_model()?;
            let weak = o.downgrade();
            let w: Watcher = Rc::new(move |_| {
                if let Some(o) = weak.upgrade() {
                    o.state::<Variants>().unwrap().update(&o, false)
                }
            });
            m.watch(&w);
            self.watcher.replace(Some(w));
            Some((0..m.count()).map(|i| m.data(i, known::MODEL_DATA)).collect::<Vec<_>>())
        }) {
            m
        } else if let Value::Number(n) = model {
            (0..n as usize).map(Value::from).collect()
        } else {
            values(o, &model)
        };
        let mut old: Vec<_> = self.items.take().into_iter().enumerate().collect();
        let mut next = Vec::new();
        if let Some(c) = o.obj(DELEGATE) {
            for (index, row) in rows.into_iter().enumerate() {
                if !repeat && next.iter().any(|(v, _): &(Value, Obj)| v.same(&row)) {
                    continue;
                }
                if !reset && let Some(i) = old.iter().position(|(_, (v, _))| v.same(&row)) {
                    next.push(old.remove(i).1);
                    continue;
                }
                let make = || {
                    let mut m = Making::start(o.engine(), &builtin::recipe(&c)?, Some(o), None, None)?;
                    for (name, v) in [(known::MODEL_DATA, row.clone()), (known::INDEX, index.into())] {
                        if let Some(s) = m.root().ty().slot(name) {
                            m.init(s, v)?
                        }
                    }
                    m.finish()
                };
                match make() {
                    Ok(item) => {
                        if repeat {
                            o.emit(repeater::ADDED, &[index.into(), item.clone().into()])
                        }
                        next.push((row, item))
                    }
                    Err(e) => o.engine().warn(&e),
                }
                if self.revision.get() != revision {
                    old.extend(next.into_iter().enumerate());
                    next = vec![];
                    break;
                }
            }
        }
        for (i, (_, item)) in old {
            if repeat {
                o.emit(repeater::REMOVED, &[i.into(), item.clone().into()])
            }
            item.destroy_later()
        }
        if self.revision.get() != revision {
            return;
        }
        let list = ObjList::detached(next.iter().map(|(_, v)| v.clone()).collect());
        self.items.replace(next);
        if repeat {
            o.set(repeater::COUNT, list.len())
        }
        o.set(INSTANCES, Value::List(list))
    }
}

class! {
    pub(super) LAZY "LazyLoader": RELOADABLE, mod lazy {
        qt: "LazyLoader";
        state: |_| Rc::new(Loader::default());
        default: "component";
        props {
            ITEM "item": Ty::Object(""), flag::READONLY | flag::COMPUTED;
            LOADING "loading": Ty::Bool;
            ACTIVE "active": Ty::Bool;
            ASYNC "activeAsync": Ty::Bool;
            COMPONENT "component": Ty::Component;
            SOURCE "source": Ty::String;
        }
    }
}
#[derive(Default)]
struct Loader {
    reloaded: Cell<bool>,
    want_active: Cell<bool>,
    want_loading: Cell<bool>,
    pending: RefCell<Option<dux_engine::Incubator>>,
    generation: Cell<u64>,
}

pub(super) fn reload(o: &Obj, force: bool) {
    let loader = o.state::<Loader>().unwrap();
    if !loader.reloaded.replace(true) {
        loader.start(o);
        if force {
            loader.force();
        }
    }
}

impl Native for Loader {
    fn complete(&self, o: &Obj) {
        crate::reload::enrol(o)
    }
    fn destroyed(&self, _: &Obj) {
        self.cancel();
    }
    fn read(&self, o: &Obj, _: Slot) -> Value {
        self.force();
        o.stored_obj(lazy::ITEM).map_or(Value::Null, Value::from)
    }
    // activeAsync reads the published item, even while the request is pending.
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        use lazy::*;
        let on = v.truthy();
        match slot {
            ASYNC if on == (self.want_active.get() || self.want_loading.get()) => return None,
            ASYNC if !on => {
                self.want_loading.set(false);
                self.want_active.set(false);
                self.stop(o);
            }
            LOADING | ASYNC => {
                if o.stored_flag(ACTIVE) || self.want_loading.replace(on) == on {
                    return None;
                }
                if on {
                    self.start(o);
                } else if !self.want_active.get() {
                    self.stop(o);
                }
            }
            ACTIVE => {
                if self.want_active.replace(on) != on {
                    if !on {
                        self.stop(o);
                    } else if self.pending.borrow().is_some() {
                        self.force();
                    } else {
                        self.start(o);
                    }
                }
            }
            _ => return Some(v),
        }
        None
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if matches!(slot, lazy::SOURCE | lazy::COMPONENT) && o.stored_flag(lazy::LOADING) {
            self.cancel();
            let w = o.downgrade();
            o.engine().later(move || {
                if let Some(o) = w.upgrade() {
                    o.state::<Loader>().unwrap().start(&o);
                }
            });
        }
    }
}
impl Loader {
    fn force(&self) {
        let pending = self.pending.borrow().clone();
        if let Some(i) = pending {
            i.force();
        }
    }
    fn cancel(&self) {
        self.generation.set(self.generation.get().wrapping_add(1));
        if let Some(i) = self.pending.take() {
            i.cancel();
        }
    }
    fn stop(&self, o: &Obj) {
        use lazy::*;
        self.cancel();
        self.want_loading.set(false);
        if let Some(item) = o.stored_obj(ITEM) {
            item.destroy_later();
            self.publish(o, None);
        }
        if o.stored_flag(LOADING) {
            o.set_quiet(LOADING, false);
            o.announce(LOADING);
        }
    }
    fn publish(&self, o: &Obj, item: Option<Obj>) {
        use lazy::*;
        let active = item.is_some();
        self.want_active.set(active);
        o.set_quiet(ITEM, item.map_or(Value::Null, Value::from));
        o.set_quiet(ACTIVE, active);
        o.set_quiet(ASYNC, active);
        o.announce(ITEM);
        o.announce(ACTIVE);
        o.announce(ASYNC);
    }
    fn start(&self, o: &Obj) {
        use lazy::*;
        if !self.reloaded.get()
            || !(self.want_active.get() || self.want_loading.get())
            || self.pending.borrow().is_some()
            || o.stored_obj(ITEM).is_some()
            || o.is_ending()
        {
            return;
        }
        let c = if !o.string(SOURCE).is_empty() {
            let url = dux_engine::link::resolve_url(o.ctx().as_ref().map_or("", |c| c.doc().url()), &o.string(SOURCE));
            builtin::component_from_url(o.engine(), &url, None, o.ctx().as_ref())
        } else if let Some(c) = o.obj(COMPONENT) {
            c
        } else {
            if o.stored_flag(LOADING) {
                self.stop(o);
            }
            return;
        };
        let recipe = builtin::recipe(&c);
        let rev = self.generation.get();
        if !o.stored_flag(LOADING) {
            o.set_quiet(LOADING, true);
            o.announce(LOADING);
            // A loadingChanged handler can cancel, force or replace this load.
            if rev != self.generation.get() || self.pending.borrow().is_some() || !o.stored_flag(LOADING) {
                return;
            }
        }
        let owner = o.downgrade();
        let me = owner.clone();
        let mode = if self.want_active.get() { dux_engine::Mode::Now } else { dux_engine::Mode::Later };
        let inc = o.engine().incubate_item(
            mode,
            move || {
                let o = owner.upgrade().ok_or_else(|| Error::new("LazyLoader was destroyed"))?;
                Making::start(o.engine(), &recipe?, Some(&o), None, None)
            },
            move |result| {
                if let Some(o) = me.upgrade() {
                    let loader = o.state::<Loader>().unwrap();
                    if rev == loader.generation.get() {
                        loader.pending.take();
                        loader.want_loading.set(false);
                        o.set_quiet(LOADING, false);
                        match result {
                            Ok(item) => loader.publish(&o, Some(item)),
                            Err(e) => o.engine().warn(&e),
                        }
                        o.announce(LOADING);
                    } else if let Ok(item) = result {
                        item.destroy_later();
                    }
                }
            },
        );
        if let Some(i) = inc {
            self.pending.replace(Some(i));
        }
    }
}

pub fn instances(o: &Obj) -> Vec<(Value, Obj)> {
    o.state::<Variants>().unwrap().items.borrow().clone()
}

#[test]
fn lazy_loader_drops_the_temporary_source_component() {
    let o = crate::tests::qml("LazyLoader { source: 'Child.qml' }");
    let e = o.engine();
    e.register_embedded("Helpers", "Child", "file:///tmp/Child.qml", "import QtQuick\nItem {}");
    let initial = o.owned_children().len();
    for _ in 0..50 {
        o.set(lazy::ACTIVE, true);
        assert!(o.obj(lazy::ITEM).is_some());
        o.set(lazy::ACTIVE, false);
        e.poll();
        assert_eq!(o.owned_children().len(), initial);
    }
    o.destroy();
    e.shut_down();
}

#[test]
fn disjoint_models_only_compare_a_linear_number_of_rows() {
    for key in ["", "id"] {
        COMPARISONS.set(0);
        let o = crate::tests::qml(
            &r#"ScriptModel {
            objectProp: "KEY"
            Component.onCompleted: {
                function make(start) {
                    const a = []
                    for (let i=0;i<80;i++) a.push({id:start+i, title:"title", extra:[{n:i}]})
                    return a
                }
                values = make(0)
                values = make(100)
            }
        }"#
            .replace("KEY", key),
        );
        let n = COMPARISONS.get();
        assert_eq!(o.as_model().unwrap().count(), 80);
        assert!(n < 80 * 6, "{key:?} took {n} comparisons");
        // A search that leaves a few.
        let o = crate::tests::qml(
            &r#"ScriptModel {
            objectProp: "KEY"
            Component.onCompleted: {
                const rows = []
                for (let i=0; i<1000; i++) rows.push({id:i, title:"title"})
                values = rows
            }
            function few() { values = values.filter((r, i) => i % 200 === 199).map(r => Object.assign({}, r)) }
        }"#
            .replace("KEY", key),
        );
        COMPARISONS.set(0);
        o.engine().invoke(&o, "few", &[]).unwrap().unwrap();
        let n = COMPARISONS.get();
        assert_eq!(o.as_model().unwrap().count(), 5);
        assert!(n < 100, "{key:?} took {n} comparisons for a few");
    }
}

#[test]
fn candidates_verify_nested_fields_and_keep_duplicate_order() {
    let o = crate::tests::qml(
        r#"Item {
        property string moves: ""
        ScriptModel { id: m }
        Connections {
            target: m
            function onRowsMoved(p,a,b,q,to) { moves += a + "-" + b + "/" + to + " " }
            function onRowsRemoved(p,a,b) { moves += "removed" }
        }
        Component.onCompleted: {
            const rows = []
            for(let i=0;i<16;i++) rows.push({a:0, nested:[i%8]})
            m.values = rows
            m.values = [rows[3], ...rows.slice(0,3), ...rows.slice(4)].map(x=>({nested:x.nested.slice(),a:-0}))
        }
    }"#,
    );
    assert_eq!(&*o.get_named("moves").unwrap().text(), "3-3/0 ");
}

#[test]
fn a_move_handler_can_change_the_next_match() {
    // Qt 6.12.1 moves both rows, preserving the delegate of the renamed record.
    let o = crate::tests::qml(
        r#"Item {
            property string trace: ""
            property var original: []
            ScriptModel { id: records; objectProp: "id" }
            Connections {
                target: records
                function onRowsMoved(p,a,b,q,to) {
                    trace += a + "-" + b + "/" + to + " "
                    original[12].id = 99
                }
                function onRowsInserted() { trace += "insert" }
                function onRowsRemoved() { trace += "remove" }
            }
            Component.onCompleted: {
                const rows = []
                for (let i=0; i<16; i++) rows.push({id:i})
                original = rows
                records.values = rows
                trace = ""
                records.values = [2,99,0,1,3,4,5,6,7,8,9,10,11,13,14,15].map(i => ({id:i}))
            }
        }"#,
    );
    assert_eq!(&*o.get_named("trace").unwrap().text(), "2-2/0 12-12/1 ");
    // What follows the model can too, where nothing hears the signal of that step.
    let o = crate::tests::qml(
        r#"import QtQml.Models
        Item {
            property string trace: ""
            property var original: []
            ScriptModel { id: records; objectProp: "id" }
            SortFilterProxyModel {
                model: records
                onLayoutChanged: if (original.length) original[5].id = 99
            }
            Connections { target: records; function onRowsInserted(p,a,b) { trace += a + "-" + b + " " } }
            Component.onCompleted: {
                const rows = []
                for (let i=0; i<=10; i++) rows.push({id:i})
                records.values = rows
                trace = ""
                original = rows
                records.values = [77,0,3,99,1,2,4,6,7,8,9,10].map(i => ({id:i}))
            }
        }"#,
    );
    assert_eq!(&*o.get_named("trace").unwrap().text(), "0-0 ");
}

/// What the steps are without an index, compared as Quickshell does.
#[cfg(test)]
fn plain_steps(rows: &mut Vec<(u32, u32)>, new: &[(u32, u32)]) -> Vec<Change> {
    let mut steps = Vec::new();
    let mut at = 0;
    loop {
        while at < new.len() && at < rows.len() && rows[at].0 == new[at].0 {
            at += 1;
        }
        if at == new.len() {
            if at < rows.len() {
                steps.push(Change::Remove { at, count: rows.len() - at });
                rows.truncate(at);
            }
            break;
        }
        if at == rows.len() {
            steps.push(Change::Insert { at, count: new.len() - at });
            rows.extend_from_slice(&new[at..]);
            break;
        }
        let find = |i: usize| (at..rows.len()).find(|&j| rows[j].0 == new[i].0);
        let wanted = |j: usize| new[at..].iter().any(|n| n.0 == rows[j].0);
        match find(at) {
            Some(_) if !wanted(at) => {
                let count = (at..rows.len()).take_while(|&j| !wanted(j)).count();
                steps.push(Change::Remove { at, count });
                rows.drain(at..at + count);
            }
            Some(from) => {
                let count = rows[from..].iter().zip(&new[at..]).take_while(|(a, b)| a.0 == b.0).count();
                steps.push(Change::Move { from, to: at, count });
                rows[at..from + count].rotate_right(count);
                at += count;
            }
            None => {
                let count = (at..new.len()).take_while(|&i| find(i).is_none()).count();
                steps.push(Change::Insert { at, count });
                rows.splice(at..at, new[at..at + count].iter().copied());
                at += count;
            }
        }
    }
    let mut at = 0;
    while at < new.len() {
        let count = rows[at..].iter().zip(&new[at..]).take_while(|(a, b)| a != b).count();
        if count > 0 {
            steps.push(Change::Data { at, count, roles: vec![known::MODEL_DATA] });
            rows[at..at + count].copy_from_slice(&new[at..at + count]);
        }
        at += count.max(1);
    }
    steps
}

#[test]
fn random_updates_take_the_same_steps_as_without_an_index() {
    let o =
        crate::tests::qml("Item { ScriptModel { objectProp: 'id' } function make(id, n) { return {id: id, n: n} } }");
    let m = o.owned_children()[0].clone();
    let steps = Rc::new(RefCell::new(Vec::new()));
    let seen = steps.clone();
    let w: Watcher = Rc::new(move |c| seen.borrow_mut().push(c.clone()));
    m.as_model().unwrap().watch(&w);
    let mut seed = 7_u32;
    let mut random = move |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) as usize % n
    };
    let (mut now, mut serial) = (Vec::<(u32, u32)>::new(), 0);
    let mut made = std::collections::HashMap::new();
    for round in 0..400 {
        let most = [6, 13, 40, 150][random(4)];
        let (size, ids) = (random(most), [4, 60, 1000][random(3)]);
        let mut new = now.clone();
        match random(5) {
            0 => new.retain(|_| random(3) > 0),
            1 => new.reverse(),
            2 => {
                let every = 1 + random(new.len() + 1);
                new = new.into_iter().step_by(every).collect();
            }
            3 => {
                for _ in 0..random(8) {
                    let from = random(new.len().max(1));
                    let row = if new.is_empty() { (1, 0) } else { new.remove(from) };
                    new.insert(random(new.len() + 1), row);
                }
            }
            _ => new = (0..size).map(|_| (random(ids) as u32, 0)).collect(),
        }
        for row in &mut new {
            if row.1 == 0 || random(4) == 0 {
                serial += 1;
                row.1 = serial;
            }
        }
        let values: Vec<Value> = new
            .iter()
            .map(|&(id, n)| {
                let make = || o.engine().invoke(&o, "make", &[id.into(), n.into()]).unwrap().unwrap();
                made.entry(n).or_insert_with(make).clone()
            })
            .collect();
        steps.borrow_mut().clear();
        m.set(script::VALUES, values);
        let mut rows = now;
        assert_eq!(*steps.borrow(), plain_steps(&mut rows, &new), "round {round}");
        now = new;
    }
}

#[test]
fn handlers_read_and_set_the_rows_in_the_middle_of_an_update() {
    let run = |handler: &str, rows: &str, next: &str| {
        let source = r#"Item {
            id: root
            property string trace: ""
            property var old: []
            ScriptModel { id: m; objectProp: "id" }
            function told(what) {
                trace += what + "=" + m.values.map(r => r.id).join("") + "/" + m.rowCount() + " "
                HANDLER
            }
            Connections {
                target: m
                function onRowsAboutToBeMoved(p,a,b,q,to) { told("m" + a + b + to) }
                function onRowsMoved(p,a,b,q,to) { told("M" + a + b + to) }
                function onRowsAboutToBeInserted(p,a,b) { told("i" + a + b) }
                function onRowsInserted(p,a,b) { told("I" + a + b) }
                function onRowsAboutToBeRemoved(p,a,b) { told("r" + a + b) }
                function onRowsRemoved(p,a,b) { told("R" + a + b) }
                function onValuesChanged() { root.trace += "V" }
            }
            Component.onCompleted: {
                old = ROWS.map(i => ({id:i}))
                m.values = old
                trace = ""
                m.values = NEXT.map(i => ({id:i}))
            }
        }"#;
        let o = crate::tests::qml(&source.replace("HANDLER", handler).replace("ROWS", rows).replace("NEXT", next));
        o.get_named("trace").unwrap().text().to_string()
    };
    // Recorded while every step copied the rows and compared them without an index.
    let (rows, next) = ("[1,2,3,4,5]", "[5,1,6,3]");
    let steps = "m440=12345/5 M440=51234/5 i22=51234/5 I22=516234/6 r33=516234/6 R33=51634/5 r44=51634/5 R44=5163/4 V";
    assert_eq!(run("", rows, next), steps);
    // A list that is given meanwhile waits for its turn.
    let again = "i00=5163/4 I00=25163/5 r11=25163/5 R11=2163/4 r23=2163/4 R23=21/2 V";
    assert_eq!(run("if (what[0] === 'M') m.values = [old[1], old[0]]", rows, next), steps.replace("V", again));
}
