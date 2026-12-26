//! The bridge to JavaScript: engine values as JavaScript sees them, and calls both ways.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};

use dux_scene::{Point, Rect, Size};
use psychoscript::{
    Args, CompiledFunctions, HostClass, HostClassId, HostCtx, LiveSession, LoadedSet, ProgramOptions, PropKey, Root,
    Runtime, ScopeHost, Val,
};
use rustc_hash::FxHashMap;

use crate::atom::{Atom, known};
use crate::binding::{Binding, Source};
use crate::context::Scope;
use crate::engine::{Engine, WeakEngine};
use crate::error::Error;
use crate::object::{Handler, Obj, WeakObj};
use crate::types::{Member, MethodInfo, PropTy, SigId, Slot, Ty, flag};
use crate::value::{ObjList, TypeValue, Value};
use crate::valuetype;

/// A value in the JavaScript heap, kept alive by whoever holds this.
#[derive(Clone)]
pub struct JsRef(Rc<Held>);

struct Held {
    root: Root,
    js: Weak<Inner>,
}

impl Drop for Held {
    fn drop(&mut self) {
        // Let go of at the next entry: this may run in the middle of one.
        if let Some(js) = self.js.upgrade() {
            js.garbage.borrow_mut().push(self.root);
        }
    }
}

impl PartialEq for JsRef {
    /// Whether both hold the very same object.
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
            || self.0.js.upgrade().is_some_and(|js| {
                Js(js).with(|ctx| {
                    let id = |r: &Self| ctx.get_root(r.0.root).and_then(|v| ctx.object_id(v));
                    id(self).is_some_and(|a| id(o) == Some(a))
                })
            })
    }
}

pub struct Js(Rc<Inner>);

struct Inner {
    engine: OnceCell<WeakEngine>,
    session: RefCell<Option<LiveSession>>,
    entry: Cell<Entry>,
    garbage: RefCell<Vec<Root>>,
    classes: OnceCell<Classes>,
    helpers: OnceCell<Helpers>,
    objects: Table<Obj>,
    values: Table<Boxed>,
    lists: Table<ObjList>,
    types: Table<Rc<TypeValue>>,
    functions: Table<(Obj, Member)>,
    function_ids: RefCell<FxHashMap<(u64, u32, bool), u64>>,
    bindings: Table<(Value, Value)>,
    /// Engine names by the session's name numbers.
    keys: RefCell<Vec<u32>>,
    globals: RefCell<FxHashMap<Rc<str>, Option<Value>>>,
    units: Cell<u32>,
    /// Objects that live as long as the engine.
    owned: RefCell<Vec<Obj>>,
    /// The documents of the calls in progress.
    callers: RefCell<Vec<Rc<str>>>,
}

/// Whether, and how, code outside of the session gets a context.
#[derive(Clone, Copy)]
enum Entry {
    Outside,
    /// A context is in use: only [`Js::outside`] lends it on.
    Busy,
    Lent(*mut ()),
}

#[derive(Clone, Copy)]
struct Classes {
    object: HostClassId,
    value: HostClassId,
    list: HostClassId,
    ty: HostClassId,
    function: HostClassId,
    binding: HostClassId,
}

struct Helpers {
    date: Root,
    time: Root,
    tag_object: Root,
    regexp: Root,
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
#[derive(Clone)]
struct Boxed {
    value: Value,
    from: Option<(WeakObj, Slot)>,
}

impl Boxed {
    fn now(&self) -> Value {
        if let Some((o, slot)) = &self.from
            && let Some(o) = o.upgrade()
        {
            let v = o.get(*slot);
            if std::mem::discriminant(&v) == std::mem::discriminant(&self.value) {
                return v;
            }
        }
        self.value.clone()
    }
}

/// The compiled functions of a document, loaded.
pub struct Code {
    set: LoadedSet,
}

const PRELUDE: &str = "({
    date: ms => new Date(ms),
    time: v => v instanceof Date ? v.getTime() : undefined,
    tags: a => { const o = {}; for (const [k, v] of a) o[k] = v; return o; },
    regexp: (s, f) => new RegExp(s, f),
    list: p => Object.setPrototypeOf(p, Array.prototype),
})";

impl Js {
    pub(crate) fn new() -> Self {
        Self(Rc::new(Inner {
            engine: OnceCell::new(),
            session: RefCell::default(),
            entry: Cell::new(Entry::Outside),
            garbage: RefCell::default(),
            classes: OnceCell::new(),
            helpers: OnceCell::new(),
            objects: Table::default(),
            values: Table::default(),
            lists: Table::default(),
            types: Table::default(),
            functions: Table::default(),
            function_ids: RefCell::default(),
            bindings: Table::default(),
            keys: RefCell::default(),
            globals: RefCell::default(),
            units: Cell::new(0),
            owned: RefCell::default(),
            callers: RefCell::default(),
        }))
    }

