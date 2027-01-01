//! `SortFilterProxyModel`: the rows of another model that its filters let through, as its sorters order them.

use std::cell::{Cell, OnceCell, RefCell};
use std::cmp::Ordering;
use std::ops::Range;
use std::rc::Rc;

use super::filters::{self, Links, Source, filter};
use super::index;
use super::item_model::{self, ITEM_MODEL, item_model as signals};
use super::sorters::{self, SORTER, sorter};
use crate::atom::Atom;
use crate::class;
use crate::model::{Change, Model, Watcher, Watchers};
use crate::object::{Obj, WeakObj};
use crate::types::{Native, Slot};
use crate::value::Value;

class! {
    pub SORT_FILTER_PROXY_MODEL "SortFilterProxyModel": ITEM_MODEL, mod proxy {
        state: |_| Rc::new(Proxy::new());
        props {
            SOURCE "sourceModel": Ty::Object("QAbstractItemModel"), flag::COMPUTED;
            MODEL "model": Ty::Object("QAbstractItemModel"), flag::COMPUTED | flag::FINAL;
            FILTERS "filters": Ty::List("FilterBase"), flag::FINAL;
            SORTERS "sorters": Ty::List("SorterBase"), flag::FINAL;
            DYNAMIC "dynamicSortFilter": Ty::Bool, flag::FINAL => Def::Bool(true);
            RECURSIVE "recursiveFiltering": Ty::Bool, flag::FINAL;
            ACCEPT_CHILDREN "autoAcceptChildRows": Ty::Bool, flag::FINAL;
        }
        signals { PRIMARY_SORTER_CHANGED "primarySorterChanged"; }
        methods {
            "invalidate()" => |o, _| {
                state(o).request(o, |p| {
                    let count = p.rows.borrow().len();
                    tell_layout(o, signals::LAYOUT_ABOUT_TO_BE_CHANGED, false, true);
                    p.reload(o);
                    p.tell_order(o, count);
                });
                Ok(Value::Undefined)
            };
            "invalidateSorter()" => |o, _| { state(o).request(o, |p| p.sort(o)); Ok(Value::Undefined) };
            "setPrimarySorter(QQmlSorterBase*)" => |o, a| {
                let new = a.first().and_then(Value::as_object).filter(|s| s.is_class(&SORTER));
                let p = state(o);
                if p.primary.borrow().upgrade() != new {
                    *p.primary.borrow_mut() = new.map(|s| s.downgrade()).unwrap_or_default();
                    o.emit(proxy::PRIMARY_SORTER_CHANGED, &[]);
                    p.request(o, |p| p.sort(o));
                }
                Ok(Value::Undefined)
            };
            "sort(int)(int,Qt::SortOrder)" => |o, a| {
                let number = |i: usize| a.get(i).map_or(0.0, Value::number) as i32;
                let p = state(o);
                if p.sorted_by.replace((number(0), number(1))) != (number(0), number(1)) {
                    p.request(o, |p| p.sort(o));
                }
                Ok(Value::Undefined)
            };
            "mapToSource(QModelIndex)" => |o, a| {
                let at = a.first().and_then(|i| index::position(o, i));
                let p = state(o);
                Ok(match (at, p.source()) {
                    (Some((row, column)), Some(s)) => index::at(&s, p.rows.borrow()[row], column),
                    _ => index::invalid(o.engine()),
                })
            };
            "mapFromSource(QModelIndex)" => |o, a| {
                let p = state(o);
                let at = p.source().and_then(|s| index::position(&s, a.first()?));
                let at = at.and_then(|(row, column)| Some((p.place(row)?, column)));
                Ok(at.map_or_else(|| index::invalid(o.engine()), |(row, column)| index::at(o, row, column)))
            };
        }
    }
}

class! {
    /// Stands in for a source that wasn't given.
    EMPTY "QEmptyItemModel": ITEM_MODEL, mod empty {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Empty);
    }
}

struct Empty;

impl Native for Empty {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
}

impl Model for Empty {
    fn count(&self) -> usize {
        0
    }

    fn columns(&self) -> usize {
        0
    }

    fn roles(&self) -> Vec<Atom> {
        Vec::new()
    }

    fn data(&self, _: usize, _: Atom) -> Value {
        Value::Undefined
    }

    fn watch(&self, _: &Watcher) {}
}

