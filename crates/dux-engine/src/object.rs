//! Objects: a type, a row of slots, and who listens to them.

use std::cell::{Cell, OnceCell, Ref, RefCell, RefMut};
use std::collections::VecDeque;
use std::fmt;
use std::num::{NonZeroU16, NonZeroU32};
use std::ops::Range;
use std::rc::{Rc, Weak};

use dux_qml::unit::Pos;
use psychoscript::Hold;
use rustc_hash::{FxHashMap, FxHashSet};
use smallvec::SmallVec;

use crate::atom::Atom;
use crate::binding::{
    Binding, Block, Code, Handle, LONG, Long, Pending, Readers, Record, Shared, WeakHandle, from_ends, place,
};
use crate::builtin;
use crate::context::{Ctx, Scope};
use crate::engine::Engine;
use crate::error::Error;
use crate::link::Doc;
use crate::types::{Brief, Class, Interceptor, Kept, Member, Native, PropTy, SigId, Slot, Ty, Type, flag, initial_for};
use crate::value::{Items, Value};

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

/// What ends an object. Qt takes the component instances its root is one of in another order for each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ending {
    /// `destroy()`, or its owner's end: the second innermost document outwards, each with what is made within it.
    Object,
    /// The component that made it, with all in it.
    Component,
    /// A view's row: its innermost document, then the component.
    Row,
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
    parent: Cell<WeakObj>,
    contexts: Cell<Contexts>,
    /// Its instance isn't made yet, as nothing needs to look up names in it.
    reserved: Cell<bool>,
    /// Out of its place only while something looks at it.
    extra: Cell<Option<Box<Extras>>>,
    /// Its code doesn't run any more.
    dying: Cell<bool>,
    destroying: Cell<bool>,
    /// Heard of its destruction already, which follows.
    retired: Cell<bool>,
    /// Retired, and told so.
    silent: Cell<bool>,
    destroyed: Cell<bool>,
    /// Which object of its context's document it is, plus one.
    written: Cell<Option<NonZeroU32>>,
    complete: Cell<bool>,
    /// A late signal delivery pass is only needed after the first JS connection.
    js_connected: Cell<bool>,
    /// The engine knows properties of documents that hold it.
    held: Cell<bool>,
    /// How many of its bindings and parts wait to be read. Beyond the last number it isn't counted down again.
    deferred: Cell<u16>,
    holder: Cell<Holder>,
    /// It keeps the wrapper of something, or an object it owns does.
    holds: Cell<bool>,
    /// Its number among the objects JavaScript holds, plus one.
    pub(crate) js: Cell<u32>,
    /// See [`Obj::is_known_to_vm`].
    known_to_vm: Cell<bool>,
}

/// Who decides when an object goes.
#[derive(Clone, Copy, PartialEq)]
enum Holder {
    Parent,
    /// No QML parent and no native owner: it goes when JavaScript lets go of it.
    Script,
    /// The root of what a view, a loader or the program made: code may not destroy it.
    Maker,
    /// Native code, which gives the same one again. See [`Obj::set_lasting`].
    Native,
}

/// Most have one or two. Every object has room for them, and a `SmallVec` would need a word more.
enum Natives {
    One(Rc<dyn Native>),
    Two([Rc<dyn Native>; 2]),
    Other(Box<[Rc<dyn Native>]>),
}

impl FromIterator<Rc<dyn Native>> for Natives {
    fn from_iter<I: IntoIterator<Item = Rc<dyn Native>>>(iter: I) -> Self {
        let mut iter = iter.into_iter();
        let Some(first) = iter.next() else { return Self::Other(Box::default()) };
        let Some(second) = iter.next() else { return Self::One(first) };
        let Some(third) = iter.next() else { return Self::Two([first, second]) };
        Self::Other([first, second, third].into_iter().chain(iter).collect())
    }
}

impl Natives {
    fn as_mut_slice(&mut self) -> &mut [Rc<dyn Native>] {
        match self {
            Self::One(n) => std::slice::from_mut(n),
            Self::Two(n) => n,
            Self::Other(n) => n,
        }
    }
}

impl std::ops::Deref for Natives {
    type Target = [Rc<dyn Native>];
    #[inline]
    fn deref(&self) -> &Self::Target {
        match self {
            Self::One(n) => std::slice::from_ref(n),
            Self::Two(n) => n,
            Self::Other(n) => n,
        }
    }
}

impl<'a> IntoIterator for &'a Natives {
    type Item = &'a Rc<dyn Native>;
    type IntoIter = std::slice::Iter<'a, Rc<dyn Native>>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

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
    listeners: RefCell<Heard>,
    /// The slots whose change signals are in there. The last bit is for all from there on, and stays.
    changes: Slotted,
    scopes: RefCell<Scopes>,
    children: RefCell<Children>,
    /// Of the object that was here before, for the next one. Only in a row that is reused, which keeps the box.
    natives: Cell<Option<Box<SpareNatives>>>,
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
    /// Looks from the end, where those that came last or are ended one by one are.
    fn forget_child(&self, o: &Obj) {
        let mut all = self.children.borrow_mut();
        if let Some(at) = all.iter().rposition(|c| c == o) {
            all.remove(at);
        }
    }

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
    fn insert(&self, all: &mut Heard, at: usize, signal: SigId, first: Subscribers) {
        if at == all.len() {
            all.push(first);
        } else {
            all.insert(at, first);
        }
        if let Some(slot) = signal.slot() {
            self.changes.add(slot.min(Self::BEYOND));
        }
    }

    fn remove(&self, all: &mut Heard, at: usize) {
        if let Some(slot) = all.remove(at).signal().slot()
            && slot < Self::BEYOND
        {
            self.changes.remove(slot);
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
            + of(self.children.get_mut())
            + self.natives.get_mut().as_ref().map_or(0, |b| {
                size_of::<SpareNatives>() + b.1.iter().flatten().map(|n| 16 + size_of_val(&**n)).sum::<usize>()
            })
    }

    fn take_listeners(&self) -> Heard {
        self.changes.clear();
        self.listeners.take()
    }

    // Keep the existing handles until destroy() after the frame. Shared
    // destinations have their own ordered subscriptions and leave now.
    fn silence(&self) {
        if self.bound.is_empty() {
            return;
        }
        self.bindings.borrow_mut().retain(|entry| entry.record().map(Record::silence).is_some());
    }

    fn stop(&self) {
        // No binding installed, or the whole instance was already retired.
        if self.bound.is_empty() {
            return;
        }
        self.bound.clear();
        let mut bindings = self.bindings.take();
        for entry in &bindings {
            if let Some(b) = entry.record() {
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
            children: RefCell::new(Children::with_capacity(self.children.into())),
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
    slots: RowSlots,
}

/// Together, as each object keeps its own.
type RowSlots = RefCell<Box<[Option<Value>]>>;

type Records = Box<[OnceCell<Record>]>;

struct Spare {
    layout: Weak<Layout>,
    records: Records,
    members: Box<[Members]>,
    slots: RowSlots,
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
                RefCell::new((0..layout.slots).map(|_| None).collect()),
                (0..n).map(|_| OnceCell::new()).collect(),
            )
        };
        (Self { engine: engine.downgrade(), layout: layout.clone(), members, slots }, records)
    }

    pub fn recycle(mut self, mut records: Records) {
        let Some(engine) = self.engine.upgrade() else { return };
        for b in records.iter_mut().filter(|b| b.get().is_some()) {
            *b = OnceCell::new();
        }
        // All object identities are gone, even if JS or a saved binding
        // delayed the release. Only empty buffers stay.
        let mut bytes = size_of_val(&*records) + size_of_val(&*self.members) + size_of_val(&**self.slots.get_mut());
        for m in &mut self.members {
            bytes += m.spilled();
            debug_assert!(
                m.bindings.get_mut().is_empty()
                    && m.listeners.get_mut().is_empty()
                    && m.scopes.get_mut().is_empty()
                    && m.children.get_mut().is_empty()
            );
        }
        debug_assert!(self.slots.get_mut().iter().all(Option::is_none));
        // Nobody makes rows by a layout that only this one still has. And a list that was once very long
        // isn't worth the room of many rows.
        if Rc::strong_count(&self.layout) > 1 && bytes <= Spares::ROOM / 4 {
            let layout = Rc::downgrade(&self.layout);
            let spare = Spare { layout, records, members: self.members, slots: self.slots, bytes };
            engine.buffers().spares.borrow_mut().put(spare);
        }
    }
}

/// One-based positions in installation order. Only wide types make enough passes over long
/// lists to pay for this. A row already has a use for the space in Relations.
struct Writers {
    positions: Box<[Cell<u16>]>,
    valid: Cell<bool>,
}

impl Writers {
    fn for_slots(slots: usize) -> Option<Box<Self>> {
        // At startup 304–672 slots cost hundreds of thousands of visits each, 151 cost 2,142.
        (256..=u16::MAX as usize)
            .contains(&slots)
            .then(|| Box::new(Self { positions: vec![Cell::new(0); slots].into_boxed_slice(), valid: Cell::new(true) }))
    }

    /// Keep the ordinary list authoritative. A role, field, second writer or overflow
    /// makes the index insufficient for the rest of this object's life.
    fn installed(&self, slot: Slot, position: usize, whole: bool) {
        if whole
            && self.positions[slot].get() == 0
            && let Ok(at) = u16::try_from(position)
        {
            self.positions[slot].set(at);
        } else {
            self.valid.set(false);
        }
    }

    fn remove(&self, slot: Slot) -> Option<usize> {
        let at = self.positions[slot].take();
        let i = at.checked_sub(1)?;
        // Moving the suffix preserves stop order. Adjust positions without visiting the records.
        for pos in &self.positions {
            pos.set(pos.get() - u16::from(pos.get() > at));
        }
        Some(usize::from(i))
    }

    fn pending(&self, obj: &Obj, slot: Slot, list: &[Installed]) -> Option<Pending> {
        let entry = |pos: &Cell<u16>| pos.get().checked_sub(1).map(|i| &list[usize::from(i)]);
        let pending = entry(&self.positions[slot]).and_then(|b| b.pending(obj));
        // A miss can clear the waiting bit only if all slots sharing it are settled.
        if pending.is_none()
            && !self.positions[slot % Slotted::SLOTS..]
                .iter()
                .step_by(Slotted::SLOTS)
                .any(|p| entry(p).is_some_and(Installed::waiting))
        {
            obj.0.waiting.remove(slot);
        }
        pending
    }
}

enum Relations {
    Local(OnceCell<Box<Members>>, Option<Box<Writers>>),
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
            Self::Local(m, _) => m.get().map(Box::as_ref),
            Self::Row(block, place) => Some(&block.rows.as_ref()?.members[usize::from(place.members.get()) - 1]),
        }
    }

    #[inline]
    fn slot(&self, slot: Slot) -> Option<(&RowSlots, usize)> {
        let Self::Row(block, place) = self else { return None };
        let at = place.find(slot)?;
        Some((&block.rows.as_ref()?.slots, at))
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
            let mine = pos.start..pos.start + pos.mask.count_ones() as usize;
            // What holds nothing goes at once. The end of anything else may need the row.
            let mut all = rows.slots.borrow_mut();
            let holds = |v: &Option<Value>| {
                use Value::{Bool, Color, Null, Number, Undefined};
                !matches!(v, None | Some(Undefined | Null | Bool(_) | Number(_) | Color(_)))
            };
            let mut held: SmallVec<[Option<Value>; 16]> = SmallVec::new();
            for v in &mut all[mine] {
                if holds(v) {
                    held.push(v.take());
                } else {
                    *v = None;
                }
            }
            drop(all);
        }
    }
}