    pub(crate) fn start(&self, engine: &Engine) {
        let _ = self.0.engine.set(engine.downgrade());
        let session = Runtime::make()
            .live_session("undefined;", &ProgramOptions::new())
            .expect("an empty program starts in a runtime of its own");
        *self.0.session.borrow_mut() = Some(session);
        let of = |kind| Bridge { js: Rc::downgrade(&self.0), kind };
        self.with(|ctx| {
            let mut class = |kind| ctx.register_host_class(of(kind)).ok().expect("host classes register in a live session");
            let classes = Classes {
                object: class(Kind::Object),
                value: class(Kind::Value),
                list: class(Kind::List),
                ty: class(Kind::Type),
                function: class(Kind::Function),
                binding: class(Kind::Binding),
            };
            let _ = self.0.classes.set(classes);
            let _ = ctx.set_scope_host(Names(Rc::downgrade(&self.0)));
            let prelude = ctx.eval_module(&format!("export default {PRELUDE}"), "engine.js").and_then(|m| {
                let d = ctx.get(m, "default")?;
                Ok(if d.is_undefined() { m } else { d })
            });
            let Ok(prelude) = prelude else { panic!("the engine's own script runs") };
            let mut helper = |name| {
                let f = ctx.get(prelude, name).ok().expect("the engine's own script has it");
                ctx.root(f).expect("a value just read can be kept")
            };
            let helpers = Helpers {
                date: helper("date"),
                time: helper("time"),
                tag_object: helper("tags"),
                regexp: helper("regexp"),
            };
            let _ = self.0.helpers.set(helpers);
            if let (Some(p), Ok(f)) = (ctx.host_prototype(classes.list), ctx.get(prelude, "list")) {
                let _ = ctx.call(f, Val::undefined(), &[p]);
            }
        });
        crate::date::set_local({
            let js = Rc::downgrade(&self.0);
            move |ms| js.upgrade().map_or(ms, |js| Self(js).local_to_utc(ms))
        });
    }

    fn engine(&self) -> Engine {
        self.0.engine.get().and_then(WeakEngine::upgrade).expect("the bridge belongs to its engine")
    }

    pub fn own(&self, o: &Obj) {
        self.0.owned.borrow_mut().push(o.clone());
    }

    // Entering