struct Proxy {
    source: RefCell<WeakObj>,
    none: OnceCell<Obj>,
    /// Of the source, in the order they have here.
    rows: RefCell<Vec<usize>>,
    /// How many rows of the source `rows` stands for. The source has others while its handlers hear of a change before
    /// this model does. None when `rows` can't follow the source, and has to be read anew.
    known: Cell<Option<usize>>,
    /// Something changes `rows`, and handlers run in between.
    busy: Cell<bool>,
    /// The filters and sorters have to be asked again as soon as that is possible.
    again: Cell<bool>,
    watchers: Watchers,
    /// Keeps the source telling of its changes, and of rows that are about to go.
    watch: RefCell<Option<(Watcher, Watcher)>>,
    filters: Links,
    sorters: Links,
    primary: RefCell<WeakObj>,
    /// Column and direction of the last `sort`. Without a column that exists, rows stay in the source's order. Without a
    /// sorter, the direction is that of the rows of the source.
    sorted_by: Cell<(i32, i32)>,
}

fn state(o: &Obj) -> &Proxy {
    o.state().expect("a proxy has its state")
}

impl Proxy {
    fn new() -> Self {
        Self {
            source: RefCell::default(),
            none: OnceCell::new(),
            rows: RefCell::default(),
            known: Cell::new(Some(0)),
            busy: Cell::new(false),
            again: Cell::new(false),
            watchers: Watchers::default(),
            watch: RefCell::default(),
            filters: Links::default(),
            sorters: Links::default(),
            primary: RefCell::default(),
            sorted_by: Cell::new((0, 0)),
        }
    }

    fn source(&self) -> Option<Obj> {
        self.source.borrow().upgrade()
    }

    /// Where a row of the source is here.
    fn place(&self, row: usize) -> Option<usize> {
        self.rows.borrow().iter().position(|r| *r == row)
    }

    fn change(&self, o: &Obj, c: &Change, f: impl FnOnce(&mut Vec<usize>)) {
        item_model::before(o, c);
        f(&mut self.rows.borrow_mut());
        item_model::after(o, c);
        self.watchers.tell(c);
    }

    /// Of the source, as it is now.
    fn live(&self) -> usize {
        self.source().and_then(|s| Some(s.as_model()?.count())).unwrap_or(0)
    }

    /// Whether `rows` can be changed right now. If not, the filters and sorters are asked later.
    fn is_free(&self) -> bool {
        let free = !self.busy.get() && self.known.get() == Some(self.live());
        self.again.set(self.again.get() || !free);
        free
    }

    fn request(&self, o: &Obj, f: impl FnOnce(&Self)) {
        if self.is_free() {
            self.work(o, || f(self));
        }
    }

    /// Asks the filters and sorters again, now or as soon as that is possible.
    fn refresh(&self, o: &Obj) {
        self.again.set(true);
        if !self.busy.get() {
            self.work(o, || {});
        }
    }

    /// Everything that changes `rows` goes through here, one at a time. What handlers ask for meanwhile is done at the
    /// end, or when the source has told of its change.
    fn work(&self, o: &Obj, f: impl FnOnce()) {
        self.busy.set(true);
        f();
        for _ in 0..10 {
            if self.known.get().is_none() {
                self.reset(o);
            } else if self.again.get() && self.known.get() == Some(self.live()) {
                self.again.set(false);
                self.refilter(o);
                self.sort(o);
            } else {
                return self.busy.set(false);
            }
        }
        self.busy.set(false);
        o.warn("the filters, sorters or handlers keep changing what they are asked about");
    }

    fn follow(&self, o: &Obj, new: Option<Obj>) {
        self.watch.take();
        *self.source.borrow_mut() = new.as_ref().map(Obj::downgrade).unwrap_or_default();
        let Some((new, model)) = new.as_ref().and_then(|n| Some((n, n.as_model()?))) else { return };
        // A call that was on its way can still come after another source was given.
        let (me, from) = (o.downgrade(), new.downgrade());
        let of = move || me.upgrade().filter(|o| state(o).source() == from.upgrade());
        let proxy = of.clone();
        let w: Watcher = Rc::new(move |c| {
            if let Some(o) = proxy() {
                state(&o).source_changed(&o, c);
            }
        });
        model.watch(&w);
        let about: Watcher = Rc::new(move |c| {
            let (Some(o), Change::Remove { at, count }) = (of(), c) else { return };
            let p = state(&o);
            if !p.busy.get() && p.known.get() == Some(p.live()) {
                p.busy.set(true);
                p.drop_rows(&o, |r| (*at..at + count).contains(&r));
                p.busy.set(false);
                // A handler gave another source, and this one's change is no longer heard.
                if of().is_none() {
                    p.refresh(&o);
                }
            }
        });
        item_model::watch_before(new, &about);
        self.watch.replace(Some((w, about)));
    }

