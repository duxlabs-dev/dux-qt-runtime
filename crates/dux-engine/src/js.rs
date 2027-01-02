//! The bridge to JavaScript: engine values as JavaScript sees them, and calls both ways.

use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::hash_map::Entry;
use std::rc::{Rc, Weak};
use std::slice::from_ref;

use dux_qml::unit::{FunctionKind, Pos};

use psychoscript::{
    Args, CallTarget, CompiledFunctions, Detached, FunctionSpec, Hold, HostClass, HostClassId, HostCtx, HostFrame,
    Lasting, LiteralField, LiveSession, LoadedSet, Parent, Pinned, PrimitiveHint, ProgramOptions, PropKey, Resolution,
    Runtime, ScopeHost, Seen, SessionHandle, SharedSession, Types, Val, Waiting, compile_functions,
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::atom::{Atom, known};
use crate::binding::{Binding, Source};
use crate::context::{Ctx, Found, Scope, TypeRef};
use crate::engine::{Engine, WeakEngine};
use crate::error::{Error, Report};
use crate::expr::Parked;
use crate::link::{Doc, WeakDoc};
use crate::object::{Handler, Obj, WeakObj};
use crate::suspend::Ran;
use crate::texts::{self, Texts};
use crate::types::{Ends, Kept, Member, MethodInfo, ObjTy, PropTy, SigId, Slot, Ty, Type, flag};
use crate::value::{Items, ObjList, TypeValue, Value};
use crate::valuetype;

/// A value in the JavaScript heap, kept alive by whoever holds this.
#[derive(Clone)]
pub struct JsRef {
    pin: Pinned,
    js: Weak<Inner>,
}

impl JsRef {
    pub(crate) fn get<'a>(&self, ctx: &HostCtx<'a>) -> Option<Val<'a>> {
        ctx.get_root(self.pin.root())
    }

    pub(crate) fn root(&self) -> psychoscript::Root {
        self.pin.root()
    }

    /// Whether it is no object of ours, as a function or a binding is.
    pub(crate) fn is_of_script(&self) -> bool {
        !self.pin.is_host_object()
    }

    pub fn js(&self) -> Option<Js> {
        self.js.upgrade().map(Js)
    }

    /// The object and member that a method or signal is of. It may be known by two functions.
    pub(crate) fn method(&self) -> Option<(u64, Member)> {
        if !self.pin.is_host_object() {
            return None;
        }
        let js = self.js.upgrade()?;
        Js(js.clone()).with(|ctx| {
            let (class, h) = ctx.as_host_object(self.get(ctx)?)?;
            let c = js.classes.get()?.function;
            js.functions.get(h).filter(|_| class == c).map(|m| (m.id, m.member))
        })
    }

    pub(crate) fn truthy(&self) -> bool {
        self.js.upgrade().is_some_and(|js| Js(js).with(|ctx| self.get(ctx).is_some_and(|v| ctx.truthy(v))))
    }
}

impl PartialEq for JsRef {
    /// Whether both hold the very same object.
    fn eq(&self, o: &Self) -> bool {
        self.pin.root() == o.pin.root()
            || self.pin.same_object(&o.pin)
            || self.pin.is_host_object()
                && o.pin.is_host_object()
                && Weak::ptr_eq(&self.js, &o.js)
                && self.method().is_some_and(|m| o.method() == Some(m))
    }
}

/// `destroy` or `toString` as a function, which is about its object whatever it's called on.
fn own_method<'a>(ctx: &mut HostCtx<'a>, o: &Obj, name: Atom) -> Js2<'a, Val<'a>> {
    let me = o.downgrade();
    ctx.local_fn(name.str(), move |ctx, args| match me.upgrade() {
        Some(o) => call_own(ctx, &o, name, args),
        None => Ok(Val::undefined()),
    })
}

fn call_own<'a>(ctx: &mut HostCtx<'a>, o: &Obj, name: Atom, args: Args<'a>) -> Js2<'a, Val<'a>> {
    if name == known::TO_STRING {
        return Ok(ctx.string(&o.to_string()));
    }
    if !o.is_destructible() {
        return Err(ctx.error("Invalid attempt to destroy() an indestructible object"));
    }
    // Qt converts to a signed 32-bit millisecond delay before
    // deciding whether to post the deletion or start a timer.
    let arg = args.get(0);
    let wait = if arg.is_undefined() { 0 } else { crate::coerce::to_int32(o.engine().js().to_number(ctx, arg)?) };
    ctx.with_reentry(|| o.destroy_after(wait));
    Ok(Val::undefined())
}

pub struct Js(Rc<Inner>);

/// Sees writes to JavaScript objects for as long as it is kept, see [`Js::watch_writes`].
pub struct Writes {
    engine: Engine,
    before: u64,
}

impl Writes {
    pub fn any(&self) -> bool {
        self.engine.js().with(|ctx| ctx.writes_seen()) != self.before
    }
}

impl Drop for Writes {
    fn drop(&mut self) {
        // One that failed has nothing left to watch.
        let _ = self.engine.js().session().1.with(|ctx| ctx.watch_writes(false));
    }
}

struct Inner {
    engine: OnceCell<WeakEngine>,
    session: OnceCell<(SharedSession, SessionHandle)>,
    classes: OnceCell<Classes>,
    lasting: OnceCell<Lasting>,
    helpers: OnceCell<Helpers>,
    /// `None` for one that ended: its wrapper stays until the collector comes by, and must not keep all that was made
    /// together with the object until then.
    objects: Table<Option<Obj>>,
    /// QML var slots to clear when a wrapped QObject dies.
    rewrapped: RefCell<Vec<Obj>>,
    values: Table<Rc<Boxed>>,
    lists: Table<ObjList>,
    seqs: Table<Seq>,
    types: Table<Rc<TypeValue>>,
    functions: Table<Method>,
    function_ids: RefCell<FxHashMap<(u64, Member, bool), u64>>,
    /// The functions of each object.
    functions_of: RefCell<FxHashMap<u64, smallvec::SmallVec<[u64; 4]>>>,
    bindings: Table<(Value, Value)>,
    /// Engine names by the session's name numbers.
    keys: RefCell<Vec<Option<Atom>>>,
    /// The properties code last named of an object.
    places: [Cell<Place>; PLACES],
    /// What `for (let k in object)` gives of each type it was asked of, without what was added to the object.
    listed: RefCell<FxHashMap<*const Type, (Weak<Type>, Rc<[PropKey]>)>>,
    globals: RefCell<FxHashMap<Rc<str>, Option<Value>>>,
    /// The names of the global functions Rust added.
    given: RefCell<FxHashSet<Rc<str>>>,
    /// Objects that live as long as the engine.
    owned: RefCell<Vec<Obj>>,
    /// The documents of the calls in progress.
    callers: RefCell<Vec<Caller>>,
    /// The component instances of scopes that ended while a function of theirs was running, until all code ended.
    ended: RefCell<Vec<(u64, Ctx)>>,
    texts: Texts,
    /// The list of what its owner has that code read last, and what it is in the VM if code read it twice in this turn.
    read_again: RefCell<Option<(ObjList, Option<JsRef>)>>,
    /// The compiled code that the method just called has wait, and all that waits.
    parked: RefCell<Option<Rc<Parked>>>,
    waiting: RefCell<Vec<Weak<Parked>>>,
    /// The documents of the loaded units, by number.
    loaded: RefCell<Vec<WeakDoc>>,
}

const PLACES: usize = 64;

/// Which property a name of the session's is in objects of a type.
#[derive(Clone, Copy, Default)]
struct Place {
    key: u32,
    /// Zero for none.
    ty: u32,
    slot: u32,
}

/// Code in progress. That in the VM has frames of its own there.
struct Caller {
    ctx: Ctx,
    /// How many frames of the VM were there. Above these it says itself whose code runs.
    depth: usize,
    compiled: Option<Compiled>,
}

/// Where a compiled function is that called something.
#[derive(Clone, Copy)]
struct Compiled {
    func: u32,
    op: u32,
    /// Whether what it called may have it wait.
    waits: bool,
    /// Whether an error now is one of what it calls something on.
    object: bool,
}

#[derive(Clone, Copy)]
struct Classes {
    object: HostClassId,
    value: HostClassId,
    list: HostClassId,
    seq: HostClassId,
    ty: HostClassId,
    function: HostClassId,
    binding: HostClassId,
}

/// The objects of JavaScript that convert differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape {
    Object,
    Array,
    Date,
    RegExp,
    Function,
    Url,
}

struct Helpers {
    operations: Vec<Pinned>,
    /// The owners of dates.
    dates: Pinned,
    tag_object: Pinned,
    regexp: Pinned,
    plain: Pinned,
    opaque: Pinned,
    as_text: Pinned,
    text: Pinned,
    number: Pinned,
    shape: Pinned,
    trace: Pinned,
    module_open: Pinned,
    module_link: Pinned,
    has_property: Pinned,
    module_run: Pinned,
}

/// Values JavaScript refers to by number.
struct Table<T> {
    all: RefCell<Vec<Option<T>>>,
    free: RefCell<Vec<u64>>,
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self { all: RefCell::default(), free: RefCell::default() }
    }
}

impl<T: Clone> Table<T> {
    fn add(&self, v: T) -> u64 {
        let mut all = self.all.borrow_mut();
        if let Some(i) = self.free.borrow_mut().pop() {
            all[i as usize] = Some(v);
            return i;
        }
        all.push(Some(v));
        all.len() as u64 - 1
    }

    fn get(&self, i: u64) -> Option<T> {
        self.all.borrow().get(i as usize).cloned().flatten()
    }

    fn remove(&self, i: u64) -> Option<T> {
        let v = self.all.borrow_mut().get_mut(i as usize)?.take();
        if v.is_some() {
            self.free.borrow_mut().push(i);
        }
        v
    }
}

/// A colour, font or the like. One read from a property stays tied to it, as in Qt: a change of a field goes to the
/// property, and a later read sees what the property holds then.
pub struct Boxed {
    value: RefCell<Value>,
    from: Option<(WeakObj, Slot)>,
    /// What the elements are of the list a typed function made of an array, which no property has.
    of: Option<Ty>,
}

impl Boxed {
    pub(crate) fn new(value: Value, from: Option<(&Obj, Slot)>) -> Rc<Self> {
        // A url has no fields: Qt copies it, and a later write to the property doesn't reach the copy.
        let from = from.filter(|_| !matches!(value, Value::Url(_)));
        Rc::new(Self { value: RefCell::new(value), from: from.map(|(o, s)| (o.downgrade(), s)), of: None })
    }

    /// The property it was read from, while its object is there.
    fn origin(&self) -> Option<(Obj, Slot)> {
        let (o, slot) = self.from.as_ref()?;
        Some((o.upgrade()?, *slot))
    }

    pub(crate) fn now(&self) -> Value {
        if let Some((o, slot)) = self.origin() {
            let v = o.get(slot);
            if std::mem::discriminant(&v) == std::mem::discriminant(&*self.value.borrow()) {
                return v;
            }
        }
        self.value.borrow().clone()
    }

    /// The `list<int>` or the like that a function's annotation makes of these.
    pub(crate) fn list(of: Ty, items: Value) -> Rc<Self> {
        Rc::new(Self { value: RefCell::new(items), from: None, of: Some(of) })
    }

    /// The type of the elements of one that is a list, and whether a property has it.
    pub(crate) fn list_of(&self) -> Option<(Ty, bool)> {
        let from = || {
            let (o, slot) = self.origin()?;
            written_back(&o.ty().props[slot])
        };
        self.of.map(|of| (of, false)).or_else(|| Some((from()?, true)))
    }
}

enum Callee {
    /// A function in Rust of an object that is there, which takes what it is given as it is.
    Native(Obj, crate::types::NativeFn),
    Signal(Obj, u32),
    Other,
}

/// A method or signal as a function.
#[derive(Clone)]
struct Method {
    /// `None` once it ended, as for a wrapper. What is left of it still runs, or tells its name.
    obj: Option<Obj>,
    id: u64,
    ty: Rc<Type>,
    member: Member,
    /// Named without its object, which it is called on then.
    free: bool,
}

impl Method {
    /// Only a document's functions have one, as in Qt.
    fn name(&self) -> String {
        let named =
            matches!(self.member, Member::Method(i) if matches!(self.ty.methods[i as usize], MethodInfo::Qml { .. }));
        if named { member_name(&self.ty, self.member) } else { String::new() }
    }
}

/// A `list<int>` or the like as code got it from a property. What code does to it goes to the property.
#[derive(Clone)]
struct Seq {
    of: Ty,
    from: Owner,
}

#[derive(Clone)]
enum Owner {
    Property(WeakObj, Slot),
    /// Only code has it.
    Own(Rc<Boxed>),
}

impl Seq {
    fn now(&self) -> Rc<Vec<Value>> {
        let v = match &self.from {
            Owner::Property(o, slot) => o.upgrade().map(|o| o.get(*slot)),
            Owner::Own(b) => Some(b.now()),
        };
        match v {
            Some(Value::Array(a)) => a,
            _ => Rc::default(),
        }
    }

    /// `f` tells whether it changed anything.
    fn edit(&self, f: impl FnOnce(&mut Vec<Value>) -> bool) -> Result<(), Error> {
        let (o, slot) = match &self.from {
            Owner::Property(o, slot) => match o.upgrade() {
                Some(o) => (o, *slot),
                None => return Ok(()),
            },
            Owner::Own(b) => {
                if let Value::Array(all) = &mut *b.value.borrow_mut() {
                    f(Rc::make_mut(all));
                }
                return Ok(());
            }
        };
        if o.ty().brief(slot).has(flag::READONLY) {
            return Err(Error::new("TypeError: Cannot insert into a readonly container"));
        }
        // Not an assignment: a binding stays.
        let Err(f) = o.edit_values(slot, f) else { return Ok(()) };
        let mut all = (*self.now()).clone();
        f(&mut all);
        o.write(slot, all.into())
    }

    fn fit(&self, engine: &Engine, v: Value) -> Value {
        crate::coerce::pushed(engine, self.of, v)
    }

    /// Converting an object runs its `valueOf`, which may change the list. As in Qt that change is lost: what comes
    /// back with the values is the list from before it, if there was one.
    fn fit_all(&self, engine: &Engine, all: Vec<Value>) -> (Vec<Value>, Option<Vec<Value>>) {
        let before = all.iter().any(|v| matches!(v, Value::Js(_))).then(|| self.now());
        let new = all.into_iter().map(|v| self.fit(engine, v)).collect();
        (new, before.filter(|b| !Rc::ptr_eq(b, &self.now())).map(|b| (*b).clone()))
    }

    fn put(&self, engine: &Engine, i: usize, v: Value) -> Result<(), Error> {
        let (mut new, before) = self.fit_all(engine, vec![v]);
        let (Some(v), blank) = (new.pop(), self.blank()) else { return Ok(()) };
        self.edit(|all| {
            let is_back = before.is_some();
            if let Some(before) = before {
                *all = before
            }
            let more = all.len() <= i;
            if more {
                all.resize(i + 1, blank);
            }
            let same = all[i].same(&v);
            // A zero keeps its sign, as nobody hears of another one.
            if !same {
                all[i] = v
            }
            is_back || more || !same
        })
    }

    fn resize(&self, len: usize) -> Result<(), Error> {
        let blank = self.blank();
        self.edit(|all| {
            let before = all.len();
            all.resize(len, blank);
            before != len
        })
    }

    /// `delete list[i]`
    fn clear(&self, i: usize) -> Result<(), Error> {
        let blank = self.blank();
        if i >= self.now().len() {
            return Ok(());
        }
        self.edit(|all| {
            let same = all[i].same(&blank);
            if !same {
                all[i] = blank
            }
            !same
        })
    }

    /// The methods that aren't an array's. All but `splice` change the property once.
    fn call(&self, engine: &Engine, name: &str, mut a: Vec<Value>) -> Result<Value, Error> {
        let old = self.now();
        let len = old.len();
        // Held, it would be copied for the change.
        let old = (name == "splice").then_some(old);
        match name {
            // Its text, where an array gives itself.
            "valueOf" => Ok(Value::from(Value::Array(self.now()).text())),
            "push" | "unshift" => {
                let (at, more) = (if name == "push" { len } else { 0 }, a.len());
                if more > 0 {
                    let (new, before) = self.fit_all(engine, a);
                    self.edit(|all| {
                        if let Some(before) = before {
                            *all = before
                        }
                        drop(all.splice(at..at, new));
                        true
                    })?
                }
                Ok(Value::from((len + more) as f64))
            }
            "pop" | "shift" if len == 0 => Ok(Value::Undefined),
            "pop" | "shift" => {
                let mut gone = Value::Undefined;
                self.edit(|all| {
                    gone = all.remove(if name == "pop" { len - 1 } else { 0 });
                    true
                })?;
                Ok(gone)
            }
            _ => {
                let whole = |v: Option<&Value>| match v.map_or(0., Value::number) {
                    n if n.is_nan() => 0.,
                    n => n.trunc(),
                };
                let (size, start) = (len as f64, whole(a.first()));
                let start = if start < 0. { (size + start).max(0.) } else { start.min(size) } as usize;
                let count = match a.len() {
                    0 => 0,
                    1 => len - start,
                    _ => whole(a.get(1)).clamp(0., (len - start) as f64) as usize,
                };
                let items = a.split_off(a.len().min(2));
                let old = old.unwrap_or_default();
                let gone = old[start..start + count].to_vec();
                // One element after the other, as an array's own does it.
                let more = items.len();
                if more < count {
                    for i in start + count..len {
                        self.put(engine, i + more - count, old[i].clone())?
                    }
                    for i in (len - count + more..len).rev() {
                        self.clear(i)?
                    }
                } else if more > count {
                    for i in (start + count..len).rev() {
                        self.put(engine, i + more - count, old[i].clone())?
                    }
                }
                for (i, v) in items.into_iter().enumerate() {
                    self.put(engine, start + i, v)?
                }
                self.resize(len - count + more)?;
                Ok(Value::from(gone))
            }
        }
    }

    fn blank(&self) -> Value {
        crate::types::initial(&PropTy::Native(self.of), crate::types::Def::Declared)
    }
}

/// The type of the elements when a change to the array that a script got goes to the property.
pub(crate) fn written_back(p: &crate::types::PropInfo) -> Option<Ty> {
    match p.ty {
        PropTy::Native(Ty::Seq(of)) => Some(*of),
        _ => p.is_model().then_some(Ty::Var),
    }
}

/// The compiled functions of a document, loaded.
pub struct Code {
    set: LoadedSet,
}

/// What the VM does for compiled code, by its place in `operations` of the script below.
#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Neg,
    Plus,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    StrictEq,
    StrictNe,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    UShr,
    Get,
    Set,
    /// The method of an object to call.
    Method,
    /// Says that such a method is no function.
    NoMethod,
    NoFunction,
    TypeOf,
    New,
    Throw,
    Find,
    /// A function of `Math`, by name.
    Math,
}

const PRELUDE: &str = "({
    operations: (shown => [
        (a, b) => a + b, (a, b) => a - b, (a, b) => a * b, (a, b) => a / b, (a, b) => a % b, a => -a, a => +a,
        (a, b) => a < b, (a, b) => a <= b, (a, b) => a > b, (a, b) => a >= b,
        (a, b) => a == b, (a, b) => a != b, (a, b) => a === b, (a, b) => a !== b,
        (a, b) => a & b, (a, b) => a | b, (a, b) => a ^ b, (a, b) => a << b, (a, b) => a >> b, (a, b) => a >>> b,
        (o, k) => o[k], (o, k, v) => { o[k] = v; return v; },
        (o, k) => {
            if (o === undefined || o === null) throw new TypeError(`Cannot call method '${k}' of ${o}`);
            return o[k];
        },
        (o, k) => { throw new TypeError(`Property '${k}' of object ${shown(o)} is not a function`); },
        f => { throw new TypeError(`${shown(f)} is not a function`); },
        a => typeof a, (f, ...a) => new f(...a), e => { throw e; }, (a, k, v) => a.find(x => x[k] === v),
        (k, ...a) => Math[k](...a),
    ])((text => v => { try { return text(v) } catch (e) { try { return text(e) } catch { return '' } } })(String)),
    dates: (() => {
        const old = {
            getYear() { return this.getFullYear() - 1900; },
            setYear(year) {
                year = Math.trunc(year);
                return isNaN(year) ? this.setTime(NaN) : this.setFullYear(year >= 0 && year <= 99 ? year + 1900 : year);
            },
        };
        for (const key in old)
            Object.defineProperty(Date.prototype, key, { value: old[key], writable: true, configurable: true });
        return new WeakMap();
    })(),
    trace: () => new Error().stack,
    tags: a => { const o = {}; for (const [k, v] of a) o[k] = v; return o; },
    regexp: (s, f) => new RegExp(s, f),
    plain: v => { const p = Object.getPrototypeOf(v); return p === Object.prototype || p === null; },
    asText: function() { return String(this); },
    text: v => String(v),
    number: v => Number(v),
    shape: v => typeof v === 'function' ? 4 : Array.isArray(v) ? 1 : v instanceof Date ? 2 : v instanceof RegExp ? 3 :
        v instanceof URL ? 5 : 0,
    opaque: v => Object.defineProperty(v, 'toString', { value: () => '[object V4ReferenceObject]' }),
    moduleOpen: body => Object.create(null, Object.getOwnPropertyDescriptors(body.next().value)),
    moduleLink: (ns, ...stars) => {
        if (stars.length) {
            const all = Object.getOwnPropertyDescriptors(ns);
            for (const star of stars)
                for (const k of Object.keys(star))
                    if (k !== 'default' && !(k in all)) all[k] = { get: () => star[k], enumerable: true };
            for (const k of Object.keys(ns)) delete ns[k];
            for (const k of Object.keys(all).sort()) Object.defineProperty(ns, k, all[k]);
        }
        Object.defineProperty(ns, Symbol.toStringTag, { value: 'Module' });
        Object.freeze(ns);
    },
    hasProperty: (ns, k) => k in ns,
    moduleRun: body => { body.next(); },
})";

