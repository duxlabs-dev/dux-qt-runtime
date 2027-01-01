//! `DelegateModel` and its groups: the rows of a model in an order and a selection of their own.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::{Rc, Weak};

use rustc_hash::FxHashSet;

use crate::atom::Atom;
use crate::builtin::QT_OBJECT;
use crate::class;
use crate::error::Error;
use crate::incubate::Mode;
use crate::model::Change;
use crate::models::access::Access;
use crate::models::delegates::{Delegates, Event, Instances, LOOSE, Listener, Listeners, is_loose, is_open};
use crate::models::index;
use crate::models::item_model::int;
use crate::models::package::PARTS;
use crate::object::{Obj, WeakObj};
use crate::types::{Def, Native, PropInfo, PropTy, Slot, Ty, Type, flag};
use crate::value::Value;

type R = Result<Value, Error>;

class! {
    pub DELEGATE_MODEL "DelegateModel": QT_OBJECT, mod delegate_model {
        state: |o| Rc::new(State::new(o));
        default: "delegate";
        attached: MEMBER;
        props {
            MODEL "model": Ty::Var;
            DELEGATE "delegate": Ty::Component;
            FILTER "filterOnGroup": Ty::String, flag::RESET => Def::Str("items");
            ITEMS "items": Ty::Group(&DELEGATE_MODEL_GROUP), flag::READONLY | flag::CONSTANT;
            PERSISTED "persistedItems": Ty::Group(&DELEGATE_MODEL_GROUP), flag::READONLY | flag::CONSTANT;
            GROUPS "groups": Ty::List("DelegateModelGroup");
            PARTS_OF "parts": Ty::Group(&PARTS), flag::READONLY | flag::CONSTANT;
            ROOT_INDEX "rootIndex": Ty::Var;
            COUNT "count": Ty::Int, flag::READONLY | flag::COMPUTED;
            ACCESS "delegateModelAccess": Ty::Enum("DelegateModelAccess"), flag::FINAL;
        }
        notify {
            "filterGroupChanged" => "filterOnGroup";
        }
        methods {
            "modelIndex(int)" => |o, a| {
                let m = o.obj(delegate_model::MODEL).filter(|m| m.as_model().is_some());
                Ok(m.map_or(Value::Undefined, |m| usize::try_from(int(a, 0)).map_or_else(
                    |_| index::invalid(o.engine()),
                    |row| index::at(&m, row, 0),
                )))
            };
            "parentModelIndex()" => |o, _| Ok(index::invalid(o.engine()));
        }
        enums { "DelegateModelAccess" { Qt5ReadWrite = 0, ReadOnly = 1, ReadWrite = 2 } }
    }
}

class! {
    pub DELEGATE_MODEL_GROUP "DelegateModelGroup": QT_OBJECT, mod group {
        props {
            COUNT "count": Ty::Int, flag::READONLY;
            NAME "name": Ty::String;
            DEFAULT "includeByDefault": Ty::Bool;
        }
        signals { CHANGED "changed"("removed", "inserted"); }
        notify {
            "defaultIncludeChanged" => "includeByDefault";
        }
        methods {
            "get(int)" => |g, a| {
                let Some((o, bit)) = owner(g) else { return Ok(Value::Null) };
                let found = usize::try_from(int(a, 0)).ok().and_then(|i| state(&o).entry(bit, i));
                Ok(match found {
                    Some(e) => Value::Object(member(&o, &e)),
                    None => {
                        misuse(g, "get: index out of range");
                        Value::Undefined
                    }
                })
            };
            "create" => |g, a| {
                let Some((o, bit)) = owner(g) else { return Ok(Value::Null) };
                let s = state(&o);
                let mut at = int(a, 0);
                // With values it is `insert` first.
                if let Some(i) = insertion(g, a, "create")? {
                    at = i as i64;
                }
                let found = usize::try_from(at).ok().and_then(|i| s.entry(bit, i));
                let Some(e) = found else {
                    misuse(g, "create: index out of range");
                    return Ok(Value::Undefined);
                };
                let item = s.source.object(e.row.get(), Mode::Now);
                if item.is_some() {
                    // The group holds it: one more hold for a second call would never end.
                    if e.kept.replace(true) && let Some(i) = &item {
                        s.source.release(i, false);
                    }
                    s.set_groups(&o, std::slice::from_ref(&e), e.groups.get() | PERSISTED);
                }
                Ok(Value::object(item))
            };
            "insert" => |g, a| insertion(g, a, "insert").map(|_| Value::Undefined);
            "resolve" => |g, a| {
                let (Some((o, bit)), true) = (owner(g), a.len() >= 2) else { return Ok(Value::Undefined) };
                let s = state(&o);
                let entry = |i| usize::try_from(int(a, i)).ok().and_then(|i| s.entry(bit, i));
                let Some(from) = entry(0) else {
                    misuse(g, "resolve: from index out of range");
                    return Ok(Value::Undefined);
                };
                let Some(to) = entry(1) else {
                    misuse(g, "resolve: to index out of range");
                    return Ok(Value::Undefined);
                };
                if !is_loose(from.row.get()) {
                    misuse(g, "resolve: from is not an unresolved item");
                } else if is_loose(to.row.get()) {
                    misuse(g, "resolve: to is not a model item");
                } else {
                    s.resolve(&o, &from, &to);
                }
                Ok(Value::Undefined)
            };
            "remove" => |g, a| on_range(g, a, 1, "remove", |s, o, all, bit, _| {
                all.iter().for_each(|e| s.set_groups(o, std::slice::from_ref(e), e.groups.get() & !bit));
            });
            "addGroups" => |g, a| on_groups(g, a, "addGroups", |old, given| old | given);
            "removeGroups" => |g, a| on_groups(g, a, "removeGroups", |old, given| old & !given);
            "setGroups" => |g, a| on_groups(g, a, "setGroups", |_, given| given);
            "move" => |g, a| {
                let Some((o, bit)) = owner(g) else { return Ok(Value::Undefined) };
                let (from, to, n) = (int(a, 0), int(a, 1), if a.len() > 2 { int(a, 2) } else { 1 });
                let len = state(&o).members(bit).len() as i64;
                if n < 0 {
                    misuse(g, "move: invalid count");
                } else if from < 0 || from + n > len {
                    misuse(g, "move: from index out of range");
                } else if to < 0 || to + n > len {
                    misuse(g, "move: to index out of range");
                } else if n > 0 {
                    state(&o).move_members(&o, bit, from as usize, to as usize, n as usize);
                }
                Ok(Value::Undefined)
            };
        }
    }
}