    // Order

    fn order_by(&self, o: &Obj, s: &Source) -> Order {
        let (column, direction) = self.sorted_by.get();
        if !usize::try_from(column).is_ok_and(|c| c < s.columns) || !o.is_complete() {
            return Order { sorters: Vec::new(), reversed: false };
        }
        // A primary sorter that is switched off is one no more.
        if self.primary.borrow().upgrade().is_some_and(|p| !p.flag(sorter::ENABLED)) {
            self.primary.take();
        }
        let mut sorters = o.objects(proxy::SORTERS);
        let any = !sorters.is_empty();
        sorters.retain(|s| s.flag(sorter::ENABLED));
        let first = self.primary.borrow().clone();
        // Those given earlier go first among equals.
        sorters.sort_by_key(|s| (!first.is(s), s.num(sorter::PRIORITY) as i32));
        // The last direction stays when the sorters go.
        let direction = match sorters.first() {
            Some(s) => s.num(sorter::ORDER) as i32,
            None if any => 0,
            None => direction,
        };
        self.sorted_by.set((column, direction));
        Order { reversed: direction == 1 && sorters.is_empty(), sorters }
    }

    fn reload(&self, o: &Obj) {
        // Before the filters are asked, which may change the source.
        self.known.set(Some(self.live()));
        self.again.set(false);
        let source = self.source();
        let mut rows = Vec::new();
        if let Some(s) = source.as_ref().and_then(Source::of) {
            rows = (0..s.model.count()).filter(|r| accepts(o, &s, *r)).collect();
            let by = self.order_by(o, &s);
            stable_sort(&mut rows, &|a, b| by.before(&s, a, b));
        }
        *self.rows.borrow_mut() = rows;
    }

    fn reset(&self, o: &Obj) {
        item_model::before(o, &Change::Reset);
        self.reload(o);
        item_model::after(o, &Change::Reset);
        self.watchers.tell(&Change::Reset);
    }

    fn sort(&self, o: &Obj) {
        let source = self.source();
        let Some(s) = source.as_ref().and_then(Source::of).filter(|_| o.is_complete()) else { return };
        tell_layout(o, signals::LAYOUT_ABOUT_TO_BE_CHANGED, false, true);
        self.arrange(o, &s);
        self.tell_order(o, self.rows.borrow().len());
    }

    fn arrange(&self, o: &Obj, s: &Source) {
        let mut rows = self.rows.borrow().clone();
        rows.sort_unstable();
        let by = self.order_by(o, s);
        stable_sort(&mut rows, &|a, b| by.before(s, a, b));
        *self.rows.borrow_mut() = rows;
    }

    /// Views take another order as other values in every row, if there are as many as `before`.
    fn tell_order(&self, o: &Obj, before: usize) {
        tell_layout(o, signals::LAYOUT_CHANGED, false, true);
        let count = self.rows.borrow().len();
        if count != before {
            self.watchers.tell(&Change::Reset);
        } else if count > 0 {
            self.watchers.tell(&Change::Data { at: 0, count, roles: Vec::new() });
        }
    }

    // Rows that come and go

    fn drop_rows(&self, o: &Obj, gone: impl Fn(usize) -> bool) {
        let places: Vec<_> = self.rows.borrow().iter().enumerate().filter(|(_, r)| gone(**r)).map(|(i, _)| i).collect();
        for part in runs(&places).into_iter().rev().take_while(|_| self.known.get().is_some()) {
            self.change(o, &Change::Remove { at: part.start, count: part.len() }, |rows| {
                drop(rows.drain(part.clone()))
            });
        }
    }