impl Js {
    pub(crate) fn new() -> Self {
        Self(Rc::new(Inner {
            engine: OnceCell::new(),
            session: OnceCell::new(),
            classes: OnceCell::new(),
            lasting: OnceCell::new(),
            helpers: OnceCell::new(),
            objects: Table::default(),
            rewrapped: RefCell::default(),
            values: Table::default(),
            lists: Table::default(),
            seqs: Table::default(),
            types: Table::default(),
            functions: Table::default(),
            function_ids: RefCell::default(),
            functions_of: RefCell::default(),
            bindings: Table::default(),
            keys: RefCell::default(),
            places: [const { Cell::new(Place { key: 0, ty: 0, slot: 0 }) }; PLACES],
            listed: RefCell::default(),
            globals: RefCell::default(),
            given: RefCell::default(),
            owned: RefCell::default(),
            callers: RefCell::default(),
            ended: RefCell::default(),
            texts: Texts::default(),
            read_again: RefCell::default(),
            parked: RefCell::default(),
            waiting: RefCell::default(),
            loaded: RefCell::default(),
        }))
    }

    pub(crate) fn set_stack(&self, bytes: usize) {
        if let Some((session, _)) = self.0.session.get() {
            session.set_stack_budget(bytes).expect("set before any code runs");
        }
    }

    pub(crate) fn start(&self, engine: &Engine) {
        let _ = self.0.engine.set(engine.downgrade());
        engine.on_poll(Self::poll_job);
    }

    // Install the session before host registration. The installers enter
    // through with() too, and must see this same session.
    #[cold]
    fn open(&self, engine: &Engine) {
        let mut session = Runtime::make()
            .clock(crate::civil::Clock)
            .live_session("undefined;", &ProgramOptions::new())
            .expect("an empty program starts in a runtime of its own");
        // Most of what the documents make at first stays.
        session.defer_first_gc();
        let session = session.shared();
        // Qt posts each reaction separately, interleaved with callLater and timers.
        session.set_auto_drain_jobs(false).expect("a new session is idle");
        let handle = session.handle();
        let _ = self.0.session.set((session, handle));
        self.set_stack(engine.stack_budget());
        let of = |kind| Bridge { js: Rc::downgrade(&self.0), kind };
        self.with(|ctx| {
            let mut class = |kind| ctx.register_host_class(of(kind)).expect("host classes register in a live session");
            let classes = Classes {
                object: class(Kind::Object),
                value: class(Kind::Value),
                list: class(Kind::List),
                seq: class(Kind::Seq),
                ty: class(Kind::Type),
                function: class(Kind::Function),
                binding: class(Kind::Binding),
            };
            let _ = self.0.classes.set(classes);
            let _ = self.0.lasting.set(ctx.lasting());
            let _ = ctx.set_scope_host(Names(engine.downgrade()));
            let spec = FunctionSpec::expression("", 0..PRELUDE.len());
            let code = compile_functions("engine.js", PRELUDE, &[spec], |_, _| Resolution::Global)
                .expect("the engine's own script compiles");
            let prelude = ctx
                .load_functions(&code, u32::MAX)
                .and_then(|set| ctx.call_function(&set, 0, 0, Val::undefined(), &[]))
                .expect("the engine's own script runs");
            let prelude_function = ctx.get(prelude, "trace").expect("the engine's own script has it");
            let list = ctx.get(prelude, "operations").expect("the engine's own script has it");
            let operations = (0..ctx.array_len(list).unwrap_or(0) as u32)
                .filter_map(|i| ctx.get_index(list, i).ok().and_then(|f| ctx.pin(f)))
                .collect();
            ctx.hide_file_of(prelude_function);
            let mut helper = |name| {
                let f = ctx.get(prelude, name).expect("the engine's own script has it");
                ctx.pin(f).expect("a value just read can be kept")
            };
            let helpers = Helpers {
                operations,
                dates: helper("dates"),
                tag_object: helper("tags"),
                as_text: helper("asText"),
                text: helper("text"),
                number: helper("number"),
                shape: helper("shape"),
                regexp: helper("regexp"),
                plain: helper("plain"),
                opaque: helper("opaque"),
                trace: helper("trace"),
                module_open: helper("moduleOpen"),
                module_link: helper("moduleLink"),
                has_property: helper("hasProperty"),
                module_run: helper("moduleRun"),
            };
            ctx.own_dates(&helpers.dates);
            let _ = self.0.helpers.set(helpers);
        });
        crate::builtin::register_script(engine);
    }

    fn engine(&self) -> Engine {
        self.0.engine.get().and_then(WeakEngine::upgrade).expect("the bridge belongs to its engine")
    }

    pub fn own(&self, o: &Obj) {
        self.0.owned.borrow_mut().push(o.clone());
    }

    /// Even after collection the globals and host handles can keep objects, and thus the engine, alive.
    pub(crate) fn shut_down(&self) {
        // Before the session is entered for the last time, which is when it lets go of their strings.
        self.forget_texts();
        if self.0.session.get().is_some() {
            self.with(|ctx| ctx.forget_waiting());
        }
        for p in self.0.waiting.take().iter().filter_map(Weak::upgrade) {
            p.forget();
        }
        self.0.owned.take();
        self.0.globals.take();
        self.0.functions.all.take();
        self.0.bindings.all.take();
        self.0.types.all.take();
        self.0.lists.all.take();
        self.0.values.all.take();
        self.0.objects.all.take();
    }

    // Entering

