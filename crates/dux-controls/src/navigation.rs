//! Ordered containers retain the selected object across moves.
use crate::{
    ResultValue,
    buttons::{TAB, b},
    control::{CONTROL, PANE, c, pane},
    done, index_at, number, register_types,
};
use dux_engine::{Atom, Ends, Engine, Error, Late, Making, Native, Obj, ObjList, SigId, Slot, Value, WeakObj, class};
use dux_quick::{
    item::{self, item as i},
    repeater as repeaters,
};
use dux_scene::Rect;
use rustc_hash::{FxHashMap, FxHashSet};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
pub fn register(e: &Engine) {
    register_types!(
        e,
        &[
            ("Container", &CONTAINER),
            ("TabBar", &TAB_BAR),
            ("SwipeView", &SWIPE),
            ("StackView", &STACK),
            ("SplitView", &SPLIT),
            ("SplitHandle", &HANDLE),
        ],
    )
}

class! {
    pub CONTAINER "Container": PANE, mod container {
        state: |_| Rc::new(Container::default());
        props {
            COUNT "count": Ty::Int, flag::READONLY | flag::FINAL;
            CURRENT "currentIndex": Ty::Int, flag::FINAL => Def::Num(-1.);
            ITEM "currentItem": Ty::Object("Item"), flag::READONLY | flag::FINAL;
            MODEL "contentModel": Ty::Var, flag::READONLY | flag::COMPUTED | flag::FINAL;
        }
        methods {
            "itemAt(int)" => |o, a| Ok(Value::object(item_at(o, a)));
            "addItem(QQuickItem*)" => |o, a| {
                insert(o, usize::MAX, a.first());
                done()
            };
            "insertItem(int,QQuickItem*)" => |o, a| {
                insert(o, index_at(a, 0).unwrap_or(usize::MAX), a.get(1));
                done()
            };
            "moveItem(int,int)" => |o, a| {
                move_item(o, a);
                done()
            };
            "removeItem(QQuickItem*)" => |o, a| {
                if let Some(m) = a.first().and_then(Value::as_object)
                    && remove(o, &m)
                {
                    m.destroy_later()
                }
                done()
            };
            "takeItem(int)" => |o, a| {
                let m = item_at(o, a);
                if let Some(m) = &m {
                    remove(o, m);
                }
                Ok(Value::object(m))
            };
            "setCurrentIndex(int)" => |o, a| {
                o.set(container::CURRENT, number(a, 0));
                done()
            };
            "incrementCurrentIndex()" => |o, _| {
                advance(o, 1);
                done()
            };
            "decrementCurrentIndex()" => |o, _| {
                advance(o, -1);
                done()
            };
        }
    }
}

class! {
    pub TAB_BAR "TabBar": CONTAINER, mod tab_bar {
        attached: TAB_ATT;
        props {
            POSITION "position": Ty::Int, flag::FINAL;
        }
        enums {
            "Position" { Header = 0, Footer = 1 }
        }
    }
}

class! {
    TAB_ATT "TabBarAttached", mod tab_att {
        state: |_| Rc::new(Tab::default());
        props {
            INDEX "index": Ty::Int, flag::READONLY => Def::Num(-1.);
            BAR "tabBar": Ty::Object("TabBar"), flag::READONLY;
            POSITION "position": Ty::Int, flag::READONLY;
        }
    }
}

class! {
    pub SWIPE "SwipeView": CONTAINER, mod swipe {
        attached: SWIPE_ATT;
        props {
            INTERACTIVE "interactive": Ty::Bool, flag::FINAL => Def::Bool(true);
            ORIENTATION "orientation": Ty::Int, flag::FINAL => Def::Num(1.);
            HORIZONTAL "horizontal": Ty::Bool, flag::READONLY | flag::FINAL => Def::Bool(true);
            VERTICAL "vertical": Ty::Bool, flag::READONLY | flag::FINAL;
        }
    }
}

class! {
    SWIPE_ATT "SwipeViewAttached", mod sw {
        props {
            INDEX "index": Ty::Int, flag::READONLY => Def::Num(-1.);
            VIEW "view": Ty::Object("SwipeView"), flag::READONLY;
            CURRENT "isCurrentItem": Ty::Bool, flag::READONLY;
            NEXT "isNextItem": Ty::Bool, flag::READONLY;
            PREVIOUS "isPreviousItem": Ty::Bool, flag::READONLY;
        }
    }
}

class! {
    pub SPLIT "SplitView": CONTAINER, mod split {
        attached: SPLIT_ATT;
        props {
            ORIENTATION "orientation": Ty::Int, flag::FINAL => Def::Num(1.);
            HANDLE "handle": Ty::Component, flag::FINAL;
            RESIZING "resizing": Ty::Bool, flag::READONLY;
        }
        methods {
            "saveState()" => |o, _| {
                Ok(o.engine().js().array(
                    &items(o)
                        .iter()
                        .map(|m| {
                            m.get(if o.num(split::ORIENTATION) == 2. { i::HEIGHT } else { i::WIDTH })
                        })
                        .collect::<Vec<_>>(),
                ))
            };
            "restoreState(QVariant)" => |o, a| {
                let Some(Value::Js(data)) = a.first() else { return Ok(false.into()) };
                if items(o).len() != o.engine().js().get(data, "length").number() as usize {
                    return Ok(false.into());
                }
                for (idx, m) in items(o).iter().enumerate() {
                    m.attached(&SPLIT_ATT).set(
                        if o.num(split::ORIENTATION) == 2. { sp::PREF_H } else { sp::PREF_W },
                        o.engine().js().get(data, &idx.to_string()),
                    );
                }
                Ok(true.into())
            };
        }
    }
}

class! {
    SPLIT_ATT "SplitViewAttached", mod sp {
        state: |_| Rc::new(SplitChild);
        props {
            MIN_W "minimumWidth": Ty::Real;
            MIN_H "minimumHeight": Ty::Real;
            PREF_W "preferredWidth": Ty::Real => Def::Num(-1.);
            PREF_H "preferredHeight": Ty::Real => Def::Num(-1.);
            MAX_W "maximumWidth": Ty::Real => Def::Num(f64::INFINITY);
            MAX_H "maximumHeight": Ty::Real => Def::Num(f64::INFINITY);
            FILL_W "fillWidth": Ty::Bool;
            FILL_H "fillHeight": Ty::Bool;
            VIEW "view": Ty::Object("SplitView"), flag::READONLY;
        }
    }
}

class! {
    HANDLE "SplitHandle", mod handle {
        kind: Kind::Abstract("SplitHandle is an attached type");
        attached: HANDLE_ATT;
    }
}

class! {
    HANDLE_ATT "SplitHandleAttached", mod handle_att {
        state: |_|Rc::new(GrabOffset::default());
        props {
            HOVERED "hovered": Ty::Bool, flag::READONLY;
            PRESSED "pressed": Ty::Bool, flag::READONLY;
        }
    }
}