class! {
    /// What `DelegateModel.` reaches on an item, and what a group's `get` gives.
    pub MEMBER "QQmlDelegateModelAttached": QT_OBJECT, mod member {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Member::default());
        attached: MEMBER;
        props {
            MODEL "model": Ty::Var, flag::READONLY | flag::COMPUTED | flag::FINAL;
            GROUPS "groups": Ty::Var, flag::COMPUTED | flag::FINAL;
            UNRESOLVED "isUnresolved": Ty::Bool, flag::READONLY | flag::COMPUTED | flag::FINAL;
            IN_ITEMS "inItems": Ty::Bool, flag::COMPUTED | flag::VIRTUAL;
            ITEMS_INDEX "itemsIndex": Ty::Int, flag::READONLY | flag::COMPUTED | flag::VIRTUAL;
            IN_PERSISTED "inPersistedItems": Ty::Bool, flag::COMPUTED | flag::VIRTUAL;
            PERSISTED_INDEX "persistedItemsIndex": Ty::Int, flag::READONLY | flag::COMPUTED | flag::VIRTUAL;
        }
        notify {
            "unresolvedChanged" => "isUnresolved";
        }
    }
}

const ITEMS: u32 = 1;
const PERSISTED: u32 = 2;

struct State {
    source: Delegates,
    source_listener: RefCell<Option<Listener>>,
    /// In the order the groups show them.
    entries: RefCell<Vec<Rc<Entry>>>,
    /// The group shown, by its bit.
    shown: Cell<u32>,
    listeners: Listeners,
    /// How often `entries` or what is shown of them changed.
    edits: Cell<usize>,
    /// How often rows moved: each time gets a number of its own in `changed`.
    moves: Cell<usize>,
    member_type: RefCell<Option<Rc<Type>>>,
}

struct Entry {
    row: Cell<usize>,
    /// A bit for each group it is in.
    groups: Cell<u32>,
    /// Not in the model, and put after its last row: rows that are appended come before it.
    behind: Cell<bool>,
    /// A group moved it. It stays there when the model moves its row, and a marker keeps the row's own place.
    moved: Cell<bool>,
    /// Such a marker, which is in no group.
    marker: bool,
    /// The persisted group holds the item.
    kept: Cell<bool>,
    members: RefCell<Vec<WeakObj>>,
}

fn state(o: &Obj) -> &State {
    o.state().expect("a DelegateModel has its state")
}

/// All groups with their bits: `items`, `persistedItems` and the model's own.
fn groups(o: &Obj) -> Vec<(u32, Obj)> {
    let Value::List(l) = o.get(delegate_model::GROUPS) else { return Vec::new() };
    l.to_vec().into_iter().take(32).enumerate().map(|(i, g)| (1 << i, g)).collect()
}

fn owner(g: &Obj) -> Option<(Obj, u32)> {
    let o = g.parent().filter(|p| p.is_class(&DELEGATE_MODEL))?;
    let bit = groups(&o).iter().find(|(_, x)| x == g)?.0;
    Some((o, bit))
}

fn misuse(g: &Obj, what: &str) {
    if let Some((o, _)) = owner(g) {
        // `items` has no place of its own in a document.
        o.warn_as(&format!("{} (parent or ancestor of DelegateModelGroup)", o.type_name()), what);
    }
}

