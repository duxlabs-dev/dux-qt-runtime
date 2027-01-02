//! Bindings: a computation, what it writes, and what it read the last time.

mod inputs;
mod long;
mod shared;
pub(crate) use inputs::Known;
use inputs::{Dependency, Inputs};
pub(crate) use long::{LONG, Long, from_ends, place};
pub(crate) use shared::{Readers, Shared};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

use dux_qml::unit::{MathFn, Op, Pos};

use crate::atom::Atom;
use crate::context::{Found, Scope};
use crate::error::Error;
use crate::object::{Obj, WeakObj};
use crate::types::{Kept, Member, PropTy, SigId, Slot, Ty, flag};
use crate::value::Value;

/// Shared by every instance of this step. No reference into the unit is needed.
#[derive(Clone)]
pub struct Code {
    pub(crate) slot: Slot,
    pub(crate) field: Option<Atom>,
    pub(crate) func: u32,
    pub(crate) pos: Pos,
    pub(crate) scalar: Option<Scalar>,
    pub(crate) resolved: OnceCell<Resolved>,
}

/// The whole document shares the answer, never the object of an instance.
/// A derived use can change the receiver type or shadow a property.
#[derive(Clone)]
pub(crate) enum Resolved {
    Other,
    Id { ty: std::rc::Weak<crate::Type>, index: u32, slot: u16 },
    Shared(Rc<Shared>),
}

impl Code {
    pub(crate) fn shared(&self) -> Option<&Rc<Shared>> {
        match self.resolved.get()? {
            Resolved::Shared(node) => Some(node),
            _ => None,
        }
    }

    fn resolve(self: &Rc<Self>, scope: &Rc<Scope>, target: &Obj) -> Resolved {
        if let Some(node) = Shared::prepare(scope, self, target) {
            return Resolved::Shared(node);
        }
        if let Some(s) = self.scalar
            && let Found::Id { out: 0, index } = scope.ctx.doc().found(s.input)
            && let Some(obj) = scope.ctx.ready_id(index)
            && obj.ty().shadowed.is_empty()
            && let Some(Member::Prop(slot)) = obj.ty().member(s.member)
            && let Ok(slot) = slot.try_into()
        {
            return Resolved::Id { ty: Rc::downgrade(obj.ty()), index, slot };
        }
        Resolved::Other
    }
}

pub(crate) enum Pending {
    Local(Handle),
    Shared(WeakObj, Rc<Shared>),
}

impl Pending {
    /// A read always runs a waiting binding. Only its scheduled turn during
    /// creation can turn it into a deferred calculation.
    pub fn initialize(&self) {
        if let Self::Local(b) = self
            && b.defer()
        {
            return;
        }
        self.run_first();
        // The queue and the destination can be the only owners. An observer
        // may already have saved the binding, and a pending warning also
        // keeps a weak handle to it. A block releases all its records together.
        if let Self::Local(Handle::One(binding)) = self
            && let Storage::Single(record) = &binding.0
            && record.state.get() == State::Idle
            && record.inputs(|d| d.len() == 0)
            && Rc::strong_count(binding) == 2
            && Rc::weak_count(binding) == 0
            && let Some((code, scope)) = record.body.code().zip(record.body.scope())
            && let Some(target) = record.target.upgrade()
        {
            target.keep_recipe(binding, &scope, code);
        }
    }

    pub fn run_first(&self) {
        match self {
            Self::Local(b) => b.run_first(),
            Self::Shared(o, node) => {
                if let Some(o) = o.upgrade() {
                    o.start_shared(node)
                }
            }
        }
    }
}

// A component's scopes already belong to the objects that declared them.
// One surviving handle keeps the whole block of records, so a record
// must not itself keep a destroyed sibling's context and scripts alive.
enum Body {
    Linked { scope: std::rc::Weak<Scope>, code: Rc<Code> },
    Apart(Box<Apart>),
}

/// What few bindings are.
enum Apart {
    Code { scope: Rc<Scope>, code: Rc<Code> },
    Role { row: Obj, from: u32, slot: Slot },
    Other { source: Source, slot: Slot, field: Option<Atom> },
}

impl From<Apart> for Body {
    fn from(a: Apart) -> Self {
        Self::Apart(Box::new(a))
    }
}

impl Body {
    #[inline]
    fn code(&self) -> Option<&Rc<Code>> {
        match self {
            Self::Linked { code, .. } => Some(code),
            Self::Apart(a) => {
                if let Apart::Code { code, .. } = &**a {
                    Some(code)
                } else {
                    None
                }
            }
        }
    }

    #[inline]
    fn scope(&self) -> Option<Rc<Scope>> {
        match self {
            Self::Linked { scope, .. } => scope.upgrade(),
            Self::Apart(a) => {
                if let Apart::Code { scope, .. } = &**a {
                    Some(scope.clone())
                } else {
                    None
                }
            }
        }
    }

    fn source(&self) -> Option<&Source> {
        let Self::Apart(a) = self else { return None };
        if let Apart::Other { source, .. } = &**a { Some(source) } else { None }
    }
}

pub(crate) struct Record {
    target: WeakObj,
    body: Body,
    /// Local input slot, once subscribed. MAX means to check the operands.
    local: Cell<u16>,
    deps: Cell<Inputs>,
    #[cfg(debug_assertions)]
    inputs_taken: Cell<bool>,
    /// How many of `deps` the running evaluation read again, in the same order.
    seen: Cell<u32>,
    #[cfg(feature = "delegate-profile")]
    runs: Cell<u8>,
    state: Cell<State>,
    /// How many waiting bindings were being run for a reader when this one started.
    depth: Cell<u16>,
    /// A waiting binding ran on the way and changed what this one had read.
    stale: Cell<bool>,
    /// The engine's clock when it last started.
    started: Cell<[u8; 6]>,
}

/// Linked from a short binding once. Each instance supplies the objects. A
/// local with its subscription installed can use the slot as its input.
#[derive(Clone, Copy)]
pub(crate) struct Scalar {
    input: u32,
    path: Path,
    op: Arithmetic,
    member: Atom,
    literal: f64,
}

#[derive(Clone, Copy)]
enum Path {
    Name,
    Member,
    /// A member that skips the right arm of ?? when it has a value.
    Present,
    /// Less the value of another free name.
    Difference(u32),
    /// Math.min or Math.max of two properties of the same receiver.
    Pair(Atom, MathFn),
}

#[derive(Clone, Copy)]
enum Arithmetic {
    Copy,
    Not,
    Add,
    Sub,
    Mul,
    Div,
    Lt,
    Le,
    Gt,
    Ge,
    Limit(MathFn),
    Select,
}

fn limit(f: MathFn, a: f64, b: f64) -> f64 {
    let min = dux_qml::native::min;
    if f == MathFn::Min { min(a, b) } else { -min(-a, -b) }
}

