//! Objects: a type, a row of slots, and who listens to them.

use std::cell::{Cell, OnceCell, Ref, RefCell, RefMut};
use std::fmt;
use std::rc::{Rc, Weak};

use dux_qml::unit::Pos;
use smallvec::SmallVec;

use crate::atom::Atom;
use crate::binding::{Binding, Block, Handle, Pending, Readers, Record, Shared, WeakHandle};
use crate::builtin;
use crate::context::{Ctx, Scope};
use crate::engine::Engine;
use crate::error::Error;
use crate::types::{Class, Interceptor, Member, Native, PropTy, SigId, Slot, Ty, Type, flag, initial_for};
use crate::value::Value;

/// A QML object. Cloning gives another handle to the same one. A destroyed object stays valid memory whose
/// properties read as `undefined` and ignore writes.
#[derive(Clone)]
pub struct Obj(Rc<Inner>);

#[derive(Clone, Default)]
pub struct WeakObj(Weak<Inner>);

// A few settings far apart in a large type shouldn't allocate a Value for
// every intervening property. Keep the first 64 in slot order with no gaps.
// The rest follow directly, so an indexed access always costs at most one
// population count. Small types and very wide rows use a direct index throughout.
#[derive(Default)]
struct Slots {
    present: u64,
    values: Vec<Option<Value>>,
}

impl Slots {
    fn new(count: usize) -> Self {
        Self { present: if (9..=128).contains(&count) { 0 } else { u64::MAX }, values: Vec::new() }
    }

    #[inline(always)]
    fn index(&self, slot: Slot) -> Option<usize> {
        if self.present == u64::MAX {
            Some(slot)
        } else if slot >= 64 {
            Some(self.present.count_ones() as usize + (slot - 64))
        } else {
            let bit = 1u64 << slot;
            (self.present & bit != 0).then(|| (self.present & (bit - 1)).count_ones() as usize)
        }
    }

    #[inline]
    fn get(&self, slot: Slot) -> Option<&Value> {
        self.values.get(self.index(slot)?)?.as_ref()
    }

    #[inline]
    fn get_mut(&mut self, slot: Slot) -> Option<&mut Value> {
        let i = self.index(slot)?;
        self.values.get_mut(i)?.as_mut()
    }

    fn entry(&mut self, slot: Slot, count: usize) -> &mut Option<Value> {
        let i = if let Some(i) = self.index(slot) {
            if i >= self.values.len() {
                self.values.resize_with(if count <= 8 { count } else { i + 1 }, || None);
            }
            i
        } else {
            let bit = 1u64 << slot;
            let i = (self.present & (bit - 1)).count_ones() as usize;
            self.values.insert(i, None);
            self.present |= bit;
            i
        };
        &mut self.values[i]
    }
}

struct Inner {
    engine: Engine,
    /// Unique for the life of the process.
    id: u64,
    ty: Rc<Type>,
    slots: RefCell<Slots>,
    /// One for each class with `state`, base first.
    natives: OnceCell<SmallVec<[Rc<dyn Native>; 1]>>,
    members: Relations,
    parent: RefCell<WeakObj>,
    /// Where the object was written.
    ctx: RefCell<Option<Ctx>>,
    /// Of the document that is its type, if one is. Otherwise as `ctx`.
    own_ctx: RefCell<Option<Ctx>>,
    reserved: Cell<u64>,
    extra: RefCell<Option<Box<Extra>>>,
    /// Its code doesn't run any more.
    dying: Cell<bool>,
    destroying: Cell<bool>,
    /// Heard of its destruction already, which follows.
    retired: Cell<bool>,
    destroyed: Cell<bool>,
    /// Where the object itself was written.
    pos: Cell<Pos>,
    complete: Cell<bool>,
    deferred: Cell<u32>,
    /// No QML parent and no native owner: it goes when JavaScript lets go of it.
    script_owned: Cell<bool>,
    /// Its number among the objects JavaScript holds, plus one.
    pub(crate) js: Cell<u32>,
}

// A leaf with only literal properties needs none of this. Keep its slots
// inline and allocate the rest together when the first relationship is made.
#[derive(Default)]
struct Members {
    /// Negative lookup filter. A collision just falls through to a slot scan.
    bound: Cell<u64>,
    /// By slot, and by field for a value type's: `font.bold`.
    bindings: RefCell<Bindings>,
    /// By signal, and for each in the order they were connected, as Qt runs them: a binding that reads a slot
    /// listens to its change signal.
    listeners: RefCell<SmallVec<[(SigId, Listeners); 2]>>,
    scopes: RefCell<Scopes>,
    children: RefCell<Vec<Obj>>,
}

impl Members {
    fn bit(slot: Slot) -> u64 {
        1u64 << (slot & 63)
    }

    fn stop(&self) {
        // No binding installed, or the whole instance was already retired.
        if self.bound.replace(0) == 0 {
            return;
        }
        let mut bindings = self.bindings.take();
        for entry in &bindings {
            if let Installed::Local(_, b) = entry {
                b.stop();
            }
        }
        bindings.clear();
        if bindings.spilled() && self.bindings.borrow().is_empty() {
            self.bindings.replace(bindings);
        }
    }
}

// Learn which properties actually need a slot when a plan first completes.
// Later instances can write any other property in the ordinary sparse row.
#[derive(Default)]
pub(crate) struct Layout {
    positions: Box<[Position]>,
    objects: usize,
    slots: usize,
    pub queues: [usize; 4],
}

struct Position {
    mask: u128,
    object: Option<usize>,
    start: usize,
}

impl Layout {
    pub fn learn<'a>(objects: impl Iterator<Item = &'a Obj>, queues: [usize; 4]) -> Rc<Self> {
        let mut layout = Self { queues, ..Self::default() };
        layout.positions = objects
            .map(|obj| {
                let mut pos = Position { mask: 0, object: None, start: layout.slots };
                // Literal leaves don't need the relationship tables.
                if obj.0.members.get().is_some() {
                    pos.object = Some(layout.objects);
                    layout.objects += 1;
                    let row = obj.0.slots.borrow();
                    for slot in 0..obj.ty().props.len().min(128) {
                        if row.get(slot).is_some() {
                            pos.mask |= 1 << slot;
                        }
                    }
                    layout.slots += pos.mask.count_ones() as usize;
                }
                pos
            })
            .collect();
        Rc::new(layout)
    }
}

pub(crate) struct Rows {
    engine: crate::engine::WeakEngine,
    layout: Rc<Layout>,
    members: Box<[Members]>,
    slots: Box<[RefCell<Option<Value>>]>,
}

type Records = Box<[OnceCell<Record>]>;

struct Spare {
    layout: Weak<Layout>,
    records: Records,
    members: Box<[Members]>,
    slots: Box<[RefCell<Option<Value>>]>,
}

impl Rows {
    pub fn new(engine: &Engine, layout: &Rc<Layout>, n: usize) -> (Self, Records) {
        let mut pool = engine.buffers().spares.borrow_mut();
        let (members, slots, records) = if let Some(i) =
            pool.iter().rposition(|s| std::ptr::eq(s.layout.as_ptr(), Rc::as_ptr(layout)) && s.records.len() == n)
        {
            let spare = pool.swap_remove(i);
            (spare.members, spare.slots, spare.records)
        } else {
            (
                (0..layout.objects).map(|_| Members::default()).collect(),
                (0..layout.slots).map(|_| RefCell::default()).collect(),
                (0..n).map(|_| OnceCell::new()).collect(),
            )
        };
        (Self { engine: engine.downgrade(), layout: layout.clone(), members, slots }, records)
    }

    pub fn recycle(mut self, mut records: Records) {
        let Some(engine) = self.engine.upgrade() else { return };
        let pool = &engine.buffers().spares;
        if pool.borrow().len() >= 64
            || records.len() * size_of::<Record>()
                + self.members.len() * size_of::<Members>()
                + self.slots.len() * size_of::<RefCell<Option<Value>>>()
                > 48 * 1024
        {
            return;
        }
        for b in &mut records {
            drop(b.take());
        }
        // All object identities are gone, even if JS or a saved binding
        // delayed the release. Only retain bounded empty buffers.
        for m in &mut self.members {
            if m.bindings.get_mut().capacity() > 32
                || m.listeners.get_mut().capacity() > 32
                || m.children.get_mut().capacity() > 32
                || m.scopes.get_mut().capacity() > 4
            {
                return;
            }
            debug_assert!(
                m.bindings.get_mut().is_empty()
                    && m.listeners.get_mut().is_empty()
                    && m.scopes.get_mut().is_empty()
                    && m.children.get_mut().is_empty()
            );
        }
        debug_assert!(self.slots.iter_mut().all(|v| v.get_mut().is_none()));
        let mut pool = pool.borrow_mut();
        if pool.len() < 64 {
            pool.push(Spare { layout: Rc::downgrade(&self.layout), records, members: self.members, slots: self.slots });
        }
    }
}

enum Relations {
    Local(OnceCell<Box<Members>>),
    Row(Rc<Block>, usize),
}

impl Relations {
    fn row(&self) -> Option<(&Rows, &Position)> {
        let Self::Row(block, i) = self else { return None };
        let rows = block.rows.as_ref()?;
        Some((rows, &rows.layout.positions[*i]))
    }

    fn get(&self) -> Option<&Members> {
        match self {
            Self::Local(m) => m.get().map(Box::as_ref),
            _ => {
                let (rows, pos) = self.row()?;
                Some(&rows.members[pos.object?])
            }
        }
    }

    #[inline]
    fn slot(&self, slot: Slot) -> Option<&RefCell<Option<Value>>> {
        let (rows, pos) = self.row()?;
        let bit = 1u128.checked_shl(slot as u32)?;
        if pos.mask & bit == 0 {
            return None;
        }
        Some(&rows.slots[pos.start + (pos.mask & (bit - 1)).count_ones() as usize])
    }

    fn clear_slots(&self) {
        if let Some((rows, pos)) = self.row() {
            for slot in &rows.slots[pos.start..pos.start + pos.mask.count_ones() as usize] {
                drop(slot.take());
            }
        }
    }
}

impl Inner {
    #[inline]
    fn value(&self, slot: Slot) -> Option<Ref<'_, Value>> {
        if let Some(cell) = self.members.slot(slot) {
            Ref::filter_map(cell.borrow(), Option::as_ref).ok()
        } else {
            Ref::filter_map(self.slots.borrow(), |s| s.get(slot)).ok()
        }
    }

    fn value_mut(&self, slot: Slot) -> Option<RefMut<'_, Value>> {
        if let Some(cell) = self.members.slot(slot) {
            RefMut::filter_map(cell.borrow_mut(), Option::as_mut).ok()
        } else {
            RefMut::filter_map(self.slots.borrow_mut(), |s| s.get_mut(slot)).ok()
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // The last strong reference is gone. Keep only empty backing allocations,
        // including the box itself, never a reference or an object identity.
        let Relations::Local(cell) = &mut self.members else {
            // A reparented sibling may keep the block alive. Free every
            // strong reference in our row even without explicit destroy().
            if let Some(m) = self.members.get() {
                m.stop();
                if !m.listeners.borrow().is_empty() {
                    drop(m.listeners.take());
                }
                if !m.scopes.borrow().is_empty() {
                    drop(m.scopes.take());
                }
                if !m.children.borrow().is_empty() {
                    drop(m.children.take());
                }
            }
            self.members.clear_slots();
            return;
        };
        let Some(mut m) = cell.take() else { return };
        if !self.destroyed.get() {
            // Other objects can keep the block alive after this owner goes.
            m.stop();
            return;
        }
        if !m.bindings.get_mut().is_empty()
            || !m.listeners.get_mut().is_empty()
            || !m.scopes.get_mut().is_empty()
            || !m.children.get_mut().is_empty()
            || m.bindings.get_mut().capacity() > 32
            || m.listeners.get_mut().capacity() > 32
            || m.children.get_mut().capacity() > 32
            || m.scopes.get_mut().capacity() > 4
        {
            return;
        }
        m.bound.set(0);
        let mut blocks = self.engine.buffers().members.borrow_mut();
        if blocks.len() < 1024 {
            blocks.push(m);
        }
    }
}