    /// Puts rows of the source, in its order, where they belong.
    fn add_rows(&self, o: &Obj, s: &Source, mut new: Vec<usize>) {
        let by = if o.flag(proxy::DYNAMIC) { self.order_by(o, s) } else { Order::default() };
        // Rows that nothing sorts keep to their place in the source.
        let before = |a: usize, b: usize| by.before(s, a, b) || by.sorters.is_empty() && !by.reversed && a < b;
        stable_sort(&mut new, &before);
        let mut parts: Vec<(usize, Vec<usize>)> = Vec::new();
        {
            let rows = self.rows.borrow().clone();
            let mut from = 0;
            let mut new = new.into_iter().peekable();
            while let Some(first) = new.next() {
                let at = search(&rows, from, |r| before(first, r));
                let mut part = vec![first];
                while let Some(next) = new.next_if(|n| rows.get(at).is_none_or(|r| before(*n, *r))) {
                    part.push(next);
                }
                parts.push((at, part));
                from = at;
            }
        }
        for (at, part) in parts.into_iter().rev().take_while(|_| self.known.get().is_some()) {
            self.change(o, &Change::Insert { at, count: part.len() }, |rows| drop(rows.splice(at..at, part)));
        }
    }

    fn refilter(&self, o: &Obj) {
        let source = self.source();
        let Some(s) = source.as_ref().and_then(Source::of).filter(|_| o.is_complete()) else { return };
        // The rows that are here first, as Qt asks.
        let here = self.rows.borrow().clone();
        let gone: Vec<_> = here.iter().copied().filter(|r| !accepts(o, &s, *r)).collect();
        let Some(count) = self.known.get() else { return };
        let mut known = vec![false; count];
        here.iter().for_each(|r| known[*r] = true);
        let new = (0..known.len()).filter(|r| !known[*r] && accepts(o, &s, *r)).collect();
        if !gone.is_empty() {
            let mut out = vec![false; known.len()];
            gone.iter().for_each(|r| out[*r] = true);
            self.drop_rows(o, |r| out.get(r) == Some(&true));
        }
        self.add_rows(o, &s, new);
    }

    fn source_changed(&self, o: &Obj, c: &Change) {
        let source = self.source();
        let Some(s) = source.as_ref().and_then(Source::of) else { return };
        let (known, live) = (self.known.get(), s.model.count());
        if let Change::Data { at, count, roles } = c {
            let range = *at..at + count;
            if o.flag(proxy::DYNAMIC) {
                self.request(o, |p| p.data_changed(o, &s, range, roles));
            } else {
                // While the numbers stand for other rows, any row may be meant.
                let range = if known == Some(live) { range } else { 0..known.unwrap_or(0) };
                self.data_changed(o, &s, range, roles);
            }
            return;
        }
        // One step that leads from the rows known to those there are now.
        let follows = known.is_some_and(|known| match c {
            Change::Insert { at, count } => known + count == live && *at <= known,
            Change::Remove { count, .. } => live + count == known,
            Change::Move { .. } => known == live,
            _ => false,
        });
        if self.busy.get() || !follows {
            self.known.set(None);
            return self.refresh(o);
        }
        self.work(o, || match c {
            Change::Insert { at, count } => {
                self.rows.borrow_mut().iter_mut().filter(|r| **r >= *at).for_each(|r| *r += count);
                self.known.set(Some(live));
                self.add_rows(o, &s, (*at..at + count).filter(|r| accepts(o, &s, *r)).collect());
            }
            Change::Remove { at, count } => {
                self.drop_rows(o, |r| (*at..at + count).contains(&r));
                if self.known.get().is_some() {
                    self.rows.borrow_mut().iter_mut().filter(|r| **r >= at + count).for_each(|r| *r -= count);
                    self.known.set(Some(live));
                }
            }
            // As in Qt, which starts over.
            _ => {
                tell_layout(o, signals::LAYOUT_ABOUT_TO_BE_CHANGED, true, false);
                self.reload(o);
                tell_layout(o, signals::LAYOUT_CHANGED, true, false);
                self.watchers.tell(&Change::Reset);
            }
        });
    }