/// What `insert(index, values, groups)` does: `index` and `groups` can be left out. Gives where the new row is.
fn insertion(g: &Obj, a: &[Value], name: &str) -> Result<Option<usize>, Error> {
    let Some((o, bit)) = owner(g) else { return Ok(None) };
    let s = state(&o);
    let count = s.members(bit).len();
    let (at, rest) = match a {
        [Value::Number(_), rest @ ..] => (int(a, 0), rest),
        _ => (count as i64, a),
    };
    let Some(values) = rest.first() else { return Ok(None) };
    let Some(at) = usize::try_from(at).ok().filter(|at| *at <= count) else {
        misuse(g, &format!("{name}: index out of range"));
        return Ok(None);
    };
    if matches!(values, Value::Js(r) if o.engine().js().is_array(r)) {
        return Ok(None);
    }
    let Some(row) = s.source.add_loose(values) else { return Ok(None) };
    let e = Entry::new(row, bit | rest.get(1).map_or(0, |v| named(&o, v)));
    s.edit(&o, None, |all| {
        let place = all.iter().enumerate().filter(|(_, e)| e.groups.get() & bit != 0).nth(at).map(|(i, _)| i);
        e.behind.set(place.is_none());
        all.insert(place.unwrap_or(all.len()), e.clone());
    });
    Ok(Some(at))
}

/// Where the rows after the model's last go.
fn end_of(all: &[Rc<Entry>]) -> usize {
    all.len() - all.iter().rev().take_while(|e| e.behind.get()).count()
}

fn on_range(
    g: &Obj,
    a: &[Value],
    fixed: usize,
    name: &str,
    f: impl Fn(&State, &Obj, &[Rc<Entry>], u32, Option<&Value>),
) -> R {
    let Some((o, bit)) = owner(g) else { return Ok(Value::Undefined) };
    let (at, n) = (int(a, 0), if a.len() > fixed { int(a, 1) } else { 1 });
    let all = state(&o).members(bit);
    if at < 0 || at >= all.len() as i64 {
        misuse(g, &format!("{name}: index out of range"));
    } else if n < 0 || at + n > all.len() as i64 {
        misuse(g, &format!("{name}: invalid count"));
    } else {
        f(state(&o), &o, &all[at as usize..(at + n) as usize], bit, a.last());
    }
    Ok(Value::Undefined)
}

fn on_groups(g: &Obj, a: &[Value], name: &str, f: impl Fn(u32, u32) -> u32) -> R {
    on_range(g, a, 2, name, |s, o, all, _, last| {
        let given = last.map_or(0, |v| named(o, v));
        // Each may be in others already.
        let mut left = all.to_vec();
        while let Some(first) = left.first() {
            let to = f(first.groups.get(), given);
            let (same, rest): (Vec<_>, _) = left.into_iter().partition(|e| f(e.groups.get(), given) == to);
            s.set_groups(o, &same, to);
            left = rest;
        }
    })
}

/// The bits of a group's name or a list of them.
fn named(o: &Obj, v: &Value) -> u32 {
    let names: Vec<Rc<str>> = match v {
        Value::Js(r) => match o.engine().js().unpack(r, Ty::Array) {
            Some(Value::Array(a)) => a.iter().map(Value::text).collect(),
            _ => Vec::new(),
        },
        Value::Array(a) => a.iter().map(Value::text).collect(),
        v => vec![v.text()],
    };
    groups(o).iter().filter(|(_, g)| names.contains(&g.string(group::NAME))).fold(0, |all, (bit, _)| all | bit)
}

impl State {
    /// Everything goes and comes back as new items.
    fn show_again(&self, o: &Obj) {
        let all = self.entries.take();
        self.show(o, &differences(&all, &[], None));
        *self.entries.borrow_mut() = all;
        self.show(o, &differences(&[], &self.members(self.shown.get()), None));
    }

    fn new(o: &Obj) -> Self {
        let s = Self {
            source: Delegates::new(o),
            source_listener: RefCell::default(),
            entries: RefCell::default(),
            shown: Cell::new(ITEMS),
            listeners: Listeners::default(),
            edits: Cell::default(),
            moves: Cell::default(),
            member_type: RefCell::default(),
        };
        let me = o.downgrade();
        let l: Listener = Rc::new(move |e| {
            if let Some(o) = me.upgrade() {
                state(&o).heard(&o, e);
            }
        });
        s.source.watch(&l);
        *s.source_listener.borrow_mut() = Some(l);
        s
    }

    fn members(&self, bit: u32) -> Vec<Rc<Entry>> {
        self.entries.borrow().iter().filter(|e| e.groups.get() & bit != 0).cloned().collect()
    }

    fn entry(&self, bit: u32, index: usize) -> Option<Rc<Entry>> {
        self.entries.borrow().iter().filter(|e| e.groups.get() & bit != 0).nth(index).cloned()
    }

    /// Where an entry is in a group, or would be.
    fn index(&self, bit: u32, e: &Rc<Entry>) -> usize {
        let all = self.entries.borrow();
        all.iter().take_while(|x| !Rc::ptr_eq(x, e)).filter(|x| x.groups.get() & bit != 0).count()
    }

    fn of_row(&self, row: usize) -> Option<Rc<Entry>> {
        self.entries.borrow().iter().find(|e| e.row.get() == row && !e.marker).cloned()
    }