impl Arithmetic {
    fn parse(ops: &[Op]) -> Option<(Self, f64)> {
        match ops {
            [Op::Return] => Some((Self::Copy, 0.)),
            [Op::Not, Op::Return] => Some((Self::Not, 0.)),
            [Op::Neg, Op::Return] => Some((Self::Mul, -1.)),
            [Op::Number(n), Op::Math(f @ (MathFn::Min | MathFn::Max), 2), Op::Return] => Some((Self::Limit(*f), *n)),
            [Op::Number(n), op, Op::Return] => Some((
                match op {
                    Op::Add => Self::Add,
                    Op::Sub => Self::Sub,
                    Op::Mul => Self::Mul,
                    Op::Div => Self::Div,
                    Op::Lt => Self::Lt,
                    Op::Le => Self::Le,
                    Op::Gt => Self::Gt,
                    Op::Ge => Self::Ge,
                    _ => return None,
                },
                *n,
            )),
            _ => None,
        }
    }
}

impl Scalar {
    /// `base` is the number of the function's first free name, and `names` gives those its program holds.
    pub(crate) fn link(ops: &[Op], base: u32, names: impl Fn(u32) -> Atom) -> Option<Self> {
        // The receiver and member must both be present. Otherwise the
        // evaluator handles optional chaining and runs the fallback once.
        if let [Op::Load(input), Op::GetOptional(key, 2) | Op::Get(key), Op::JumpIfNotNullishKeep(end), .., Op::Return] =
            ops
            && *end as usize == ops.len() - 1
        {
            return Some(Self {
                input: base + input,
                path: Path::Present,
                op: Arithmetic::Copy,
                member: names(*key),
                literal: 0.,
            });
        }
        // A leading literal is interchangeable only for the two symmetric operations.
        let (name, rest, leading) = match ops {
            [Op::Load(name), rest @ ..] => (name, rest, None),
            [Op::Number(n), Op::Load(name), rest @ ..] => (name, rest, Some(*n)),
            _ => return None,
        };
        let (path, member, rest) = match rest {
            // (parent.height - height) / 2, as in the control center's tiles.
            [Op::Get(at), Op::Load(rhs), Op::Sub, rest @ ..] => (Path::Difference(base + rhs), *at, rest),
            [Op::Get(at), Op::Load(again), Op::Get(other), Op::Math(f @ (MathFn::Min | MathFn::Max), 2), rest @ ..]
                if again == name =>
            {
                (Path::Pair(names(*other), *f), *at, rest)
            }
            [Op::Get(at), rest @ ..] => (Path::Member, *at, rest),
            _ => (Path::Name, 0, rest),
        };
        let literal_arm = |op: &Op| matches!(op, Op::Bool(_) | Op::String(_) | Op::Number(_));
        let (op, literal) = match (leading, rest) {
            (Some(n), [Op::Math(f @ (MathFn::Min | MathFn::Max), 2), Op::Return])
                if !matches!(path, Path::Difference(_) | Path::Pair(..)) =>
            {
                (Arithmetic::Limit(*f), n)
            }
            (Some(_), _) => return None,
            (None, [Op::JumpIfFalse(no), a, Op::Jump(end), b, Op::Return])
                if matches!(path, Path::Name) && *no == 4 && *end == 5 && literal_arm(a) && literal_arm(b) =>
            {
                (Arithmetic::Select, 0.)
            }
            _ => Arithmetic::parse(rest)?,
        };
        let member = if matches!(path, Path::Name) { Atom::default() } else { names(member) };
        Some(Self { input: base + name, path, op, member, literal })
    }

    fn project(self, v: Value) -> Value {
        match self.op {
            Arithmetic::Copy => v,
            Arithmetic::Not => Value::Bool(!v.truthy()),
            _ => self.apply(v.number()),
        }
    }