    fn data_changed(&self, o: &Obj, s: &Source, range: Range<usize>, roles: &[Atom]) {
        let dynamic = o.flag(proxy::DYNAMIC);
        let mut here = vec![false; range.len()];
        if let [one] = &mut here[..] {
            *one = self.place(range.start).is_some();
        } else {
            // All at once, as the range can be most of the source.
            for r in self.rows.borrow().iter().filter(|r| range.contains(*r)) {
                here[r - range.start] = true;
            }
        }
        let mut kept = vec![false; range.len()];
        let mut new = Vec::new();
        for (i, row) in range.clone().enumerate() {
            let fits = if dynamic { accepts(o, s, row) } else { here[i] };
            kept[i] = here[i] && fits;
            if fits && !here[i] {
                new.push(row);
            }
        }
        if here != kept {
            self.drop_rows(o, |r| range.contains(&r) && !kept[r - range.start]);
        }
        let kept = |r: usize| range.contains(&r) && kept[r - range.start];
        if dynamic {
            let by = self.order_by(o, s);
            let astray = {
                let rows = self.rows.borrow().clone();
                !by.sorters.is_empty()
                    && rows.windows(2).any(|w| (kept(w[0]) || kept(w[1])) && by.before(s, w[1], w[0]))
            };
            if astray {
                tell_layout(o, signals::LAYOUT_ABOUT_TO_BE_CHANGED, true, true);
                self.arrange(o, s);
                tell_layout(o, signals::LAYOUT_CHANGED, true, true);
                let count = self.rows.borrow().len();
                self.watchers.tell(&Change::Data { at: 0, count, roles: Vec::new() });
            }
        }
        let places: Vec<_> = self.rows.borrow().iter().enumerate().filter(|(_, r)| kept(**r)).map(|(i, _)| i).collect();
        if let (Some(first), Some(last)) = (places.first(), places.last()) {
            self.change(o, &Change::Data { at: *first, count: last - first + 1, roles: roles.to_vec() }, |_| {});
        }
        if !new.is_empty() {
            self.add_rows(o, s, new);
        }
    }
}

/// Neighbours in a sorted list of numbers, as ranges.
fn runs(all: &[usize]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for &i in all {
        match out.last_mut() {
            Some(r) if r.end == i => r.end += 1,
            _ => out.push(i..i + 1),
        }
    }
    out
}

/// Tells of rows in another order. `parent` when it follows from a change of the source.
fn tell_layout(o: &Obj, signal: crate::types::SigId, parent: bool, sorted: bool) {
    if o.is_heard(signal) {
        let parents = if parent { vec![index::persistent(o.engine())] } else { Vec::new() };
        o.emit(signal, &[Value::from(parents), i32::from(sorted).into()]);
    }
}

fn accepts(o: &Obj, s: &Source, row: usize) -> bool {
    !o.is_complete() || o.objects(proxy::FILTERS).iter().all(|f| filters::accepts(f, s, row).unwrap_or(true))
}

/// What decides which of two rows goes first.
#[derive(Default)]
struct Order {
    /// The first one deciding.
    sorters: Vec<Obj>,
    /// From the last row of the source to its first.
    reversed: bool,
}

impl Order {
    fn before(&self, s: &Source, a: usize, b: usize) -> bool {
        if self.sorters.is_empty() {
            return self.reversed && a > b;
        }
        self.sorters.iter().map(|o| sorters::order(o, s, a, b)).find(|x| x.is_ne()) == Some(Ordering::Less)
    }
}

/// Where a new row goes: before the first one that has to follow it. Where rows aren't in order, it is where Qt ends up.
fn search(rows: &[usize], from: usize, follows: impl Fn(usize) -> bool) -> usize {
    let (mut low, mut end) = (from, rows.len());
    while low < end {
        let mid = usize::midpoint(low, end - 1);
        if follows(rows[mid]) { end = mid } else { low = mid + 1 }
    }
    low
}

/// Merges runs, and so ends with any `before`. The order may come from a script, which `sort_by` would not forgive for
/// contradicting itself.
fn stable_sort(rows: &mut Vec<usize>, before: &dyn Fn(usize, usize) -> bool) {
    let mut width = 1;
    while width < rows.len() {
        let mut out = Vec::with_capacity(rows.len());
        for part in rows.chunks(2 * width) {
            let (a, b) = part.split_at(width.min(part.len()));
            let (mut a, mut b) = (a.iter().copied().peekable(), b.iter().copied().peekable());
            while let (Some(x), Some(y)) = (a.peek(), b.peek()) {
                let next = if before(*y, *x) { b.next() } else { a.next() };
                out.extend(next);
            }
            out.extend(a);
            out.extend(b);
        }
        *rows = out;
        width *= 2;
    }
}