    /// Those of these rows that are shown, each with its place.
    fn places(&self, rows: Range<usize>) -> Vec<(usize, usize)> {
        let all = self.entries.borrow();
        let mut shown = 0;
        let with_place = all.iter().map(|e| {
            let place = (e.groups.get() & self.shown.get() != 0).then_some(shown);
            shown += usize::from(place.is_some());
            (e, place)
        });
        let wanted = with_place.filter(|(e, _)| rows.contains(&e.row.get()) && !e.marker).take(rows.len());
        let mut places: Vec<_> = wanted.filter_map(|(e, place)| Some((e.row.get(), place?))).collect();
        places.sort_unstable();
        places
    }

    fn default_groups(o: &Obj) -> u32 {
        let of = |(bit, g): &(u32, Obj)| match *bit {
            PERSISTED => 0,
            ITEMS => ITEMS,
            bit => {
                if g.flag(group::DEFAULT) {
                    bit
                } else {
                    0
                }
            }
        };
        groups(o).iter().fold(0, |all, g| all | of(g))
    }

    fn heard(&self, o: &Obj, e: &Event<'_>) {
        let shown = |row: usize| self.of_row(row).map(|e| self.index(self.shown.get(), &e));
        match e {
            Event::Rows(all) => all.iter().for_each(|c| self.rows_changed(o, c)),
            Event::Init(row, item) => {
                if let Some(e) = self.of_row(*row)
                    && item.attached_if(&MEMBER).is_none()
                {
                    let m = self.make_member(o, &e, true);
                    item.attach(&MEMBER, m);
                }
                if let Some(i) = shown(*row) {
                    self.listeners.tell(&Event::Init(i, item));
                }
            }
            Event::Made(row, item) => {
                if let Some(i) = shown(*row) {
                    self.listeners.tell(&Event::Made(i, item));
                }
            }
            Event::Reused(row, item) => {
                if let Some(e) = self.of_row(*row)
                    && let Some(m) = item.attached_if(&MEMBER)
                    && let Some(s) = m.state::<Member>()
                {
                    s.belong(&m, o, &e);
                }
                if let Some(i) = shown(*row) {
                    self.listeners.tell(&Event::Reused(i, item));
                }
            }
            Event::Pooled(item) => self.listeners.tell(&Event::Pooled(item)),
            Event::Leaving(item) => self.listeners.tell(&Event::Leaving(item)),
        }
    }