impl Inner {
    #[inline(always)]
    fn value(&self, slot: Slot) -> Option<Ref<'_, Value>> {
        if let Some((row, at)) = self.members.slot(slot) {
            // No indexing: what a panic would have to undo costs every read.
            Ref::filter_map(row.borrow(), |s| s.get(at)?.as_ref()).ok()
        } else {
            Ref::filter_map(self.slots.borrow(), |s| s.get(slot)).ok()
        }
    }

    fn value_mut(&self, slot: Slot) -> Option<RefMut<'_, Value>> {
        if let Some((row, at)) = self.members.slot(slot) {
            RefMut::filter_map(row.borrow_mut(), |s| s.get_mut(at)?.as_mut()).ok()
        } else {
            RefMut::filter_map(self.slots.borrow_mut(), |s| s.get_mut(slot)).ok()
        }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.engine.count_object(false);
        // The last strong reference is gone. Keep only empty backing allocations,
        // including the box itself, never a reference or an object identity.
        let Relations::Local(cell, _) = &mut self.members else {
            // A reparented sibling may keep the block alive. Free every
            // strong reference in our row even without explicit destroy().
            if let Some(m) = self.members.get() {
                if self.destroyed.get()
                    && let Some(mut natives) = self.natives.take()
                {
                    let renewed = |n: &mut Rc<dyn Native>| Rc::get_mut(n)?.renew().then(|| n.clone());
                    let mut spare = m.natives.take().unwrap_or_default();
                    spare.0 = Rc::downgrade(&self.ty);
                    spare.1.extend(natives.as_mut_slice().iter_mut().map(renewed));
                    m.natives.set(Some(spare));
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

type Children = SmallVec<[Obj; 2]>;
type Scopes = SmallVec<[Rc<Scope>; 2]>;
type BindKey = (u32, Option<Atom>);
type Heard = SmallVec<[Subscribers; 1]>;
type Bindings = SmallVec<[Installed; 1]>;

/// Two words. The slot is beside the handle, as most looks are for another one.
enum Installed {
    One(At, Rc<Binding>),
    Many(At, u32, Rc<Block>),
    Roles(Rc<crate::models::delegates::RoleLinks>),
    // No change can wake this binding. A state can still save and restore it.
    Recipe(Box<(Rc<Scope>, Rc<Code>)>),
    // Zero until this destination's turn in the creation order.
    Shared([u8; 7], Rc<Shared>),
}

impl Installed {
    fn waiting(&self) -> bool {
        match self {
            Self::Shared(id, _) => *id == [0; 7],
            _ => self.record().is_some_and(Record::is_waiting),
        }
    }

    fn pending(&self, obj: &Obj) -> Option<Pending> {
        if !self.waiting() {
            return None;
        }
        match self {
            Self::Shared(_, node) => Some(Pending::Shared(obj.downgrade(), node.clone())),
            _ => self.handle().map(Pending::Local),
        }
    }

    fn local((slot, field): BindKey, b: Handle) -> Self {
        let at = At::new(slot, field.is_some());
        match b {
            Handle::One(b) => Self::One(at, b),
            Handle::Many(block, i) => Self::Many(at, i, block),
        }
    }

    fn shared(node: Rc<Shared>, id: u64) -> Self {
        let [id @ .., _] = id.to_le_bytes();
        Self::Shared(id, node)
    }

    fn shared_id(id: [u8; 7]) -> u64 {
        let [a, b, c, d, e, f, g] = id;
        u64::from_le_bytes([a, b, c, d, e, f, g, 0])
    }

    fn handle(&self) -> Option<Handle> {
        match self {
            Self::One(_, b) => Some(Handle::One(b.clone())),
            Self::Many(_, i, block) => Some(Handle::Many(block.clone(), *i)),
            _ => None,
        }
    }

    #[inline]
    fn record(&self) -> Option<&Record> {
        match self {
            Self::One(_, b) => Some(b.record()),
            Self::Many(_, i, block) => Some(block.get(*i)),
            _ => None,
        }
    }

    /// Of all but [`Self::Roles`], which has many.
    #[inline]
    fn slot(&self) -> Option<u32> {
        match self {
            Self::One(at, _) | Self::Many(at, ..) => at.slot().or_else(|| self.far()),
            Self::Shared(_, node) => Some(node.slot as u32),
            Self::Recipe(recipe) => Some(recipe.1.slot as u32),
            Self::Roles(_) => None,
        }
    }

    #[cold]
    fn far(&self) -> Option<u32> {
        self.record().map(|b| b.destination().0 as u32)
    }

    /// The field of the slot's value that it is of.
    #[inline]
    fn field(&self) -> Option<Atom> {
        match self {
            Self::One(at, _) | Self::Many(at, ..) if at.is_part() => self.record()?.destination().1,
            Self::Recipe(recipe) => recipe.1.field,
            _ => None,
        }
    }

    #[inline]
    fn covers(&self, (slot, field): BindKey) -> bool {
        match self {
            Self::Roles(links) => field.is_none() && links.has(slot as Slot),
            _ => self.slot() == Some(slot) && self.field() == field,
        }
    }
}

/// A slot, and whether the binding is of a field of its value: `font.bold`. In 16 bits, as an entry has no more left.
#[derive(Clone, Copy)]
struct At(u16);

impl At {
    const PART: u16 = 1 << 15;
    /// The slot is past these numbers: the record knows it. Its lowest bits are here all the same.
    const FAR: u16 = 1 << 14;

    #[inline]
    fn new(slot: u32, is_part: bool) -> Self {
        let low = slot as u16 & (Self::FAR - 1);
        let far = if slot >= u32::from(Self::FAR) { Self::FAR } else { 0 };
        Self(low | far | if is_part { Self::PART } else { 0 })
    }

    #[inline]
    fn slot(self) -> Option<u32> {
        let slot = self.0 & !Self::PART;
        (slot < Self::FAR).then_some(slot.into())
    }

    /// Whether it is surely none that shares a bit of [`Slotted`] with the slot.
    #[inline]
    fn is_apart(self, slot: Slot) -> bool {
        (usize::from(self.0) ^ slot) & (Slotted::SLOTS - 1) != 0
    }

    fn is_part(self) -> bool {
        self.0 & Self::PART != 0
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        if let Self::Shared(id, node) = self {
            node.leave(Self::shared_id(*id));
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
    /// What a document wrote for a signal that nothing else hears. It takes the number 0 along into a list.
    Handler(SigId, Rc<Scope>, u16),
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
            Self::One(s, _)
            | Self::Block(s, ..)
            | Self::Readers(s, _)
            | Self::Long(s, _)
            | Self::Handler(s, ..)
            | Self::Mixed(s, _) => *s,
        }
    }

    #[cfg(any(test, feature = "census"))]
    fn len(&self) -> usize {
        match self {
            Self::One(..) | Self::Block(..) | Self::Handler(..) => 1,
            Self::Readers(_, list) => list.len(),
            Self::Long(_, list) => list.len(),
            Self::Mixed(_, list) => list.len(),
        }
    }

    fn has_handlers(&self) -> bool {
        match self {
            Self::Handler(..) => true,
            Self::Mixed(_, list) => list.iter().any(|(_, l)| !matches!(l, Listener::Reader(_) | Listener::Shared(_))),
            _ => false,
        }
    }

    fn add(&mut self, id: u64, listener: Listener, pool: &Buffers) {
        match (self, listener) {
            (Self::Mixed(_, list), l) => Rc::make_mut(list).push((id, l)),
            (entry @ Self::Handler(..), l) => {
                let Self::Handler(signal, scope, func) = &*entry else { unreachable!() };
                let mut list = pool.listener(0, Listener::Qml { scope: scope.clone(), func: (*func).into() });
                Rc::make_mut(&mut list).push((id, l));
                *entry = Self::Mixed(*signal, list);
            }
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
                    Self::Handler(..) | Self::Mixed(..) => unreachable!(),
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
    pub open: crate::binding::Open,
}

impl Buffers {
    /// Gives back what ended objects left.
    pub fn release_all(&self) {
        drop(self.spares.take());
        drop(self.members.take());
        drop(self.slots.take());
        drop(self.listeners.take());
        drop(self.readers.take());
        self.open.close();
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
        let mut s = Slots::new(ty.slot_count());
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

/// What few objects have, in the order it came. Most of those have one or two of all this.
type Extras = SmallVec<[Extra; 2]>;

enum Extra {
    Pin {
        slot: u32,
        /// See [`Obj::pin`].
        _target: Option<Hold>,
    },
    /// See [`Obj::keep_for`].
    Held {
        _by: Hold,
    },
    /// Something a program put on the wrapper of the object, or of the function of it with this handle. See [`Obj::keep_own`].
    Own {
        function: Option<NonZeroU32>,
        _by: Option<Hold>,
    },
    /// What a script owns in the list property of a slot, by its id: how often it is there, and its pin.
    Listed(u32, Box<FxHashMap<u64, (u32, Option<Hold>)>>),
    /// The slot, its target, and the target's slot or `WHOLE`.
    Alias(u32, WeakObj, u32, Option<Atom>),
    Interceptor(u32, Obj),
    Completed(Rc<Scope>, u32),
    PendingHandler(Box<PendingHandler>),
    /// An object of a document, for a slot that is made later.
    PendingChild(Ctx, u32, u32),
    Attached(&'static Class, Obj),
    /// Kept alive with the object: `resources` that aren't children, native helpers.
    Owned(Obj),
    /// What has the object as its `Owned`, where it has no parent.
    Keeper(WeakObj),
    /// A property that JavaScript added.
    Added(Box<(Atom, Value)>),
    /// Of the object in one. See [`Obj::pin`].
    AddedPin(Atom, #[expect(dead_code, reason = "kept for its drop")] Option<Hold>),
}

const WHOLE: u32 = u32::MAX;

impl Extra {
    fn alias(&self, of: u32) -> Option<Alias> {
        match self {
            Self::Alias(slot, obj, at, field) if *slot == of => {
                Some(Alias { obj: obj.clone(), slot: (*at != WHOLE).then_some(*at as Slot), field: *field })
            }
            _ => None,
        }
    }

    fn interceptor(&self, of: u32) -> Option<&Obj> {
        if let Self::Interceptor(slot, o) = self { (*slot == of).then_some(o) } else { None }
    }

    fn attached(&self) -> Option<(&'static Class, &Obj)> {
        if let Self::Attached(class, o) = self { Some((class, o)) } else { None }
    }

    fn owned(&self) -> Option<&Obj> {
        if let Self::Owned(o) = self { Some(o) } else { None }
    }

    fn added(&self) -> Option<&(Atom, Value)> {
        if let Self::Added(p) = self { Some(p) } else { None }
    }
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

    fn announces(&self, alias: &Obj, slot: Slot) -> bool {
        matches!(self, Self::Alias(o, s) if *s == slot as u32 && o.is(alias))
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
            Self::Qml { scope, func } => run_code(scope, *func, args),
            Self::Js(pair) => sender.engine().run(&pair.0, &pair.1, args),
        }
    }
}

fn run_code(scope: &Rc<Scope>, func: u32, args: &[Value]) {
    // What a loader or view let go of has no code of its own any more, though the object is still there.
    if !scope.obj.upgrade().is_some_and(|o| o.0.silent.get()) {
        scope.run_handler(func, args);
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
    #[inline]
    pub fn upgrade(&self) -> Option<Obj> {
        self.0.upgrade().map(Obj).filter(|o| !o.is_destroyed())
    }

    pub fn disconnect(&self, id: u64) {
        if let Some(o) = self.upgrade() {
            o.disconnect(id);
        }
    }

    pub fn same(&self, o: &Self) -> bool {
        self.0.ptr_eq(&o.0)
    }

    pub fn is(&self, o: &Obj) -> bool {
        std::ptr::eq(self.0.as_ptr(), Rc::as_ptr(&o.0))
    }

    /// No other object gets it while this is held.
    pub(crate) fn address(&self) -> usize {
        self.0.as_ptr().addr()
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
        self.0
            .members
            .get()
            .map_or((0, 0), |m| (m.bindings.borrow().len(), m.listeners.borrow().iter().map(Subscribers::len).sum()))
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
            Relations::Local(OnceCell::new(), Writers::for_slots(ty.slot_count()))
        };
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.objects += 1);
        engine.count_object(true);
        let obj = Self(Rc::new(Inner {
            engine: engine.clone(),
            id: engine.next_id(),
            slots: RefCell::new(if matches!(members, Relations::Local(..)) {
                engine.buffers().take_slots(&ty)
            } else {
                Slots::new(ty.slot_count())
            }),
            ty,
            natives: OnceCell::new(),
            members,
            waiting: Slotted::default(),
            parent: Cell::default(),
            contexts: Cell::new(Contexts { outer: ctx, own: None }),
            reserved: Cell::new(false),
            extra: Cell::default(),
            dying: Cell::new(false),
            destroying: Cell::new(false),
            retired: Cell::new(false),
            silent: Cell::new(false),
            destroyed: Cell::new(false),
            written: Cell::default(),
            complete: Cell::new(false),
            js_connected: Cell::new(false),
            held: Cell::default(),
            deferred: Cell::new(0),
            holder: Cell::new(Holder::Parent),
            holds: Cell::new(false),
            js: Cell::new(0),
            known_to_vm: Cell::new(false),
        }));
        #[cfg(feature = "census")]
        crate::census::born(&obj);
        let row = matches!(obj.0.members, Relations::Row(..)).then(|| obj.members());
        let mut spare = row.and_then(|m| m.natives.take());
        let mut again = |i: usize| {
            let (ty, natives) = spare.as_deref_mut()?;
            std::ptr::eq(ty.as_ptr(), Rc::as_ptr(obj.ty())).then(|| natives.get_mut(i)?.take()).flatten()
        };
        let factories = obj.0.ty.factories.iter().enumerate();
        let natives = factories.map(|(i, make)| again(i).unwrap_or_else(|| make(&obj))).collect();
        if obj.0.natives.set(natives).is_err() {
            unreachable!("only Obj::new fills in the native state");
        }
        if let Some(mut spare) = spare
            && let Some(m) = row
        {
            spare.1.clear();
            m.natives.set(Some(spare));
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
            Relations::Local(m, _) => {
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

    pub(crate) fn address(&self) -> usize {
        Rc::as_ptr(&self.0).addr()
    }

    pub(crate) fn js_handle(&self) -> &Cell<u32> {
        &self.0.js
    }

    /// Whether the VM has answers that stand until the object ends ([`psychoscript::HostCtx::keep_always`]): itself, its
    /// functions, or what code in its scope named.
    pub(crate) fn is_known_to_vm(&self) -> &Cell<bool> {
        &self.0.known_to_vm
    }

    pub fn ty(&self) -> &Rc<Type> {
        &self.0.ty
    }

    #[inline]
    pub fn is_class(&self, class: &'static Class) -> bool {
        self.0.ty.is_class(class)
    }

    #[inline]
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

    pub(crate) fn is_destroying(&self) -> bool {
        self.0.destroying.get()
    }

    /// Whether it and what it owns are being destroyed, no more just retired.
    pub fn is_dying(&self) -> bool {
        self.0.dying.get()
    }

    /// Whether its code has run for the last time, which is after its `Component.onDestruction`.
    pub(crate) fn is_silent(&self) -> bool {
        self.0.silent.get() || self.0.dying.get() || self.is_destroyed()
    }

    /// Its own end was told already, and isn't again.
    pub(crate) fn told_its_end(&self) {
        self.0.retired.set(true);
    }

    pub(crate) fn is_retired(&self) -> bool {
        self.0.retired.get()
    }

    pub fn is_complete(&self) -> bool {
        self.0.complete.get()
    }

    fn contexts(&self, get: impl Fn(&Contexts) -> Option<Ctx>) -> Option<Ctx> {
        let contexts = self.0.contexts.take();
        let got = get(&contexts);
        self.0.contexts.set(contexts);
        got
    }

    /// Whether JavaScript can add properties. As in Qt, not to what a document wrote, nor to a singleton but `Qt.application`.
    pub(crate) fn is_extensible(&self) -> bool {
        if self.ty().singleton && !self.is_class(&crate::qt_api::APPLICATION) {
            return false;
        }
        let is_group = |p: Self| p.ty().groups.iter().any(|&g| p.stored_obj(g).as_ref() == Some(self));
        self.contexts(|c| c.outer.clone().or_else(|| c.own.clone())).is_none() || self.parent().is_some_and(is_group)
    }

    pub(crate) fn added(&self, name: Atom) -> Option<Value> {
        self.extras(|e| e.iter().filter_map(Extra::added).find(|p| p.0 == name).map(|p| p.1.clone()))
    }

    pub(crate) fn added_names(&self) -> Vec<Atom> {
        self.extras(|e| e.iter().filter_map(Extra::added).map(|p| p.0).collect())
    }

    pub(crate) fn add_property(&self, name: Atom, value: Value) {
        self.remove_added(name);
        let target = value.as_object();
        self.add_extra(Extra::Added(Box::new((name, value))));
        if let Some(target) = target {
            self.add_extra(Extra::AddedPin(name, self.pin_added(&target)));
        }
    }

    /// Without an owner it keeps the other only as long as scripts have it: the two may know each other.
    fn pin_added(&self, target: &Self) -> Option<Hold> {
        if self.is_owned() {
            return self.pin(target);
        }
        self.note_holding();
        self.engine().js().pin_object(Some(self), target)
    }

    pub(crate) fn remove_added(&self, name: Atom) -> bool {
        let of_it =
            |e: &Extra| matches!(e, Extra::AddedPin(n, _) if *n == name) || e.added().is_some_and(|p| p.0 == name);
        !self.take_extras(of_it).is_empty()
    }

    pub(crate) fn set_ctx(&self, ctx: &Ctx) {
        let own = self.0.contexts.take().own;
        self.0.contexts.set(Contexts { outer: Some(ctx.clone()), own });
    }

    /// Notes the instance of the document that is the object's type. One made by its type's name also belongs there.
    pub(crate) fn set_own_ctx(&self, ctx: &Ctx) {
        let outer = self.0.contexts.take().outer;
        self.0.contexts.set(Contexts { outer, own: Some(ctx.clone()) });
        if self.0.written.get().is_none() {
            self.set_ctx(ctx);
        }
    }

    /// The instance that ends with the object.
    pub(crate) fn own_ctx(&self) -> Option<Ctx> {
        let own = self.contexts(|c| c.own.clone());
        own.or_else(|| self.ctx())
    }

    /// Notes which object of its context's document it is.
    pub(crate) fn set_written(&self, object: u32) {
        self.0.written.set(NonZeroU32::MIN.checked_add(object));
    }

    /// The name of its type as messages about the object give it.
    pub fn type_name(&self) -> Rc<str> {
        let mut chain = std::iter::successors(Some(&*self.0.ty), |t| t.base.as_deref());
        chain
            .find(|t| t.is_part() || t.is_file())
            .map_or_else(|| Rc::from(self.0.ty.class.name), |t| t.name.str().into())
    }

    /// Reports something about the object, with the place it was written.
    pub fn warn(&self, what: &str) {
        self.warn_as(&self.type_name(), what);
    }

    /// The same about something elsewhere, like a binding of it.
    pub(crate) fn warn_at(&self, what: &str, url: &Rc<str>, pos: Pos) {
        self.0.engine.warn(&Error::new(format!("QML {}: {what}", self.type_name())).at(url, pos));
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

    /// Identifies a QML timer firing in a private diagnostic walk.
    pub fn trace_timer(&self, millis: u64) {
        if crate::engine::trace_timers()
            && let Some((url, pos)) = self.place()
        {
            eprintln!("dux-tick {} {millis} {url}:{}", self.type_name(), pos.line);
        }
    }

    /// Where it is written.
    fn place(&self) -> Option<(Rc<str>, Pos)> {
        let root = self.0.ty.object.as_ref().map(|(doc, i)| (doc.url().clone(), doc.object_pos(*i)));
        let own = self.0.written.get().zip(self.ctx());
        let own = own.map(|(i, c)| (c.doc().url().clone(), c.doc().object_pos(i.get() - 1)));
        // A component around an object that stands where one is wanted is where the object is.
        own.or_else(|| crate::builtin::written(self)).or(root)
    }

    pub(crate) fn reserve_ctx(&self) {
        self.0.reserved.set(true);
    }

    pub fn ctx(&self) -> Option<Ctx> {
        if self.0.reserved.replace(false) {
            let (doc, _) = self.ty().object.as_ref().expect("only a document root can defer its context");
            let ctx = Ctx::reserved(doc, self.0.id, self);
            // For a standalone root the two contexts are the same.
            self.set_ctx(&ctx);
            return Some(ctx);
        }
        self.contexts(|c| c.outer.clone())
    }

    fn each_native(&self, mut f: impl FnMut(&Rc<dyn Native>)) {
        // A hook may destroy the object, but never changes this list.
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
    #[inline(always)]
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
            && !self.extras(|e| e.iter().any(|e| e.interceptor(slot as u32).is_some()))
            && self.0.natives.get().is_some_and(|v| v.is_empty())
    }

    pub(crate) fn waiting_for_input(&self, slot: Slot) -> bool {
        self.waiting(slot).is_some()
    }

    pub(crate) fn defer_one(&self) {
        self.0.deferred.set(self.0.deferred.get().saturating_add(1))
    }
    pub(crate) fn resume_one(&self) {
        let n = self.0.deferred.get();
        if n != u16::MAX {
            self.0.deferred.set(n - 1)
        }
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
            if let Some(slot) = entry.slot()
                && entry.record().is_some_and(|b| b.part().is_some())
            {
                slots.push(slot as Slot);
            }
        }
        slots.sort_by_key(|s| match self.0.ty.props[*s].name.str() {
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
        let brief = self.0.ty.brief(slot);
        if brief.has(flag::CONSTANT) && !brief.declared() || !self.is_plain(slot) {
            return None;
        }
        self.0.value(slot)
    }

    /// Nobody has to be told of the property. What a document gives a constant must be there for that, as it can be
    /// read while the object is still being made.
    #[inline]
    pub(crate) fn is_constant(&self, slot: Slot) -> bool {
        let brief = self.0.ty.brief(slot);
        brief.has(flag::CONSTANT) && (!brief.declared() || self.is_complete() || self.0.value(slot).is_some())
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
        let brief = self.0.ty.brief(slot);
        if brief.has(flag::CONSTANT) && !brief.declared() || !self.is_plain(slot) {
            return None;
        }
        match self.0.value(slot).as_deref() {
            Some(v) => Some(self.given(slot, v)),
            None => match brief.kind {
                Kept::Real | Kept::Int | Kept::Bool | Kept::String => self.0.ty.shared_default(slot).cloned(),
                _ => None,
            },
        }
    }

    /// What a property that nothing was written to reads as, if that needs nothing else.
    pub(crate) fn untouched(&self, slot: Slot) -> Option<&Value> {
        let brief = self.0.ty.brief(slot);
        let is_simple = matches!(brief.kind, Kept::Real | Kept::Int | Kept::Bool | Kept::String);
        let is_plain = is_simple && self.is_plain(slot) && self.0.value(slot).is_none();
        if is_plain && (brief.declared() || !brief.has(flag::CONSTANT)) { self.0.ty.shared_default(slot) } else { None }
    }

    pub(crate) fn ready_number(&self, slot: Slot) -> Option<f64> {
        let Value::Number(n) = self.ready_value(slot)? else { return None };
        Some(n)
    }

    fn plain_number(&self, slot: Slot) -> Option<f64> {
        let brief = self.0.ty.brief(slot);
        if brief.has(flag::ALIAS | flag::COMPUTED) || brief.has(flag::CONSTANT) && !brief.declared() {
            return None;
        }
        let Value::Number(n) = *self.0.value(slot).as_deref()? else { return None };
        Some(n)
    }

    /// Reads as a binding does: the running binding will run again when the value changes.
    pub fn read(&self, slot: Slot) -> Value {
        // An alias is read through its target, which is what the binding then depends on.
        if self.0.ty.read_flags(slot) & flag::ALIAS == 0 && !self.is_constant(slot) {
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
        if let Some((row, at)) = self.0.members.slot(slot) {
            return RefMut::map(row.borrow_mut(), |s| {
                s[at].get_or_insert_with(|| initial_for(self, slot, &self.ty().props[slot]))
            });
        }
        self.0.members.note_missed(slot);
        std::cell::RefMut::map(self.0.slots.borrow_mut(), |slots| {
            slots
                .entry(slot, self.ty().slot_count())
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
        // To store the default would hide which write is the first one, see `replace_slot`.
        if self.0.ty.brief(slot).declared()
            && matches!(self.ty().props[slot].ty, PropTy::Native(Ty::Font | Ty::Array | Ty::Seq(_) | Ty::Matrix))
        {
            return read(&initial_for(self, slot, &self.ty().props[slot]));
        }
        read(&self.stored(slot))
    }

    #[inline]
    fn read_live(&self, slot: Slot) -> Value {
        self.read_stored(slot, |v| self.given(slot, v))
    }

    /// What a property that holds `v` reads as.
    #[inline]
    fn given(&self, slot: Slot, v: &Value) -> Value {
        match v {
            Value::Object(o) if o.is_destroyed() => Value::Null,
            Value::List(l) if self.0.ty.brief(slot).kind != Kept::Var => Value::List(l.read_again()),
            v => v.clone(),
        }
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

    /// The list an object itself has for a computed property.
    pub fn stored_list(&self, slot: Slot) -> Value {
        self.stored(slot).clone()
    }

    /// The number a property has now, even if a binding still waits to replace it: for code that follows the
    /// property's changes, and must not run bindings before what they name was created.
    pub fn stored_num(&self, slot: Slot) -> f64 {
        self.materialize(slot);
        if self.is_destroyed() || self.is_complete() || self.0.ty.brief(slot).has(flag::ALIAS | flag::COMPUTED) {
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
            && self.ty().slot_count() <= slot + Slotted::SLOTS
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
        if let Some(index) = self.writers() {
            return index.pending(self, slot, &m.bindings.borrow());
        }
        let mut other = false;
        for entry in m.bindings.borrow().iter().rev() {
            // Most are of other slots, and its state is in another allocation.
            let pending = match entry {
                Installed::One(at, _) | Installed::Many(at, ..) if at.is_apart(slot) => continue,
                Installed::One(_, b) if b.record().is_waiting() => Pending::Local(Handle::One(b.clone())),
                Installed::Many(_, i, block) if block.get(*i).is_waiting() => {
                    Pending::Local(Handle::Many(block.clone(), *i))
                }
                Installed::Shared(id, node) if *id == [0; 7] && node.slot % Slotted::SLOTS == slot % Slotted::SLOTS => {
                    Pending::Shared(self.downgrade(), node.clone())
                }
                _ => continue,
            };
            if entry.slot() == Some(slot as u32) {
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

    fn extras<R>(&self, look: impl FnOnce(&[Extra]) -> R) -> R {
        let Some(all) = self.0.extra.take() else { return look(&[]) };
        let r = look(&all);
        self.0.extra.set(Some(all));
        r
    }

    fn add_extra(&self, extra: Extra) {
        let mut all = self.0.extra.take().unwrap_or_default();
        all.push(extra);
        self.0.extra.set(Some(all));
    }

    /// For the caller to drop, which may end objects.
    fn take_extras(&self, which: impl Fn(&Extra) -> bool) -> Extras {
        let mut taken = Extras::new();
        let Some(mut all) = self.0.extra.take() else { return taken };
        if all.iter().any(&which) {
            for e in std::mem::take(&mut *all) {
                if which(&e) { taken.push(e) } else { all.push(e) }
            }
        }
        if !all.is_empty() {
            self.0.extra.set(Some(all));
        }
        taken
    }

    pub fn alias(&self, slot: Slot) -> Option<Alias> {
        self.extras(|e| e.iter().find_map(|e| e.alias(slot as u32)))
    }

    pub fn set_alias(&self, slot: Slot, alias: Alias) {
        debug_assert!(self.ty().props[slot].has(flag::ALIAS), "only an alias has a target");
        let Alias { obj, slot: at, field } = alias;
        self.add_extra(Extra::Alias(slot as u32, obj, at.map_or(WHOLE, |s| s as u32), field));
        if self.is_listened(SigId::changed(slot)) {
            self.follow_target(slot);
        }
    }

    /// Has an alias announce what its target does, once someone handles the alias's change. It joins the target's
    /// listeners again when others have since: its handlers run after the bindings that had read it before, as in Qt.
    fn follow_target(&self, slot: Slot) {
        let Some(Alias { obj, slot: Some(at), .. }) = self.alias(slot) else { return };
        let Some(target) = obj.upgrade() else { return };
        let signal = SigId::changed(at);
        if let Some(Subscribers::Mixed(_, list)) = target.listeners(signal) {
            let entries: SmallVec<[u64; 2]> =
                list.iter().filter(|(_, l)| l.announces(self, slot)).map(|(id, _)| *id).collect();
            if let Some(&last) = entries.last() {
                let shared = target.ty().singleton.then(|| target.shared_list(at)).flatten();
                let later = shared.is_some_and(|g| g.snapshot().iter().any(|d| d.id > last));
                if !later && list.last().is_some_and(|(id, _)| *id == last) {
                    return;
                }
                let empty = |n: usize| {
                    let part = entries[n]..entries.get(n + 1).copied().unwrap_or(u64::MAX);
                    n > 0 && !self.handles_within(SigId::changed(slot), part)
                };
                let gone: SmallVec<[u64; 2]> = (0..entries.len()).filter(|n| empty(*n)).map(|n| entries[n]).collect();
                if !gone.is_empty() {
                    target.remove_listeners(|_, id, _| gone.contains(&id));
                }
            }
        }
        target.connect_listener(signal, Listener::Alias(self.downgrade(), slot as u32));
    }

    fn forward(&self, l: &Listener, entry: u64, list: &Listeners) {
        if let Listener::Alias(o, slot) = l
            && let Some(o) = o.upgrade()
        {
            self.engine().untracked(|| self.engine().notify(|| self.announce_alias(&o, *slot as Slot, entry, list)));
        }
    }

    fn handles_within(&self, signal: SigId, ids: Range<u64>) -> bool {
        matches!(self.listeners(signal), Some(Subscribers::Mixed(_, list)) if list.iter().any(|(id, _)| ids.contains(id)))
    }

    /// Has the alias at `entry` of this object's listeners run its handlers: those that came between it and its next one.
    fn announce_alias(&self, alias: &Self, slot: Slot, entry: u64, list: &Listeners) {
        let mut entries = list.iter().filter(|(_, l)| l.announces(alias, slot)).map(|(id, _)| *id);
        let first = entries.next().is_none_or(|id| id == entry);
        let next = list.iter().find(|(id, l)| *id > entry && l.announces(alias, slot)).map(|(id, _)| *id);
        if first && next.is_none() {
            return alias.announce(slot);
        }
        let part = if first { 0 } else { entry }..next.unwrap_or(u64::MAX);
        let signal = SigId::changed(slot);
        let Some(Subscribers::Mixed(_, handlers)) = alias.listeners(signal) else { return };
        let valued = alias.0.ty.read_flags(slot) & flag::VALUED != 0;
        let value = valued.then(|| alias.get(slot));
        for (id, l) in handlers.iter().filter(|(id, _)| part.contains(id)) {
            if !matches!(l, Listener::Reader(_) | Listener::Shared(_)) && alias.has_listener(signal, *id) {
                alias.engine().untracked(|| l.run(alias, value.as_slice()));
            }
        }
    }

    /// Stores what bindings and native code hear of, but no handler: for what Qt sets without a signal until an object
    /// is complete.
    pub fn set_unheard(&self, slot: Slot, value: Value) {
        if self.replace_slot(slot, value, false).is_none() {
            return;
        }
        let signal = SigId::changed(slot);
        match self.listeners(signal) {
            Some(Subscribers::Mixed(_, list)) => {
                let heard = |l: &Listener| matches!(l, Listener::Reader(_) | Listener::Shared(_) | Listener::Native(_));
                let list = Rc::new(list.iter().filter(|(_, l)| heard(l)).cloned().collect());
                self.emit_mixed(signal, &[], &list, None)
            }
            Some(Subscribers::Handler(..)) | None => {}
            Some(list) => self.deliver(signal, &[], list),
        }
    }

    /// Points an alias at something else.
    pub(crate) fn retarget(&self, slot: Slot, alias: Alias) {
        drop(self.take_extras(|e| e.alias(slot as u32).is_some()));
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

    /// The same where nothing waits to be run first, for who looks at many.
    #[inline]
    pub fn settled_flag(&self, slot: Slot) -> Option<bool> {
        if self.0.deferred.get() != 0 {
            return None;
        }
        let held = self.0.value(slot).map(|v| matches!(*v, Value::Bool(true)));
        Some(!self.is_destroyed() && held.unwrap_or_else(|| self.read_stored(slot, |v| matches!(v, Value::Bool(true)))))
    }

    pub fn flag(&self, slot: Slot) -> bool {
        if self.is_plain(slot) {
            return self.read_stored(slot, |v| matches!(v, Value::Bool(true)));
        }
        matches!(self.get(slot), Value::Bool(true))
    }

    /// What a property holds, without starting a pending binding: for a filter, which is in the middle of a write that
    /// another field's binding would be lost in.
    pub fn stored_value(&self, slot: Slot) -> Value {
        self.materialize(slot);
        if self.is_destroyed() { Value::Undefined } else { self.read_live(slot) }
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

    /// The list a property holds, if no code has to run for it.
    #[inline]
    pub fn ready_list(&self, slot: Slot) -> Option<crate::ObjList> {
        self.is_plainly(slot).ok()?;
        match self.0.value(slot).as_deref() {
            Some(Value::List(l)) => return l.is_settled().then(|| l.clone()),
            Some(_) => return None,
            None => {}
        }
        // The first look makes it.
        if let Value::List(l) = self.get(slot) { l.is_settled().then_some(l) } else { None }
    }

    /// Whether the object has no other native state than that of its base class.
    pub fn has_only_base(&self) -> bool {
        !self.0.ty.tells && self.0.natives.get().is_some_and(|all| all.len() == 1)
    }

    /// How many a list property has.
    pub fn count(&self, slot: Slot) -> usize {
        let counted = self.ready_count(slot);
        counted.unwrap_or_else(|| if let Value::List(l) = self.get(slot) { l.len() } else { 0 })
    }

    /// The same if no code has to run for it.
    #[inline]
    pub fn ready_count(&self, slot: Slot) -> Option<usize> {
        self.is_plainly(slot).ok()?;
        self.read_stored(slot, |v| if let Value::List(l) = v { l.ready_len() } else { None })
    }

    /// The last one a list property has, if no code has to run for it.
    #[inline]
    pub fn ready_last(&self, slot: Slot) -> Option<Option<Self>> {
        self.is_plainly(slot).ok()?;
        self.read_stored(slot, |v| if let Value::List(l) = v { l.ready_last() } else { None })
    }

    #[inline]
    pub fn objects(&self, slot: Slot) -> Vec<Self> {
        if let Value::List(l) = self.get(slot) { l.to_vec() } else { Vec::new() }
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

    /// The same for an object in a property of a class.
    pub fn set_object(&self, slot: Slot, value: Option<&Self>) {
        let is_plain = self.0.deferred.get() == 0 && !self.is_destroyed() && !self.0.ty.brief(slot).has(flag::ALIAS);
        if !is_plain {
            self.store(slot, Value::object(value.cloned()), false);
        } else if self.0.ty.filters(slot) == 0 || !self.take_object(slot, value) {
            self.put_whole(slot, Value::object(value.cloned()));
        }
    }

    /// Writes several slots before anyone hears of the first.
    pub fn set_together(&self, values: &[(Slot, Value)]) {
        self.start_deferred();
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

    /// The same for two numbers that no class has a say in, which every row after a changed one gets.
    pub(crate) fn set_numbers(&self, slots: [Slot; 2], value: f64) {
        self.start_deferred();
        if self.is_destroyed() {
            return;
        }
        let old = slots.map(|s| self.replace_slot(s, Value::Number(value), false));
        for (s, old) in slots.iter().zip(&old) {
            if let Some(old) = old {
                self.engine().notify(|| self.each_native(|n| n.changed(self, *s, old)));
            }
        }
        slots.iter().zip(&old).filter(|(_, old)| old.is_some()).for_each(|(s, _)| self.announce(*s));
    }

    fn start_deferred(&self) {
        // A handler of the first property can observe the old result of
        // a binding awaiting the second property's notification.
        if self.0.deferred.get() != 0 {
            let pending: Vec<_> = self
                .members()
                .bindings
                .borrow()
                .iter()
                .filter(|entry| entry.record().is_some_and(|b| b.deferred() && b.part().is_none()))
                .filter_map(Installed::handle)
                .collect();
            for b in pending {
                b.run_first()
            }
        }
    }

    /// An assignment in QML: the binding on the property goes.
    pub fn assign(&self, slot: Slot, value: Value) -> Result<(), Error> {
        let info = || &self.0.ty.props[slot];
        // A QML object list keeps its identity. Assignment clears and appends
        // through that list, even when the property itself is readonly.
        if self.0.ty.brief(slot).has(flag::READONLY) && !matches!(info().ty, PropTy::ListOf(_)) {
            return Err(Error::new(format!("TypeError: Cannot assign to read-only property \"{}\"", info().name)));
        }
        if let Some(a) = self.alias(slot) {
            let (Some(target), Some(s)) = (a.obj.upgrade(), a.slot) else {
                return Err(Error::new(format!("Cannot assign to property \"{}\"", info().name)));
            };
            return match a.field {
                Some(f) => target.assign_field(s, f, value),
                None => target.assign(s, value),
            };
        }
        // Qt keeps the binding of a bindable property that is written while it tells of what that binding gave.
        let brief = self.0.ty.brief(slot);
        if brief.has(flag::BINDABLE) && self.engine().bound().get() == (self.id(), slot) {
            // A reset does nothing there.
            if brief.has(flag::RESET) && matches!(value, Value::Undefined) {
                return Ok(());
            }
        } else {
            self.unbind(slot, None);
        }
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
        let value = brief.takes(value)?;
        if brief.has(flag::BINDABLE) {
            self.while_bound(slot, || self.put(slot, value));
        } else {
            self.put(slot, value);
        }
        Ok(())
    }

    /// Whether what is stored in a property goes to its slot: to no alias's target, past no `Behavior`, and with no
    /// binding of it to be run before.
    #[inline]
    fn takes_as_is(&self, brief: Brief) -> bool {
        !brief.has(flag::ALIAS)
            && self.0.deferred.get() == 0
            && !self.extras(|e| e.iter().any(|e| matches!(e, Extra::Interceptor(..))))
    }

    /// The value as the property stores it, as [`Brief::takes`] has it, also of an object, and of what only JavaScript
    /// has in a `var`.
    #[inline]
    pub(crate) fn takes(&self, slot: Slot, brief: Brief, value: Value) -> Result<Value, Value> {
        let fits = match &value {
            Value::Null if brief.kind == Kept::Other && !brief.has(flag::GROUPED) => {
                matches!(self.0.ty.props[slot].ty, PropTy::Object(_) | PropTy::Native(Ty::Object(_)))
            }
            Value::Object(o) if brief.kind == Kept::Other && !brief.has(flag::GROUPED) && !o.is_destroyed() => {
                match self.0.ty.props[slot].ty {
                    PropTy::Native(Ty::Object(name)) => name.is_empty() || o.ty().class.is_named(name),
                    PropTy::Object(want) => Type::accepts(want, o.ty()),
                    _ => false,
                }
            }
            // Of the host's objects one may be a binding.
            Value::Js(r) => brief.kind == Kept::Var && r.is_of_script(),
            _ => false,
        };
        if fits { Ok(value) } else { brief.takes(value) }
    }

    /// Converts and stores, for assignments.
    pub fn write(&self, slot: Slot, value: Value) -> Result<(), Error> {
        self.write_as(slot, value, false)
    }

    /// The same for the value of a binding, about which Qt's messages differ.
    pub(crate) fn write_bound(&self, slot: Slot, value: Value) -> Result<(), Error> {
        if self.0.ty.brief(slot).has(flag::BINDABLE) {
            self.while_bound(slot, || self.write_as(slot, value, true))
        } else {
            self.write_as(slot, value, true)
        }
    }

    /// Stores what a binding gave, and notes that for as long as it is told of.
    #[inline]
    fn while_bound<R>(&self, slot: Slot, store: impl FnOnce() -> R) -> R {
        let before = self.engine().bound().replace((self.id(), slot));
        let r = store();
        self.engine().bound().set(before);
        r
    }

    pub(crate) fn write_as(&self, slot: Slot, value: Value, bound: bool) -> Result<(), Error> {
        if self.is_destroyed() {
            return Ok(());
        }
        let brief = self.0.ty.brief(slot);
        if brief.has(flag::ALIAS)
            && let Some(a) = self.alias(slot)
        {
            return match (a.obj.upgrade(), a.slot) {
                (Some(t), Some(s)) => match a.field {
                    Some(f) => t.put_field(s, f, value, bound),
                    None => t.write_as(s, value, bound),
                },
                _ => Ok(()),
            };
        }
        // A typed result needs neither the list getter (which would allocate
        // an unwritten slot) nor a round trip through JS coercion.
        let value = match self.takes(slot, brief, value) {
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
        if brief.has(flag::GROUPED)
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
            && let is_document = matches!(info.ty, PropTy::ListOf(_))
            && let Some(mut items) = crate::coerce::objects(&self.0.engine, &value, is_document)
        {
            if self.is_destroyed() {
                return Ok(());
            }
            items.retain(|i| {
                // What ended stands for `null`, which a list of a document may hold.
                let fits = i.is_destroyed() && is_document || accepts_item(&info.ty, i);
                if !fits {
                    let of = crate::coerce::item_name(&self.0.engine, &info.ty);
                    self.0.engine.warn(&Error::new(format!("Cannot append {i} to a QML list of {of}*")));
                    if is_document {
                        *i = Self::nothing(&self.0.engine)
                    }
                }
                fits || is_document
            });
            // No class has a say in the list of a document.
            if is_document {
                let same = |(a, b): (&Self, &Self)| a == b || a.is_destroyed() && b.is_destroyed();
                if list.edit(|v| v.len() != items.len() || !v.iter().zip(&items).all(same)) {
                    self.hold_listed(slot, &items, || list.edit(|v| std::mem::replace(v, items.clone())));
                    self.list_changed(slot)
                }
                return Ok(());
            }
            let before = self.hold_listed(slot, &items, || list.edit(std::mem::take));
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
            Value::Bool(b) if info.is_model() => Value::Number(f64::from(*b)),
            Value::Number(n) if info.is_model() && n.is_finite() => Value::Number(n.round()),
            Value::Js(_) if info.is_model() && self.engine().js().is_function(&value) => {
                return Err(Error::new(if bound {
                    crate::coerce::refusal(&self.0.engine, self.ty(), slot, &value, true)
                } else {
                    "Cannot assign JavaScript function to QVariant".into()
                }));
            }
            _ => value,
        };
        let engine = &self.0.engine;
        // Code is told that an address or a function is no flag.
        let value = if bound && matches!(info.ty, PropTy::Native(Ty::Bool)) && !matches!(value, Value::Undefined) {
            Value::Bool(value.truthy())
        } else {
            value
        };
        let v = crate::coerce::to(engine, &info.ty, value)
            .map_err(|v| Error::new(crate::coerce::refusal(engine, self.ty(), slot, &v, bound)))?;
        self.store_written(slot, v);
        Ok(())
    }

    pub fn write_field(&self, slot: Slot, field: Atom, value: Value) -> Result<(), Error> {
        self.put_field(slot, field, value, false)
    }

    pub(crate) fn put_field(&self, slot: Slot, field: Atom, value: Value, bound: bool) -> Result<(), Error> {
        if self.ty().brief(slot).has(flag::INLINE_GROUP)
            && !self.has_group(slot)
            && self.0.natives.get().is_some_and(|ns| ns.iter().rev().any(|n| n.init_field(self, slot, field, &value)))
        {
            return Ok(());
        }
        // The other fields' bindings that still wait run after this one, not in the middle of its write.
        let old = if bound && self.0.ty.read_flags(slot) & (flag::ALIAS | flag::GROUPED | flag::COMPUTED) == 0 {
            self.read_live(slot)
        } else {
            self.get(slot)
        };
        if let Value::Object(group) = &old {
            let s = group.ty().slot(field).ok_or_else(|| Error::new(format!("Cannot assign to \"{field}\"")))?;
            return group.write_as(s, value, bound);
        }
        let value = match &value {
            Value::Js(js) => self.engine().js().list_field(js, field).unwrap_or(value),
            _ => value,
        };
        // Of this binding Qt says nothing.
        if bound && matches!((&old, &value), (Value::Easing(_), Value::Undefined)) && field == crate::atom::known::TYPE
        {
            return Ok(());
        }
        let engine = &self.0.engine;
        let told = crate::qt_values::write(engine, &old, field, &value);
        let new = told.or_else(|| crate::valuetype::set(&old, field, &value)).ok_or_else(|| {
            let from = crate::coerce::describe(engine, &value, bound);
            let to = crate::coerce::field_name(&old, field);
            Error::new(format!("{} assign {from} to {to}", if bound { "Unable to" } else { "Cannot" }))
        })?;
        self.store(slot, new, true);
        Ok(())
    }

    fn coerce_number(&self, slot: Slot, n: f64) -> Option<f64> {
        match self.0.ty.brief(slot).kind {
            Kept::Int => Some(f64::from(crate::coerce::to_int32(n))),
            Kept::Real => Some(n),
            _ => None,
        }
    }

    /// Stores a number in the place of another, and gives that one if this is news. `None` if it wasn't one.
    #[inline]
    pub fn replace_number(&self, slot: Slot, n: f64) -> Option<Option<f64>> {
        if self.0.ty.read_flags(slot) & flag::ALWAYS != 0 {
            return None;
        }
        let mut held = self.0.value_mut(slot)?;
        let Value::Number(held) = &mut *held else { return None };
        let old = std::mem::replace(held, n);
        // Another sign of zero is kept, but no news.
        if old.to_bits() != n.to_bits() {
            self.invalidate_shared(slot);
        }
        Some((old != n).then_some(old))
    }

    /// Whether code may write to a property, nothing stands before it, and no binding ends with that.
    #[inline]
    pub(crate) fn is_open(&self, slot: Slot, brief: Brief) -> bool {
        !brief.has(flag::READONLY)
            && !self.is_destroyed()
            && self.0.members.get().is_none_or(|m| !m.bound.has(slot))
            && self.takes_as_is(brief)
    }

    /// Whether another value in an [open](Self::is_open) property is no more than that: nobody hears of it.
    fn is_unheard(&self, slot: Slot, brief: Brief) -> bool {
        !brief.has(flag::ALWAYS | flag::VALUED)
            && !self.may_be_heard(slot)
            && self.0.natives.get().is_some_and(|natives| {
                let ignored = || brief.declared() && !self.0.ty.tells && natives.iter().all(|n| n.ignores_declared());
                natives.is_empty() || ignored()
            })
    }

    /// Whether what code does with the object only changes the object: see [`Class::alone`](crate::types::Class::alone).
    pub(crate) fn is_alone(&self) -> bool {
        let unheard = |m: &Members| m.bindings.borrow().is_empty() && m.listeners.borrow().is_empty();
        self.0.ty.alone && self.0.members.get().is_none_or(unheard) && self.extras(<[_]>::is_empty)
    }

    /// Lets the native class of a lone object store a text: see [`Native::take_text`](crate::types::Native::take_text).
    pub(crate) fn take_text(&self, slot: Slot, text: &str) -> bool {
        !self.is_destroyed()
            && self.0.deferred.get() == 0
            && self.0.natives.get().is_some_and(|all| all.iter().any(|n| n.take_text(self, slot, text)))
    }

    /// A numeric loop can preflight an assignment without performing even a same-value write.
    pub(crate) fn silent_number(&self, slot: Slot) -> bool {
        let brief = self.0.ty.brief(slot);
        self.is_open(slot, brief)
            && self.is_unheard(slot, brief)
            && self.coerce_number(slot, 0.).is_some()
            && self.untracked_number(slot).is_some()
    }

    /// A JS assignment may stay inside the VM only when it cannot call back.
    /// Gives the value back if it may.
    pub(crate) fn assign_unheard(&self, slot: Slot, value: Value) -> Result<(), Value> {
        let brief = self.0.ty.brief(slot);
        if !self.is_open(slot, brief) {
            return Err(value);
        }
        self.replace_unheard(slot, brief, brief.takes(value)?)
    }

    /// The same where the value that is there can be made the other one.
    pub(crate) fn edit_unheard(&self, slot: Slot, brief: Brief, f: impl FnOnce(&mut Value) -> bool) -> bool {
        let edited = self.is_unheard(slot, brief) && self.0.value_mut(slot).is_some_and(|mut v| f(&mut v));
        if edited {
            self.invalidate_shared(slot);
        }
        edited
    }

    /// The same for an [open](Self::is_open) property and a value of its type.
    #[inline]
    pub(crate) fn replace_unheard(&self, slot: Slot, brief: Brief, value: Value) -> Result<(), Value> {
        let is_simple = |v: &Value| matches!(v, Value::Number(_) | Value::Bool(_) | Value::String(_));
        if !is_simple(&value) || !self.is_unheard(slot, brief) {
            if let Value::Number(n) = value
                && !brief.declared()
                && !brief.has(flag::ALWAYS | flag::VALUED)
                && !self.may_be_heard(slot)
                && self.has_only_base()
                && self.0.natives.get().is_some_and(|all| all[0].take_number(self, slot, n))
            {
                return Ok(());
            }
            return Err(value);
        }
        let old = match self.0.value_mut(slot) {
            Some(mut held) if is_simple(&held) => {
                if held.same(&value) {
                    keep_rest(&mut held, &value, brief.declared());
                    return Ok(());
                }
                std::mem::replace(&mut *held, value)
            }
            _ => return Err(value),
        };
        self.invalidate_shared(slot);
        drop(old);
        Ok(())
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
        if self.0.ty.brief(slot).has(flag::ALIAS) {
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
            let i = self.extras(|e| e.iter().find_map(|e| e.interceptor(slot as u32)).cloned());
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
    pub(crate) fn put(&self, slot: Slot, value: Value) {
        if self.0.ty.filters(slot) != 0 {
            let is_taken = match &value {
                Value::Object(o) => self.take_object(slot, Some(o)),
                Value::Null => self.take_object(slot, None),
                _ => false,
            };
            if is_taken {
                return;
            }
        }
        self.put_whole(slot, value);
    }

    fn put_whole(&self, slot: Slot, value: Value) {
        let value = if self.0.ty.filters(slot) == 0 && !cfg!(debug_assertions) {
            value
        } else {
            let Some(value) = self.filtered(slot, value) else { return };
            value
        };
        let old = match value {
            Value::Number(n) if let Some(old) = self.replace_number(slot, n) => old.map(Value::Number),
            value => self.replace_filtered(slot, value),
        };
        if let Some(old) = old {
            self.changed(slot, &old);
        }
    }

    #[inline(never)]
    fn take_object(&self, slot: Slot, value: Option<&Self>) -> bool {
        self.is_complete()
            && self.has_only_base()
            && self.0.natives.get().is_some_and(|all| all[0].take_object(self, slot, value))
    }

    /// Stores what the native classes make of `value`. Gives the old value when it changed.
    fn exchange(&self, slot: Slot, value: Value) -> Option<Value> {
        self.replace_filtered(slot, self.filtered(slot, value)?)
    }

    /// What the native classes make of `value`, if it is to be stored.
    #[inline]
    fn filtered(&self, slot: Slot, mut value: Value) -> Option<Value> {
        let mut filters = self.0.ty.filters(slot);
        if (filters != 0 || cfg!(debug_assertions))
            && let Some(natives) = self.0.natives.get()
        {
            for n in natives {
                if filters & 1 != 0 || cfg!(debug_assertions) {
                    let next = n.filter(self, slot, value);
                    #[cfg(debug_assertions)]
                    debug_assert!(
                        filters & 1 != 0 || (next.is_some() && n.ignores_slot(slot)),
                        "undeclared filter on slot {slot}"
                    );
                    value = next?;
                }
                // Beyond eight states the mask is all ones.
                filters = filters.rotate_right(1);
            }
        }
        // A filter can do anything.
        (!self.is_destroyed()).then_some(value)
    }

    fn replace_filtered(&self, slot: Slot, value: Value) -> Option<Value> {
        let brief = self.0.ty.brief(slot);
        self.replace_known(slot, value, brief.flags & flag::ALWAYS != 0, brief.declared())
    }

    /// A QML property is a strong reference even after conversion from JS to Obj.
    /// Keep the wrapper identity for weak keys until the slot changes or its owner dies.
    fn replace_slot(&self, slot: Slot, value: Value, always: bool) -> Option<Value> {
        self.replace_known(slot, value, always, self.0.ty.brief(slot).declared())
    }

    #[inline(always)]
    fn replace_known(&self, slot: Slot, mut value: Value, always: bool, declared: bool) -> Option<Value> {
        if declared && matches!(value, Value::Array(_)) {
            return self.replace_array(slot, value, always);
        }
        let is_var = || declared && self.0.ty.props[slot].ty == PropTy::Native(Ty::Var);
        if let Value::List(l) = &mut value
            && is_var()
        {
            l.taken()
        }
        let is_same = |old: &Value, new: &Value| match (old, new) {
            _ if always => false,
            // Each list that code reads is another one to Qt.
            (Value::List(a), Value::List(b)) if is_var() => a.is_same_read(b),
            _ => old.same(new),
        };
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
        let old = if let Some((row, at)) = self.0.members.slot(slot) {
            let mut row = row.borrow_mut();
            let held = &mut row[at];
            if let Some(old) = held.as_mut() {
                if is_same(old, &value) {
                    keep_rest(old, &value, declared);
                    return None;
                }
                std::mem::replace(old, value)
            } else {
                let old = default();
                let known = !first && is_same(&old, &value);
                if known && !is_minus_zero(&value) && !(declared && spreads(&value)) {
                    return None;
                }
                *held = Some(value);
                if known {
                    return None;
                }
                old
            }
        } else {
            let mut slots = self.0.slots.borrow_mut();
            if let Some(held) = slots.get_mut(slot) {
                if is_same(held, &value) {
                    keep_rest(held, &value, declared);
                    return None;
                }
                std::mem::replace(held, value)
            } else {
                let old = default();
                let known = !first && is_same(&old, &value);
                if known && !is_minus_zero(&value) && !(declared && spreads(&value)) {
                    return None;
                }
                self.0.members.note_missed(slot);
                *slots.entry(slot, self.ty().slot_count()) = Some(value);
                if known {
                    return None;
                }
                old
            }
        };
        self.invalidate_shared(slot);
        if matches!(old, Value::Object(_)) {
            drop(self.take_extras(|e| matches!(e, Extra::Pin { slot: s, .. } if *s == slot as u32)));
        }
        if let Some(target) = target {
            let pin = self.pin(&target);
            self.add_extra(Extra::Pin { slot: slot as u32, _target: pin });
        }
        Some(old)
    }

    /// Changes the values of a document's `list<int>` or the like where they are, as a loop that writes to a long one
    /// can't copy it at each step. `f` tells whether it changed any. It comes back from a property that takes more.
    pub(crate) fn edit_values<F: FnOnce(&mut Vec<Value>) -> bool>(&self, slot: Slot, f: F) -> Result<(), F> {
        let brief = self.0.ty.brief(slot);
        let PropTy::Native(Ty::Seq(of)) = &self.ty().props[slot].ty else { return Err(f) };
        if !brief.declared()
            || brief.has(flag::ALWAYS)
            || **of == Ty::Var
            || self.is_destroyed()
            || !self.takes_as_is(brief)
            || self.0.ty.filters(slot) != 0
        {
            return Err(f);
        }
        let changed = {
            let Some(mut held) = self.0.value_mut(slot) else {
                let mut all = Vec::new();
                if f(&mut all) {
                    self.put(slot, all.into());
                }
                return Ok(());
            };
            let Value::Array(all) = &mut *held else { return Err(f) };
            let all = Rc::make_mut(all);
            // A NaN is always news, wherever it is.
            f(all) || !matches!(of, Ty::Int | Ty::Bool | Ty::String) && all.iter().any(|v| !v.same(v))
        };
        if changed {
            self.invalidate_shared(slot);
            // No class looks at what a property of a document held.
            self.changed(slot, &Value::Undefined);
        }
        Ok(())
    }

    /// An array of a document's property. A `list<var>` keeps what a script owns as a list of objects does.
    #[inline(never)]
    fn replace_array(&self, slot: Slot, new: Value, always: bool) -> Option<Value> {
        // The first value is told of, whatever it is.
        let always = always || self.0.value(slot).is_none();
        let Value::Array(all) = &new else { return None };
        if !matches!(self.ty().props[slot].ty, PropTy::Native(Ty::Seq(Ty::Var))) {
            return self.replace_known(slot, new, always, false);
        }
        let old = self.read_stored(slot, Value::clone);
        let old: &[Value] = if let Value::Array(old) = &old { old } else { &[] };
        // Most changes are at the end.
        let same = old.iter().zip(&**all).take_while(|(a, b)| a.same(b)).count();
        // Those that ended were counted too.
        fn objects(all: &[Value]) -> impl Iterator<Item = &Obj> + Clone {
            all.iter().filter_map(|v| if let Value::Object(o) = v { Some(o) } else { None })
        }
        let came = objects(&all[same..]);
        let (loose, _whole) = self.before_listed(slot, came.clone());
        let replaced = self.replace_known(slot, new.clone(), always, false);
        self.after_listed(slot, loose, came, objects(&old[same..]));
        replaced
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

    /// From now on the property isn't told when `target` ends.
    pub(crate) fn hold_untold(&self, slot: Slot, target: &Self) {
        if let Some(held) = self.engine().holders().borrow_mut().get_mut(&target.0.id) {
            held.retain(|(o, s)| *s as Slot != slot || o.upgrade().is_none_or(|o| o != *self));
        }
    }

    fn holds(&self, slot: Slot, target: &Self) -> bool {
        !self.is_destroyed() && matches!(self.0.value(slot).as_deref(), Some(Value::Object(o)) if o == target)
    }

    /// Whether it was written in the document of `o`, or around that.
    fn goes_with(&self, o: &Self) -> bool {
        let own = self.contexts(|c| c.outer.clone());
        let Some(own) = own.filter(|c| c.root().as_ref() != Some(self)) else { return false };
        let around = o.contexts(|c| c.outer.clone());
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

    /// The same, where there mostly is a value already.
    pub fn swap_quiet(&self, slot: Slot, value: Value) {
        if !self.is_destroyed()
            && let Some(value) = self.swap(slot, value)
        {
            self.replace_slot(slot, value, true);
        }
    }

    /// Puts a value where there is one of a class's property already. Gives it back if more has to be done for it.
    #[inline]
    fn swap(&self, slot: Slot, value: Value) -> Option<Value> {
        let is_plain = match &value {
            Value::Object(o) => !o.is_script_owned(),
            Value::Null | Value::Bool(_) => true,
            _ => false,
        };
        if !is_plain || self.0.ty.brief(slot).declared() {
            return Some(value);
        }
        let Some(mut held) = self.0.value_mut(slot) else { return Some(value) };
        let pin = |e: &Extra| matches!(e, Extra::Pin { slot: s, .. } if *s == slot as u32);
        if matches!(*held, Value::Object(_)) && self.extras(|all| all.iter().any(pin)) {
            return Some(value);
        }
        let old = std::mem::replace(&mut *held, value);
        drop(held);
        self.invalidate_shared(slot);
        drop(old);
        None
    }

    /// The same where nobody would hear of it but the only native state there is, which does itself what comes with the
    /// change. Gives whether that is so.
    pub fn set_own(&self, slot: Slot, value: impl Into<Value>) -> bool {
        let is_own =
            !self.0.ty.tells && !self.may_be_heard(slot) && self.0.natives.get().is_some_and(|all| all.len() == 1);
        if is_own {
            self.set_quiet(slot, value);
        }
        is_own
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

    pub(crate) fn ends(&self, slot: Slot) -> Option<&'static crate::types::Ends> {
        self.0.natives.get()?.iter().rev().find_map(|n| n.ends(slot))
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
            // Getting the argument can itself run code.
            self.emit(SigId::changed(slot), &[self.get(slot)]);
        } else if self.may_be_heard(slot) {
            self.emit(SigId::changed(slot), &[]);
        }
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
                    Listener::Qml { scope, func } if id == 0 => Subscribers::Handler(signal, scope, func as u16),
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

    /// Whether a binding reads a slot. No answer if that takes looking at more than a few others.
    pub(crate) fn is_reader(&self, slot: Slot, b: &Record) -> Option<bool> {
        let Some(m) = self.0.members.get() else { return Some(false) };
        let all = m.listeners.borrow();
        let Ok(i) = m.signal_index(&all, SigId::changed(slot)) else { return Some(false) };
        // Who read it just now is the last.
        let find = |len: usize, is: &dyn Fn(usize) -> bool| {
            let near = (0..len).rev().take(LONG).any(is);
            (near || len <= LONG).then_some(near)
        };
        match &all[i] {
            Subscribers::Readers(_, list) => find(list.len(), &|i| list[i].is(b)),
            Subscribers::Long(_, list) => find(list.all().len(), &|i| list.all()[i].is(b)),
            Subscribers::Mixed(_, list) => find(list.len(), &|i| matches!(&list[i].1, Listener::Reader(w) if w.is(b))),
            Subscribers::Handler(..) => Some(false),
            one => Some(one.single().is(b)),
        }
    }

    #[cfg(test)]
    pub(crate) fn readers_of(&self, slot: Slot, b: &Record) -> usize {
        match self.listeners(SigId::changed(slot)) {
            None | Some(Subscribers::Handler(..)) => 0,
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
                    m.remove(&mut all, i);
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
            Subscribers::Handler(..) => {}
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

    #[inline]
    fn install(&self, slot: Slot, binding: Installed) {
        let m = self.members();
        m.bound.add(slot);
        self.0.waiting.add(slot);
        let mut list = m.bindings.borrow_mut();
        if let Some(index) = self.writers() {
            let whole = binding.field().is_none() && !self.ty().brief(slot).has(flag::ALIAS);
            index.installed(slot, list.len() + 1, whole);
        }
        list.push(binding);
    }

    fn writers(&self) -> Option<&Writers> {
        // Retirement may already have drained or filtered the list.
        match &self.0.members {
            Relations::Local(_, Some(index)) if index.valid.get() && !self.is_ending() => Some(index),
            _ => None,
        }
    }

    pub(crate) fn bind_shared(&self, node: &Rc<Shared>) {
        self.unbind(node.slot, None);
        self.install(node.slot, Installed::shared(node.clone(), 0));
    }

    pub(crate) fn start_shared(&self, node: &Rc<Shared>) {
        let Some(m) = self.0.members.get() else { return };
        let Some(id) = m.bindings.borrow_mut().iter_mut().find_map(|b| {
            if !matches!(b, Installed::Shared(id, current) if *id == [0; 7] && Rc::ptr_eq(current, node)) {
                return None;
            }
            let id = node.join(self);
            *b = Installed::shared(node.clone(), id);
            Some(id)
        }) else {
            return;
        };
        self.starting(node.slot);
        node.deliver(self, id);
    }

    pub(crate) fn has_shared(&self, slot: Slot, id: u64) -> bool {
        self.0.members.get().is_some_and(|m| {
            m.bindings
                .borrow()
                .iter()
                .any(|b| matches!(b, Installed::Shared(n, node) if Installed::shared_id(*n) == id && node.slot == slot))
        })
    }

    // Bindings

    pub(crate) fn bind_roles(&self, links: Rc<crate::models::delegates::RoleLinks>) {
        if let Some(index) = self.writers() {
            index.valid.set(false);
        }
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
            && self.ty().brief(slot).has(flag::INLINE_GROUP)
            && let Some(g) = self.stored_obj(slot)
            && let Some(s) = g.ty().slot(f)
        {
            return g.bind_handle(s, None, b);
        }
        self.unbind(slot, field);
        self.install(slot, Installed::local((slot as u32, field), b));
    }

    /// Drops the binding on a slot. For a whole value its fields' bindings go too.
    pub fn unbind(&self, slot: Slot, field: Option<Atom>) {
        self.materialize(slot);
        if let Some(f) = field
            && self.ty().brief(slot).has(flag::INLINE_GROUP)
            && let Some(g) = self.stored_obj(slot)
            && let Some(s) = g.ty().slot(f)
        {
            return g.unbind(s, None);
        }
        if self.0.ty.brief(slot).has(flag::ALIAS) {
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
        if let Some(index) = self.writers() {
            if let Some(at) = index.remove(slot) {
                let binding = m.bindings.borrow_mut().remove(at);
                if let Some(b) = binding.record() {
                    b.stop();
                }
            }
            return;
        }
        let mut gone: SmallVec<[Handle; 2]> = SmallVec::new();
        let here = At::new(slot as u32, false);
        m.bindings.borrow_mut().retain(|entry| {
            if let Installed::One(at, _) | Installed::Many(at, ..) = entry
                && at.0 & !At::PART != here.0
            {
                return true;
            }
            if let Installed::Roles(links) = entry {
                links.detach(slot);
                return true;
            }
            if entry.slot() != Some(slot as u32) {
                return true;
            }
            let of = entry.field();
            let hit = field.is_none() || of == field || of.is_none();
            if hit {
                gone.extend(entry.handle());
            }
            !hit
        });
        gone.iter().for_each(|b| b.stop());
    }

    pub(crate) fn keep_recipe(&self, binding: &Rc<Binding>, scope: &Rc<Scope>, code: &Rc<Code>) {
        let Some(m) = self.0.members.get() else { return };
        for entry in m.bindings.borrow_mut().iter_mut() {
            if let Installed::One(_, current) = entry
                && Rc::ptr_eq(current, binding)
            {
                *entry = Installed::Recipe(Box::new((scope.clone(), code.clone())));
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
            .find(|b| b.covers((slot as u32, field)) && !b.record().is_some_and(Record::stopped))
            .map(|b| match b {
                Installed::One(_, b) => b.clone(),
                Installed::Many(at, i, block) => {
                    let saved = Handle::Many(block.clone(), *i).save();
                    *b = Installed::One(*at, saved.clone());
                    saved
                }
                Installed::Recipe(recipe) => {
                    let saved = Binding::from_recipe(self, recipe.0.clone(), recipe.1.clone());
                    *b = Installed::local((slot as u32, field), Handle::One(saved.clone()));
                    saved
                }
                Installed::Shared(_, node) => node.saved(self),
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
                obj.add_extra(Extra::Interceptor(slot as u32, by.clone()));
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

    /// Connects what a document wrote, which nothing disconnects by a number.
    pub(crate) fn connect_code(&self, signal: SigId, scope: Rc<Scope>, func: u32) {
        let heard = || self.0.members.get().is_some_and(|m| m.signal_index(&m.listeners.borrow(), signal).is_ok());
        // The numbers of a singleton's put them in order with its shared readers, and those of an alias's with the
        // readers of its target.
        let ordered = || signal.slot().is_some_and(|s| self.ty().brief(s).has(flag::ALIAS));
        if self.ty().singleton || func > u16::MAX.into() || ordered() || heard() {
            self.connect(signal, Handler::Qml { scope, func });
        } else {
            if let Some(slot) = signal.slot() {
                self.materialize(slot);
            }
            self.connect_as(signal, 0, Listener::Qml { scope, func });
        }
    }

    pub(crate) fn connect_method(&self, signal: SigId, receiver: &Self, index: u32) -> u64 {
        self.connect_listener(signal, Listener::Method(receiver.downgrade(), index))
    }

    fn connect_listener(&self, signal: SigId, listener: Listener) -> u64 {
        if let Some(slot) = signal.slot() {
            self.materialize(slot);
            self.follow_target(slot);
        }
        let id = self.0.engine.next_id();
        self.connect_as(signal, id, listener);
        id
    }

    fn connect_as(&self, signal: SigId, id: u64, listener: Listener) {
        let first = !self.is_listened(signal);
        self.listen(signal, id, listener);
        if first {
            self.each_native(|n| n.listened(self, signal, true));
        }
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
            let signal = entry.signal();
            let mut ids = Vec::new();
            match entry {
                Subscribers::Mixed(_, list) => {
                    for (id, listener) in list.iter() {
                        if !matches!(listener, Listener::Reader(_) | Listener::Shared(_)) && f(signal, *id, listener) {
                            ids.push(*id);
                        }
                    }
                }
                Subscribers::Handler(_, scope, func) => {
                    if f(signal, 0, &Listener::Qml { scope, func: func.into() }) {
                        ids.push(0);
                    }
                }
                _ => {}
            }
            if ids.is_empty() {
                continue;
            }
            let mut all = m.listeners.borrow_mut();
            let Ok(i) = m.signal_index(&all, signal) else { continue };
            let changed = match &mut all[i] {
                Subscribers::Mixed(_, list) => {
                    let current = Rc::make_mut(list);
                    let before = current.len();
                    current.retain(|(id, _)| ids.binary_search(id).is_err());
                    current.len() != before
                }
                Subscribers::Handler(..) if ids[0] == 0 => {
                    m.remove(&mut all, i);
                    true
                }
                _ => false,
            };
            if changed {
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

    /// Whether someone may listen for a change of a slot: `false` is certain, and takes next to nothing to know.
    #[inline]
    pub fn may_be_heard(&self, slot: Slot) -> bool {
        self.0.members.get().is_some_and(|m| m.changes.has(slot.min(Members::BEYOND)))
    }

    /// The same for any of these.
    #[inline]
    pub fn may_hear_any(&self, slots: &[Slot]) -> bool {
        self.0.members.get().is_some_and(|m| slots.iter().any(|&s| m.changes.has(s.min(Members::BEYOND))))
    }

    /// The same for the signals that aren't about a change.
    #[inline]
    pub fn may_hear_named(&self) -> bool {
        // They sort before the others.
        self.0.members.get().is_some_and(|m| m.listeners.borrow().first().is_some_and(|s| s.signal().slot().is_none()))
    }

    /// Whether a binding depends on a property. True already while [`crate::Native::read`] answers its first read.
    pub fn is_read(&self, slot: Slot) -> bool {
        self.observed(SigId::changed(slot), false)
    }

    /// Whether anything at all would be told of a signal.
    pub(crate) fn hears(&self, signal: SigId) -> bool {
        self.0.members.get().is_some_and(|m| m.signal_index(&m.listeners.borrow(), signal).is_ok())
    }

    fn observed(&self, signal: SigId, handlers: bool) -> bool {
        let live = |w: &WeakHandle| w.upgrade().is_some_and(|h| !h.stopped());
        match self.listeners(signal) {
            Some(Subscribers::Mixed(_, l)) => l.iter().any(|(_, l)| match l {
                Listener::Reader(w) => live(w),
                Listener::Shared(g) => !g.is_empty(),
                _ => handlers,
            }),
            Some(Subscribers::Handler(..)) => handlers,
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
        let bindable = signal.slot().filter(|&s| self.ty().brief(s).has(flag::BINDABLE));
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
            Subscribers::Handler(_, scope, func) => {
                self.engine().untracked(|| run_code(&scope, func.into(), args));
            }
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
                    self.forward(l, *id, list);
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
                Listener::Alias(..) if self.has_listener(signal, *id) => self.forward(l, *id, list),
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

    /// Of the document that heard `signal` first: of a type's root, the innermost with a handler.
    pub(crate) fn first_hearer(&self, signal: SigId) -> Option<Ctx> {
        match self.listeners(signal)? {
            Subscribers::Handler(_, scope, _) => Some(scope.ctx.clone()),
            Subscribers::Mixed(_, list) => list.iter().find_map(|(_, l)| match l {
                Listener::Qml { scope, .. } => Some(scope.ctx.clone()),
                _ => None,
            }),
            _ => None,
        }
    }

    fn has_listener(&self, signal: SigId, id: u64) -> bool {
        let Some(m) = self.0.members.get() else { return false };
        let all = m.listeners.borrow();
        m.signal_index(&all, signal).is_ok_and(|i| match &all[i] {
            Subscribers::Handler(..) => id == 0,
            Subscribers::Mixed(_, list) => list.iter().any(|(n, _)| *n == id),
            _ => false,
        })
    }

    // Ownership

    pub fn parent(&self) -> Option<Self> {
        let parent = self.0.parent.take();
        let got = parent.upgrade();
        self.0.parent.set(parent);
        got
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
            m.forget_child(self);
        }
        self.engine().ownership_changed();
        self.0.parent.set(parent.map(Self::downgrade).unwrap_or_default());
        let renewed = parent.is_some() && self.is_script_owned();
        if let Some(p) = parent {
            p.members().children.borrow_mut().push(self.clone());
            self.set_script_owned(false);
            if self.is_holding() {
                p.note_holding();
            }
        }
        if self.is_holding() && !renewed {
            self.refresh_pins();
        }
    }

    pub fn owned_children(&self) -> Vec<Self> {
        self.0.members.get().map_or_else(Vec::new, |m| m.children.borrow().to_vec())
    }

    /// Keeps `o` until this object is destroyed, and destroys it then.
    pub fn own(&self, o: Self) {
        self.engine().ownership_changed();
        if o.parent().is_none() {
            o.add_extra(Extra::Keeper(self.downgrade()));
        }
        o.set_lasting(true);
        self.add_extra(Extra::Owned(o));
    }

    /// The same for one of many, which has no use for a parent: its link to one tells who has it, without more room.
    pub(crate) fn own_row(&self, row: Self) {
        row.0.parent.set(self.downgrade());
        self.own(row);
    }

    /// What ends the object when it goes.
    fn above(&self) -> Option<Self> {
        self.parent().or_else(|| {
            self.extras(|e| e.iter().find_map(|e| if let Extra::Keeper(o) = e { o.upgrade() } else { None }))
        })
    }

    /// Native code keeps the object without being its parent, and tells when it no longer does, unless it destroys it then.
    /// So what a program puts on it stays too. It doesn't on others without an owner, as an event, as nothing tells when
    /// those end.
    pub fn set_lasting(&self, on: bool) {
        let (from, to) = if on { (Holder::Parent, Holder::Native) } else { (Holder::Native, Holder::Parent) };
        if self.0.holder.get() == from {
            self.0.holder.set(to);
            self.renew_pins(true);
        }
    }

    /// Whether something decides when the object goes, or what it is a part of. A document does for its objects, not for a
    /// component that its code asked for.
    fn is_owned(&self) -> bool {
        std::iter::successors(Some(self.clone()), Self::above).any(|o| {
            o.0.holder.get() != Holder::Parent
                || o.ty().singleton
                || o.0.reserved.get()
                || o.0.written.get().is_some()
                || o.contexts(|c| c.own.clone()).is_some()
        })
    }

    pub fn set_script_owned(&self, on: bool) {
        if self.is_script_owned() != on {
            self.0.holder.set(if on { Holder::Script } else { Holder::Parent });
            self.renew_pins(true);
        }
    }

    /// Keeps the object while `holder` has it, if a script owns it: nothing else may. Where a script owns the holder, or what
    /// the holder is a part of, it is kept only as long as a script has that one, unless a JavaScript value in it leads back
    /// there. The holder passes `None` here when it lets go or ends. Kept with the object itself, so that a holder of many
    /// needn't look for it.
    pub fn keep_for(&self, holder: Option<&Self>) {
        let pin = holder.filter(|_| self.is_script_owned()).and_then(|holder| holder.pin(self));
        // Making the pin may have brought one already.
        let old = self.take_extras(|e| matches!(e, Extra::Held { .. }));
        if let Some(pin) = pin {
            self.add_extra(Extra::Held { _by: pin });
        }
        drop(old);
    }

    pub fn is_holding(&self) -> bool {
        self.0.holds.get()
    }

    fn note_holding(&self) {
        let mut at = Some(self.clone());
        while let Some(o) = at.filter(|o| !o.0.holds.replace(true)) {
            at = o.above();
        }
    }

    /// A script owns it, or may once it is made.
    pub(crate) fn is_loose(&self) -> bool {
        matches!(self.0.holder.get(), Holder::Script | Holder::Maker)
    }

    /// Keeps what a program put on the wrapper of this object, or of the function of it with this handle, as long as the
    /// object is there, as Qt does. Where a script owns the object, or what it is a part of, that is as long as a script
    /// has that one: the two may know each other. What one without an owner is given goes with its wrapper.
    pub(crate) fn keep_own(&self, function: Option<u64>) {
        let Ok(of) = function.map(|h| u32::try_from(h + 1).and_then(NonZeroU32::try_from)).transpose() else { return };
        if self.is_destroyed()
            || self.extras(|e| e.iter().any(|e| matches!(e, Extra::Own { function, .. } if *function == of)))
        {
            return;
        }
        self.note_holding();
        self.add_extra(Extra::Own { function: of, _by: None });
        self.hold_own();
    }

    fn hold_own(&self) {
        let all = self.take_extras(|e| matches!(e, Extra::Own { .. }));
        if all.is_empty() || !self.is_owned() {
            return;
        }
        for old in &all {
            let &Extra::Own { function: of, .. } = old else { continue };
            let whole = self.whole();
            // It ends with its wrapper then.
            let is_whole = of.is_none() && whole.as_ref() == Some(self);
            let function = of.map(|h| u64::from(h.get()) - 1);
            let pin = if is_whole { None } else { self.engine().js().pin_own(whole.as_ref(), self, function) };
            if is_whole || pin.is_some() {
                self.add_extra(Extra::Own { function: of, _by: pin });
            }
        }
    }

    /// Keeps the wrapper of what this object holds. What a script owns is kept only as long as a script has the nearest object
    /// from here up that a script owns too, if there is one: the two may know each other. That one itself needs nothing.
    pub(crate) fn pin(&self, target: &Self) -> Option<Hold> {
        self.note_holding();
        // Another target stays for good, unless a script owns this one itself: to look further would cost every object.
        let whole = if target.is_loose() { self.whole() } else { Some(self.clone()).filter(Self::is_script_owned) };
        if whole.as_ref() == Some(target) {
            return None;
        }
        self.engine().js().pin_object(whole.as_ref(), target)
    }

    fn whole(&self) -> Option<Self> {
        std::iter::successors(Some(self.clone()), Self::above).find(Self::is_script_owned)
    }

    /// A list property of a document keeps what a script owns, as a property does with its one value. Each change tells
    /// what comes, and `edit` makes it and gives what left, so that none has to look through the list. An object is loose
    /// from when it is made, or never, so that it is counted each time it comes.
    pub(crate) fn hold_listed(&self, slot: Slot, came: &[Self], edit: impl FnOnce() -> Items) -> Items {
        let (loose, _whole) = self.before_listed(slot, came.iter());
        let gone = edit();
        self.after_listed(slot, loose, came.iter(), gone.iter());
        gone
    }

    fn before_listed<'a>(&self, slot: Slot, mut came: impl Iterator<Item = &'a Self>) -> (bool, Option<Hold>) {
        let loose = came.any(Self::is_loose)
            && matches!(self.ty().props[slot].ty, PropTy::ListOf(_) | PropTy::Native(Ty::Seq(Ty::Var)));
        // A new wrapper of the whole renews the pins in it, which takes the list and its pins as they were. So it is made
        // before the change, if it must be, and kept until the new pins are there.
        let whole = if loose { self.whole().and_then(|w| self.engine().js().pin_object(None, &w)) } else { None };
        (loose, whole)
    }

    fn after_listed<'a>(
        &self,
        slot: Slot,
        loose: bool,
        came: impl Iterator<Item = &'a Self>,
        gone: impl Iterator<Item = &'a Self>,
    ) {
        let this = |e: &Extra| matches!(e, Extra::Listed(s, _) if *s as Slot == slot);
        if !loose && !self.extras(|e| e.iter().any(this)) {
            return;
        }
        let mut held = match self.take_extras(this).pop() {
            Some(Extra::Listed(_, held)) => held,
            _ => Box::default(),
        };
        for o in came {
            if let Some((times, _)) = held.get_mut(&o.id()) {
                *times += 1;
            } else if o.is_loose() {
                held.insert(o.id(), (1, self.pin(o)));
            }
        }
        for o in gone {
            if let Some((times, _)) = held.get_mut(&o.id()) {
                *times -= 1;
                if *times == 0 {
                    held.remove(&o.id());
                }
            }
        }
        if !held.is_empty() {
            self.add_extra(Extra::Listed(slot as u32, held));
        }
    }

    /// Who keeps what depends on what a script owns, and on its wrapper.
    pub(crate) fn refresh_pins(&self) {
        self.renew_pins(self.is_script_owned());
    }

    /// `all` of its own, not only those of what may be a script's.
    fn renew_pins(&self, all: bool) {
        self.each_native(|n| n.pins(self));
        if !self.is_holding() {
            return;
        }
        // Keep old pins alive while installing their replacements. Wrapping a target
        // may follow a property back here, where the list is temporarily empty.
        for old in self.take_extras(|e| matches!(e, Extra::Pin { .. })) {
            let Extra::Pin { slot, .. } = old else { continue };
            let Some(target) = self.stored_obj(slot as Slot) else { continue };
            let same = !all && !target.is_loose() && matches!(old, Extra::Pin { _target: Some(_), .. });
            self.add_extra(if same { old } else { Extra::Pin { slot, _target: self.pin(&target) } });
        }
        for old in &self.take_extras(|e| matches!(e, Extra::Listed(..))) {
            if let Extra::Listed(slot, _) = old {
                let slot = *slot as Slot;
                let all = self.engine().untracked(|| match self.get(slot) {
                    Value::Array(all) => all.iter().filter_map(Value::as_object).collect(),
                    _ => self.objects(slot),
                });
                self.hold_listed(slot, &all, Items::default);
            }
        }
        self.hold_own();
        for old in &self.take_extras(|e| matches!(e, Extra::AddedPin(..))) {
            if let Extra::AddedPin(name, _) = old
                && let Some(Value::Object(target)) = self.added(*name)
            {
                self.add_extra(Extra::AddedPin(*name, self.pin_added(&target)));
            }
        }
        // Groups and attached objects too.
        let mut owned = Vec::new();
        self.each_owned(|o| owned.extend(o.is_holding().then(|| o.clone())));
        owned.iter().for_each(Self::refresh_pins);
    }

    pub(crate) fn keep(&self, on: bool) {
        if on != (self.0.holder.get() == Holder::Maker) {
            self.0.holder.set(if on { Holder::Maker } else { Holder::Parent });
        }
    }

    /// Whether `destroy()` works: on what a document declares or code made, not on what others count on.
    pub(crate) fn is_destructible(&self) -> bool {
        match self.0.holder.get() {
            Holder::Parent | Holder::Native => self.ctx().is_some(),
            Holder::Script => true,
            Holder::Maker => false,
        }
    }

    pub fn is_script_owned(&self) -> bool {
        self.0.holder.get() == Holder::Script
    }

    pub(crate) fn defer_child(&self, slot: Slot, ctx: &Ctx, index: u32) {
        self.add_extra(Extra::PendingChild(ctx.clone(), slot as u32, index));
    }

    /// Build deferred child properties together, in their original context.
    /// Remove them first because a completion handler can reenter the owner.
    pub fn execute_deferred(&self) {
        let pending = self.take_extras(|e| matches!(e, Extra::PendingChild(..)));
        let children: SmallVec<[_; 2]> = pending
            .into_iter()
            .filter_map(|e| {
                if let Extra::PendingChild(ctx, slot, index) = e { Some((slot as Slot, ctx, index)) } else { None }
            })
            .collect();
        if !children.is_empty()
            && !self.is_destroyed()
            && let Err(e) = crate::Making::children(self, &children)
        {
            self.engine().warn(&e);
        }
    }

    /// Keep a lone completed handler on its owner. Reading Component
    /// promotes it to a real connection, even from inside the handler.
    pub(crate) fn keep_completed(&self, scope: Rc<Scope>, func: u32) -> bool {
        if self.has_completed_handler() {
            return false;
        }
        self.add_extra(Extra::Completed(scope, func));
        true
    }

    pub(crate) fn has_completed_handler(&self) -> bool {
        self.extras(|e| e.iter().any(|e| matches!(e, Extra::Completed(..))))
    }

    pub(crate) fn emit_completed(&self) {
        use builtin::{COMPONENT_ATTACHED, component_attached::COMPLETED};
        if self.is_destroyed() {
            return;
        }
        let handler =
            |e: &Extra| if let Extra::Completed(scope, func) = e { Some((scope.clone(), *func)) } else { None };
        let handler = self.extras(|e| e.iter().find_map(handler));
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
        a.0.parent.set(self.downgrade());
        self.engine().ownership_changed();
        self.add_extra(Extra::Attached(class, a.clone()));
        if std::ptr::eq(class, &raw const builtin::COMPONENT_ATTACHED)
            && let Some(Extra::Completed(scope, func)) = self.take_extras(|e| matches!(e, Extra::Completed(..))).pop()
        {
            a.connect_code(builtin::component_attached::COMPLETED, scope, func);
        }
        if self.is_complete() {
            a.mark_complete();
        }
        a
    }

    // A second declaration takes the ordinary path, promoting the first
    // handler before connecting the next one in subscription order.
    pub(crate) fn keep_handler(&self, class: &'static Class, signal: SigId, scope: Rc<Scope>, func: u32) -> bool {
        let is_taken = |e: &Extra| match e {
            Extra::PendingHandler(_) => true,
            _ => e.attached().is_some_and(|(c, _)| std::ptr::eq(c, class)),
        };
        if self.extras(|e| e.iter().any(is_taken)) {
            return false;
        }
        self.add_extra(Extra::PendingHandler(Box::new(PendingHandler { class, signal, scope, func })));
        true
    }

    pub fn attached_if(&self, class: &'static Class) -> Option<Self> {
        let is_late = |e: &Extra| matches!(e, Extra::PendingHandler(h) if std::ptr::eq(h.class, class));
        // There is one or the other.
        let found = self.extras(|all| {
            all.iter().find_map(|e| match e {
                Extra::Attached(c, a) if std::ptr::eq(*c, class) => Some(Some(a.clone())),
                e if class.defer_handlers && is_late(e) => Some(None),
                _ => None,
            })
        });
        if let Some(known) = found? {
            return Some(known);
        }
        let Some(Extra::PendingHandler(h)) = self.take_extras(is_late).pop() else { return None };
        let a = self.attached(class);
        a.connect_code(h.signal, h.scope, h.func);
        Some(a)
    }

    /// The scope of code a document declares on this object, once it has any.
    pub fn scope_in(&self, doc: &crate::link::Doc, component: u32) -> Option<Rc<Scope>> {
        self.0
            .members
            .get()?
            .scopes
            .borrow()
            .iter()
            .find(|s| s.ctx.doc() == doc && s.ctx.component() == component)
            .cloned()
    }

    /// The scope code in `ctx` runs in when it belongs to this object.
    pub fn scope(&self, ctx: &Ctx) -> Rc<Scope> {
        let m = self.members();
        let known = m.scopes.borrow().iter().find(|s| s.ctx == *ctx).cloned();
        known.unwrap_or_else(|| {
            let s = Scope::new(self, ctx);
            m.scopes.borrow_mut().push(s.clone());
            s
        })
    }

    /// The group object behind a [`Ty::Group`] slot, made on first use.
    pub fn group(&self, slot: Slot) -> Option<Self> {
        if !self.0.ty.brief(slot).has(flag::GROUPED) {
            return self.obj(slot);
        }
        if self.is_destroyed() {
            return None;
        }
        if let Some(Value::Object(o)) = self.0.value(slot).as_deref() {
            return Some(o.clone());
        }
        let PropTy::Native(Ty::Group(class)) = self.0.ty.props[slot].ty else { return None };
        let g = Self::new(&self.0.engine, self.0.engine.native_type(class), self.ctx());
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.groups += 1);
        g.0.parent.set(self.downgrade());
        self.engine().ownership_changed();
        self.set_quiet(slot, Value::Object(g.clone()));
        // Move the existing handles, preserving subscription order and any
        // pending first evaluation. Their writes now go through the group.
        if self.ty().brief(slot).has(flag::INLINE_GROUP)
            && let Some(m) = self.0.members.get()
            && m.bound.has(slot)
        {
            m.bindings.borrow_mut().retain(|entry| {
                let (Some(s), field) = (entry.slot(), entry.field()) else { return true };
                if s != slot as u32 {
                    return true;
                }
                let Some(at) = field.and_then(|f| g.ty().slot(f)) else { return true };
                let b = match entry {
                    Installed::Recipe(recipe) => {
                        Handle::One(Binding::from_recipe(self, recipe.0.clone(), recipe.1.clone()))
                    }
                    Installed::Shared(..) | Installed::Roles(..) => return true,
                    _ => entry.handle().expect("one with a record"),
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
        let attached: SmallVec<[_; 2]> =
            self.extras(|e| e.iter().filter_map(Extra::attached).map(|(_, a)| a.clone()).collect());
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
        self.destroy_as(Ending::Object);
    }

    /// Destroys these one after the other. Of many, those that are children leave the list at once: each would look
    /// through all of it, which only for a few is less work.
    pub(crate) fn destroy_all(&self, gone: &[Self]) {
        let mut left = 0;
        for o in gone.iter().filter(|o| gone.len() > 16 && o.parent().as_ref() == Some(self)) {
            o.0.parent.take();
            left += 1;
        }
        if let Some(m) = self.0.members.get().filter(|_| left > 0) {
            let mut all = m.children.borrow_mut();
            let is_ours = |o: &Self| o.parent().is_none();
            let first = all.iter().rposition(|o| {
                left -= usize::from(is_ours(o));
                left == 0
            });
            let rest: Children = all.drain(first.unwrap_or(0)..).filter(|o| !is_ours(o)).collect();
            all.extend(rest);
        }
        gone.iter().for_each(Self::destroy);
    }

    fn destroy_as(&self, ending: Ending) {
        if self.0.destroying.replace(true) {
            return;
        }
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.destroyed += 1);
        if self.0.retired.get() && !self.0.dying.replace(true) {
            // Retirement already notified and stopped the instance. A child
            // with handlers of its own takes the ordinary destruction path.
            if let Some(m) = self.0.members.get() {
                m.stop();
                for scope in m.scopes.borrow().iter() {
                    scope.end();
                }
            }
        } else if !self.0.dying.get() {
            // All code of the tree ends before the first object goes, so that nothing sees it half gone.
            let (tree, _) = self.notify_destruction(self.owned_tree(), ending);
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
                for scope in m.scopes.borrow().iter() {
                    scope.end();
                }
            }
            self.recycle_walk(tree);
        }
        self.each_native(|n| n.leaving(self));
        if self.0.destroyed.replace(true) {
            return;
        }
        if self.0.known_to_vm.get() {
            self.engine().js().end_lasting();
        }
        if let Some(p) = self.0.parent.take().upgrade()
            && let Some(m) = p.0.members.get()
        {
            m.forget_child(self);
        }
        self.engine().ownership_changed();
        let extra = self.0.extra.take();
        let scopes = self.0.members.get().map(|m| m.scopes.take());
        self.each_native(|n| n.destroyed(self));
        let mut children = self.0.members.get().map(|m| m.children.take()).unwrap_or_default();
        // What still has handlers runs them before others hear that the object is gone.
        children.iter().rev().filter(|c| !c.is_ending()).for_each(|c| c.destroy_as(Ending::Row));
        self.leave_holders();
        children.iter().rev().for_each(|c| c.destroy_as(Ending::Row));
        if let Some(extra) = &extra {
            extra.iter().filter_map(Extra::owned).for_each(|o| o.destroy_as(Ending::Row));
            extra.iter().filter_map(Extra::attached).for_each(|(_, a)| a.destroy());
        }
        let listeners = self.0.members.get().map(|m| m.take_listeners());
        for &slot in &self.0.ty.groups {
            let group = self.0.value(slot).as_deref().and_then(Value::as_object);
            if let Some(g) = group {
                g.destroy();
            }
        }
        let slots = std::mem::take(&mut *self.0.slots.borrow_mut());
        self.0.reserved.set(false);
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
            if children.spilled() && m.children.borrow().is_empty() {
                m.children.replace(children);
            }
        }
        if self.0.js.get() != 0 || self.0.known_to_vm.get() {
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
        self.retire_as(Ending::Object);
    }

    pub fn retire_as(&self, ending: Ending) {
        if self.is_ending() {
            return;
        }
        let tree = self.owned_tree();
        self.retire_tree(tree, ending, false, Self::destroy_later);
    }

    /// Retire now but let a view choose when to reclaim the stopped tree.
    /// The scheduler must eventually destroy it unless the owner does.
    ///
    /// `before` gets the tree while all of it still runs.
    pub fn retire_with(&self, ending: Ending, before: impl FnOnce(&[Self]), schedule: impl FnOnce(&Self)) {
        if self.is_ending() {
            return;
        }
        let mut tree = self.owned_tree();
        let changed = self.engine().changes_ownership(|| before(&tree));
        if self.is_ending() {
            return;
        }
        if changed {
            tree.clear();
            self.walk_owned(&mut tree);
        }
        self.retire_tree(tree, ending, true, schedule);
    }

    fn retire_tree(&self, tree: Vec<Self>, ending: Ending, after_draw: bool, schedule: impl FnOnce(&Self)) {
        self.0.retired.set(true);
        let (tree, ran) = self.notify_destruction(tree, ending);
        for o in &tree {
            o.0.retired.set(true);
            o.0.silent.set(true);
        }
        for o in &tree {
            let Some(m) = o.0.members.get() else { continue };
            if after_draw { m.silence() } else { m.stop() }
        }
        self.recycle_walk(tree);
        schedule(self);
        if ran {
            // Those that still have to run do so where Qt's do, not once a view gets to its rows, and what a handler
            // kept of it is gone then.
            self.destroy_later();
        }
    }

    fn recycle_walk(&self, mut tree: Vec<Self>) {
        // Don't retain a very large model or window's high water mark.
        if tree.capacity() <= 4096 {
            tree.clear();
            self.engine().destruction_walk().replace(tree);
        }
    }

    /// Only the backing allocations change, so handles, connection order and snapshots survive.
    pub(crate) fn compact(&self) {
        self.0.slots.borrow_mut().values.shrink_to_fit();
        if let Some(mut extras) = self.0.extra.take() {
            extras.shrink_to_fit();
            self.0.extra.set(Some(extras));
        }
        let Some(m) = self.0.members.get() else { return };
        m.children.borrow_mut().shrink_to_fit();
        let mut bindings = m.bindings.borrow_mut();
        bindings.shrink_to_fit();
        bindings.iter().filter_map(Installed::record).for_each(Record::compact);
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

    /// The object and all that ends with it.
    pub fn owned_tree(&self) -> Vec<Self> {
        let mut all = self.engine().destruction_walk().take();
        self.walk_owned(&mut all);
        all
    }

    /// Whether something in it now waits for `Component.onDestruction`.
    pub fn runs_at_end(&self) -> bool {
        const DESTRUCTION: SigId = builtin::component_attached::DESTRUCTION;
        let all = self.owned_tree();
        let runs = all.iter().any(|o| o.is_class(&builtin::COMPONENT_ATTACHED) && o.is_heard(DESTRUCTION));
        self.recycle_walk(all);
        runs
    }

    /// Runs `Component.onDestruction` in what [`Self::owned_tree`] gave.
    ///
    /// Gives what ends with the object, and whether something ran.
    fn notify_destruction(&self, mut all: Vec<Self>, ending: Ending) -> (Vec<Self>, bool) {
        let instance = self.instance();
        let (others, ran) = self.0.engine.about_to_destroy(&mut all, instance.as_ref(), ending);
        if let Some(c) = instance {
            c.end();
        }
        if !others.is_empty() {
            let mut kept = Vec::new();
            others.iter().for_each(|o| o.walk_owned(&mut kept));
            let kept: FxHashSet<_> = kept.iter().map(Self::id).collect();
            all.retain(|o| !kept.contains(&o.id()));
        }
        (all, ran)
    }

    /// The component instance it is the root of. For one whose type is a document, that of who made it.
    pub(crate) fn instance(&self) -> Option<Ctx> {
        self.own_ctx()?.chain().take_while(|c| c.root().as_ref() == Some(self)).last().cloned()
    }

    /// The outermost owner below `root` that this came with, by what `ctx` was made in.
    pub(crate) fn made_apart(&self, root: &Self, ctx: &Ctx) -> Option<Self> {
        let owners = std::iter::successors(self.parent(), Self::parent).take_while(|o| o != root);
        owners.filter(|o| ctx.chain().any(|c| c.root().as_ref() == Some(o))).last()
    }

    /// When the objects of `ctx` end among those of this root, which is an instance of each document its type builds
    /// on, and of the component that made it.
    pub(crate) fn end_rank(&self, ctx: &Ctx, ending: Ending) -> usize {
        let own = self.contexts(|c| c.own.clone());
        let (Some(own), Some(at)) = (own, ctx.chain().find(|c| c.root().as_ref() == Some(self))) else { return 0 };
        // Counts from the innermost document, as 1.
        let level = |c: &Ctx| {
            let types =
                std::iter::successors(Some(&**self.ty()), |t| t.base.as_deref()).filter_map(|t| t.object.as_ref());
            let is_made_from = |(doc, i): &(Doc, u32)| {
                doc == c.doc() && c.doc().component(c.component()).is_some_and(|c| c.root == *i)
            };
            let outer = types.clone().take_while(|t| !is_made_from(t)).count();
            types.count() - outer
        };
        let level = if own.chain().skip(1).any(|c| c == at) { level(&own) + 1 } else { level(at) };
        match ending {
            Ending::Component => 0,
            Ending::Row => usize::from(level > 1),
            Ending::Object => level.max(2),
        }
    }

    pub(crate) fn walk_owned(&self, all: &mut Vec<Self>) {
        if self.is_destroyed() || self.0.dying.get() {
            return;
        }
        #[cfg(feature = "delegate-profile")]
        crate::delegate_profile::count(|c| c.ownership_visits += 1);
        all.push(self.clone());

        self.each_owned(|o| o.walk_owned(all));
    }

    /// What ends with it, without what ends with those.
    #[inline]
    pub(crate) fn each_owned(&self, mut f: impl FnMut(&Self)) {
        for &slot in &self.0.ty.groups {
            if let Some(Value::Object(g)) = self.0.value(slot).as_deref() {
                f(g);
            }
        }
        if let Some(m) = self.0.members.get() {
            m.children.borrow().iter().for_each(&mut f);
        }
        self.extras(|e| {
            e.iter().filter_map(Extra::owned).for_each(&mut f);
            e.iter().filter_map(Extra::attached).for_each(|(_, a)| f(a));
        });
    }

    // By name

    pub(crate) fn lookup(&self, name: Atom) -> Option<Value> {
        self.0.natives.get()?.iter().rev().find_map(|n| n.lookup(self, name))
    }

    /// Gives the object `o` as what `class.property` reaches on it, with a type made at run time.
    pub(crate) fn attach(&self, class: &'static Class, o: Self) {
        o.0.parent.set(self.downgrade());
        self.engine().ownership_changed();
        self.add_extra(Extra::Attached(class, o));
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

    /// What stands for `null` in a list of objects: one that ended reads like that too.
    pub(crate) fn nothing(engine: &Engine) -> Self {
        let o = Self::of(engine, &crate::builtin::QT_OBJECT);
        o.destroy();
        o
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

fn is_minus_zero(v: &Value) -> bool {
    matches!(v, Value::Number(n) if n.to_bits() == (-0f64).to_bits())
}

/// What Qt compares with some room.
fn spreads(v: &Value) -> bool {
    matches!(v, Value::Point(_) | Value::Size(_) | Value::Rect(_))
}

/// What equals the value isn't always the same: the other zero, and in a declared property a point, size or rectangle
/// that is next to it. That is no news, but it is kept.
fn keep_rest(held: &mut Value, new: &Value, declared: bool) {
    match (held, new) {
        (Value::Number(held), Value::Number(new)) => *held = *new,
        (held, new) if declared && spreads(held) => *held = new.clone(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;
    use crate::engine::tests::Empty;

    crate::class! {
        pub SOURCE "Source": builtin::QT_OBJECT, mod source {
            state: |_| Rc::new(Source::default());
            tells: true;
            props {
                WIDTH "width": Ty::Real;
                HEIGHT "height": Ty::Real;
                AREA "area": Ty::Real, flag::COMPUTED | flag::VALUED;
            }
        }
    }

    #[derive(Default)]
    struct Source(RefCell<Vec<&'static str>>);
    impl Native for Source {
        fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
            if slot == source::WIDTH {
                o.on(SigId::changed(slot), |o, _| o.state::<Source>().unwrap().0.borrow_mut().push("heard"));
            }
        }
        fn announced(&self, _: &Obj, _: Slot) {
            self.0.borrow_mut().push("announced");
        }
        fn read(&self, _: &Obj, slot: Slot) -> Value {
            assert_eq!(slot, source::AREA);
            self.0.borrow_mut().push("read");
            Value::Number(0.)
        }
    }

    #[test]
    fn change_listeners_can_arrive_during_the_write() {
        let e = Engine::new(Empty);
        let o = Obj::of(&e, &SOURCE);
        o.set(source::WIDTH, 3.);
        o.set(source::HEIGHT, 4.);
        o.announce(source::AREA);
        assert_eq!(*o.state::<Source>().unwrap().0.borrow(), ["heard", "announced", "announced", "read"]);
        o.destroy();
        e.shut_down();
    }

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
        assert!(size_of::<Inner>() <= 27 * size_of::<u64>() && size_of::<Members>() <= 21 * size_of::<u64>());
        assert_eq!(size_of::<Installed>(), 2 * size_of::<u64>());
        assert_eq!(size_of::<Extra>(), 3 * size_of::<u64>());
        assert!(size_of::<Record>() <= (7 + usize::from(cfg!(debug_assertions))) * size_of::<u64>());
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
        root.owned_tree().iter().for_each(Obj::compact);
        assert!(!root.members().children.borrow().spilled());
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
        let o = Obj::of(&e, &DEFAULTS);
        let signal = SigId::changed(defaults::WIDTH);
        let log = Rc::new(RefCell::new(Vec::new()));
        // Who goes while the others are told.
        let goes = Rc::new(RefCell::new(None::<Rc<Binding>>));
        let read = |n: u32| {
            let (source, log, goes) = (o.clone(), log.clone(), goes.clone());
            Binding::effect(&o, move || {
                source.read(defaults::WIDTH);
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
                o.announce(defaults::WIDTH);
                assert_eq!(*log.borrow(), told, "{n}");
            }
        }
        assert!(forms.iter().all(|n| *n > 100), "{forms:?}");
        readers.clear();
        assert!(!o.is_read(defaults::WIDTH));
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn readers_share_a_signal_until_a_handler_needs_ordering() {
        assert_eq!(size_of::<Subscribers>(), size_of::<(SigId, Listeners)>());
        let e = Engine::new(Empty);
        let o = Obj::of(&e, &DEFAULTS);
        let signal = SigId::changed(defaults::WIDTH);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let read = |n| {
            let source = o.clone();
            let log = calls.clone();
            Binding::effect(&o, move || {
                source.read(defaults::WIDTH);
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
        o.announce(defaults::WIDTH);
        assert_eq!(*calls.borrow(), [1, 2, 3, 4]);
        o.disconnect(id);
        assert!(o.is_read(defaults::WIDTH));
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
        root.retire_with(Ending::Row, |_| {}, |pending| job = Some(pending.downgrade()));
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
        // More bindings on one object, and more in all, than a plain row has.
        static SOURCE: LazyLock<String> = LazyLock::new(|| {
            let own: String = (0..60).map(|i| format!("property int p{i}: base + {i}\n")).collect();
            let part = "property QtObject o: QtObject { property int base: 1; X }\n".replace('X', &own);
            let parts: String = (0..12).map(|i| part.replace(" o:", &format!(" o{i}:"))).collect();
            format!("import QtQml\nQtObject {{ {parts} }}")
        });
        let e = Engine::new(Empty);
        let url = "file:///Row.qml";
        e.register_embedded("Local", "Row", url, &SOURCE);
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
    fn a_settled_engine_gives_back_the_spare_room_of_singletons() {
        let engine = Engine::new(Empty);
        engine.on_warning(|e| panic!("{e}"));
        let text = "pragma Singleton\nimport QtQml\nQtObject { property real gap: 4 }";
        engine.register_embedded("Local", "Theme", "file:///Theme.qml", text);
        let url = "file:///Host.qml";
        let text = "import QtQml\nimport Local\nQtObject { property QtObject theme: Theme }";
        engine.register_embedded("Local", "Host", url, text);
        let owner = engine.create(url).unwrap();
        let theme = owner.get_named("theme").unwrap().as_object().unwrap();
        let gap = theme.ty().slot(Atom::new("gap")).unwrap();
        let read = |_| {
            let theme = theme.clone();
            Binding::effect(&owner, move || drop(theme.read(gap)))
        };
        let readers: Vec<_> = (0..9).map(read).collect();
        let room = || {
            let listeners = theme.members().listeners.borrow();
            let of = |s: &Subscribers| if let Subscribers::Readers(_, list) = s { Some(list.capacity()) } else { None };
            listeners.iter().find_map(of).unwrap()
        };
        assert!(room() > 9);
        engine.release_unused();
        assert_eq!(room(), 9);
        drop(readers);
        owner.destroy();
        engine.shut_down();
    }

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

    /// A mark that stays makes the next reader look through all bindings of the object.
    #[test]
    fn no_slot_waits_once_its_binding_ran() {
        let e = Engine::new(Empty);
        let url = "file:///Ran.qml";
        let text =
            "import QtQml\nQtObject { property int a: b + 1; property int b: Math.max(c, 2); property int c: 3 }";
        e.register_embedded("Local", "Ran", url, text);
        for _ in 0..3 {
            let o = e.create(url).unwrap();
            assert!(o.0.waiting.is_empty());
            assert_eq!(o.num(o.ty().slot(Atom::new("a")).unwrap()), 4.);
            o.destroy();
        }
        e.shut_down();
    }

    #[test]
    fn many_waiting_parts_are_counted_without_wrapping() {
        let e = Engine::new(Empty);
        let o = Obj::of(&e, &builtin::QT_OBJECT);
        for _ in 0..70_000 {
            o.defer_one();
        }
        for _ in 0..70_000 {
            o.resume_one();
        }
        assert_ne!(o.0.deferred.get(), 0, "it may look for nothing, but never miss one");
        o.destroy();
        e.shut_down();
    }

    fn wide() -> (Engine, Obj, Slot) {
        static SOURCE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            let props: String = (0..300).map(|i| format!("property int p{i}\n")).collect();
            format!("import QtQml\nQtObject {{ id: root\n{props} property alias last: root.p299\nproperty point pos }}")
        });
        let e = Engine::new(Empty);
        e.on_warning(|e| panic!("{e}"));
        let url = "file:///Wide.qml";
        e.register_embedded("Local", "Wide", url, &SOURCE);
        let o = e.create(url).unwrap();
        let slot = o.ty().slot(Atom::new("p299")).unwrap();
        assert!(o.writers().is_some());
        (e, o, slot)
    }

    fn install_number(o: &Obj, slot: Slot, field: Option<Atom>, number: f64) -> Rc<Binding> {
        let b = Binding::new(o, slot, field, crate::binding::Source::Native(Box::new(move || Value::Number(number))));
        o.bind(slot, field, b.clone());
        b
    }

    #[test]
    fn replacing_a_writer_keeps_pending_slots_with_the_same_bit() {
        let (e, o, high) = wide();
        let low = high - 256;
        let old = install_number(&o, high, None, 1.);
        let first = install_number(&o, low, None, 2.);
        let last = install_number(&o, high, None, 3.);
        assert!(old.record().stopped());
        assert!(!o.waiting_for_input(high - 128));
        o.settle(low);
        assert_eq!(o.num(low), 2.);
        assert!(!first.is_waiting());
        assert!(last.is_waiting());
        o.settle(high);
        assert_eq!(o.num(high), 3.);
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn alias_assignment_removes_only_the_target_writer() {
        let (e, o, high) = wide();
        let alias = o.ty().slot(Atom::new("last")).unwrap();
        let target = install_number(&o, high, None, 1.);
        install_number(&o, high - 1, None, 2.);
        o.assign(alias, Value::Number(3.)).unwrap();
        assert!(target.record().stopped());
        o.settle(high);
        assert_eq!(o.num(high), 3.);
        o.settle(high - 1);
        assert_eq!(o.num(high - 1), 2.);
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn fields_of_one_slot_keep_their_order_and_stop_independently() {
        let (e, o, high) = wide();
        let slot = o.ty().slot(Atom::new("pos")).unwrap();
        let x = Some(Atom::new("x"));
        let y = Some(Atom::new("y"));
        let a = install_number(&o, slot, x, 1.);
        let b = install_number(&o, slot, y, 2.);
        let Some(Pending::Local(Handle::One(last))) = o.waiting(slot) else { panic!() };
        assert!(Rc::ptr_eq(&last, &b));
        o.unbind(slot, x);
        assert!(a.record().stopped());
        assert!(b.is_waiting());
        install_number(&o, high, None, 3.);
        o.unbind(slot, None);
        assert!(b.record().stopped());
        o.settle(high);
        assert_eq!(o.num(high), 3.);
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn a_running_binding_can_remove_itself_and_read_the_next_slot() {
        let (e, o, high) = wide();
        let me = o.downgrade();
        let source = crate::binding::Source::Native(Box::new(move || {
            let o = me.upgrade().unwrap();
            o.unbind(high, None);
            o.settle(high - 1);
            assert_eq!(o.num(high - 1), 7.);
            Value::Number(4.)
        }));
        let b = Binding::new(&o, high, None, source);
        o.bind(high, None, b.clone());
        install_number(&o, high - 1, None, 7.);
        b.run_first();
        assert!(b.record().stopped());
        assert!(o.binding(high).is_none());
        assert_eq!(o.num(high), 0.);
        assert_eq!(o.num(high - 1), 7.);
        o.destroy();
        e.shut_down();
    }

    /// The sets of slots have a bit for the first 128.
    #[test]
    fn bindings_and_readers_of_any_slot_are_told_apart() {
        // Each is read by the ones 64 and 128 before it, which are made first and share its bit or its half.
        static SOURCE: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            let props: String = (0..300)
                .map(|n| match n {
                    0..172 => format!("property int p{n}: p{} + p{} + 1\n", n + 64, n + 128),
                    _ => format!("property int p{n}: seed + {n}\n"),
                })
                .collect();
            format!("import QtQml\nQtObject {{ property int seed\n{props} }}")
        });
        let e = Engine::new(Empty);
        e.on_warning(|e| panic!("{e}"));
        let url = "file:///Wide.qml";
        e.register_embedded("Local", "Wide", url, &SOURCE);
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
        // What is made first shares a block, which keeps its places.
        engine.create(url).unwrap().destroy();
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
        assert!(child.members().bindings.borrow().iter().all(|entry| matches!(entry, Installed::Many(..))));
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