    /// Runs `f` with a context, wherever the caller is: outside of JavaScript, or in Rust code it called.
    pub fn with<R>(&self, f: impl FnOnce(&mut HostCtx<'_>) -> R) -> R {
        match self.session().1.with(f) {
            Ok(r) => r,
            Err(e) => panic!("the JavaScript engine failed: {}", e.message),
        }
    }

    fn session(&self) -> &(SharedSession, SessionHandle) {
        if self.0.session.get().is_none() {
            self.open(&self.engine());
        }
        self.0.session.get().expect("opened above")
    }

    /// The document whose code runs now, for what is relative to it.
    pub fn caller_url(&self) -> Option<Rc<str>> {
        self.caller().map(|c| c.doc().url().clone())
    }

    /// The component instance whose code runs now. Hooks of the VM need [`HostCtx::with_reentry`] around it.
    pub fn caller(&self) -> Option<Ctx> {
        let callers = self.0.callers.borrow();
        let last = callers.last();
        let running = self.0.session.get().and_then(|(_, h)| h.running_scope(last.map_or(0, |c| c.depth)));
        let ctx = running.and_then(|handle| {
            let known =
                self.0.engine.get().and_then(WeakEngine::upgrade).and_then(|e| e.scope(handle)).map(|s| s.ctx.clone());
            known.or_else(|| self.0.ended.borrow().iter().find(|s| s.0 == handle).map(|s| s.1.clone()))
        });
        ctx.or_else(|| last.map(|c| c.ctx.clone()))
    }

    /// The scope is about to end.
    pub(crate) fn scope_ends(&self, handle: u64, ctx: &Ctx) {
        if self.0.session.get().is_some_and(|(_, h)| h.find_running_scope(0, |s| s == handle).is_some()) {
            self.0.ended.borrow_mut().push((handle, ctx.clone()));
        }
    }

    fn member(&self, ctx: &mut HostCtx<'_>, o: &Obj, name: Atom) -> Option<Member> {
        if o.ty().shadowed.contains(&name) {
            ctx.with_reentry(|| o.member_in(self.caller().as_ref(), name))
        } else {
            o.member(name)
        }
    }

    /// The property `key` names in `o`, if code named it before and it doesn't depend on whose code.
    #[inline]
    fn place(&self, o: &Obj, key: PropKey) -> Option<Slot> {
        let place = self.0.places[Self::place_of(o, key)].get();
        (place.key == key.atom() && place.ty == o.ty().number).then_some(place.slot as Slot)
    }

    fn note_place(&self, o: &Obj, key: PropKey, name: Atom, slot: Slot) {
        if !o.ty().shadowed.contains(&name) {
            let place = Place { key: key.atom(), ty: o.ty().number, slot: slot as u32 };
            self.0.places[Self::place_of(o, key)].set(place);
        }
    }

    #[inline]
    fn place_of(o: &Obj, key: PropKey) -> usize {
        key.atom().wrapping_add(o.ty().number.wrapping_mul(7)) as usize % PLACES
    }

    /// A method all objects have, for code that names it without an object.
    pub(crate) fn object_method(&self, o: &Obj, name: Atom) -> Value {
        self.with(|ctx| own_method(ctx, o, name).map_or(Value::Undefined, |f| self.from_js(ctx, f)))
    }

    /// An error for code to catch, with the ones it is about as `qmlErrors`.
    pub(crate) fn error_with(&self, message: &str, errors: &[Error]) -> Error {
        let list: Vec<Value> = errors
            .iter()
            .map(|e| {
                let number = |n: u32| if n == 0 { Value::Number(-1.0) } else { Value::from(n) };
                self.object(&[
                    ("lineNumber", number(e.line)),
                    ("columnNumber", number(e.column)),
                    ("fileName", Value::str(e.url.as_deref().unwrap_or(""))),
                    ("message", Value::str(&e.message)),
                ])
            })
            .collect();
        let list = self.array(&list);
        let thrown = self.with(|ctx| {
            let (e, list) = (ctx.error(message), self.to_js(ctx, &list));
            let _ = ctx.set(e, "qmlErrors", list);
            self.keep(ctx, e)
        });
        let mut e = Error::new(message);
        e.thrown = thrown;
        e
    }

    /// Between two turns of the event loop: reports promises nobody handled, and collects a little.
    pub(crate) fn turn(&self) {
        self.0.texts.clear();
        self.0.read_again.take();
        let Some((session, _)) = self.0.session.get() else { return };
        let lost = session.with_session(|s| {
            s.gc_step();
            s.take_unhandled_rejections()
        });
        for m in lost.unwrap_or_default() {
            self.engine().warn(&Error::new(m));
        }
    }

    /// Lets go of the long texts that code read, for whoever runs code after a turn, and of what the session keeps to
    /// read them by position.
    pub fn forget_texts(&self) {
        self.0.texts.clear();
        self.0.read_again.take();
        if let Some((s, _)) = self.0.session.get() {
            // Only a session that runs code now refuses, and whoever runs it lets go of them later.
            _ = s.with_session(LiveSession::forget_units);
        }
    }

    /// Whether reactions to promises wait for the event loop.
    pub(crate) fn has_jobs(&self) -> bool {
        self.0.session.get().is_some_and(|(s, _)| s.has_jobs())
    }

    pub(crate) fn poll_job(e: &Engine) {
        e.js().run_job();
    }

    /// Runs the reaction that waited longest. False when there is none.
    pub(crate) fn run_job(&self) -> bool {
        self.0.session.get().is_some_and(|(s, _)| s.run_job())
    }

    /// Collects garbage in small steps for as long as `more` holds, if that is worth it. Says whether anything is left
    /// to do. Who calls this once has to go on: code then leaves its garbage to it.
    pub fn collect_while(&self, more: impl Fn() -> bool) -> bool {
        // The loop may sleep after this, and code ran since the last turn.
        self.forget_texts();
        let collect = |s: &mut LiveSession| loop {
            let go = more();
            let left = s.gc_while_idle(go);
            if !go || !left {
                return left;
            }
        };
        self.0.session.get().is_some_and(|(s, _)| s.with_session(collect).unwrap_or(false))
    }

    /// See [`HostCtx::forget_calls`] and, with nothing for `forget`, [`HostCtx::release_functions`].
    pub(crate) fn release_code(&self, doc: &Doc, forget: Option<bool>) {
        if let Some(code) = doc.inner_code().get()
            && self.0.session.get().is_some()
        {
            self.with(|ctx| match forget {
                Some(all) => ctx.forget_calls(&code.set, all),
                None => ctx.release_functions(&code.set),
            })
        }
    }

    pub(crate) fn tighten(&self) {
        if let Some((s, _)) = self.0.session.get() {
            _ = s.with_session(LiveSession::tighten);
        }
    }

    /// Has [`Self::collect_while`] go through one whole cycle, even if little was made since the last.
    pub fn want_collection(&self) {
        if let Some((s, _)) = self.0.session.get() {
            _ = s.with_session(LiveSession::want_gc);
        }
    }

    pub fn collect_garbage(&self) {
        if let Some((s, _)) = self.0.session.get() {
            self.with(|_| ());
            let _ = s.with_session(|s| s.collect_garbage());
        }
    }

    pub fn heap_bytes(&self) -> usize {
        self.0.session.get().and_then(|(s, _)| s.with_session(|s| s.heap_bytes()).ok()).unwrap_or(0)
    }

    fn keep<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Option<JsRef> {
        ctx.pin(v).map(|pin| JsRef { pin, js: Rc::downgrade(&self.0) })
    }

    // Values

    fn classes(&self) -> Classes {
        *self.0.classes.get().expect("the classes are registered at the start")
    }

    fn wrap<'a>(&self, ctx: &mut HostCtx<'a>, class: HostClassId, handle: u64) -> Val<'a> {
        ctx.host_object(class, handle).unwrap_or_else(|_| Val::undefined())
    }

    pub fn to_js<'a>(&self, ctx: &mut HostCtx<'a>, v: &Value) -> Val<'a> {
        self.to_js_from(ctx, v, None)
    }

    /// For good, or only as long as scripts have the source.
    pub(crate) fn pin_object(&self, source: Option<&Obj>, o: &Obj) -> Option<Hold> {
        self.with(|ctx| {
            let v = self.wrap_object(ctx, o);
            let source = source.map(|source| self.wrap_object(ctx, source));
            ctx.keep_while(source, v)
        })
    }

    /// Keeps the wrapper of `o`, or of the function of it with this handle, with what a program put on it: for good, or as
    /// long as scripts have `by`. `None` where there is none any more.
    pub(crate) fn pin_own(&self, by: Option<&Obj>, o: &Obj, function: Option<u64>) -> Option<Hold> {
        let (class, handle) = match function {
            Some(h) => {
                self.0.functions.get(h).filter(|f| f.id == o.id())?;
                (self.classes().function, h)
            }
            None => (self.classes().object, u64::from(o.js_handle().get().checked_sub(1)?)),
        };
        self.with(|ctx| {
            let v = ctx.live_host_object(class, handle)?;
            let by = by.map(|by| self.wrap_object(ctx, by));
            ctx.keep_while(by, v)
        })
    }

    /// Nothing counts any more that the VM was told for as long as some object is there.
    pub(crate) fn end_lasting(&self) {
        if let Some(lasting) = self.0.lasting.get() {
            lasting.end();
        }
    }

    /// Lets go of an object that was destroyed. Its wrapper and its functions answer for it from now on.
    pub(crate) fn ended(&self, o: &Obj) {
        if let Some(h) = o.js_handle().replace(0).checked_sub(1)
            && let Some(Some(held)) = self.0.objects.all.borrow_mut().get_mut(h as usize)
        {
            held.take_if(|held| held == o);
        }
        if !o.is_known_to_vm().replace(false) {
            return;
        }
        self.end_lasting();
        if let Some(list) = self.0.functions_of.borrow().get(&o.id()) {
            let mut all = self.0.functions.all.borrow_mut();
            for h in list {
                if let Some(Some(f)) = all.get_mut(*h as usize) {
                    f.obj = None;
                }
            }
        }
    }

    #[inline]
    fn wrap_object<'a>(&self, ctx: &mut HostCtx<'a>, o: &Obj) -> Val<'a> {
        if o.is_destroyed() {
            return Val::null();
        }
        let known = o.js_handle().get();
        if known > 0
            && let Some(v) = ctx.live_host_object(self.classes().object, u64::from(known) - 1)
        {
            return v;
        }
        // The handle of a wrapper that waits for its finalizer goes with it.
        let h = self.0.objects.add(Some(o.clone()));
        o.js_handle().set(h as u32 + 1);
        let v = self.wrap(ctx, self.classes().object, h);
        // Weak keys in outgoing references belonged to the old wrapper. What one holds that is being destroyed goes too, and
        // would wait for the next collection with a new wrapper of its own.
        if o.is_script_owned() && !o.is_destroying() && !v.is_undefined() {
            // Restoring outgoing references can wrap more objects. Walk the graph
            // iteratively and leave the queue nonempty until the outer call is done.
            let queue = &self.0.rewrapped;
            queue.borrow_mut().push(o.clone());
            if queue.borrow().len() == 1 {
                ctx.with_reentry(|| {
                    let mut i = 0;
                    loop {
                        let Some(next) = queue.borrow().get(i).cloned() else { break };
                        next.refresh_pins();
                        i += 1;
                    }
                    queue.borrow_mut().clear();
                });
            }
        }
        v
    }

    /// The list that `data += more` or `data.push(more)` in a loop reads each time shows what is there by now.
    fn same_list<'a>(&self, ctx: &mut HostCtx<'a>, o: &Obj, slot: Slot, name: Atom) -> Option<Val<'a>> {
        let mut last = self.0.read_again.borrow_mut();
        let (l, r) = last.as_mut()?;
        if l.slot() != slot || !l.is_shown_by(o) || self.engine().capturing() {
            return None;
        }
        ctx.keep_scope_values(!o.ty().shadowed.contains(&name));
        if let Some(r) = r {
            return r.get(ctx);
        }
        let h = self.0.lists.add(l.clone());
        let v = self.wrap(ctx, self.classes().list, h);
        *r = self.keep(ctx, v);
        Some(v)
    }

    /// What a binding reads of a property that has a value ready, and nothing that writes to it would need to know
    /// where it came from.
    fn ready<'a>(&self, ctx: &mut HostCtx<'a>, o: &Obj, slot: Slot) -> Option<Val<'a>> {
        let x = {
            use Value::{Bool, Js, Null, Number, Object, String};
            let held = o.stored_ref(slot);
            let v = match held.as_deref() {
                Some(v) => v,
                None => o.untouched(slot)?,
            };
            if !matches!(v, Number(_) | Bool(_) | Null | Js(_) | String(_) | Object(_)) {
                return None;
            }
            ctx.keep_scope_values(true);
            match v {
                Value::Number(n) => Val::num(*n),
                Value::Bool(b) => Val::bool(*b),
                Value::Null => Val::null(),
                Value::Js(r) => r.get(ctx).unwrap_or_else(Val::undefined),
                // Both make something, and a collection that this starts may end an object of the same row.
                Value::String(s) => {
                    let s = s.clone();
                    drop(held);
                    self.string(ctx, &s)
                }
                Value::Object(x) => {
                    let x = x.clone();
                    drop(held);
                    self.wrap_object(ctx, &x)
                }
                _ => return None,
            }
        };
        if !o.is_constant(slot) {
            o.engine().track(o, slot);
        }
        Some(x)
    }

    /// A long text that code goes on reading in this turn is the same string again: what a call leaves behind stays until
    /// it ends.
    #[inline]
    fn string<'a>(&self, ctx: &mut HostCtx<'a>, s: &Rc<str>) -> Val<'a> {
        if s.len() < texts::LONG { ctx.string(s) } else { self.long_string(ctx, s, false) }
    }

    #[inline(never)]
    fn long_string<'a>(&self, ctx: &mut HostCtx<'a>, s: &Rc<str>, comes_again: bool) -> Val<'a> {
        if let Some(v) = self.0.texts.js(ctx, s) {
            return v;
        }
        let v = ctx.string(s);
        if (comes_again || self.0.texts.is_worth_keeping(s))
            && let Some(r) = self.keep(ctx, v)
        {
            self.0.texts.pair(s, r);
        }
        v
    }

    fn to_js_from<'a>(&self, ctx: &mut HostCtx<'a>, v: &Value, from: Option<(&Obj, Slot)>) -> Val<'a> {
        match v {
            Value::Undefined => Val::undefined(),
            Value::Null => Val::null(),
            Value::Bool(b) => Val::bool(*b),
            Value::Number(n) => Val::num(*n),
            Value::String(s) => self.string(ctx, s),
            Value::Object(o) => self.wrap_object(ctx, o),
            Value::List(l) => {
                let h = self.0.lists.add(l.clone());
                self.wrap(ctx, self.classes().list, h)
            }
            Value::Array(_)
                if let Some((o, slot)) = from
                    && let Some(of) = written_back(&o.ty().props[slot]) =>
            {
                let h = self.0.seqs.add(Seq { of, from: Owner::Property(o.downgrade(), slot) });
                self.wrap(ctx, self.classes().seq, h)
            }
            Value::Array(a) => {
                let items: Vec<Val<'a>> = a.iter().map(|v| self.to_js(ctx, v)).collect();
                ctx.array(&items)
            }
            Value::Type(t) => {
                let h = self.0.types.add(t.clone());
                self.wrap(ctx, self.classes().ty, h)
            }
            Value::Js(r) => r.get(ctx).unwrap_or_else(Val::undefined),
            Value::Date(ms) => {
                let Some((o, slot)) = from else { return ctx.date(*ms) };
                let owner = crate::civil::writer(ctx, o, slot);
                ctx.owned_date(*ms, owner)
            }
            Value::Url(_)
            | Value::Color(_)
            | Value::Point(_)
            | Value::Size(_)
            | Value::IntPoint(_)
            | Value::IntSize(_)
            | Value::Rect(_)
            | Value::Vec2(_)
            | Value::Vec3(_)
            | Value::Vec4(_)
            | Value::Quat(_)
            | Value::Matrix(_)
            | Value::Font(_)
            | Value::Easing(_)
            | Value::Edge(..) => {
                let h = self.0.values.add(Boxed::new(v.clone(), from));
                self.wrap(ctx, self.classes().value, h)
            }
            Value::Live(b) => {
                if let Some(of) = b.of {
                    let h = self.0.seqs.add(Seq { of, from: Owner::Own(b.clone()) });
                    return self.wrap(ctx, self.classes().seq, h);
                }
                if let Value::Array(_) = &*b.value.borrow() {
                    let from = b.origin();
                    return self.to_js_from(ctx, &b.value.borrow(), from.as_ref().map(|(o, s)| (o, *s)));
                }
                let h = self.0.values.add(b.clone());
                self.wrap(ctx, self.classes().value, h)
            }
        }
    }

    fn help<'a>(&self, ctx: &mut HostCtx<'a>, f: impl Fn(&Helpers) -> &Pinned, args: &[Val<'a>]) -> Val<'a> {
        let Some(f) = self.0.helpers.get().and_then(|h| ctx.get_root(f(h).root())) else { return Val::undefined() };
        ctx.call(f, Val::undefined(), args).unwrap_or_else(|_| Val::undefined())
    }

    /// `Number(v)`, which can run code that throws.
    fn to_number<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Js2<'a, f64> {
        if let Some(n) = v.as_f64() {
            return Ok(n);
        }
        let f = self.0.helpers.get().and_then(|h| ctx.get_root(h.number.root())).unwrap_or(Val::undefined());
        Ok(ctx.call(f, Val::undefined(), &[v])?.as_f64().unwrap_or(f64::NAN))
    }

    /// `None` for what can't be the length of a list.
    fn to_length<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Js2<'a, Option<usize>> {
        let n = self.to_number(ctx, v)?;
        Ok((n >= 0. && n.fract() == 0. && n <= f64::from(i32::MAX)).then_some(n as usize))
    }

    fn on_module(&self, f: impl Fn(&Helpers) -> &Pinned, args: &[Value]) -> Result<Value, Error> {
        self.with(|ctx| {
            let f = self.0.helpers.get().and_then(|h| ctx.get_root(f(h).root())).unwrap_or(Val::undefined());
            let args: Vec<_> = args.iter().map(|v| self.to_js(ctx, v)).collect();
            match ctx.call(f, Val::undefined(), &args) {
                Ok(v) => Ok(self.from_js(ctx, v)),
                Err(v) => Err(self.caught(ctx, v)),
            }
        })
    }

    /// The object with a module's exports, whose body hasn't run.
    pub(crate) fn module_open(&self, body: &Value) -> Result<Value, Error> {
        self.on_module(|h| &h.module_open, std::slice::from_ref(body))
    }

    /// Adds what the module exports from others, and closes the object.
    pub(crate) fn module_link(&self, namespace: &Value, stars: &[Value]) -> Result<(), Error> {
        let args: Vec<_> = std::iter::once(namespace).chain(stars).cloned().collect();
        self.on_module(|h| &h.module_link, &args).map(|_| ())
    }

    /// JavaScript's `in`, including inherited properties whose value is undefined.
    pub fn has_property(&self, object: &Value, name: &str) -> bool {
        self.on_module(|h| &h.has_property, &[object.clone(), Value::str(name)]).is_ok_and(|v| v.truthy())
    }

    pub(crate) fn module_run(&self, body: &Value) -> Result<(), Error> {
        self.on_module(|h| &h.module_run, std::slice::from_ref(body)).map(|_| ())
    }

    pub(crate) fn stack(&self, ctx: &mut HostCtx<'_>) -> String {
        let s = self.help(ctx, |h| &h.trace, &[]);
        ctx.text(s).map(|s| s.into_owned()).unwrap_or_default()
    }

    /// Where the code now in progress is, a line for each call: `name@file:line`.
    pub(crate) fn trace(&self) -> String {
        self.with(|ctx| self.stack(ctx))
    }

    /// A value for compiled code to go on with. One that belongs to a property stays tied to it.
    fn live_from_js<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Value {
        if let Some((class, h)) = ctx.as_host_object(v)
            && class == self.classes().value
            && let Some(b) = self.0.values.get(h)
        {
            return Value::Live(b);
        }
        self.passed_from_js(ctx, v)
    }

    /// Whether [`Self::passed_from_js`], the conversion to the type and [`Self::to_js`] would give `v` itself.
    fn fits_as_is<'a>(&self, ctx: &HostCtx<'a>, v: &Val<'a>, ty: Option<&PropTy>) -> bool {
        let is = |want: Option<ObjTy>| {
            let Some((class, h)) = ctx.as_host_object(*v) else { return want.is_none() };
            let c = self.classes();
            if class == c.object {
                let all = self.0.objects.all.borrow();
                let o = all.get(h as usize).and_then(|o| o.as_ref()?.as_ref()).filter(|o| !o.is_destroyed());
                return o.is_some_and(|o| want.is_none_or(|want| Type::accepts(want, o.ty())));
            }
            want.is_none() && ![c.value, c.list, c.seq, c.ty].contains(&class)
        };
        match ty {
            None | Some(PropTy::Native(Ty::Var)) => is(None),
            Some(PropTy::Object(want)) => v.is_null() || is(Some(*want)),
            Some(PropTy::Native(Ty::String)) => ctx.type_of(*v) == "string",
            Some(PropTy::Native(Ty::Bool)) => v.as_bool().is_some(),
            Some(PropTy::Native(Ty::Real)) => v.as_f64().is_some(),
            Some(PropTy::Native(Ty::Int)) => v.as_f64().is_some_and(|n| f64::from(n as i32).to_bits() == n.to_bits()),
            _ => false,
        }
    }

    /// A value for a typed function, or from one. They copy all but lists.
    fn passed_from_js<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Value {
        if let Some((class, h)) = ctx.as_host_object(v)
            && class == self.classes().seq
            && let Some(s) = self.0.seqs.get(h)
        {
            return Value::Live(match s.from {
                Owner::Own(b) => b,
                Owner::Property(ref o, slot) => {
                    let value = RefCell::new(Value::Array(ctx.with_reentry(|| s.now())));
                    Rc::new(Boxed { value, from: Some((o.clone(), slot)), of: None })
                }
            });
        }
        self.from_js(ctx, v)
    }

    #[inline]
    pub fn from_js<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Value {
        // Most are numbers.
        if let Some(n) = v.as_f64() { Value::Number(n) } else { self.convert_js(ctx, v) }
    }

    fn convert_js<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Value {
        let host = ctx.as_host_object(v);
        if let Some((class, h)) = host
            && class == self.classes().object
        {
            return Value::object(self.0.objects.get(h).flatten());
        }
        if v.is_undefined() {
            return Value::Undefined;
        }
        if v.is_null() {
            return Value::Null;
        }
        if let Some(b) = v.as_bool() {
            return Value::Bool(b);
        }
        if let Some(s) = ctx.text(v) {
            if s.len() < texts::LONG {
                return Value::String(Rc::from(&*s));
            }
            if let Some(known) = self.0.texts.of_js(ctx, v, s.len()) {
                return Value::String(known);
            }
            // A string of the VM can hold what a text can't, which is replaced in a copy.
            let (text, same) = (Rc::from(&*s), matches!(s, Cow::Borrowed(_)));
            if same && let Some(r) = self.keep(ctx, v) {
                self.0.texts.pair(&text, r);
            }
            return Value::String(text);
        }
        if let Some((class, h)) = host {
            let c = self.classes();
            let native = if class == c.value {
                self.0.values.get(h).map(|b| b.now())
            } else if class == c.list {
                // Where it is stored now, the next read has to be another one.
                self.0.read_again.take();
                self.0.lists.get(h).map(Value::List)
            } else if class == c.seq {
                self.0.seqs.get(h).map(|s| Value::Array(ctx.with_reentry(|| s.now())))
            } else if class == c.ty {
                self.0.types.get(h).map(Value::Type)
            } else {
                None
            };
            if let Some(v) = native {
                return v;
            }
        }
        self.keep(ctx, v).map_or(Value::Undefined, Value::Js)
    }

    /// Takes a JavaScript object apart for a property of a native type: an array for a list, a `Date`, `{x, y}`.
    pub fn unpack(&self, r: &JsRef, ty: Ty) -> Option<Value> {
        self.with(|ctx| {
            let v = r.get(ctx)?;
            Some(match ty {
                Ty::Array => Value::from(self.items(ctx, v)?),
                Ty::Date => Value::Date(ctx.date_ms(v)?),
                Ty::Point | Ty::Size | Ty::IntPoint | Ty::IntSize | Ty::Rect | Ty::Vec2 | Ty::Vec3 | Ty::Vec4 => {
                    let blank = crate::types::initial(&PropTy::Native(ty), crate::types::Def::Zero);
                    let known = |f: &Atom| ctx.get(v, f.str()).is_ok_and(|x| !x.is_undefined());
                    if !valuetype::fields(&blank).iter().any(known) {
                        return None;
                    }
                    self.assemble(ctx, v, blank)
                }
                Ty::Font => self.assemble(ctx, v, Value::Font(Rc::default())),
                Ty::Easing => self.assemble(ctx, v, Value::Easing(Rc::default())),
                _ => return None,
            })
        })
    }

    fn items<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Option<Vec<Value>> {
        let len = ctx.array_len(v)?;
        let mut items = Vec::with_capacity(len);
        for i in 0..len {
            let item = ctx.get_index(v, i as u32).unwrap_or_else(|_| Val::undefined());
            items.push(self.from_js(ctx, item));
        }
        Some(items)
    }

    /// A value type with the fields of a plain object set, as `Qt.font({ bold: true })`.
    fn assemble<'a>(&self, ctx: &mut HostCtx<'a>, from: Val<'a>, mut v: Value) -> Value {
        for f in valuetype::fields(&v) {
            let Ok(x) = ctx.get(from, f.str()) else { continue };
            if x.is_undefined() {
                continue;
            }
            let x = self.field_value(ctx, *f, x);
            // Here a size is cut to a whole number, where writing the property rounds it.
            let x = if *f == known::PIXEL_SIZE { Value::Number(x.number().trunc()) } else { x };
            if let Some(new) = valuetype::set(&v, *f, &x) {
                v = new;
            }
        }
        v
    }

    /// The same for what a binding of a list field gave.
    pub(crate) fn list_field(&self, r: &JsRef, f: Atom) -> Option<Value> {
        self.with(|ctx| r.get(ctx).map(|x| self.field_value(ctx, f, x)))
    }

    /// A value given to a field of a value type. Lists of tags come as objects.
    fn field_value<'a>(&self, ctx: &mut HostCtx<'a>, f: Atom, x: Val<'a>) -> Value {
        if matches!(f, known::FEATURES | known::AXES) && !ctx.is_array(x) {
            let mut pairs = Vec::new();
            let _ = ctx.for_each_own(x, |name, v| {
                pairs.push(Value::from(vec![Value::str(name), Value::Number(v.as_f64().unwrap_or(0.0))]));
                Ok(())
            });
            return Value::from(pairs);
        }
        match self.from_js(ctx, x) {
            Value::Js(r) => self.items(ctx, x).map_or(Value::Js(r), Value::from),
            v => v,
        }
    }

    /// The own fields of a plain object, in order.
    pub fn entries(&self, r: &JsRef) -> Vec<(Rc<str>, Value)> {
        self.entries_with(r, |name| Rc::from(name))
    }

    /// A necessary condition for matching ScriptModel rows. Never call a getter
    /// just to narrow the search. Nested objects are compared by the caller.
    /// `flat` also refuses rows with anything inside, whose comparison may run code.
    pub fn row_fingerprint(&self, row: &Value, key: Option<&str>, flat: bool) -> Option<u64> {
        use rustc_hash::FxHasher;
        use std::hash::{Hash, Hasher};
        fn number(n: f64) -> u64 {
            if n == 0. { 0 } else { n.to_bits() }
        }
        fn text(s: &str) -> u64 {
            let mut h = FxHasher::default();
            s.hash(&mut h);
            h.finish()
        }
        fn scalar<'a>(ctx: &HostCtx<'a>, v: Val<'a>) -> Option<u64> {
            if let Some(n) = v.as_f64() {
                Some(number(n))
            } else if let Some(s) = ctx.text(v) {
                Some(text(&s))
            } else if let Some(b) = v.as_bool() {
                Some(b as u64)
            } else if v.is_null() {
                Some(2)
            } else if v.is_undefined() {
                Some(3)
            } else {
                None
            }
        }
        let r = match row {
            Value::Js(r) => r,
            Value::Number(n) => return Some(number(*n)),
            Value::String(s) => return Some(text(s)),
            Value::Bool(b) => return Some(*b as u64),
            Value::Null => return Some(2),
            Value::Undefined => return Some(3),
            _ => return None,
        };
        self.with(|ctx| {
            let v = r.get(ctx)?;
            if let Some(key) = key {
                let field = ctx.get_data(v, key)?;
                // A missing property compares by the whole row.
                if field.is_undefined() {
                    return None;
                }
                return scalar(ctx, field);
            }
            let mut sum = 0u64;
            ctx.record_fields(v, |name, field| {
                let mut h = FxHasher::default();
                name.hash(&mut h);
                if let Some(value) = scalar(ctx, field) {
                    h.write_u64(value);
                } else if flat || !ctx.is_ordinary(field) && !ctx.is_array(field) {
                    return None;
                }
                // Property order doesn't affect structural equality.
                sum = sum.wrapping_add(h.finish());
                Some(())
            })?;
            Some(sum)
        })
    }

    /// Watches for writes to JavaScript objects, after which what [`Self::row_fingerprint`] said may be wrong.
    pub fn watch_writes(&self) -> Writes {
        let before = self.with(|ctx| {
            ctx.watch_writes(true);
            ctx.writes_seen()
        });
        Writes { engine: self.engine(), before }
    }

    /// Compare matching plain records without materializing fields where possible.
    pub fn same_record(&self, a: &JsRef, b: &JsRef) -> Option<bool> {
        self.with(|ctx| ctx.same_record(a.get(ctx)?, b.get(ctx)?))
    }

    /// All own string properties, including non-enumerable ones such as array length.
    pub fn own_properties(&self, r: &JsRef) -> Vec<(Rc<str>, Value)> {
        self.read_fields::<_, true>(r, |name| Rc::from(name))
    }

    pub(crate) fn entries_with<K>(&self, r: &JsRef, key: impl Fn(&str) -> K) -> Vec<(K, Value)> {
        self.read_fields::<_, false>(r, key)
    }

    fn read_fields<K, const ALL: bool>(&self, r: &JsRef, key: impl Fn(&str) -> K) -> Vec<(K, Value)> {
        self.with(|ctx| {
            let Some(v) = r.get(ctx) else { return Vec::new() };
            let mut fields = Vec::new();
            // Enumeration already reads accessor properties. Retain each value
            // until the visitor releases ctx instead of invoking getters again.
            let collect = |name: &str, value| {
                fields.push((key(name), value));
                Ok(())
            };
            let _ = if ALL { ctx.for_each_own_string(v, collect) } else { ctx.for_each_own(v, collect) };
            fields.into_iter().map(|(k, v)| (k, self.from_js(ctx, v))).collect()
        })
    }

    /// What Qt makes of a value on its way through a variant: arrays and plain objects are copied with all in them, the
    /// fields sorted by name. The rest stays what it is.
    pub fn copy(&self, r: &JsRef) -> Value {
        self.with(|ctx| {
            let Some(v) = r.get(ctx) else { return Value::Undefined };
            let v = self.copied(ctx, v, &mut Vec::new());
            self.from_js(ctx, v)
        })
    }

    /// `within` are the objects around this one. One that has itself inside is empty there.
    fn copied<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>, within: &mut Vec<Val<'a>>) -> Val<'a> {
        if ctx.type_of(v) != "object" || v.is_null() || ctx.as_host_object(v).is_some() || within.len() > 64 {
            return v;
        }
        let again = within.iter().any(|w| ctx.is_same_object(*w, v));
        within.push(v);
        let made = self.copied_object(ctx, v, again, within);
        within.pop();
        made
    }

    fn copied_object<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>, again: bool, within: &mut Vec<Val<'a>>) -> Val<'a> {
        if let Some(len) = ctx.array_len(v) {
            let len = if again { 0 } else { len };
            let a = ctx.array_with_capacity(len);
            for i in 0..len {
                let x = ctx.get_index(v, i as u32).unwrap_or_else(|_| Val::undefined());
                let x = self.copied(ctx, x, within);
                let _ = ctx.array_push(a, x);
            }
            return a;
        }
        if !self.plain_object(ctx, v) {
            return v;
        }
        let mut names = Vec::new();
        if !again {
            let _ = ctx.for_each_own(v, |name, _| {
                names.push(name.to_owned());
                Ok(())
            });
        }
        names.sort_unstable();
        let o = ctx.object_with_capacity(names.len());
        for n in names {
            let x = ctx.get(v, &n).unwrap_or_else(|_| Val::undefined());
            let x = self.copied(ctx, x, within);
            let _ = ctx.set(o, &n, x);
        }
        o
    }

    /// The same for a value that a `ListModel` keeps as a map: colours and the like become plain objects too.
    pub fn as_map(&self, v: &Value) -> Value {
        self.with(|ctx| {
            let o = match v {
                Value::Js(r) => match r.get(ctx) {
                    Some(v) => self.copied(ctx, v, &mut Vec::new()),
                    None => return Value::Undefined,
                },
                v => {
                    let o = ctx.object();
                    for f in valuetype::fields(v) {
                        let x = valuetype::get(v, *f).unwrap_or_default();
                        let x = self.to_js(ctx, &x);
                        let _ = ctx.set(o, f.str(), x);
                    }
                    o
                }
            };
            let o = self.help(ctx, |h| &h.opaque, &[o]);
            self.from_js(ctx, o)
        })
    }

    /// Milliseconds of a `Date`.
    pub fn date(&self, r: &JsRef) -> Option<f64> {
        self.with(|ctx| ctx.date_ms(r.get(ctx)?))
    }

    /// What the getter `name` gives for a date with the time `ms`. `None` when the program has another one.
    pub(crate) fn date_field(&self, ms: f64, name: &str) -> Option<f64> {
        self.session().1.look(|js| js.date_field(ms, name))?
    }

    pub(crate) fn same_calendar_day(&self, a: f64, b: f64) -> Option<bool> {
        self.session().1.look(|js| js.same_calendar_day(a, b))?
    }

    pub(crate) fn same_date_field(&self, a: &JsRef, b: &JsRef, name: &str) -> Option<bool> {
        self.session().1.look(|js| js.same_date_field(a.root(), b.root(), name))?
    }

    /// Calls a method dates come with that gives a number, on a date with nothing else to it.
    pub(crate) fn date_method(&self, r: &JsRef, name: &str, args: &[Value]) -> Option<f64> {
        if !name.starts_with("set") {
            return self.session().1.look(|js| js.date_field(js.plain_date(r.root())?, name))?;
        }
        let number = |v: &Value| if let Value::Number(n) = v { Some(*n) } else { None };
        let args: smallvec::SmallVec<[f64; 4]> = args.iter().map(number).collect::<Option<_>>()?;
        self.with(|ctx| ctx.change_date(r.get(ctx)?, name, &args))
    }

    pub fn is_plain(&self, r: &JsRef) -> bool {
        self.with(|ctx| r.get(ctx).is_some_and(|v| self.plain_object(ctx, v)))
    }

    pub(crate) fn plain_object<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> bool {
        ctx.type_of(v) == "object" && self.help(ctx, |h| &h.plain, &[v]).as_bool() == Some(true)
    }

    /// Object initializers use DefineField, even for a name with an inherited setter.
    pub(crate) fn object_literal(&self, doc: &crate::link::Doc, first: u32, values: &[Value]) -> Value {
        let names = || doc.fields(first, values.len()).map(Atom::str);
        self.with(|ctx| {
            let template = (values.len() >= 2)
                .then(|| {
                    doc.literal(first, || {
                        let keys: smallvec::SmallVec<[_; 16]> = names().collect();
                        ctx.literal_template(&keys)
                    })
                })
                .flatten();
            let made = template.as_ref().and_then(|t| {
                ctx.instantiate_literal(t, values, |ctx, value| match value {
                    Value::String(s) => LiteralField::Text(s),
                    _ => LiteralField::Value(self.to_js(ctx, value)),
                })
            });
            let o = made.unwrap_or_else(|| {
                let pairs: smallvec::SmallVec<[_; 16]> =
                    names().zip(values).map(|(name, value)| (name, self.to_js(ctx, value))).collect();
                ctx.object_literal(&pairs)
            });
            self.keep(ctx, o).map_or(Value::Undefined, Value::Js)
        })
    }

    /// Whether JavaScript finds nothing of that name on the wrapper of an object, or on what it inherits from.
    pub(crate) fn absent_field(&self, o: &Obj, name: &str) -> bool {
        // Opens it if this is the first that asks, and makes the classes.
        let session = &self.session().1;
        let (class, handle) = (self.classes().object, o.js_handle().get().checked_sub(1).map(u64::from));
        session.look(|js| js.absent_host_field(class, handle, name)).unwrap_or(false)
    }

    /// Whether strings have the method of that name they came with.
    pub(crate) fn original_string_method(&self, name: &str) -> bool {
        self.session().1.look(|js| js.original_string_method(name)).unwrap_or(false)
    }

    /// See [`HostCtx::replace_text`].
    pub(crate) fn replace_text(&self, text: &str, source: &str, flags: &str, with: &str) -> Option<Option<String>> {
        let again = self.session().1.look(|js| js.replace_text(text, source, flags, with)).flatten();
        again.or_else(|| self.with(|ctx| ctx.replace_text(text, source, flags, with)))
    }

    /// A `Date` of its own, which keeps what a script sets in it.
    pub fn date_object(&self, ms: f64) -> Value {
        self.with(|ctx| {
            let date = ctx.date(ms);
            self.from_js(ctx, date)
        })
    }

    /// A plain object with these fields.
    pub fn object(&self, fields: &[(&str, Value)]) -> Value {
        self.with(|ctx| {
            let o = ctx.object();
            for (name, v) in fields {
                let v = self.to_js(ctx, v);
                let _ = ctx.set(o, name, v);
            }
            self.from_js(ctx, o)
        })
    }

    /// What an `ArrayBuffer` or a view of one holds.
    pub fn bytes(&self, r: &JsRef) -> Option<Vec<u8>> {
        self.with(|ctx| ctx.bytes(r.get(ctx)?).map(<[u8]>::to_vec))
    }

    /// The same for an `ArrayBuffer` alone.
    pub(crate) fn buffer(&self, r: &JsRef) -> Option<Vec<u8>> {
        self.bytes(r).filter(|_| matches!(self.get(r, "buffer"), Value::Undefined))
    }

    pub fn array_buffer(&self, bytes: &[u8]) -> Value {
        self.with(|ctx| {
            let bytes = ctx.new_bytes(bytes);
            let buffer = ctx.get(bytes, "buffer").unwrap_or(bytes);
            self.from_js(ctx, buffer)
        })
    }

    /// An array that JavaScript keeps as one, unlike a [`Value::Array`], which it copies.
    pub fn array(&self, items: &[Value]) -> Value {
        self.with(|ctx| {
            let a = ctx.array_from(items, |ctx, v| self.to_js(ctx, v));
            self.keep(ctx, a).map_or(Value::Undefined, Value::Js)
        })
    }

    /// What needs no hold on the JavaScript heap. The outer `None` is for what does.
    fn seen(v: Option<Seen<'_>>) -> Option<Option<Value>> {
        let Some(v) = v else { return Some(None) };
        let v = match v {
            Seen::Undefined => Value::Undefined,
            Seen::Null => Value::Null,
            Seen::Bool(b) => Value::Bool(b),
            Seen::Number(n) => Value::Number(n),
            Seen::Text(s) if s.len() < texts::LONG => Value::String(Rc::from(&*s)),
            Seen::Text(_) | Seen::Object => return None,
        };
        Some(Some(v))
    }

    pub(crate) fn read_data(&self, r: &JsRef, name: &str) -> Option<Value> {
        if let Some(v) = self.session().1.look(|js| Self::seen(js.data(r.root(), name))).flatten() {
            return v;
        }
        self.with(|ctx| {
            let object = r.get(ctx)?;
            if name == "length"
                && let Some(len) = ctx.array_len(object)
            {
                return Some(Value::Number(len as f64));
            }
            let v = ctx.get_data(object, name)?;
            Some(self.live_from_js(ctx, v))
        })
    }

    pub(crate) fn array_item(&self, r: &JsRef, index: u32) -> Option<Value> {
        if let Some(v) = self.session().1.look(|js| Self::seen(js.array_item(r.root(), index))).flatten() {
            return v;
        }
        self.with(|ctx| {
            let item = ctx.array_item(r.get(ctx)?, index)?;
            Some(self.live_from_js(ctx, item))
        })
    }

    pub(crate) fn find_data(&self, r: &JsRef, field: &str, key: &str) -> Option<Value> {
        self.with(|ctx| {
            let array = r.get(ctx)?;
            let key = ctx.string(key);
            let item = ctx.find_data(array, field, key)?;
            Some(self.from_js(ctx, item))
        })
    }

    /// What `push` gives for an array that only has its items. `None` is not having done it.
    pub(crate) fn push(&self, r: &JsRef, v: &Value) -> Option<Value> {
        self.with(|ctx| {
            let array = r.get(ctx)?;
            let v = self.operand(ctx, v);
            ctx.push_data(array, v).map(Value::from)
        })
    }

    /// `to_js` for an operation compiled code leaves to the VM. It hands a text over once to find a method and again to
    /// call it.
    fn operand<'a>(&self, ctx: &mut HostCtx<'a>, v: &Value) -> Val<'a> {
        match v {
            Value::String(s) if s.len() >= texts::LONG => self.long_string(ctx, s, true),
            _ => self.to_js(ctx, v),
        }
    }

    /// Whether a text is ASCII, looked through once for a long one.
    pub(crate) fn is_ascii(&self, text: &Rc<str>) -> bool {
        self.0.texts.is_ascii(text)
    }

    /// Has the VM do what compiled code can't do itself.
    pub(crate) fn operate(&self, what: Operation, operands: &[Value]) -> Result<Value, Error> {
        self.with(|ctx| {
            let f = self.0.helpers.get().and_then(|h| ctx.get_root(h.operations[what as usize].root()));
            let args: smallvec::SmallVec<[Val<'_>; 4]> = operands.iter().map(|v| self.operand(ctx, v)).collect();
            match ctx.call(f.unwrap_or(Val::undefined()), Val::undefined(), &args) {
                Ok(v) => Ok(self.live_from_js(ctx, v)),
                Err(v) => Err(self.caught_live(ctx, v)),
            }
        })
    }

    /// A property of a JavaScript object for compiled code, as JavaScript reads it.
    pub(crate) fn read_of(&self, o: &JsRef, name: &str) -> Result<Value, Error> {
        self.with(|ctx| {
            let o = o.get(ctx).unwrap_or(Val::undefined());
            match ctx.get(o, name) {
                Ok(v) => Ok(self.live_from_js(ctx, v)),
                Err(v) => Err(self.caught_live(ctx, v)),
            }
        })
    }

    /// Calls a method of a JavaScript object for compiled code, which has said that errors are now the object's.
    pub(crate) fn call_method_of(&self, o: &JsRef, name: &str, args: &[Value], waits: bool) -> Result<Value, Error> {
        self.with(|ctx| {
            let this = o.get(ctx).unwrap_or(Val::undefined());
            let result = ctx.get(this, name).and_then(|f| {
                if ctx.type_of(f) == "function" {
                    self.at_object(false);
                    return self.call_as(ctx, f, this, args, waits);
                }
                let says = self.0.helpers.get().map(|h| h.operations[Operation::NoMethod as usize].root());
                let says = says.and_then(|r| ctx.get_root(r)).unwrap_or(Val::undefined());
                let name = ctx.string(name);
                ctx.call(says, Val::undefined(), &[this, name]).map(Detached::Ended)
            });
            self.outcome(ctx, result)
        })
    }

    /// Calls a function for compiled code. `None` when it is none.
    pub(crate) fn call_value(
        &self,
        f: &Value,
        this: &Value,
        args: &[Value],
        waits: bool,
    ) -> Option<Result<Value, Error>> {
        let Value::Js(f) = f else { return None };
        self.with(|ctx| {
            let f = f.get(ctx).filter(|f| ctx.type_of(*f) == "function")?;
            let this = self.operand(ctx, this);
            let result = self.call_as(ctx, f, this, args, waits);
            Some(self.outcome(ctx, result))
        })
    }

    fn call_as<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        f: Val<'a>,
        this: Val<'a>,
        args: &[Value],
        waits: bool,
    ) -> Js2<'a, Detached<'a>> {
        let args: smallvec::SmallVec<[Val<'_>; 4]> = args.iter().map(|v| self.operand(ctx, v)).collect();
        if waits { ctx.call_detached(f, this, &args) } else { ctx.call(f, this, &args).map(Detached::Ended) }
    }

    /// What such a call gives the compiled code, which waits if the call does.
    fn outcome<'a>(&self, ctx: &mut HostCtx<'a>, result: Js2<'a, Detached<'a>>) -> Result<Value, Error> {
        match result {
            Ok(Detached::Ended(v)) => Ok(self.live_from_js(ctx, v)),
            Ok(Detached::Waits(id)) => {
                let parked = self.park();
                self.engine().when_ended(id, move |e, r| parked.go_on(e, r));
                Ok(Value::Undefined)
            }
            Err(v) => Err(self.caught_live(ctx, v)),
        }
    }

    /// Runs a function's bytecode for compiled code, which goes on with the result. With `waits` that can be later.
    pub(crate) fn call_live(
        &self,
        e: &Engine,
        scope: &Rc<Scope>,
        func: u32,
        args: &[Value],
        waits: bool,
    ) -> Result<Value, Error> {
        let this = scope.obj.upgrade();
        let (settled, coerced): (Vec<Value>, Vec<Value>);
        let mut args = args;
        let f = scope.function(func);
        if f.kind == FunctionKind::Declared {
            let doc = scope.ctx.doc();
            let (Some(Value::Js(script)), Some(f)) = (doc.inner_script().get(), doc.unit().outline(func)) else {
                return Err(Error::new("The code failed to load"));
            };
            return self.call_method_of(script, f.name, args, waits);
        }
        // Calling an annotated function copies them all.
        if f.typed() && args.iter().any(|v| matches!(v, Value::Live(_))) {
            settled = args.iter().map(|v| v.clone().passed()).collect();
            args = &settled;
        }
        if f.typed_params {
            coerced = scope.ctx.doc().coerce_arguments(e, func, args)?;
            args = &coerced;
        }
        self.with(|ctx| {
            let this = this.as_ref().map_or_else(Val::null, |o| self.wrap_object(ctx, o));
            let args: smallvec::SmallVec<[Val<'_>; 4]> = args.iter().map(|v| self.to_js(ctx, v)).collect();
            let result = if waits {
                self.run_detached(ctx, scope, func, this, &args)
            } else {
                self.run_loaded(ctx, scope, func, this, &args).0.map(Detached::Ended)
            };
            let result = result.and_then(|r| match r {
                Detached::Ended(v) => self.typed_result(ctx, e, scope.ctx.doc(), func, v),
                Detached::Waits(id) => {
                    let (parked, scope) = (self.park(), scope.clone());
                    e.when_ended(id, move |e, r| {
                        let r = r.and_then(|v| scope.ctx.doc().coerce_result_if_typed(e, func, v));
                        parked.go_on(e, r);
                    });
                    Ok(Val::undefined())
                }
            });
            result.map(|v| self.live_from_js(ctx, v)).map_err(|v| self.caught_live(ctx, v))
        })
    }

    fn run_detached<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        scope: &Rc<Scope>,
        func: u32,
        this: Val<'a>,
        args: &[Val<'a>],
    ) -> Js2<'a, Detached<'a>> {
        #[cfg(feature = "profile-qml")]
        let _timing = scope.ctx.doc().counts(func).enter_vm();
        self.load(ctx, scope.ctx.doc()).map_err(|e| self.throw(ctx, &e))?;
        let Some(code) = scope.ctx.doc().inner_code().get() else {
            return Err(ctx.type_error("The code failed to load"));
        };
        let f = ctx.cached_function(&code.set, func as usize, scope.handle())?;
        self.with_caller(&scope.ctx, || ctx.call_detached(f, this, args))
    }

    /// A value read from a property, for compiled code to keep: what JavaScript would have in its place.
    pub(crate) fn hold(&self, v: Value, from: Option<(&Obj, Slot)>) -> Value {
        match v {
            Value::Array(_) if from.is_some_and(|(o, s)| written_back(&o.ty().props[s]).is_some()) => {
                Value::Live(Boxed::new(v, from))
            }
            Value::Array(_) | Value::Date(_) => self.with(|ctx| {
                let v = self.to_js_from(ctx, &v, from);
                self.keep(ctx, v).map_or(Value::Undefined, Value::Js)
            }),
            v => Value::Live(Boxed::new(v, from)),
        }
    }

    /// What `catch` has of an error.
    pub(crate) fn thrown(&self, r: &JsRef) -> Value {
        self.with(|ctx| r.get(ctx).map_or(Value::Undefined, |v| self.live_from_js(ctx, v)))
    }

    /// An error of native code as JavaScript gets it: made where the code now in progress is.
    pub(crate) fn raise(&self, e: Error) -> Error {
        if e.thrown.is_some() {
            return e;
        }
        self.with(|ctx| {
            let v = self.throw(ctx, &e);
            self.caught(ctx, v)
        })
    }

    pub fn get(&self, r: &JsRef, name: &str) -> Value {
        self.with(|ctx| match r.get(ctx).map(|v| ctx.get(v, name)) {
            Some(Ok(v)) => self.from_js(ctx, v),
            _ => Value::Undefined,
        })
    }

    /// What kind of object it is.
    pub(crate) fn shape(&self, r: &JsRef) -> Shape {
        self.with(|ctx| r.get(ctx).map_or(Shape::Object, |v| self.shape_of(ctx, v)))
    }

    pub(crate) fn shape_of<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Shape {
        // All but a proxy of one.
        if ctx.is_array(v) {
            return Shape::Array;
        }
        match self.help(ctx, |h| &h.shape, &[v]).as_f64().unwrap_or(0.0) as u8 {
            1 => Shape::Array,
            2 => Shape::Date,
            3 => Shape::RegExp,
            4 => Shape::Function,
            5 => Shape::Url,
            _ => Shape::Object,
        }
    }

    /// `String(v)`.
    pub(crate) fn text(&self, v: &Value) -> Rc<str> {
        self.with(|ctx| {
            let v = self.to_js(ctx, v);
            let s = self.help(ctx, |h| &h.text, &[v]);
            ctx.text(s).map_or_else(|| Rc::from(""), |s| Rc::from(&*s))
        })
    }

    /// `Number(v)`.
    pub(crate) fn number(&self, v: &Value) -> f64 {
        self.with(|ctx| {
            let v = self.to_js(ctx, v);
            self.help(ctx, |h| &h.number, &[v]).as_f64().unwrap_or(f64::NAN)
        })
    }

    /// The same with what the conversion throws, as an object's can run code.
    pub fn converted_number(&self, v: &Value) -> Result<f64, Error> {
        match v {
            Value::Js(_) | Value::Object(_) | Value::Array(_) | Value::Live(_) => {
                self.on_module(|h| &h.number, from_ref(v)).map(|n| n.number())
            }
            _ => Ok(v.number()),
        }
    }

    pub(crate) fn elements(&self, r: &JsRef) -> Rc<Vec<Value>> {
        if let Some(Value::Array(a)) = self.unpack(r, Ty::Array) { a } else { Rc::default() }
    }

    /// The objects in an array, with `other` for what else is there and for anything but an array. `None` for a function.
    pub(crate) fn objects_in(&self, r: &JsRef, other: impl Fn() -> Option<Obj>) -> Option<Items> {
        self.with(|ctx| {
            let other = |ctx: &mut HostCtx<'_>| ctx.with_reentry(&other);
            let Some(v) = r.get(ctx) else { return Some(Items::new()) };
            match self.shape_of(ctx, v) {
                Shape::Function => return None,
                Shape::Array => {}
                _ => return Some(other(ctx).into_iter().collect()),
            }
            let len = ctx.array_len(v).unwrap_or(0);
            let mut all = Items::with_capacity(len);
            for i in 0..len {
                let Ok(item) = ctx.get_index(v, i as u32) else { continue };
                let object = ctx.as_host_object(item).filter(|(class, _)| *class == self.classes().object);
                let object = object.and_then(|(_, h)| self.0.objects.get(h).flatten());
                all.extend(object.or_else(|| other(ctx)))
            }
            Some(all)
        })
    }

    /// `v` with the fields that the object has.
    pub(crate) fn assembled(&self, r: &JsRef, v: Value) -> Value {
        self.with(|ctx| match r.get(ctx) {
            Some(from) => self.assemble(ctx, from, v),
            None => v,
        })
    }

    pub fn is_function(&self, v: &Value) -> bool {
        let Value::Js(r) = v else { return false };
        self.with(|ctx| r.get(ctx).is_some_and(|v| ctx.type_of(v) == "function"))
    }

    /// The document and place it is written at.
    pub(crate) fn function_place(&self, f: &Value) -> Option<(Rc<str>, Pos)> {
        let Value::Js(r) = f else { return None };
        let (url, line, column) = self.with(|ctx| r.get(ctx).and_then(|f| ctx.function_place(f)))?;
        Some((url.into(), Pos { line, column }))
    }

    pub(crate) fn is_symbol(&self, r: &JsRef) -> bool {
        self.with(|ctx| r.get(ctx).is_some_and(|v| ctx.type_of(v) == "symbol"))
    }

    pub fn is_array(&self, r: &JsRef) -> bool {
        self.with(|ctx| r.get(ctx).is_some_and(|v| ctx.is_array(v)))
    }

    pub fn is_regexp(&self, r: &JsRef) -> bool {
        self.shape(r) == Shape::RegExp
    }

    pub fn regexp(&self, source: &str, flags: &str) -> Value {
        self.with(|ctx| {
            let (s, f) = (ctx.string(source), ctx.string(flags));
            let v = self.help(ctx, |h| &h.regexp, &[s, f]);
            self.from_js(ctx, v)
        })
    }

    // Globals

    pub(crate) fn native_qt(&self, qt: Obj) {
        self.0.globals.borrow_mut().insert(Rc::from("Qt"), Some(Value::Object(qt)));
    }

    pub fn set_global(&self, name: &str, v: Value) {
        self.with(|ctx| {
            let x = self.to_js(ctx, &v);
            let _ = ctx.set_global(name, x);
        });
        self.0.globals.borrow_mut().insert(Rc::from(name), Some(v));
    }

    /// Adds a function that works on JavaScript's own values.
    pub fn set_global_fn<F>(&self, name: &str, f: F)
    where
        F: for<'b> Fn(&mut HostCtx<'b>, Args<'b>) -> Result<Val<'b>, Val<'b>> + 'static,
    {
        self.with(|ctx| {
            if let Ok(f) = ctx.local_fn(name, f) {
                let _ = ctx.set_global(name, f);
            }
        });
        self.0.given.borrow_mut().insert(Rc::from(name));
    }

    pub fn global(&self, name: &str) -> Option<Value> {
        if name == "undefined" {
            return Some(Value::Undefined);
        }
        if let Some(v) = self.0.globals.borrow().get(name) {
            return v.clone();
        }
        let v = self.with(|ctx| {
            let mut v = ctx.get_global(name).ok()?;
            if v.is_undefined() {
                let global = ctx.get_global("globalThis").ok()?;
                v = ctx.get(global, name).ok()?;
            }
            (!v.is_undefined()).then(|| self.from_js(ctx, v))
        });
        // Others are what a script added to its `this`: they come later and change.
        if v.is_some() && (self.0.given.borrow().contains(name) || psychoscript::global_names().contains(&name)) {
            self.0.globals.borrow_mut().insert(Rc::from(name), v.clone());
        }
        v
    }

    /// Whether the global that was found under this name stays the same.
    pub(crate) fn is_fixed_global(&self, name: &str) -> bool {
        self.0.globals.borrow().contains_key(name)
    }

    // Calls

    /// What Rust reports as an error, thrown.
    pub fn throw<'a>(&self, ctx: &mut HostCtx<'a>, e: &Error) -> Val<'a> {
        if let Some(thrown) = &e.thrown
            && let Some(v) = thrown.get(ctx)
        {
            return v;
        }
        match e.message.strip_prefix("TypeError: ") {
            Some(m) => ctx.type_error(m),
            None => {
                let (name, message) = match e.message.split_once(": ") {
                    Some((n @ ("ReferenceError" | "RangeError" | "SyntaxError"), m)) => (n, m),
                    _ => ("", &*e.message),
                };
                let v = ctx.error(message);
                if !name.is_empty() {
                    let name = ctx.string(name);
                    let _ = ctx.set(v, "name", name);
                }
                v
            }
        }
    }

    /// What JavaScript threw, for compiled code that may catch it. The text of anything but an error waits until
    /// [`Self::described`], as making it can call a function.
    fn caught_live<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Error {
        if ctx.is_error(v) || !matches!(ctx.type_of(v), "object" | "function") {
            return self.caught(ctx, v);
        }
        let mut e = Error::new("");
        e.thrown = self.keep(ctx, v);
        e
    }

    /// An error that no compiled code caught.
    pub(crate) fn described(&self, e: Error) -> Error {
        match &e.thrown {
            Some(r) if e.stack.is_none() => self.with(|ctx| r.get(ctx).map(|v| self.caught(ctx, v))).unwrap_or(e),
            _ => e,
        }
    }

    /// What JavaScript threw, for a report. Keeps the value, for code that catches it further up.
    pub fn caught<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Error {
        let i = ctx.error_info(v);
        let thrown = self.keep(ctx, v);
        let is_error = ctx.is_error(v) && !i.name.is_empty();
        Error::from(Report {
            message: match (is_error, &*i.message) {
                (true, "") => i.name,
                (true, message) => format!("{}: {message}", i.name),
                _ => i.message,
            },
            url: (!i.file.is_empty() && i.line > 0).then(|| Rc::from(i.file)),
            line: i.line,
            // Qt has none, and prints none.
            column: 0,
            stack: Some(i.stack),
            tight: false,
            category: None,
            thrown,
            next: None,
        })
    }

    /// Calls a function of a document on its object. Also tells whether a closure may have kept the scope.
    pub(crate) fn call_code(
        &self,
        e: &Engine,
        scope: &Rc<Scope>,
        func: u32,
        args: &[Value],
    ) -> (Result<Value, Error>, bool) {
        let this = scope.obj.upgrade();
        self.with(|ctx| {
            let this = this.as_ref().map_or_else(Val::null, |o| self.wrap_object(ctx, o));
            let f = scope.function(func);
            let (r, kept) = if args.is_empty() && f.params == 0 && !f.typed_result {
                self.run_loaded(ctx, scope, func, this, &[])
            } else {
                self.run(ctx, e, scope, func, this, args)
            };
            let r = match r {
                Ok(v) => Ok(v.as_f64().map(Value::Number).unwrap_or_else(|| self.from_js(ctx, v))),
                Err(v) => Err(self.caught(ctx, v)),
            };
            (r, kept)
        })
    }

    /// Runs a script. Its `this` is the global object, where scripts in the form for browsers put what they export:
    /// `(function(root) { root.moment = … })(this)`.
    pub(crate) fn run_script(&self, scope: &Rc<Scope>) -> Result<Value, Error> {
        self.with(|ctx| {
            let this = ctx.get_global("globalThis").map_err(|e| self.caught(ctx, e))?;
            match self.run_loaded(ctx, scope, 0, this, &[]).0 {
                Ok(v) => Ok(self.from_js(ctx, v)),
                Err(e) => Err(self.caught(ctx, e)),
            }
        })
    }

    /// The function itself, as a value.
    pub(crate) fn code_value(&self, scope: &Rc<Scope>, func: u32) -> Result<Value, Error> {
        self.with(|ctx| {
            self.load(ctx, scope.ctx.doc())?;
            let code = scope.ctx.doc().inner_code().get().ok_or_else(|| Error::new("The code failed to load"))?;
            match ctx.function_value(&code.set, func as usize, scope.handle()) {
                Ok(v) => Ok(self.from_js(ctx, v)),
                Err(v) => Err(self.caught(ctx, v)),
            }
        })
    }

    fn run<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        e: &Engine,
        scope: &Rc<Scope>,
        func: u32,
        this: Val<'a>,
        args: &[Value],
    ) -> (Js2<'a, Val<'a>>, bool) {
        let (doc, f) = (scope.ctx.doc(), scope.function(func));
        let coerced: Vec<Value>;
        let args = if f.typed_params {
            match ctx.with_reentry(|| doc.coerce_arguments(e, func, args)) {
                Ok(a) => coerced = a,
                Err(e) => return (Err(self.throw(ctx, &e)), false),
            }
            &coerced
        } else {
            args
        };
        let args: smallvec::SmallVec<[Val<'a>; 4]> = args.iter().map(|v| self.to_js(ctx, v)).collect();
        self.run_typed(ctx, e, scope, func, this, &args)
    }

    /// An argument as the type of its parameter.
    fn argument<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        e: &Engine,
        doc: &Doc,
        func: u32,
        param: usize,
        v: Val<'a>,
    ) -> Js2<'a, Val<'a>> {
        let v = self.passed_from_js(ctx, v);
        match ctx.with_reentry(|| doc.coerce_argument(e, func, param, v)) {
            Ok(v) => Ok(self.to_js(ctx, &v)),
            Err(e) => Err(self.throw(ctx, &e)),
        }
    }

    /// Runs a function with arguments that are of its types.
    fn run_typed<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        e: &Engine,
        scope: &Rc<Scope>,
        func: u32,
        this: Val<'a>,
        args: &[Val<'a>],
    ) -> (Js2<'a, Val<'a>>, bool) {
        if ctx.can_suspend() {
            return (self.run_waiting(ctx, e, scope, func, this, args), true);
        }
        let (r, kept) = self.run_loaded(ctx, scope, func, this, args);
        (r.and_then(|v| self.typed_result(ctx, e, scope.ctx.doc(), func, v)), kept)
    }

    fn typed_result<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        e: &Engine,
        doc: &Doc,
        func: u32,
        v: Val<'a>,
    ) -> Js2<'a, Val<'a>> {
        if !doc.function(func).typed() {
            return Ok(v);
        }
        let returns = doc.known_signature(func).filter(|s| !s.is_void()).and_then(|s| s.returns.as_ref());
        if returns.is_some_and(|ty| self.fits_as_is(ctx, &v, Some(ty))) {
            return Ok(v);
        }
        if ctx.with_reentry(|| doc.is_void(e, func)) {
            if !v.is_undefined() {
                self.warn_of_void(ctx, e, v);
            }
            return Ok(v);
        }
        let v = self.passed_from_js(ctx, v);
        match ctx.with_reentry(|| doc.coerce_result(e, func, v)) {
            Ok(v) => Ok(self.to_js(ctx, &v)),
            Err(e) => Err(self.throw(ctx, &e)),
        }
    }

    fn warn_of_void<'a>(&self, ctx: &mut HostCtx<'a>, e: &Engine, v: Val<'a>) {
        let text = self.help(ctx, |h| &h.text, &[v]);
        let text = ctx.text(text).unwrap_or_default().into_owned();
        let error = Error::new(format!(
            "{text} should be coerced to void because the function called is insufficiently annotated. The original value is retained. This will change in a future version of Qt."
        ));
        self.warn_here(ctx, e, error);
    }

    /// Warns with the line that is running.
    fn warn_here(&self, ctx: &mut HostCtx, e: &Engine, mut error: Error) {
        if let Some((_, place)) = crate::console::frames(&self.stack(ctx)).next()
            && let Some((url, line)) = place.rsplit_once(':')
        {
            error.url = Some(url.into());
            error.line = line.parse().unwrap_or_default();
        }
        ctx.with_reentry(|| e.warn(&error));
    }

    /// The same for what a compiled function gave, with its caller in progress.
    pub(crate) fn check_void(&self, e: &Engine, v: &Value) {
        self.with(|ctx| {
            let v = self.to_js(ctx, v);
            self.warn_of_void(ctx, e, v);
        });
    }

    fn run_loaded<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        scope: &Rc<Scope>,
        func: u32,
        this: Val<'a>,
        args: &[Val<'a>],
    ) -> (Js2<'a, Val<'a>>, bool) {
        #[cfg(feature = "profile-qml")]
        let _timing = scope.ctx.doc().counts(func).enter_vm();
        if let Err(e) = self.load(ctx, scope.ctx.doc()) {
            return (Err(self.throw(ctx, &e)), false);
        }
        let Some(code) = scope.ctx.doc().inner_code().get() else {
            return (Err(ctx.type_error("The code failed to load")), false);
        };
        // Nothing of ours uses `this` or the arguments again.
        ctx.collect_in_next_call();
        self.called_from(&scope.ctx, ctx.depth(), || {
            match scope.function(func).kind {
                // Only handlers can have a temporary scope of injected signal parameters. Nobody needs their result.
                FunctionKind::Handler | FunctionKind::HandlerFunction => {
                    ctx.call_function_tracked(&code.set, func as usize, scope.handle(), this, args)
                }
                _ => (ctx.call_function(&code.set, func as usize, scope.handle(), this, args), false),
            }
        })
    }

    /// Calls in native bindings need the same document as bytecode, e.g. for Qt.resolvedUrl.
    pub(crate) fn with_caller<T>(&self, ctx: &Ctx, f: impl FnOnce() -> T) -> T {
        self.called_from(ctx, self.depth(), f)
    }

    fn called_from<T>(&self, ctx: &Ctx, depth: usize, f: impl FnOnce() -> T) -> T {
        self.0.callers.borrow_mut().push(Caller { ctx: ctx.clone(), depth, compiled: None });
        let result = f();
        self.leave();
        result
    }

    /// The `length` of a function: 0 for what no document declares, as in Qt.
    fn parameters<'a>(&self, ctx: &mut HostCtx<'a>, f: &Method) -> Js2<'a, Val<'a>> {
        let Member::Method(i) = f.member else { return Ok(Val::num(0.)) };
        let MethodInfo::Qml { func, doc, .. } = f.ty.methods[i as usize] else { return Ok(Val::num(0.)) };
        let doc = &f.ty.docs[doc as usize];
        let scope = f.obj.as_ref().and_then(|o| o.scope_in(doc, doc.function(func).component));
        let Some(scope) = scope else { return Ok(Val::num(0.)) };
        if doc.inner_code().get().is_none() {
            self.load(ctx, doc).map_err(|e| self.throw(ctx, &e))?;
        }
        let Some(code) = doc.inner_code().get() else { return Ok(Val::num(0.)) };
        let function = ctx.function_value(&code.set, func as usize, scope.handle())?;
        ctx.get(function, "length")
    }

    /// A compiled function calls something at `op`. Stacks show it until [`Self::leave`].
    pub(crate) fn enter(&self, ctx: &Ctx, func: u32, op: usize, waits: bool) {
        let compiled = Some(Compiled { func, op: op as u32, waits, object: false });
        self.0.callers.borrow_mut().push(Caller { ctx: ctx.clone(), depth: self.depth(), compiled });
    }

    /// An error now is one of what the compiled function calls something on, or no longer.
    pub(crate) fn at_object(&self, object: bool) {
        if let Some(Caller { compiled: Some(c), .. }) = self.0.callers.borrow_mut().last_mut() {
            c.object = object;
        }
    }

    pub(crate) fn leave(&self) {
        let mut callers = self.0.callers.borrow_mut();
        let last = callers.pop();
        let is_over = callers.is_empty();
        drop(callers);
        drop(last);
        if is_over && !self.0.ended.borrow().is_empty() {
            drop(self.0.ended.take());
        }
    }

    fn depth(&self) -> usize {
        self.0.session.get().map_or(0, |(_, h)| h.depth())
    }

    /// Whether the compiled code can wait that called what runs now. `None` when it wasn't compiled code.
    pub(crate) fn compiled_waits(&self) -> Option<bool> {
        let callers = self.0.callers.borrow();
        let c = callers.last().filter(|c| c.depth == self.depth())?.compiled?;
        Some(c.waits && self.0.parked.borrow().is_none())
    }

    /// Has the compiled code wait that called what runs now.
    pub(crate) fn park(&self) -> Rc<Parked> {
        let p = Rc::new(Parked::default());
        let mut waiting = self.0.waiting.borrow_mut();
        if waiting.len() == waiting.capacity() {
            waiting.retain(|p| p.strong_count() > 0);
        }
        waiting.push(Rc::downgrade(&p));
        *self.0.parked.borrow_mut() = Some(p.clone());
        p
    }

    pub(crate) fn parked(&self) -> Option<Rc<Parked>> {
        self.0.parked.borrow_mut().take()
    }

    /// The compiled functions in progress, for the VM's stacks.
    fn frames(&self) -> Vec<HostFrame> {
        let callers = self.0.callers.borrow();
        let frame = |c: &Caller| {
            let at = c.compiled?;
            let doc = c.ctx.doc();
            let (name, pos) = doc.place(at.func, at.op, at.object);
            Some(HostFrame {
                depth: c.depth,
                name: Some(name),
                file: doc.url().to_string(),
                line: pos.line,
                column: pos.column,
            })
        };
        callers.iter().filter_map(frame).collect()
    }

    fn load(&self, ctx: &mut HostCtx<'_>, doc: &Doc) -> Result<(), Error> {
        if doc.inner_code().get().is_some() {
            return Ok(());
        }
        let fail = |what: String| Error::new(format!("{}: {what}", doc.url()));
        let set = CompiledFunctions::from_shared_bytes_at(&doc.unit().code(), doc.url())
            .map_err(|e| fail(format!("{e:?}")))?;
        let unit = self.0.loaded.borrow().len() as u32;
        match ctx.load_functions(&set, unit) {
            Ok(set) => {
                self.0.loaded.borrow_mut().push(doc.weak());
                let _ = doc.inner_code().set(Code { set });
            }
            Err(v) => return Err(self.caught(ctx, v)),
        }
        Ok(())
    }

    /// Calls a JavaScript function.
    pub(crate) fn call(&self, f: &Value, this: &Value, args: &[Value]) -> Result<Value, Error> {
        let Value::Js(f) = f else {
            return Err(Error::new(format!("TypeError: {} is not a function", f.text())));
        };
        self.with(|ctx| {
            let Some(f) = f.get(ctx) else { return Err(Error::new("The function is gone")) };
            let this = self.to_js(ctx, this);
            let args: smallvec::SmallVec<[Val<'_>; 4]> = args.iter().map(|v| self.to_js(ctx, v)).collect();
            ctx.collect_in_next_call();
            match ctx.call(f, this, &args) {
                Ok(v) => Ok(self.from_js(ctx, v)),
                Err(v) => Err(self.caught(ctx, v)),
            }
        })
    }

    /// The same for a function that may wait.
    pub(crate) fn run_function(&self, f: &Value, this: &Value, args: &[Value]) -> Result<Ran, Error> {
        let Value::Js(f) = f else {
            return Err(Error::new(format!("TypeError: {} is not a function", f.text())));
        };
        self.with(|ctx| {
            let Some(f) = f.get(ctx) else { return Err(Error::new("The function is gone")) };
            let this = self.to_js(ctx, this);
            let args: smallvec::SmallVec<[Val<'_>; 4]> = args.iter().map(|v| self.to_js(ctx, v)).collect();
            ctx.collect_in_next_call();
            let r = ctx.call_detached(f, this, &args);
            self.ran(ctx, r)
        })
    }

    fn ran<'a>(&self, ctx: &mut HostCtx<'a>, r: Js2<'a, Detached<'a>>) -> Result<Ran, Error> {
        match r {
            Ok(Detached::Ended(v)) => Ok(Ran::Ended(self.from_js(ctx, v))),
            Ok(Detached::Waits(_)) => Ok(Ran::Waits),
            Err(v) => Err(self.caught(ctx, v)),
        }
    }

    /// Runs a function of a document that may wait, for code that can wait for it.
    fn run_waiting<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        e: &Engine,
        scope: &Rc<Scope>,
        func: u32,
        this: Val<'a>,
        args: &[Val<'a>],
    ) -> Js2<'a, Val<'a>> {
        let id = match self.run_detached(ctx, scope, func, this, args)? {
            Detached::Ended(v) => return self.typed_result(ctx, e, scope.ctx.doc(), func, v),
            Detached::Waits(id) => id,
        };
        let Some(outer) = ctx.with_reentry(|| e.suspend()) else {
            return Err(ctx.type_error("The function waits where its result is needed"));
        };
        let scope = scope.clone();
        e.when_ended(id, move |e, r| {
            let r = r.and_then(|v| scope.ctx.doc().coerce_result_if_typed(e, func, v));
            outer.go_on(e, r);
        });
        Ok(Val::undefined())
    }

    /// What became of code that waited, and the number of the function it began with.
    pub(crate) fn go_on(
        &self,
        waiting: &Waiting,
        result: Result<Value, Error>,
    ) -> Option<(Option<u64>, Result<Ran, Error>)> {
        self.with(|ctx| {
            let result = match result {
                Ok(v) => Ok(self.to_js(ctx, &v)),
                Err(e) => Err(self.throw(ctx, &e)),
            };
            let resumed = ctx.resume(waiting, result)?;
            Some((resumed.entry, self.ran(ctx, resumed.outcome)))
        })
    }

    fn function_object<'a>(&self, ctx: &mut HostCtx<'a>, o: &Obj, m: Member, free: bool) -> Val<'a> {
        let (key, class) = ((o.id(), m, free), self.classes().function);
        let known = self.0.function_ids.borrow().get(&key).copied();
        if let Some(v) = known.and_then(|h| ctx.live_host_object(class, h)) {
            return v;
        }
        // The wrapper of a destroyed one lets go of nothing any more.
        let obj = Some(o).filter(|o| !o.is_destroyed()).cloned();
        let h = self.0.functions.add(Method { obj, id: o.id(), ty: o.ty().clone(), member: m, free });
        self.0.function_ids.borrow_mut().insert(key, h);
        self.0.functions_of.borrow_mut().entry(o.id()).or_default().push(h);
        o.is_known_to_vm().set(true);
        self.wrap(ctx, class, h)
    }

    /// What a call of this handle runs, where that is told at once.
    fn callee(&self, handle: u64) -> Callee {
        let all = self.0.functions.all.borrow();
        let Some(Some(Method { obj: Some(o), member, .. })) = all.get(handle as usize) else { return Callee::Other };
        if o.is_destroyed() {
            return Callee::Other;
        }
        match *member {
            Member::Signal(i) => Callee::Signal(o.clone(), i),
            Member::Method(i) => match &o.ty().methods[i as usize] {
                // `Qt.callLater` keeps the wrappers it gets.
                MethodInfo::Native { of, .. } if !of.name.ends_with(')') && of.name != "callLater" => {
                    Callee::Native(o.clone(), of.f)
                }
                _ => Callee::Other,
            },
            _ => Callee::Other,
        }
    }

    /// A call of a signal from script.
    fn raise_signal<'a>(&self, ctx: &mut HostCtx<'a>, o: &Obj, i: u32, args: Args<'a>) -> Js2<'a, Val<'a>> {
        let params = &o.ty().signals[i as usize].params;
        let signal = SigId::signal(i as usize);
        // Nothing comes of one that nobody hears, unless an argument is refused.
        if args.len() == params.len()
            && !o.hears(signal)
            && params.iter().enumerate().all(|(i, (_, ty))| match ty {
                None | Some(PropTy::Native(Ty::Var)) => true,
                ty => self.fits_as_is(ctx, &args.get(i), ty.as_ref()),
            })
        {
            ctx.keep_scope_values(false);
            return Ok(Val::undefined());
        }
        let mut these: smallvec::SmallVec<[Value; 4]> = smallvec::SmallVec::new();
        for i in 0..args.len() {
            these.push(self.from_js(ctx, args.get(i)));
        }
        let extra = args.len().saturating_sub(params.len());
        these.truncate(params.len());
        let r = ctx.with_reentry(|| {
            if extra > 0 {
                crate::signature::too_many(o.engine(), extra);
            }
            emit(o, signal, &mut these)
        });
        r.map(|_| Val::undefined()).map_err(|e| self.throw(ctx, &e))
    }

    /// Whether `v` is the object as code has it.
    fn is_wrapper<'a>(&self, ctx: &HostCtx<'a>, o: &Obj, v: Val<'a>) -> bool {
        let known = o.js_handle().get();
        known > 0 && !o.is_destroyed() && ctx.as_host_object(v) == Some((self.classes().object, u64::from(known) - 1))
    }

    /// What `for (let k in o)` gives.
    fn object_keys(&self, ctx: &mut HostCtx<'_>, o: &Obj) -> Vec<PropKey> {
        let ty = o.ty();
        let known = self.0.listed.borrow().get(&Rc::as_ptr(ty)).map(|k| k.1.clone());
        let known = known.unwrap_or_else(|| {
            let keys: Rc<[_]> = type_keys(ty).iter().map(|n| ctx.prop_key(n)).collect();
            let mut listed = self.0.listed.borrow_mut();
            listed.retain(|_, (t, _)| t.strong_count() > 0);
            listed.insert(Rc::as_ptr(ty), (Rc::downgrade(ty), keys.clone()));
            keys
        });
        let mut keys = known.to_vec();
        keys.extend(o.added_names().iter().map(|n| ctx.prop_key(n.str())));
        keys
    }

    pub fn member_function(&self, o: &Obj, m: Member) -> Value {
        self.function(o, m, false)
    }

    /// The same. `called` by its name alone it is called on its object.
    pub(crate) fn function(&self, o: &Obj, m: Member, free: bool) -> Value {
        self.with(|ctx| {
            let v = self.function_object(ctx, o, m, free);
            self.from_js(ctx, v)
        })
    }

    /// `Qt.binding(f)`: becomes a binding when it is assigned to a property.
    pub fn binding(&self, f: Value, this: Value) -> Value {
        self.with(|ctx| {
            let h = self.0.bindings.add((f, this));
            let v = self.wrap(ctx, self.classes().binding, h);
            self.from_js(ctx, v)
        })
    }

    /// A write from script.
    #[inline]
    fn store<'a>(&self, ctx: &mut HostCtx<'a>, o: &Obj, slot: Slot, given: Val<'a>) -> Js2<'a, ()> {
        if o.is_alone() && ctx.with_str(given, |text| o.take_text(slot, text)) == Some(true) {
            ctx.keep_names();
            return Ok(());
        }
        let brief = o.ty().brief(slot);
        let held = |v: &mut Value| if let Value::Js(r) = v { ctx.repin(&mut r.pin, given) } else { false };
        if brief.kind == Kept::Var
            && given.as_f64().is_none()
            && o.is_open(slot, brief)
            && o.edit_unheard(slot, brief, held)
        {
            return Ok(());
        }
        let mut v = self.from_js(ctx, given);
        if o.is_open(slot, brief) {
            v = match o.takes(slot, brief, v) {
                Ok(v) => {
                    // Whole numbers are rounded.
                    let is_exact =
                        matches!(v, Value::Number(n) if given.as_f64().is_some_and(|g| g.to_bits() == n.to_bits()));
                    let Err(v) = o.replace_unheard(slot, brief, v) else {
                        if is_exact {
                            ctx.keep_written()
                        } else {
                            ctx.keep_scope_objects()
                        }
                        return Ok(());
                    };
                    if o.is_alone() {
                        ctx.keep_names();
                    }
                    ctx.with_reentry(|| o.put(slot, v));
                    return Ok(());
                }
                Err(v) => v,
            };
        }
        if o.is_alone() {
            ctx.keep_names();
        }
        ctx.with_reentry(|| self.assign(o, slot, v)).map_err(|e| self.throw(ctx, &e))
    }

    /// Assigns what code gave: a value, or a binding.
    pub fn assign(&self, o: &Obj, slot: Slot, v: Value) -> Result<(), Error> {
        if let Value::Js(r) = &v
            && r.pin.is_host_object()
        {
            let binding = self.with(|ctx| {
                let (class, h) = r.get(ctx).and_then(|v| ctx.as_host_object(v))?;
                if class == self.classes().binding { self.0.bindings.get(h) } else { None }
            });
            if let Some((f, this)) = binding {
                let info = &o.ty().props[slot];
                if info.has(flag::READONLY) {
                    return Err(Error::new(format!(
                        "TypeError: Cannot assign to read-only property \"{}\"",
                        info.name
                    )));
                }
                let (o, slot) = match o.alias(slot) {
                    Some(a) => match (a.obj.upgrade(), a.slot) {
                        (Some(t), Some(s)) => (t, s),
                        _ => return Ok(()),
                    },
                    None => (o.clone(), slot),
                };
                // It runs as if it were written in the object.
                let this = if this.is_nullish() { Value::Object(o.clone()) } else { this };
                let b = Binding::new(&o, slot, None, Source::Js { f, this });
                o.bind(slot, None, b.clone());
                b.run_first();
                return Ok(());
            }
        }
        if matches!(v, Value::Js(_)) {
            let info = &o.ty().props[slot];
            if (!matches!(info.ty, PropTy::Native(Ty::Var)) || info.is_model()) && self.is_function(&v) {
                return Err(Error::new(format!(
                    "Cannot assign JavaScript function to {}",
                    crate::coerce::type_name(o.engine(), &info.ty)
                )));
            }
        }
        o.assign(slot, v)
    }

    #[inline]
    fn atom(&self, ctx: &HostCtx<'_>, key: PropKey) -> Atom {
        let i = key.atom() as usize;
        if let Some(Some(a)) = self.0.keys.borrow().get(i) {
            return *a;
        }
        let a = ctx.prop_name(key).map_or(known::DEFAULT, |n| Atom::new(&n));
        let mut keys = self.0.keys.borrow_mut();
        if keys.len() <= i {
            keys.resize(i + 64, None);
        }
        keys[i] = Some(a);
        a
    }

    /// Whether a function belongs to an object that was destroyed, and Qt no longer makes a delayed call of it. It still
    /// calls handlers' closures and those that reach something of the function around them.
    pub(crate) fn is_orphan(&self, f: &Value) -> bool {
        let Value::Js(f) = f else { return false };
        self.with(|ctx| {
            let f = f.get(ctx)?;
            let Some((class, h)) = ctx.as_host_object(f) else { return self.is_orphan_closure(ctx, f) };
            let method = (class == self.classes().function).then(|| self.0.functions.get(h))??;
            Some(method.obj.is_none_or(|o| o.is_destroyed()))
        })
        .unwrap_or(false)
    }

    fn is_orphan_closure<'a>(&self, ctx: &mut HostCtx<'a>, f: Val<'a>) -> Option<bool> {
        let (unit, scope) = ctx.closure_scope(f)?;
        let owner = self.engine().scope(scope).and_then(|s| s.obj.upgrade());
        if owner.is_some_and(|o| !o.is_destroyed()) {
            return Some(false);
        }
        let doc = self.0.loaded.borrow().get(unit as usize).and_then(WeakDoc::upgrade)?;
        let written_in = ctx.bare_closure(&doc.inner_code().get()?.set, f)?;
        Some(matches!(doc.function(written_in as u32).kind, FunctionKind::Method | FunctionKind::Binding))
    }

    fn name_of<'a>(&self, ctx: &mut HostCtx<'a>, f: Val<'a>) -> Option<String> {
        if let Some((class, h)) = ctx.as_host_object(f)
            && class == self.classes().function
        {
            return self.0.functions.get(h).map(|f| member_name(&f.ty, f.member));
        }
        let n = ctx.get(f, "name").ok()?;
        ctx.text(n).map(|s| s.into_owned())
    }

    /// The text `console.log` and errors show a value as.
    pub fn show<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> String {
        self.show_in(ctx, v, &mut Vec::new())
    }

    fn show_in<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>, parents: &mut Vec<u64>) -> String {
        if let Some(s) = ctx.text(v) {
            return s.into_owned();
        }
        if parents.len() > 32 {
            return "...".into();
        }
        if ctx.type_of(v) == "function" {
            let name = self.name_of(ctx, v).unwrap_or_default();
            let space = if name.is_empty() { "" } else { " " };
            return format!("function{space}{name}() {{ [native code] }}");
        }
        let len = if let Some((class, h)) = ctx.as_host_object(v)
            && class == self.classes().list
        {
            self.0.lists.get(h).map(|l| list_len(ctx, &l))
        } else if let Some((class, h)) = ctx.as_host_object(v)
            && class == self.classes().seq
        {
            self.0.seqs.get(h).map(|s| ctx.with_reentry(|| s.now().len()))
        } else {
            ctx.array_len(v)
        };
        if let Some(len) = len {
            let id = ctx.object_id(v).unwrap_or_default();
            if parents.contains(&id) {
                return "[Circular]".into();
            }
            parents.push(id);
            let mut out = String::from("[");
            for i in 0..len {
                if i > 0 {
                    out.push(',');
                }
                let item = ctx.get_index(v, i as u32).unwrap_or_else(|_| Val::undefined());
                out.push_str(&self.show_in(ctx, item, parents));
            }
            parents.pop();
            out.push(']');
            return out;
        }
        match self.from_js(ctx, v) {
            Value::Js(_) => {
                // Its own `toString`, which may be the program's.
                let own = ctx.get(v, "toString").ok().filter(|f| ctx.type_of(*f) == "function");
                let text = own.and_then(|f| ctx.call(f, v, &[]).ok());
                text.and_then(|t| ctx.text(t).map(|s| s.into_owned())).unwrap_or_else(|| "[object Object]".into())
            }
            native => native.to_string(),
        }
    }
}

