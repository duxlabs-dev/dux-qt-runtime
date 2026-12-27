//! Objects: a type, a row of slots, and who listens to them.

use std::cell::{Cell, OnceCell, Ref, RefCell, RefMut};
use std::collections::VecDeque;
use std::fmt;
use std::num::NonZeroU16;
use std::rc::{Rc, Weak};

use dux_qml::unit::Pos;
use smallvec::SmallVec;

use crate::atom::Atom;
use crate::binding::{
    Binding, Block, Code, Handle, LONG, Long, Pending, Readers, Record, Shared, WeakHandle, from_ends, place,
};
use crate::builtin;
use crate::context::{Ctx, Scope};
use crate::engine::Engine;
use crate::error::Error;
use crate::types::{Brief, Class, Interceptor, Member, Native, PropTy, SigId, Slot, Ty, Type, flag, initial_for};
use crate::value::Value;

/// A QML object. Cloning gives another handle to the same one. A destroyed object stays valid memory whose
/// properties read as `undefined` and ignore writes.
#[derive(Clone)]
pub struct Obj(Rc<Inner>);

#[derive(Clone, Default)]
pub struct WeakObj(Weak<Inner>);

// A few settings far apart in a large type shouldn't allocate a Value for
// every intervening property. Keep the first 128 in slot order with no gaps.
// The rest follow directly, so an indexed access costs at most two
// population counts. Small types and very wide rows use a direct index throughout.
#[derive(Default)]
struct Slots {
    present: [u64; 2],
    values: Vec<Option<Value>>,
}

impl Slots {
    fn new(count: usize) -> Self {
        Self { present: [if (9..=192).contains(&count) { 0 } else { u64::MAX }; 2], values: Vec::new() }
    }

    /// The place of the slot, or the one it would have.
    #[inline(always)]
    fn index(&self, slot: Slot) -> Result<usize, usize> {
        let [low, high] = self.present;
        let (word, before) = match slot {
            0..64 => (low, 0),
            64..128 => (high, low.count_ones()),
            _ => return Ok((low.count_ones() + high.count_ones()) as usize + (slot - 128)),
        };
        let bit = 1u64 << (slot & 63);
        let at = (before + (word & (bit - 1)).count_ones()) as usize;
        if word & bit != 0 { Ok(at) } else { Err(at) }
    }

    #[inline]
    fn get(&self, slot: Slot) -> Option<&Value> {
        self.values.get(self.index(slot).ok()?)?.as_ref()
    }

    #[inline]
    fn get_mut(&mut self, slot: Slot) -> Option<&mut Value> {
        let i = self.index(slot).ok()?;
        self.values.get_mut(i)?.as_mut()
    }

    fn entry(&mut self, slot: Slot, count: usize) -> &mut Option<Value> {
        let i = match self.index(slot) {
            Ok(i) => {
                if i >= self.values.len() {
                    self.values.resize_with(if count <= 8 { count } else { i + 1 }, || None);
                }
                i
            }
            Err(i) => {
                if self.values.len() == self.values.capacity() && !self.values.is_empty() {
                    // An object soon has all that it will, and there are many of them.
                    self.values.reserve_exact((self.values.len() / 4).max(4));
                }
                self.values.insert(i, None);
                self.present[slot >> 6] |= 1 << (slot & 63);
                i
            }
        };
        &mut self.values[i]
    }
}

#[derive(Default)]
struct Contexts {
    /// Where the object was written.
    outer: Option<Ctx>,
    /// The instance of the document that is its type, if any.
    own: Option<Ctx>,
}

struct Inner {
    engine: Engine,
    /// Unique for the life of the process.
    id: u64,
    ty: Rc<Type>,
    slots: RefCell<Slots>,
    /// One for each class with `state`, base first.
    natives: OnceCell<Natives>,
    members: Relations,
    /// Slots with bindings that may still wait for their first run. A bit goes once a look finds none of its slots.
    /// Every read asks, so it lies in the object itself.
    waiting: Slotted,
    parent: RefCell<WeakObj>,
    contexts: RefCell<Contexts>,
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
    /// A late signal delivery pass is only needed after the first JS connection.
    js_connected: Cell<bool>,
    /// The engine knows properties of documents that hold it.
    held: Cell<bool>,
    deferred: Cell<u32>,
    /// No QML parent and no native owner: it goes when JavaScript lets go of it.
    script_owned: Cell<bool>,
    /// Its number among the objects JavaScript holds, plus one.
    pub(crate) js: Cell<u32>,
    /// JavaScript holds functions of it.
    functions: Cell<bool>,
}

type Natives = SmallVec<[Rc<dyn Native>; 2]>;
/// The type they are for, which can't be another at the same address, and those of its classes that can be used again.
type SpareNatives = (Weak<Type>, SmallVec<[Option<Rc<dyn Native>>; 2]>);

// A leaf with only literal properties needs none of this. Keep its slots
// inline and allocate the rest together when the first relationship is made.
#[derive(Default)]
struct Members {
    /// Negative lookup filter. A collision just falls through to a slot scan.
    bound: Slotted,
    /// By slot, and by field for a value type's: `font.bold`.
    bindings: RefCell<Bindings>,
    /// By signal, and for each in the order they were connected, as Qt runs them: a binding that reads a slot
    /// listens to its change signal.
    listeners: RefCell<SmallVec<[Subscribers; 2]>>,
    /// The slots whose change signals are in there. The last bit is for all from there on, and stays.
    changes: Slotted,
    scopes: RefCell<Scopes>,
    children: RefCell<Vec<Obj>>,
    /// Of the object that was here before, for the next one. Only in a row that is reused.
    natives: RefCell<Option<SpareNatives>>,
}

/// A set of slots, exact for all but the largest types.
#[derive(Default)]
struct Slotted([Cell<u64>; 2]);

impl Slotted {
    /// How many slots have a bit to themselves.
    const SLOTS: usize = 128;

    #[inline(always)]
    fn half(&self, slot: Slot) -> &Cell<u64> {
        &self.0[(slot >> 6) & 1]
    }

    #[inline(always)]
    fn has(&self, slot: Slot) -> bool {
        self.half(slot).get() >> (slot & 63) & 1 != 0
    }

    #[inline]
    fn add(&self, slot: Slot) {
        let half = self.half(slot);
        half.set(half.get() | 1 << (slot & 63));
    }

    #[inline]
    fn remove(&self, slot: Slot) {
        let half = self.half(slot);
        half.set(half.get() & !(1 << (slot & 63)));
    }

    /// How many there are from `slot` on.
    #[inline]
    fn count_from(&self, slot: Slot) -> usize {
        let [low, high] = [self.0[0].get(), self.0[1].get()];
        let count = if slot >= 64 {
            (high >> (slot & 63)).count_ones()
        } else if high == 0 {
            (low >> slot).count_ones()
        } else {
            (low >> slot).count_ones() + high.count_ones()
        };
        count as usize
    }

    fn is_empty(&self) -> bool {
        self.0.iter().all(|half| half.get() == 0)
    }

    fn clear(&self) {
        self.0.iter().for_each(|half| half.set(0));
    }
}

impl Members {
    /// The first slot that has no bit to itself in `changes`.
    const BEYOND: Slot = Slotted::SLOTS - 1;

    fn signal_index(&self, all: &[Subscribers], signal: SigId) -> Result<usize, usize> {
        // Change signals sort after named signals. Count from the end so we
        // need neither the number of named signals nor a table of offsets.
        if let Some(slot @ 0..Self::BEYOND) = signal.slot()
            && !self.changes.has(Self::BEYOND)
        {
            let at = all.len() - self.changes.count_from(slot);
            return if self.changes.has(slot) { Ok(at) } else { Err(at) };
        }
        all.binary_search_by_key(&signal, Subscribers::signal)
    }

    #[inline(always)]
    fn insert(&self, all: &mut SmallVec<[Subscribers; 2]>, at: usize, signal: SigId, first: Subscribers) {
        if at == all.len() {
            all.push(first);
        } else {
            all.insert(at, first);
        }
        if let Some(slot) = signal.slot() {
            self.changes.add(slot.min(Self::BEYOND));
        }
    }

    /// The bytes its lists and the native state hold on the heap.
    fn spilled(&mut self) -> usize {
        fn of<A: smallvec::Array>(v: &SmallVec<A>) -> usize {
            if v.spilled() { v.capacity() * size_of::<A::Item>() } else { 0 }
        }
        of(self.bindings.get_mut())
            + of(self.listeners.get_mut())
            + of(self.scopes.get_mut())
            + self.children.get_mut().capacity() * size_of::<Obj>()
            + self
                .natives
                .get_mut()
                .as_ref()
                .map_or(0, |(_, n)| n.iter().flatten().map(|n| 16 + size_of_val(&**n)).sum())
    }

    fn take_listeners(&self) -> SmallVec<[Subscribers; 2]> {
        self.changes.clear();
        self.listeners.take()
    }

    // Keep the existing handles until destroy() after the frame. Shared
    // destinations have their own ordered subscriptions and leave now.
    fn silence(&self) {
        if self.bound.is_empty() {
            return;
        }
        self.bindings.borrow_mut().retain(|entry| match entry {
            Installed::Local(_, b) => {
                b.silence();
                true
            }
            _ => false,
        });
    }

    fn stop(&self) {
        // No binding installed, or the whole instance was already retired.
        if self.bound.is_empty() {
            return;
        }
        self.bound.clear();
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
    inputs: usize,
    uses: Cell<u32>,
    /// An object had to keep a value beside its row.
    missed: Cell<bool>,
}

#[derive(Default)]
struct Position {
    mask: u128,
    /// Slots with a value that `mask` doesn't have.
    missed: Cell<u128>,
    object: Option<usize>,
    start: usize,
    // Only capacity hints. Other instances may install different handlers,
    // override a binding, or attach another child.
    bindings: u16,
    signals: u16,
    children: u16,
    scopes: u16,
}

impl Position {
    fn members(&self) -> Option<Members> {
        self.object?;
        Some(Members {
            bindings: RefCell::new(Bindings::with_capacity(self.bindings.into())),
            listeners: RefCell::new(SmallVec::with_capacity(self.signals.into())),
            children: RefCell::new(Vec::with_capacity(self.children.into())),
            scopes: RefCell::new(Scopes::with_capacity(self.scopes.into())),
            ..Members::default()
        })
    }
}

impl Layout {
    pub fn object_count(&self) -> usize {
        self.positions.len()
    }

    /// For the next row, now and then with what earlier ones missed: the size of an item is only
    /// written once it is shown, after the layout was learned.
    pub fn next(self: &Rc<Self>) -> Rc<Self> {
        let uses = self.uses.get().saturating_add(1);
        self.uses.set(uses);
        if !self.missed.get() || !uses.is_power_of_two() {
            return self.clone();
        }
        let mut slots = 0;
        let positions = self
            .positions
            .iter()
            .map(|p| {
                let mask = p.mask | p.missed.get();
                let start = slots;
                slots += mask.count_ones() as usize;
                Position { mask, start, missed: Cell::default(), ..*p }
            })
            .collect();
        Rc::new(Self { positions, slots, uses: self.uses.clone(), missed: Cell::default(), ..**self })
    }