#[derive(Default)]
struct Tab {
    followed: Cell<bool>,
}
impl Native for Tab {}

struct SplitChild;
impl Native for SplitChild {
    fn changed(&self, a: &Obj, _: Slot, _: &Value) {
        if let Some(o) = a.obj(sp::VIEW) {
            sync(&o)
        }
    }
}
/// Repeaters stay in contentData, while their delegates participate in selection.
/// QML can insert rows synchronously while reading currentItem.
pub(crate) fn follow_repeaters(o: &Obj) {
    use dux_quick::repeater::{REPEATER, repeater};
    let Value::List(data) = o.get(pane::DATA) else { return };
    for r in data.to_vec().into_iter().filter(|c| c.is_class(&REPEATER)) {
        if item::parent_item(&r).is_some() {
            let initial = repeaters::items(&r);
            data.edit(|v| {
                let at = v.iter().position(|c| *c == r).unwrap_or(v.len());
                v.insert_many(at, initial);
            });
        }
        if let Some(container) = o.state::<Container>() {
            container.repeaters.borrow_mut().push(r.downgrade())
        }
        let owner = o.downgrade();
        r.on(repeater::ADDED, move |r, args| {
            let (Some(o), Some(child)) = (owner.upgrade(), args.get(1).and_then(Value::as_object)) else { return };
            let container = o.state::<Container>();
            if let Some(container) = &container {
                container.hold(&o, &child)
            }
            let row = number(args, 0) as usize;
            let before = repeaters::before(r, row);
            let after = if before.is_none() || container.is_none() { repeaters::after(r, row) } else { None };
            if let Value::List(data) = o.get(pane::DATA) {
                data.edit(|v| {
                    let place = |m: &Option<Obj>| m.as_ref().and_then(|m| v.iter().rposition(|x| x == m));
                    let at = match place(&after) {
                        Some(at) => at,
                        // A Menu puts new rows last, as in Qt.
                        _ if container.is_none() => v.len(),
                        _ => place(&before).map(|at| at + 1).or_else(|| place(&Some(r.clone()))).unwrap_or(v.len()),
                    };
                    v.insert(at, child);
                });
                o.list_changed(pane::DATA);
            }
        });
        if o.state::<Container>().is_some() {
            let owner = o.downgrade();
            repeaters::on_moved(&r, move |r, moved| {
                let Some(o) = owner.upgrade() else { return };
                let Value::List(data) = o.get(pane::DATA) else { return };
                let is_done = data.edit(|v| repeaters::with_rows(r, |rows| follow_move(v, rows, moved)));
                if is_done == Some(true) {
                    return o.list_changed(pane::DATA);
                }
                let rows = repeaters::items(r);
                let ids: FxHashSet<u64> = rows.iter().map(Obj::id).collect();
                data.edit(|v| {
                    let places: Vec<_> = (0..v.len()).filter(|at| ids.contains(&v[*at].id())).collect();
                    // All are there, unless a script took some out.
                    if places.len() == rows.len() {
                        places.into_iter().zip(rows).for_each(|(at, m)| v[at] = m)
                    }
                });
                o.list_changed(pane::DATA)
            });
        }
        let owner = o.downgrade();
        r.on(repeater::REMOVED, move |_, args| {
            let (Some(o), Some(child)) = (owner.upgrade(), args.get(1).and_then(Value::as_object)) else { return };
            if let Some(container) = o.state::<Container>() {
                container.forget(&child)
            }
            if let Value::List(data) = o.get(pane::DATA) {
                let _gone = data.edit(|v| find(v, &child).map(|at| v.remove(at)));
                o.list_changed(pane::DATA);
            }
        });
    }
}
/// Moves the same rows in the list, if they are all together there in the order they had. `rows` have the new one.
fn follow_move(all: &mut [Obj], rows: &[Option<Obj>], repeaters::Moved { from, to, count }: repeaters::Moved) -> bool {
    let (first, end) = (from.min(to), from.max(to) + count);
    let Some(rows) = rows.get(first..end) else { return false };
    // What was first among them is where this many have come before it.
    let shift = if from < to { rows.len() - count } else { count };
    let old = || rows[shift..].iter().chain(&rows[..shift]);
    let Some(Some(top)) = old().next() else { return false };
    let Some(at) = all.iter().position(|m| m == top) else { return false };
    let Some(there) = all.get_mut(at..at + rows.len()) else { return false };
    let are_same = there.iter().zip(old()).all(|(m, row)| row.as_ref() == Some(m));
    if are_same {
        there.rotate_right(shift)
    }
    are_same
}
/// A popup that is declared in a container is none of its items, but a menu has its submenus.
fn counts(o: &Obj, m: &Obj) -> bool {
    item::is_item(m)
        && !m.is_class(&dux_quick::repeater::REPEATER)
        && (!m.is_class(&crate::popup::POPUP) || o.is_class(&crate::popup::MENU))
}
/// Where the item of that number is in the list, or its end.
fn place_of(o: &Obj, all: &[Obj], index: usize) -> usize {
    if index >= all.len() {
        return all.len();
    }
    all.iter().enumerate().filter(|(_, m)| counts(o, m)).nth(index).map_or(all.len(), |(at, _)| at)
}
/// Lists are compared that many at a time: most are as they were, and a block takes no branch for each.
const BLOCK: usize = 64;
fn find(all: &[Obj], m: &Obj) -> Option<usize> {
    let has = |block: &[Obj]| block.iter().fold(false, |so_far, x| so_far | (x == m));
    let (at, block) = all.chunks(BLOCK).enumerate().find(|(_, block)| has(block))?;
    Some(at * BLOCK + block.iter().position(|x| x == m)?)
}
pub(crate) fn items(o: &Obj) -> Vec<Obj> {
    with_items(o, <[Obj]>::to_vec)
}
fn with_items<R>(o: &Obj, f: impl FnOnce(&[Obj]) -> R) -> R {
    let state = o.state::<Container>().expect("a container has its state");
    state.look(o);
    let shown = state.shown.borrow();
    f(&shown)
}
fn item_at(o: &Obj, a: &[Value]) -> Option<Obj> {
    let at = index_at(a, 0)?;
    with_items(o, |all| all.get(at).cloned())
}
/// The `contentChildren` of a container.
pub(crate) static CHILDREN: Late = Late {
    count: Some(|o| with_items(o, <[Obj]>::len)),
    at: |o, i| with_items(o, |all| all.get(i).cloned()),
    ready: None,
    all: items,
};
pub(crate) fn advance(o: &Obj, d: i32) {
    let next = o.num(container::CURRENT) as i32 + d;
    if next >= 0 && next < o.num(container::COUNT) as i32 {
        o.set(container::CURRENT, next)
    }
}
pub(crate) fn insert(o: &Obj, to: usize, m: Option<&Value>) {
    if let Some(m) = m.and_then(Value::as_object).filter(item::is_item)
        && let Value::List(l) = o.get(pane::DATA)
    {
        let is_new = o.state::<Container>().is_some_and(|state| !state.has(&l, &m));
        l.edit(|v| {
            if let Some(at) = if is_new { None } else { find(v, &m) } {
                v.remove(at);
            }
            v.insert(place_of(o, v, to), m.clone())
        });
        if let Some(state) = o.state::<Container>() {
            state.hold(o, &m)
        }
        show(o, &m);
        o.list_changed(pane::DATA)
    }
}
/// Whether it was there.
pub(crate) fn remove(o: &Obj, m: &Obj) -> bool {
    let Value::List(l) = o.get(pane::DATA) else { return false };
    if l.edit(|v| find(v, m).map(|at| v.remove(at))).is_none() {
        return false;
    }
    if let Some(state) = o.state::<Container>() {
        state.forget(m)
    }
    let_go(m);
    o.list_changed(pane::DATA);
    true
}
fn let_go(m: &Obj) {
    if item::is_item(m) {
        item::set_parent_item(m, None)
    }
    if let Some(tab) = m.attached_if(&TAB_ATT) {
        tab.set_together(&[(tab_att::INDEX, (-1).into()), (tab_att::BAR, Value::Null)])
    }
}
/// What a script puts at the end of `contentData` or `contentChildren`.
fn add(o: &Obj, m: &Obj) {
    if item::is_item(m) {
        insert(o, usize::MAX, Some(&m.clone().into()))
    } else if let Value::List(l) = o.get(pane::DATA) {
        l.push(m.clone());
        o.list_changed(pane::DATA)
    }
}
/// To the end when there is no such place.
pub(crate) fn move_item(o: &Obj, a: &[Value]) {
    let Some(from) = index_at(a, 0) else { return };
    let to = index_at(a, 1).unwrap_or(usize::MAX);
    let Value::List(l) = o.get(pane::DATA) else { return };
    let is_there = l.edit(|v| {
        let at = place_of(o, v, from);
        let m = (at < v.len()).then(|| v.remove(at));
        m.map(|m| v.insert(place_of(o, v, to), m)).is_some()
    });
    if !is_there {
        return;
    }
    o.list_changed(pane::DATA)
}
#[derive(Default)]
struct Container {
    /// It is being arranged.
    busy: Cell<bool>,
    /// The `currentIndex` that this gives it.
    index: Cell<i32>,
    /// How often it was. One that a handler causes is done at once, and the one around it has nothing left to do.
    turn: Cell<u32>,
    handles: RefCell<Vec<Obj>>,
    repeaters: RefCell<Vec<WeakObj>>,
    /// Those that [`show`] gives their parent.
    arriving: RefCell<Vec<Obj>>,
    /// What was declared is in its place.
    ready: Cell<bool>,
    /// The number of its watcher on the content item, and how many children that had last.
    watch: Cell<u64>,
    children: Cell<usize>,
    /// The watchers on its items, by the numbers of these.
    held: RefCell<FxHashMap<u64, u64>>,
    /// Its items as of the last look at the list, and the first place where they are others than when it was arranged.
    shown: RefCell<Vec<Obj>>,
    other: Cell<Option<usize>>,
    /// It was arranged once.
    arranged: Cell<bool>,
    /// The `contentModel`, from when someone asks for it.
    model: RefCell<Option<ObjList>>,
    /// What the pages of a view were last arranged for.
    pages: Cell<Option<Pages>>,
}
#[derive(Clone, Copy, PartialEq)]
struct Pages {
    index: i32,
    width: f64,
    height: f64,
    spacing: f64,
    vertical: bool,
}
impl Container {
    /// Brings `shown` up to date. Most changes are of one item among many, so only those that differ are looked into.
    fn look(&self, o: &Obj) {
        let Value::List(data) = o.get(pane::DATA) else { return };
        let _gone = data.look(|data| {
            let mut shown = self.shown.borrow_mut();
            type Block = [Obj; BLOCK];
            let are_same = |(a, b): (&Block, &Block)| a.iter().zip(b).fold(true, |so_far, (a, b)| so_far & (a == b));
            let blocks = data.as_chunks().0.iter().zip(shown.as_chunks().0);
            let mut from = blocks.take_while(|pair| are_same(*pair)).count() * BLOCK;
            let mut first = from;
            while from < data.len() {
                if shown.get(first) == Some(&data[from]) {
                    first += 1
                } else if counts(o, &data[from]) {
                    break;
                }
                from += 1
            }
            if from == data.len() && first == shown.len() {
                return Vec::new();
            }
            let (mut to, mut end) = (data.len(), shown.len());
            while to > from {
                if end > first && shown[end - 1] == data[to - 1] {
                    end -= 1
                } else if counts(o, &data[to - 1]) {
                    break;
                }
                to -= 1
            }
            self.other.set(Some(self.other.get().map_or(first, |at| at.min(first))));
            shown.splice(first..end, data[from..to].iter().filter(|m| counts(o, m)).cloned()).collect::<Vec<Obj>>()
        });
    }
    /// An item that ends or is left without a parent is no longer one of its items. One that another item takes stays,
    /// as in Qt.
    fn hold(&self, o: &Obj, m: &Obj) {
        // A popup has such a parent only while it is open.
        if !item::is_laid_out(m) || self.held.borrow().contains_key(&m.id()) {
            return;
        }
        let weak = o.downgrade();
        let id = item::watch(m, move |m, change| {
            let left = match change {
                item::Change::Destroyed => true,
                item::Change::Parent => item::parent_item(m).is_none(),
                _ => false,
            };
            if left && let Some(o) = weak.upgrade().filter(|o| !o.is_ending()) {
                remove(&o, m);
            }
        });
        self.held.borrow_mut().insert(m.id(), id);
    }
    /// Whether that is one of its items. Once it is complete, it holds all but the popups and Repeaters.
    fn has(&self, data: &ObjList, m: &Obj) -> bool {
        if self.ready.get() && item::is_laid_out(m) && !m.is_class(&dux_quick::repeater::REPEATER) {
            return self.held.borrow().contains_key(&m.id());
        }
        data.view(|v| find(v, m).is_some())
    }
    fn forget(&self, m: &Obj) {
        let id = self.held.borrow_mut().remove(&m.id());
        if let Some(id) = id {
            item::unwatch(m, id)
        }
    }
    /// An item that gets the content item as its parent joins too. What the content item had before doesn't, nor what a
    /// Repeater makes, and a view has children of its own, like its bars.
    fn follow(&self, o: &Obj, old: &Value) {
        let id = self.watch.take();
        if id != 0
            && let Value::Object(old) = old
        {
            item::unwatch(old, id)
        }
        let Some(content) = o.obj(c::CONTENT).filter(|c| !c.is_class(&dux_quick::flickable::FLICKABLE)) else { return };
        self.children.set(children(&content).len());
        let weak = o.downgrade();
        self.watch.set(item::watch(&content, move |content, change| {
            if matches!(change, item::Change::Children)
                && let Some(o) = weak.upgrade().filter(|o| !o.is_ending())
            {
                o.state::<Self>().expect("it has its state").join(&o, content)
            }
        }));
    }
    /// Takes in the children that came last.
    fn join(&self, o: &Obj, content: &Obj) {
        let all = children(content);
        for at in self.children.replace(all.len())..all.len() {
            let Some(m) = all.get(at).filter(|m| !self.arriving.borrow().contains(m) && !self.is_made(m)) else {
                continue;
            };
            let Value::List(data) = o.get(pane::DATA) else { return };
            if !self.has(&data, &m) {
                self.hold(o, &m);
                data.push(m);
                o.list_changed(pane::DATA)
            }
        }
    }
    fn is_made(&self, m: &Obj) -> bool {
        use dux_quick::repeater::{REPEATER, shows};
        m.is_class(&REPEATER)
            || m.parent().is_some_and(|p| p.is_class(&REPEATER))
            || self.repeaters.borrow().iter().filter_map(WeakObj::upgrade).any(|r| shows(&r, m))
    }
}
fn children(content: &Obj) -> ObjList {
    let Value::List(all) = content.get(i::CHILDREN) else { unreachable!("an item has children") };
    all
}
impl Native for Container {
    fn begin(&self, o: &Obj) {
        if o.is_class(&SWIPE) {
            scene::set_input(o, &SwipeInput);
            scene::set_buttons(o, u32::from(o.state::<crate::Styled>().is_some()))
        }
    }
    fn complete(&self, o: &Obj) {
        // One that a declared array has twice counts once, as in Qt.
        if let Value::List(data) = o.get(pane::DATA)
            && data.len() > 1
        {
            let mut known = FxHashSet::default();
            data.edit(|v| v.retain(|m| known.insert(m.id())))
        }
        follow_repeaters(o);
        items(o).iter().for_each(|m| self.hold(o, m));
        run(o, false);
        self.ready.set(true);
        self.follow(o, &Value::Undefined)
    }
    /// It can be among its own items.
    fn destroyed(&self, _: &Obj) {
        self.shown.take();
        self.model.take();
    }
    fn ends(&self, s: Slot) -> Option<&'static Ends> {
        let open = matches!(s, pane::DATA | pane::CHILDREN);
        open.then_some(&Ends::Open { add, take: |o, m| _ = remove(o, m) })
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s != container::MODEL || !self.arranged.get() {
            return Value::Undefined;
        }
        let model = self.model.borrow().clone();
        let model = model.unwrap_or_else(|| {
            let all = ObjList::detached(items(o));
            self.model.replace(Some(all.clone()));
            all
        });
        Value::List(model)
    }
    /// An array that is assigned adds to the items, as in Qt.
    fn list_cleared(&self, o: &Obj, s: Slot, before: &[Obj]) {
        if s == pane::DATA
            && o.is_complete()
            && let Value::List(data) = o.get(s)
        {
            data.edit(|v| v.extend(before.iter().filter(|m| item::is_item(m)).cloned()))
        }
        if s == pane::CHILDREN
            && o.is_complete()
            && let Value::List(data) = o.get(pane::DATA)
        {
            let gone = items(o);
            gone.iter().for_each(|m| self.forget(m));
            data.edit(|v| v.retain(|m| !counts(o, m)));
            o.list_changed(pane::DATA);
            // Unless a handler put it back.
            gone.iter().filter(|m| !self.held.borrow().contains_key(&m.id())).for_each(let_go)
        }
    }
    fn append(&self, o: &Obj, s: Slot, m: &Obj) -> bool {
        if s == pane::CHILDREN && (self.ready.get() || self.busy.get()) {
            add(o, m);
            return true;
        }
        if s != pane::DATA || !o.is_complete() || !item::is_item(m) {
            return false;
        }
        let Value::List(data) = o.get(s) else { return false };
        if self.has(&data, m) {
            return true;
        }
        data.push(m.clone());
        self.hold(o, m);
        show(o, m);
        true
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        if s == c::CONTENT && self.ready.get() {
            self.follow(o, old)
        }
        // The rows of a Repeater come last. Without them `currentIndex` would be too large.
        if s == container::CURRENT {
            // Also when a handler picks another one while it is being arranged.
            if if self.busy.get() { o.num(s) as i32 != self.index.get() } else { self.ready.get() } {
                run(o, false)
            }
        } else if self.ready.get()
            && matches!(s, c::AVAILABLE_W | c::AVAILABLE_H | c::SPACING | swipe::ORIENTATION | split::ORIENTATION)
        {
            sync(o)
        }
    }
    fn list_changed(&self, o: &Obj, s: Slot) {
        if s == pane::DATA && (self.ready.get() || self.busy.get()) {
            run(o, true)
        }
    }
}
/// Gives an item the content item as its parent, for who also puts it into the list.
pub(crate) fn show(o: &Obj, m: &Obj) {
    let arriving = &o.state::<Container>().expect("a container has its state").arriving;
    arriving.borrow_mut().push(m.clone());
    item::set_parent_item(m, o.obj(c::CONTENT).as_ref());
    let _shown = arriving.borrow_mut().pop();
}
fn sync(o: &Obj) {
    if !o.state::<Container>().unwrap().busy.get() {
        run(o, true)
    }
}
/// Also while it is being arranged. `keep`: the current item stays it, wherever it is now, and when it is gone the one
/// before it is next.
fn run(o: &Obj, keep: bool) {
    let busy = &o.state::<Container>().unwrap().busy;
    let was = busy.replace(true);
    // Only these take their size from all their items.
    if o.is_class(&TAB_BAR) || o.is_class(&crate::popup::BAR) || o.is_class(&crate::popup::BOX) {
        crate::control::refresh(o);
    }
    let size = || (o.num(c::AVAILABLE_W), o.num(c::AVAILABLE_H));
    let first = size();
    let mut is_other = arrange(o, keep);
    // Text in a page can need more height once it has its width. Once more is enough, and a size that follows itself ends.
    if size() != first && !o.is_destroyed() {
        is_other |= arrange(o, true)
    }
    busy.set(was);
    if is_other && !o.is_destroyed() {
        o.announce(pane::CHILDREN)
    }
}
/// Whether it has other items than before.
fn arrange(o: &Obj, keep: bool) -> bool {
    let state = o.state::<Container>().unwrap();
    let now = state.turn.get().wrapping_add(1);
    state.turn.set(now);
    let is_over = || state.turn.get() != now || o.is_destroyed();
    let mut index = o.num(container::CURRENT) as i32;
    let before = o.obj(container::ITEM);
    let count = with_items(o, |all| {
        if keep
            && let Some(before) = &before
            && all.get(index as usize) != Some(before)
        {
            index = find(all, before).map_or_else(|| (index - 1).max(0), |at| at as i32)
        }
        all.len()
    });
    if count == 0 {
        index = -1
    } else if index < 0 && o.num(container::COUNT) == 0. {
        index = 0
    } else if index >= count as i32 {
        index = count as i32 - 1
    }
    // Nothing ran since that look.
    let current = state.shown.borrow().get(index as usize).cloned();
    state.index.set(index);
    o.set_together(&[
        (container::COUNT, count.into()),
        (container::CURRENT, index.into()),
        (container::ITEM, Value::object(current.clone())),
    ]);
    if is_over() {
        return false;
    }
    if o.is_class(&SWIPE) && before != current {
        crate::control::refresh(o);
        if is_over() {
            return false;
        }
    }
    // One that a handler arranges meanwhile finds neither, and does all of it.
    let (other, pages) = (state.other.take(), state.pages.take());
    let is_first = !state.arranged.replace(true);
    let is_other = if is_first {
        // As in Qt, nobody hears of those that were declared, unless a binding saw others.
        crate::control::take_early(o).is_some_and(|early| with_items(o, |all| early != all))
    } else {
        other.is_some()
    };
    if is_other || is_first {
        let _before = state.model.take();
        o.announce(container::MODEL)
    }
    // The others have nothing to do with each of their items.
    if !o.is_class(&SPLIT) && !o.is_class(&TAB_BAR) && !o.is_class(&SWIPE) {
        return is_other;
    }
    let all = items(o);
    let w = o.num(c::AVAILABLE_W);
    let h = o.num(c::AVAILABLE_H);
    let spacing = o.num(c::SPACING);
    if o.is_class(&SPLIT) && !is_over() {
        split_items(o, &all, w, h, &is_over)
    }
    if o.is_class(&SWIPE) {
        let vertical = o.num(swipe::ORIENTATION) == 2.;
        o.set(swipe::VERTICAL, vertical);
        o.set(swipe::HORIZONTAL, !vertical)
    }
    // A page that stays where it was needs nothing.
    let now_pages =
        o.is_class(&SWIPE).then(|| Pages { index, width: w, height: h, spacing, vertical: o.flag(swipe::VERTICAL) });
    let first = if now_pages.is_some() && now_pages == pages { other.unwrap_or(count) } else { 0 };
    for (idx, m) in all.iter().enumerate().skip(first) {
        if is_over() {
            return is_other;
        }
        let selected = idx as i32 == index;
        if o.is_class(&TAB_BAR) && m.is_class(&TAB) {
            let a = m.attached(&TAB_ATT);
            a.set(tab_att::BAR, o.clone());
            if !a.state::<Tab>().unwrap().followed.replace(true) {
                m.on(SigId::changed(b::CHECKED), |m, _| {
                    if m.flag(b::CHECKED)
                        && let Some(a) = m.attached_if(&TAB_ATT)
                        && let Some(o) = a.obj(tab_att::BAR)
                    {
                        o.set(container::CURRENT, a.num(tab_att::INDEX))
                    }
                });
            }
            a.set(tab_att::INDEX, idx);
            a.set(tab_att::POSITION, o.num(tab_bar::POSITION));
            m.set(b::CHECKED, selected);
            let width = (w - spacing * (count - 1) as f64) / count as f64;
            item::set_geometry(m, Rect::new(idx as f64 * (width + spacing), 0., width, h));
        } else if o.is_class(&SWIPE) {
            let a = m.attached(&SWIPE_ATT);
            let delta = idx as i32 - index;
            a.set_together(&[
                (sw::INDEX, idx.into()),
                (sw::VIEW, o.clone().into()),
                (sw::CURRENT, selected.into()),
                (sw::NEXT, (delta == 1).into()),
                (sw::PREVIOUS, (delta == -1).into()),
            ]);
            let (x, y) = if o.flag(swipe::VERTICAL) {
                (0., (h + spacing) * delta as f64)
            } else {
                ((w + spacing) * delta as f64, 0.)
            };
            item::set_geometry(m, Rect::new(x, y, w, h))
        }
    }
    if !is_over() {
        state.pages.set(now_pages)
    }
    is_other
}
fn split_items(o: &Obj, all: &[Obj], w: f64, h: f64, is_over: &dyn Fn() -> bool) {
    let vertical = o.num(split::ORIENTATION) == 2.;
    let axis = usize::from(vertical);
    let mut parts = Vec::new();
    let mut fill = None;
    let mut space = if vertical { h } else { w };
    for m in all.iter().filter(|m| item::wants_visible(m)) {
        let a = m.attached(&SPLIT_ATT);
        a.set(sp::VIEW, o.clone());
        let pref = a.num(sp::PREF_W + axis);
        let min = a.num(sp::MIN_W + axis);
        // A NaN constraint stays readable on the attached object, but gives no lower bound.
        let min = if min.is_nan() { 0. } else { min };
        let max = a.num(sp::MAX_W + axis).max(min);
        let len = if pref < 0. { m.num(i::IMPLICIT_WIDTH + axis) } else { pref }.clamp(min, max);
        if a.flag(sp::FILL_W + axis) && fill.is_none() {
            fill = Some(parts.len())
        }
        space -= len;
        parts.push((m, len, min, max))
    }
    let fill = fill.unwrap_or(parts.len().saturating_sub(1));
    let kept = &o.state::<Container>().unwrap().handles;
    let required = parts.len().saturating_sub(1);
    while kept.borrow().len() > required {
        let more = kept.borrow_mut().pop();
        more.iter().for_each(Obj::destroy_later)
    }
    while kept.borrow().len() < required {
        let handle = if let Some(c) = o.obj(split::HANDLE) {
            let result = dux_engine::builtin::recipe(&c)
                .and_then(|recipe| Making::start(o.engine(), &recipe, Some(o), None, None))
                .and_then(Making::finish);
            match result {
                Ok(h) if item::is_item(&h) => h,
                Ok(_) => {
                    o.warn("SplitView handle must be an Item");
                    break;
                }
                Err(e) => {
                    o.warn(&e.to_string());
                    break;
                }
            }
        } else {
            let h = crate::child(o, &dux_quick::rectangle::RECTANGLE);
            item::set_implicit_size(&h, 6., 6.);
            h
        };
        show(o, &handle);
        scene::set_input(&handle, &Resize);
        scene::set_buttons(&handle, 1);
        scene::set_hovers(&handle, true);
        kept.borrow_mut().push(handle);
        if is_over() {
            return;
        }
    }
    let handles = kept.borrow().clone();
    for h in &handles {
        space -= h.num(i::IMPLICIT_WIDTH + axis)
    }
    let mut pos = 0.;
    for (idx, (m, len, min, max)) in parts.into_iter().enumerate() {
        if is_over() {
            return;
        }
        let size = if idx == fill { (len + space).clamp(min, max) } else { len };
        item::set_geometry(m, if vertical { Rect::new(0., pos, w, size) } else { Rect::new(pos, 0., size, h) });
        pos += size;
        if let Some(handle) = handles.get(idx) {
            let size = handle.num(i::IMPLICIT_WIDTH + axis);
            item::set_geometry(
                handle,
                if vertical { Rect::new(0., pos, w, size) } else { Rect::new(pos, 0., size, h) },
            );
            pos += size
        }
    }
}