    fn rows_changed(&self, o: &Obj, c: &Change) {
        match *c {
            Change::Data { at, count, ref roles } => {
                let mut rows = at..at + count;
                'again: while !rows.is_empty() {
                    let edits = self.edits.get();
                    for (row, at) in self.places(rows.clone()) {
                        let c = Change::Data { at, count: 1, roles: roles.clone() };
                        self.listeners.tell(&Event::Rows(&[c]));
                        rows.start = row + 1;
                        // A delegate that heard of it may have left the group.
                        if self.edits.get() != edits {
                            continue 'again;
                        }
                    }
                    break;
                }
            }
            Change::Reset => {
                self.edit(o, None, |all| all.retain(|e| is_loose(e.row.get())));
                self.fill(o);
            }
            Change::Insert { at, count } => {
                let bits = Self::default_groups(o);
                self.edit(o, None, |all| {
                    let place = all.iter().position(|e| e.holds_row(at)).unwrap_or(end_of(all));
                    all.iter()
                        .filter(|e| (at..LOOSE).contains(&e.row.get()))
                        .for_each(|e| e.row.set(e.row.get() + count));
                    all.splice(place..place, (at..at + count).map(|row| Entry::new(row, bits)));
                });
            }
            Change::Remove { at, count } => self.edit(o, None, |all| {
                all.retain(|e| !(at..at + count).contains(&e.row.get()));
                all.iter().filter(|e| (at..LOOSE).contains(&e.row.get())).for_each(|e| e.row.set(e.row.get() - count));
            }),
            Change::Move { from, to, count } => {
                let moved = |e: &Rc<Entry>| (from..from + count).contains(&e.row.get()) && !e.moved.get();
                let taken: Vec<_> = self.entries.borrow().iter().filter(|e| moved(e)).cloned().collect();
                self.edit(o, Some(&taken), |all| {
                    all.retain(|e| !moved(e));
                    all.iter().chain(&taken).filter(|e| !is_loose(e.row.get())).for_each(|e| {
                        e.row.set(super::delegates::moved(e.row.get(), c).unwrap_or(e.row.get()));
                    });
                    let mut taken = taken.clone();
                    taken.sort_by_key(|e| e.row.get());
                    // Before the row that follows them now.
                    let place = all.iter().position(|e| e.holds_row(to + count)).unwrap_or(end_of(all));
                    all.splice(place..place, taken);
                });
            }
        }
    }

    fn fill(&self, o: &Obj) {
        let bits = Self::default_groups(o);
        let below = index::is_valid(&o.get(delegate_model::ROOT_INDEX));
        let n = if below { 0 } else { self.source.rows() };
        self.edit(o, None, |all| {
            let place = end_of(all);
            all.splice(place..place, (0..n).map(|row| Entry::new(row, bits)));
        });
    }

    fn set_groups(&self, o: &Obj, all: &[Rc<Entry>], bits: u32) {
        self.edit(o, None, |_| all.iter().for_each(|e| e.groups.set(bits)));
        for e in all.iter().filter(|e| e.groups.get() & PERSISTED == 0 && e.kept.get()) {
            e.kept.set(false);
            if let Some(item) = self.source.existing(e.row.get()) {
                self.source.release(&item, false);
            }
        }
        // Nothing would bring these back.
        for e in all.iter().filter(|e| e.groups.get() == 0 && is_loose(e.row.get())) {
            self.entries.borrow_mut().retain(|x| !Rc::ptr_eq(x, e));
            self.source.drop_loose(e.row.get());
        }
    }

    /// `from` takes the place of `to`, and its row in the model.
    fn resolve(&self, o: &Obj, from: &Rc<Entry>, to: &Rc<Entry>) {
        let row = to.row.get();
        self.source.resolve(from.row.get(), row);
        from.row.set(row);
        from.groups.set(from.groups.get() | to.groups.get());
        from.behind.set(false);
        from.moved.set(to.moved.get());
        let members = from.members.borrow().clone();
        members.iter().filter_map(WeakObj::upgrade).for_each(|m| m.announce(member::UNRESOLVED));
        self.edit_as(
            o,
            |old, new| replacing(old, new, from, to),
            |all| {
                all.retain(|e| !Rc::ptr_eq(e, from));
                if let Some(place) = all.iter().position(|e| Rc::ptr_eq(e, to)) {
                    all[place] = from.clone();
                }
            },
        );
    }

    fn move_members(&self, o: &Obj, bit: u32, from: usize, to: usize, count: usize) {
        let taken = self.members(bit)[from..from + count].to_vec();
        for e in taken.iter().filter(|e| !is_loose(e.row.get()) && !e.moved.replace(true)) {
            let mut all = self.entries.borrow_mut();
            if let Some(at) = all.iter().position(|x| Rc::ptr_eq(x, e)) {
                all.insert(at, Entry::marker(e.row.get()));
            }
        }
        self.edit(o, Some(&taken), |all| {
            all.retain(|e| !taken.iter().any(|t| Rc::ptr_eq(t, e)));
            // Behind `to` others of the group.
            let mut before = 0;
            let place = all.iter().position(|e| {
                let here = before == to && e.groups.get() & bit != 0;
                before += usize::from(e.groups.get() & bit != 0);
                here
            });
            let last = all.iter().rposition(|e| e.groups.get() & bit != 0).map_or(0, |at| at + 1);
            let place = place.unwrap_or(last);
            taken.iter().for_each(|e| e.behind.set(false));
            all.splice(place..place, taken.iter().cloned());
        });
    }

    /// Changes the entries, then tells the groups, the views and the items what became of it. `moved` names entries
    /// that change their place together and stay.
    fn edit(&self, o: &Obj, moved: Option<&[Rc<Entry>]>, f: impl FnOnce(&mut Vec<Rc<Entry>>)) {
        self.edit_as(o, |old, new| differences(old, new, moved), f);
    }

    /// `steps` says how a group went from its old entries to the new.
    fn edit_as(
        &self,
        o: &Obj,
        steps: impl Fn(&[Rc<Entry>], &[Rc<Entry>]) -> Vec<Change>,
        f: impl FnOnce(&mut Vec<Rc<Entry>>),
    ) {
        let groups = groups(o);
        let before: Vec<_> = groups.iter().map(|(bit, _)| self.members(*bit)).collect();
        f(&mut self.entries.borrow_mut());
        self.edits.set(self.edits.get() + 1);
        let mut shown = Vec::new();
        let mut told = Vec::new();
        for ((bit, g), old) in groups.iter().zip(before) {
            let changes = steps(&old, &self.members(*bit));
            if *bit == self.shown.get() {
                shown.clone_from(&changes);
                shown.retain(|c| !matches!(c, Change::Move { from, to, .. } if from == to));
            }
            if !changes.is_empty() {
                told.push((g.clone(), changes, self.members(*bit).len()));
            }
        }
        for (g, changes, count) in told {
            let old = g.num(group::COUNT);
            g.set_quiet(group::COUNT, count);
            if o.is_complete() || g.is_listened(group::CHANGED) {
                g.emit(group::CHANGED, &as_arguments(o, &changes));
            }
            if old != count as f64 {
                g.announce(group::COUNT);
            }
        }
        self.show(o, &shown);
        self.tell_members();
    }

    fn show(&self, o: &Obj, changes: &[Change]) {
        if changes.is_empty() {
            return;
        }
        self.listeners.tell(&Event::Rows(changes));
        if changes.iter().any(|c| !matches!(c, Change::Move { .. })) {
            o.announce(delegate_model::COUNT);
        }
    }

    fn tell_members(&self) {
        let all: Vec<_> = self.entries.borrow().clone();
        for e in all {
            let members = e.members.borrow().clone();
            for m in members.iter().filter_map(WeakObj::upgrade) {
                if let Some(s) = m.state::<Member>() {
                    s.update(&m);
                }
            }
        }
    }

    fn take_filter(&self, o: &Obj) {
        let name = o.string(delegate_model::FILTER);
        let bit = groups(o).iter().find(|(_, g)| g.string(group::NAME) == name).map_or(ITEMS, |g| g.0);
        let old = self.members(self.shown.replace(bit));
        self.edits.set(self.edits.get() + 1);
        let changes = differences(&old, &self.members(bit), None);
        self.show(o, &changes);
    }

    fn make_member(&self, o: &Obj, e: &Rc<Entry>, attached: bool) -> Obj {
        let ty = {
            let mut known = self.member_type.borrow_mut();
            known.get_or_insert_with(|| member_type(o)).clone()
        };
        let m = Obj::new(o.engine(), ty, None);
        if let Some(s) = m.state::<Member>() {
            s.attached.set(attached);
            s.belong(&m, o, e);
        }
        m.mark_complete();
        m
    }
}