// What JavaScript sees

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Object,
    Value,
    List,
    Seq,
    Type,
    Function,
    Binding,
}

struct Bridge {
    js: Weak<Inner>,
    kind: Kind,
}

type Js2<'a, T> = Result<T, Val<'a>>;

impl Bridge {
    fn js<'a>(&self, ctx: &mut HostCtx<'a>) -> Js2<'a, Js> {
        self.js.upgrade().map(Js).ok_or_else(|| ctx.type_error("The engine is gone"))
    }

    // A JS array can retain the wrapper after its QObject dies. Its properties
    // disappear and assignments have no effect. A real null still throws in JS.
    fn object(js: &Js, handle: u64) -> Option<Obj> {
        js.0.objects.get(handle).flatten().filter(|o| !o.is_destroyed())
    }
}

/// Dynamic names and attached types after ordinary member lookup.
fn extra_name(o: &Obj, name: Atom) -> Option<Result<Value, Error>> {
    if let Some(v) = o.lookup(name) {
        return Some(Ok(v));
    }
    let text = name.str();
    if let Some(m) = o.ty().any_member(name) {
        return Some(Ok(o.engine().js().member_function(o, m)));
    }
    // Only a singleton stands for its type, too.
    if o.ty().singleton
        && let Some(n) = o.ty().enum_value(name)
    {
        return Some(Ok(Value::from(n)));
    }
    if text.starts_with(char::is_uppercase) {
        // `item.Layout.fillWidth`, `item.Text.AlignRight`: a name the code that asks has imported.
        let e = o.engine();
        if let Some(ctx) = e.js().caller()
            && let Some((doc, t)) = ctx.type_scopes().find_map(|doc| Some((doc, doc.type_ref(text)?)))
        {
            return Some(e.type_value_on(doc, o.downgrade(), &t));
        }
        let class = o.engine().class_named(text)?;
        class.attached?;
        let ty = o.engine().native_type(class);
        return Some(Ok(Value::Type(Rc::new(TypeValue::Type { ty, on: o.downgrade() }))));
    }
    None
}