class! {
    pub STACK "StackView": CONTROL, mod stack {
        state: |_| Rc::new(Stack::default());
        attached: STACK_ATT;
        props {
            INITIAL "initialItem": Ty::Var, flag::FINAL;
            CURRENT "currentItem": Ty::Object("Item"), flag::READONLY | flag::FINAL;
            DEPTH "depth": Ty::Int, flag::READONLY | flag::FINAL;
            BUSY "busy": Ty::Bool, flag::READONLY | flag::FINAL;
            EMPTY "empty": Ty::Bool, flag::READONLY | flag::FINAL => Def::Bool(true);
            PUSH_IN "pushEnter": Ty::Object(""), flag::FINAL;
            PUSH_OUT "pushExit": Ty::Object(""), flag::FINAL;
            POP_IN "popEnter": Ty::Object(""), flag::FINAL;
            POP_OUT "popExit": Ty::Object(""), flag::FINAL;
            REPLACE_IN "replaceEnter": Ty::Object(""), flag::FINAL;
            REPLACE_OUT "replaceExit": Ty::Object(""), flag::FINAL;
        }
        methods {
            "get(int)(int,QQuickStackView::LoadBehavior)" => |o, a| Ok(Value::object(index_at(a, 0).and_then(|n| pages(o).get(n).cloned())));
            "push" => |o, a| push(o, a, false);
            "pushItem(QUrl)(QUrl,QVariantMap)(QUrl,QVariantMap,QQuickStackView::Operation)(QQmlComponent*)(QQmlComponent*,QVariantMap)(QQmlComponent*,QVariantMap,QQuickStackView::Operation)(QQuickItem*)(QQuickItem*,QVariantMap)(QQuickItem*,QVariantMap,QQuickStackView::Operation)" => |o, a| push(o, a, false);
            "pushItems(QList<QQuickStackViewArg>)(QList<QQuickStackViewArg>,QQuickStackView::Operation)" => |o, a| push(o, a, false);
            "replace" => |o, a| push(o, a, true);
            "replaceCurrentItem(QUrl)(QUrl,QVariantMap)(QUrl,QVariantMap,QQuickStackView::Operation)(QQmlComponent*)(QQmlComponent*,QVariantMap)(QQmlComponent*,QVariantMap,QQuickStackView::Operation)(QQuickItem*)(QQuickItem*,QVariantMap)(QQuickItem*,QVariantMap,QQuickStackView::Operation)(QList<QQuickStackViewArg>)(QList<QQuickStackViewArg>,QQuickStackView::Operation)" => |o, a| push(o, a, true);
            "pop" => |o, a| pop(o, a);
            "popCurrentItem()(QQuickStackView::Operation)" => |o, a| {
                let mut all = pages(o);
                let Some(last) = all.pop() else {
                    o.warn("pop: no items to pop");
                    return Ok(Value::Null);
                };
                set_pages(o, all, operation(a, 3).unwrap_or(3));
                Ok(last.into())
            };
            "popToItem(QQuickItem*)(QQuickItem*,QQuickStackView::Operation)" => |o, a| {
                if a.first().and_then(Value::as_object).is_none() {
                    o.warn("pop: item cannot be null");
                    return Ok(Value::Null);
                }
                pop(o, a)
            };
            "popToIndex(int)(int,QQuickStackView::Operation)" => |o, a| {
                let all = pages(o);
                let Some(target) = index_at(a, 0).and_then(|n| all.get(n)) else {
                    o.warn(&format!("popToIndex: index {} is out of bounds ({} item(s))", number(a, 0), all.len()));
                    return Ok(Value::Null);
                };
                pop(o, &[&[target.clone().into()], a.get(1..).unwrap_or_default()].concat())
            };
            "clear()(QQuickStackView::Operation)" => |o, a| {
                set_pages(o, vec![], operation(a, 3).unwrap_or(0));
                done()
            };
            "find(QJSValue)(QJSValue,QQuickStackView::LoadBehavior)" => |o, a| {
                if let Some(f) = a.first() {
                    for (index, m) in pages(o).iter().enumerate().rev() {
                        if o.engine()
                            .call(f, &Value::Undefined, &[m.clone().into(), index.into()])?
                            .same(&true.into())
                        {
                            return Ok(m.clone().into());
                        }
                    }
                }
                Ok(Value::Null)
            };
        }
        enums {
            "Operation" { Transition = -1, Immediate = 0, PushTransition = 1, ReplaceTransition = 2, PopTransition = 3 }
            "LoadBehavior" { DontLoad = 0, ForceLoad = 1 }
            "Status" { Inactive = 0, Deactivating = 1, Activating = 2, Active = 3 }
        }
    }
}