fn member(o: &Obj, e: &Rc<Entry>) -> Obj {
    let m = state(o).make_member(o, e, false);
    m.set_script_owned(true);
    m
}

impl Entry {
    fn marker(row: usize) -> Rc<Self> {
        Self::with(row, 0, true)
    }

    /// Whether what the model does to the row happens here.
    fn holds_row(&self, row: usize) -> bool {
        self.row.get() == row && !self.moved.get()
    }

    fn new(row: usize, groups: u32) -> Rc<Self> {
        Self::with(row, groups, false)
    }

    fn with(row: usize, groups: u32, marker: bool) -> Rc<Self> {
        Rc::new(Self {
            row: Cell::new(row),
            groups: Cell::new(groups),
            behind: Cell::new(false),
            moved: Cell::new(false),
            marker,
            kept: Cell::new(false),
            members: RefCell::default(),
        })
    }
}

/// The steps from one list to another: what moved together, or what went and came.
fn differences(old: &[Rc<Entry>], new: &[Rc<Entry>], moved: Option<&[Rc<Entry>]>) -> Vec<Change> {
    let set = |all: &[Rc<Entry>]| all.iter().map(Rc::as_ptr).collect::<FxHashSet<_>>();
    let mut out = Vec::new();
    if let Some(m) = moved {
        let m = set(m);
        let at = |all: &[Rc<Entry>]| all.iter().position(|e| m.contains(&Rc::as_ptr(e)));
        let count = old.iter().filter(|e| m.contains(&Rc::as_ptr(e))).count();
        if let (Some(from), Some(to)) = (at(old), at(new))
            && from != to
        {
            let together = |all: &[Rc<Entry>], at: usize| {
                all[at..].iter().take(count).filter(|e| m.contains(&Rc::as_ptr(e))).count() == count
            };
            if together(old, from) && together(new, to) {
                return vec![Change::Move { from, to, count }];
            }
        } else {
            return out;
        }
    }
    let (was, is) = (set(old), set(new));
    let stays = |e: &Rc<Entry>| moved.is_none() && is.contains(&Rc::as_ptr(e));
    let known = |e: &Rc<Entry>| moved.is_none() && was.contains(&Rc::as_ptr(e));
    let mut at = 0;
    for e in old {
        if stays(e) {
            at += 1;
        } else if let Some(Change::Remove { at: last, count }) = out.last_mut()
            && *last == at
        {
            *count += 1;
        } else {
            out.push(Change::Remove { at, count: 1 });
        }
    }
    for (i, _) in new.iter().enumerate().filter(|(_, e)| !known(e)) {
        if let Some(Change::Insert { at, count }) = out.last_mut()
            && *at + *count == i
        {
            *count += 1;
        } else {
            out.push(Change::Insert { at: i, count: 1 });
        }
    }
    out
}

/// The steps by which `from` takes the place of `to`.
fn replacing(old: &[Rc<Entry>], new: &[Rc<Entry>], from: &Rc<Entry>, to: &Rc<Entry>) -> Vec<Change> {
    let at = |all: &[Rc<Entry>], e| all.iter().position(|x| Rc::ptr_eq(x, e));
    match (at(old, from), at(old, to)) {
        (Some(f), Some(t)) if f < t => {
            vec![Change::Move { from: f, to: t, count: 1 }, Change::Remove { at: t - 1, count: 1 }]
        }
        (Some(f), Some(t)) => vec![Change::Remove { at: t, count: 1 }, Change::Move { from: f - 1, to: t, count: 1 }],
        (Some(f), None) => at(new, from).map(|to| Change::Move { from: f, to, count: 1 }).into_iter().collect(),
        (None, Some(t)) => vec![Change::Remove { at: t, count: 1 }, Change::Insert { at: t, count: 1 }],
        (None, None) => Vec::new(),
    }
}