    pub fn learn<'a>(objects: impl Iterator<Item = &'a Obj>, queues: [usize; 4], inputs: usize) -> Rc<Self> {
        let mut layout = Self { queues, inputs, ..Self::default() };
        layout.positions = objects
            .map(|obj| {
                let mut pos = Position { start: layout.slots, ..Position::default() };
                // Literal leaves don't need the relationship tables.
                if let Some(m) = obj.0.members.get() {
                    pos.object = Some(layout.objects);
                    let count = |n: usize| u16::try_from(n).unwrap_or_default();
                    pos.bindings = count(m.bindings.borrow().len());
                    pos.signals = count(m.listeners.borrow().len());
                    pos.children = count(m.children.borrow().len());
                    pos.scopes = count(m.scopes.borrow().len());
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
    bytes: usize,
}

/// The empty buffers of rows that ended, for the next ones made by the same plan.
#[derive(Default)]
struct Spares {
    /// The oldest first.
    all: VecDeque<Spare>,
    bytes: usize,
}

impl Spares {
    /// For all together. A row of a rich list takes some fifty kilobytes, and a scroll exchanges a few at a time.
    const ROOM: usize = 512 * 1024;

    fn take(&mut self, layout: &Rc<Layout>, records: usize) -> Option<Spare> {
        let is = |s: &Spare| std::ptr::eq(s.layout.as_ptr(), Rc::as_ptr(layout)) && s.records.len() == records;
        let spare = self.all.remove(self.all.iter().rposition(is)?)?;
        self.bytes -= spare.bytes;
        Some(spare)
    }

    fn put(&mut self, spare: Spare) {
        self.bytes += spare.bytes;
        self.all.push_back(spare);
        while self.bytes > Self::ROOM
            && let Some(old) = self.all.pop_front()
        {
            self.bytes -= old.bytes;
        }
    }
}

impl Rows {
    pub fn inputs(&self) -> usize {
        self.layout.inputs
    }

    pub fn new(engine: &Engine, layout: &Rc<Layout>, n: usize) -> (Self, Records) {
        let spare = engine.buffers().spares.borrow_mut().take(layout, n);
        let (members, slots, records) = if let Some(spare) = spare {
            (spare.members, spare.slots, spare.records)
        } else {
            let mut members = Vec::with_capacity(layout.objects);
            members.extend(layout.positions.iter().filter_map(Position::members));
            (
                members.into_boxed_slice(),
                (0..layout.slots).map(|_| RefCell::default()).collect(),
                (0..n).map(|_| OnceCell::new()).collect(),
            )
        };
        (Self { engine: engine.downgrade(), layout: layout.clone(), members, slots }, records)
    }

    pub fn recycle(mut self, mut records: Records) {
        let Some(engine) = self.engine.upgrade() else { return };
        for b in &mut records {
            drop(b.take());
        }
        // All object identities are gone, even if JS or a saved binding
        // delayed the release. Only empty buffers stay.
        let mut bytes = size_of_val(&*records) + size_of_val(&*self.members) + size_of_val(&*self.slots);
        for m in &mut self.members {
            bytes += m.spilled();
            debug_assert!(
                m.bindings.get_mut().is_empty()
                    && m.listeners.get_mut().is_empty()
                    && m.scopes.get_mut().is_empty()
                    && m.children.get_mut().is_empty()
            );
        }
        debug_assert!(self.slots.iter_mut().all(|v| v.get_mut().is_none()));
        // Nobody makes rows by a layout that only this one still has. And a list that was once very long
        // isn't worth the room of many rows.
        if Rc::strong_count(&self.layout) > 1 && bytes <= Spares::ROOM / 4 {
            let layout = Rc::downgrade(&self.layout);
            let spare = Spare { layout, records, members: self.members, slots: self.slots, bytes };
            engine.buffers().spares.borrow_mut().put(spare);
        }
    }
}

enum Relations {
    Local(OnceCell<Box<Members>>),
    Row(Rc<Block>, Place),
}

/// What reading a value takes of the [`Position`], which is four loads away. Every object has room for it, so it is
/// packed: the few objects past those numbers keep their own lists.
struct Place {
    mask: [u64; 2],
    start: u32,
    /// Plus one.
    members: NonZeroU16,
    index: u16,
}

impl Place {
    fn new(rows: &Rows, index: usize) -> Option<Self> {
        let pos = rows.layout.positions.get(index)?;
        Some(Self {
            mask: [pos.mask as u64, (pos.mask >> 64) as u64],
            start: pos.start.try_into().ok()?,
            members: u16::try_from(pos.object? + 1).ok()?.try_into().ok()?,
            index: index.try_into().ok()?,
        })
    }

    #[inline]
    fn find(&self, slot: Slot) -> Option<usize> {
        let [low, high] = self.mask;
        let (mask, before) = match slot {
            0..64 => (low, 0),
            64..128 => (high, low.count_ones()),
            _ => return None,
        };
        let bit = 1 << (slot & 63);
        (mask & bit != 0).then(|| (self.start + before + (mask & (bit - 1)).count_ones()) as usize)
    }
}

impl Relations {
    fn row(&self) -> Option<(&Rows, &Position)> {
        let Self::Row(block, place) = self else { return None };
        let rows = block.rows.as_ref()?;
        Some((rows, &rows.layout.positions[usize::from(place.index)]))
    }

    #[inline]
    fn get(&self) -> Option<&Members> {
        match self {
            Self::Local(m) => m.get().map(Box::as_ref),
            Self::Row(block, place) => Some(&block.rows.as_ref()?.members[usize::from(place.members.get()) - 1]),
        }
    }

    #[inline]
    fn slot(&self, slot: Slot) -> Option<&RefCell<Option<Value>>> {
        let Self::Row(block, place) = self else { return None };
        let at = place.find(slot)?;
        Some(&block.rows.as_ref()?.slots[at])
    }

    fn note_missed(&self, slot: Slot) {
        if let Some((rows, pos)) = self.row()
            && let Some(bit) = 1u128.checked_shl(slot as u32)
        {
            pos.missed.set(pos.missed.get() | bit);
            rows.layout.missed.set(true);
        }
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
                if self.destroyed.get()
                    && let Some(natives) = self.natives.take()
                {
                    let renewed = |mut n: Rc<dyn Native>| Rc::get_mut(&mut n)?.renew().then_some(n);
                    m.natives.replace(Some((Rc::downgrade(&self.ty), natives.into_iter().map(renewed).collect())));
                }
                m.stop();
                if !m.listeners.borrow().is_empty() {
                    drop(m.take_listeners());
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
        m.bound.clear();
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
    Roles(Rc<crate::models::delegates::RoleLinks>),
    // No change can wake this binding. A state can still save and restore it.
    Recipe(Rc<Scope>, Rc<Code>),
    // Zero until this destination's turn in the creation order.
    Shared(Rc<Shared>, u64),
}

impl Installed {
    fn covers(&self, key: BindKey) -> bool {
        match self {
            Self::Roles(links) => key.1.is_none() && links.has(key.0 as Slot),
            _ => self.key() == Some(key),
        }
    }

    fn key(&self) -> Option<BindKey> {
        Some(match self {
            Self::Roles(_) => return None,
            Self::Local(key, _) => *key,
            Self::Recipe(_, code) => (code.slot as u32, code.field),
            Self::Shared(node, _) => (node.slot as u32, None),
        })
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
type ReaderList = Rc<SmallVec<[WeakHandle; 3]>>;

// A binding read needs neither a connection id nor a callback. Keep the first weak
// reference in the signal table itself. Only signals with handlers need the
// ordered, mixed representation. All forms can be snapshotted for reentry.
#[derive(Clone)]
enum Subscribers {
    One(SigId, Weak<Binding>),
    Block(SigId, Weak<Block>, u16),
    Readers(SigId, ReaderList),
    Long(SigId, Rc<Long>),
    Mixed(SigId, Listeners),
}

impl Subscribers {
    // Keep a block index in the space beside the discriminant. Very large
    // blocks can use the full-width index in the vector representation.
    fn one(signal: SigId, w: WeakHandle) -> Self {
        match w {
            WeakHandle::One(w) => Self::One(signal, w),
            WeakHandle::Many(block, i) => match u16::try_from(i) {
                Ok(i) => Self::Block(signal, block, i),
                Err(_) => Self::Readers(signal, Rc::new(smallvec::smallvec![WeakHandle::Many(block, i)])),
            },
        }
    }

    fn single(&self) -> WeakHandle {
        match self {
            Self::One(_, w) => WeakHandle::One(w.clone()),
            Self::Block(_, block, i) => WeakHandle::Many(block.clone(), u32::from(*i)),
            _ => unreachable!(),
        }
    }

    fn signal(&self) -> SigId {
        match self {
            Self::One(s, _) | Self::Block(s, ..) | Self::Readers(s, _) | Self::Long(s, _) | Self::Mixed(s, _) => *s,
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        match self {
            Self::One(..) | Self::Block(..) => 1,
            Self::Readers(_, list) => list.len(),
            Self::Long(_, list) => list.len(),
            Self::Mixed(_, list) => list.len(),
        }
    }

    fn has_handlers(&self) -> bool {
        matches!(self, Self::Mixed(_, list) if list.iter().any(|(_, l)| !matches!(l, Listener::Reader(_) | Listener::Shared(_))))
    }

    fn add(&mut self, id: u64, listener: Listener, pool: &Buffers) {
        match (self, listener) {
            (Self::Mixed(_, list), l) => Rc::make_mut(list).push((id, l)),
            (Self::Long(_, list), Listener::Reader(w)) => Rc::make_mut(list).push(id as u32, w),
            (Self::Readers(_, list), Listener::Reader(w)) if list.len() < LONG => Rc::make_mut(list).push(w),
            (entry @ Self::Readers(..), Listener::Reader(w)) => {
                let Self::Readers(signal, list) = &*entry else { unreachable!() };
                let mut long = Long::new(list.iter().cloned());
                long.push(id as u32, w);
                *entry = Self::Long(*signal, Rc::new(long));
            }
            (entry, Listener::Reader(w)) => {
                let mut list = pool.readers.borrow_mut().pop().unwrap_or_default();
                Rc::make_mut(&mut list).extend([entry.single(), w]);
                *entry = Self::Readers(entry.signal(), list);
            }
            (entry, l) => {
                // These readers precede every shared destination. Once promoted,
                // later singleton readers retain their connection numbers.
                let reader = |(n, w): (u32, &WeakHandle)| (u64::from(n), Listener::Reader(w.clone()));
                let mut list = pool.listeners();
                let v = Rc::make_mut(&mut list);
                match entry {
                    Self::One(..) | Self::Block(..) => v.push(reader((0, &entry.single()))),
                    Self::Readers(_, list) => v.extend(list.iter().map(|w| reader((0, w)))),
                    Self::Long(_, list) => v.extend(list.present().map(reader)),
                    Self::Mixed(..) => unreachable!(),
                }
                v.push((id, l));
                *entry = Self::Mixed(entry.signal(), list);
            }
        }
    }
}

// Only empty allocations cross an instance boundary. Buckets bound retained
// storage even after visiting a very large view or a wide dynamic model.
#[derive(Default)]
pub(crate) struct Buffers {
    spares: RefCell<Spares>,
    #[allow(clippy::vec_box)] // The box is the allocation being recycled.
    members: RefCell<Vec<Box<Members>>>,
    listeners: RefCell<Vec<Listeners>>,
    readers: RefCell<Vec<ReaderList>>,
    slots: RefCell<[Vec<Vec<Option<Value>>>; 6]>,
}

impl Buffers {
    /// Gives back what ended objects left.
    pub fn release_all(&self) {
        drop(self.spares.take());
        drop(self.listeners.take());
        drop(self.readers.take());
    }
    fn listeners(&self) -> Listeners {
        self.listeners.borrow_mut().pop().unwrap_or_default()
    }
    fn listener(&self, id: u64, l: Listener) -> Listeners {
        let mut list = self.listeners();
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
    fn release_readers(&self, mut list: ReaderList) {
        if let Some(v) = Rc::get_mut(&mut list)
            && v.capacity() <= 16
        {
            v.clear();
            let mut free = self.readers.borrow_mut();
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
    Qml {
        scope: Rc<Scope>,
        func: u32,
    },
    Method(WeakObj, u32),
    Native(NativeHandler),
    /// Announces a property that is an alias of the sender's.
    Alias(WeakObj, u32),
    // Only signal.connect needs to keep two arbitrary JavaScript values.
    Js(Rc<(Value, Value)>),
}

#[derive(Default)]
struct Extra {
    pins: Vec<(Slot, crate::js::JsRef)>,
    aliases: Vec<(u32, Alias)>,
    interceptors: Vec<(u32, Obj)>,
    completed: Option<(Rc<Scope>, u32)>,
    pending_handler: Option<Box<PendingHandler>>,
    pending_children: Option<Box<SmallVec<[(Slot, Ctx, u32); 1]>>>,
    attached: Vec<(&'static Class, Obj)>,
    /// Kept alive with the object: `resources` that aren't children, native helpers.
    owned: Vec<Obj>,
}

struct PendingHandler {
    class: &'static Class,
    signal: SigId,
    scope: Rc<Scope>,
    func: u32,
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
            Self::Native(f) => Handler::Native(f.clone()),
            Self::Method(..) | Self::Alias(..) => {
                let listener = self.clone();
                Handler::Native(Rc::new(move |sender, args| listener.run(sender, args)))
            }
            Self::Qml { scope, func } => Handler::Qml { scope: scope.clone(), func: *func },
            Self::Js(pair) => Handler::Js { f: pair.0.clone(), this: pair.1.clone() },
        })
    }

    fn run(&self, sender: &Obj, args: &[Value]) {
        match self {
            Self::Reader(_) | Self::Shared(_) => unreachable!("readers run through Binding::dirty"),
            Self::Native(f) => sender.engine().notify(|| f(sender, args)),
            Self::Alias(o, slot) => sender.engine().notify(|| {
                if let Some(o) = o.upgrade() {
                    o.announce(*slot as Slot);
                }
            }),
            Self::Method(me, index) => sender.engine().notify(|| {
                if let Some(o) = me.upgrade().filter(|o| !o.is_ending())
                    && let Err(e) = o.call_method(*index, args)
                {
                    o.engine().warn(&e);
                }
            }),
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

/// An object, whether it was destroyed or not.
#[cfg(feature = "census")]
pub(crate) struct Trace(Weak<Inner>);

#[cfg(feature = "census")]
impl Trace {
    pub fn is_there(&self) -> bool {
        self.0.strong_count() > 0
    }

    pub fn object(&self) -> Option<Obj> {
        self.0.upgrade().map(Obj)
    }
}

#[cfg(feature = "census")]
impl Obj {
    pub(crate) fn trace(&self) -> Trace {
        Trace(Rc::downgrade(&self.0))
    }

    /// How many bindings it has, and how many listen to it.
    pub(crate) fn relations(&self) -> (usize, usize) {
        let listeners = |s: &Subscribers| match s {
            Subscribers::One(..) | Subscribers::Block(..) => 1,
            Subscribers::Readers(_, r) => r.len(),
            Subscribers::Long(_, r) => r.len(),
            Subscribers::Mixed(_, l) => l.len(),
        };
        self.0
            .members
            .get()
            .map_or((0, 0), |m| (m.bindings.borrow().len(), m.listeners.borrow().iter().map(listeners).sum()))
    }
}

fn reader_in(list: &[(u64, Listener)], number: u32, b: &Record) -> Option<usize> {
    let reader = |i: usize| match &list[i].1 {
        Listener::Reader(w) => Some(w),
        _ => None,
    };
    place(list, number, |(id, _)| *id as u32, reader, b)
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
            && let Some(place) = Place::new(rows, i)
        {
            Relations::Row(b.clone(), place)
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
            waiting: Slotted::default(),
            parent: RefCell::default(),
            contexts: RefCell::new(Contexts { outer: ctx, own: None }),
            reserved: Cell::new(0),
            extra: RefCell::default(),
            dying: Cell::new(false),
            destroying: Cell::new(false),
            retired: Cell::new(false),
            destroyed: Cell::new(false),
            pos: Cell::default(),
            complete: Cell::new(false),
            js_connected: Cell::new(false),
            held: Cell::default(),
            deferred: Cell::new(0),
            script_owned: Cell::new(false),
            js: Cell::new(0),
            functions: Cell::new(false),
        }));
        #[cfg(feature = "census")]
        crate::census::born(&obj);
        let mut spare = match &obj.0.members {
            Relations::Local(_) => None,
            m => {
                m.get().and_then(|m| m.natives.take()).filter(|(ty, _)| std::ptr::eq(ty.as_ptr(), Rc::as_ptr(obj.ty())))
            }
        };
        let mut again = |i: usize| spare.as_mut()?.1.get_mut(i)?.take();
        let factories = obj.0.ty.factories.iter().enumerate();
        let natives = factories.map(|(i, make)| again(i).unwrap_or_else(|| make(&obj))).collect();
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

    pub(crate) fn has_functions(&self) -> &Cell<bool> {
        &self.0.functions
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
        self.0.contexts.borrow_mut().outer = Some(ctx.clone());
    }

    /// Notes the instance of the document that is the object's type. One made by its type's name also belongs there.
    pub(crate) fn set_own_ctx(&self, ctx: &Ctx) {
        self.0.contexts.borrow_mut().own = Some(ctx.clone());
        if self.0.pos.get() == Pos::default() {
            self.set_ctx(ctx);
        }
    }

    /// The instance that ends with the object.
    pub(crate) fn own_ctx(&self) -> Option<Ctx> {
        let own = self.0.contexts.borrow().own.clone();
        own.or_else(|| self.ctx())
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
        self.0.contexts.borrow().outer.clone()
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

    /// That of the first class with any, without a search.
    pub fn base_state<T: Native>(&self) -> Option<&T> {
        let any: &dyn std::any::Any = &**self.0.natives.get()?.first()?;
        any.downcast_ref()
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
            // The ids a part names may not be there yet.
            && !(self.engine().is_assembling() && !self.is_complete() && b.part().is_some())
        {
            b.run_first();
        }
    }

    /// Leaves what sets a slot until that is read, or [`Self::make_part`] is called: the object for a
    /// [`flag::DELAYED`] one.
    pub fn delay(&self, slot: Slot, make: impl Fn() + 'static) {
        self.bind_handle(slot, None, Handle::One(Binding::part(self, slot, make)));
    }

    /// Makes it now.
    pub fn make_part(&self, slot: Slot) {
        if self.0.deferred.get() != 0
            && let Some(Pending::Local(b)) = self.waiting(slot)
            && b.part().is_some()
        {
            b.run_first();
        }
    }

    /// Makes those that nothing asked for and ends the others, in the order Qt has.
    fn make_parts(&self) {
        let mut slots = self.engine().unfinished(self);
        for entry in self.members().bindings.borrow().iter() {
            if let Installed::Local((slot, _), b) = entry
                && b.part().is_some()
            {
                slots.push(*slot as Slot);
            }
        }
        slots.sort_by_key(|s| match &*self.0.ty.props[*s].name.str() {
            "background" => 1,
            "contentItem" => 2,
            _ => 0,
        });
        for s in slots {
            self.make_part(s);
            self.engine().finish_part(self, s);
        }
    }

    /// The value where it lies, unless something has to run or settle for it.
    pub(crate) fn stored_ref(&self, slot: Slot) -> Option<Ref<'_, Value>> {
        if self.0.ty.read_flags(slot) & flag::CONSTANT != 0 || !self.is_plain(slot) {
            return None;
        }
        self.0.value(slot)
    }

    /// For a binding whose only subscription is already installed.
    pub(crate) fn untracked_number(&self, slot: Slot) -> Option<f64> {
        if !self.is_settled(slot) && self.waiting(slot).is_some() {
            return None;
        }
        self.plain_number(slot)
    }

    /// A linked read can bypass capture only when it cannot call out or
    /// settle a binding. Groups have to go through their lazy getter.
    pub(crate) fn ready_value(&self, slot: Slot) -> Option<Value> {
        if self.0.ty.read_flags(slot) & flag::CONSTANT != 0 || !self.is_plain(slot) {
            return None;
        }
        match self.0.value(slot).as_deref() {
            Some(Value::Object(o)) if o.is_destroyed() => Some(Value::Null),
            Some(v) => Some(v.clone()),
            None => {
                let info = &self.0.ty.props[slot];
                matches!(info.ty, PropTy::Native(Ty::Real | Ty::Int | Ty::Bool | Ty::String))
                    .then(|| crate::types::initial(&info.ty, info.default))
            }
        }
    }

    pub(crate) fn ready_number(&self, slot: Slot) -> Option<f64> {
        let Value::Number(n) = self.ready_value(slot)? else { return None };
        Some(n)
    }

    fn plain_number(&self, slot: Slot) -> Option<f64> {
        if self.0.ty.read_flags(slot) & (flag::ALIAS | flag::COMPUTED | flag::CONSTANT) != 0 {
            return None;
        }
        let Value::Number(n) = *self.0.value(slot).as_deref()? else { return None };
        Some(n)
    }

    /// Reads as a binding does: the running binding will run again when the value changes.
    pub fn read(&self, slot: Slot) -> Value {
        // An alias is read through its target, which is what the binding then depends on.
        if self.0.ty.read_flags(slot) & (flag::CONSTANT | flag::ALIAS) == 0 {
            // A computed getter can settle another pending binding (e.g. the text
            // of TextMetrics), which in turn announces this same property.
            let value = match self.is_plainly(slot) {
                Ok(()) => self.read_live(slot),
                Err(_) if self.0.complete.get() => self.get(slot),
                Err(pending) => self.0.engine.reading(self, slot, || {
                    match pending {
                        Some(b) => self.settle_by(slot, &b),
                        None => self.settle(slot),
                    }
                    self.get(slot)
                }),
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
        self.0.members.note_missed(slot);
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

    #[inline]
    fn read_live(&self, slot: Slot) -> Value {
        self.read_stored(slot, |v| match v {
            Value::Object(o) if o.is_destroyed() => Value::Null,
            v => v.clone(),
        })
    }

    /// Reads for native code.
    pub fn get(&self, slot: Slot) -> Value {
        let pending = match self.is_plainly(slot) {
            Ok(()) => return self.read_live(slot),
            Err(pending) => pending,
        };
        self.materialize(slot);
        if self.is_destroyed() {
            return Value::Undefined;
        }
        let flags = self.0.ty.read_flags(slot);
        if flags & flag::ALIAS != 0 {
            return self.read_alias(slot);
        }
        if flags & flag::GROUPED != 0 {
            return Value::object(self.group(slot));
        }
        if flags & flag::COMPUTED != 0 {
            return self.compute(slot);
        }
        // While objects are still put together, what the binding names may be missing. Only code runs it then.
        if !self.0.complete.get() {
            if !self.engine().is_assembling() {
                match pending {
                    Some(b) => self.settle_by(slot, &b),
                    None => self.settle(slot),
                }
            }
            if self.is_destroyed() {
                return Value::Undefined;
            }
        }
        self.read_live(slot)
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
            self.settle_by(slot, &b);
        }
    }

    fn settle_by(&self, slot: Slot, b: &Pending) {
        // Geometry bindings have their own initialization queue. Ordinary
        // readers see the current dimensions until that queue runs.
        if self.0.ty.read_flags(slot) & flag::BINDABLE == 0 {
            self.engine().settle(|| b.run_first());
        }
    }

    /// Whether nothing waits to replace the value. `false` may be wrong once.
    #[inline]
    fn is_settled(&self, slot: Slot) -> bool {
        !self.0.waiting.has(slot)
    }

    /// Whether the property is no more than what is stored for it now.
    #[inline(always)]
    fn is_plain(&self, slot: Slot) -> bool {
        self.is_plainly(slot).is_ok()
    }

    /// The same, and otherwise the binding that waits to replace the value, unless something else is in the way.
    #[inline(always)]
    fn is_plainly(&self, slot: Slot) -> Result<(), Option<Pending>> {
        if self.0.ty.read_flags(slot) & flag::INDIRECT != 0 || self.0.destroyed.get() {
            return Err(None);
        }
        if self.is_settled(slot) {
            return Ok(());
        }
        self.waiting(slot).map_or(Ok(()), |b| Err(Some(b)))
    }

    /// A whole-property binding replaced all previous writers. Clear its
    /// pending bit on entry if no other slot of this type can share the bit.
    /// Field bindings and collisions still need the scan in waiting().
    #[inline]
    pub(crate) fn starting(&self, slot: Slot) {
        if slot < Slotted::SLOTS
            && self.ty().props.len() <= slot + Slotted::SLOTS
            && self.ty().read_flags(slot) & flag::ALIAS == 0
        {
            self.0.waiting.remove(slot);
        }
    }

    fn waiting(&self, slot: Slot) -> Option<Pending> {
        if self.is_settled(slot) {
            return None;
        }
        let m = self.0.members.get()?;
        let mut other = false;
        for entry in m.bindings.borrow().iter() {
            // Most are of other slots, and its state is in another allocation.
            let at = match entry {
                Installed::Local(k, _) if k.0 as Slot % Slotted::SLOTS != slot % Slotted::SLOTS => continue,
                Installed::Local(k, _) => k.0 as Slot,
                Installed::Shared(node, _) if node.slot % Slotted::SLOTS == slot % Slotted::SLOTS => node.slot,
                _ => continue,
            };
            let pending = match entry {
                Installed::Local(_, b) if b.is_waiting() => Pending::Local(b.clone()),
                Installed::Shared(node, 0) => Pending::Shared(self.downgrade(), node.clone()),
                _ => continue,
            };
            if at == slot {
                return Some(pending);
            }
            other = true;
        }
        if !other {
            self.0.waiting.remove(slot);
        }
        None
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
        debug_assert!(self.ty().props[slot].has(flag::ALIAS), "only an alias has a target");
        // The alias announces what its target does.
        if let (Some(target), Some(s)) = (alias.obj.upgrade(), alias.slot) {
            target.connect_listener(SigId::changed(s), Listener::Alias(self.downgrade(), slot as u32));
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
        if self.is_plain(slot) {
            return self.read_stored(slot, |v| if let Value::Number(n) = v { *n } else { 0.0 });
        }
        if let Value::Number(n) = self.get(slot) { n } else { 0.0 }
    }

    /// The current value of a stored boolean, without starting a pending binding.
    /// Used when propagating inherited state while a component is still being built.
    pub fn stored_flag(&self, slot: Slot) -> bool {
        self.materialize(slot);
        !self.is_destroyed() && self.read_stored(slot, |v| matches!(v, Value::Bool(true)))
    }

    pub fn flag(&self, slot: Slot) -> bool {
        if self.is_plain(slot) {
            return self.read_stored(slot, |v| matches!(v, Value::Bool(true)));
        }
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
                    Installed::Local(_, b) if b.deferred() && b.part().is_none() => Some(b.clone()),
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
        if self.0.ty.tells {
            old.iter().for_each(|(s, _)| self.each_native(|n| n.announced(self, *s)));
        }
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

    /// Stores a value that is one of the property's type already, or gives it back.
    #[inline]
    pub(crate) fn deliver_plain(&self, slot: Slot, value: Value) -> Result<(), Value> {
        let brief = self.0.ty.brief(slot);
        if self.is_destroyed() || !self.takes_as_is(brief) {
            return Err(value);
        }
        self.put(slot, brief.takes(value)?);
        Ok(())
    }

    /// Whether what is stored in a property goes to its slot: to no alias's target, past no `Behavior`, and with no
    /// binding of it to be run before.
    #[inline]
    fn takes_as_is(&self, brief: Brief) -> bool {
        !brief.has(flag::ALIAS)
            && self.0.deferred.get() == 0
            && self.0.extra.borrow().as_ref().is_none_or(|e| e.interceptors.is_empty())
    }

    /// Converts and stores, for assignments and bindings.
    pub fn write(&self, slot: Slot, value: Value) -> Result<(), Error> {
        if self.is_destroyed() {
            return Ok(());
        }
        let brief = self.0.ty.brief(slot);
        if brief.has(flag::ALIAS)
            && let Some(a) = self.alias(slot)
        {
            return match (a.obj.upgrade(), a.slot) {
                (Some(t), Some(s)) => match a.field {
                    Some(f) => t.write_field(s, f, value),
                    None => t.write(s, value),
                },
                _ => Ok(()),
            };
        }
        // A typed result needs neither the list getter (which would allocate
        // an unwritten slot) nor a round trip through JS coercion.
        let value = match brief.takes(value) {
            Ok(value) => {
                self.store_written(slot, value);
                return Ok(());
            }
            Err(value) => value,
        };
        let info = &self.0.ty.props[slot];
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
        // Only a list is asked for: that would fill in the default of any other, and its first value be missed.
        let list = match info.ty {
            PropTy::ListOf(_) | PropTy::Native(Ty::List(_)) => match &*self.stored(slot) {
                Value::List(list) => Some(list.clone()),
                _ => None,
            },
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
            if matches!(info.ty, PropTy::ListOf(_)) && list.edit(|v| v[..] == items[..]) {
                return Ok(());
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
        let value = match &value {
            Value::Js(r) if info.is_model() && self.engine().js().is_array(r) => {
                match self.engine().js().unpack(r, Ty::Array) {
                    // No function equals another, not even itself in another array.
                    Some(Value::Array(a)) if !a.iter().any(|v| self.engine().js().is_function(v)) => Value::Array(a),
                    _ => value,
                }
            }
            _ => value,
        };
        let v = crate::coerce::to(&self.0.engine, &info.ty, value).map_err(|v| {
            Error::new(format!(
                "Cannot assign {} to {}",
                crate::coerce::describe(&v),
                crate::coerce::type_name(&info.ty)
            ))
        })?;
        self.store_written(slot, v);
        Ok(())
    }

    pub fn write_field(&self, slot: Slot, field: Atom, value: Value) -> Result<(), Error> {
        if self.ty().props[slot].has(flag::INLINE_GROUP)
            && !self.has_group(slot)
            && self.0.natives.get().is_some_and(|ns| ns.iter().rev().any(|n| n.init_field(self, slot, field, &value)))
        {
            return Ok(());
        }
        let old = self.get(slot);
        if let Value::Object(group) = &old {
            let s = group.ty().slot(field).ok_or_else(|| Error::new(format!("Cannot assign to \"{field}\"")))?;
            return group.write(s, value);
        }
        let value = match &value {
            Value::Js(js) => self.engine().js().list_field(js, field).unwrap_or(value),
            _ => value,
        };
        let new = crate::valuetype::set(&old, field, &value).ok_or_else(|| {
            match crate::valuetype::field_type(&old, field) {
                Some(ty) => Error::new(format!("Cannot assign {} to {}", crate::coerce::describe(&value), ty.name())),
                None => Error::new(format!("Cannot assign {} to \"{field}\"", crate::coerce::describe(&value))),
            }
        })?;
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
        if self.0.ty.read_flags(slot) & (flag::ALWAYS | flag::VALUED) != 0 || !self.0.natives.get()?.is_empty() {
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

    /// Stores a value of the property's type, for an object that is there.
    #[inline]
    fn store_written(&self, slot: Slot, value: Value) {
        if self.takes_as_is(self.0.ty.brief(slot)) {
            self.put(slot, value);
        } else {
            self.store(slot, value, true);
        }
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
        self.put(slot, value);
    }

    /// The end of every way to store something: the slot changes, and who listens hears of it.
    fn put(&self, slot: Slot, value: Value) {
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
        for n in self.0.natives.get().into_iter().flatten() {
            value = n.filter(self, slot, value)?;
        }
        // A filter can do anything.
        if self.is_destroyed() {
            return None;
        }
        let always = self.0.ty.read_flags(slot) & flag::ALWAYS != 0;
        self.replace_slot(slot, value, always)
    }

    /// A QML property is a strong reference even after conversion from JS to Obj.
    /// Keep the wrapper identity for weak keys until the slot changes or its owner dies.
    fn replace_slot(&self, slot: Slot, value: Value, always: bool) -> Option<Value> {
        let declared = self.0.ty.brief(slot).declared;
        let target = match &value {
            Value::Object(o) if o != self && !o.is_destroyed() && (o.is_script_owned() || declared) => Some(o.clone()),
            _ => None,
        };
        // The learned row already reserves the cell. Find it only once,
        // including on the first write, when the old value is still implicit.
        let default = || {
            self.ty().shared_default(slot).cloned().unwrap_or_else(|| initial_for(self, slot, &self.ty().props[slot]))
        };
        // Qt tells of the first value of these kinds too that a property of a document gets, whatever it is.
        let first = declared
            && matches!(
                value,
                Value::Null
                    | Value::Color(_)
                    | Value::Vec2(_)
                    | Value::Vec3(_)
                    | Value::Vec4(_)
                    | Value::Quat(_)
                    | Value::Matrix(_)
                    | Value::Array(_)
                    | Value::Font(_)
            );
        if declared && let Value::Object(target) = &value {
            target.held_by(self, slot)
        }
        let old = if let Some(cell) = self.0.members.slot(slot) {
            let mut held = cell.borrow_mut();
            if let Some(old) = held.as_mut() {
                if !always && old.same(&value) {
                    return None;
                }
                std::mem::replace(old, value)
            } else {
                let old = default();
                if !always && !first && old.same(&value) {
                    return None;
                }
                *held = Some(value);
                old
            }
        } else {
            let mut slots = self.0.slots.borrow_mut();
            if let Some(held) = slots.get_mut(slot) {
                if !always && held.same(&value) {
                    return None;
                }
                std::mem::replace(held, value)
            } else {
                let old = default();
                if !always && !first && old.same(&value) {
                    return None;
                }
                self.0.members.note_missed(slot);
                *slots.entry(slot, self.ty().props.len()) = Some(value);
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

    /// Remembers the property, to tell its readers when the object goes. Not for objects that go together.
    fn held_by(&self, holder: &Self, slot: Slot) {
        if self == holder || self.is_destroyed() || self.goes_with(holder) {
            return;
        }
        self.0.held.set(true);
        let mut all = self.engine().holders().borrow_mut();
        let held = all.entry(self.0.id).or_default();
        // One more time does no harm.
        if held.iter().rev().take(4).any(|(o, s)| *s == slot as u32 && o.is(holder)) {
            return;
        }
        if held.len() == held.capacity() {
            held.retain(|(o, s)| o.upgrade().is_some_and(|o| o.holds(*s as Slot, self)))
        }
        held.push((holder.downgrade(), slot as u32))
    }

    fn holds(&self, slot: Slot, target: &Self) -> bool {
        !self.is_destroyed() && matches!(self.0.value(slot).as_deref(), Some(Value::Object(o)) if o == target)
    }

    /// Whether it was written in the document of `o`, or around that.
    fn goes_with(&self, o: &Self) -> bool {
        let own = self.0.contexts.borrow().outer.clone();
        let Some(own) = own.filter(|c| c.root().as_ref() != Some(self)) else { return false };
        let around = o.0.contexts.borrow().outer.clone();
        std::iter::successors(around, |c| c.parent().cloned()).any(|c| c == own)
    }

    /// The object is gone: what held it holds null now.
    fn leave_holders(&self) {
        if !self.0.held.get() {
            return;
        }
        let held = self.engine().holders().borrow_mut().remove(&self.0.id);
        for (o, slot) in held.into_iter().flatten().rev() {
            if let Some(o) = o.upgrade().filter(|o| !o.0.dying.get() && !o.0.retired.get())
                && o.holds(slot as Slot, self)
                && let Some(old) = o.replace_slot(slot as Slot, Value::Null, true)
            {
                o.changed(slot as Slot, &old)
            }
        }
    }

    /// Stores without telling anyone, for native state kept in a slot.
    pub fn set_quiet(&self, slot: Slot, value: impl Into<Value>) {
        if !self.is_destroyed() {
            self.replace_slot(slot, value.into(), true);
        }
    }

    fn changed(&self, slot: Slot, old: &Value) {
        if self.0.natives.get().is_some_and(|n| !n.is_empty()) {
            self.engine().notify(|| self.each_native(|n| n.changed(self, slot, old)));
        }
        self.announce(slot);
        if self.0.ty.tells {
            self.each_native(|n| n.announced(self, slot));
        }
    }

    pub(crate) fn take_attached_handler(&self, class: &'static Class, signal: SigId, handler: &Handler) -> bool {
        self.0.natives.get().is_some_and(|ns| ns.iter().rev().any(|n| n.attached_handler(class, signal, handler)))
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

    pub(crate) fn make_default(&self, slot: Slot) {
        self.each_native(|n| n.make_default(self, slot));
    }

    pub(crate) fn component_list(&self, slot: Slot) -> Option<crate::ObjList> {
        self.0.natives.get()?.iter().rev().find_map(|n| n.component_list(self, slot))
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
        if self.0.ty.read_flags(slot) & flag::VALUED != 0 {
            return self.emit(SigId::changed(slot), &[self.get(slot)]);
        }
        self.emit(SigId::changed(slot), &[]);
    }

    fn listen(&self, signal: SigId, id: u64, l: Listener) {
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| {
            c.connections += 1;
            match &l {
                Listener::Reader(_) | Listener::Shared(_) => c.readers += 1,
                Listener::Qml { .. } | Listener::Method(..) => c.qml_handlers += 1,
                Listener::Alias(..) => c.aliases += 1,
                Listener::Native(_) => c.native_handlers += 1,
                Listener::Js(_) => c.js_handlers += 1,
            }
        });
        let m = self.members();
        let mut all = m.listeners.borrow_mut();
        let pool = self.engine().buffers();
        match m.signal_index(&all, signal) {
            Ok(i) => all[i].add(id, l, pool),
            Err(i) => {
                let entry = match l {
                    Listener::Reader(w) => Subscribers::one(signal, w),
                    _ => Subscribers::Mixed(signal, pool.listener(id, l)),
                };
                m.insert(&mut all, i, signal, entry);
            }
        }
    }

    /// Returns the reader's number in the list.
    pub(crate) fn add_reader(&self, slot: Slot, b: &Handle) -> u32 {
        let id = self.engine().next_id();
        let signal = SigId::changed(slot);
        let m = self.members();
        let mut all = m.listeners.borrow_mut();
        match m.signal_index(&all, signal) {
            Ok(i) => all[i].add(id, Listener::Reader(b.downgrade()), self.engine().buffers()),
            Err(i) => m.insert(&mut all, i, signal, Subscribers::one(signal, b.downgrade())),
        }
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| {
            c.connections += 1;
            c.readers += 1;
        });
        id as u32
    }

    /// Whether a binding reads a slot. No answer if that takes looking at more than `limit` others.
    pub(crate) fn is_reader(&self, slot: Slot, b: &Record, limit: usize) -> Option<bool> {
        let Some(m) = self.0.members.get() else { return Some(false) };
        let all = m.listeners.borrow();
        let Ok(i) = m.signal_index(&all, SigId::changed(slot)) else { return Some(false) };
        // Who read it just now is the last.
        let find = |len: usize, is: &dyn Fn(usize) -> bool| {
            let near = (0..len).rev().take(limit.max(1)).any(is);
            (near || len <= limit).then_some(near)
        };
        match &all[i] {
            Subscribers::Readers(_, list) => find(list.len(), &|i| list[i].is(b)),
            Subscribers::Long(_, list) => find(list.all().len(), &|i| list.all()[i].is(b)),
            Subscribers::Mixed(_, list) => find(list.len(), &|i| matches!(&list[i].1, Listener::Reader(w) if w.is(b))),
            one => Some(one.single().is(b)),
        }
    }

    #[cfg(test)]
    pub(crate) fn readers_of(&self, slot: Slot, b: &Record) -> usize {
        match self.listeners(SigId::changed(slot)) {
            None => 0,
            Some(Subscribers::Readers(_, l)) => l.iter().filter(|w| w.is(b)).count(),
            Some(Subscribers::Long(_, l)) => l.all().iter().filter(|w| w.is(b)).count(),
            Some(Subscribers::Mixed(_, l)) => {
                l.iter().filter(|(_, l)| matches!(l, Listener::Reader(w) if w.is(b))).count()
            }
            Some(one) => usize::from(one.single().is(b)),
        }
    }

    /// Between bindable properties each run connects anew, and the newest is told first. Returns the reader's number.
    pub(crate) fn read_again(&self, slot: Slot, b: &Record, number: u32) -> u32 {
        let Some(m) = self.0.members.get() else { return number };
        let mut all = m.listeners.borrow_mut();
        let Ok(i) = m.signal_index(&all, SigId::changed(slot)) else { return number };
        let id = self.engine().next_id();
        match &mut all[i] {
            Subscribers::Readers(_, list) if !list.last().is_some_and(|w| w.is(b)) => {
                if let Some(at) = from_ends(list.len(), |i| list[i].is(b)) {
                    Rc::make_mut(list)[at..].rotate_left(1);
                }
                number
            }
            Subscribers::Long(_, list) if !list.is_last(b) => {
                let Some(at) = list.find(number, b) else { return number };
                let list = Rc::make_mut(list);
                let reader = list.remove(at);
                list.push(id as u32, reader);
                id as u32
            }
            Subscribers::Mixed(_, list) if !matches!(list.last(), Some((_, Listener::Reader(w))) if w.is(b)) => {
                let Some(at) = reader_in(list, number, b) else { return number };
                let list = Rc::make_mut(list);
                let (_, reader) = list.remove(at);
                list.push((id, reader));
                id as u32
            }
            _ => number,
        }
    }

    pub(crate) fn remove_reader(&self, slot: Slot, b: &Record, number: u32) {
        let Some(m) = self.0.members.get() else { return };
        let mut all = m.listeners.borrow_mut();
        let signal = SigId::changed(slot);
        let Ok(i) = m.signal_index(&all, signal) else { return };
        match &mut all[i] {
            one @ (Subscribers::One(..) | Subscribers::Block(..)) => {
                // Block-backed readers identify a record inside the block. During
                // retirement its last strong handle may already be gone.
                if one.single().upgrade().is_none_or(|reader| std::ptr::eq(&*reader, b)) {
                    all.remove(i);
                    if slot < Members::BEYOND {
                        m.changes.remove(slot);
                    }
                }
            }
            Subscribers::Readers(_, readers) => {
                if let Some(at) = place(readers, 0, |_| 0, |i| Some(&readers[i]), b) {
                    let v = Rc::make_mut(readers);
                    v.remove(at);
                    if v.len() == 1 {
                        let last = Subscribers::one(signal, v[0].clone());
                        if let Subscribers::Readers(_, list) = std::mem::replace(&mut all[i], last) {
                            self.engine().buffers().release_readers(list);
                        }
                    }
                }
            }
            Subscribers::Long(_, list) => {
                if let Some(at) = list.find(number, b) {
                    let list = Rc::make_mut(list);
                    list.remove(at);
                    if let Some(last) = list.single().cloned() {
                        all[i] = Subscribers::one(signal, last);
                    }
                }
            }
            Subscribers::Mixed(_, list) => {
                if let Some(at) = reader_in(list, number, b) {
                    Rc::make_mut(list).remove(at);
                }
            }
        }
    }

    // Shared destinations and ordinary readers are interleaved using the
    // connection numbers. Only singleton reads need numbers.
    fn shared_list(&self, slot: Slot) -> Option<Rc<Readers>> {
        let Subscribers::Mixed(_, list) = self.listeners(SigId::changed(slot))? else { return None };
        list.iter().find_map(|(_, l)| match l {
            Listener::Shared(group) => Some(group.clone()),
            _ => None,
        })
    }

    pub(crate) fn shared_readers(&self, slot: Slot) -> Rc<Readers> {
        self.shared_list(slot).unwrap_or_else(|| {
            let group = Rc::new(Readers::default());
            self.listen(SigId::changed(slot), self.engine().next_id(), Listener::Shared(group.clone()));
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

    /// Notes a binding that has yet to run.
    fn will_run(&self, slot: Slot) {
        let m = self.members();
        m.bound.add(slot);
        self.0.waiting.add(slot);
    }

    pub(crate) fn bind_shared(&self, node: &Rc<Shared>) {
        self.unbind(node.slot, None);
        self.will_run(node.slot);
        self.members().bindings.borrow_mut().push(Installed::Shared(node.clone(), 0));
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
        self.starting(node.slot);
        node.deliver(self, id);
    }

    pub(crate) fn has_shared(&self, slot: Slot, id: u64) -> bool {
        self.0.members.get().is_some_and(|m| {
            m.bindings.borrow().iter().any(|b| matches!(b,Installed::Shared(node,n) if *n==id && node.slot==slot))
        })
    }

    // Bindings

    pub(crate) fn bind_roles(&self, links: Rc<crate::models::delegates::RoleLinks>) {
        self.members().bindings.borrow_mut().push(Installed::Roles(links));
    }

    pub(crate) fn begin_role(&self, slot: Slot) {
        // An earlier setter can have installed a binding on a later role.
        self.unbind(slot, None);
        let m = self.members();
        m.bound.add(slot);
    }

    pub(crate) fn store_role(&self, slot: Slot, value: Value) {
        self.store(slot, value, true);
    }

    pub fn bind(&self, slot: Slot, field: Option<Atom>, b: Rc<Binding>) {
        self.bind_handle(slot, field, Handle::One(b));
    }

    pub(crate) fn bind_handle(&self, slot: Slot, field: Option<Atom>, b: Handle) {
        if let Some(f) = field
            && self.ty().props[slot].has(flag::INLINE_GROUP)
            && let Some(g) = self.stored_obj(slot)
            && let Some(s) = g.ty().slot(f)
        {
            return g.bind_handle(s, None, b);
        }
        self.unbind(slot, field);
        self.will_run(slot);
        self.members().bindings.borrow_mut().push(Installed::Local((slot as u32, field), b));
    }

    /// Drops the binding on a slot. For a whole value its fields' bindings go too.
    pub fn unbind(&self, slot: Slot, field: Option<Atom>) {
        self.materialize(slot);
        if let Some(f) = field
            && self.ty().props[slot].has(flag::INLINE_GROUP)
            && let Some(g) = self.stored_obj(slot)
            && let Some(s) = g.ty().slot(f)
        {
            return g.unbind(s, None);
        }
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
        if !m.bound.has(slot) {
            return;
        }
        let mut gone: SmallVec<[Handle; 2]> = SmallVec::new();
        m.bindings.borrow_mut().retain(|entry| {
            let Some((s, f)) = entry.key() else {
                if let Installed::Roles(links) = entry {
                    links.detach(slot);
                }
                return true;
            };
            let hit = s == slot as u32 && (field.is_none() || f == field || f.is_none());
            if hit && let Installed::Local(_, b) = entry {
                gone.push(b.clone());
            }
            !hit
        });
        gone.iter().for_each(|b| b.stop());
    }

    pub(crate) fn keep_recipe(&self, binding: &Rc<Binding>, scope: &Rc<Scope>, code: &Rc<Code>) {
        let Some(m) = self.0.members.get() else { return };
        for entry in m.bindings.borrow_mut().iter_mut() {
            if let Installed::Local(_, Handle::One(current)) = entry
                && Rc::ptr_eq(current, binding)
            {
                *entry = Installed::Recipe(scope.clone(), code.clone());
                break;
            }
        }
    }

    pub fn binding(&self, slot: Slot) -> Option<Rc<Binding>> {
        self.binding_at(slot, None)
    }

    pub fn binding_at(&self, slot: Slot, field: Option<Atom>) -> Option<Rc<Binding>> {
        let m = self.0.members.get()?;
        if !m.bound.has(slot) {
            return None;
        }
        m.bindings
            .borrow_mut()
            .iter_mut()
            .find(|b| b.covers((slot as u32, field)) && !matches!(b, Installed::Local(_, h) if h.stopped()))
            .map(|b| match b {
                Installed::Local(_, b) => b.save(),
                Installed::Recipe(scope, code) => {
                    let saved = Binding::from_recipe(self, scope.clone(), code.clone());
                    *b = Installed::Local((slot as u32, field), Handle::One(saved.clone()));
                    saved
                }
                Installed::Shared(node, _) => node.saved(self),
                Installed::Roles(links) => links.saved(self, slot),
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
            Handler::Js { f, this } => {
                self.0.js_connected.set(true);
                Listener::Js(Rc::new((f, this)))
            }
        };
        self.connect_listener(signal, listener)
    }

    pub(crate) fn connect_method(&self, signal: SigId, receiver: &Self, index: u32) -> u64 {
        self.connect_listener(signal, Listener::Method(receiver.downgrade(), index))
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
        self.remove_listeners(|_, h, _| h == id)
    }

    pub fn disconnect_where(&self, mut f: impl FnMut(SigId, u64, &Handler) -> bool) -> bool {
        self.remove_listeners(|signal, id, l| l.handler().is_some_and(|h| f(signal, id, &h)))
    }

    fn remove_listeners(&self, mut f: impl FnMut(SigId, u64, &Listener) -> bool) -> bool {
        // The predicate can change the connections, even on this signal.
        let Some(m) = self.0.members.get() else { return false };
        let snapshot = m.listeners.borrow().clone();
        let mut removed = false;
        for entry in snapshot {
            let Subscribers::Mixed(signal, list) = entry else { continue };
            let mut ids = Vec::new();
            for (id, listener) in list.iter() {
                if !matches!(listener, Listener::Reader(_) | Listener::Shared(_)) && f(signal, *id, listener) {
                    ids.push(*id);
                }
            }
            if ids.is_empty() {
                continue;
            }
            let mut all = m.listeners.borrow_mut();
            let Ok(i) = m.signal_index(&all, signal) else { continue };
            let Subscribers::Mixed(_, list) = &mut all[i] else { continue };
            let current = Rc::make_mut(list);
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
        m.signal_index(&all, signal).is_ok_and(|i| all[i].has_handlers())
    }

    /// Whether a binding depends on a property. True already while [`crate::Native::read`] answers its first read.
    pub fn is_read(&self, slot: Slot) -> bool {
        self.observed(SigId::changed(slot), false)
    }

    fn observed(&self, signal: SigId, handlers: bool) -> bool {
        let live = |w: &WeakHandle| w.upgrade().is_some_and(|h| !h.stopped());
        match self.listeners(signal) {
            Some(Subscribers::Mixed(_, l)) => l.iter().any(|(_, l)| match l {
                Listener::Reader(w) => live(w),
                Listener::Shared(g) => !g.is_empty(),
                _ => handlers,
            }),
            Some(Subscribers::Readers(_, r)) => r.iter().any(live),
            Some(Subscribers::Long(_, r)) => r.all().iter().any(live),
            Some(one) => live(&one.single()),
            None => false,
        }
    }

    #[inline]
    pub fn emit(&self, signal: SigId, args: &[Value]) {
        if self.is_destroyed() {
            return;
        }
        if let Some(list) = self.listeners(signal) {
            let engine = self.engine();
            let Some(depth) = engine.go_deeper() else { return engine.warn_too_deep() };
            if Engine::looks_at(depth) {
                if engine.on_enough_stack(|| self.deliver(signal, args, list)).is_none() {
                    engine.warn_too_deep();
                }
            } else {
                self.deliver(signal, args, list);
            }
            engine.back_to(depth);
        }
    }

    // Take a snapshot only for an observed signal. Keep the dispatch
    // frame and its drop work off the common path through announce().
    fn deliver(&self, signal: SigId, args: &[Value], list: Subscribers) {
        let bindable = signal.slot().filter(|&s| self.ty().props[s].has(flag::BINDABLE));
        match list {
            Subscribers::One(_, w) => {
                if let Some(b) = WeakHandle::One(w).upgrade() {
                    self.tell(signal, bindable, &b);
                }
            }
            Subscribers::Block(_, block, i) => {
                if let Some(b) = WeakHandle::Many(block, u32::from(i)).upgrade() {
                    self.tell(signal, bindable, &b);
                }
            }
            Subscribers::Readers(_, readers) => self.tell_all(signal, bindable, &readers),
            Subscribers::Long(_, readers) => self.tell_all(signal, bindable, readers.all()),
            Subscribers::Mixed(_, list) => self.emit_mixed(signal, args, &list, bindable),
        }
        self.emit_js(signal, args);
    }

    fn tell_all(&self, signal: SigId, bindable: Option<Slot>, readers: &[WeakHandle]) {
        let since = self.engine().tick();
        let mut it = readers.iter();
        while let Some(w) = if bindable.is_some() { it.next_back() } else { it.next() } {
            if self.is_destroyed() {
                return;
            }
            if let Some(b) = w.upgrade()
                && (bindable.is_some() || !b.ran_since(since))
            {
                self.tell(signal, bindable, &b);
            }
        }
    }

    fn tell(&self, signal: SigId, bindable: Option<Slot>, b: &Handle) {
        match bindable {
            Some(s) => self.engine().tell(self, s, b),
            None => b.dirty(self, signal),
        }
    }

    fn emit_js(&self, signal: SigId, args: &[Value]) {
        // What code connected comes last, also what it connected just now.
        if !self.0.js_connected.get() {
            return;
        }
        let Some(Subscribers::Mixed(_, list)) = self.listeners(signal) else { return };
        for (id, l) in list.iter() {
            if matches!(l, Listener::Js(_)) && self.has_listener(signal, *id) {
                self.0.engine.untracked(|| l.run(self, args));
            }
        }
    }

    fn emit_mixed(&self, signal: SigId, args: &[Value], list: &Listeners, bindable: Option<Slot>) {
        let snapshot = if self.ty().singleton {
            signal.slot().and_then(|s| self.shared_list(s)).map(|g| g.snapshot())
        } else {
            None
        };
        let mut shared = snapshot.as_deref().into_iter().flatten().peekable();
        let early =
            bindable.is_some_and(|s| !self.members().bindings.borrow().iter().any(|b| b.covers((s as u32, None))));
        // Qt visits geometry readers newest first. A direct write notifies
        // them before the change handler, a binding write afterwards.
        let readers = || {
            for (_, l) in list.iter().rev() {
                if self.is_destroyed() {
                    return;
                }
                if let Listener::Reader(b) = l
                    && let Some(b) = b.upgrade()
                {
                    self.tell(signal, bindable, &b);
                }
            }
        };
        if early {
            readers();
            for (id, l) in list.iter() {
                if matches!(l, Listener::Alias(..)) && self.has_listener(signal, *id) {
                    self.engine().untracked(|| l.run(self, args));
                }
            }
        }
        let since = self.engine().tick();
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
                Listener::Reader(_) if bindable.is_some() => {}
                Listener::Reader(b) => {
                    if let Some(b) = b.upgrade()
                        && !b.ran_since(since)
                    {
                        b.dirty(self, signal);
                    }
                }
                Listener::Js(_) | Listener::Shared(_) => {}
                Listener::Alias(..) if early => {}
                _ if self.has_listener(signal, *id) => {
                    self.0.engine.untracked(|| l.run(self, args));
                }
                _ => {}
            }
        }
        if bindable.is_some() && !early {
            readers();
        }
        for d in shared {
            if self.is_destroyed() {
                return;
            }
            d.notify();
        }
    }

    /// Whether anything hears a signal, for one whose arguments take work.
    pub fn is_heard(&self, signal: SigId) -> bool {
        self.observed(signal, true)
    }

    fn listeners(&self, signal: SigId) -> Option<Subscribers> {
        let m = self.0.members.get()?;
        let all = m.listeners.borrow();
        let i = m.signal_index(&all, signal).ok()?;
        Some(all[i].clone())
    }

    fn has_listener(&self, signal: SigId, id: u64) -> bool {
        let Some(m) = self.0.members.get() else { return false };
        let all = m.listeners.borrow();
        m.signal_index(&all, signal)
            .is_ok_and(|i| matches!(&all[i], Subscribers::Mixed(_, list) if list.iter().any(|(n, _)| *n == id)))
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

    pub(crate) fn defer_child(&self, slot: Slot, ctx: &Ctx, index: u32) {
        self.extra_mut().pending_children.get_or_insert_default().push((slot, ctx.clone(), index));
    }

    /// Build deferred child properties together, in their original context.
    /// Remove them first because a completion handler can reenter the owner.
    pub fn execute_deferred(&self) {
        let pending = self.0.extra.borrow_mut().as_mut().and_then(|e| e.pending_children.take());
        if let Some(children) = pending
            && !self.is_destroyed()
            && let Err(e) = crate::Making::children(self, &children)
        {
            self.engine().warn(&e);
        }
    }

    /// Keep a lone completed handler on its owner. Reading Component
    /// promotes it to a real connection, even from inside the handler.
    pub(crate) fn keep_completed(&self, scope: Rc<Scope>, func: u32) -> bool {
        let mut extra = self.extra_mut();
        if extra.completed.is_some() {
            return false;
        }
        extra.completed = Some((scope, func));
        true
    }

    pub(crate) fn has_completed_handler(&self) -> bool {
        self.0.extra.borrow().as_ref().is_some_and(|e| e.completed.is_some())
    }

    pub(crate) fn emit_completed(&self) {
        use builtin::{COMPONENT_ATTACHED, component_attached::COMPLETED};
        if self.is_destroyed() {
            return;
        }
        let handler = self.0.extra.borrow().as_ref().and_then(|e| e.completed.clone());
        if let Some((scope, func)) = handler {
            self.engine().untracked(|| scope.run_handler(func, &[]));
            if let Some(a) = self.attached_if(&COMPONENT_ATTACHED) {
                a.emit_js(COMPLETED, &[]);
            }
        } else if let Some(a) = self.attached_if(&COMPONENT_ATTACHED) {
            a.emit(COMPLETED, &[]);
        }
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
        if std::ptr::eq(class, &raw const builtin::COMPONENT_ATTACHED) {
            let handler = self.extra_mut().completed.take();
            if let Some((scope, func)) = handler {
                a.connect(builtin::component_attached::COMPLETED, Handler::Qml { scope, func });
            }
        }
        if self.is_complete() {
            a.mark_complete();
        }
        a
    }

    // A second declaration takes the ordinary path, promoting the first
    // handler before connecting the next one in subscription order.
    pub(crate) fn keep_handler(&self, class: &'static Class, signal: SigId, scope: Rc<Scope>, func: u32) -> bool {
        let mut extra = self.extra_mut();
        if extra.pending_handler.is_some() || extra.attached.iter().any(|(c, _)| std::ptr::eq(*c, class)) {
            return false;
        }
        extra.pending_handler = Some(Box::new(PendingHandler { class, signal, scope, func }));
        true
    }

    pub fn attached_if(&self, class: &'static Class) -> Option<Self> {
        {
            let extra = self.0.extra.borrow();
            let e = extra.as_ref()?;
            if !class.defer_handlers || !e.pending_handler.as_ref().is_some_and(|h| std::ptr::eq(h.class, class)) {
                return e.attached.iter().find(|(c, _)| std::ptr::eq(*c, class)).map(|(_, a)| a.clone());
            }
        }
        let h = self.extra_mut().pending_handler.take()?;
        let a = self.attached(class);
        a.connect(h.signal, Handler::Qml { scope: h.scope, func: h.func });
        Some(a)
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
        // Move the existing handles, preserving subscription order and any
        // pending first evaluation. Their writes now go through the group.
        if self.ty().props[slot].has(flag::INLINE_GROUP)
            && let Some(m) = self.0.members.get()
            && m.bound.has(slot)
        {
            m.bindings.borrow_mut().retain(|entry| {
                let Some((s, field)) = entry.key() else { return true };
                if s != slot as u32 {
                    return true;
                }
                let Some(at) = field.and_then(|f| g.ty().slot(f)) else { return true };
                let b = match entry {
                    Installed::Local(_, b) => b.clone(),
                    Installed::Recipe(scope, code) => {
                        Handle::One(Binding::from_recipe(self, scope.clone(), code.clone()))
                    }
                    Installed::Shared(..) | Installed::Roles(..) => return true,
                };
                g.bind_handle(at, None, b);
                false
            });
        }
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
        if !self.is_complete() && (self.0.deferred.get() != 0 || self.engine().has_unfinished()) {
            self.make_parts();
        }
        if self.0.complete.replace(true) || self.is_destroyed() {
            return;
        }
        self.each_native(|n| n.complete(self));
        // A completion callback can attach another object. New attachments
        // already complete immediately. Snapshot just the original ones.
        let attached: SmallVec<[_; 2]> = {
            let extra = self.0.extra.borrow();
            let Some(extra) = extra.as_ref() else { return };
            if extra.attached.is_empty() {
                return;
            }
            extra.attached.iter().map(|(_, a)| a.clone()).collect()
        };
        for a in attached {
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
    pub(crate) fn destroy_after(&self, ms: i32) {
        if ms > 0 {
            let me = self.downgrade();
            self.0.engine.after(std::time::Duration::from_millis(ms as u64), move || {
                if let Some(o) = me.upgrade() {
                    o.destroy();
                }
            });
        } else {
            self.destroy_later();
        }
    }

    /// Destroys the object and all it owns, now.
    pub fn destroy(&self) {
        if self.0.destroying.replace(true) {
            return;
        }
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.destroyed += 1);
        if self.0.retired.get() && !self.0.dying.replace(true) {
            // Retirement already notified and stopped the instance. A child
            // acquired later still takes the ordinary destruction path.
            if let Some(m) = self.0.members.get() {
                m.stop();
                for (_, scope) in m.scopes.borrow().iter() {
                    scope.end();
                }
            }
        } else if !self.0.dying.get() {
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
            self.recycle_walk(tree);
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
        let scopes = self.0.members.get().map(|m| m.scopes.take());
        self.each_native(|n| n.destroyed(self));
        self.leave_holders();
        let mut children = self.0.members.get().map(|m| m.children.take()).unwrap_or_default();
        children.iter().rev().for_each(Self::destroy);
        if let Some(extra) = &extra {
            extra.owned.iter().for_each(Self::destroy);
            extra.attached.iter().for_each(|(_, a)| a.destroy());
        }
        let listeners = self.0.members.get().map(|m| m.take_listeners());
        for &slot in &self.0.ty.groups {
            let group = self.0.value(slot).as_deref().and_then(Value::as_object);
            if let Some(g) = group {
                g.destroy();
            }
        }
        let slots = std::mem::take(&mut *self.0.slots.borrow_mut());
        self.0.reserved.set(0);
        self.0.contexts.take();
        let pool = self.engine().buffers();
        self.0.members.clear_slots();
        pool.release_slots(self.ty(), slots.values);
        if let Some(mut lists) = listeners
            && let Some(m) = self.0.members.get()
        {
            for entry in lists.drain(..) {
                match entry {
                    Subscribers::Mixed(_, list) => pool.release(list),
                    Subscribers::Readers(_, list) => pool.release_readers(list),
                    _ => {}
                }
            }
            if lists.spilled() && m.listeners.borrow().is_empty() {
                m.listeners.replace(lists);
            }
            children.clear();
            if children.capacity() > 0 && m.children.borrow().is_empty() {
                m.children.replace(children);
            }
        }
        if self.0.js.get() != 0 || self.0.functions.get() {
            self.engine().js().ended(self);
        }
        if let Some(mut scopes) = scopes
            && let Some(m) = self.0.members.get()
        {
            scopes.clear();
            if scopes.spilled() && m.scopes.borrow().is_empty() {
                m.scopes.replace(scopes);
            }
        }
    }

    /// Destroys an object that a view or loader made and needs no more. Its `Component.onDestruction` runs now and its
    /// bindings end, but the object itself goes at the next turn of the loop: the code that led here may be its own.
    pub fn retire(&self) {
        self.retire_tree(false, Self::destroy_later);
    }

    /// Retire now but let a view choose when to reclaim the stopped tree.
    /// The scheduler must eventually destroy it unless the owner does.
    pub fn retire_with(&self, schedule: impl FnOnce(&Self)) {
        self.retire_tree(true, schedule);
    }

    fn retire_tree(&self, after_draw: bool, schedule: impl FnOnce(&Self)) {
        if self.is_destroyed() || self.0.dying.get() || self.0.retired.replace(true) {
            return;
        }
        let tree = self.notify_destruction();
        for o in &tree {
            o.0.retired.set(true);
        }
        for o in &tree {
            let Some(m) = o.0.members.get() else { continue };
            if after_draw { m.silence() } else { m.stop() }
        }
        self.recycle_walk(tree);
        schedule(self);
    }

    fn recycle_walk(&self, mut tree: Vec<Self>) {
        // Don't retain a very large model or window's high water mark.
        if tree.capacity() <= 4096 {
            tree.clear();
            self.engine().destruction_walk().replace(tree);
        }
    }

    /// Return spare space once the tree has settled. Only the backing
    /// allocations change, so handles, connection order and snapshots survive.
    pub fn compact_tree(&self) {
        let mut objects = Vec::new();
        self.walk_owned(&mut objects);
        for o in objects {
            o.0.slots.borrow_mut().values.shrink_to_fit();
            let Some(m) = o.0.members.get() else { continue };
            m.children.borrow_mut().shrink_to_fit();
            m.bindings.borrow_mut().shrink_to_fit();
            m.scopes.borrow_mut().shrink_to_fit();
            let mut listeners = m.listeners.borrow_mut();
            listeners.shrink_to_fit();
            for entry in listeners.iter_mut() {
                match entry {
                    Subscribers::Mixed(_, list) => {
                        if let Some(v) = Rc::get_mut(list) {
                            v.shrink_to_fit();
                        }
                    }
                    Subscribers::Readers(_, list) => {
                        if let Some(v) = Rc::get_mut(list) {
                            v.shrink_to_fit();
                        }
                    }
                    Subscribers::Long(_, list) => {
                        if let Some(v) = Rc::get_mut(list) {
                            v.shrink(0);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    fn notify_destruction(&self) -> Vec<Self> {
        let mut all = self.engine().destruction_walk().take();
        self.walk_owned(&mut all);
        // Only destruction handlers can have changed ownership during the walk.
        if self.0.engine.about_to_destroy(&all) {
            all.clear();
            self.walk_owned(&mut all);
        }
        all
    }

    fn walk_owned(&self, all: &mut Vec<Self>) {
        if self.is_destroyed() || self.0.dying.get() {
            return;
        }
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.ownership_visits += 1);
        all.push(self.clone());

        for &slot in &self.0.ty.groups {
            if let Some(Value::Object(g)) = self.0.value(slot).as_deref() {
                g.walk_owned(all);
            }
        }
        if let Some(m) = self.0.members.get() {
            for child in m.children.borrow().iter() {
                child.walk_owned(all);
            }
        }
        if let Some(extra) = self.0.extra.borrow().as_ref() {
            for owned in &extra.owned {
                owned.walk_owned(all);
            }
            for (_, attached) in &extra.attached {
                attached.walk_owned(all);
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
        // Every object has these.
        assert!(size_of::<Relations>() <= 4 * size_of::<u64>());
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
    fn change_signal_rank_handles_named_signals_gaps_and_overflow() {
        let e = Engine::new(Empty);
        let o = Obj::of(&e, &builtin::QT_OBJECT);
        for signal in [
            SigId::changed(62),
            SigId::signal(1),
            SigId::changed(0),
            SigId::changed(17),
            SigId::changed(90),
            SigId::changed(63),
            SigId::changed(127),
            SigId::changed(200),
            SigId::changed(128),
            SigId::changed(64),
        ] {
            o.on(signal, |_, _| {});
            let m = o.members();
            let all = m.listeners.borrow();
            for key in (0..220).map(SigId::changed).chain((0..4).map(SigId::signal)) {
                assert_eq!(m.signal_index(&all, key), all.binary_search_by_key(&key, Subscribers::signal));
            }
        }
        o.destroy();
        assert!(o.members().changes.is_empty());
        e.shut_down();
    }

    #[test]
    fn idle_compaction_preserves_values_and_order_and_allows_regrowth() {
        let e = Engine::new(Empty);
        let root = Obj::of(&e, &builtin::QT_OBJECT);
        let child = Obj::of(&e, &builtin::QT_OBJECT);
        child.set_parent(Some(&root));
        let log = Rc::new(RefCell::new(Vec::new()));
        for i in 0..5 {
            let log = log.clone();
            child.on(SigId::changed(0), move |_, _| log.borrow_mut().push(i));
        }
        child.set(0, "before");
        log.borrow_mut().clear();
        root.compact_tree();
        assert_eq!(root.members().children.borrow().capacity(), 1);
        assert_eq!(&*child.string(0), "before");
        let more = log.clone();
        child.on(SigId::changed(0), move |_, _| more.borrow_mut().push(5));
        child.set(0, "after");
        assert_eq!(*log.borrow(), [0, 1, 2, 3, 4, 5]);
        root.destroy();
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
        a.set(0, Value::str(""));
        assert!(a.0.slots.borrow().values.is_empty());
        a.set(0, Value::str("first"));
        assert_eq!(&*a.string(0), "first");
        assert_eq!(&*b.string(0), "");
        a.destroy();
        b.destroy();
        e.shut_down();
    }

    #[test]
    fn many_readers_come_and_go_and_are_told_in_order() {
        let e = Engine::new(Empty);
        let o = Obj::of(&e, &builtin::QT_OBJECT);
        let signal = SigId::changed(0);
        let log = Rc::new(RefCell::new(Vec::new()));
        // Who goes while the others are told.
        let goes = Rc::new(RefCell::new(None::<Rc<Binding>>));
        let read = |n: u32| {
            let (source, log, goes) = (o.clone(), log.clone(), goes.clone());
            Binding::effect(&o, move || {
                source.read(0);
                log.borrow_mut().push(n);
                goes.borrow_mut().take();
            })
        };
        let mut readers: Vec<(u32, Rc<Binding>)> = Vec::new();
        let mut handler = None;
        let (mut random, mut forms) = (7u32, [0; 3]);
        for n in 0..4000 {
            random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let r = random >> 16;
            // Grows and shrinks by turns, down to nothing.
            if r % 8 < if n / 250 % 2 == 0 { 6 } else { 1 } {
                readers.push((n, read(n)));
            } else if !readers.is_empty() {
                let at = r as usize / 8 % readers.len();
                readers.remove(if r % 3 == 0 { at } else { at / 8 });
            }
            if n == 2400 {
                let log = log.clone();
                handler = Some((n, o.on(signal, move |_, _| log.borrow_mut().push(n))));
            }
            match o.listeners(signal) {
                Some(Subscribers::Readers(..)) => forms[0] += 1,
                Some(Subscribers::Long(_, l)) => {
                    assert!(l.len() == readers.len() && l.all().len() <= (2 * l.len()).max(l.len() + LONG + 1));
                    forms[1] += 1
                }
                Some(Subscribers::Mixed(..)) => forms[2] += 1,
                _ => {}
            }
            if n % 7 == 0 {
                let mut told: Vec<_> = readers.iter().map(|(n, _)| *n).chain(handler.map(|(n, _)| n)).collect();
                told.sort();
                if n % 21 == 0 && readers.len() > 2 {
                    // The last but one goes when the first is told.
                    let (gone, b) = readers.remove(readers.len() - 2);
                    told.retain(|n| *n != gone);
                    goes.replace(Some(b));
                }
                log.borrow_mut().clear();
                o.announce(0);
                assert_eq!(*log.borrow(), told, "{n}");
            }
        }
        assert!(forms.iter().all(|n| *n > 100), "{forms:?}");
        readers.clear();
        assert!(!o.is_read(0));
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn readers_share_a_signal_until_a_handler_needs_ordering() {
        assert_eq!(size_of::<Subscribers>(), size_of::<(SigId, Listeners)>());
        let e = Engine::new(Empty);
        let o = Obj::of(&e, &builtin::QT_OBJECT);
        let signal = SigId::changed(0);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let read = |n| {
            let source = o.clone();
            let log = calls.clone();
            Binding::effect(&o, move || {
                source.read(0);
                log.borrow_mut().push(n);
            })
        };
        let a = read(1);
        assert!(matches!(o.listeners(signal), Some(Subscribers::One(..))));
        let b = read(2);
        assert!(matches!(o.listeners(signal), Some(Subscribers::Readers(..))));
        assert!(!o.is_listened(signal));
        drop(b);
        assert!(matches!(o.listeners(signal), Some(Subscribers::One(..))));
        let b = read(2);
        let log = calls.clone();
        let id = o.on(signal, move |_, _| log.borrow_mut().push(3));
        let c = read(4);
        calls.borrow_mut().clear();
        o.announce(0);
        assert_eq!(*calls.borrow(), [1, 2, 3, 4]);
        o.disconnect(id);
        assert!(o.is_read(0));
        drop((a, b, c));
        assert!(!o.is_heard(signal));
        o.destroy();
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
    fn view_retirement_silences_readers_until_the_post_draw_sweep() {
        let e = Engine::new(Empty);
        let root = Obj::of(&e, &DEFAULTS);
        let outside = Obj::of(&e, &DEFAULTS);
        let source = outside.clone();
        let reader = Binding::new(
            &root,
            defaults::HEIGHT,
            None,
            crate::binding::Source::Native(Box::new(move || source.read(defaults::WIDTH))),
        );
        let weak = Rc::downgrade(&reader);
        root.bind(defaults::HEIGHT, None, reader.clone());
        reader.run_first();
        drop(reader);
        let before = root.num(defaults::HEIGHT);
        assert!(outside.is_read(defaults::WIDTH));
        let mut job = None;
        root.retire_with(|pending| job = Some(pending.downgrade()));
        assert!(root.binding(defaults::HEIGHT).is_none());
        assert!(!outside.is_read(defaults::WIDTH));
        assert!(!outside.is_heard(SigId::changed(defaults::WIDTH)));
        assert_eq!(weak.strong_count(), 1);
        outside.set(defaults::WIDTH, before + 10.);
        assert_eq!(root.num(defaults::HEIGHT), before);
        job.unwrap().upgrade().unwrap().destroy();
        assert_eq!(weak.strong_count(), 0);
        assert!(outside.listeners(SigId::changed(defaults::WIDTH)).is_none());
        outside.destroy();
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
        assert!(!o.is_heard(SigId::changed(0)));
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn a_reparented_child_does_not_retain_the_destroyed_roots_scope() {
        let e = Engine::new(crate::engine::tests::Empty);
        let url = "file:///Life.qml";
        e.register_embedded(
            "Local",
            "Life",
            url,
            r#"import QtQml
            QtObject {
                property int amount: 80
                property int copy: amount + 1
                property QtObject child: QtObject { property int a: 14; property int b: a + 8 }
                onAmountChanged: objectName = "changed"
            }"#,
        );
        // Let creation learn the layout and start sharing a block.
        for _ in 0..3 {
            let root = e.create(url).unwrap();
            root.destroy();
        }
        let root = e.create(url).unwrap();
        let child = root.get_named("child").unwrap().as_object().unwrap();
        let scope = root.scope(&root.ctx().unwrap()).weak();
        assert!(matches!(&child.0.members, Relations::Row(..)));
        let other = Obj::of(&e, &builtin::QT_OBJECT);
        child.set_parent(Some(&other));
        let slot = root.ty().slot(Atom::new("amount")).unwrap();
        root.destroy();
        assert!(root.0.value(slot).is_none());
        assert!(root.0.members.get().unwrap().listeners.borrow().is_empty());
        assert!(root.0.members.get().unwrap().scopes.borrow().is_empty());
        drop(root);
        e.js().collect_garbage();
        e.release_unused();
        assert_eq!(scope.strong_count(), 0);
        child.set(child.ty().slot(Atom::new("a")).unwrap(), 21.);
        assert_eq!(child.get_named("b").unwrap().number(), 29.);
        other.destroy();
        e.shut_down();
    }

    #[test]
    fn rows_learn_the_slots_that_are_written_later() {
        let e = Engine::new(Empty);
        let url = "file:///Late.qml";
        let source = "import QtQml\nQtObject { property int b: 1; property int c: b; property var late
            property QtObject o: QtObject { property int d: b; property var late } }";
        e.register_embedded("Local", "Late", url, source);
        let beside = |o: &Obj| o.0.slots.borrow().values.iter().flatten().count();
        let mut last = 0;
        for i in 0..9 {
            let row = e.create(url).unwrap();
            let slot = |o: &Obj| o.ty().slot(Atom::new("late")).unwrap();
            let part = row.obj(row.ty().slot(Atom::new("o")).unwrap()).unwrap();
            for o in [&row, &part] {
                assert!(matches!(o.get(slot(o)), Value::Undefined));
                o.set(slot(o), f64::from(i));
                assert_eq!(o.num(slot(o)), f64::from(i));
            }
            last = beside(&row) + beside(&part);
            row.destroy();
        }
        assert_eq!(last, 0);
        e.shut_down();
    }

    #[test]
    fn a_row_of_any_size_leaves_its_buffers_to_the_next() {
        let e = Engine::new(Empty);
        let url = "file:///Row.qml";
        // More bindings on one object, and more in all, than a plain row has.
        let own: String = (0..60).map(|i| format!("property int p{i}: base + {i}\n")).collect();
        let part = "property QtObject o: QtObject { property int base: 1; X }\n".replace('X', &own);
        let parts: String = (0..12).map(|i| part.replace(" o:", &format!(" o{i}:"))).collect();
        let source = format!("import QtQml\nQtObject {{ {parts} }}");
        e.register_embedded("Local", "Row", url, source.leak());
        for _ in 0..3 {
            e.create(url).unwrap().destroy();
        }
        let spare = || {
            let spares = e.buffers().spares.borrow();
            assert_eq!(spares.bytes, spares.all.iter().map(|s| s.bytes).sum::<usize>());
            assert!(spares.bytes <= Spares::ROOM);
            (spares.all.len(), spares.bytes)
        };
        let before = spare();
        assert!(before.1 > 48 * 1024, "{before:?}");
        let row = e.create(url).unwrap();
        assert!(spare().1 < before.1);
        row.destroy();
        drop(row);
        assert_eq!(spare(), before);
        let rows: Vec<_> = (0..40).map(|_| e.create(url).unwrap()).collect();
        rows.iter().for_each(Obj::destroy);
        drop(rows);
        assert!(spare().0 < 40);
        e.release_unused();
        assert_eq!(spare(), (0, 0));
        e.shut_down();
    }

    #[test]
    fn code_that_keeps_a_destroyed_object_keeps_none_of_its_memory() {
        let e = Engine::new(Empty);
        e.register_embedded(
            "Local",
            "Part",
            "file:///Part.qml",
            "import QtQml\nQtObject { function name() { return 'part' } }",
        );
        e.register_embedded(
            "Local",
            "Keeper",
            "file:///Keeper.qml",
            "import QtQml\nQtObject { property var kept: []
                function keep(o) { o.name(); kept.push(o, o.name, o.objectNameChanged) }
                function left() { return kept.map(k => typeof k).join() + kept[0].name + kept[1].name + kept[1]() } }",
        );
        let keeper = e.create("file:///Keeper.qml").unwrap();
        let part = e.create("file:///Part.qml").unwrap();
        e.invoke(&keeper, "keep", &[Value::Object(part.clone())]).unwrap().unwrap();
        let weak = part.downgrade();
        part.destroy();
        drop(part);
        // Nothing collected the wrapper yet.
        assert_eq!(weak.0.strong_count(), 0);
        let left = e.invoke(&keeper, "left", &[]).unwrap().unwrap();
        assert_eq!(left.to_string(), "object,function,functionundefinednamepart");
        keeper.destroy();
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
        for _ in 0..if cfg!(miri) { 10 } else { 1000 } {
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
    fn a_late_role_does_not_allocate_the_first_hundred_slots() {
        let mut slots = Slots::new(134);
        for i in [100, 32, 127, 63, 64] {
            *slots.entry(i, 134) = Some(Value::Number(i as f64));
        }
        assert_eq!(slots.values.len(), 5);
        assert!(slots.values.capacity() <= 8);
        assert_eq!(slots.get(100).unwrap().number(), 100.);
        assert_eq!(slots.get(32).unwrap().number(), 32.);
    }

    #[test]
    fn sparse_slots_match_a_dense_row_in_declaration_order() {
        for len in [4, 9, 64, 65, 127, 128, 129, 143, 200] {
            let mut slots = Slots::new(len);
            let mut dense = vec![None; len];
            let mut state = 7u32;
            for i in 0..if cfg!(miri) { 8 } else { len * 4 } {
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
    fn singleton_readers_keep_their_order_across_promotion_and_retirement() {
        let engine = Engine::new(Empty);
        engine.on_warning(|e| panic!("{e}"));
        engine.register_embedded(
            "Local",
            "Theme",
            "file:///Theme.qml",
            "pragma Singleton\nimport QtQml\nQtObject { property real gap: 4 }",
        );
        let url = "file:///Row.qml";
        engine.register_embedded(
            "Local",
            "Row",
            url,
            "import QtQml\nimport Local\nQtObject { property real gap: Theme.gap }",
        );
        let host = "file:///Host.qml";
        engine.register_embedded(
            "Local",
            "Host",
            host,
            "import QtQml\nimport Local\nQtObject { property QtObject theme: Theme }",
        );
        let owner = engine.create(host).unwrap();
        let source = owner.get_named("theme").unwrap().as_object().unwrap();
        let input = source.ty().slot(Atom::new("gap")).unwrap();
        let signal = SigId::changed(input);
        let log = Rc::new(RefCell::new(Vec::new()));
        let read = |name| {
            let from = source.clone();
            let log = log.clone();
            Binding::effect(&owner, move || {
                from.read(input);
                log.borrow_mut().push(name);
            })
        };
        let row = |name| {
            let o = engine.create(url).unwrap();
            let log = log.clone();
            o.on(SigId::changed(o.ty().slot(Atom::new("gap")).unwrap()), move |_, _| log.borrow_mut().push(name));
            o
        };
        let first = read(1);
        assert!(matches!(source.listeners(signal), Some(Subscribers::One(..))));
        let second = read(2);
        assert!(matches!(source.listeners(signal), Some(Subscribers::Readers(..))));
        let a = row(3);
        let middle = read(4);
        let b = row(5);
        assert_eq!(source.shared_list(input).unwrap().snapshot().len(), 2);
        assert!(!source.is_listened(signal));
        log.borrow_mut().clear();
        source.set(input, 9.);
        assert_eq!(*log.borrow(), [1, 2, 3, 4, 5]);
        a.retire();
        drop((first, second, middle));
        log.borrow_mut().clear();
        source.set(input, 12.);
        assert_eq!(*log.borrow(), [5]);
        b.retire();
        assert!(!source.is_read(input));
        assert!(!source.is_heard(signal));
        engine.poll();
        owner.destroy();
        engine.shut_down();
    }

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
    fn inline_block_reader_survives_promotion_and_removal_of_another_reader() {
        let engine = Engine::new(Empty);
        let url = "file:///Block.qml";
        engine.register_embedded(
            "Local",
            "Block",
            url,
            r#"import QtQml
            QtObject {
                property int x: 1
                property int a: x + 1
                property int b: a + 1
                property int c: b + 1
                property int d: c + 1
            }"#,
        );
        // The first instance supplies the block size hint.
        engine.create(url).unwrap().destroy();
        let o = engine.create(url).unwrap();
        let slot = |name| o.ty().slot(Atom::new(name)).unwrap();
        let (x, d) = (slot("x"), slot("d"));
        let signal = SigId::changed(x);
        assert_eq!(o.num(d), 5.);
        assert!(matches!(o.listeners(signal), Some(Subscribers::Block(..))));
        let source = o.clone();
        let extra = Binding::effect(&o, move || {
            source.read(x);
        });
        assert!(matches!(o.listeners(signal), Some(Subscribers::Readers(..))));
        drop(extra);
        assert!(matches!(o.listeners(signal), Some(Subscribers::Block(..))));
        o.set(x, 6.);
        assert_eq!(o.num(d), 10.);
        let large = Subscribers::one(signal, WeakHandle::Many(Weak::new(), 65536));
        assert!(matches!(large, Subscribers::Readers(_, v) if matches!(v[0], WeakHandle::Many(_, 65536))));
        o.destroy();
        engine.shut_down();
    }

    #[test]
    fn a_run_that_reads_less_leaves_what_it_no_longer_reads() {
        let e = Engine::new(Empty);
        e.on_warning(|e| panic!("{e}"));
        let url = "file:///Less.qml";
        let text = r#"import QtQml
            QtObject {
                property bool all: true
                property int a: 1
                property int b: 2
                property int c: 4
                property int sum: all ? a + b + c : a
                property int called: Math.max(a, all ? b + c : 0)
            }"#;
        e.register_embedded("Local", "Less", url, text);
        let o = e.create(url).unwrap();
        let slot = |name| o.ty().slot(Atom::new(name)).unwrap();
        let [all, a, b, c, sum, called] = ["all", "a", "b", "c", "sum", "called"].map(slot);
        let read = || [a, b, c].map(|s| o.is_read(s));
        for round in 1..4 {
            o.set(all, true);
            assert_eq!((o.num(sum), o.num(called), read()), (f64::from(round + 6), 6., [true; 3]));
            o.set(all, false);
            assert_eq!((o.num(sum), o.num(called), read()), (f64::from(round), f64::from(round), [true, false, false]));
            o.set(a, f64::from(round + 1));
        }
        o.destroy();
        e.shut_down();
    }

    /// The sets of slots have a bit for the first 128.
    #[test]
    fn bindings_and_readers_of_any_slot_are_told_apart() {
        let e = Engine::new(Empty);
        e.on_warning(|e| panic!("{e}"));
        let url = "file:///Wide.qml";
        // Each is read by the ones 64 and 128 before it, which are made first and share its bit or its half.
        let props: String = (0..300)
            .map(|n| match n {
                0..172 => format!("property int p{n}: p{} + p{} + 1\n", n + 64, n + 128),
                _ => format!("property int p{n}: seed + {n}\n"),
            })
            .collect();
        let text = format!("import QtQml\nQtObject {{ property int seed\n{props} }}");
        e.register_embedded("Local", "Wide", url, text.leak());
        let o = e.create(url).unwrap();
        let slot = |n: usize| o.ty().slot(Atom::new(&format!("p{n}"))).unwrap();
        fn expected(n: usize, seed: usize) -> usize {
            if n < 172 { expected(n + 64, seed) + expected(n + 128, seed) + 1 } else { seed + n }
        }
        for seed in [0, 5] {
            o.set(o.ty().slot(Atom::new("seed")).unwrap(), seed as f64);
            for n in 0..300 {
                assert_eq!(o.num(slot(n)), expected(n, seed) as f64, "p{n}");
            }
        }
        let ranks = || {
            let m = o.members();
            let all = m.listeners.borrow();
            for key in (0..o.ty().props.len()).map(SigId::changed) {
                assert_eq!(m.signal_index(&all, key), all.binary_search_by_key(&key, Subscribers::signal));
            }
        };
        ranks();
        // What only a binding that is gone read has no reader.
        for n in (0..172).step_by(3) {
            o.unbind(slot(n), None);
            ranks();
        }
        for n in 64..300 {
            let by = |n: Option<usize>| n.is_some_and(|n| n < 172 && n % 3 != 0);
            assert_eq!(o.is_read(slot(n)), by(n.checked_sub(64)) || by(n.checked_sub(128)), "p{n}");
        }
        o.destroy();
        e.shut_down();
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
    fn dependency_free_bindings_keep_only_their_recipe_until_saved() {
        let engine = Engine::new(Empty);
        engine.on_warning(|e| panic!("{e}"));
        let url = "file:///Recipe.qml";
        engine.register_embedded(
            "Local",
            "Recipe",
            url,
            r#"import QtQml
        QtObject {
            id: root
            property int amount: 7
            property int product: amount * 2
            property var f: () => root.amount
        }"#,
        );
        let o = engine.create(url).unwrap();
        let f = o.ty().slot(Atom::new("f")).unwrap();
        let amount = o.ty().slot(Atom::new("amount")).unwrap();
        let recipes = || o.members().bindings.borrow().iter().filter(|b| matches!(b, Installed::Recipe(..))).count();
        assert_eq!(recipes(), 1);
        let before = o.get(f);
        let saved = o.binding(f).unwrap();
        assert_eq!(recipes(), 0);
        assert!(Rc::ptr_eq(&saved, &o.binding(f).unwrap()));
        assert!(!saved.is_waiting());
        assert!(matches!((&before,o.get(f)),(Value::Js(a),Value::Js(b)) if *a == b));
        o.assign(f, Value::Null).unwrap();
        assert!(o.binding(f).is_none());
        o.set(amount, 9.);
        saved.restore();
        assert!(Rc::ptr_eq(&saved, &o.binding(f).unwrap()));
        assert!(matches!((&before,o.get(f)),(Value::Js(a),Value::Js(b)) if *a != b));
        assert_eq!(engine.invoke(&o, "f", &[]).unwrap().unwrap().number(), 9.);
        assert_eq!(o.get_named("product").unwrap().number(), 18.);
        o.destroy();
        engine.shut_down();
    }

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
        engine.create(url).unwrap().destroy();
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