class! {
    STACK_ATT "StackViewAttached", mod page {
        props {
            INDEX "index": Ty::Int, flag::READONLY => Def::Num(-1.);
            VIEW "view": Ty::Object("StackView"), flag::READONLY;
            STATUS "status": Ty::Int, flag::READONLY;
            VISIBLE "visible": Ty::Bool, flag::RESET;
        }
        signals {
            ACTIVATING "activating";
            ACTIVATED "activated";
            DEACTIVATING "deactivating";
            DEACTIVATED "deactivated";
            REMOVED "removed";
        }
    }
}

#[derive(Default)]
struct Stack {
    items: RefCell<Vec<Obj>>,
    running: RefCell<FxHashSet<u64>>,
}
fn pages(o: &Obj) -> Vec<Obj> {
    o.state::<Stack>().unwrap().items.borrow().clone()
}
impl Native for Stack {
    fn complete(&self, o: &Obj) {
        let initial = o.get(stack::INITIAL);
        if !matches!(initial, Value::Null | Value::Undefined)
            && let Err(e) = push(o, &[initial], false)
        {
            o.warn(&e.to_string())
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(s, c::AVAILABLE_W | c::AVAILABLE_H) {
            for m in pages(o) {
                resize(o, &m)
            }
        }
    }
}

class! {
    SIZE "StackSizing", mod sizing {
        props {
            WIDTH "hasWidth": Ty::Bool;
            HEIGHT "hasHeight": Ty::Bool;
            OWNED "owned": Ty::Bool;
            ORIGINAL "originalParent": Ty::Object("Item");
        }
    }
}

fn resize(o: &Obj, m: &Obj) {
    let a = m.attached(&SIZE);
    if !a.flag(sizing::WIDTH) {
        m.set(i::WIDTH, o.num(c::AVAILABLE_W))
    }
    if !a.flag(sizing::HEIGHT) {
        m.set(i::HEIGHT, o.num(c::AVAILABLE_H))
    }
}
fn set_pages(o: &Obj, new: Vec<Obj>, operation: i32) {
    let state = o.state::<Stack>().unwrap();
    let old = state.items.replace(new.clone());
    let prev = old.last();
    let current = new.last();
    let transitions = match operation {
        1 => Some((stack::PUSH_IN, stack::PUSH_OUT)),
        2 => Some((stack::REPLACE_IN, stack::REPLACE_OUT)),
        3 => Some((stack::POP_IN, stack::POP_OUT)),
        _ => None,
    };
    let entering = transitions.and_then(|s| o.obj(s.0));
    let leaving = transitions.and_then(|s| o.obj(s.1));
    let mut jobs = Vec::new();
    o.set_together(&[(stack::DEPTH, new.len().into()), (stack::EMPTY, new.is_empty().into())]);
    for (idx, m) in new.iter().enumerate() {
        let a = m.attached(&STACK_ATT);
        if !old.contains(m) {
            let s = m.attached(&SIZE);
            // A caller can park its own page in the stack before pushing it. It
            // still belongs there while off-stack, including during onRemoved.
            if !s.flag(sizing::OWNED) {
                s.set(sizing::ORIGINAL, Value::object(item::parent_item(m)));
            }
            s.set(sizing::WIDTH, item::has_width(m));
            s.set(sizing::HEIGHT, item::has_height(m))
        }
        item::set_parent_item(m, Some(o));
        resize(o, m);
        a.set(page::INDEX, idx);
        a.set(page::VIEW, o.clone());
        let active = Some(m) == current;
        if active || Some(m) != prev {
            m.set(i::VISIBLE, active);
            a.set(page::VISIBLE, active)
        }
        if active && prev != current {
            a.set(page::STATUS, 2);
            a.emit(page::ACTIVATING, &[]);
            jobs.push((m.clone(), entering.clone(), true, false))
        }
    }
    if let Some(m) = current.filter(|_| prev != current) {
        m.set(i::FOCUS, true);
    }
    o.set(stack::CURRENT, Value::object(current.cloned()));
    if prev != current
        && let Some(m) = prev
    {
        let a = m.attached(&STACK_ATT);
        a.set(page::STATUS, 1);
        a.emit(page::DEACTIVATING, &[]);
        jobs.push((m.clone(), leaving, false, !new.contains(m)))
    }
    for m in old.iter().filter(|m| Some(*m) != prev && !new.contains(m)) {
        detach(m)
    }
    for (m, transition, active, remove) in jobs {
        let a = m.attached(&STACK_ATT);
        dux_quick::view_transition::cancel(&m);
        let removed = state.running.borrow_mut().remove(&m.id());
        if removed {
            let busy = !state.running.borrow().is_empty();
            set_busy(o, busy)
        }
        let weak = o.downgrade();
        let page = m.downgrade();
        let id = m.id();
        let finished = move || {
            let Some(o) = weak.upgrade() else { return };
            if let Some(m) = page.upgrade() {
                let a = m.attached(&STACK_ATT);
                a.set(page::STATUS, if active { 3 } else { 0 });
                a.emit(if active { page::ACTIVATED } else { page::DEACTIVATED }, &[]);
                if !active && o.obj(stack::CURRENT).as_ref() != Some(&m) {
                    m.set(i::VISIBLE, false);
                    a.set(page::VISIBLE, false);
                    if remove && !pages(&o).contains(&m) {
                        detach(&m)
                    }
                }
            }
            let state = o.state::<Stack>().unwrap();
            state.running.borrow_mut().remove(&id);
            let busy = !state.running.borrow().is_empty();
            set_busy(&o, busy)
        };
        if let Some(t) = transition {
            let destination = dux_scene::Point::new(m.num(i::X), m.num(i::Y));
            dux_quick::view_transition::run(&t, &m, a.num(page::INDEX) as i32, destination, &[], finished);
            if dux_quick::view_transition::active(&m) {
                state.running.borrow_mut().insert(id);
                set_busy(o, true)
            }
        } else {
            finished()
        }
    }
}
/// The pages hear nothing of the mouse while they change.
fn set_busy(o: &Obj, busy: bool) {
    dux_quick::scene::set_shut(o, busy);
    o.set(stack::BUSY, busy)
}

fn detach(m: &Obj) {
    let a = m.attached(&STACK_ATT);
    a.set(page::INDEX, -1);
    a.set(page::VIEW, Value::Null);
    a.set(page::VISIBLE, false);
    m.set(i::VISIBLE, false);
    let sizing = m.attached(&SIZE);
    let parent = sizing.obj(sizing::ORIGINAL);
    sizing.set(sizing::ORIGINAL, Value::Null);
    item::set_parent_item(m, parent.as_ref());
    a.emit(page::REMOVED, &[]);
    if m.attached(&SIZE).flag(sizing::OWNED) {
        m.destroy_later()
    }
}
/// The one asked for at the end of the arguments. `StackView.Transition` stands for the method's `own`.
fn operation(a: &[Value], own: i32) -> Option<i32> {
    let asked = a.last().and_then(Value::as_number)? as i32;
    Some(if asked == -1 { own } else { asked })
}
fn pop(o: &Obj, a: &[Value]) -> ResultValue {
    let mut all = pages(o);
    let old = all.last().cloned();
    let keep = match a.first() {
        Some(Value::Null) => 1,
        Some(Value::Object(m)) => all.iter().position(|x| x == m).map_or(all.len(), |n| n + 1),
        _ => all.len().saturating_sub(1).max(1),
    };
    if keep >= all.len() {
        return Ok(Value::Null);
    }
    all.truncate(keep);
    set_pages(o, all, operation(a, 3).unwrap_or(3));
    Ok(Value::object(old))
}
fn push(o: &Obj, args: &[Value], replace: bool) -> ResultValue {
    let mut all = pages(o);
    let own = if replace { 2 } else { 1 };
    let operation = operation(args, own).unwrap_or(if all.is_empty() { 0 } else { own });
    let js = o.engine().js();
    let mut values = Vec::new();
    for arg in args {
        match arg {
            Value::Js(v) if js.is_array(v) => {
                for j in 0..js.get(v, "length").number() as usize {
                    values.push(js.get(v, &j.to_string()))
                }
            }
            Value::Array(v) => values.extend(v.iter().cloned()),
            Value::Number(_) => {}
            _ => values.push(arg.clone()),
        }
    }
    if replace {
        if values.len() > 1 && matches!(values[0], Value::Null) {
            all.clear();
            values.remove(0);
        } else if values.len() > 1
            && let Some(pos) = all.iter().position(|x| Some(x) == values[0].as_object().as_ref())
        {
            all.truncate(pos);
            values.remove(0);
        } else {
            all.pop();
        }
    }
    let mut iter = values.into_iter().peekable();
    while let Some(v) = iter.next() {
        let props = if matches!(iter.peek(), Some(Value::Js(_))) { iter.next() } else { None };
        let m = match v {
            Value::Object(m) if item::is_item(&m) => {
                if let Some(Value::Js(values)) = &props {
                    for (k, v) in js.entries(values) {
                        let s = m
                            .ty()
                            .slot(Atom::new(&k))
                            .ok_or_else(|| Error::new(format!("Unknown initial property {k}")))?;
                        m.assign(s, v)?
                    }
                }
                m
            }
            v => {
                let recipe = match v {
                    Value::Object(component) => dux_engine::builtin::recipe(&component)?,
                    Value::String(url) | Value::Url(url) => {
                        let base = js.caller_url().or_else(|| o.ctx().map(|c| c.doc().url().clone()));
                        let url =
                            base.map_or_else(|| url.to_string(), |base| dux_engine::link::resolve_url(&base, &url));
                        dux_engine::Recipe::Type(o.engine().load(&url).map_err(|errors| {
                            errors
                                .into_iter()
                                .reduce(Error::and)
                                .unwrap_or_else(|| Error::new("StackView page unavailable"))
                        })?)
                    }
                    _ => return Err(Error::new("StackView requires an Item, Component or URL")),
                };
                let mut making = Making::start(o.engine(), &recipe, Some(o), None, None)?;
                if let Some(Value::Js(v)) = &props {
                    for (k, v) in js.entries(v) {
                        let s = making
                            .root()
                            .ty()
                            .slot(Atom::new(&k))
                            .ok_or_else(|| Error::new(format!("Unknown initial property {k}")))?;
                        making.init(s, v)?
                    }
                }
                let m = making.root().clone();
                // It is in the scene and has its size before its `Component.onCompleted`.
                item::set_parent_item(&m, Some(o));
                if !item::has_width(&m) && !item::has_height(&m) {
                    item::fit(&m, o.num(c::AVAILABLE_W), o.num(c::AVAILABLE_H));
                }
                let m = making.finish()?;
                m.attached(&SIZE).set(sizing::OWNED, true);
                m
            }
        };
        if !item::is_item(&m) {
            return Err(Error::new("StackView page is not an Item"));
        }
        if !all.contains(&m) {
            all.push(m)
        }
    }
    let result = Value::object(all.last().cloned());
    set_pages(o, all, operation);
    Ok(result)
}

use dux_quick::{
    pointer::{Hover, Pointer, to_local},
    scene,
};
struct Resize;
impl Resize {
    fn finish(h: &Obj) {
        h.attached(&HANDLE_ATT).set(handle_att::PRESSED, false);
        if let Some(o) = h.parent().filter(|o| o.is_class(&SPLIT)) {
            o.set(split::RESIZING, false)
        }
    }
}
impl scene::Input for Resize {
    fn press(&self, h: &Obj, e: &Pointer) -> bool {
        let Some(o) = h.parent().filter(|o| o.is_class(&SPLIT)) else { return false };
        let vertical = o.num(split::ORIENTATION) == 2.;
        let p = e.at(h);
        let a = h.attached(&HANDLE_ATT);
        a.state::<GrabOffset>().unwrap().0.set(if vertical { p.y } else { p.x });
        a.set(handle_att::PRESSED, true);
        o.set(split::RESIZING, true);
        true
    }
    fn hover(&self, h: &Obj, _: &Pointer, how: Hover) {
        h.attached(&HANDLE_ATT).set(handle_att::HOVERED, how != Hover::Leave)
    }
    fn moved(&self, h: &Obj, e: &Pointer) {
        let Some(o) = h.parent().filter(|o| o.is_class(&SPLIT)) else { return };
        let Some(index) = o.state::<Container>().unwrap().handles.borrow().iter().position(|p| p == h) else { return };
        let parts: Vec<_> = items(&o).into_iter().filter(item::wants_visible).collect();
        if index + 1 >= parts.len() {
            return;
        }
        let axis = usize::from(o.num(split::ORIENTATION) == 2.);
        let fill = parts.iter().position(|p| p.attached(&SPLIT_ATT).flag(sp::FILL_W + axis)).unwrap_or(parts.len() - 1);
        let p = e.at(h);
        let delta = if axis == 1 { p.y } else { p.x } - h.attached(&HANDLE_ATT).state::<GrabOffset>().unwrap().0.get();
        let (idx, change) = if index < fill { (index, delta) } else { (index + 1, -delta) };
        let length = |idx: usize| parts[idx].num(i::WIDTH + axis);
        let constraints = |idx: usize| {
            let a = parts[idx].attached(&SPLIT_ATT);
            let min = a.num(sp::MIN_W + axis).max(0.);
            (min, a.num(sp::MAX_W + axis).max(min))
        };
        let (min, max) = constraints(idx);
        let (lo, hi) = constraints(fill);
        let change = change.clamp(length(fill) - hi, length(fill) - lo);
        parts[idx].attached(&SPLIT_ATT).set(sp::PREF_W + axis, (length(idx) + change).clamp(min, max))
    }
    fn released(&self, h: &Obj, _: &Pointer) {
        Self::finish(h)
    }
    fn canceled(&self, h: &Obj) {
        Self::finish(h)
    }
}
#[derive(Default)]
struct GrabOffset(Cell<f64>);
impl Native for GrabOffset {}

struct SwipeInput;
impl SwipeInput {
    fn distance(o: &Obj, e: &Pointer) -> (f64, f64) {
        let start = to_local(o, e.press);
        let now = e.at(o);
        if o.flag(swipe::VERTICAL) {
            (now.y - start.y, o.num(c::AVAILABLE_H))
        } else {
            (now.x - start.x, o.num(c::AVAILABLE_W))
        }
    }
    fn reset(o: &Obj) {
        if let Some(body) = o.obj(c::CONTENT) {
            item::set_position(&body, dux_scene::Point::new(o.num(c::LEFT), o.num(c::TOP)))
        }
    }
}
impl scene::Input for SwipeInput {
    fn press(&self, o: &Obj, _: &Pointer) -> bool {
        o.flag(swipe::INTERACTIVE)
    }
    fn moved(&self, o: &Obj, e: &Pointer) {
        let (d, length) = Self::distance(o, e);
        let mut p = dux_scene::Point::new(o.num(c::LEFT), o.num(c::TOP));
        let d = d.clamp(-length, length);
        if o.flag(swipe::VERTICAL) {
            p.y += d
        } else {
            p.x += d
        }
        if let Some(body) = o.obj(c::CONTENT) {
            item::set_position(&body, p)
        }
    }
    fn released(&self, o: &Obj, e: &Pointer) {
        let (d, length) = Self::distance(o, e);
        let v = if o.flag(swipe::VERTICAL) { e.velocity.y } else { e.velocity.x };
        if d.abs() > length * 0.5 || d.abs() > 10. && v.abs() > 400. {
            advance(o, if d > 0. { -1 } else { 1 })
        }
        Self::reset(o)
    }
    fn canceled(&self, o: &Obj) {
        Self::reset(o)
    }
    fn key(&self, o: &Obj, e: &dux_scene::KeyEvent) -> bool {
        crate::input::key(o, e)
    }
}