    /// Runs `f` with a context, wherever the caller is: outside of JavaScript, or in Rust code it called.
    pub fn with<R>(&self, f: impl for<'b> FnOnce(&mut HostCtx<'b>) -> R) -> R {
        match self.0.entry.get() {
            Entry::Outside => {
                let mut session = self.0.session.borrow_mut();
                let session = session.as_mut().expect("the session starts with the engine");
                self.0.entry.set(Entry::Busy);
                let r = session.enter(|ctx| {
                    for r in std::mem::take(&mut *self.0.garbage.borrow_mut()) {
                        ctx.unroot(r);
                    }
                    f(ctx)
                });
                self.0.entry.set(Entry::Outside);
                match r {
                    Ok(r) => r,
                    Err(e) => panic!("the JavaScript engine failed: {}", e.message),
                }
            }
            Entry::Lent(p) => {
                self.0.entry.set(Entry::Busy);
                // SAFETY: `outside` made `p` from a `&mut HostCtx` it holds for as long as the entry says `Lent`, and
                // `Busy` keeps anyone from using it a second time while `f` has it. `f` works for every lifetime, so
                // nothing of this one gets out.
                let r = f(unsafe { &mut *p.cast::<HostCtx<'_>>() });
                self.0.entry.set(Entry::Lent(p));
                r
            }
            Entry::Busy => unreachable!("engine code called from a context goes through `outside`"),
        }
    }

    /// The document whose code runs now, for what is relative to it.
    pub fn caller_url(&self) -> Option<Rc<str>> {
        self.0.callers.borrow().last().cloned()
    }

    /// Runs engine code from inside JavaScript, lending it the context in case it calls back.
    pub(crate) fn outside<R>(&self, ctx: &mut HostCtx<'_>, f: impl FnOnce() -> R) -> R {
        let before = self.0.entry.replace(Entry::Lent(std::ptr::from_mut(ctx).cast()));
        let r = f();
        self.0.entry.set(before);
        r
    }

    /// Between two turns of the event loop: reports promises nobody handled, and collects a little.
    pub(crate) fn turn(&self) {
        let lost = {
            let mut session = self.0.session.borrow_mut();
            let Some(session) = session.as_mut() else { return };
            session.gc_step();
            session.take_unhandled_rejections()
        };
        for m in lost {
            self.engine().warn(&Error::new(m));
        }
    }

    pub fn collect_garbage(&self) {
        self.with(|_| ());
        if let Some(s) = &mut *self.0.session.borrow_mut() {
            s.collect_garbage();
        }
    }

    pub fn heap_bytes(&self) -> usize {
        self.0.session.borrow().as_ref().map_or(0, LiveSession::heap_bytes)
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

    fn to_js_from<'a>(&self, ctx: &mut HostCtx<'a>, v: &Value, from: Option<(&Obj, Slot)>) -> Val<'a> {
        match v {
            Value::Undefined => Val::undefined(),
            Value::Null => Val::null(),
            Value::Bool(b) => Val::bool(*b),
            Value::Number(n) => Val::num(*n),
            Value::String(s) => ctx.string(s),
            Value::Object(o) => {
                if o.is_destroyed() {
                    return Val::null();
                }
                let known = o.js_handle().get();
                let handle = if known > 0 {
                    u64::from(known) - 1
                } else {
                    let h = self.0.objects.add(o.clone());
                    o.js_handle().set(h as u32 + 1);
                    h
                };
                self.wrap(ctx, self.classes().object, handle)
            }
            Value::List(l) => {
                let h = self.0.lists.add(l.clone());
                self.wrap(ctx, self.classes().list, h)
            }
            Value::Array(a) => {
                let items: Vec<Val<'a>> = a.iter().map(|v| self.to_js(ctx, v)).collect();
                ctx.array(&items)
            }
            Value::Type(t) => {
                let h = self.0.types.add(t.clone());
                self.wrap(ctx, self.classes().ty, h)
            }
            Value::Js(r) => ctx.get_root(r.0.root).unwrap_or_else(Val::undefined),
            Value::Date(ms) => self.help(ctx, |h| h.date, &[Val::num(*ms)]),
            Value::Url(_)
            | Value::Color(_)
            | Value::Point(_)
            | Value::Size(_)
            | Value::Rect(_)
            | Value::Vec2(_)
            | Value::Vec3(_)
            | Value::Vec4(_)
            | Value::Quat(_)
            | Value::Matrix(_)
            | Value::Font(_)
            | Value::Easing(_) => {
                let from = from.map(|(o, s)| (o.downgrade(), s));
                let h = self.0.values.add(Boxed { value: v.clone(), from });
                self.wrap(ctx, self.classes().value, h)
            }
        }
    }

    fn help<'a>(&self, ctx: &mut HostCtx<'a>, f: impl Fn(&Helpers) -> Root, args: &[Val<'a>]) -> Val<'a> {
        let Some(f) = self.0.helpers.get().and_then(|h| ctx.get_root(f(h))) else { return Val::undefined() };
        ctx.call(f, Val::undefined(), args).unwrap_or_else(|_| Val::undefined())
    }

    pub fn from_js<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Value {
        if v.is_undefined() {
            return Value::Undefined;
        }
        if v.is_null() {
            return Value::Null;
        }
        if let Some(b) = v.as_bool() {
            return Value::Bool(b);
        }
        if let Some(n) = v.as_f64() {
            return Value::Number(n);
        }
        if let Some(s) = ctx.text(v) {
            return Value::String(Rc::from(&*s));
        }
        if let Some((class, h)) = ctx.as_host_object(v) {
            let c = self.classes();
            let native = if class == c.object {
                Some(Value::object(self.0.objects.get(h)))
            } else if class == c.value {
                self.0.values.get(h).map(|b| b.now())
            } else if class == c.list {
                self.0.lists.get(h).map(Value::List)
            } else if class == c.ty {
                self.0.types.get(h).map(Value::Type)
            } else {
                None
            };
            if let Some(v) = native {
                return v;
            }
        }
        ctx.root(v).map_or(Value::Undefined, |root| {
            Value::Js(JsRef(Rc::new(Held { root, js: Rc::downgrade(&self.0) })))
        })
    }

    /// Takes a JavaScript object apart for a property of a native type: an array for a list, a `Date`, `{x, y}`.
    pub fn unpack(&self, r: &JsRef, ty: Ty) -> Option<Value> {
        self.with(|ctx| {
            let v = ctx.get_root(r.0.root)?;
            let mut field = |ctx: &mut HostCtx<'_>, name: &str| ctx.get(v, name).ok().and_then(|v| v.as_f64());
            Some(match ty {
                Ty::Array => {
                    let len = ctx.array_len(v)?;
                    let mut items = Vec::with_capacity(len);
                    for i in 0..len {
                        let item = ctx.get_index(v, i as u32).unwrap_or_else(|_| Val::undefined());
                        items.push(self.from_js(ctx, item));
                    }
                    Value::from(items)
                }
                Ty::Date => Value::Date(self.help(ctx, |h| h.time, &[v]).as_f64()?),
                Ty::Point => Value::Point(Point::new(field(ctx, "x")?, field(ctx, "y")?)),
                Ty::Size => Value::Size(Size::new(field(ctx, "width")?, field(ctx, "height")?)),
                Ty::Rect => Value::Rect(Rect::new(
                    field(ctx, "x")?,
                    field(ctx, "y")?,
                    field(ctx, "width")?,
                    field(ctx, "height")?,
                )),
                Ty::Vec2 => Value::Vec2([field(ctx, "x")? as f32, field(ctx, "y")? as f32]),
                Ty::Font => self.assemble(ctx, v, Value::Font(Rc::default())),
                Ty::Easing => self.assemble(ctx, v, Value::Easing(Rc::default())),
                _ => return None,
            })
        })
    }

    /// A value type with the fields of a plain object set, as `Qt.font({ bold: true })`.
    fn assemble<'a>(&self, ctx: &mut HostCtx<'a>, from: Val<'a>, mut v: Value) -> Value {
        for f in valuetype::fields(&v) {
            let Ok(x) = ctx.get(from, &f.str()) else { continue };
            if x.is_undefined() {
                continue;
            }
            let x = self.field_value(ctx, *f, x);
            if let Some(new) = valuetype::set(&v, *f, &x) {
                v = new;
            }
        }
        v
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
            Value::Js(r) => ctx
                .array_len(x)
                .map(|len| {
                    (0..len)
                        .map(|i| {
                            let v = ctx.get_index(x, i as u32).unwrap_or_else(|_| Val::undefined());
                            self.from_js(ctx, v)
                        })
                        .collect::<Vec<_>>()
                })
                .map_or(Value::Js(r), Value::from),
            v => v,
        }
    }

    /// Fills in a font from a plain object: `Qt.font`.
    pub fn font(&self, r: &JsRef) -> Value {
        self.unpack(r, Ty::Font).unwrap_or_default()
    }

    /// The own fields of a plain object, in order.
    pub fn entries(&self, r: &JsRef) -> Vec<(Rc<str>, Value)> {
        self.with(|ctx| {
            let mut names = Vec::new();
            let Some(v) = ctx.get_root(r.0.root) else { return Vec::new() };
            let _ = ctx.for_each_own(v, |name, _| {
                names.push(Rc::<str>::from(name));
                Ok(())
            });
            names
                .into_iter()
                .filter_map(|n| {
                    let x = ctx.get(v, &n).ok()?;
                    let x = self.from_js(ctx, x);
                    Some((n, x))
                })
                .collect()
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

    /// An array that JavaScript keeps as one, unlike a [`Value::Array`], which it copies.
    pub fn array(&self, items: &[Value]) -> Value {
        self.with(|ctx| {
            let items: Vec<_> = items.iter().map(|v| self.to_js(ctx, v)).collect();
            let a = ctx.array(&items);
            self.from_js(ctx, a)
        })
    }

    pub fn get(&self, r: &JsRef, name: &str) -> Value {
        self.with(|ctx| match ctx.get_root(r.0.root).map(|v| ctx.get(v, name)) {
            Some(Ok(v)) => self.from_js(ctx, v),
            _ => Value::Undefined,
        })
    }

    pub fn is_function(&self, v: &Value) -> bool {
        let Value::Js(r) = v else { return false };
        self.with(|ctx| ctx.get_root(r.0.root).is_some_and(|v| ctx.type_of(v) == "function"))
    }

    pub fn is_array(&self, r: &JsRef) -> bool {
        self.with(|ctx| ctx.get_root(r.0.root).is_some_and(|v| ctx.is_array(v)))
    }

    pub fn regexp(&self, source: &str, flags: &str) -> Value {
        self.with(|ctx| {
            let (s, f) = (ctx.string(source), ctx.string(flags));
            let v = self.help(ctx, |h| h.regexp, &[s, f]);
            self.from_js(ctx, v)
        })
    }

    fn local_to_utc(&self, ms: f64) -> f64 {
        // `new Date(y, m, d, ...)` of the same clock reading.
        self.with(|ctx| {
            let r = ctx
                .eval_module(
                    "export default ms => { const d = new Date(ms); return new Date(d.getUTCFullYear(), \
                     d.getUTCMonth(), d.getUTCDate(), d.getUTCHours(), d.getUTCMinutes(), d.getUTCSeconds(), \
                     d.getUTCMilliseconds()).getTime() }",
                    "date.js",
                )
                .and_then(|m| {
                    let d = ctx.get(m, "default")?;
                    let f = if d.is_undefined() { m } else { d };
                    ctx.call(f, Val::undefined(), &[Val::num(ms)])
                });
            r.ok().and_then(|v| v.as_f64()).unwrap_or(ms)
        })
    }

    // Globals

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
    }

    pub fn global(&self, name: &str) -> Option<Value> {
        if name == "undefined" {
            return Some(Value::Undefined);
        }
        if let Some(v) = self.0.globals.borrow().get(name) {
            return v.clone();
        }
        let v = self.with(|ctx| match ctx.get_global(name) {
            Ok(v) if !v.is_undefined() => Some(self.from_js(ctx, v)),
            _ => None,
        });
        self.0.globals.borrow_mut().insert(Rc::from(name), v.clone());
        v
    }

    // Calls

    /// What Rust reports as an error, thrown.
    pub fn throw<'a>(&self, ctx: &mut HostCtx<'a>, e: &Error) -> Val<'a> {
        if let Some(thrown) = &e.thrown
            && let Some(v) = ctx.get_root(thrown.0.root)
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

    /// What JavaScript threw, for a report. Keeps the value, for code that catches it further up.
    pub fn caught<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> Error {
        let i = ctx.error_info(v);
        let thrown = ctx.root(v).map(|root| JsRef(Rc::new(Held { root, js: Rc::downgrade(&self.0) })));
        let is_error = !i.name.is_empty() && ctx.text(v).is_none() && ctx.type_of(v) == "object";
        Error {
            message: if is_error { format!("{}: {}", i.name, i.message) } else { i.message },
            url: (!i.file.is_empty() && i.line > 0).then(|| Rc::from(i.file)),
            line: i.line,
            column: i.column,
            stack: Some(i.stack),
            thrown,
        }
    }

    pub(crate) fn call_code(&self, e: &Engine, scope: &Rc<Scope>, func: u32, args: &[Value]) -> Result<Value, Error> {
        let this = scope.obj.upgrade();
        let f = scope.function(func);
        let typed = f.params.iter().any(|p| p.ty.is_some());
        let coerced: Vec<Value>;
        let args = if typed {
            coerced = scope.ctx.doc().coerce_arguments(e, func, args)?;
            &coerced
        } else {
            args
        };
        self.with(|ctx| {
            self.load(ctx, scope)?;
            let code = scope.ctx.doc().inner_code().get().ok_or_else(|| Error::new("The code failed to load"))?;
            let this = self.to_js(ctx, &Value::object(this));
            let args: smallvec::SmallVec<[Val<'_>; 4]> = args.iter().map(|v| self.to_js(ctx, v)).collect();
            self.0.callers.borrow_mut().push(scope.ctx.doc().url().clone());
            let r = ctx.call_function(&code.set, func as usize, scope.handle(), this, &args);
            self.0.callers.borrow_mut().pop();
            match r {
                Ok(v) => Ok(self.from_js(ctx, v)),
                Err(v) => Err(self.caught(ctx, v)),
            }
        })
    }

    fn load(&self, ctx: &mut HostCtx<'_>, scope: &Scope) -> Result<(), Error> {
        let doc = scope.ctx.doc();
        if doc.inner_code().get().is_some() {
            return Ok(());
        }
        let fail = |what: String| Error::new(format!("{}: {what}", doc.url()));
        let set = CompiledFunctions::from_bytes(&doc.unit().code).map_err(|e| fail(format!("{e:?}")))?;
        let unit = self.0.units.replace(self.0.units.get() + 1);
        match ctx.load_functions(&set, unit) {
            Ok(set) => drop(doc.inner_code().set(Code { set })),
            Err(v) => return Err(self.caught(ctx, v)),
        }
        Ok(())
    }

    /// A method of a document as a function JavaScript calls itself.
    pub(crate) fn call(&self, e: &Engine, f: &Value, this: &Value, args: &[Value]) -> Result<Value, Error> {
        let Value::Js(f) = f else {
            return Err(Error::new(format!("TypeError: {} is not a function", f.text())));
        };
        let _ = e;
        self.with(|ctx| {
            let Some(f) = ctx.get_root(f.0.root) else { return Err(Error::new("The function is gone")) };
            let this = self.to_js(ctx, this);
            let args: smallvec::SmallVec<[Val<'_>; 4]> = args.iter().map(|v| self.to_js(ctx, v)).collect();
            match ctx.call(f, this, &args) {
                Ok(v) => Ok(self.from_js(ctx, v)),
                Err(v) => Err(self.caught(ctx, v)),
            }
        })
    }

    fn function_handle(&self, o: &Obj, m: Member) -> u64 {
        let (i, signal) = match m {
            Member::Method(i) => (i, false),
            Member::Signal(i) => (i, true),
            // The change signal of a property.
            Member::Prop(s) => (s as u32 | 1 << 31, true),
        };
        let key = (o.id(), i, signal);
        if let Some(h) = self.0.function_ids.borrow().get(&key) {
            return *h;
        }
        let h = self.0.functions.add((o.clone(), m));
        self.0.function_ids.borrow_mut().insert(key, h);
        h
    }

    pub fn member_function(&self, o: &Obj, m: Member) -> Result<Value, Error> {
        Ok(self.with(|ctx| {
            let v = self.wrap(ctx, self.classes().function, self.function_handle(o, m));
            self.from_js(ctx, v)
        }))
    }

    /// `Qt.binding(f)`: becomes a binding when it is assigned to a property.
    pub fn binding(&self, f: Value, this: Value) -> Value {
        self.with(|ctx| {
            let h = self.0.bindings.add((f, this));
            let v = self.wrap(ctx, self.classes().binding, h);
            self.from_js(ctx, v)
        })
    }

    /// Assigns what code gave: a value, or a binding.
    pub fn assign(&self, o: &Obj, slot: Slot, v: Value) -> Result<(), Error> {
        if let Value::Js(r) = &v {
            let binding = self.with(|ctx| {
                let (class, h) = ctx.get_root(r.0.root).and_then(|v| ctx.as_host_object(v))?;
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
                let b = Binding::new(&o, slot, None, Source::Js { f, this });
                o.bind(slot, None, b.clone());
                b.run_first();
                return Ok(());
            }
            if !matches!(o.ty().props[slot].ty, PropTy::Native(Ty::Var)) && self.is_function(&v) {
                return Err(Error::new(format!(
                    "Cannot assign JavaScript function to {}",
                    crate::coerce::type_name(&o.ty().props[slot].ty)
                )));
            }
        }
        o.assign(slot, v)
    }

    fn atom(&self, ctx: &HostCtx<'_>, key: PropKey) -> Atom {
        let i = key.atom() as usize;
        if let Some(a) = self.0.keys.borrow().get(i).filter(|a| **a != u32::MAX) {
            return Atom(*a);
        }
        let a = ctx.prop_name(key).map_or(known::DEFAULT, |n| Atom::new(&n));
        let mut keys = self.0.keys.borrow_mut();
        if keys.len() <= i {
            keys.resize(i + 64, u32::MAX);
        }
        keys[i] = a.0;
        a
    }

    /// The text `console.log` and errors show a value as.
    pub fn show<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>) -> String {
        self.show_in(ctx, v, 0)
    }

    fn show_in<'a>(&self, ctx: &mut HostCtx<'a>, v: Val<'a>, depth: usize) -> String {
        if let Some(s) = ctx.text(v) {
            return s.into_owned();
        }
        if depth > 32 {
            return "...".into();
        }
        if ctx.type_of(v) == "function" {
            let name = ctx.get(v, "name").ok().and_then(|n| ctx.text(n).map(|s| s.into_owned())).unwrap_or_default();
            let space = if name.is_empty() { "" } else { " " };
            return format!("function{space}{name}() {{ [native code] }}");
        }
        let len = if let Some((class, h)) = ctx.as_host_object(v)
            && class == self.classes().list
        {
            self.0.lists.get(h).map(|l| l.len())
        } else {
            ctx.array_len(v)
        };
        if let Some(len) = len {
            let mut out = String::from("[");
            for i in 0..len {
                if i > 0 {
                    out.push(',');
                }
                let item = ctx.get_index(v, i as u32).unwrap_or_else(|_| Val::undefined());
                out.push_str(&self.show_in(ctx, item, depth + 1));
            }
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

    fn object<'a>(&self, js: &Js, ctx: &mut HostCtx<'a>, h: u64, key: Atom) -> Js2<'a, Obj> {
        match js.0.objects.get(h) {
            Some(o) if !o.is_destroyed() => Ok(o),
            _ => Err(ctx.type_error(&format!("Cannot read property '{key}' of null"))),
        }
    }
}

/// Reads one name of an object. `None` when it has none of that name.
fn read_member(o: &Obj, name: Atom) -> Option<Result<(Value, Option<Slot>), Error>> {
    match o.member(name) {
        Some(Member::Prop(slot)) => return Some(Ok((o.read(slot), Some(slot)))),
        Some(m) => return Some(crate::context::member_value(o, m).map(|v| (v, None))),
        None => {}
    }
    let text = name.str();
    if let Some(s) = o.ty().signal_named(&text) {
        let m = s.slot().map_or(Member::Signal(s.index() as u32), Member::Prop);
        return Some(o.engine().js().member_function(o, m).map(|v| (v, None)));
    }
    if text.starts_with(char::is_uppercase) {
        if let Some(n) = o.ty().enum_values.get(&name) {
            return Some(Ok((Value::from(*n), None)));
        }
        // `item.Layout.fillWidth`.
        let class = o.engine().class_named(&text)?;
        class.attached?;
        let ty = o.engine().native_type(class);
        return Some(Ok((Value::Type(Rc::new(TypeValue::Type { ty, on: o.downgrade() })), None)));
    }
    None
}

impl HostClass for Bridge {
    fn get<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey) -> Js2<'a, Option<Val<'a>>> {
        let js = self.js(ctx)?;
        let name = js.atom(ctx, key);
        match self.kind {
            Kind::Object => {
                let o = self.object(&js, ctx, handle, name)?;
                match js.outside(ctx, || read_member(&o, name)) {
                    Some(Ok((v, slot))) => Ok(Some(js.to_js_from(ctx, &v, slot.map(|s| (&o, s))))),
                    Some(Err(e)) => Err(js.throw(ctx, &e)),
                    None => Ok(None),
                }
            }
            Kind::Value => {
                let Some(b) = js.0.values.get(handle) else { return Ok(None) };
                let v = js.outside(ctx, || b.now());
                let Some(f) = valuetype::get(&v, name) else { return Ok(None) };
                let x = js.to_js(ctx, &f);
                let tags = matches!(name, known::FEATURES | known::AXES) && matches!(v, Value::Font(_));
                Ok(Some(if tags { js.help(ctx, |h| h.tag_object, &[x]) } else { x }))
            }
            Kind::List => {
                let len = js.0.lists.get(handle).map_or(0, |l| l.len());
                Ok((name == known::LENGTH).then(|| Val::num(len as f64)))
            }
            Kind::Type => {
                let Some(t) = js.0.types.get(handle) else { return Ok(None) };
                if let Some(v) = js.outside(ctx, || t.get(name)) {
                    return Ok(Some(js.to_js(ctx, &v)));
                }
                // `Text.HAlignment.AlignRight`.
                if let TypeValue::Type { ty, .. } = &*t
                    && let Some(e) = ty.enums.get(&name)
                {
                    let o = ctx.object();
                    for (n, v) in e {
                        ctx.set(o, &n.str(), Val::num(f64::from(*v)))?;
                    }
                    return Ok(Some(o));
                }
                Ok(None)
            }
            Kind::Function | Kind::Binding => Ok(None),
        }
    }

    fn set<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey, value: Val<'a>) -> Js2<'a, bool> {
        let js = self.js(ctx)?;
        let name = js.atom(ctx, key);
        match self.kind {
            Kind::Object => {
                let o = self.object(&js, ctx, handle, name)?;
                let v = js.from_js(ctx, value);
                let r = js.outside(ctx, || match o.member(name) {
                    Some(Member::Prop(slot)) => js.assign(&o, slot, v),
                    Some(_) => Err(Error::new(format!("TypeError: Cannot assign to read-only property \"{name}\""))),
                    None => Err(Error::new(format!("Cannot assign to non-existent property \"{name}\""))),
                });
                r.map(|()| true).map_err(|e| js.throw(ctx, &e))
            }
            Kind::Value => {
                let Some(mut b) = js.0.values.get(handle) else { return Ok(false) };
                let x = js.field_value(ctx, name, value);
                let now = js.outside(ctx, || b.now());
                let Some(new) = valuetype::set(&now, name, &x) else { return Ok(false) };
                b.value = new.clone();
                if let Some(at) = js.0.values.all.borrow_mut().get_mut(handle as usize) {
                    *at = Some(b.clone());
                }
                let Some((o, slot)) = b.from.and_then(|(o, s)| Some((o.upgrade()?, s))) else { return Ok(true) };
                js.outside(ctx, || o.assign(slot, new)).map(|()| true).map_err(|e| js.throw(ctx, &e))
            }
            Kind::Type => {
                // `Layout.fillWidth = true` for the object the code belongs to.
                let Some(t) = js.0.types.get(handle) else { return Ok(false) };
                let v = js.from_js(ctx, value);
                let TypeValue::Type { ty, on } = &*t else { return Ok(false) };
                let (Some(class), Some(on)) = (ty.class.attached, on.upgrade()) else { return Ok(false) };
                let r = js.outside(ctx, || {
                    let a = on.attached(class);
                    match a.member(name) {
                        Some(Member::Prop(slot)) => js.assign(&a, slot, v),
                        _ => Err(Error::new(format!("Cannot assign to non-existent property \"{name}\""))),
                    }
                });
                r.map(|()| true).map_err(|e| js.throw(ctx, &e))
            }
            Kind::List if name == known::LENGTH => {
                let len = value.as_f64().unwrap_or(0.0) as usize;
                let Some(l) = js.0.lists.get(handle) else { return Ok(false) };
                js.outside(ctx, || edit_list(&l, |v| v.truncate(len)));
                Ok(true)
            }
            Kind::List | Kind::Function | Kind::Binding => Ok(false),
        }
    }

    fn get_index<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, index: u32) -> Js2<'a, Option<Val<'a>>> {
        if self.kind != Kind::List {
            return Ok(None);
        }
        let js = self.js(ctx)?;
        let item = js.0.lists.get(handle).and_then(|l| l.get(index as usize));
        Ok(item.map(|o| js.to_js(ctx, &Value::Object(o))))
    }

    fn set_index<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, index: u32, value: Val<'a>) -> Js2<'a, bool> {
        if self.kind != Kind::List {
            return Ok(false);
        }
        let js = self.js(ctx)?;
        let (Some(l), Value::Object(o)) = (js.0.lists.get(handle), js.from_js(ctx, value)) else { return Ok(false) };
        js.outside(ctx, || {
            edit_list(&l, |v| match v.get_mut(index as usize) {
                Some(at) => *at = o,
                None => v.push(o),
            });
        });
        Ok(true)
    }

    fn has<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey) -> Js2<'a, bool> {
        let js = self.js(ctx)?;
        let name = js.atom(ctx, key);
        Ok(match self.kind {
            Kind::Object => js.0.objects.get(handle).is_some_and(|o| {
                o.member(name).is_some() || o.ty().signal_named(&name.str()).is_some()
            }),
            Kind::Value => js.0.values.get(handle).is_some_and(|b| valuetype::get(&b.value, name).is_some()),
            Kind::List => {
                name == known::LENGTH
                    || name.str().parse::<usize>().is_ok_and(|i| js.0.lists.get(handle).is_some_and(|l| i < l.len()))
            }
            Kind::Type => self.get(ctx, handle, key)?.is_some(),
            Kind::Function | Kind::Binding => false,
        })
    }

    fn own_keys<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64) -> Js2<'a, Vec<PropKey>> {
        let js = self.js(ctx)?;
        let names: Vec<Rc<str>> = match self.kind {
            Kind::Object => js.0.objects.get(handle).map(|o| object_keys(&o)).unwrap_or_default(),
            Kind::Value => js
                .0
                .values
                .get(handle)
                .map(|b| valuetype::fields(&b.value).iter().map(|a| a.str()).collect())
                .unwrap_or_default(),
            Kind::List => {
                let len = js.0.lists.get(handle).map_or(0, |l| l.len());
                (0..len).map(|i| Rc::from(i.to_string())).collect()
            }
            Kind::Type | Kind::Function | Kind::Binding => Vec::new(),
        };
        Ok(names.iter().map(|n| ctx.prop_key(n)).collect())
    }

    fn methods(&self) -> &'static [&'static str] {
        match self.kind {
            Kind::Object => &["toString", "destroy"],
            Kind::Value | Kind::Type => &["toString"],
            Kind::Function => &["connect", "disconnect"],
            Kind::List | Kind::Binding => &[],
        }
    }

    fn call_method<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, key: PropKey, args: Args<'a>) -> Js2<'a, Val<'a>> {
        let js = self.js(ctx)?;
        let name = js.atom(ctx, key);
        match self.kind {
            Kind::Object => {
                let Some(o) = js.0.objects.get(handle) else { return Ok(Val::null()) };
                if name == known::TO_STRING {
                    return Ok(ctx.string(&if o.is_destroyed() { "null".into() } else { o.to_string() }));
                }
                let wait = args.get(0).as_f64().unwrap_or(0.0);
                js.outside(ctx, || o.destroy_after(wait)).map_err(|e| js.throw(ctx, &e))?;
                Ok(Val::undefined())
            }
            Kind::Value => {
                let v = js.0.values.get(handle);
                let text = js.outside(ctx, || v.map(|b| b.now().to_string()).unwrap_or_default());
                Ok(ctx.string(&text))
            }
            Kind::Type => {
                let text = js.0.types.get(handle).map(|t| Value::Type(t).to_string()).unwrap_or_default();
                Ok(ctx.string(&text))
            }
            Kind::Function => connection(&js, ctx, handle, name.str().starts_with('c'), args),
            Kind::List | Kind::Binding => Ok(Val::undefined()),
        }
    }

    fn callable(&self) -> bool {
        self.kind == Kind::Function
    }

    fn call<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64, args: Args<'a>) -> Js2<'a, Val<'a>> {
        let js = self.js(ctx)?;
        let Some((o, m)) = js.0.functions.get(handle) else { return Ok(Val::undefined()) };
        if o.is_destroyed() {
            return Err(ctx.type_error("Cannot call a method of a destroyed object"));
        }
        // A document's own function needs no conversion of what goes in and out.
        if let Member::Method(i) = m
            && let MethodInfo::Qml { func, doc, .. } = o.ty().methods[i as usize]
        {
            let doc = &o.ty().docs[doc as usize];
            let f = &doc.unit().functions[func as usize];
            if f.params.iter().all(|p| p.ty.is_none())
                && f.returns.is_none()
                && let Some(scope) = o.scope_in(doc, f.component)
            {
                js.load(ctx, &scope).map_err(|e| js.throw(ctx, &e))?;
                if let Some(code) = doc.inner_code().get() {
                    let this = js.to_js(ctx, &Value::Object(o.clone()));
                    let args: smallvec::SmallVec<[Val<'a>; 4]> = (0..args.len()).map(|i| args.get(i)).collect();
                    js.0.callers.borrow_mut().push(doc.url().clone());
                    let r = ctx.call_function(&code.set, func as usize, scope.handle(), this, &args);
                    js.0.callers.borrow_mut().pop();
                    return r;
                }
            }
        }
        let args: smallvec::SmallVec<[Value; 4]> = (0..args.len()).map(|i| js.from_js(ctx, args.get(i))).collect();
        let e = o.engine().clone();
        let r = js.outside(ctx, || match m {
            Member::Method(i) => e.call_method(&o, i, &args),
            Member::Signal(i) => emit(&o, SigId::signal(i as usize), &args),
            Member::Prop(s) => emit(&o, SigId::changed(s), &args),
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
                if let Some(o) = js.objects.remove(handle) {
                    o.js_handle().set(0);
                    // Made by code without an owner, and now nobody can reach it.
                    if o.is_script_owned() && !o.is_destroyed() {
                        o.destroy_later();
                    }
                }
            }
            Kind::Value => drop(js.values.remove(handle)),
            Kind::List => drop(js.lists.remove(handle)),
            Kind::Type => drop(js.types.remove(handle)),
            Kind::Binding => drop(js.bindings.remove(handle)),
            Kind::Function => {
                js.functions.remove(handle);
                js.function_ids.borrow_mut().retain(|_, h| *h != handle);
            }
        }
    }
}