impl HostClass for Bridge {
    fn tag(&self, h: u64) -> &'static str {
        let is_url =
            || self.js.upgrade().is_some_and(|js| js.values.get(h).is_some_and(|v| matches!(v.now(), Value::Url(_))));
        match self.kind {
            Kind::Value if is_url() => "Object",
            Kind::Object => "V4QObjectWrapper",
            Kind::Value => "QMLValueTypeWrapper",
            Kind::List => "QML List",
            Kind::Seq => "V4Sequence",
            Kind::Type => "QMLTypeWrapper",
            Kind::Function | Kind::Binding => "Function",
        }
    }

    fn name(&self, h: u64) -> String {
        let f = self.js.upgrade().filter(|_| self.kind == Kind::Function).and_then(|js| js.functions.get(h));
        f.map(|f| f.name()).unwrap_or_default()
    }

    fn spreads(&self) -> bool {
        self.kind == Kind::Seq
    }

    /// `item instanceof Rectangle`.
    fn has_instance<'a>(&self, ctx: &mut HostCtx<'a>, h: u64, v: Val<'a>) -> Option<Result<bool, Val<'a>>> {
        if self.kind != Kind::Type {
            return None;
        }
        let js = self.js.upgrade().map(Js)?;
        let t = js.0.types.get(h)?;
        let TypeValue::Type { ty, .. } = &*t else { return None };
        let Value::Object(o) = js.from_js(ctx, v) else { return Some(Ok(false)) };
        Some(Ok(o.ty().is(ty)))
    }

    fn parent(&self) -> Parent {
        match self.kind {
            Kind::List | Kind::Seq => Parent::Array,
            Kind::Function => Parent::Function,
            _ => Parent::Object,
        }
    }

    fn equals(&self, ctx: &mut HostCtx<'_>, a: u64, b: u64) -> bool {
        if a == b {
            return true;
        }
        let Some(js) = self.js.upgrade() else { return false };
        match self.kind {
            Kind::Value => {
                let (a, b) = (js.values.get(a), js.values.get(b));
                ctx.with_reentry(|| a.zip(b).is_some_and(|(a, b)| a.now().same(&b.now())))
            }
            Kind::List => js.lists.get(a).zip(js.lists.get(b)).is_some_and(|(a, b)| a.same(&b)),
            Kind::Type => {
                let (a, b) = (js.types.get(a), js.types.get(b));
                a.zip(b).is_some_and(|(a, b)| Value::Type(a).same(&Value::Type(b)))
            }
            // As in Qt: every read makes a list of its own.
            Kind::Function => {
                let (a, b) = (js.functions.get(a), js.functions.get(b));
                a.zip(b).is_some_and(|(a, b)| a.id == b.id && a.member == b.member)
            }
            Kind::Seq => js.seqs.get(a).zip(js.seqs.get(b)).is_some_and(|(a, b)| match (&a.from, &b.from) {
                (Owner::Property(a, x), Owner::Property(b, y)) => x == y && a.same(b),
                (Owner::Own(a), Owner::Own(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }),
            Kind::Object | Kind::Binding => false,
        }
    }

    fn to_primitive<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, _: PrimitiveHint) -> Js2<'a, Option<Val<'a>>> {
        if !matches!(self.kind, Kind::Value | Kind::Type | Kind::Object) {
            return Ok(None);
        }
        let js = self.js(ctx)?;
        let text = match self.kind {
            Kind::Value => {
                let v = js.0.values.get(handle);
                ctx.with_reentry(|| v.map(|b| b.now().to_string()))
            }
            Kind::Type => js.0.types.get(handle).map(|t| Value::Type(t).to_string()),
            // One that declares a `toString` of its own is asked.
            _ => match Self::object(&js, handle) {
                Some(o) if o.member(known::TO_STRING).is_some() => None,
                Some(o) => Some(o.to_string()),
                None => return Err(ctx.type_error("Type error")),
            },
        };
        Ok(text.map(|t| ctx.string(&t)))
    }

    fn get<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey) -> Js2<'a, Option<Val<'a>>> {
        let js = self.js(ctx)?;
        if self.kind == Kind::Object {
            // Nor does one that ended show what a program put on it.
            let Some(o) = Self::object(&js, handle) else { return Ok(Some(Val::undefined())) };
            if let Some(slot) = js.place(&o, key)
                && let Some(v) = js.ready(ctx, &o, slot)
            {
                return Ok(Some(v));
            }
        }
        let name = js.atom(ctx, key);
        match self.kind {
            Kind::Object => {
                let Some(o) = Self::object(&js, handle) else { return Ok(None) };
                match js.member(ctx, &o, name) {
                    Some(Member::Prop(slot)) => {
                        js.note_place(&o, key, name, slot);
                        let Some(v) = js.ready(ctx, &o, slot) else {
                            if let Some(v) = js.same_list(ctx, &o, slot, name) {
                                return Ok(Some(v));
                            }
                            let (value, is_quiet) = quietly(|| ctx.with_reentry(|| o.read(slot)));
                            if let Value::List(l) = &value
                                && l.is_shown_by(&o)
                                // Not what a `var` holds, which is the list of another read.
                                && l.slot() == slot
                            {
                                js.0.read_again.replace(Some((l.clone(), None)));
                            }
                            // Before something is made: a collection that this starts takes it back.
                            if is_quiet && matches!(value, Value::List(_)) {
                                ctx.keep_scope_values(!o.ty().shadowed.contains(&name));
                            }
                            return Ok(Some(js.to_js_from(ctx, &value, Some((&o, slot)))));
                        };
                        // Which property a name means can depend on who asks.
                        if o.ty().shadowed.contains(&name) {
                            ctx.keep_scope_values(false);
                        }
                        return Ok(Some(v));
                    }
                    // The caller is already in JS. Returning the cached callable directly
                    // avoids re-entering the VM to root it as a Value and immediately unroot it.
                    Some(m) => {
                        // The same goes for a method.
                        if o.ty().shadowed.is_empty() {
                            ctx.keep_always()
                        } else {
                            ctx.keep_scope_values(!o.ty().shadowed.contains(&name))
                        }
                        return Ok(Some(js.function_object(ctx, &o, m, false)));
                    }
                    None => {}
                }
                // Code that copies an object asks for all of these.
                if let Some(m) = o.ty().any_member(name)
                    && ctx.with_reentry(|| o.lookup(name)).is_none()
                {
                    ctx.keep_scope_values(true);
                    return Ok(Some(js.function_object(ctx, &o, m, false)));
                }
                match ctx.with_reentry(|| extra_name(&o, name)) {
                    Some(Ok(v)) => Ok(Some(js.to_js(ctx, &v))),
                    Some(Err(e)) => Err(js.throw(ctx, &e)),
                    // A singleton stands for its type, too: `Theme.Level.High`.
                    // The global Qt object exposes enum values, but not enum groups.
                    None if o.ty().singleton
                        && !o.is_class(&crate::builtin::QT)
                        && o.ty().enums_by_name().enums.contains_key(&name) =>
                    {
                        let ty = o.ty().clone();
                        Ok(Some(js.to_js(ctx, &Value::Type(Rc::new(TypeValue::Enum { ty, name })))))
                    }
                    None if matches!(name, known::DESTROY | known::TO_STRING) => own_method(ctx, &o, name).map(Some),
                    None => Ok(o.added(name).map(|v| js.to_js(ctx, &v))),
                }
            }
            Kind::Value => {
                let Some(b) = js.0.values.get(handle) else { return Ok(None) };
                let v = ctx.with_reentry(|| b.now());
                if matches!(name, known::TO_JSON | known::VALUE_OF) && matches!(v, Value::Url(_)) {
                    return Ok(js.0.helpers.get().and_then(|h| ctx.get_root(h.as_text.root())));
                }
                let Some(f) = valuetype::get(&v, name) else {
                    return Ok(crate::value_methods::hidden(&v, name.str()).then(Val::undefined));
                };
                let x = js.to_js(ctx, &f);
                let tags = matches!(name, known::FEATURES | known::AXES) && matches!(v, Value::Font(_));
                Ok(Some(if tags { js.help(ctx, |h| &h.tag_object, &[x]) } else { x }))
            }
            Kind::List => {
                if name != known::LENGTH {
                    ctx.keep_always();
                    return Ok(None);
                }
                let Some(l) = js.0.lists.get(handle) else { return Ok(None) };
                let (len, is_quiet) = quietly(|| list_len(ctx, &l));
                if is_quiet {
                    ctx.keep_scope_values(true);
                }
                Ok(Some(Val::num(len as f64)))
            }
            Kind::Type => {
                let Some(t) = js.0.types.get(handle) else { return Ok(None) };
                Ok(ctx.with_reentry(|| t.get(name)).map(|v| js.to_js(ctx, &v)))
            }
            Kind::Seq => {
                let Some(s) = js.0.seqs.get(handle).filter(|_| name == known::LENGTH) else { return Ok(None) };
                Ok(Some(Val::num(ctx.with_reentry(|| s.now().len()) as f64)))
            }
            Kind::Function => match js.0.functions.get(handle) {
                Some(f) if name == known::NAME => Ok(Some(ctx.string(&f.name()))),
                Some(f) if name == known::LENGTH => js.parameters(ctx, &f).map(Some),
                _ => Ok(None),
            },
            Kind::Binding => Ok(None),
        }
    }

    fn set<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey, value: Val<'a>) -> Js2<'a, bool> {
        let js = self.js(ctx)?;
        if self.kind == Kind::Object {
            let Some(o) = Self::object(&js, handle) else { return Ok(true) };
            if let Some(slot) = js.place(&o, key) {
                return js.store(ctx, &o, slot, value).map(|()| true);
            }
        }
        let name = js.atom(ctx, key);
        match self.kind {
            Kind::Object => {
                let Some(o) = Self::object(&js, handle) else { return Ok(true) };
                let member = js.member(ctx, &o, name);
                if let Some(Member::Prop(slot)) = member {
                    js.note_place(&o, key, name, slot);
                    return js.store(ctx, &o, slot, value).map(|()| true);
                }
                let v = js.from_js(ctx, value);
                if o.is_alone() {
                    ctx.keep_names();
                }
                let r = ctx.with_reentry(|| match member {
                    Some(_) => Err(Error::new(format!("TypeError: Cannot assign to read-only property \"{name}\""))),
                    None if o.is_class(&crate::models::list_model::LIST_ROW) => {
                        crate::models::list_model::set_role(&o, name, v);
                        Ok(())
                    }
                    // Lost.
                    None if o.is_class(&crate::builtin::QT) => Ok(()),
                    None if o.is_extensible() => {
                        o.add_property(name, v);
                        Ok(())
                    }
                    None => Err(Error::new(format!("Cannot assign to non-existent property \"{name}\""))),
                });
                r.map(|()| true).map_err(|e| js.throw(ctx, &e))
            }
            Kind::Value => {
                let Some(b) = js.0.values.get(handle) else { return Ok(false) };
                let x = js.field_value(ctx, name, value);
                let now = ctx.with_reentry(|| b.now());
                if matches!(now, Value::Url(_)) {
                    return Ok(true);
                }
                // Outside of strict code such a write is lost.
                let Some(ty) = valuetype::field_type(&now, name) else { return Ok(true) };
                let x = if matches!(x, Value::Undefined) { ty.nothing() } else { x };
                if b.from.is_some() && ctx.type_of(value) == "function" {
                    // Qt throws the text alone, no error.
                    return Err(ctx.string("Cannot assign JavaScript function to value-type property"));
                }
                let x = match &x {
                    Value::Js(r) => ctx.with_reentry(|| match js.shape(r) {
                        Shape::Date if ty == valuetype::Field::Real => Value::Number(js.number(&x)),
                        Shape::Date if ty == valuetype::Field::String => Value::String(js.text(&x)),
                        _ => x.clone(),
                    }),
                    _ => x,
                };
                let told = ctx.with_reentry(|| crate::qt_values::write(&js.engine(), &now, name, &x));
                let Some(new) = told.or_else(|| valuetype::set(&now, name, &x)) else {
                    let from = ctx.with_reentry(|| crate::coerce::describe(&js.engine(), &x, false));
                    let e = Error::new(format!("Cannot assign {from} to {}", crate::coerce::field_name(&now, name)));
                    // The property has lost its binding by then, as with a wrong value for all of it.
                    if let Some((o, slot)) = b.origin() {
                        ctx.with_reentry(|| o.unbind(slot, None))
                    }
                    return Err(js.throw(ctx, &e));
                };
                b.value.replace(new.clone());
                let Some((o, slot)) = b.origin() else { return Ok(true) };
                ctx.with_reentry(|| o.assign(slot, new)).map(|()| true).map_err(|e| js.throw(ctx, &e))
            }
            Kind::Type => {
                // `Layout.fillWidth = true` for the object the code belongs to.
                let Some(t) = js.0.types.get(handle) else { return Ok(false) };
                let v = js.from_js(ctx, value);
                // Without such a property a write is lost, as Qt has it outside of strict code.
                let TypeValue::Type { ty, on } = &*t else { return Ok(true) };
                let (Some(class), Some(on)) = (ty.class.attached, on.upgrade()) else { return Ok(true) };
                let r = ctx.with_reentry(|| {
                    let a = on.attached(class);
                    match a.member(name) {
                        Some(Member::Prop(slot)) => js.assign(&a, slot, v),
                        _ => return Ok(true),
                    }
                    .map(|()| true)
                });
                r.map_err(|e| js.throw(ctx, &e))
            }
            // Lost outside of strict code, as with any function.
            Kind::Function => Ok(name == known::NAME || name == known::LENGTH),
            Kind::List if name == known::LENGTH => {
                let Some(l) = js.0.lists.get(handle) else { return Ok(false) };
                let Some(len) = js.to_length(ctx, value)? else {
                    return Err(js.throw(ctx, &Error::new("RangeError: Invalid list length.")));
                };
                let ends = ends_of(&l);
                if let Some((o, _)) = &ends {
                    ctx.with_reentry(|| renew(&l, o));
                }
                let now = list_len(ctx, &l);
                let why = || format!("Cannot make a QML list of {now} items {len} long");
                if let Some((o, ends)) = ends {
                    let Ends::Open { take, .. } = ends else { return Err(ctx.type_error(&refusal(&o, &l, ends))) };
                    if len > now {
                        return Err(ctx.type_error(&why()));
                    }
                    ctx.with_reentry(|| {
                        let mut going = l.to_vec().split_off(len);
                        // Qt clears a list from its start, and cuts it from its end.
                        if len > 0 {
                            going.reverse();
                        }
                        going.iter().for_each(|i| take(&o, i));
                        renew(&l, &o);
                    });
                    return Ok(true);
                }
                if len > now {
                    js.warn_here(ctx, &js.engine(), Error::new(why()));
                }
                ctx.with_reentry(|| edit_list(&l, &[], |v| v.drain(len.min(v.len())..).collect()));
                Ok(true)
            }
            Kind::Seq if name == known::LENGTH => {
                let Some(s) = js.0.seqs.get(handle) else { return Ok(false) };
                let Some(len) = js.to_length(ctx, value)? else {
                    js.warn_here(ctx, &js.engine(), Error::new("Index out of range during length set"));
                    return Ok(true);
                };
                let r = ctx.with_reentry(|| s.resize(len));
                r.map(|()| true).map_err(|e| js.throw(ctx, &e))
            }
            // Lost.
            Kind::Seq => Ok(true),
            Kind::List | Kind::Binding => Ok(false),
        }
    }

    fn get_index<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, index: u32) -> Js2<'a, Option<Val<'a>>> {
        if !matches!(self.kind, Kind::List | Kind::Seq) {
            return Ok(None);
        }
        let js = self.js(ctx)?;
        if self.kind == Kind::Seq {
            let Some(s) = js.0.seqs.get(handle) else { return Ok(None) };
            let item = ctx.with_reentry(|| s.now().get(index as usize).cloned());
            return Ok(item.map(|v| js.to_js(ctx, &v)));
        }
        let Some(l) = js.0.lists.get(handle) else { return Ok(None) };
        let at = index as usize;
        let (item, is_quiet) = quietly(|| if l.is_late() { ctx.with_reentry(|| l.get(at)) } else { l.get(at) });
        if is_quiet {
            ctx.keep_scope_values(false);
        }
        Ok(item.map(|o| js.wrap_object(ctx, &o)))
    }

    fn set_index<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, index: u32, value: Val<'a>) -> Js2<'a, bool> {
        // Lost, as a field it hasn't.
        if self.kind == Kind::Value {
            return Ok(true);
        }
        if !matches!(self.kind, Kind::List | Kind::Seq) {
            return Ok(false);
        }
        let js = self.js(ctx)?;
        if self.kind == Kind::Seq {
            let (Some(s), v) = (js.0.seqs.get(handle), js.from_js(ctx, value)) else { return Ok(false) };
            let r = ctx.with_reentry(|| s.put(&js.engine(), index as usize, v));
            return r.map(|()| true).map_err(|e| js.throw(ctx, &e));
        }
        let Some(l) = js.0.lists.get(handle) else { return Ok(false) };
        let ends = ends_of(&l);
        if let Some((owner, _)) = &ends {
            ctx.with_reentry(|| renew(&l, owner));
        }
        // Without effect, and Qt goes on too.
        if let Some((owner, ends)) = &ends
            && (index as usize != list_len(ctx, &l) || matches!(ends, Ends::Fixed))
        {
            js.warn_here(ctx, &js.engine(), Error::new(refusal(owner, &l, ends)));
            return Ok(true);
        }
        let o = match js.from_js(ctx, value) {
            Value::Object(o) => o,
            Value::Null if let Some(owner) = takes_null(&l) => Obj::nothing(owner.engine()),
            Value::Undefined if ends.is_none() => return Err(ctx.type_error("Cannot insert undefined into a QML list")),
            v => {
                js.warn_here(ctx, &js.engine(), Error::new(format!("Cannot insert {v} into a QML list")));
                return Ok(true);
            }
        };
        ctx.with_reentry(|| {
            if let Some(owner) = l.owner()
                && !fits(&owner, l.slot(), &o, index as usize >= l.len())
            {
                return;
            }
            if let Some((owner, Ends::Open { add, .. })) = ends {
                add(&owner, &o);
                renew(&l, &owner);
                return;
            }
            l.may_repeat();
            edit_list(&l, from_ref(&o), |v| match v.get_mut(index as usize) {
                Some(at) => Some(std::mem::replace(at, o.clone())).into_iter().collect(),
                None => {
                    v.push(o.clone());
                    Items::new()
                }
            });
        });
        Ok(true)
    }

    fn has<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey) -> Js2<'a, bool> {
        let js = self.js(ctx)?;
        let name = js.atom(ctx, key);
        Ok(match self.kind {
            Kind::Object => {
                Self::object(&js, handle).is_some_and(|o| o.ty().any_member(name).is_some() || o.added(name).is_some())
            }
            Kind::Value => js.0.values.get(handle).is_some_and(|b| valuetype::get(&b.value.borrow(), name).is_some()),
            Kind::List => {
                name == known::LENGTH
                    || name
                        .str()
                        .parse::<usize>()
                        .is_ok_and(|i| js.0.lists.get(handle).is_some_and(|l| i < list_len(ctx, &l)))
            }
            Kind::Seq => {
                name == known::LENGTH
                    || name
                        .str()
                        .parse::<usize>()
                        .is_ok_and(|i| ctx.with_reentry(|| js.0.seqs.get(handle).is_some_and(|s| i < s.now().len())))
            }
            // As in Qt, which finds the names of an enum only when they are read.
            Kind::Type if js.0.types.get(handle).is_some_and(|t| t.enum_values().is_some()) => false,
            Kind::Type | Kind::Function => self.get(ctx, handle, key)?.is_some(),
            Kind::Binding => false,
        })
    }

    fn own_keys<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64) -> Js2<'a, Vec<PropKey>> {
        let js = self.js(ctx)?;
        let names: Vec<Rc<str>> = match self.kind {
            Kind::Object => return Ok(Self::object(&js, handle).map(|o| js.object_keys(ctx, &o)).unwrap_or_default()),
            Kind::Value => {
                js.0.values
                    .get(handle)
                    .map(|b| valuetype::fields(&b.value.borrow()).iter().map(|a| a.str().into()).collect())
                    .unwrap_or_default()
            }
            Kind::List => {
                let len = js.0.lists.get(handle).map_or(0, |l| list_len(ctx, &l));
                (0..len).map(|i| Rc::from(i.to_string())).collect()
            }
            Kind::Seq => {
                let s = js.0.seqs.get(handle);
                let len = ctx.with_reentry(|| s.map_or(0, |s| s.now().len()));
                (0..len).map(|i| Rc::from(i.to_string())).collect()
            }
            Kind::Type => {
                let attached = js.0.types.get(handle).and_then(|t| t.attached());
                return Ok(attached.map(|a| js.object_keys(ctx, &a)).unwrap_or_default());
            }
            Kind::Function | Kind::Binding => Vec::new(),
        };
        Ok(names.iter().map(|n| ctx.prop_key(n)).collect())
    }

    fn has_own(&self, ctx: &mut HostCtx<'_>, handle: u64) {
        let Some(js) = self.js.upgrade().map(Js) else { return };
        match self.kind {
            Kind::Object => {
                if let Some(o) = Self::object(&js, handle) {
                    ctx.with_reentry(|| o.keep_own(None));
                }
            }
            Kind::Function => {
                let Some(o) = js.0.functions.get(handle).and_then(|f| f.obj) else { return };
                ctx.with_reentry(|| o.keep_own(Some(handle)));
            }
            _ => {}
        }
    }

    fn hidden_keys(&self) -> &'static [&'static str] {
        if matches!(self.kind, Kind::Seq | Kind::List) { &["length"] } else { &[] }
    }

    fn methods(&self) -> &'static [&'static str] {
        match self.kind {
            Kind::Object => &["toString", "destroy"],
            Kind::Value => crate::value_methods::METHODS,
            Kind::Type => &["toString"],
            Kind::Function => &["connect", "disconnect"],
            Kind::Seq => &["shift", "unshift", "push", "pop", "splice", "valueOf"],
            Kind::List => &["push", "pop"],
            Kind::Binding => &[],
        }
    }

    fn delete<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey) -> Js2<'a, bool> {
        let js = self.js(ctx)?;
        let name = js.atom(ctx, key);
        if self.kind == Kind::Object
            && let Some(o) = Self::object(&js, handle)
            && ctx.with_reentry(|| o.remove_added(name))
        {
            return Ok(true);
        }
        let index = name.str().parse::<usize>().ok().filter(|_| self.kind == Kind::Seq);
        match index.and_then(|i| Some((i, js.0.seqs.get(handle)?))) {
            Some((i, s)) => ctx.with_reentry(|| s.clear(i)).map(|()| true).map_err(|e| js.throw(ctx, &e)),
            None => Ok(!self.has(ctx, handle, key)?),
        }
    }

    fn edit<'a>(
        &self,
        ctx: &mut HostCtx<'a>,
        handle: u64,
        at_end: bool,
        new: &[Val<'a>],
    ) -> Js2<'a, Option<Vec<Val<'a>>>> {
        let js = self.js(ctx)?;
        let Some(l) = js.0.lists.get(handle).filter(|_| self.kind == Kind::List) else { return Ok(None) };
        let fit = fitting(&js, ctx, &l, &ends_of(&l), at_end, new)?;
        Ok((!new.is_empty()).then(|| fit.into_iter().map(|(v, _)| v).collect()))
    }

    fn call_method<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey, args: Args<'a>) -> Js2<'a, Val<'a>> {
        let js = self.js(ctx)?;
        let name = js.atom(ctx, key);
        match self.kind {
            Kind::Object => {
                let Some(o) = Self::object(&js, handle) else {
                    return Err(
                        ctx.type_error(&format!("Property '{name}' of object TypeError: Type error is not a function"))
                    );
                };
                call_own(ctx, &o, name, args)
            }
            Kind::Value => {
                let Some(b) = js.0.values.get(handle) else { return Ok(Val::undefined()) };
                let a: Vec<_> = (0..args.len()).map(|i| js.from_js(ctx, args.get(i))).collect();
                let mut write = None;
                let result =
                    ctx.with_reentry(|| crate::value_methods::call(&js.engine(), &b.now(), name.str(), &a, &mut write));
                if let Some(new) = write {
                    b.value.replace(new.clone());
                    if let Some((o, slot)) = b.origin() {
                        ctx.with_reentry(|| o.assign(slot, new)).map_err(|e| js.throw(ctx, &e))?;
                    }
                }
                let result = result.map_err(|e| js.throw(ctx, &e))?;
                result.map(|v| js.to_js(ctx, &v)).ok_or_else(|| ctx.string(&format!("Invalid call to {name}")))
            }
            Kind::Type => {
                let text = js.0.types.get(handle).map(|t| Value::Type(t).to_string()).unwrap_or_default();
                Ok(ctx.string(&text))
            }
            Kind::Function => connection(&js, ctx, handle, name.str().starts_with('c'), args),
            Kind::Seq => {
                let Some(s) = js.0.seqs.get(handle) else { return Ok(Val::undefined()) };
                let a: Vec<_> = (0..args.len()).map(|i| js.from_js(ctx, args.get(i))).collect();
                let made = ctx.with_reentry(|| s.call(&js.engine(), name.str(), a));
                made.map(|v| js.to_js(ctx, &v)).map_err(|e| js.throw(ctx, &e))
            }
            // An array's own would make it as long as it should be by now, and one that is in it already goes last.
            Kind::List => {
                let Some(l) = js.0.lists.get(handle) else { return Ok(Val::undefined()) };
                let ends = ends_of(&l);
                if name == known::POP {
                    return pop_listed(&js, ctx, &l, ends);
                }
                let all: smallvec::SmallVec<[_; 2]> = (0..args.len()).map(|i| args.get(i)).collect();
                let fit = fitting(&js, ctx, &l, &ends, true, &all)?;
                let (before, whole) = (list_len(ctx, &l), fit.len() == all.len());
                ctx.with_reentry(|| {
                    for (_, o) in fit {
                        let Some(o) = o.or_else(|| takes_null(&l).map(|o| Obj::nothing(o.engine()))) else { continue };
                        match &ends {
                            Some((owner, Ends::Open { add, .. })) => add(owner, &o),
                            _ => {
                                l.may_repeat();
                                edit_list(&l, from_ref(&o), |v| {
                                    v.push(o.clone());
                                    Items::new()
                                });
                            }
                        }
                    }
                    if let Some((owner, _)) = &ends {
                        renew(&l, owner);
                    }
                });
                let now = list_len(ctx, &l);
                if let Some((o, _)) = ends
                    && whole
                    && now < before + all.len()
                {
                    ctx.with_reentry(|| o.warn("List didn't append all objects"));
                }
                Ok(Val::num(now as f64))
            }
            Kind::Binding => Ok(Val::undefined()),
        }
    }

    fn callable(&self) -> bool {
        self.kind == Kind::Function
    }

    fn call_target<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, this: Val<'a>) -> Js2<'a, Option<CallTarget<'a>>> {
        let js = self.js(ctx)?;
        // `call` knows what is left to run of one that ended.
        let Some(Method { obj: Some(o), member: Member::Method(i), free, .. }) = js.0.functions.get(handle) else {
            ctx.keep_always();
            return Ok(None);
        };
        let MethodInfo::Qml { func, doc, .. } = o.ty().methods[i as usize] else {
            ctx.keep_always();
            return Ok(None);
        };
        if o.is_destroyed() {
            return Ok(None);
        }
        let doc = &o.ty().docs[doc as usize];
        let f = doc.function(func);
        // The first call of a typed function looks the types up.
        let types = if f.typed() { doc.known_signature(func).and_then(|s| s.fits) } else { Some(Types::default()) };
        let Some(types) = types else { return Ok(None) };
        let Some(scope) = o.scope_in(doc, f.component) else { return Ok(None) };
        let Some(code) = doc.inner_code().get() else { return Ok(None) };
        // Profiling needs one visit here for every method invocation.
        #[cfg(feature = "profile-qml")]
        ctx.keep_scope_values(false);
        #[cfg(not(feature = "profile-qml"))]
        ctx.keep_call_target();
        let this = if free { js.wrap_object(ctx, &o) } else { this };
        let function = ctx.cached_function(&code.set, func as usize, scope.handle())?;
        #[cfg(feature = "profile-qml")]
        {
            let count = &doc.counts(func).vm;
            count.set(count.get() + 1);
        }
        Ok(Some(CallTarget { function, this, types }))
    }

    fn convert<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, param: Option<usize>, v: Val<'a>) -> Js2<'a, Val<'a>> {
        let js = self.js(ctx)?;
        let ty = {
            let all = js.0.functions.all.borrow();
            let Some(Some(Method { ty, member: Member::Method(i), .. })) = all.get(handle as usize) else {
                return Ok(v);
            };
            let MethodInfo::Qml { func, doc, .. } = ty.methods[*i as usize] else { return Ok(v) };
            let signature = ty.docs[doc as usize].known_signature(func);
            let to = signature.and_then(|s| param.map_or(s.returns.as_ref(), |i| s.params.get(i)?.as_ref()));
            if (param.is_some() || signature.is_some_and(|s| !s.is_void())) && js.fits_as_is(ctx, &v, to) {
                // Until the object ends, if it is one.
                if let Some((class, h)) = ctx.as_host_object(v)
                    && class == js.classes().object
                    && let Some(Some(Some(o))) = js.0.objects.all.borrow().get(h as usize)
                {
                    o.is_known_to_vm().set(true);
                    ctx.keep_always();
                } else {
                    ctx.keep_scope_values(true);
                }
                return Ok(v);
            }
            (ty.clone(), func, doc)
        };
        let (doc, func) = (&ty.0.docs[ty.2 as usize], ty.1);
        let e = doc.engine().map_err(|e| js.throw(ctx, &e))?;
        match param {
            Some(param) => js.argument(ctx, &e, doc, func, param, v),
            None => js.typed_result(ctx, &e, doc, func, v),
        }
    }

    fn call<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, args: Args<'a>) -> Js2<'a, Val<'a>> {
        let js = self.js(ctx)?;
        let callee = js.callee(handle);
        if let Callee::Signal(o, i) = &callee {
            return js.raise_signal(ctx, o, *i, args);
        }
        if let Callee::Native(o, f) = callee {
            // Each is made where it goes: to move a `Value` costs more than all that is done with a number here.
            let mut few: [Value; 6] = Default::default();
            let many: Vec<Value>;
            let these = if let Some(few) = few.get_mut(..args.len()) {
                for (i, to) in few.iter_mut().enumerate() {
                    let v = args.get(i);
                    match v.as_f64() {
                        Some(n) => *to = Value::Number(n),
                        None => *to = js.convert_js(ctx, v),
                    }
                }
                few
            } else {
                many = (0..args.len()).map(|i| js.from_js(ctx, args.get(i))).collect();
                &many[..]
            };
            if o.is_alone() {
                ctx.keep_names();
            }
            return match ctx.with_reentry(|| f(&o, these)) {
                // What draws gives the object it is called on.
                Ok(Value::Object(x)) if x == o && js.is_wrapper(ctx, &o, args.this()) => Ok(args.this()),
                Ok(v) => Ok(js.to_js(ctx, &v)),
                Err(e) => Err(js.throw(ctx, &e)),
            };
        }
        let Some(Method { obj, ty, member: m, free, .. }) = js.0.functions.get(handle) else {
            return Ok(Val::undefined());
        };
        let obj = obj.filter(|o| !o.is_destroyed());
        let this = if free { js.to_js(ctx, &Value::object(obj.clone())) } else { args.this() };
        let Some(o) = obj else {
            // A document's function still runs, with nothing of its object in reach. Others do nothing.
            if let Member::Method(i) = m
                && let MethodInfo::Qml { func, doc, .. } = ty.methods[i as usize]
                && let doc = &ty.docs[doc as usize]
                && js.load(ctx, doc).is_ok()
                && let Some(code) = doc.inner_code().get()
            {
                let these: smallvec::SmallVec<[Val<'a>; 4]> = (0..args.len()).map(|i| args.get(i)).collect();
                return ctx.call_function(&code.set, func as usize, GONE, this, &these);
            }
            return Ok(Val::undefined());
        };
        // A document's own function needs no conversion of what goes in and out.
        if let Member::Method(i) = m
            && let MethodInfo::Qml { func, doc, .. } = o.ty().methods[i as usize]
        {
            let doc = &o.ty().docs[doc as usize];
            let f = doc.function(func);
            if let Some(scope) = o.scope_in(doc, f.component) {
                if !f.typed() {
                    let these: smallvec::SmallVec<[Val<'a>; 4]> = (0..args.len()).map(|i| args.get(i)).collect();
                    if ctx.can_suspend() {
                        return js.run_waiting(ctx, o.engine(), &scope, func, this, &these);
                    }
                    return js.run_loaded(ctx, &scope, func, this, &these).0;
                }
                let signature = ctx.with_reentry(|| doc.signature(o.engine(), func));
                if let Some(params) = signature.ok().map(|s| &s.params).filter(|p| p.len() <= args.len()) {
                    // One after the other and without what is too many, as later calls do it in the VM.
                    let mut these = smallvec::SmallVec::<[Val<'a>; 4]>::new();
                    for (i, ty) in params.iter().enumerate() {
                        let v = args.get(i);
                        let fits = js.fits_as_is(ctx, &v, ty.as_ref());
                        these.push(if fits { v } else { js.argument(ctx, o.engine(), doc, func, i, v)? })
                    }
                    return js.run_typed(ctx, o.engine(), &scope, func, this, &these).0;
                }
                let these: smallvec::SmallVec<[Value; 4]> =
                    (0..args.len()).map(|i| js.passed_from_js(ctx, args.get(i))).collect();
                return js.run(ctx, o.engine(), &scope, func, this, &these).0;
            }
        }
        // A deferred JS call must retain the original wrappers. Converting a sequence
        // to a native array here would detach it from its property before dispatch.
        let deferred = matches!(m, Member::Method(i) if o.is_class(&crate::builtin::QT) && o.ty().methods[i as usize].name().str() == "callLater");
        let mut args: smallvec::SmallVec<[Value; 4]> = (0..args.len())
            .map(|i| {
                let v = args.get(i);
                if deferred && i > 0 && ctx.as_host_object(v).is_some() {
                    js.keep(ctx, v).map_or(Value::Undefined, Value::Js)
                } else {
                    js.from_js(ctx, v)
                }
            })
            .collect();
        let e = o.engine().clone();
        let r = ctx.with_reentry(|| match m {
            Member::Method(i) => e.call_method(&o, i, &args),
            Member::Signal(i) => emit(&o, SigId::signal(i as usize), &mut args),
            Member::Prop(s) | Member::Changed(s) => emit(&o, SigId::changed(s), &mut args),
        });
        match r {
            Ok(v) => Ok(js.to_js(ctx, &v)),
            Err(e) => Err(js.throw(ctx, &e)),
        }
    }

    fn finalize(&self, handle: u64) {
        let Some(js) = self.js.upgrade() else { return };
        match self.kind {
            Kind::Object => {
                if let Some(o) = js.objects.remove(handle).flatten()
                    && u64::from(o.js_handle().get()) == handle + 1
                {
                    o.js_handle().set(0);
                    // The wrapper may be the last owner. Keep it alive for destruction hooks,
                    // but a new wrapper or parent can claim the object before the next turn.
                    if o.is_script_owned() && !o.is_destroyed() {
                        o.engine().clone().later(move || {
                            if o.is_script_owned() && o.js_handle().get() == 0 && !o.is_destroyed() {
                                o.destroy();
                            }
                        });
                    }
                }
            }
            Kind::Value => drop(js.values.remove(handle)),
            Kind::List => drop(js.lists.remove(handle)),
            Kind::Seq => drop(js.seqs.remove(handle)),
            Kind::Type => drop(js.types.remove(handle)),
            Kind::Binding => drop(js.bindings.remove(handle)),
            Kind::Function => {
                let Some(Method { id, member, free, .. }) = js.functions.remove(handle) else { return };
                if let Entry::Occupied(mut e) = js.functions_of.borrow_mut().entry(id) {
                    e.get_mut().retain(|h| *h != handle);
                    if e.get().is_empty() {
                        e.remove();
                    }
                }
                if let Entry::Occupied(e) = js.function_ids.borrow_mut().entry((id, member, free))
                    && *e.get() == handle
                {
                    e.remove();
                }
            }
        }
    }
}

/// Emits with the arguments converted to the types the signal declares.
pub(crate) fn emit(o: &Obj, s: SigId, args: &mut [Value]) -> Result<Value, Error> {
    let declared: &[_] = if s.slot().is_some() { &[] } else { &o.ty().signals[s.index()].params };
    let is_short = args.len() < declared.len();
    for (i, (_, ty)) in declared.iter().enumerate() {
        let Some(ty) = ty else { continue };
        if is_short {
            return Err(Error::new("Insufficient arguments"));
        }
        if !crate::signature::is_told_as_it_is(ty, &args[i]) {
            args[i] = crate::signature::told(o.engine(), i, ty, &args[i]);
        }
    }
    o.emit(s, args);
    Ok(Value::Undefined)
}

fn ends_of(l: &ObjList) -> Option<(Obj, &'static Ends)> {
    let o = l.owner()?;
    let ends = o.ends(l.slot())?;
    Some((o, ends))
}

fn refusal(o: &Obj, l: &ObjList, ends: &Ends) -> String {
    let how = if matches!(ends, Ends::Fixed) { "only be read" } else { "only be added to and cut at its end" };
    format!("'{}' of {o} can {how}", o.ty().props[l.slot()].name)
}

/// Which of `new` may go into a list, each with its object unless it is `null`. Throws when the list can't be changed there.
fn fitting<'a>(
    js: &Js,
    ctx: &mut HostCtx<'a>,
    l: &ObjList,
    ends: &Option<(Obj, &'static Ends)>,
    at_end: bool,
    new: &[Val<'a>],
) -> Js2<'a, smallvec::SmallVec<[(Val<'a>, Option<Obj>); 1]>> {
    if let Some((o, ends)) = ends {
        if !l.is_of_owner() {
            ctx.with_reentry(|| renew(l, o));
        }
        let nothing = at_end && new.is_empty() && list_len(ctx, l) == 0;
        if !nothing && !(at_end && matches!(ends, Ends::Open { .. })) {
            return Err(ctx.type_error(&refusal(o, l, ends)));
        }
    }
    let mut fit = smallvec::SmallVec::new();
    let owner = if new.is_empty() { None } else { l.owner() };
    for v in new {
        match js.from_js(ctx, *v) {
            Value::Object(i) => {
                let is_fit =
                    |o: &Obj| is_accepted(o, l.slot(), &i) || ctx.with_reentry(|| fits(o, l.slot(), &i, at_end));
                if owner.as_ref().is_none_or(is_fit) {
                    fit.push((*v, Some(i)));
                }
            }
            // Left out, and Qt goes on too.
            Value::Null if ends.is_some() => {}
            Value::Null if takes_null(l).is_some() => fit.push((*v, None)),
            Value::Null => js.warn_here(ctx, &js.engine(), Error::new("Cannot insert null into a QML list")),
            v => return Err(ctx.type_error(&format!("Cannot insert {v} into a QML list"))),
        }
    }
    if let Some((o, _)) = ends
        && fit.len() < new.len()
    {
        ctx.with_reentry(|| o.warn("List didn't append all objects"));
    }
    Ok(fit)
}