type Scopes = SmallVec<[(Ctx, Rc<Scope>); 1]>;
type BindKey = (u32, Option<Atom>);
type Bindings = SmallVec<[Installed; 2]>;

enum Installed {
    Local(BindKey, Handle),
    // Zero until this destination's turn in the creation order.
    Shared(Rc<Shared>, u64),
}

impl Installed {
    fn key(&self) -> BindKey {
        match self {
            Self::Local(key, _) => *key,
            Self::Shared(node, _) => (node.slot as u32, None),
        }
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        if let Self::Shared(node, id) = self {
            node.leave(*id);
        }
    }
}

// Emission takes a snapshot. Only connections changed during it need a copy.
type Listeners = Rc<SmallVec<[(u64, Listener); 1]>>;

// Only empty allocations cross an instance boundary. Buckets bound retained
// storage even after visiting a very large view or a wide dynamic model.
#[derive(Default)]
pub(crate) struct Buffers {
    spares: RefCell<Vec<Spare>>,
    #[allow(clippy::vec_box)] // The box is the allocation being recycled.
    members: RefCell<Vec<Box<Members>>>,
    listeners: RefCell<Vec<Listeners>>,
    slots: RefCell<[Vec<Vec<Option<Value>>>; 6]>,
}

impl Buffers {
    fn listener(&self, id: u64, l: Listener) -> Listeners {
        let mut list = self.listeners.borrow_mut().pop().unwrap_or_default();
        Rc::make_mut(&mut list).push((id, l));
        list
    }
    fn release(&self, mut list: Listeners) {
        // An emission may still be iterating this exact snapshot.
        if let Some(v) = Rc::get_mut(&mut list)
            && v.capacity() <= 4
        {
            v.clear();
            let mut free = self.listeners.borrow_mut();
            if free.len() < 4096 {
                free.push(list);
            }
        }
    }
    fn take_slots(&self, ty: &Type) -> Slots {
        let mut s = Slots::new(ty.props.len());
        if let Some(index) = ty.slot_bucket.get()
            && let Some(v) = self.slots.borrow_mut()[index].pop()
        {
            s.values = v;
        }
        s
    }
    fn release_slots(&self, ty: &Type, mut v: Vec<Option<Value>>) {
        let cap = v.capacity();
        if !(1..=128).contains(&cap) {
            return;
        }
        let index = (cap.next_power_of_two().trailing_zeros() as usize).saturating_sub(2);
        ty.slot_bucket.set(Some(index));
        v.clear();
        let bucket = &mut self.slots.borrow_mut()[index];
        if bucket.len() < (512 >> index) {
            bucket.push(v);
        }
    }
}

#[derive(Clone)]
enum Listener {
    Reader(WeakHandle),
    Shared(Rc<Readers>),
    Qml { scope: Rc<Scope>, func: u32 },
    Native(NativeHandler),
    Alias(NativeHandler),
    // Only signal.connect needs to keep two arbitrary JavaScript values.
    Js(Rc<(Value, Value)>),
}

#[derive(Default)]
struct Extra {
    pins: Vec<(Slot, crate::js::JsRef)>,
    aliases: Vec<(u32, Alias)>,
    interceptors: Vec<(u32, Obj)>,
    attached: Vec<(&'static Class, Obj)>,
    /// Kept alive with the object: `resources` that aren't children, native helpers.
    owned: Vec<Obj>,
}

/// What an alias property stands for.
#[derive(Clone)]
pub struct Alias {
    pub obj: WeakObj,
    /// `None` for an alias of the object itself.
    pub slot: Option<Slot>,
    pub field: Option<Atom>,
}

pub type NativeHandler = Rc<dyn Fn(&Obj, &[Value])>;

#[derive(Clone)]
pub enum Handler {
    /// `onClicked: ...` in a document.
    Qml {
        scope: Rc<Scope>,
        func: u32,
    },
    /// `signal.connect(f)`, with the `this` it was given.
    Js {
        f: Value,
        this: Value,
    },
    Native(NativeHandler),
}

impl Listener {
    fn handler(&self) -> Option<Handler> {
        Some(match self {
            Self::Reader(_) | Self::Shared(_) => return None,
            Self::Native(f) | Self::Alias(f) => Handler::Native(f.clone()),
            Self::Qml { scope, func } => Handler::Qml { scope: scope.clone(), func: *func },
            Self::Js(pair) => Handler::Js { f: pair.0.clone(), this: pair.1.clone() },
        })
    }

    fn run(&self, sender: &Obj, args: &[Value]) {
        match self {
            Self::Reader(_) | Self::Shared(_) => unreachable!("readers run through Binding::dirty"),
            Self::Native(f) | Self::Alias(f) => sender.engine().notify(|| f(sender, args)),
            Self::Qml { scope, func } => scope.run_handler(*func, args),
            Self::Js(pair) => sender.engine().run(&pair.0, &pair.1, args),
        }
    }
}

impl PartialEq for Obj {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

impl Eq for Obj {}

impl std::hash::Hash for Obj {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.0.id.hash(h);
    }
}

impl fmt::Display for Obj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(text) = self.0.natives.get().and_then(|ns| ns.iter().rev().find_map(|n| n.printed(self))) {
            return f.write_str(&text);
        }
        write!(f, "{}(0x{:x}", self.0.ty.printed(&self.0.engine), self.0.id)?;
        match self.0.value(builtin::qt_object::OBJECT_NAME).as_deref() {
            Some(Value::String(name)) if !name.is_empty() => write!(f, ", \"{name}\")"),
            _ => f.write_str(")"),
        }
    }
}

impl fmt::Debug for Obj {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl WeakObj {
    /// The object, unless it was destroyed.
    pub fn upgrade(&self) -> Option<Obj> {
        self.0.upgrade().map(Obj).filter(|o| !o.is_destroyed())
    }

    pub fn same(&self, o: &Self) -> bool {
        self.0.ptr_eq(&o.0)
    }

    pub fn is(&self, o: &Obj) -> bool {
        std::ptr::eq(self.0.as_ptr(), Rc::as_ptr(&o.0))
    }
}

impl Obj {
    /// Makes an object with its defaults and native state. Bindings and completion are up to the caller.
    pub fn new(engine: &Engine, ty: Rc<Type>, ctx: Option<Ctx>) -> Self {
        Self::in_block(engine, ty, ctx, None, 0)
    }

    pub(crate) fn in_block(
        engine: &Engine,
        ty: Rc<Type>,
        ctx: Option<Ctx>,
        block: Option<&Rc<Block>>,
        i: usize,
    ) -> Self {
        let members = if let Some(b) = block
            && let Some(rows) = &b.rows
            && rows.layout.positions.get(i).is_some_and(|p| p.object.is_some())
        {
            Relations::Row(b.clone(), i)
        } else {
            Relations::Local(OnceCell::new())
        };
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.objects += 1);
        let obj = Self(Rc::new(Inner {
            engine: engine.clone(),
            id: engine.next_id(),
            slots: RefCell::new(if matches!(members, Relations::Local(_)) {
                engine.buffers().take_slots(&ty)
            } else {
                Slots::new(ty.props.len())
            }),
            ty,
            natives: OnceCell::new(),
            members,
            parent: RefCell::default(),
            ctx: RefCell::new(ctx),
            own_ctx: RefCell::default(),
            reserved: Cell::new(0),
            extra: RefCell::default(),
            dying: Cell::new(false),
            destroying: Cell::new(false),
            retired: Cell::new(false),
            destroyed: Cell::new(false),
            pos: Cell::default(),
            complete: Cell::new(false),
            deferred: Cell::new(0),
            script_owned: Cell::new(false),
            js: Cell::new(0),
        }));
        let natives = obj.0.ty.factories.iter().map(|make| make(&obj)).collect();
        if obj.0.natives.set(natives).is_err() {
            unreachable!("only Obj::new fills in the native state");
        }
        obj.each_native(|n| n.begin(&obj));
        obj
    }

    /// Makes a native object without a document, complete at once.
    pub fn of(engine: &Engine, class: &'static Class) -> Self {
        let obj = Self::new(engine, engine.native_type(class), None);
        obj.mark_complete();
        obj
    }

    fn members(&self) -> &Members {
        match &self.0.members {
            Relations::Local(m) => {
                m.get_or_init(|| self.engine().buffers().members.borrow_mut().pop().unwrap_or_default())
            }
            m => m.get().expect("assigned row"),
        }
    }

    pub fn engine(&self) -> &Engine {
        &self.0.engine
    }

    pub fn id(&self) -> u64 {
        self.0.id
    }

    pub(crate) fn js_handle(&self) -> &Cell<u32> {
        &self.0.js
    }

    pub fn ty(&self) -> &Rc<Type> {
        &self.0.ty
    }

    pub fn is_class(&self, class: &'static Class) -> bool {
        self.0.ty.class.is(class)
    }

    pub fn downgrade(&self) -> WeakObj {
        WeakObj(Rc::downgrade(&self.0))
    }

    pub fn is_destroyed(&self) -> bool {
        self.0.destroyed.get()
    }

    /// Whether it is being destroyed, or was, or soon will be.
    pub fn is_ending(&self) -> bool {
        self.0.dying.get() || self.0.retired.get() || self.is_destroyed()
    }

    pub(crate) fn is_retired(&self) -> bool {
        self.0.retired.get()
    }

    pub fn is_complete(&self) -> bool {
        self.0.complete.get()
    }

    pub(crate) fn set_ctx(&self, ctx: &Ctx) {
        *self.0.ctx.borrow_mut() = Some(ctx.clone());
    }

    /// Notes the instance of the document that is the object's type. One made by its type's name also belongs there.
    pub(crate) fn set_own_ctx(&self, ctx: &Ctx) {
        *self.0.own_ctx.borrow_mut() = Some(ctx.clone());
        if self.0.pos.get() == Pos::default() {
            self.set_ctx(ctx);
        }
    }

    /// The instance that ends with the object.
    pub(crate) fn own_ctx(&self) -> Option<Ctx> {
        self.0.own_ctx.borrow().clone().or_else(|| self.ctx())
    }

    pub(crate) fn set_pos(&self, pos: Pos) {
        self.0.pos.set(pos);
    }

    /// The name of its type as messages about the object give it.
    pub fn type_name(&self) -> Rc<str> {
        // A document's root that nobody named goes by its native class.
        let named = |t: &&Type| t.origin.is_some() && self.0.pos.get() != Pos::default();
        let mut chain = std::iter::successors(Some(&*self.0.ty), |t| t.base.as_deref());
        chain.find(named).map_or_else(|| Rc::from(self.0.ty.class.name), |t| t.name.str())
    }