impl Native for Proxy {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if slot != proxy::MODEL && slot != proxy::SOURCE {
            return Value::Undefined;
        }
        let none = || {
            let none = Obj::of(o.engine(), &EMPTY);
            none.set_parent(Some(o));
            none
        };
        Value::Object(self.source().unwrap_or_else(|| self.none.get_or_init(none).clone()))
    }

    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        if slot != proxy::MODEL && slot != proxy::SOURCE {
            return Some(v);
        }
        let new = v.as_object().filter(|m| m.as_model().is_some() && !m.is_class(&EMPTY));
        if new == self.source() {
            return None;
        }
        if self.busy.get() {
            self.follow(o, new);
            self.known.set(None);
            o.announce(proxy::SOURCE);
        } else {
            self.work(o, || {
                item_model::before(o, &Change::Reset);
                self.follow(o, new);
                self.reload(o);
                o.announce(proxy::SOURCE);
                item_model::after(o, &Change::Reset);
                self.watchers.tell(&Change::Reset);
            });
        }
        if slot == proxy::MODEL {
            o.announce(slot);
        }
        None
    }

    fn list_changed(&self, o: &Obj, slot: Slot) {
        let me = o.downgrade();
        if slot == proxy::FILTERS {
            let all = o.objects(slot);
            all.iter().for_each(filters::attached);
            self.filters.renew(&all, filter::INVALIDATE_MODEL, move |_| {
                if let Some(o) = me.upgrade() {
                    state(&o).refresh(&o);
                }
            });
            self.request(o, |p| p.refilter(o));
        } else if slot == proxy::SORTERS {
            let all = o.objects(slot);
            all.iter().for_each(sorters::attached);
            self.sorters.renew(&all, sorter::INVALIDATE_MODEL, move |_| {
                if let Some(o) = me.upgrade() {
                    state(&o).request(&o, |p| p.sort(&o));
                }
            });
            if self.sorted_by.get().0 >= 0 {
                self.request(o, |p| p.sort(o));
            }
        }
    }

    /// The filters and sorters start only now, when all of them have what they need.
    fn complete(&self, o: &Obj) {
        // A source can get its first rows without a word.
        if self.known.get() != Some(self.live()) {
            self.known.set(None);
        }
        self.refresh(o);
    }

    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
}

impl Model for Proxy {
    fn count(&self) -> usize {
        if self.source().is_some() { self.rows.borrow().len() } else { 0 }
    }

    fn columns(&self) -> usize {
        self.source().and_then(|s| Some(s.as_model()?.columns())).unwrap_or(0)
    }

    fn cell(&self, row: usize, column: usize, role: usize) -> Value {
        let row = self.rows.borrow().get(row).copied();
        let source = self.source();
        row.and_then(|r| Some(source.as_ref()?.as_model()?.cell(r, column, role))).unwrap_or_default()
    }

    fn role(&self, name: Atom) -> Option<usize> {
        self.source()?.as_model()?.role(name)
    }

    fn first_role(&self) -> usize {
        self.source().and_then(|s| Some(s.as_model()?.first_role())).unwrap_or(0)
    }

    fn set_cell(&self, row: usize, column: usize, role: usize, value: Value) -> bool {
        let row = self.rows.borrow().get(row).copied();
        let source = self.source();
        row.is_some_and(|r| {
            source.as_ref().and_then(|s| s.as_model()).is_some_and(|m| m.set_cell(r, column, role, value))
        })
    }

    fn roles(&self) -> Vec<Atom> {
        self.source().and_then(|s| Some(s.as_model()?.roles())).unwrap_or_default()
    }

    fn data(&self, row: usize, role: Atom) -> Value {
        let row = self.rows.borrow().get(row).copied();
        let source = self.source();
        row.and_then(|r| Some(source.as_ref()?.as_model()?.data(r, role))).unwrap_or_default()
    }

    fn set_data(&self, row: usize, role: Atom, value: Value) -> bool {
        let row = self.rows.borrow().get(row).copied();
        let source = self.source();
        row.is_some_and(|r| source.as_ref().and_then(|s| s.as_model()).is_some_and(|m| m.set_data(r, role, value)))
    }

    fn watch(&self, w: &Watcher) {
        self.watchers.add(w);
    }
}

pub(super) fn register(e: &crate::Engine) {
    let own: [(&str, &crate::types::Class); 1] = [("SortFilterProxyModel", &SORT_FILTER_PROXY_MODEL)];
    for types in [&own[..], filters::TYPES, sorters::TYPES] {
        e.register("QtQml.Models", &[], types);
    }
}