/// Emits with the arguments converted to the types the signal declares.
fn emit(o: &Obj, s: SigId, args: &[Value]) -> Result<Value, Error> {
    let declared: &[_] = if s.slot().is_some() { &[] } else { &o.ty().signals[s.index()].params };
    if declared.iter().any(|(_, ty)| ty.is_some()) {
        if args.len() < declared.len() {
            return Err(Error::new("Insufficient arguments"));
        }
        let args = declared
            .iter()
            .zip(args)
            .map(|((_, ty), v)| match ty {
                Some(ty) => crate::coerce::to(o.engine(), ty, v.clone())
                    .or_else(|_| Ok(crate::types::initial(ty, crate::types::Def::Zero))),
                None => Ok(v.clone()),
            })
            .collect::<Result<Vec<_>, Error>>()?;
        o.emit(s, &args);
    } else {
        o.emit(s, args);
    }
    Ok(Value::Undefined)
}

fn edit_list(l: &ObjList, f: impl FnOnce(&mut Vec<Obj>)) {
    l.edit(f);
    if let Some(o) = l.owner() {
        o.list_changed(l.slot());
    }
}

/// `signal.connect(f)`, `signal.connect(object, f)`, and the same with `disconnect`.
fn connection<'a>(js: &Js, ctx: &mut HostCtx<'a>, handle: u64, on: bool, args: Args<'a>) -> Js2<'a, Val<'a>> {
    let Some((o, m)) = js.0.functions.get(handle) else { return Ok(Val::undefined()) };
    let signal = match m {
        Member::Signal(i) => SigId::signal(i as usize),
        Member::Prop(s) => SigId::changed(s),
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
    let f = js.from_js(ctx, f);
    js.outside(ctx, || {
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

/// What `for (let k in object)` gives: properties, change signals and methods, class by class.
fn object_keys(o: &Obj) -> Vec<Rc<str>> {
    let ty = o.ty();
    let mut seen = rustc_hash::FxHashSet::default();
    let mut out = Vec::new();
    let mut add = |n: Rc<str>| {
        if seen.insert(n.clone()) {
            out.push(n);
        }
    };
    ty.props.iter().for_each(|p| add(p.name.str()));
    ty.signals.iter().for_each(|s| add(s.name.str()));
    for p in ty.props.iter().filter(|p| !p.has(flag::CONSTANT)) {
        add(Rc::from(format!("{}Changed", p.name)));
    }
    ty.methods.iter().for_each(|m| add(m.name().str()));
    out
}

/// Free names of documents' code.
struct Names(Weak<Inner>);

impl Names {
    fn scope<'a>(&self, ctx: &mut HostCtx<'a>, handle: u64) -> Js2<'a, (Js, Rc<Scope>)> {
        let js = self.0.upgrade().map(Js);
        let found = js.and_then(|js| {
            let s = js.engine().scope(handle)?;
            Some((js, s))
        });
        found.ok_or_else(|| ctx.type_error("The object this code belongs to is gone"))
    }
}

impl ScopeHost for Names {
    fn scope_get<'a>(&self, ctx: &mut HostCtx<'a>, _unit: u32, scope: u64, slot: u32) -> Js2<'a, Val<'a>> {
        let (js, s) = self.scope(ctx, scope)?;
        let r = js.outside(ctx, || s.get_from(slot));
        match r {
            Ok((v, from)) => Ok(js.to_js_from(ctx, &v, from.as_ref().map(|(o, s)| (o, *s)))),
            Err(e) => Err(js.throw(ctx, &e)),
        }
    }

    fn scope_set<'a>(&self, ctx: &mut HostCtx<'a>, _unit: u32, scope: u64, slot: u32, value: Val<'a>) -> Js2<'a, ()> {
        let (js, s) = self.scope(ctx, scope)?;
        let v = js.from_js(ctx, value);
        js.outside(ctx, || s.set(slot, v)).map_err(|e| js.throw(ctx, &e))
    }
}