    /// Reports something about the object, with the place it was written.
    pub fn warn(&self, what: &str) {
        self.warn_as(&self.type_name(), what);
    }

    pub(crate) fn warn_as(&self, name: &str, what: &str) {
        self.0.engine.warn(&self.report(name, what));
    }

    /// The same as a line of the log that is no warning.
    pub(crate) fn note(&self, what: &str) {
        let line = self.report(&self.type_name(), what).to_string();
        self.0.engine.log(crate::builtin::Level::Info, &line);
    }

    fn report(&self, name: &str, what: &str) -> Error {
        // One that belongs to another, like a group, isn't written anywhere itself.
        if self.place().is_none()
            && let Some(by) = std::iter::successors(self.parent(), Obj::parent).find(|o| o.place().is_some())
        {
            return by.report(&format!("{} (parent or ancestor of {name})", by.type_name()), what);
        }
        let mut e = Error::new(format!("QML {name}: {what}"));
        if let Some((url, pos)) = self.place() {
            e = e.at(&url, pos);
        } else {
            e.message.insert_str(0, "<Unknown File>: ");
        }
        e
    }

    /// Where it is written.
    fn place(&self) -> Option<(Rc<str>, Pos)> {
        let root = self.0.ty.object.as_ref().map(|(doc, i)| (doc.url().clone(), doc.object_pos(*i)));
        let own = self.ctx().filter(|_| self.0.pos.get() != Pos::default());
        let own = own.map(|c| (c.doc().url().clone(), self.0.pos.get()));
        // A component around an object that stands where one is wanted is where the object is.
        own.or_else(|| crate::builtin::written(self)).or(root)
    }

    pub(crate) fn reserve_ctx(&self) {
        self.0.reserved.set(Ctx::reserve());
    }

    pub fn ctx(&self) -> Option<Ctx> {
        let serial = self.0.reserved.replace(0);
        if serial != 0 {
            let (doc, _) = self.ty().object.as_ref().expect("only a document root can defer its context");
            let ctx = Ctx::reserved(doc, serial, self);
            // For a standalone root the two contexts are the same.
            self.set_ctx(&ctx);
            return Some(ctx);
        }
        self.0.ctx.borrow().clone()
    }

    fn each_native(&self, mut f: impl FnMut(&Rc<dyn Native>)) {
        // Taken one by one, by index: a hook may destroy the object, but never changes this list.
        if let Some(n) = self.0.natives.get() {
            n.iter().for_each(&mut f);
        }
    }

    /// The Rust state of one of the object's classes.
    pub fn state<T: Native>(&self) -> Option<&T> {
        self.0.natives.get()?.iter().rev().find_map(|n| {
            let any: &dyn std::any::Any = &**n;
            any.downcast_ref()
        })
    }

    pub fn as_interceptor(&self) -> Option<&dyn Interceptor> {
        self.0.natives.get()?.iter().rev().find_map(|n| n.as_interceptor())
    }

    pub fn as_model(&self) -> Option<&dyn crate::model::Model> {
        self.0.natives.get()?.iter().rev().find_map(|n| n.as_model())
    }

    pub fn as_instances(&self) -> Option<Rc<dyn crate::models::delegates::Instances>> {
        self.0.natives.get()?.iter().rev().find_map(|n| n.as_instances(self))
    }

    // Reading

    pub(crate) fn can_defer(&self, slot: Slot) -> bool {
        let ty = self.ty();
        slot >= ty.class.slot_count()
            && !ty.props[slot]
                .has(flag::ALIAS | flag::COMPUTED | flag::ALWAYS | flag::VALUED | flag::CONSTANT | flag::RESET)
            && !self.is_heard(SigId::changed(slot))
            && !self.0.extra.borrow().as_ref().is_some_and(|e| e.interceptors.iter().any(|(s, _)| *s == slot as u32))
            && self.0.natives.get().is_some_and(|v| v.iter().all(|n| !n.observes_qml_properties()))
    }

    pub(crate) fn waiting_for_input(&self, slot: Slot) -> bool {
        self.waiting(slot).is_some()
    }

    pub(crate) fn defer_one(&self) {
        self.0.deferred.set(self.0.deferred.get() + 1)
    }
    pub(crate) fn resume_one(&self) {
        self.0.deferred.set(self.0.deferred.get() - 1)
    }

    #[inline]
    fn materialize(&self, slot: Slot) {
        if self.0.deferred.get() != 0
            && let Some(Pending::Local(b)) = self.waiting(slot)
            && b.deferred()
        {
            b.run_first();
        }
    }

    /// Reads that cannot run QML can stay inside the JS session.
    pub(crate) fn stored_number(&self, slot: Slot) -> Option<f64> {
        let n = self.untracked_number(slot)?;
        self.engine().track(self, slot);
        Some(n)
    }

    /// For a binding whose only subscription is already installed.
    pub(crate) fn untracked_number(&self, slot: Slot) -> Option<f64> {
        if !self.is_complete() || self.0.deferred.get() != 0 && self.waiting(slot).is_some() {
            return None;
        }
        self.plain_number(slot)
    }

    /// A linked read can bypass capture only when it cannot call out or
    /// settle a binding. Groups have to go through their lazy getter.
    pub(crate) fn ready_value(&self, slot: Slot) -> Option<Value> {
        let info = &self.0.ty.props[slot];
        if self.is_destroyed()
            || info.flags & (flag::ALIAS | flag::COMPUTED | flag::CONSTANT) != 0
            || matches!(info.ty, PropTy::Native(Ty::Group(_)))
            || (!self.is_complete() || self.0.deferred.get() != 0) && self.waiting(slot).is_some()
        {
            return None;
        }
        match self.0.value(slot).as_deref() {
            Some(Value::Object(o)) if o.is_destroyed() => Some(Value::Null),
            Some(v) => Some(v.clone()),
            None if matches!(info.ty, PropTy::Native(Ty::Real | Ty::Int | Ty::Bool | Ty::String)) => {
                Some(crate::types::initial(&info.ty, info.default))
            }
            _ => None,
        }
    }

    pub(crate) fn ready_number(&self, slot: Slot) -> Option<f64> {
        let Value::Number(n) = self.ready_value(slot)? else { return None };
        Some(n)
    }

    fn plain_number(&self, slot: Slot) -> Option<f64> {
        let info = &self.0.ty.props[slot];
        if info.flags & (flag::ALIAS | flag::COMPUTED | flag::CONSTANT) != 0 {
            return None;
        }
        let Value::Number(n) = *self.0.value(slot).as_deref()? else { return None };
        Some(n)
    }

    /// Reads as a binding does: the running binding will run again when the value changes.
    pub fn read(&self, slot: Slot) -> Value {
        let info = &self.0.ty.props[slot];
        // An alias is read through its target, which is what the binding then depends on.
        if info.flags & (flag::CONSTANT | flag::ALIAS) == 0 {
            // A computed getter can settle another pending binding (e.g. the text
            // of TextMetrics), which in turn announces this same property.
            let value = if self.0.complete.get() {
                self.get(slot)
            } else {
                self.0.engine.reading(self, slot, || {
                    self.settle(slot);
                    self.get(slot)
                })
            };
            self.0.engine.track(self, slot);
            return value;
        }
        self.get(slot)
    }