    fn apply(self, x: f64) -> Value {
        Value::Number(match self.op {
            Arithmetic::Not => return Value::Bool(x == 0. || x.is_nan()),
            Arithmetic::Copy => x,
            Arithmetic::Add => x + self.literal,
            Arithmetic::Sub => x - self.literal,
            Arithmetic::Mul => x * self.literal,
            Arithmetic::Div => x / self.literal,
            Arithmetic::Lt => return Value::Bool(x < self.literal),
            Arithmetic::Le => return Value::Bool(x <= self.literal),
            Arithmetic::Gt => return Value::Bool(x > self.literal),
            Arithmetic::Ge => return Value::Bool(x >= self.literal),
            Arithmetic::Limit(f) => limit(f, x, self.literal),
            Arithmetic::Select => unreachable!("a choice needs a boolean input"),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    /// Made while its object is being created: runs when something reads the slot, or at the end of the creation.
    Waiting,
    Deferred,
    Idle,
    /// A plain property copy. The last subscription is its source.
    Linked,
    Running,
    Stopped,
}

pub enum Source {
    /// An expression of a document.
    Code {
        scope: Rc<Scope>,
        func: u32,
    },
    /// `Qt.binding(f)`.
    Js {
        f: Value,
        this: Value,
    },
    Native(Box<dyn Fn() -> Value>),
    /// The word, at this place.
    Undefined(Rc<str>, Pos),
    /// Runs for its effect and writes nothing: a dependency on whatever it reads.
    Effect(Box<dyn Fn()>),
}

fn slot_in(scope: &Scope, found: Found) -> Option<(Obj, Slot)> {
    match found {
        Found::Scope(Member::Prop(slot)) => Some((scope.obj.upgrade()?, slot)),
        Found::Root { out: 0, member: Member::Prop(slot) } => Some((scope.ctx.root()?, slot)),
        _ => None,
    }
}

// Dynamic bindings stand alone. A linked binding gets a public Rc only
// when a state or a Binding object asks to save and restore it.
pub struct Binding(Storage);

enum Storage {
    Single(Record),
    Saved(Rc<Block>, u32),
}

pub(crate) struct Block {
    records: Box<[OnceCell<Record>]>,
    /// The inputs of all in it. None in an [`Open`] block, whose bindings run in no order that would keep those of
    /// one together.
    edges: Option<OnceCell<Rc<RefCell<Vec<Dependency>>>>>,
    pub rows: Option<crate::object::Rows>,
}

#[derive(Clone)]
pub(crate) enum Handle {
    One(Rc<Binding>),
    Many(Rc<Block>, u32),
}

#[derive(Clone)]
pub(crate) enum WeakHandle {
    One(std::rc::Weak<Binding>),
    Many(std::rc::Weak<Block>, u32),
}

impl WeakHandle {
    pub fn upgrade(&self) -> Option<Handle> {
        Some(match self {
            Self::One(b) => Handle::One(b.upgrade()?),
            Self::Many(group, i) => Handle::Many(group.upgrade()?, *i),
        })
    }

    pub fn is(&self, b: &Record) -> bool {
        self.upgrade().is_some_and(|reader| std::ptr::eq(&*reader, b))
    }

    /// Never had a binding, as opposed to one that is gone.
    pub fn is_empty(&self) -> bool {
        matches!(self, Self::One(b) if b.ptr_eq(&std::rc::Weak::new()))
    }
}

impl std::ops::Deref for Handle {
    type Target = Record;
    #[inline(always)]
    fn deref(&self) -> &Record {
        match self {
            Self::One(b) => b.record(),
            Self::Many(group, i) => group.get(*i),
        }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        if let Some(rows) = self.rows.take() {
            rows.recycle(std::mem::take(&mut self.records));
        }
    }
}

impl Block {
    fn room(n: usize) -> Box<[OnceCell<Record>]> {
        (0..n).map(|_| OnceCell::new()).collect()
    }

    #[inline(always)]
    pub fn get(&self, i: u32) -> &Record {
        self.records[i as usize].get().expect("only initialized records have handles")
    }
}

impl Handle {
    pub fn downgrade(&self) -> WeakHandle {
        match self {
            Self::One(b) => WeakHandle::One(Rc::downgrade(b)),
            Self::Many(group, i) => WeakHandle::Many(Rc::downgrade(group), *i),
        }
    }

    /// A handle to keep, which stands for the same record.
    pub fn save(&self) -> Rc<Binding> {
        match self {
            Self::One(b) => b.clone(),
            Self::Many(group, i) => Rc::new(Binding(Storage::Saved(group.clone(), *i))),
        }
    }
}

#[derive(Default)]
pub(crate) struct Batch {
    pub block: Option<Rc<Block>>,
    pub count: usize,
    /// Nobody counted them before.
    is_first: bool,
}

/// The block for what is made the first time, whoever makes it. A part that ends leaves its places empty until the
/// others in the block end too, which are few: most of what a large part has is in blocks of its own.
#[derive(Default)]
pub(crate) struct Open(RefCell<Option<(Rc<Block>, u32)>>);

impl Open {
    /// Not much more than a page.
    const ROOM: usize = 64;

    fn put(&self, b: Record) -> Handle {
        let mut open = self.0.borrow_mut();
        let (block, used) = open
            .get_or_insert_with(|| (Rc::new(Block { rows: None, records: Block::room(Self::ROOM), edges: None }), 0));
        let (block, i) = (block.clone(), *used);
        block.records[i as usize].get_or_init(|| b);
        *used += 1;
        if *used as usize == Self::ROOM {
            *open = None;
        }
        Handle::Many(block, i)
    }

    /// Leaves the block to those that are in it.
    pub fn close(&self) {
        self.0.take();
    }
}

impl Batch {
    pub fn new(engine: &crate::Engine, n: usize, layout: Option<&Rc<crate::object::Layout>>) -> Self {
        // A previous creation supplies a size hint. Aliases can redirect
        // writes and singleton sites can become shared in the meantime.
        let block = (n >= 4 || layout.is_some()).then(|| {
            let (rows, records) = match layout {
                Some(layout) => {
                    let (rows, records) = crate::object::Rows::new(engine, layout, n);
                    (Some(rows), records)
                }
                None => (None, Block::room(n)),
            };
            Rc::new(Block { rows, records, edges: Some(OnceCell::new()) })
        });
        Self { block, count: 0, is_first: n == 0 }
    }

    pub fn input_count(&self) -> usize {
        self.block.as_ref().and_then(|b| b.edges.as_ref()?.get()).map_or(0, |edges| edges.borrow().len())
    }

    fn put(&mut self, b: Record) -> Handle {
        let i = self.count;
        self.count += 1;
        if let Some(block) = &self.block
            && let Some(cell) = block.records.get(i)
        {
            cell.get_or_init(|| b);
            Handle::Many(block.clone(), i as u32)
        } else {
            Handle::One(Rc::new(Binding(Storage::Single(b))))
        }
    }

    // Required model properties run immediately, in role order. Like a
    // document binding they can be removed, saved and restored by a state.
    pub(crate) fn bind_role(&mut self, target: &Obj, slot: Slot, row: &Obj, from: Slot) {
        let b = self.put(Record::make(target, Apart::Role { row: row.clone(), from: from as u32, slot }.into()));
        target.bind_handle(slot, None, b.clone());
        b.run_first();
    }

    pub(crate) fn linked(
        &mut self,
        target: &Obj,
        slot: Slot,
        field: Option<Atom>,
        scope: Rc<Scope>,
        code: &Rc<Code>,
    ) -> Handle {
        // Only an alias can redirect the destination away from the linked slot.
        let code = if slot == code.slot && field == code.field {
            code.clone()
        } else {
            Rc::new(Code { slot, field, resolved: OnceCell::from(Resolved::Other), ..(**code).clone() })
        };
        let b = Record::make(target, Body::Linked { scope: scope.weak(), code });
        if self.is_first {
            self.count += 1;
            return target.engine().buffers().open.put(b);
        }
        self.put(b)
    }
}

impl Binding {
    pub fn new(target: &Obj, slot: Slot, field: Option<Atom>, source: Source) -> Rc<Self> {
        let body = match source {
            Source::Code { scope, func } => Apart::Code {
                scope,
                code: Rc::new(Code { slot, field, func, pos: Pos::default(), scalar: None, resolved: OnceCell::new() }),
            },
            other => Apart::Other { source: other, slot, field },
        };
        Rc::new(Self(Storage::Single(Record::make(target, body.into()))))
    }

    /// Makes the object for a slot when that is first read.
    pub(crate) fn part(target: &Obj, slot: Slot, make: impl Fn() + 'static) -> Rc<Self> {
        let b = Self::new(target, slot, None, Source::Effect(Box::new(make)));
        b.record().state.set(State::Deferred);
        target.defer_one();
        b
    }

    /// A state or Binding element can save one input from a row and later
    /// restore it independently, after the rest of the row has changed.
    pub(crate) fn saved_role(target: &Obj, slot: Slot, row: &Obj, from: Slot) -> Rc<Self> {
        let record = Record::make(target, Apart::Role { row: row.clone(), from: from as u32, slot }.into());
        record.state.set(State::Idle);
        Rc::new(Self(Storage::Single(record)))
    }

    // Keep a failed conversion in the normal pending diagnostic list. A
    // later change during construction can repair it. Never repeat the read.
    pub(crate) fn failed_role(target: &Obj, slot: Slot, row: &Obj, from: Slot, error: Error) {
        let handle = Handle::One(Self::saved_role(target, slot, row, from));
        target.bind_handle(slot, None, handle.clone());
        if !row.ty().brief(from).has(flag::CONSTANT) {
            handle.depend(row, from);
        }
        target.engine().binding_ran(&handle, Some(error));
    }

    pub(crate) fn from_recipe(target: &Obj, scope: Rc<Scope>, code: Rc<Code>) -> Rc<Self> {
        let record = Record::make(target, Apart::Code { scope, code }.into());
        record.state.set(State::Idle);
        Rc::new(Self(Storage::Single(record)))
    }

    /// Runs `f` now, and again whenever something it read changes, for as long as the result is held.
    pub fn effect(owner: &Obj, f: impl Fn() + 'static) -> Rc<Self> {
        let b = Self::new(owner, 0, None, Source::Effect(Box::new(f)));
        b.run_first();
        b
    }

    #[inline(always)]
    pub(crate) fn record(&self) -> &Record {
        match &self.0 {
            Storage::Single(b) => b,
            Storage::Saved(group, i) => group.get(*i),
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.record().is_waiting()
    }
    pub fn run_first(self: &Rc<Self>) {
        Handle::One(self.clone()).run_first()
    }
    pub fn dirty(self: &Rc<Self>, obj: &Obj, signal: SigId) {
        Handle::One(self.clone()).dirty(obj, signal)
    }
    pub fn rerun(self: &Rc<Self>) {
        Handle::One(self.clone()).rerun()
    }
    pub fn stop(&self) {
        self.record().stop()
    }
    pub fn preview(&self) -> Result<Value, Error> {
        self.record().preview()
    }

    /// Reinstall a saved binding and collect its dependencies afresh.
    pub fn restore(self: &Rc<Self>) {
        let record = self.record();
        let Some(target) = record.target.upgrade() else { return };
        let (slot, field) = record.destination();
        target.bind(slot, field, self.clone());
        record.state.set(State::Waiting);
        self.run_first();
    }
}

// Restore the list even when unwinding. Record::drop needs it to unlink readers.
struct InputGuard<'a> {
    record: &'a Record,
    deps: &'a mut Inputs,
}

impl Drop for InputGuard<'_> {
    #[expect(clippy::mem_forget, reason = "there is nothing in the cell while a guard is")]
    #[inline]
    fn drop(&mut self) {
        std::mem::forget(self.record.deps.replace(std::mem::take(self.deps)));
        #[cfg(debug_assertions)]
        self.record.inputs_taken.set(false);
    }
}

impl Record {
    fn make(target: &Obj, body: Body) -> Self {
        Self {
            target: target.downgrade(),
            body,
            local: Cell::new(u16::MAX),
            deps: Cell::default(),
            #[cfg(debug_assertions)]
            inputs_taken: Cell::new(false),
            seen: Cell::new(0),
            #[cfg(feature = "delegate-profile")]
            runs: Cell::new(0),
            state: Cell::new(State::Waiting),
            depth: Cell::default(),
            stale: Cell::default(),
            started: Cell::default(),
        }
    }

    // Working on the reader lists never calls out to QML. Put the inputs
    // back before any evaluation, notification or property write.
    #[expect(clippy::mem_forget, reason = "the guard took them all, and to look for more takes as long as the rest")]
    #[inline]
    fn inputs<T>(&self, f: impl FnOnce(&mut Inputs) -> T) -> T {
        #[cfg(debug_assertions)]
        assert!(!self.inputs_taken.replace(true), "reentrant binding input access");
        let mut deps = self.deps.take();
        let guard = InputGuard { record: self, deps: &mut deps };
        let result = f(guard.deps);
        drop(guard);
        std::mem::forget(deps);
        result
    }

    fn starts(&self, engine: &crate::Engine) {
        self.state.set(State::Running);
        self.depth.set(engine.settling() as u16);
    }

    fn stamp(&self, engine: &crate::Engine) {
        let [a, b, c, d, e, f, ..] = engine.clock().to_le_bytes();
        self.started.set([a, b, c, d, e, f]);
    }

    /// Gives back the room its list of inputs has left.
    pub(crate) fn compact(&self) {
        self.inputs(Inputs::compact);
    }

    /// Which one it is, for as long as anyone holds it.
    pub(crate) fn address(&self) -> usize {
        std::ptr::from_ref(self).addr()
    }

    /// Whether it ran since a change began to be told, and so knows of it.
    pub(crate) fn ran_since(&self, time: u64) -> bool {
        let [a, b, c, d, e, f] = self.started.get();
        u64::from_le_bytes([a, b, c, d, e, f, 0, 0]) >= time
    }

    pub(crate) fn destination(&self) -> (Slot, Option<Atom>) {
        match &self.body {
            Body::Linked { code, .. } => (code.slot, code.field),
            Body::Apart(a) => match &**a {
                Apart::Code { code, .. } => (code.slot, code.field),
                Apart::Role { slot, .. } => (*slot, None),
                Apart::Other { slot, field, .. } => (*slot, *field),
            },
        }
    }

    pub(crate) fn is_live(&self) -> bool {
        self.state.get() != State::Stopped && self.target.upgrade().is_some()
    }

    pub fn is_waiting(&self) -> bool {
        matches!(self.state.get(), State::Waiting | State::Deferred)
    }

    /// The object it makes for its slot, if that is what it is there for.
    pub(crate) fn part(&self) -> Option<(Obj, Slot, &dyn Fn())> {
        let Some(Source::Effect(make)) = self.body.source() else { return None };
        self.deferred().then(|| Some((self.target.upgrade()?, self.destination().0, &**make)))?
    }

    pub(crate) fn deferred(&self) -> bool {
        self.state.get() == State::Deferred
    }
}

impl Handle {
    fn defer(&self) -> bool {
        if self.state.get() != State::Waiting {
            return false;
        }
        let Some(code) = self.body.code() else { return false };
        let Some(Scalar { path: Path::Name, input, op, .. }) = code.scalar else { return false };
        if matches!(
            op,
            Arithmetic::Select
                | Arithmetic::Limit(_)
                | Arithmetic::Lt
                | Arithmetic::Le
                | Arithmetic::Gt
                | Arithmetic::Ge
        ) {
            return false;
        }
        let Some(target) = self.target.upgrade() else { return false };
        let Some(scope) = self.body.scope() else { return false };
        if code.field.is_some() || !scope.obj.is(&target) || !target.can_defer(code.slot) {
            return false;
        }
        let Found::Scope(Member::Prop(source)) = scope.find(input) else { return false };
        // The first reader gets notified before any subsequently connected
        // handlers. An existing handler could see the previous result.
        if source == code.slot || !target.can_defer(source) || target.waiting_for_input(source) {
            return false;
        }
        let from = target.ty().props[source].ty;
        let to = target.ty().props[code.slot].ty;
        let numeric = |t| matches!(t, PropTy::Native(Ty::Int | Ty::Real));
        let total = match op {
            Arithmetic::Not => from == to && matches!(from, PropTy::Native(Ty::Bool)),
            Arithmetic::Copy if from == to && matches!(from, PropTy::Native(Ty::String | Ty::Bool)) => true,
            _ => numeric(from) && numeric(to),
        };
        if !total || self.state.get() != State::Waiting {
            return false;
        }
        self.state.set(State::Deferred);
        target.defer_one();
        // Keep the reader's original position. There is no value or write
        // until a getter or a new observer needs it.
        self.depend(&target, source);
        true
    }

    pub fn run_first(&self) {
        if self.is_waiting() {
            if self.deferred()
                && let Some((target, slot, make)) = self.part()
            {
                target.resume_one();
                self.state.set(State::Idle);
                target.unbind(slot, None);
                target.engine().untracked(make);
                return;
            }
            if self.deferred()
                && let Some(target) = self.target.upgrade()
            {
                target.resume_one();
            }
            if let Some(code) = self.body.code()
                && matches!(code.scalar, Some(Scalar { path: Path::Member, .. }))
                && code.resolved.get().is_none()
                && let Some(scope) = self.body.scope()
                && let Some(target) = self.target.upgrade()
            {
                self.state.set(State::Running);
                let resolved = target.engine().untracked(|| code.resolve(&scope, &target));
                let _ = code.resolved.set(resolved);
                if self.state.get() == State::Stopped {
                    return;
                }
                if let Some(node) = code.shared() {
                    target.bind_shared(node);
                    target.start_shared(node);
                    return;
                }
            }
            self.state.set(State::Idle);
            self.start(true);
        }
    }

    fn start(&self, first: bool) {
        let record: &Record = self;
        let Some(target) = record.target.upgrade() else { return };
        if first
            && let Some(code) = record.body.code()
            && code.field.is_none()
        {
            target.starting(code.slot);
        }
        if let Some(code) = record.body.code()
            && let Some(s) = code.scalar
            && let Some(scope) = record.body.scope()
        {
            let before = record.seen.replace(0);
            if let Some(value) = self.direct(record, &target, &scope, code, s) {
                record.forget_rest(before);
                // Only a plain copy can take the new value directly from a notification.
                let link = matches!(s, Scalar { op: Arithmetic::Copy, path: Path::Name | Path::Member, .. })
                    && code.field.is_none();
                self.forward(&target, value, link);
                return;
            }
            // Nothing was subscribed: the inputs are still those of the last run.
            record.seen.set(before);
        }
        // The direct guards just missed. Do not test them a second time.
        self.evaluate_loop(&target, false);
    }

    /// A connection may fire from a snapshot, after the receiver has
    /// changed. A grouped write can also replace the receiver before its
    /// change signal. In either case resolve the current path again.
    fn linked_value(&self, obj: &Obj, signal: SigId) -> Option<Value> {
        let slot = signal.slot()?;
        let owner = self.inputs(|deps| {
            let is_it = |source: &WeakObj, s: u32| s as usize == slot && source.is(obj);
            if !deps.at(deps.len().checked_sub(1)?, is_it)? {
                return None;
            }
            if deps.len() != 2 {
                return Some(None);
            }
            deps.at(0, |source, slot| Some((source.upgrade()?, slot as usize)))?.map(Some)
        })?;
        // Both the owner and its value may release objects on drop.
        if let Some((owner, field)) = owner {
            let Value::Object(now) = owner.ready_value(field)? else { return None };
            if now != *obj {
                return None;
            }
        }
        obj.ready_value(slot)
    }

    #[inline]
    fn forward(&self, target: &Obj, value: Value, link: bool) {
        #[cfg(feature = "delegate-profile")]
        if link {
            crate::delegate_profile::count(|c| c.forwards += 1);
        } else {
            self.count_run();
        }
        let record: &Record = self;
        record.starts(target.engine());
        record.stamp(target.engine());
        record.stale.set(false);
        let left = match record.body.code() {
            Some(code) if code.field.is_none() => target.deliver_plain(code.slot, value),
            _ => Err(value),
        };
        let error = match left {
            Ok(()) => None,
            Err(value) => record.write(target, Ok(value)).err(),
        };
        target.engine().binding_ran(self, error);
        if record.state.get() == State::Running {
            record.state.set(if link { State::Linked } else { State::Idle });
            if record.stale.get() {
                self.run();
            }
        }
    }

    // No subscription or getter until every operand is known to be plain and
    // settled. Otherwise the normal evaluator must see the reads in order.
    fn direct(&self, record: &Record, target: &Obj, scope: &Scope, code: &Code, scalar: Scalar) -> Option<Value> {
        let doc = scope.ctx.doc();
        let mut own = false;
        let mut receiver = None;
        let mut other = None;
        let (object, slot) = if let Some(Resolved::Id { ty, index, slot }) = code.resolved.get() {
            let obj = scope.ctx.ready_id(*index)?;
            if ty.as_ptr() != Rc::as_ptr(obj.ty()) {
                return None;
            }
            (obj, usize::from(*slot))
        } else {
            match scalar.path {
                Path::Name => match doc.direct(scalar.input)? {
                    crate::body::Direct::Scope(key) => {
                        own = true;
                        (scope.obj.upgrade()?, key.into())
                    }
                    crate::body::Direct::Root(key) => (scope.ctx.root()?, key.into()),
                    crate::body::Direct::Id(_) | crate::body::Direct::Param(_) => return None,
                },
                Path::Member | Path::Present | Path::Difference(_) | Path::Pair(..) => {
                    let found = doc.found(scalar.input);
                    let obj = match found {
                        Found::Id { out: 0, index } => scope.ctx.ready_id(index)?,
                        Found::Constant(Value::Object(o)) if !o.is_destroyed() => o,
                        _ => {
                            let (owner, key) = slot_in(scope, found)?;
                            let Value::Object(o) = owner.ready_value(key)? else { return None };
                            receiver = Some((owner, key));
                            o
                        }
                    };
                    let Member::Prop(slot) = obj.member_in(Some(&scope.ctx), scalar.member)? else { return None };
                    (obj, slot)
                }
            }
        };
        let value = match (scalar.path, scalar.op) {
            (Path::Present, _) => {
                let value = object.ready_value(slot)?;
                if value.is_nullish() {
                    return None;
                }
                value
            }
            (Path::Difference(rhs), _) => {
                let n = object.ready_number(slot)?;
                let (o, key) = slot_in(scope, doc.found(rhs))?;
                let x = n - o.ready_number(key)?;
                other = Some((o, key));
                scalar.apply(x)
            }
            (Path::Pair(name, f), _) => {
                let x = object.ready_number(slot)?;
                let Member::Prop(key) = object.member_in(Some(&scope.ctx), name)? else { return None };
                let n = limit(f, x, object.ready_number(key)?);
                other = Some((object.clone(), key));
                scalar.apply(n)
            }
            (_, Arithmetic::Select) => {
                let Value::Bool(b) = object.ready_value(slot)? else { return None };
                match doc.program(doc.function(code.func))?.get(if b { 2 } else { 4 })? {
                    Op::Bool(b) => Value::Bool(b),
                    Op::String(i) => Value::String(doc.text(i)),
                    Op::Number(n) => Value::Number(n),
                    _ => return None,
                }
            }
            (_, Arithmetic::Copy | Arithmetic::Not) => scalar.project(object.ready_value(slot)?),
            _ => scalar.apply(object.ready_number(slot)?),
        };
        if let Some((o, key)) = receiver {
            // In x.x the two edges can collapse into one. A change of x
            // must still select the new receiver before reading its member.
            if o == object && key == slot {
                return None;
            }
            self.depend_as(record, &o, key);
        }
        self.depend_as(record, &object, slot);
        if let Some((o, key)) = other {
            self.depend_as(record, &o, key);
        }
        if matches!(scalar.path, Path::Name)
            && !matches!(scalar.op, Arithmetic::Select)
            && matches!(value, Value::Number(_))
            && code.field.is_none()
            && object == *target
            && own
        {
            record.local.set(u16::try_from(slot).unwrap_or(u16::MAX));
        }
        #[cfg(feature = "profile-qml")]
        {
            let count = &doc.counts(code.func).native;
            count.set(count.get() + 1);
        }
        Some(value)
    }

    /// Something it read changed.
    pub fn dirty(&self, obj: &Obj, signal: SigId) {
        match self.state.get() {
            State::Idle => self.run(),
            State::Linked => {
                if let Some(value) = self.linked_value(obj, signal)
                    && let Some(target) = self.target.upgrade()
                {
                    self.forward(&target, value, true);
                } else {
                    self.start(false);
                }
            }
            State::Running if obj.engine().is_reading(self, obj, signal.slot()) => {}
            // That happens once for each waiting binding. A loop goes on without them.
            State::Running if obj.engine().settling() > self.depth.get().into() => self.stale.set(true),
            // Qt leaves out who is being told of the same bindable property.
            State::Running if obj.engine().tells_again(obj, signal.slot(), self) => {}
            State::Running => self.warn_loop(),
            State::Waiting | State::Deferred | State::Stopped => {}
        }
    }

    /// Runs an effect its owner wants again though nothing it read changed.
    pub fn rerun(&self) {
        if matches!(self.state.get(), State::Idle | State::Linked) {
            self.start(false);
        }
    }
}

impl Record {
    fn warn_loop(&self) {
        let Some(o) = self.target.upgrade() else { return };
        let mut what = format!("Binding loop detected for property \"{}\"", self.name(&o));
        let place = match self.body.source() {
            Some(Source::Js { f, .. }) => o.engine().js().function_place(f),
            _ => self.body.code().zip(self.body.scope()).map(|(code, s)| (s.ctx.doc().url().clone(), code.pos)),
        };
        if let Some((url, pos)) = place {
            if self.is_bindable() {
                return o.warn_at(&what, &url, pos);
            }
            what.push_str(&format!(":\n{url}:{}:{}", pos.line, pos.column));
        }
        o.warn(&what);
    }

    fn name(&self, o: &Obj) -> String {
        let (slot, field) = self.destination();
        let p = o.ty().props[slot].name;
        field.map_or_else(|| p.to_string(), |f| format!("{p}.{f}"))
    }

    /// Read a suspended binding's current endpoint without installing it.
    pub fn preview(&self) -> Result<Value, Error> {
        let target = self.target.upgrade().ok_or_else(|| Error::new("Binding target was destroyed"))?;
        let engine = target.engine();
        engine.untracked(|| self.evaluate(engine))
    }

    fn evaluate(&self, engine: &crate::Engine) -> Result<Value, Error> {
        let source = match &self.body {
            Body::Linked { scope, code } => {
                return scope.upgrade().ok_or_else(|| Error::new("Binding scope was destroyed"))?.eval(code.func);
            }
            Body::Apart(a) => match &**a {
                Apart::Code { scope, code } => return scope.eval(code.func),
                Apart::Role { row, from, .. } => return Ok(row.read(*from as Slot)),
                Apart::Other { source, .. } => source,
            },
        };
        match source {
            Source::Code { .. } => unreachable!(),
            Source::Js { f, this } => engine.call(f, this, &[]),
            Source::Native(f) => Ok(f()),
            Source::Undefined(..) => Ok(Value::Undefined),
            Source::Effect(f) => {
                f();
                Ok(Value::Undefined)
            }
        }
    }
}

impl Handle {
    #[cfg(feature = "delegate-profile")]
    fn count_run(&self) {
        crate::delegate_profile::count(|c| {
            c.evaluations += 1;
            match self.runs.replace(self.runs.get().saturating_add(1)) {
                0 => c.first += 1,
                1 => c.repeated += 1,
                _ => {}
            }
        });
    }

    fn run(&self) {
        if let Some(target) = self.target.upgrade() {
            self.evaluate_loop(&target, true);
        }
    }

    fn evaluate_loop(&self, target: &Obj, mut try_direct: bool) {
        #[cfg(feature = "delegate-profile")]
        self.count_run();
        // Where a handle leads is looked up each time.
        let record: &Record = self;
        record.starts(target.engine());
        loop {
            record.stamp(target.engine());
            record.stale.set(false);
            let result = self.result(record, target, try_direct);
            try_direct = true;
            if record.state.get() == State::Stopped {
                return;
            }
            if record.stale.get() {
                continue;
            }
            // The write happens as "running": a handler that changes an input of this binding is a loop.
            let written = record.write(target, result);
            target.engine().binding_ran(self, written.err());
            if record.state.get() != State::Running {
                return;
            }
            if !record.stale.get() {
                break;
            }
        }
        record.state.set(State::Idle);
    }

    fn result(&self, record: &Record, target: &Obj, try_direct: bool) -> Result<Value, Error> {
        if try_direct
            && let Some(code) = record.body.code()
            && let Some(s) = code.scalar
            && let Some(scope) = record.body.scope()
        {
            let local = record.local.get();
            if local != u16::MAX {
                if let Some(n) = target.untracked_number(local as usize) {
                    if target.ty().brief(local as usize).has(flag::BINDABLE) && record.is_bindable() {
                        record.read_again(target, local);
                    }
                    #[cfg(feature = "profile-qml")]
                    {
                        let count = &scope.ctx.doc().counts(code.func).native;
                        count.set(count.get() + 1);
                    }
                    return Ok(s.apply(n));
                }
                record.local.set(u16::MAX);
            }
            let before = record.seen.replace(0);
            if let Some(v) = self.direct(record, target, &scope, code, s) {
                record.forget_rest(before);
                return Ok(v);
            }
            record.seen.set(before);
        }
        let before = record.seen.replace(0);
        let result = target.engine().capture(self, || record.evaluate(target.engine()));
        record.forget_rest(before);
        result
    }
}

impl Record {
    fn write(&self, target: &Obj, result: Result<Value, Error>) -> Result<(), Error> {
        let v = match result {
            Ok(v) => v,
            // Qt's bindings are gone with the instance they were made in, also those of an object that lives on.
            Err(_) if self.body.scope().is_some_and(|s| s.ctx.has_ended()) => return Ok(()),
            Err(e) => return Err(self.thrown(e)),
        };
        let (slot, field) = match self.body.code() {
            Some(code) => {
                let brief = target.ty().brief(code.slot);
                // A relative url is meant from where the binding is written.
                if brief.kind == Kept::Url {
                    let Some(scope) = self.body.scope() else { return Ok(()) };
                    return target
                        .engine()
                        .js()
                        .with_caller(&scope.ctx, || Self::assign(target, code.slot, code.field, v))
                        .map_err(|e| self.refused(target, e));
                }
                if code.field.is_none() && !brief.has(flag::BINDABLE) {
                    return target.write_as(code.slot, v, true).map_err(|e| self.refused(target, e));
                }
                (code.slot, code.field)
            }
            None if matches!(self.body.source(), Some(Source::Effect(_))) => return Ok(()),
            None => self.destination(),
        };
        match Self::assign(target, slot, field, v) {
            Ok(()) => Ok(()),
            Err(e) => Err(self.refused(target, e)),
        }
    }

    #[inline]
    fn assign(target: &Obj, slot: Slot, field: Option<Atom>, v: Value) -> Result<(), Error> {
        match field {
            None => target.write_bound(slot, v),
            Some(f) => target.put_field(slot, f, v, true),
        }
    }

    /// An error of the expression, with its place.
    #[cold]
    fn thrown(&self, e: Error) -> Error {
        match self.body.code().zip(self.body.scope()) {
            Some((code, s)) => s.place(e, code.func),
            None => e,
        }
    }

    /// An error of the write, with the place of the binding.
    #[cold]
    fn refused(&self, target: &Obj, e: Error) -> Error {
        match self.body.source() {
            Some(Source::Undefined(url, pos)) => e.at(url, *pos),
            Some(Source::Js { f, .. }) => match target.engine().js().function_place(f) {
                Some((url, pos)) => e.at(&url, Pos { column: 0, ..pos }),
                None => e,
            },
            Some(_) => e,
            None => match self.body.code().zip(self.body.scope()) {
                Some((code, s)) => e.at(s.ctx.doc().url(), code.pos),
                None => e,
            },
        }
    }
}

impl Handle {
    /// The running evaluation read `slot` of `obj`.
    pub(crate) fn depend(&self, obj: &Obj, slot: Slot) {
        self.depend_as(self, obj, slot)
    }

    fn depend_as(&self, record: &Record, obj: &Obj, slot: Slot) {
        // How many inputs at either end of a long list are looked at before all the others.
        const NEAR: usize = 4;
        if record.state.get() == State::Stopped {
            return;
        }
        let slot32 = slot as u32;
        let at = record.seen.get() as usize;
        record.inputs(|deps| {
            if deps.len() != 0 {
                // Most evaluations read what the last one did, in order.
                let is = |source: &WeakObj, slot: u32| slot == slot32 && source.is(obj);
                if deps.at(at, is) == Some(true) {
                    record.seen.set(at as u32 + 1);
                    if obj.ty().brief(slot).has(flag::BINDABLE) && record.is_bindable() {
                        deps.renumber(at, |n| obj.read_again(slot, record, n));
                    }
                    return;
                }
                let read = |i: usize| deps.at(i, is) == Some(true);
                let before = if at <= LONG {
                    from_ends(at.min(deps.len()), read).is_some()
                } else if (0..NEAR).chain(at - NEAR..at).any(read) {
                    // The list that a loop goes through is read before the loop or at each step.
                    true
                } else {
                    // It is among the source's readers if it read this before. The newest of them tell at once when a
                    // binding goes through a whole model.
                    let inputs = obj.engine().known_inputs();
                    let known = inputs.take();
                    match if known.is_none() { obj.is_reader(slot, record) } else { None } {
                        Some(false) => false,
                        Some(true) if at == deps.len() => true,
                        _ => {
                            let mut known = known.unwrap_or_default();
                            let before = known.has(deps, at, obj, slot32);
                            inputs.set(Some(known));
                            before
                        }
                    }
                };
                if before {
                    return;
                }
                deps.truncate(at, record);
            }
            let number = obj.add_reader(slot, self);
            deps.push(self, Dependency { source: obj.downgrade(), slot: slot32, number });
            record.seen.set(at as u32 + 1);
        });
    }
}

impl Record {
    fn is_bindable(&self) -> bool {
        let (slot, field) = self.destination();
        field.is_none() && self.target.upgrade().is_some_and(|o| o.ty().brief(slot).has(flag::BINDABLE))
    }

    fn read_again(&self, target: &Obj, slot: u16) {
        self.inputs(|deps| {
            let is = |source: &WeakObj, s: u32| s == u32::from(slot) && source.is(target);
            if let Some(i) = (0..deps.len()).find(|&i| deps.at(i, is) == Some(true)) {
                deps.renumber(i, |n| target.read_again(slot as usize, self, n));
            }
        });
    }

    /// After a run: what the one before read, as many as `before`, and this one didn't.
    #[inline]
    fn forget_rest(&self, before: u32) {
        let seen = self.seen.get();
        if seen < before {
            self.forget_from(seen as usize);
        }
        debug_assert!(self.inputs(|deps| deps.len() <= seen as usize), "an input is left from an earlier run");
    }

    fn forget_from(&self, at: usize) {
        self.inputs(|deps| deps.truncate(at, self));
    }

    /// A view may postpone unlinking until its scene has drawn. Signals
    /// and pending work must stop reaching the delegate immediately.
    pub(crate) fn silence(&self) {
        if self.deferred()
            && let Some(target) = self.target.upgrade()
        {
            target.resume_one();
        }
        self.local.set(u16::MAX);
        self.state.set(State::Stopped);
    }

    pub(crate) fn stopped(&self) -> bool {
        self.state.get() == State::Stopped
    }

    pub fn stop(&self) {
        self.silence();
        self.forget_from(0);
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        // Effects have no target slot to stop them when their last handle goes.
        self.forget_from(0);
    }
}

#[test]
fn linked_binding_fits_in_one_small_allocation() {
    let bytes = size_of::<Binding>() + 2 * size_of::<usize>();
    assert!(
        bytes <= 88 + 8 * usize::from(cfg!(any(debug_assertions, feature = "delegate-profile"))),
        "including Rc counters: {bytes}"
    );
}

#[cfg(debug_assertions)]
#[test]
fn taking_the_same_inputs_twice_is_an_error() {
    use crate::{builtin::QT_OBJECT, engine::tests::Empty};
    let engine = crate::Engine::new(Empty);
    let obj = Obj::of(&engine, &QT_OBJECT);
    let record = Record::make(&obj, Apart::Role { row: obj.clone(), from: 0, slot: 0 }.into());
    let twice = std::panic::AssertUnwindSafe(|| record.inputs(|_| record.inputs(|_| ())));
    let error = std::panic::catch_unwind(twice).unwrap_err();
    assert_eq!(error.downcast_ref(), Some(&"reentrant binding input access"));
    engine.shut_down();
}

#[test]
fn role_in_a_block_tracks_the_row_after_restore() {
    use crate::{builtin::QT_OBJECT, engine::tests::Empty};
    let engine = crate::Engine::new(Empty);
    let row = Obj::of(&engine, &QT_OBJECT);
    let item = Obj::of(&engine, &QT_OBJECT);
    row.set(0, "first");
    let mut batch = Batch::new(&engine, 4, None);
    batch.bind_role(&item, 0, &row, 0);
    assert_eq!(&*item.string(0), "first");
    let saved = item.binding(0).unwrap();
    assert!(matches!(saved.0, Storage::Saved(..)));
    drop(batch);
    row.set(0, "second");
    assert_eq!(&*item.string(0), "second");
    item.assign(0, Value::str("override")).unwrap();
    row.set(0, "third");
    assert_eq!(&*item.string(0), "override");
    saved.restore();
    assert_eq!(&*item.string(0), "third");
    row.set(0, "last");
    assert_eq!(&*item.string(0), "last");
    item.destroy();
    drop(saved);
    row.destroy();
    engine.shut_down();
}

#[test]
fn component_readers_survive_interleaved_capture_and_branch_changes() {
    use crate::{builtin::QT_OBJECT, engine::tests::Empty};
    let engine = crate::Engine::new(Empty);
    let obj = || Obj::of(&engine, &QT_OBJECT);
    let (flag, left, right, tail) = (obj(), obj(), obj(), obj());
    let (outer, inner) = (obj(), obj());
    flag.set(0, "left");
    left.set(0, "a");
    right.set(0, "b");
    tail.set(0, "c");
    let mut batch = Batch::new(&engine, 4, None);
    let mut install = |target: &Obj, f: Box<dyn Fn() -> Value>| {
        let body = Apart::Other { source: Source::Native(f), slot: 0, field: None }.into();
        let b = batch.put(Record::make(target, body));
        target.bind_handle(0, None, b.clone());
        b
    };
    let follow = install(&inner, {
        let (right, tail) = (right.clone(), tail.clone());
        Box::new(move || {
            right.read(0);
            tail.read(0)
        })
    });
    let select = install(&outer, {
        let (flag, left, right, tail) = (flag.clone(), left.clone(), right.clone(), tail.clone());
        let follow = follow.downgrade();
        Box::new(move || {
            if matches!(flag.read(0), Value::String(s) if &*s == "left") {
                left.read(0);
                // The nested binding's edges interrupt this capture.
                follow.upgrade().unwrap().run_first();
                tail.read(0)
            } else {
                right.read(0)
            }
        })
    });
    select.run_first();
    assert_eq!(batch.input_count(), 4);
    assert!(select.inputs(|d| matches!(d, Inputs::Three(_))));
    assert!(follow.inputs(|d| matches!(d, Inputs::Range { .. })));
    assert_eq!(&*outer.string(0), "c");
    flag.set(0, "right");
    assert_eq!(&*outer.string(0), "b");
    tail.set(0, "d");
    assert_eq!(&*inner.string(0), "d");
    assert_eq!(&*outer.string(0), "b");
    let saved = inner.binding(0).unwrap();
    inner.assign(0, Value::str("off")).unwrap();
    for _ in 0..4 {
        saved.restore();
        assert_eq!(&*inner.string(0), "d");
        inner.unbind(0, None);
    }
    assert_eq!(batch.input_count(), 4);
    flag.set(0, "left");
    assert_eq!(&*outer.string(0), "d");
    let weak = Rc::downgrade(batch.block.as_ref().unwrap());
    for o in [outer, inner, left, right, tail, flag] {
        o.destroy();
    }
    drop((follow, select, saved, batch));
    assert!(weak.upgrade().is_none());
    engine.shut_down();
}

#[test]
fn a_binding_reads_each_of_its_many_inputs_once() {
    use crate::{builtin::QT_OBJECT, engine::tests::Empty};
    let engine = crate::Engine::new(Empty);
    let sources: Vec<_> = (0..300).map(|_| Obj::of(&engine, &QT_OBJECT)).collect();
    // One that everybody reads, more than the binding has inputs at first.
    let shared = Obj::of(&engine, &QT_OBJECT);
    let others: Vec<_> = (0..60)
        .map(|_| {
            let s = shared.clone();
            Binding::effect(&shared, move || {
                s.read(0);
            })
        })
        .collect();
    let plan = Rc::new(RefCell::new(Vec::<usize>::new()));
    let at = |i: usize| if i == 300 { shared.clone() } else { sources[i].clone() };
    let all: Vec<_> = (0..=300).map(at).collect();
    let b = {
        let (plan, all) = (plan.clone(), all.clone());
        Binding::effect(&shared, move || {
            for &i in plan.borrow().iter() {
                all[i].read(0);
            }
        })
    };
    let mut random = 3u32;
    let mut next = |n: usize| {
        random = random.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (random >> 16) as usize % n
    };
    for round in 0..60 {
        let mut reads = plan.borrow().clone();
        // Every other time only the end differs from the last run.
        reads.truncate(if round % 2 == 0 { next(40) } else { reads.len() * 3 / 4 });
        for _ in 0..next(600) {
            let again = !reads.is_empty() && next(3) == 0;
            reads.push(if again { reads[next(reads.len())] } else { next(301) });
        }
        let mut distinct = Vec::new();
        for i in &reads {
            if !distinct.contains(i) {
                distinct.push(*i);
            }
        }
        plan.replace(reads);
        Handle::One(b.clone()).run();
        let inputs = b.record().inputs(|v| {
            let place = |source: &WeakObj, _| all.iter().position(|o| source.is(o)).unwrap();
            (0..v.len()).filter_map(|i| v.at(i, place)).collect::<Vec<_>>()
        });
        assert_eq!(inputs, distinct, "{round}");
        for (i, o) in all.iter().enumerate() {
            assert_eq!(o.readers_of(0, b.record()), usize::from(distinct.contains(&i)), "{round}: {i}");
        }
    }
    drop((b, others));
    all.iter().for_each(Obj::destroy);
    engine.shut_down();
}