/// `removed` and `inserted` of a group's signal.
fn as_arguments(o: &Obj, changes: &[Change]) -> [Value; 2] {
    let js = o.engine().js();
    let one = |at: usize, count: usize, id: Option<usize>| {
        let id = id.map_or(Value::Undefined, Value::from);
        js.object(&[("index", Value::from(at)), ("count", Value::from(count)), ("moveId", id)])
    };
    let mut removed: Vec<(usize, usize, Option<usize>)> = Vec::new();
    let mut inserted = removed.clone();
    for c in changes {
        match *c {
            Change::Remove { at, count } => {
                // The places of what came are those at the end.
                inserted.iter_mut().filter(|(i, ..)| *i > at).for_each(|(i, ..)| *i -= count);
                removed.push((at, count, None));
            }
            Change::Insert { at, count } => inserted.push((at, count, None)),
            Change::Move { from, to, count } => {
                let moves = &state(o).moves;
                moves.set(moves.get() + 1);
                removed.push((from, count, Some(moves.get())));
                inserted.push((to, count, Some(moves.get())));
            }
            Change::Reset | Change::Data { .. } => {}
        }
    }
    let list = |all: Vec<_>| js.array(&all.into_iter().map(|(at, count, id)| one(at, count, id)).collect::<Vec<_>>());
    [list(removed), list(inserted)]
}

impl Native for State {
    fn begin(&self, o: &Obj) {
        o.set_quiet(delegate_model::ROOT_INDEX, index::invalid(o.engine()));
        for (slot, name, on) in
            [(delegate_model::ITEMS, "items", true), (delegate_model::PERSISTED, "persistedItems", false)]
        {
            if let Some(g) = o.group(slot) {
                g.set_quiet(group::NAME, Value::str(name));
                g.set_quiet(group::DEFAULT, on);
                if let Value::List(l) = o.get(delegate_model::GROUPS) {
                    l.edit(|all| all.push(g));
                }
            }
        }
    }

    fn list_changed(&self, o: &Obj, slot: Slot) {
        if slot == delegate_model::GROUPS
            && let Value::List(l) = o.get(slot)
        {
            l.to_vec().iter().filter(|g| g.parent().is_none()).for_each(|g| g.set_parent(Some(o)));
            self.member_type.take();
        }
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        if slot != delegate_model::MODEL || !is_open(&value) || !o.get(slot).same(&value) {
            return Some(value);
        }
        // The objects in it may have changed. Qt doesn't look, and starts over.
        o.set_quiet(slot, value);
        self.changed(o, slot, &Value::Undefined);
        o.announce(slot);
        None
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if !o.is_complete() {
            return;
        }
        match slot {
            delegate_model::MODEL => {
                self.source.leave_model();
                self.edit(o, None, |all| all.retain(|e| is_loose(e.row.get())));
                self.source.set_model(&o.get(slot));
                self.fill(o);
            }
            delegate_model::ROOT_INDEX => {
                self.edit(o, None, |all| all.retain(|e| is_loose(e.row.get())));
                self.fill(o);
            }
            delegate_model::DELEGATE => {
                self.source.set_delegate(o.obj(slot));
                self.show_again(o);
            }
            delegate_model::ACCESS => {
                self.source.set_access(Access::of(&o.get(slot)));
                self.show_again(o);
            }
            delegate_model::FILTER => self.take_filter(o),
            _ => {}
        }
    }

    fn complete(&self, o: &Obj) {
        self.source.set_delegate(o.obj(delegate_model::DELEGATE));
        self.source.set_access(Access::of(&o.get(delegate_model::ACCESS)));
        self.source.set_model(&o.get(delegate_model::MODEL));
        self.take_filter(o);
        self.fill(o);
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if slot == delegate_model::COUNT {
            let on = o.obj(delegate_model::DELEGATE).is_some();
            return Value::from(if on { self.members(self.shown.get()).len() } else { 0 });
        }
        Value::Undefined
    }

    fn as_instances(&self, o: &Obj) -> Option<Rc<dyn Instances>> {
        Some(Rc::new(Shared(o.clone())))
    }

    fn destroyed(&self, _: &Obj) {
        self.source.clear();
        self.entries.take();
    }
}

struct Shared(Obj);

impl Shared {
    fn state(&self) -> Option<&State> {
        self.0.state()
    }

    fn row(&self, index: usize) -> Option<usize> {
        let s = self.state()?;
        Some(s.entry(s.shown.get(), index)?.row.get())
    }
}

impl Instances for Shared {
    fn count(&self) -> usize {
        if self.0.is_destroyed() { 0 } else { self.0.num(delegate_model::COUNT) as usize }
    }

    fn object(&self, index: usize, mode: Mode) -> Option<Obj> {
        self.state()?.source.object(self.row(index)?, mode)
    }

    fn release(&self, item: &Obj, reuse: bool) {
        if let Some(s) = self.state() {
            s.source.release(item, reuse);
        }
    }

    fn cancel(&self, index: usize) {
        if let (Some(s), Some(row)) = (self.state(), self.row(index)) {
            s.source.cancel(row);
        }
    }

    fn index_of(&self, item: &Obj) -> Option<usize> {
        let s = self.state()?;
        let e = s.of_row(s.source.index_of(item)?)?;
        (e.groups.get() & s.shown.get() != 0).then(|| s.index(s.shown.get(), &e))
    }