    // Most properties of a large type stay at their defaults. In particular, empty lists
    // need no storage until someone asks for their identity or contents.
    fn stored(&self, slot: Slot) -> std::cell::RefMut<'_, Value> {
        if let Some(cell) = self.0.members.slot(slot) {
            return RefMut::map(cell.borrow_mut(), |v| {
                v.get_or_insert_with(|| initial_for(self, slot, &self.ty().props[slot]))
            });
        }
        std::cell::RefMut::map(self.0.slots.borrow_mut(), |slots| {
            slots
                .entry(slot, self.ty().props.len())
                .get_or_insert_with(|| initial_for(self, slot, &self.ty().props[slot]))
        })
    }

    #[inline]
    fn read_stored<T>(&self, slot: Slot, read: impl FnOnce(&Value) -> T) -> T {
        {
            if let Some(v) = self.0.value(slot).as_deref().or_else(|| self.ty().shared_default(slot)) {
                return read(v);
            }
        }
        read(&self.stored(slot))
    }

    /// Reads for native code.
    pub fn get(&self, slot: Slot) -> Value {
        self.materialize(slot);
        if self.is_destroyed() {
            return Value::Undefined;
        }
        let info = &self.0.ty.props[slot];
        if let PropTy::Native(Ty::Group(_)) = info.ty
            && !info.has(flag::ALIAS)
        {
            return Value::object(self.group(slot));
        }
        if info.flags & (flag::ALIAS | flag::COMPUTED) != 0 {
            return if info.has(flag::ALIAS) { self.read_alias(slot) } else { self.compute(slot) };
        }
        // While objects are still put together, what the binding names may be missing. Only code runs it then.
        if !self.0.complete.get() {
            if !self.engine().is_assembling() {
                self.settle(slot);
            }
            if self.is_destroyed() {
                return Value::Undefined;
            }
        }
        self.read_stored(slot, |v| match v {
            Value::Object(o) if o.is_destroyed() => Value::Null,
            v => v.clone(),
        })
    }

    /// The number a property has now, even if a binding still waits to replace it: for code that follows the
    /// property's changes, and must not run bindings before what they name was created.
    pub fn stored_num(&self, slot: Slot) -> f64 {
        self.materialize(slot);
        let info = &self.0.ty.props[slot];
        if self.is_destroyed() || self.is_complete() || info.flags & (flag::ALIAS | flag::COMPUTED) != 0 {
            return self.num(slot);
        }
        self.read_stored(slot, Value::number)
    }

    /// Runs a binding that waits for the object's creation to end, so that nothing reads a value that is about to
    /// be replaced.
    fn settle(&self, slot: Slot) {
        if let Some(b) = self.waiting(slot) {
            self.engine().settle(|| b.run_first());
        }
    }

    fn waiting(&self, slot: Slot) -> Option<Pending> {
        let m = self.0.members.get()?;
        if m.bound.get() & Members::bit(slot) == 0 {
            return None;
        }
        m.bindings.borrow().iter().find_map(|entry| match entry {
            Installed::Local(k, b) if k.0 == slot as u32 && b.is_waiting() => Some(Pending::Local(b.clone())),
            Installed::Shared(node, 0) if node.slot == slot => Some(Pending::Shared(self.downgrade(), node.clone())),
            _ => None,
        })
    }

    fn compute(&self, slot: Slot) -> Value {
        // The class that declares the slot answers, or a class derived from it that has state.
        let mut v = Value::Undefined;
        for n in self.0.natives.get().into_iter().flatten().rev() {
            v = n.read(self, slot);
            if !matches!(v, Value::Undefined) {
                break;
            }
        }
        v
    }

    fn read_alias(&self, slot: Slot) -> Value {
        let Some(a) = self.alias(slot) else { return Value::Undefined };
        let Some(target) = a.obj.upgrade() else { return Value::Null };
        let Some(s) = a.slot else { return Value::Object(target) };
        let v = target.read(s);
        match a.field {
            Some(f) => crate::valuetype::get(&v, f).unwrap_or_default(),
            None => v,
        }
    }

    fn extra_mut(&self) -> std::cell::RefMut<'_, Extra> {
        std::cell::RefMut::map(self.0.extra.borrow_mut(), |e| e.get_or_insert_default().as_mut())
    }

    pub fn alias(&self, slot: Slot) -> Option<Alias> {
        self.0.extra.borrow().as_ref()?.aliases.iter().find(|(s, _)| *s == slot as u32).map(|(_, a)| a.clone())
    }

    pub fn set_alias(&self, slot: Slot, alias: Alias) {
        // The alias announces what its target does.
        if let (Some(target), Some(s)) = (alias.obj.upgrade(), alias.slot) {
            let me = self.downgrade();
            target.connect_listener(
                SigId::changed(s),
                Listener::Alias(Rc::new(move |_, _| {
                    if let Some(me) = me.upgrade() {
                        me.announce(slot);
                    }
                })),
            );
        }
        self.extra_mut().aliases.push((slot as u32, alias));
    }

    /// Points an alias at something else.
    pub(crate) fn retarget(&self, slot: Slot, alias: Alias) {
        self.extra_mut().aliases.retain(|(s, _)| *s != slot as u32);
        self.set_alias(slot, alias);
        self.announce(slot);
    }

    pub fn num(&self, slot: Slot) -> f64 {
        if let Value::Number(n) = self.get(slot) { n } else { 0.0 }
    }

    /// The current value of a stored boolean, without starting a pending binding.
    /// Used when propagating inherited state while a component is still being built.
    pub fn stored_flag(&self, slot: Slot) -> bool {
        self.materialize(slot);
        !self.is_destroyed() && self.read_stored(slot, |v| matches!(v, Value::Bool(true)))
    }

    pub fn flag(&self, slot: Slot) -> bool {
        matches!(self.get(slot), Value::Bool(true))
    }

    /// The current object in a stored property, without starting a pending binding.
    pub fn stored_obj(&self, slot: Slot) -> Option<Self> {
        if self.is_destroyed() {
            return None;
        }
        self.0.value(slot).as_deref()?.as_object().filter(|o| !o.is_destroyed())
    }

    pub fn obj(&self, slot: Slot) -> Option<Self> {
        self.get(slot).as_object()
    }

    pub fn string(&self, slot: Slot) -> Rc<str> {
        match self.get(slot) {
            Value::String(s) | Value::Url(s) => s,
            _ => Rc::from(""),
        }
    }

    // Writing

    /// Writes for native code: like a C++ setter, it leaves a binding in place and passes by any `Behavior`.
    pub fn set(&self, slot: Slot, value: impl Into<Value>) {
        self.store(slot, value.into(), false);
    }

    /// Writes several slots before anyone hears of the first.
    pub fn set_together(&self, values: &[(Slot, Value)]) {
        // A handler of the first property can observe the old result of
        // a binding awaiting the second property's notification.
        if self.0.deferred.get() != 0 {
            let pending: Vec<_> = self
                .members()
                .bindings
                .borrow()
                .iter()
                .filter_map(|entry| match entry {
                    Installed::Local(_, b) if b.deferred() => Some(b.clone()),
                    _ => None,
                })
                .collect();
            for b in pending {
                b.run_first()
            }
        }
        let old: SmallVec<[(Slot, Value); 4]> =
            values.iter().filter_map(|(s, v)| Some((*s, self.exchange(*s, v.clone())?))).collect();
        for (s, old) in &old {
            self.engine().notify(|| self.each_native(|n| n.changed(self, *s, old)));
        }
        old.iter().for_each(|(s, _)| self.announce(*s));
    }

    /// An assignment in QML: the binding on the property goes.
    pub fn assign(&self, slot: Slot, value: Value) -> Result<(), Error> {
        let info = &self.0.ty.props[slot];
        // A QML object list keeps its identity. Assignment clears and appends
        // through that list, even when the property itself is readonly.
        if info.has(flag::READONLY) && !matches!(info.ty, PropTy::ListOf(_)) {
            return Err(Error::new(format!("TypeError: Cannot assign to read-only property \"{}\"", info.name)));
        }
        if let Some(a) = self.alias(slot) {
            let (Some(target), Some(s)) = (a.obj.upgrade(), a.slot) else {
                return Err(Error::new(format!("Cannot assign to property \"{}\"", info.name)));
            };
            return match a.field {
                Some(f) => target.assign_field(s, f, value),
                None => target.assign(s, value),
            };
        }
        self.unbind(slot, None);
        self.write(slot, value)
    }

    pub fn assign_field(&self, slot: Slot, field: Atom, value: Value) -> Result<(), Error> {
        self.unbind(slot, Some(field));
        self.write_field(slot, field, value)
    }

    /// Converts and stores, for assignments and bindings.
    pub fn write(&self, slot: Slot, value: Value) -> Result<(), Error> {
        if self.is_destroyed() {
            return Ok(());
        }
        if let Some(a) = self.alias(slot) {
            return match (a.obj.upgrade(), a.slot) {
                (Some(t), Some(s)) => match a.field {
                    Some(f) => t.write_field(s, f, value),
                    None => t.write(s, value),
                },
                _ => Ok(()),
            };
        }
        let info = &self.0.ty.props[slot];
        // Numeric bindings need neither list storage nor general JS coercion.
        if let Value::Number(n) = value
            && let Some(n) = self.coerce_number(slot, n)
        {
            self.store(slot, Value::Number(n), true);
            return Ok(());
        }
        if matches!(value, Value::Undefined) && info.has(flag::RESET) {
            if !self.0.natives.get().is_some_and(|n| n.iter().rev().any(|n| n.reset(self, slot))) {
                self.store(slot, initial_for(self, slot, info), true);
            }
            return Ok(());
        }
        if matches!(info.ty, PropTy::Native(Ty::Group(_)))
            && self.0.natives.get().is_some_and(|n| n.iter().rev().any(|n| n.write_group(self, slot, &value)))
        {
            return Ok(());
        }
        // Reading array elements can run getters that write back into this object.
        let list = match &*self.stored(slot) {
            Value::List(list) => Some(list.clone()),
            _ => None,
        };
        if let Some(list) = list
            && let Some(items) = crate::coerce::objects(&self.0.engine, &value)
        {
            if self.is_destroyed() {
                return Ok(());
            }
            for i in &items {
                if !accepts_item(&info.ty, i) {
                    return Err(Error::new(format!("Cannot append {i} to a list property")));
                }
            }
            let before = list.edit(std::mem::take);
            self.each_native(|n| n.list_cleared(self, slot, &before));
            for i in &items {
                if !self.take_append(slot, i) {
                    list.edit(|v| v.push(i.clone()));
                }
            }
            self.list_changed(slot);
            return Ok(());
        }
        let v = crate::coerce::to(&self.0.engine, &info.ty, value).map_err(|v| {
            Error::new(format!(
                "Cannot assign {} to {}",
                crate::coerce::describe(&v),
                crate::coerce::type_name(&info.ty)
            ))
        })?;
        self.store(slot, v, true);
        Ok(())
    }

    pub fn write_field(&self, slot: Slot, field: Atom, value: Value) -> Result<(), Error> {
        let old = self.get(slot);
        if let Value::Object(group) = &old {
            let s = group.ty().slot(field).ok_or_else(|| Error::new(format!("Cannot assign to \"{field}\"")))?;
            return group.write(s, value);
        }
        let value = match &value {
            Value::Js(js) if matches!(crate::valuetype::get(&old, field), Some(Value::Array(_))) => {
                self.engine().js().list_field(js, field).unwrap_or(value)
            }
            _ => value,
        };
        let new = crate::valuetype::set(&old, field, &value)
            .ok_or_else(|| Error::new(format!("Cannot assign {} to \"{field}\"", crate::coerce::describe(&value))))?;
        self.store(slot, new, true);
        Ok(())
    }

    fn coerce_number(&self, slot: Slot, n: f64) -> Option<f64> {
        match self.0.ty.props[slot].ty {
            PropTy::Native(Ty::Int | Ty::Enum(_)) | PropTy::QmlEnum => Some(f64::from(crate::coerce::to_int32(n))),
            PropTy::Native(Ty::Real) => Some(n),
            _ => None,
        }
    }

    // No filter or callback. Release the slot before anyone is notified.
    fn replace_number(&self, slot: Slot, n: f64) -> Option<bool> {
        if self.0.ty.props[slot].has(flag::ALWAYS | flag::VALUED) || !self.0.natives.get()?.is_empty() {
            return None;
        }
        let mut held = self.0.value_mut(slot)?;
        let Value::Number(old) = &mut *held else { return None };
        let changed = *old != n;
        if changed {
            *old = n;
            self.invalidate_shared(slot);
        }
        Some(changed)
    }

    fn unobserved(&self) -> bool {
        self.0.members.get().is_none_or(|m| m.bindings.borrow().is_empty() && m.listeners.borrow().is_empty())
    }

    /// A numeric loop can preflight an assignment without performing even a same-value write.
    pub(crate) fn silent_number(&self, slot: Slot) -> bool {
        !self.is_destroyed()
            && !self.0.ty.props[slot].has(flag::READONLY | flag::ALIAS | flag::ALWAYS | flag::VALUED)
            && self.unobserved()
            && self.0.extra.borrow().is_none()
            && self.0.natives.get().is_some_and(|n| n.is_empty())
            && self.coerce_number(slot, 0.).is_some()
            && self.untracked_number(slot).is_some()
    }

    /// A JS assignment may stay inside the VM only when it cannot call back.
    pub(crate) fn assign_unobserved_number(&self, slot: Slot, n: f64) -> bool {
        if self.is_destroyed()
            || self.0.ty.props[slot].has(flag::READONLY | flag::ALIAS)
            || !self.unobserved()
            || self.0.extra.borrow().is_some()
        {
            return false;
        }
        self.coerce_number(slot, n).and_then(|n| self.replace_number(slot, n)).is_some()
    }

    fn store(&self, slot: Slot, value: Value, intercept: bool) {
        self.materialize(slot);
        if self.is_destroyed() {
            return;
        }
        if self.0.ty.props[slot].has(flag::ALIAS) {
            if let Some(a) = self.alias(slot)
                && let (Some(t), Some(s)) = (a.obj.upgrade(), a.slot)
            {
                match a.field {
                    Some(f) => drop(t.write_field(s, f, value)),
                    None => t.store(s, value, intercept),
                }
            }
            return;
        }
        if intercept {
            let i = self
                .0
                .extra
                .borrow()
                .iter()
                .flat_map(|e| &e.interceptors)
                .find(|(s, _)| *s == slot as u32)
                .map(|(_, i)| i.clone());
            if let Some(i) = i
                && let Some(act) = i.as_interceptor()
                && act.intercept(&i, self, slot, &value)
            {
                return;
            }
        }
        if let Value::Number(n) = value
            && let Some(changed) = self.replace_number(slot, n)
        {
            if changed && self.0.members.get().is_some_and(|m| !m.listeners.borrow().is_empty()) {
                self.announce(slot);
            }
            return;
        }
        if let Some(old) = self.exchange(slot, value) {
            self.changed(slot, &old);
        }
    }

    /// Stores what the native classes make of `value`. Gives the old value when it changed.
    fn exchange(&self, slot: Slot, mut value: Value) -> Option<Value> {
        if self.is_destroyed() {
            return None;
        }
        for n in self.0.natives.get().into_iter().flatten() {
            value = n.filter(self, slot, value)?;
        }
        let always = self.0.ty.props[slot].has(flag::ALWAYS);
        if self.is_destroyed() {
            return None;
        }
        self.replace_slot(slot, value, always)
    }

    /// A QML property is a strong reference even after conversion from JS to Obj.
    /// Keep the wrapper identity for weak keys until the slot changes or its owner dies.
    fn replace_slot(&self, slot: Slot, value: Value, always: bool) -> Option<Value> {
        let target = match &value {
            Value::Object(o)
                if o != self
                    && !o.is_destroyed()
                    && (o.is_script_owned()
                        || matches!(self.ty().props[slot].default, crate::types::Def::Declared)) =>
            {
                Some(o.clone())
            }
            _ => None,
        };
        let old = {
            if let Some(mut held) = self.0.value_mut(slot) {
                if !always && held.same(&value) {
                    return None;
                }
                std::mem::replace(&mut *held, value)
            } else {
                let old = self
                    .ty()
                    .shared_default(slot)
                    .cloned()
                    .unwrap_or_else(|| initial_for(self, slot, &self.ty().props[slot]));
                if !always && old.same(&value) {
                    return None;
                }
                if let Some(cell) = self.0.members.slot(slot) {
                    cell.replace(Some(value));
                } else {
                    *self.0.slots.borrow_mut().entry(slot, self.ty().props.len()) = Some(value);
                }
                old
            }
        };
        self.invalidate_shared(slot);
        if matches!(old, Value::Object(_))
            && let Some(extra) = self.0.extra.borrow_mut().as_mut()
        {
            extra.pins.retain(|(s, _)| *s != slot);
        }
        if let Some(target) = target
            && let Some(pin) = self.engine().js().pin_object(self, &target)
        {
            self.extra_mut().pins.push((slot, pin));
        }
        Some(old)
    }

    /// Stores without telling anyone, for native state kept in a slot.
    pub fn set_quiet(&self, slot: Slot, value: impl Into<Value>) {
        if !self.is_destroyed() {
            self.replace_slot(slot, value.into(), true);
        }
    }

    fn changed(&self, slot: Slot, old: &Value) {
        self.engine().notify(|| self.each_native(|n| n.changed(self, slot, old)));
        self.announce(slot);
    }

    pub(crate) fn give_custom(&self, name: Atom, value: crate::create::CustomValue, pos: Pos) {
        // The most derived class that takes any.
        if let Some(n) = self.0.natives.get().and_then(|n| n.last()) {
            n.custom_at(self, name, value, pos);
        }
    }

    /// Code gave the object a parent: `createObject(parent)`.
    pub(crate) fn adopted(&self, parent: &Self) {
        self.each_native(|n| n.adopted(self, parent));
    }

    /// Whether a native class kept an object given to a list property for itself.
    pub(crate) fn take_component(&self, slot: Slot, recipe: &crate::Recipe) -> bool {
        self.0.natives.get().is_some_and(|n| n.iter().rev().any(|n| n.init_component(self, slot, recipe)))
    }

    pub(crate) fn take_append(&self, slot: Slot, item: &Self) -> bool {
        self.0.natives.get().is_some_and(|n| n.iter().rev().any(|n| n.append(self, slot, item)))
    }

    pub fn list_changed(&self, slot: Slot) {
        self.each_native(|n| n.list_changed(self, slot));
        self.announce(slot);
    }

    /// Tells a slot's readers and change handlers.
    pub fn announce(&self, slot: Slot) {
        if self.0.ty.props[slot].has(flag::VALUED) {
            return self.emit(SigId::changed(slot), &[self.get(slot)]);
        }
        self.emit(SigId::changed(slot), &[]);
    }

    fn listen(&self, signal: SigId, id: u64, l: Listener) -> bool {
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| {
            c.connections += 1;
            match &l {
                Listener::Reader(_) | Listener::Shared(_) => c.readers += 1,
                Listener::Qml { .. } => c.qml_handlers += 1,
                Listener::Alias(_) => c.aliases += 1,
                Listener::Native(_) => c.native_handlers += 1,
                Listener::Js(_) => c.js_handlers += 1,
            }
        });
        let mut all = self.members().listeners.borrow_mut();
        match all.binary_search_by_key(&signal, |(s, _)| *s) {
            Ok(i) => {
                Rc::make_mut(&mut all[i].1).push((id, l));
                all[i].1.len() == 1
            }
            Err(i) => {
                all.insert(i, (signal, self.engine().buffers().listener(id, l)));
                true
            }
        }
    }

    pub(crate) fn add_reader(&self, slot: Slot, b: &Handle) {
        let id = if self.ty().singleton { self.engine().next_id() } else { 0 };
        self.listen(SigId::changed(slot), id, Listener::Reader(b.downgrade()));
    }

    pub(crate) fn remove_reader(&self, slot: Slot, b: &Record) {
        let Some(m) = self.0.members.get() else { return };
        let mut all = m.listeners.borrow_mut();
        if let Ok(i) = all.binary_search_by_key(&SigId::changed(slot), |(s, _)| *s) {
            let list = Rc::make_mut(&mut all[i].1);
            // The newest are the likeliest to go.
            if let Some(at) = list.iter().rposition(
                |(_, l)| matches!(l, Listener::Reader(w) if w.upgrade().is_none_or(|reader| std::ptr::eq(&*reader, b))),
            ) {
                list.remove(at);
            }
        }
    }

    // Shared destinations and ordinary readers are interleaved using the
    // connection numbers. Only singleton reads need numbers.
    fn shared_list(&self, slot: Slot) -> Option<Rc<Readers>> {
        self.listeners(SigId::changed(slot))?.iter().find_map(|(_, l)| match l {
            Listener::Shared(group) => Some(group.clone()),
            _ => None,
        })
    }

    pub(crate) fn shared_readers(&self, slot: Slot) -> Rc<Readers> {
        self.shared_list(slot).unwrap_or_else(|| {
            let group = Rc::new(Readers::default());
            self.listen(SigId::changed(slot), 0, Listener::Shared(group.clone()));
            group
        })
    }

    fn invalidate_shared(&self, slot: Slot) {
        if self.ty().singleton
            && let Some(list) = self.shared_list(slot)
        {
            list.changed()
        }
    }

    pub(crate) fn bind_shared(&self, node: &Rc<Shared>) {
        self.unbind(node.slot, None);
        let m = self.members();
        m.bound.set(m.bound.get() | Members::bit(node.slot));
        m.bindings.borrow_mut().push(Installed::Shared(node.clone(), 0));
    }

    pub(crate) fn start_shared(&self, node: &Rc<Shared>) {
        let Some(m) = self.0.members.get() else { return };
        let Some(id) = m.bindings.borrow_mut().iter_mut().find_map(|b| {
            if let Installed::Shared(current, id) = b
                && *id == 0
                && Rc::ptr_eq(current, node)
            {
                *id = node.join(self);
                return Some(*id);
            }
            None
        }) else {
            return;
        };
        node.deliver(self, id);
    }

    pub(crate) fn has_shared(&self, slot: Slot, id: u64) -> bool {
        self.0.members.get().is_some_and(|m| {
            m.bindings.borrow().iter().any(|b| matches!(b,Installed::Shared(node,n) if *n==id && node.slot==slot))
        })
    }

    // Bindings

    pub fn bind(&self, slot: Slot, field: Option<Atom>, b: Rc<Binding>) {
        self.bind_handle(slot, field, Handle::One(b));
    }

    pub(crate) fn bind_handle(&self, slot: Slot, field: Option<Atom>, b: Handle) {
        self.unbind(slot, field);
        let m = self.members();
        m.bound.set(m.bound.get() | Members::bit(slot));
        m.bindings.borrow_mut().push(Installed::Local((slot as u32, field), b));
    }

    /// Drops the binding on a slot. For a whole value its fields' bindings go too.
    pub fn unbind(&self, slot: Slot, field: Option<Atom>) {
        self.materialize(slot);
        if self.0.ty.props[slot].has(flag::ALIAS) {
            // The binding is its target's.
            if let Some(Alias { obj, slot: Some(at), field: part }) = self.alias(slot)
                && let Some(target) = obj.upgrade()
            {
                target.unbind(at, part.or(field));
            }
            return;
        }
        let Some(m) = self.0.members.get() else { return };
        if m.bound.get() & Members::bit(slot) == 0 {
            return;
        }
        let mut gone: SmallVec<[Handle; 2]> = SmallVec::new();
        m.bindings.borrow_mut().retain(|entry| {
            let (s, f) = entry.key();
            let hit = s == slot as u32 && (field.is_none() || f == field || f.is_none());
            if hit && let Installed::Local(_, b) = entry {
                gone.push(b.clone());
            }
            !hit
        });
        gone.iter().for_each(|b| b.stop());
    }

    pub fn binding(&self, slot: Slot) -> Option<Rc<Binding>> {
        self.binding_at(slot, None)
    }

    pub fn binding_at(&self, slot: Slot, field: Option<Atom>) -> Option<Rc<Binding>> {
        let m = self.0.members.get()?;
        if m.bound.get() & Members::bit(slot) == 0 {
            return None;
        }
        m.bindings.borrow_mut().iter_mut().find(|b| b.key() == (slot as u32, field)).map(|b| match b {
            Installed::Local(_, b) => b.save(),
            Installed::Shared(node, _) => node.saved(self),
        })
    }

    pub fn intercept(&self, slot: Slot, by: &Self) {
        let target = match self.alias(slot) {
            Some(Alias { obj, slot: Some(s), field: None }) => obj.upgrade().map(|o| (o, s)),
            Some(_) => None,
            None => Some((self.clone(), slot)),
        };
        let Some((obj, slot)) = target else { return };
        obj.materialize(slot);
        if let Some(i) = by.as_interceptor() {
            if !i.is_source() {
                obj.extra_mut().interceptors.push((slot as u32, by.clone()));
            }
            i.attach(by, &obj, slot);
        }
    }

    // Signals

    pub fn connect(&self, signal: SigId, h: Handler) -> u64 {
        let listener = match h {
            Handler::Qml { scope, func } => Listener::Qml { scope, func },
            Handler::Native(f) => Listener::Native(f),
            Handler::Js { f, this } => Listener::Js(Rc::new((f, this))),
        };
        self.connect_listener(signal, listener)
    }

    fn connect_listener(&self, signal: SigId, listener: Listener) -> u64 {
        if let Some(slot) = signal.slot() {
            self.materialize(slot);
        }
        let id = self.0.engine.next_id();
        let first = !self.is_listened(signal);
        self.listen(signal, id, listener);
        if first {
            self.each_native(|n| n.listened(self, signal, true));
        }
        id
    }

    pub fn on(&self, signal: SigId, f: impl Fn(&Self, &[Value]) + 'static) -> u64 {
        self.connect(signal, Handler::Native(Rc::new(f)))
    }

    pub fn disconnect(&self, id: u64) -> bool {
        self.disconnect_where(|_, h, _| h == id)
    }

    pub fn disconnect_where(&self, mut f: impl FnMut(SigId, u64, &Handler) -> bool) -> bool {
        // The predicate can change the connections, even on this signal.
        let Some(m) = self.0.members.get() else { return false };
        let snapshot = m.listeners.borrow().clone();
        let mut removed = false;
        for (signal, list) in snapshot {
            let mut ids = Vec::new();
            for (id, listener) in list.iter() {
                if let Some(h) = listener.handler()
                    && f(signal, *id, &h)
                {
                    ids.push(*id);
                }
            }
            if ids.is_empty() {
                continue;
            }
            let mut all = m.listeners.borrow_mut();
            let Ok(i) = all.binary_search_by_key(&signal, |(s, _)| *s) else { continue };
            let current = Rc::make_mut(&mut all[i].1);
            let before = current.len();
            current.retain(|(id, _)| ids.binary_search(id).is_err());
            if current.len() != before {
                removed = true;
                drop(all);
                if !self.is_listened(signal) {
                    self.each_native(|n| n.listened(self, signal, false));
                }
            }
        }
        removed
    }

    /// Whether anyone handles a signal. Bindings that read the property don't count.
    pub fn is_listened(&self, signal: SigId) -> bool {
        let Some(m) = self.0.members.get() else { return false };
        let all = m.listeners.borrow();
        all.binary_search_by_key(&signal, |(s, _)| *s)
            .is_ok_and(|i| all[i].1.iter().any(|(_, l)| !matches!(l, Listener::Reader(_) | Listener::Shared(_))))
    }

    /// Whether a binding depends on a property. True already while [`crate::Native::read`] answers its first read.
    pub fn is_read(&self, slot: Slot) -> bool {
        self.listeners(SigId::changed(slot)).is_some_and(|l| {
            l.iter().any(|(_, l)| match l {
                Listener::Reader(_) => true,
                Listener::Shared(g) => !g.is_empty(),
                _ => false,
            })
        })
    }

    pub fn emit(&self, signal: SigId, args: &[Value]) {
        if self.is_destroyed() {
            return;
        }
        let Some(list) = self.listeners(signal) else { return };
        let snapshot = if self.ty().singleton {
            signal.slot().and_then(|s| self.shared_list(s)).map(|g| g.snapshot())
        } else {
            None
        };
        let mut shared = snapshot.as_deref().into_iter().flatten().peekable();
        // Direct writes to bindable properties notify aliases before QML change handlers.
        // While bound, the target's own change handler goes first.
        let early = signal.slot().is_some_and(|s| {
            self.ty().props[s].has(flag::BINDABLE)
                && !self.members().bindings.borrow().iter().any(|b| b.key() == (s as u32, None))
        });
        if early {
            for (id, l) in list.iter() {
                if matches!(l, Listener::Alias(_)) && self.has_listener(signal, *id) {
                    self.engine().untracked(|| l.run(self, args));
                }
            }
        }
        for (id, l) in list.iter() {
            while let Some(d) = shared.next_if(|d| d.id < *id) {
                if self.is_destroyed() {
                    return;
                }
                d.notify();
            }
            if self.is_destroyed() {
                return;
            }
            match l {
                Listener::Reader(b) => {
                    if let Some(b) = b.upgrade() {
                        b.dirty(self, signal);
                    }
                }
                Listener::Js(_) | Listener::Shared(_) => {}
                Listener::Alias(_) if early => {}
                _ if self.has_listener(signal, *id) => {
                    self.0.engine.untracked(|| l.run(self, args));
                }
                _ => {}
            }
        }
        for d in shared {
            if self.is_destroyed() {
                return;
            }
            d.notify();
        }
        // What code connected comes last, also what it connected just now.
        let Some(list) = self.listeners(signal) else { return };
        for (id, l) in list.iter() {
            if matches!(l, Listener::Js(_)) && self.has_listener(signal, *id) {
                self.0.engine.untracked(|| l.run(self, args));
            }
        }
    }

    /// Whether anything hears a signal, for one whose arguments take work.
    pub fn is_heard(&self, signal: SigId) -> bool {
        self.listeners(signal).is_some_and(|l| {
            !l.is_empty() && !(l.len() == 1 && matches!(&l[0].1, Listener::Shared(group) if group.is_empty()))
        })
    }

    fn listeners(&self, signal: SigId) -> Option<Listeners> {
        let all = self.0.members.get()?.listeners.borrow();
        let i = all.binary_search_by_key(&signal, |(s, _)| *s).ok()?;
        Some(all[i].1.clone())
    }

    fn has_listener(&self, signal: SigId, id: u64) -> bool {
        let Some(m) = self.0.members.get() else { return false };
        let all = m.listeners.borrow();
        all.binary_search_by_key(&signal, |(s, _)| *s).is_ok_and(|i| all[i].1.iter().any(|(n, _)| *n == id))
    }

    // Ownership

    pub fn parent(&self) -> Option<Self> {
        self.0.parent.borrow().upgrade()
    }

    /// Moves the object under a new owner, which destroys it when it goes.
    pub fn set_parent(&self, parent: Option<&Self>) {
        let old = self.parent();
        if old.as_ref() == parent {
            return;
        }
        if std::iter::successors(parent.cloned(), Obj::parent).any(|o| o == *self) {
            self.warn("Cannot set a parent that would create an ownership cycle");
            return;
        }
        if let Some(p) = old
            && let Some(m) = p.0.members.get()
        {
            m.children.borrow_mut().retain(|c| c != self);
        }
        self.engine().ownership_changed();
        *self.0.parent.borrow_mut() = parent.map(Self::downgrade).unwrap_or_default();
        if let Some(p) = parent {
            p.members().children.borrow_mut().push(self.clone());
            self.set_script_owned(false);
        }
    }

    pub fn owned_children(&self) -> Vec<Self> {
        self.0.members.get().map_or_else(Vec::new, |m| m.children.borrow().clone())
    }

    /// Keeps `o` until this object is destroyed, and destroys it then.
    pub fn own(&self, o: Self) {
        self.engine().ownership_changed();
        self.extra_mut().owned.push(o);
    }

    pub fn set_script_owned(&self, on: bool) {
        if self.0.script_owned.replace(on) != on {
            self.refresh_pins();
        }
    }

    pub(crate) fn refresh_pins(&self) {
        let Some(pins) = self.0.extra.borrow_mut().as_mut().map(|e| std::mem::take(&mut e.pins)) else { return };
        // Keep old pins alive while installing their replacements. Wrapping a target
        // may follow a property back here, where the list is temporarily empty.
        for &(slot, _) in &pins {
            let target = self.stored_obj(slot);
            if let Some(target) = target
                && let Some(pin) = self.engine().js().pin_object(self, &target)
            {
                self.extra_mut().pins.push((slot, pin));
            }
        }
    }

    pub fn is_script_owned(&self) -> bool {
        self.0.script_owned.get()
    }

    /// The object `class.property` reaches on this one, made on first use.
    pub fn attached(&self, class: &'static Class) -> Self {
        if let Some(a) = self.attached_if(class) {
            return a;
        }
        let a = Self::new(&self.0.engine, self.0.engine.native_type(class), self.ctx());
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.attached += 1);
        *a.0.parent.borrow_mut() = self.downgrade();
        self.engine().ownership_changed();
        self.extra_mut().attached.push((class, a.clone()));
        if self.is_complete() {
            a.mark_complete();
        }
        a
    }

    pub fn attached_if(&self, class: &'static Class) -> Option<Self> {
        self.0.extra.borrow().as_ref()?.attached.iter().find(|(c, _)| std::ptr::eq(*c, class)).map(|(_, a)| a.clone())
    }

    pub fn attached_all(&self) -> Vec<Self> {
        self.0.extra.borrow().iter().flat_map(|e| &e.attached).map(|(_, a)| a.clone()).collect()
    }

    /// The scope of code a document declares on this object, once it has any.
    pub fn scope_in(&self, doc: &crate::link::Doc, component: u32) -> Option<Rc<Scope>> {
        self.0
            .members
            .get()?
            .scopes
            .borrow()
            .iter()
            .find(|(c, _)| c.doc() == doc && c.component() == component)
            .map(|(_, s)| s.clone())
    }

    /// The scope code in `ctx` runs in when it belongs to this object.
    pub fn scope(&self, ctx: &Ctx) -> Rc<Scope> {
        let m = self.members();
        let known = m.scopes.borrow().iter().find(|(c, _)| c == ctx).map(|(_, s)| s.clone());
        known.unwrap_or_else(|| {
            let s = Scope::new(&self.0.engine, self, ctx);
            m.scopes.borrow_mut().push((ctx.clone(), s.clone()));
            s
        })
    }

    /// The group object behind a [`Ty::Group`] slot, made on first use.
    pub fn group(&self, slot: Slot) -> Option<Self> {
        let PropTy::Native(Ty::Group(class)) = self.0.ty.props[slot].ty else { return self.obj(slot) };
        if self.is_destroyed() {
            return None;
        }
        if let Some(Value::Object(o)) = self.0.value(slot).as_deref() {
            return Some(o.clone());
        }
        let g = Self::new(&self.0.engine, self.0.engine.native_type(class), self.ctx());
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.groups += 1);
        *g.0.parent.borrow_mut() = self.downgrade();
        self.engine().ownership_changed();
        self.set_quiet(slot, Value::Object(g.clone()));
        g.adopted(self);
        g.0.complete.set(true);
        Some(g)
    }

    /// Whether a group was ever used: unused ones cost nothing.
    pub fn has_group(&self, slot: Slot) -> bool {
        matches!(self.0.value(slot).as_deref(), Some(Value::Object(_)))
    }

    /// Whether a stored list has been created, without creating an empty one.
    pub fn has_list(&self, slot: Slot) -> bool {
        matches!(self.0.value(slot).as_deref(), Some(Value::List(_)))
    }

    pub fn mark_complete(&self) {
        if self.0.complete.replace(true) || self.is_destroyed() {
            return;
        }
        self.each_native(|n| n.complete(self));
        for a in self.attached_all() {
            a.mark_complete();
        }
    }

    /// Destroys at the next turn of the loop, as `object.destroy()`.
    pub fn destroy_later(&self) {
        let me = self.downgrade();
        self.0.engine.later(move || {
            if let Some(o) = me.upgrade() {
                o.destroy();
            }
        });
    }

    /// `destroy(delay)` in code: only for what code made.
    pub(crate) fn destroy_after(&self, ms: f64) -> Result<(), Error> {
        if ms > 0.0 {
            let me = self.downgrade();
            self.0.engine.after(std::time::Duration::from_secs_f64(ms / 1000.0), move || {
                if let Some(o) = me.upgrade() {
                    o.destroy();
                }
            });
        } else {
            self.destroy_later();
        }
        Ok(())
    }

    /// Destroys the object and all it owns, now.
    pub fn destroy(&self) {
        if self.0.destroying.replace(true) {
            return;
        }
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.destroyed += 1);
        if !self.0.dying.get() {
            // All code of the tree ends before the first object goes, so that nothing sees it half gone.
            let tree = self.notify_destruction();
            if self.is_destroyed() {
                return;
            }
            // Mark the entire ownership tree before stopping even the first
            // binding. Dependencies inside it can leave with their sender's
            // listener list. Readers of objects outside it still detach now.
            for o in &tree {
                o.0.dying.set(true);
            }
            for o in &tree {
                let Some(m) = o.0.members.get() else { continue };
                m.stop();
                // Ending a scope invalidates its handle without calling user code.
                for (_, scope) in m.scopes.borrow().iter() {
                    scope.end();
                }
            }
        }
        self.each_native(|n| n.leaving(self));
        if self.0.destroyed.replace(true) {
            return;
        }
        if let Some(p) = self.0.parent.take().upgrade()
            && let Some(m) = p.0.members.get()
        {
            m.children.borrow_mut().retain(|c| c != self);
        }
        self.engine().ownership_changed();
        let extra = self.0.extra.take();
        let _scopes = self.0.members.get().map(|m| m.scopes.take());
        self.each_native(|n| n.destroyed(self));
        let mut children = self.0.members.get().map(|m| m.children.take()).unwrap_or_default();
        children.iter().rev().for_each(Self::destroy);
        if let Some(extra) = &extra {
            extra.owned.iter().for_each(Self::destroy);
            extra.attached.iter().for_each(|(_, a)| a.destroy());
        }
        let listeners = self.0.members.get().map(|m| m.listeners.take());
        for &slot in &self.0.ty.groups {
            let group = self.0.value(slot).as_deref().and_then(Value::as_object);
            if let Some(g) = group {
                g.destroy();
            }
        }
        let slots = std::mem::take(&mut *self.0.slots.borrow_mut());
        self.0.reserved.set(0);
        self.0.ctx.take();
        self.0.own_ctx.take();
        let pool = self.engine().buffers();
        self.0.members.clear_slots();
        pool.release_slots(self.ty(), slots.values);
        if let Some(mut lists) = listeners
            && let Some(m) = self.0.members.get()
        {
            for (_, list) in lists.drain(..) {
                pool.release(list);
            }
            if lists.spilled() && m.listeners.borrow().is_empty() {
                m.listeners.replace(lists);
            }
            children.clear();
            if children.capacity() > 0 && m.children.borrow().is_empty() {
                m.children.replace(children);
            }
        }
    }

    /// Destroys an object that a view or loader made and needs no more. Its `Component.onDestruction` runs now and its
    /// bindings end, but the object itself goes at the next turn of the loop: the code that led here may be its own.
    pub fn retire(&self) {
        if self.is_destroyed() || self.0.dying.get() || self.0.retired.replace(true) {
            return;
        }
        let tree = self.notify_destruction();
        for o in &tree {
            o.0.retired.set(true);
        }
        for o in &tree {
            let Some(m) = o.0.members.get() else { continue };
            m.stop();
        }
        self.destroy_later();
    }

    fn notify_destruction(&self) -> Vec<Self> {
        let mut all = Vec::new();
        self.dying_with(&mut all);
        // Only destruction handlers can have changed ownership during the walk.
        if self.0.engine.about_to_destroy(&all) {
            all.clear();
            self.dying_with(&mut all);
        }
        all
    }

    fn dying_with(&self, all: &mut Vec<Self>) {
        if self.is_destroyed() || self.0.dying.get() {
            return;
        }
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.ownership_visits += 1);
        all.push(self.clone());

        for &slot in &self.0.ty.groups {
            if let Some(Value::Object(g)) = self.0.value(slot).as_deref() {
                g.dying_with(all);
            }
        }
        if let Some(m) = self.0.members.get() {
            for child in m.children.borrow().iter() {
                child.dying_with(all);
            }
        }
        if let Some(extra) = self.0.extra.borrow().as_ref() {
            for owned in &extra.owned {
                owned.dying_with(all);
            }
            for (_, attached) in &extra.attached {
                attached.dying_with(all);
            }
        }
    }

    // By name

    pub(crate) fn lookup(&self, name: Atom) -> Option<Value> {
        self.0.natives.get()?.iter().rev().find_map(|n| n.lookup(self, name))
    }

    /// Gives the object `o` as what `class.property` reaches on it, with a type made at run time.
    pub(crate) fn attach(&self, class: &'static Class, o: Self) {
        *o.0.parent.borrow_mut() = self.downgrade();
        self.engine().ownership_changed();
        self.extra_mut().attached.push((class, o));
    }

    pub fn member(&self, name: Atom) -> Option<Member> {
        self.0.ty.member(name)
    }

    /// The member of that name for code in `ctx`. A document's code sees the properties its own type has, also when
    /// a type made from it declares them again. Methods and signals are always the last declared.
    pub fn member_in(&self, ctx: Option<&Ctx>, name: Atom) -> Option<Member> {
        let last = self.0.ty.member(name);
        if self.0.ty.shadowed.is_empty() || !self.0.ty.shadowed.contains(&name) {
            return last;
        }
        let own = ctx.filter(|c| c.root().as_ref() == Some(self)).and_then(|c| self.0.ty.level(c)?.slot(name));
        own.map_or(last, |s| Some(Member::Prop(s)))
    }

    pub fn get_named(&self, name: &str) -> Option<Value> {
        self.0.ty.slot(Atom::new(name)).map(|s| self.read(s))
    }

    pub fn call_method(&self, index: u32, args: &[Value]) -> Result<Value, Error> {
        self.0.engine.call_method(self, index, args)
    }
}