/// An array's own asks three times how long the list is, and cutting it goes through all that is in it.
fn pop_listed<'a>(js: &Js, ctx: &mut HostCtx<'a>, l: &ObjList, ends: Option<(Obj, &'static Ends)>) -> Js2<'a, Val<'a>> {
    let ready = if ends.is_none() || l.is_of_owner() { l.ready_last() } else { None };
    let last = ready.unwrap_or_else(|| {
        ctx.with_reentry(|| {
            if let Some((o, _)) = &ends {
                renew(l, o);
            }
            l.get(l.len().checked_sub(1)?)
        })
    });
    let Some(last) = last else { return Ok(Val::undefined()) };
    // Before it goes, as that may end it.
    let given = js.to_js(ctx, &Value::Object(last.clone()));
    match ends {
        Some((o, Ends::Open { take, .. })) => ctx.with_reentry(|| {
            take(&o, &last);
            renew(l, &o);
        }),
        Some((o, ends)) => return Err(ctx.type_error(&refusal(&o, l, ends))),
        None => ctx.with_reentry(|| edit_list(l, &[], |v| v.pop().into_iter().collect())),
    }
    Ok(given)
}

/// What `f` gives, and whether it did so without running any code.
#[inline]
fn quietly<R>(f: impl FnOnce() -> R) -> (R, bool) {
    let before = crate::engine::runs();
    let r = f();
    (r, crate::engine::runs() == before)
}