    fn value(&self, index: usize, role: &str) -> Value {
        match (self.state(), self.row(index)) {
            (Some(s), Some(row)) => s.source.value(row, role),
            _ => Value::Undefined,
        }
    }

    fn delegate(&self) -> Option<Obj> {
        self.0.obj(delegate_model::DELEGATE)
    }

    fn set_delegate(&self, d: Option<Obj>) {
        self.0.set(delegate_model::DELEGATE, Value::object(d));
    }

    fn drain(&self, turns: u32) {
        if let Some(s) = self.state() {
            s.source.drain(turns);
        }
    }

    fn watch(&self, l: &Listener) {
        if let Some(s) = self.state() {
            s.listeners.add(l);
        }
    }
}

// An item's place in the groups

/// `inSelected` and `selectedIndex` for each group of the model.
fn member_type(o: &Obj) -> Rc<Type> {
    let base = o.engine().native_type(&MEMBER);
    let mut t = Type::derived(base.name, Some(base.clone()), &MEMBER);
    for (_, g) in groups(o).iter().skip(2) {
        let name = g.string(group::NAME);
        let mut c = name.chars();
        let Some(first) = c.next() else { continue };
        let upper = format!("in{}{}", first.to_uppercase(), c.as_str());
        let prop = |name: &str, ty, flags| PropInfo {
            name: Atom::new(name),
            ty: PropTy::Native(ty),
            default: &Def::Zero,
            flags: flags | flag::COMPUTED,
        };
        t.add_prop(prop(&upper, Ty::Bool, 0));
        t.add_prop(prop(&format!("{name}Index"), Ty::Int, flag::READONLY));
    }
    Rc::new(t)
}

#[derive(Default)]
struct Member {
    model: RefCell<WeakObj>,
    entry: RefCell<Weak<Entry>>,
    attached: Cell<bool>,
    /// The groups and the index in each that were told last.
    told: RefCell<(u32, Vec<usize>)>,
}

/// The group a slot is about, and whether it asks for the index.
fn about(slot: Slot) -> Option<(u32, bool)> {
    let n = slot.checked_sub(member::IN_ITEMS)?;
    Some((1 << (n / 2), n % 2 == 1))
}

impl Member {
    fn belong(&self, m: &Obj, o: &Obj, e: &Rc<Entry>) {
        *self.model.borrow_mut() = o.downgrade();
        *self.entry.borrow_mut() = Rc::downgrade(e);
        let mut all = e.members.borrow_mut();
        all.retain(|w| w.upgrade().is_some());
        all.push(m.downgrade());
        drop(all);
        self.update(m);
    }

    fn at(&self) -> Option<(Obj, Rc<Entry>)> {
        Some((self.model.borrow().upgrade()?, self.entry.borrow().upgrade()?))
    }

    fn update(&self, m: &Obj) {
        let Some((o, e)) = self.at() else { return };
        let slots = member::IN_ITEMS..m.ty().props.len();
        let index: Vec<_> = (0..slots.len() / 2).map(|i| state(&o).index(1 << i, &e)).collect();
        let now = (e.groups.get(), index);
        let old = self.told.replace(now.clone());
        if !m.is_complete() {
            return;
        }
        for slot in slots {
            let Some((bit, index)) = about(slot) else { continue };
            let i = bit.trailing_zeros() as usize;
            let changed = if index { old.1.get(i) != now.1.get(i) } else { (old.0 ^ now.0) & bit != 0 };
            if changed {
                m.announce(slot);
            }
        }
        if old.0 != now.0 {
            m.announce(member::GROUPS);
        }
    }
}

impl Native for Member {
    fn read(&self, _: &Obj, slot: Slot) -> Value {
        let Some((o, e)) = self.at() else { return Value::Undefined };
        let s = state(&o);
        match slot {
            member::MODEL if self.attached.get() => Value::Object(o),
            member::MODEL => Value::object(s.source.row_of(e.row.get())),
            member::UNRESOLVED => Value::Bool(is_loose(e.row.get())),
            member::GROUPS => {
                let names = groups(&o).into_iter().filter(|(bit, _)| e.groups.get() & bit != 0);
                o.engine().js().array(&names.map(|(_, g)| g.get(group::NAME)).collect::<Vec<_>>())
            }
            _ => match about(slot) {
                Some((bit, true)) => Value::from(s.index(bit, &e)),
                Some((bit, false)) => Value::Bool(e.groups.get() & bit != 0),
                None => Value::Undefined,
            },
        }
    }

    fn filter(&self, _: &Obj, slot: Slot, value: Value) -> Option<Value> {
        let (o, e) = self.at()?;
        let bits = match about(slot) {
            Some((bit, false)) if value.truthy() => e.groups.get() | bit,
            Some((bit, false)) => e.groups.get() & !bit,
            _ if slot == member::GROUPS => named(&o, &value),
            _ => return None,
        };
        state(&o).set_groups(&o, &[e], bits);
        None
    }
}