pub fn accepts_item(ty: &PropTy, item: &Obj) -> bool {
    match ty {
        PropTy::ListOf(want) => Type::accepts(*want, item.ty()),
        PropTy::Native(Ty::List(name)) => name.is_empty() || item.ty().class.is_named(name),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::Empty;

    crate::class! {
        pub DEFAULTS "Defaults": builtin::QT_OBJECT, mod defaults {
            props {
                WIDTH "width": Ty::Real => Def::Num(7.);
                HEIGHT "height": Ty::Real;
                TITLE "title": Ty::String => Def::Str("hint");
                VISIBLE "visible": Ty::Bool => Def::Bool(true);
                OWNER "owner": Ty::Object("");
                LEFT "left": Ty::Edge;
                EXTRA "extra": Ty::Var;
                ITEMS "items": Ty::List("");
            }
        }
    }

    #[test]
    fn default_reads_keep_the_slot_row_empty_and_lists_keep_identity() {
        let e = Engine::new(Empty);
        let o = Obj::new(&e, e.native_type(&DEFAULTS), None);
        for stage in 0..2 {
            assert_eq!(o.stored_num(defaults::WIDTH), 7.);
            assert_eq!(o.num(defaults::HEIGHT), 0.);
            assert_eq!(&*o.string(defaults::TITLE), "hint");
            assert!(o.stored_flag(defaults::VISIBLE));
            assert!(o.flag(defaults::VISIBLE));
            assert!(o.stored_obj(defaults::OWNER).is_none());
            assert!(o.obj(defaults::OWNER).is_none());
            assert!(matches!(o.read(defaults::LEFT), Value::Undefined));
            assert!(matches!(o.read(defaults::EXTRA), Value::Undefined));
            assert!(!o.has_list(defaults::ITEMS));
            assert_eq!(o.0.slots.borrow().values.capacity(), 0, "stage {stage}");
            o.mark_complete();
        }
        let items = o.get(defaults::ITEMS);
        assert!(o.has_list(defaults::ITEMS));
        assert!(items.same(&o.get(defaults::ITEMS)));
        o.set(defaults::WIDTH, 13.);
        assert_eq!(o.num(defaults::WIDTH), 13.);
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn compact_connections_survive_changes_during_emission() {
        assert!(size_of::<(u64, Listener)>() <= 4 * size_of::<u64>());
        let e = Engine::new(Empty);
        let o = Obj::of(&e, &builtin::QT_OBJECT);
        let signal = SigId::changed(0);
        let later = Rc::new(Cell::new(0));
        let remove = later.clone();
        o.on(signal, move |o, _| {
            o.disconnect(remove.get());
        });
        later.set(o.on(signal, |_, _| panic!("already disconnected")));
        o.set(0, "name");
        assert!(o.disconnect_where(|s, _, h| s == signal && matches!(h, Handler::Native(_))));
        assert!(!o.is_heard(signal));
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn plain_leaf_needs_no_relationships() {
        let e = Engine::new(Empty);
        let root = Obj::of(&e, &builtin::QT_OBJECT);
        let leaf = Obj::of(&e, &builtin::QT_OBJECT);
        leaf.set_parent(Some(&root));
        assert_eq!(root.owned_children(), vec![leaf.clone()]);
        leaf.set(0, "child");
        assert!(leaf.owned_children().is_empty());
        assert!(!leaf.is_listened(SigId::changed(0)));
        assert!(leaf.binding(0).is_none());
        assert!(leaf.0.members.get().is_none());
        root.destroy();
        assert!(leaf.is_destroyed());
        assert!(leaf.0.members.get().is_none());
        e.shut_down();
    }

    #[test]
    fn reusing_empty_buffers_does_not_reuse_properties_or_subscriptions() {
        let e = Engine::new(Empty);
        let old = Obj::of(&e, &builtin::QT_OBJECT);
        old.set(0, Value::str("previous"));
        let sig = SigId::changed(0);
        old.on(sig, |_, _| panic!("a handler outlived its sender"));
        let weak = old.downgrade();
        old.destroy();
        assert!(weak.upgrade().is_none());
        assert!(!e.buffers().listeners.borrow().is_empty());
        let next = Obj::of(&e, &builtin::QT_OBJECT);
        assert_ne!(old.id(), next.id());
        assert!(!next.is_heard(sig));
        assert_eq!(&*next.string(0), "");
        next.on(sig, |o, _| o.destroy());
        next.set(0, Value::str("next"));
        assert!(next.is_destroyed());
        e.shut_down();
    }

    #[test]
    fn membership_block_outlives_only_the_last_strong_handle() {
        let e = Engine::new(Empty);
        let first = Obj::of(&e, &builtin::QT_OBJECT);
        let weak = first.downgrade();
        first.on(SigId::changed(0), |_, _| {});
        let n = e.buffers().members.borrow().len();
        first.destroy();
        assert_eq!(e.buffers().members.borrow().len(), n);
        drop(first);
        assert_eq!(e.buffers().members.borrow().len(), n + 1);
        let second = Obj::of(&e, &builtin::QT_OBJECT);
        second.on(SigId::changed(0), |_, _| {});
        assert_eq!(e.buffers().members.borrow().len(), n);
        assert!(weak.upgrade().is_none());
        assert!(!weak.is(&second));
        second.destroy();
        e.shut_down();
    }

    #[test]
    fn reading_defaults_does_not_materialize_slots() {
        let e = Engine::new(Empty);
        let a = Obj::of(&e, &builtin::QT_OBJECT);
        let b = Obj::of(&e, &builtin::QT_OBJECT);
        assert_eq!(&*a.string(0), "");
        assert!(a.0.slots.borrow().values.is_empty());
        a.set(0, Value::str("first"));
        assert_eq!(&*a.string(0), "first");
        assert_eq!(&*b.string(0), "");
        a.destroy();
        b.destroy();
        e.shut_down();
    }

    #[test]
    fn destruction_rechecks_ownership_after_a_handler_moves_children() {
        let e = Engine::new(Empty);
        let root = Obj::of(&e, &DEFAULTS);
        let survivor = Obj::of(&e, &DEFAULTS);
        let added = Obj::of(&e, &DEFAULTS);
        survivor.set_parent(Some(&root));
        let (out, into, owner) = (survivor.clone(), added.clone(), root.downgrade());
        root.attached(&builtin::COMPONENT_ATTACHED).on(builtin::component_attached::DESTRUCTION, move |_, _| {
            out.set_parent(None);
            into.set_parent(owner.upgrade().as_ref());
        });
        root.destroy();
        assert!(!survivor.is_ending());
        assert!(added.is_destroyed());
        survivor.destroy();
        e.shut_down();
    }

    #[test]
    fn retirement_detaches_external_reads_and_drops_internal_lists_together() {
        let e = Engine::new(Empty);
        let root = Obj::of(&e, &DEFAULTS);
        let child = Obj::of(&e, &DEFAULTS);
        child.set_parent(Some(&root));
        let outside = Obj::of(&e, &DEFAULTS);
        let (a, b) = (child.clone(), outside.clone());
        let reader = Binding::new(
            &root,
            defaults::HEIGHT,
            None,
            crate::binding::Source::Native(Box::new(move || {
                a.read(defaults::WIDTH);
                b.read(defaults::WIDTH)
            })),
        );
        let weak = Rc::downgrade(&reader);
        root.bind(defaults::HEIGHT, None, reader.clone());
        reader.run_first();
        drop(reader);
        assert!(outside.is_read(defaults::WIDTH));
        assert!(child.is_read(defaults::WIDTH));
        root.retire();
        assert!(!outside.is_read(defaults::WIDTH));
        assert_eq!(weak.strong_count(), 0);
        outside.set(defaults::WIDTH, 12.);
        assert_eq!(root.num(defaults::HEIGHT), 7.);
        e.poll();
        assert!(child.is_destroyed());
        assert!(child.listeners(SigId::changed(defaults::WIDTH)).is_none());
        outside.destroy();
        e.shut_down();
    }

    #[test]
    fn dropping_an_effect_detaches_its_reader() {
        let e = Engine::new(Empty);
        let o = Obj::of(&e, &builtin::QT_OBJECT);
        for _ in 0..100 {
            let source = o.clone();
            drop(Binding::effect(&o, move || {
                source.read(0);
            }));
        }
        assert_eq!(o.listeners(SigId::changed(0)).map_or(0, |l| l.len()), 0);
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn js_collection_releases_destroyed_objects_and_their_scopes() {
        let e = Engine::new(Empty);
        let url = "file:///Tree.qml";
        e.register_embedded("Local", "Tree", url,
            "import QtQml\nQtObject { id: root; property var data: ({ owner: root }); property string name: objectName + '!' }");
        let mut objects = Vec::new();
        let mut scopes = Vec::new();
        let mut bindings = Vec::new();
        for _ in 0..1000 {
            let o = e.create(url).unwrap();
            objects.push(o.downgrade());
            scopes.push(o.scope(&o.ctx().unwrap()).weak());
            bindings.push(Rc::downgrade(&o.binding(o.ty().slot(Atom::new("name")).unwrap()).unwrap()));
            o.destroy();
        }
        e.poll();
        e.js().collect_garbage();
        // WeakObj::upgrade filters destroyed objects even when something still owns them.
        assert_eq!(objects.iter().filter(|o| o.0.strong_count() > 0).count(), 0);
        assert!(scopes.iter().all(|s| s.strong_count() == 0));
        assert!(bindings.iter().all(|b| b.strong_count() == 0));
        e.shut_down();
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;

    #[test]
    fn sparse_slots_match_a_dense_row_in_declaration_order() {
        for len in [4, 9, 64, 65, 143] {
            let mut slots = Slots::new(len);
            let mut dense = vec![None; len];
            let mut state = 7u32;
            for i in 0..len * 4 {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let slot = if i == 0 { len - 1 } else { state as usize % len };
                assert_eq!(slots.get(slot).map(Value::number), dense[slot]);
                let x = i as f64;
                *slots.entry(slot, len) = Some(Value::Number(x));
                dense[slot] = Some(x);
                let present = (0..len).filter_map(|s| Some((s, slots.get(s)?.number())));
                assert!(present.eq(dense.iter().enumerate().filter_map(|(s, n)| Some((s, (*n)?)))));
            }
        }
    }
}

#[cfg(test)]
mod shared_tests {
    use super::*;
    use crate::engine::tests::Empty;

    #[test]
    fn one_subscription_delivers_in_connection_order_and_respects_unbind() {
        let engine = Engine::new(Empty);
        engine.on_warning(|e| panic!("{e}"));
        engine.register_embedded(
            "Local",
            "Theme",
            "file:///Theme.qml",
            "pragma Singleton\nimport QtQml\nQtObject { property real gap: 4 }",
        );
        let url = "file:///Row.qml";
        engine.register_embedded("Local","Row",url,
            "import QtQml\nimport Local\nQtObject { property QtObject theme: Theme; property real gap: Theme.gap; property real offset: gap + 1 }");
        let a = engine.create(url).unwrap();
        let source = a.get_named("theme").unwrap().as_object().unwrap();
        let input = source.ty().slot(Atom::new("gap")).unwrap();
        let slot = a.ty().slot(Atom::new("gap")).unwrap();
        let log = Rc::new(RefCell::new(Vec::new()));
        let listen = |o: &Obj, s, name| {
            let log = log.clone();
            o.on(SigId::changed(s), move |_, _| log.borrow_mut().push(name));
        };
        listen(&a, slot, "a");
        assert_eq!(source.listeners(SigId::changed(input)).unwrap().len(), 1);
        listen(&source, input, "middle");
        let b = engine.create(url).unwrap();
        listen(&b, slot, "b");
        assert_eq!(source.listeners(SigId::changed(input)).unwrap().len(), 2);
        assert_eq!(b.get_named("offset").unwrap().number(), 5.);
        source.set(input, 9.);
        assert_eq!(&*log.borrow(), &["a", "middle", "b"]);
        let c = engine.create(url).unwrap();
        assert_eq!(c.num(slot), 9.);
        assert_eq!(source.listeners(SigId::changed(input)).unwrap().len(), 2);
        let saved = b.binding(slot).unwrap();
        b.assign(slot, Value::Number(27.)).unwrap();
        a.destroy();
        log.borrow_mut().clear();
        source.set(input, 12.);
        assert_eq!(&*log.borrow(), &["middle"]);
        assert_eq!(b.num(slot), 27.);
        assert_eq!(c.num(slot), 12.);
        saved.restore();
        assert_eq!(b.num(slot), 12.);
        c.destroy();
        b.destroy();
        assert!(!source.is_read(input));
        engine.shut_down();
    }
}

#[cfg(test)]
mod lazy_tests {
    use super::*;
    use crate::engine::tests::Empty;

    fn row() -> (Engine, Obj, Slot, Slot) {
        let engine = Engine::new(Empty);
        engine.on_warning(|e| panic!("{e}"));
        let url = "file:///Lazy.qml";
        engine.register_embedded(
            "Local",
            "Lazy",
            url,
            r#"import QtQml
            QtObject {
                property real amount: 3
                property real offset: amount * 2
                property int which: 0
            }"#,
        );
        let o = engine.create(url).unwrap();
        let slot = |name| o.ty().slot(Atom::new(name)).unwrap();
        let (x, y) = (slot("amount"), slot("offset"));
        assert!(matches!(o.waiting(y),Some(Pending::Local(b)) if b.deferred()));
        assert!(o.0.slots.borrow().get(y).is_none());
        (engine, o, x, y)
    }

    #[test]
    fn deferred_until_read_or_observed() {
        let (e, o, x, y) = row();
        o.set(x, 8.);
        assert!(o.0.slots.borrow().get(y).is_none());
        assert_eq!(o.num(y), 16.);
        assert_eq!(o.0.deferred.get(), 0);
        o.set(x, 11.);
        assert_eq!(o.num(y), 22.);
        o.destroy();
        e.shut_down();

        let (e, o, x, y) = row();
        let seen = Rc::new(RefCell::new(vec![]));
        let copy = seen.clone();
        o.on(SigId::changed(y), move |o, _| copy.borrow_mut().push(o.num(y)));
        assert!(seen.borrow().is_empty());
        o.set(x, 7.);
        assert_eq!(&*seen.borrow(), &[14.]);
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn deferred_inputs_in_grouped_updates_keep_the_previous_result_until_notified() {
        let (e, o, x, y) = row();
        let which = o.ty().slot(Atom::new("which")).unwrap();
        let before = Rc::new(Cell::new(0.));
        let copy = before.clone();
        o.on(SigId::changed(which), move |o, _| copy.set(o.num(y)));
        o.set_together(&[(which, Value::Number(1.)), (x, Value::Number(9.))]);
        assert_eq!(before.get(), 6.);
        assert_eq!(o.num(y), 18.);
        o.destroy();
        e.shut_down();
    }
}

#[cfg(test)]
mod block_tests {
    use super::*;
    use crate::engine::tests::Empty;

    #[test]
    fn saved_and_reparented_bindings_outlive_siblings() {
        let engine = Engine::new(Empty);
        engine.on_warning(|e| panic!("{e}"));
        let url = "file:///Grouped.qml";
        engine.register_embedded(
            "Local",
            "Grouped",
            url,
            r#"import QtQml
        QtObject {
            property int first: 5
            property int second: first + 2
            property int third: first + 3
            property QtObject child: QtObject {
                property int later
                property int amount: 4
                property int offset: amount * 3
                property int next: amount + 9
            }
        }"#,
        );
        let warm = engine.create(url).unwrap();
        let parent = engine.create(url).unwrap();
        let child = parent.get_named("child").unwrap().as_object().unwrap();
        let slot = |name| child.ty().slot(Atom::new(name)).unwrap();
        let (x, y, z) = (slot("amount"), slot("offset"), slot("next"));
        assert!(
            child
                .members()
                .bindings
                .borrow()
                .iter()
                .all(|entry| matches!(entry, Installed::Local(_, Handle::Many(..))))
        );
        let saved = child.binding(y).unwrap();
        assert!(Rc::ptr_eq(&saved, &child.binding(y).unwrap()));
        assert!(child.0.members.slot(x).is_some());
        assert!(child.0.slots.borrow().get(x).is_none());
        let extra = slot("later");
        assert!(child.0.members.slot(extra).is_none());
        child.set(extra, 82.);
        assert_eq!(child.num(extra), 82.);
        let Relations::Row(block, _) = &child.0.members else { panic!("expected a block") };
        let weak = Rc::downgrade(block);
        child.assign(y, Value::Number(99.)).unwrap();
        child.set_parent(Some(&warm));
        parent.destroy();
        drop(parent);
        child.set(x, 7.);
        assert_eq!(child.num(y), 99.);
        assert_eq!(child.num(z), 16.);
        assert_eq!(saved.preview().unwrap().number(), 21.);
        saved.restore();
        assert_eq!(child.num(y), 21.);
        child.set(x, 2.);
        assert_eq!(child.num(y), 6.);
        assert_eq!(child.num(z), 11.);
        warm.destroy();
        drop(child);
        assert!(saved.preview().is_err());
        drop(saved);
        engine.poll();
        engine.js().collect_garbage();
        assert!(weak.upgrade().is_none());
        // Even abandoning an instance without destroy() must release the
        // children and bindings held through the shared allocation.
        let last = engine.create(url).unwrap();
        let Relations::Row(block, _) = &last.0.members else { panic!("expected a block") };
        let weak = Rc::downgrade(block);
        drop(last);
        engine.poll();
        engine.js().collect_garbage();
        assert!(weak.upgrade().is_none());
        engine.shut_down();
    }
}