fn list_len(ctx: &mut HostCtx<'_>, l: &ObjList) -> usize {
    l.ready_len().unwrap_or_else(|| ctx.with_reentry(|| l.len()))
}

/// A list that is put together when it is read shows what became of it.
fn renew(l: &ObjList, o: &Obj) {
    if l.is_of_owner() {
        return;
    }
    if let Value::List(now) = o.engine().untracked(|| o.get(l.slot()))
        && !now.same(l)
    {
        l.edit(|all| *all = now.to_vec().into());
    }
}

/// The owner of a list property of a document: only such a list may hold `null`.
fn takes_null(l: &ObjList) -> Option<Obj> {
    l.owner().filter(|o| matches!(o.ty().props[l.slot()].ty, PropTy::ListOf(_)))
}

fn is_accepted(owner: &Obj, slot: Slot, o: &Obj) -> bool {
    let info = owner.ty().props.get(slot);
    o.is_destroyed() || info.is_none_or(|p| crate::object::accepts_item(&p.ty, o))
}

/// Whether an object may be in a list property, and tells of one that may not.
fn fits(owner: &Obj, slot: Slot, o: &Obj, at_end: bool) -> bool {
    if is_accepted(owner, slot, o) {
        return true;
    }
    let info = &owner.ty().props[slot];
    let of = crate::coerce::item_name(owner.engine(), &info.ty);
    let how = if at_end { ("append", "to") } else { ("insert", "into") };
    owner.engine().warn(&Error::new(format!("Cannot {} {o} {} a QML list of {of}*", how.0, how.1)));
    false
}

/// `f` gives what it takes out.
fn edit_list(l: &ObjList, came: &[Obj], f: impl FnOnce(&mut Items) -> Items) {
    let Some(o) = l.owner() else { return drop(l.edit(f)) };
    let _gone = o.hold_listed(l.slot(), came, || l.edit(f));
    o.list_changed(l.slot());
}

/// `signal.connect(f)`, `signal.connect(object, f)`, and the same with `disconnect`.
fn connection<'a>(js: &Js, ctx: &mut HostCtx<'a>, handle: u64, on: bool, args: Args<'a>) -> Js2<'a, Val<'a>> {
    let Some(Method { obj, member: m, .. }) = js.0.functions.get(handle) else { return Ok(Val::undefined()) };
    let signal = match m {
        Member::Signal(i) => SigId::signal(i as usize),
        Member::Prop(s) | Member::Changed(s) => SigId::changed(s),
        Member::Method(_) => return Err(ctx.type_error("Function.prototype.connect: this object is not a signal")),
    };
    let verb = if on { "connect" } else { "disconnect" };
    let (this, f) = if args.len() > 1 {
        let this = js.from_js(ctx, args.get(0));
        let f = args.get(1);
        // A method by its name.
        let f = match ctx.text(f).map(|s| s.into_owned()) {
            Some(name) => ctx.get(args.get(0), &name)?,
            None => f,
        };
        (this, f)
    } else {
        (Value::Undefined, args.get(0))
    };
    if ctx.type_of(f) != "function" {
        return Err(ctx.error(&format!("Function.prototype.{verb}: target is not a function")));
    }
    let (f, Some(o)) = (js.from_js(ctx, f), obj) else { return Ok(Val::undefined()) };
    ctx.with_reentry(|| {
        if on {
            o.connect(signal, Handler::Js { f, this });
        } else {
            o.disconnect_where(|s, _, h| {
                s == signal
                    && matches!((h, &f), (Handler::Js { f: a, this: t }, Value::Js(b))
                        if matches!(a, Value::Js(a) if a == b) && t.same(&this))
            });
        }
    });
    Ok(Val::undefined())
}

fn member_name(ty: &Type, m: Member) -> String {
    match m {
        Member::Prop(s) => ty.props[s].name.to_string(),
        Member::Changed(s) => ty.change_name(s),
        Member::Signal(i) => ty.signals[i as usize].name.to_string(),
        Member::Method(i) => ty.methods[i as usize].name().to_string(),
    }
}

/// All properties, then change signals, signals and methods, class by class.
fn type_keys(ty: &Type) -> Vec<Rc<str>> {
    let mut seen = rustc_hash::FxHashSet::default();
    let mut out = Vec::new();
    let hidden = |n: &str| ty.hides(Atom::new(n));
    let mut add = |n: Rc<str>| {
        if hidden(n.strip_suffix("Changed").unwrap_or(&n)) {
            return;
        }
        if seen.insert(n.clone()) {
            out.push(n);
        }
    };
    let row = &crate::models::list_model::LIST_ROW;
    if ty.is_class(row) {
        ty.props.iter().skip(row.slot_count()).for_each(|p| add(p.name.str().into()));
        return out;
    }
    let named = ty.class.added_name().map(|s| ty.props[s].name.str());
    named.iter().for_each(|n| add((*n).into()));
    let mut levels: Vec<&Type> = std::iter::successors(Some(ty), |t| t.base.as_deref()).collect();
    levels.reverse();
    // The aliases of a document come after its other properties.
    let own = |t: &Type, from: usize| {
        let (aliases, others): (Vec<Slot>, Vec<Slot>) =
            (from..t.props.len()).partition(|s| t.props[*s].has(flag::ALIAS));
        others.into_iter().chain(aliases)
    };
    let mut props = 0;
    for t in &levels {
        own(t, props).for_each(|s| add(t.props[s].name.str().into()));
        props = t.props.len();
    }
    let (mut props, mut signals, mut methods) = (0, 0, 0);
    if named.is_some() {
        add("objectNameChanged".into())
    }
    for t in levels {
        let tells =
            |p: &crate::types::PropInfo| !p.has(flag::CONSTANT) || matches!(p.default, crate::types::Def::Declared);
        for slot in own(t, props).filter(|s| tells(&t.props[*s])) {
            add(Rc::from(t.change_name(slot)));
        }
        t.signals.iter().skip(signals).for_each(|s| add(s.name.str().into()));
        t.methods.iter().skip(methods).for_each(|m| add(m.name().str().into()));
        (props, signals, methods) = (t.props.len(), t.signals.len(), t.methods.len());
    }
    out
}

/// The handle of no scope.
const GONE: u64 = u64::MAX;

/// Free names of documents' code.
struct Names(WeakEngine);

/// What a free name is looked up in.
enum Reach {
    Scope(Engine, Rc<Scope>),
    /// The component is gone: its ids are null, and globals stay.
    Null,
    Global(Value),
}

impl Names {
    #[inline(always)]
    fn scope<'a>(&self, ctx: &mut HostCtx<'a>, unit: u32, handle: u64, slot: u32, reading: bool) -> Js2<'a, Reach> {
        let Some(engine) = self.0.upgrade() else { return Err(ctx.type_error("The engine is gone")) };
        if let Some(s) = engine.scope(handle) {
            return Ok(Reach::Scope(engine, s));
        }
        // A callback can outlive its component. The component's own ids are null then, as are scripts, but what the
        // document imports is still there.
        let js = engine.js();
        let doc = js.0.loaded.borrow().get(unit as usize).and_then(WeakDoc::upgrade);
        let name = doc.as_ref().map(|d| d.free_atom(slot).to_string()).unwrap_or_default();
        if !reading {
            return Err(js.throw(ctx, &Error::new(format!("Invalid write to global property \"{name}\""))));
        }
        if let Some(doc) = &doc {
            if doc.is_own_id(slot) || doc.script(&name).is_some() {
                return Ok(Reach::Null);
            }
            if name.starts_with(char::is_uppercase)
                && let Some(t) = doc.type_ref(&name)
            {
                let v = ctx.with_reentry(|| engine.type_value_on(doc, WeakObj::default(), &t));
                return v.map(Reach::Global).map_err(|e| js.throw(ctx, &e));
            }
        }
        if let Some(v) = ctx.with_reentry(|| engine.global(&name)) {
            return Ok(Reach::Global(v));
        }
        Err(js.throw(ctx, &Error::new(format!("ReferenceError: {name} is not defined"))))
    }
}

impl ScopeHost for Names {
    fn frames(&self) -> Vec<HostFrame> {
        self.0.upgrade().map(|e| e.js().frames()).unwrap_or_default()
    }

    fn scope_get<'a>(&self, ctx: &mut HostCtx<'a>, unit: u32, scope: u64, slot: u32, called: bool) -> Js2<'a, Val<'a>> {
        let (engine, s) = match self.scope(ctx, unit, scope, slot, true)? {
            Reach::Scope(e, s) => (e, s),
            Reach::Global(v) => return Ok(self.0.upgrade().map_or_else(Val::null, |e| e.js().to_js(ctx, &v))),
            Reach::Null => return Ok(Val::null()),
        };
        let js = engine.js();
        // A function in a property is called on the object that has it.
        let on_owner = |ctx: &mut HostCtx<'a>, o: &Obj, v: Val<'a>| {
            if called {
                let on = js.wrap_object(ctx, o);
                ctx.call_on(on);
            }
            v
        };
        // Same-component ids cannot be shadowed by a delegate in an intervening context.
        match s.ctx.doc().found(slot) {
            Found::Scope(Member::Prop(p)) => {
                if let Some(o) = s.obj.upgrade()
                    && let Some(v) = js.ready(ctx, &o, p)
                {
                    return Ok(on_owner(ctx, &o, v));
                }
            }
            Found::Root { out: 0, member: Member::Prop(p) } => {
                if let Some(o) = s.ctx.root()
                    && let Some(v) = js.ready(ctx, &o, p)
                {
                    return Ok(on_owner(ctx, &o, v));
                }
            }
            // A type made from the document's may declare a method again.
            Found::Scope(m) => {
                if let Some(o) = s.obj.upgrade().filter(|o| o.ty().shadowed.is_empty()) {
                    ctx.keep_always();
                    return Ok(js.function_object(ctx, &o, m, called));
                }
            }
            Found::Root { out: 0, member } => {
                if let Some(o) = s.ctx.root().filter(|o| o.ty().shadowed.is_empty())
                    && let Some(of) = s.obj.upgrade()
                {
                    of.is_known_to_vm().set(true);
                    ctx.keep_always();
                    return Ok(js.function_object(ctx, &o, member, called));
                }
            }
            Found::Id { out: 0, index } => {
                let Some(o) = s.ctx.id(index) else {
                    ctx.keep_scope_values(true);
                    return Ok(Val::null());
                };
                let v = js.wrap_object(ctx, &o);
                // A closure can outlive the object it was made in.
                if let Some(of) = s.obj.upgrade() {
                    // Until one of both ends.
                    o.is_known_to_vm().set(true);
                    of.is_known_to_vm().set(true);
                    ctx.keep_always();
                } else {
                    ctx.keep_scope_values(true);
                }
                return Ok(v);
            }
            // The first lookup has already initialized this singleton or shared script.
            Found::Constant(v) => {
                ctx.keep_scope_values(true);
                return Ok(js.to_js(ctx, &v));
            }
            Found::Global(v) if !s.ctx.doc().free_atom(slot).is_declared() => {
                ctx.keep_scope_values(true);
                return Ok(js.to_js(ctx, &v));
            }
            Found::Type(t) => {
                if let TypeRef::Type(ty) = &*t
                    && let Some(o) = ty.instance.get()
                {
                    ctx.keep_scope_values(true);
                    return Ok(js.wrap_object(ctx, o));
                }
            }
            Found::Script(url) => {
                if let Some(v) = s.ctx.ready_script(&url) {
                    ctx.keep_scope_values(true);
                    return Ok(js.to_js(ctx, &v));
                }
            }
            _ => {}
        }
        let r = ctx.with_reentry(|| s.get_from(slot, called));
        match r {
            Ok((v, from)) => {
                let from = from.as_ref().map(|(o, s)| (o, *s));
                let v = js.to_js_from(ctx, &v, from);
                Ok(from.map_or(v, |(o, _)| on_owner(ctx, o, v)))
            }
            Err(e) => Err(js.throw(ctx, &e)),
        }
    }

    fn scope_set<'a>(&self, ctx: &mut HostCtx<'a>, unit: u32, scope: u64, slot: u32, value: Val<'a>) -> Js2<'a, ()> {
        let Reach::Scope(engine, s) = self.scope(ctx, unit, scope, slot, false)? else { return Ok(()) };
        let js = engine.js();
        match s.own_property(slot) {
            Some((o, p)) => js.store(ctx, &o, p, value),
            None => {
                let v = js.from_js(ctx, value);
                ctx.with_reentry(|| s.set(slot, v)).map_err(|e| js.throw(ctx, &e))
            }
        }
    }
}
