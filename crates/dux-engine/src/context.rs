//! Component instances, and the names code in them can use.

use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;
use std::rc::{Rc, Weak};

use dux_qml::unit::{self, REPLACED};

use crate::body::{Body, Direct};
use crate::link::ScriptKind;

use crate::atom::{Atom, known};
use crate::engine::Engine;
use crate::error::Error;
use crate::link::Doc;
use crate::models::delegates::context_member;
use crate::object::{Obj, WeakObj};
use crate::types::{Member, Slot, Type};
use crate::value::{TypeValue, Value};

/// One instance of a component: its ids and its root.
#[derive(Clone)]
pub struct Ctx(Rc<CtxInner>);

#[derive(Clone)]
enum Id {
    Object(WeakObj),
    Resource(crate::value::WeakList),
}

struct CtxInner {
    /// Of the engine's numbers, which grow.
    serial: u64,
    doc: Doc,
    component: u32,
    /// The object outside of a `Component {}` that is used as one, or `COMPONENT`. Its component is numbered as the
    /// one around it, which has the ids of the others.
    implicit: u32,
    ids: RefCell<Box<[Id]>>,
    root: Cell<WeakObj>,
    /// For a component written inside another, that one's instance. For a document, whoever made it: names it
    /// doesn't know are looked up there, as Qt does.
    parent: Option<Ctx>,
    /// Names a view gives its delegates: `index`, `modelData`, the model's roles.
    extra: Cell<Option<Obj>>,
    /// Few instances have any.
    scripts: OnceCell<Box<Scripts>>,
    ended: Cell<bool>,
    /// What waits for `Component.onDestruction` in the instances made within this one.
    hearers: OnceCell<Box<RefCell<Vec<WeakObj>>>>,
}

const COMPONENT: u32 = u32::MAX;

#[derive(Default)]
struct Scripts {
    /// Those the document imports that aren't libraries: each instance has its own.
    imported: RefCell<Vec<(Rc<str>, Value)>>,
    included: RefCell<Vec<(Rc<str>, Value)>>,
}

/// A look at what a cell holds.
fn peek<T: Default, R>(cell: &Cell<T>, f: impl FnOnce(&T) -> R) -> R {
    let v = cell.take();
    let r = f(&v);
    cell.set(v);
    r
}

impl Drop for CtxInner {
    fn drop(&mut self) {
        self.doc.instance_gone(self.component);
    }
}

impl PartialEq for Ctx {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

impl Ctx {
    pub fn new(doc: &Doc, component: u32, parent: Option<Self>) -> Self {
        Self::make(doc, component, parent, COMPONENT)
    }

    /// For the code of a script, which has no component. One that isn't a library sees the names of its importer.
    pub fn of_script(doc: &Doc, importer: Option<Self>) -> Self {
        Self::make(doc, 0, importer, COMPONENT)
    }

    /// The documents whose imports a script sees: its own, or without any, its importer's.
    pub(crate) fn type_scopes(&self) -> impl Iterator<Item = &Doc> {
        std::iter::successors(Some(self), |c| c.parent().filter(|_| c.doc().inherits_imports())).map(Self::doc)
    }

    /// The instance of the document as a whole, from one of a component in it.
    fn whole(&self) -> &Self {
        self.chain().take_while(|c| c.doc() == self.doc()).last().unwrap_or(self)
    }

    /// What `script` gives, once something used it.
    pub(crate) fn ready_script(&self, url: &str) -> Option<Value> {
        let scripts = self.whole().0.scripts.get()?.imported.borrow();
        scripts.iter().find(|(u, _)| **u == *url).map(|(_, v)| v.clone())
    }

    /// The members of a script the document imports, for this instance of it.
    fn script(&self, engine: &Engine, url: &str) -> Result<Value, Error> {
        if let Some(v) = self.ready_script(url) {
            return Ok(v);
        }
        let whole = self.whole();
        let v = engine.script(url, Some(whole))?;
        whole.0.scripts.get_or_init(Box::default).imported.borrow_mut().push((Rc::from(url), v.clone()));
        Ok(v)
    }

    /// For an instance of an object that isn't written as a component.
    pub fn implicit(doc: &Doc, object: u32, parent: Option<Self>) -> Self {
        Self::make(doc, doc.unit().component_of(object), parent, object)
    }

    fn make(doc: &Doc, component: u32, parent: Option<Self>, implicit: u32) -> Self {
        Self::allocate(doc, component, parent, implicit, doc.engine().map_or(0, |e| e.next_id()))
    }

    /// For a root whose instance nothing asked for until now. Its number is the object's, which was made just before,
    /// so it has its place in the order of destruction.
    pub(crate) fn reserved(doc: &Doc, serial: u64, root: &Obj) -> Self {
        let ctx = Self::allocate(doc, 0, None, COMPONENT, serial);
        ctx.set_root(root);
        if let Some(id) = doc.root_id() {
            ctx.set_id(id, root);
        }
        ctx
    }

    fn allocate(doc: &Doc, component: u32, parent: Option<Self>, implicit: u32, serial: u64) -> Self {
        let ids = doc.ids(component).len();
        doc.instance_made(component);
        Self(Rc::new(CtxInner {
            serial,
            doc: doc.clone(),
            component,
            implicit,
            ids: RefCell::new(vec![Id::Object(WeakObj::default()); ids].into()),
            root: Cell::default(),
            parent,
            extra: Cell::default(),
            scripts: OnceCell::new(),
            ended: Cell::default(),
            hearers: OnceCell::new(),
        }))
    }

    pub fn doc(&self) -> &Doc {
        &self.0.doc
    }

    pub fn component(&self) -> u32 {
        self.0.component
    }

    pub(crate) fn include(&self, members: Vec<(Rc<str>, Value)>) {
        members.iter().for_each(|(name, _)| Atom::new(name).declare());
        self.0.scripts.get_or_init(Box::default).included.borrow_mut().extend(members)
    }

    pub fn parent(&self) -> Option<&Self> {
        self.0.parent.as_ref()
    }

    pub fn root(&self) -> Option<Obj> {
        peek(&self.0.root, WeakObj::upgrade)
    }

    pub fn set_root(&self, o: &Obj) {
        self.0.root.set(o.downgrade());
    }

    pub fn set_id(&self, i: u32, o: &Obj) {
        self.0.ids.borrow_mut()[i as usize] = Id::Object(o.downgrade());
    }

    pub(crate) fn reserve_id(&self, i: u32, list: crate::value::WeakList) {
        self.0.ids.borrow_mut()[i as usize] = Id::Resource(list);
    }

    pub(crate) fn ready_id(&self, i: u32) -> Option<Obj> {
        // Materializing a resource can run QML. A speculative read must
        // leave that to the evaluator, at the original read.
        match self.0.ids.borrow().get(i as usize)? {
            Id::Object(w) => w.upgrade(),
            Id::Resource(_) => None,
        }
    }

    /// Look up the receiver and check intervening delegate roles in one walk.
    /// A resource that has yet to materialize needs the ordinary lookup.
    #[inline]
    pub(crate) fn outer_id(&self, name: u32, out: u32, index: u32) -> Option<Obj> {
        let mut ctx = self;
        for _ in 0..out {
            if let Some(extra) = ctx.extra()
                && context_member(&extra, self.doc().free_atom(name)).is_some()
            {
                return None;
            }
            ctx = ctx.parent()?;
        }
        ctx.ready_id(index)
    }

    pub fn id(&self, i: u32) -> Option<Obj> {
        let resource = match self.0.ids.borrow().get(i as usize) {
            Some(Id::Object(w)) => Ok(w.upgrade()),
            Some(Id::Resource(list)) => Err(list.clone()),
            None => Ok(None),
        };
        let here = match resource {
            Ok(here) => here,
            Err(list) => {
                list.materialize();
                match self.0.ids.borrow().get(i as usize) {
                    Some(Id::Object(w)) => w.upgrade(),
                    _ => None,
                }
            }
        };
        if here.is_none() && self.0.implicit != COMPONENT { self.parent().and_then(|p| p.id(i)) } else { here }
    }

    fn implicit_objects(&self) -> Option<Range<u32>> {
        let object = self.0.implicit;
        (object != COMPONENT).then(|| object..self.0.doc.unit().end_of(object))
    }

    /// Which of the component's ids have this name.
    fn ids_named(&self, name: Atom) -> impl Iterator<Item = u32> + '_ {
        let ids = self.0.doc.ids(self.0.component);
        let implicit = self.implicit_objects();
        let inside = move |o: u32| {
            let deepest = self.0.doc.implicit_component(o);
            match &implicit {
                Some(r) => r.contains(&o) && deepest.is_none_or(|d| d <= r.start),
                None => deepest.is_none(),
            }
        };
        ids.iter().enumerate().filter(move |(_, (n, o))| *n == name && inside(*o)).map(|(i, _)| i as u32)
    }

    /// The object with an id, by its name in the document.
    pub fn id_named(&self, name: Atom) -> Option<Option<Obj>> {
        let mut found = None;
        for i in self.ids_named(name) {
            found = Some(self.id(i));
            if let Some(Some(_)) = found {
                break;
            }
        }
        found
    }

    pub fn extra(&self) -> Option<Obj> {
        peek(&self.0.extra, Clone::clone)
    }

    pub fn set_extra(&self, o: Option<Obj>) {
        self.0.extra.set(o);
    }

    pub(crate) fn end(&self) {
        self.0.ended.set(true);
    }

    /// `a` has a `Component.onDestruction` that was written in this instance.
    pub(crate) fn hears_end(&self, a: &Obj) {
        for c in self.chain().skip(1) {
            let mut all = c.0.hearers.get_or_init(Box::default).borrow_mut();
            if all.len() == all.capacity() {
                // Rows come and go for as long as the instance lives.
                all.retain(|w| w.upgrade().is_some_and(|o| !o.is_ending()));
                let n = all.len();
                all.reserve(n.max(4));
            }
            all.push(a.downgrade());
        }
    }

    /// Those that aren't in the tree of `root`, whose instance this is.
    pub(crate) fn hearers_outside(&self, root: &Obj) -> Vec<Obj> {
        let Some(all) = self.0.hearers.get() else { return Vec::new() };
        let is_outside = |a: &Obj| !std::iter::successors(a.parent(), Obj::parent).any(|o| o == *root);
        let all = all.borrow().iter().filter_map(WeakObj::upgrade).collect::<Vec<_>>();
        all.into_iter().filter(|a| !a.is_retired() && !a.is_ending() && is_outside(a)).collect()
    }

    /// Nothing is made in an instance once its `Component.onDestruction` ran.
    pub(crate) fn has_ended(&self) -> bool {
        self.chain().any(|c| c.0.ended.get())
    }

    /// Sorts instances as Qt ends them: each before those within it, and of those the newest first.
    pub(crate) fn end_order(&self, other: &Self) -> std::cmp::Ordering {
        if self == other {
            return std::cmp::Ordering::Equal;
        }
        // Compare the root-first serial paths without allocating them.
        // Align depths and walk towards the root. The last differing
        // pair decides, or the shorter path if one is a prefix.
        let (n, m) = (self.chain().count(), other.chain().count());
        let mut order = n.cmp(&m);
        let left = self.chain().skip(n.saturating_sub(m));
        let right = other.chain().skip(m.saturating_sub(n));
        for (a, b) in left.zip(right) {
            if a == b {
                break;
            }
            order = b.0.serial.cmp(&a.0.serial).then(order);
        }
        order
    }

    pub fn chain(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |c| c.parent())
    }
}

/// Where a free name of a function was found. Worked out at its first use, for all instances of the document.
#[derive(Clone, Default)]
pub enum Found {
    #[default]
    Unknown,
    /// An id, that many components out.
    Id {
        out: u32,
        index: u32,
    },
    Scope(Member),
    Root {
        out: u32,
        member: Member,
    },
    /// The value of a type name.
    Type(Rc<TypeRef>),
    /// A parameter of the signal a handler is for.
    Param(u32),
    /// A script's members, for this instance of the document.
    Script(Rc<str>),
    /// A value that never changes.
    Constant(Value),
    /// A JS global, for as long as nothing in QML goes by its name.
    Global(Value),
    /// What the library the function is in declares: a function with a program, by its number, or anything else.
    Declared(Option<u32>),
    /// See [`REPLACED`].
    Replaced,
    /// Depends on the instance: looked up each time.
    Dynamic,
}

/// What a type name means in an expression: its enums, its attached object, its singleton.
pub enum TypeRef {
    Type(Rc<Type>),
    /// `import QtQuick as Q`: `Q.Item`.
    Namespace(Atom),
}

/// An object and the component instance its code is written in. JS functions refer to it by its handle.
pub struct Scope {
    pub obj: WeakObj,
    pub ctx: Ctx,
    /// Or one of the two below, which no scope has.
    handle: Cell<u64>,
}

const NO_HANDLE: u64 = u64::MAX - 1;
const ENDED: u64 = u64::MAX;

impl Scope {
    pub fn new(obj: &Obj, ctx: &Ctx) -> Rc<Self> {
        Self::make(obj.downgrade(), ctx)
    }

    fn make(obj: WeakObj, ctx: &Ctx) -> Rc<Self> {
        Rc::new(Self { obj, ctx: ctx.clone(), handle: Cell::new(NO_HANDLE) })
    }

    /// Native expressions and handlers that never fire need no VM slot.
    #[inline]
    pub fn handle(self: &Rc<Self>) -> u64 {
        let handle = self.handle.get();
        if handle == NO_HANDLE { self.make_handle() } else { handle }
    }

    #[inline(never)]
    fn make_handle(self: &Rc<Self>) -> u64 {
        let handle = self.engine().map_or(ENDED, |e| e.add_scope(self));
        self.handle.set(handle);
        handle
    }

    pub fn weak(self: &Rc<Self>) -> Weak<Self> {
        Rc::downgrade(self)
    }

    /// The object is gone: code that still runs finds nothing.
    pub fn end(&self) {
        if self.obj.upgrade().is_some_and(|o| o.is_known_to_vm().get())
            && let Ok(e) = self.engine()
        {
            e.js().end_lasting();
        }
        self.leave();
    }

    /// The same for a scope that nothing has to do with any more.
    fn leave(&self) {
        if self.handle.get() < NO_HANDLE
            && let Ok(e) = self.engine()
        {
            e.js().scope_ends(self.handle.get(), &self.ctx);
            e.remove_scope(self.handle.get());
        }
        self.handle.set(ENDED);
    }

    pub fn engine(&self) -> Result<Engine, Error> {
        self.ctx.doc().engine()
    }

    #[inline]
    pub fn function(&self, func: u32) -> &Body {
        self.ctx.doc().function(func)
    }

    /// Places an error that native code gave the function. Like all errors of code it names the line only.
    pub fn place(&self, e: Error, func: u32) -> Error {
        e.at(self.ctx.doc().url(), unit::Pos { column: 0, ..self.ctx.doc().function_pos(func) })
    }

    /// Evaluates a binding's expression.
    pub fn eval(self: &Rc<Self>, func: u32) -> Result<Value, Error> {
        // `onPicked: () => ...` for a property of that name.
        let body = self.function(func);
        if body.kind == dux_qml::unit::FunctionKind::HandlerFunction {
            return self.engine()?.js().code_value(self, func);
        }
        crate::engine::note_run();
        if body.native.is_some()
            && let Some(r) = crate::expr::run(self, func, &[])
        {
            return r;
        }
        self.call(func, &[])
    }

    pub fn call(self: &Rc<Self>, func: u32, args: &[Value]) -> Result<Value, Error> {
        self.engine()?.call_code(self, func, args)
    }

    pub fn run_handler(self: &Rc<Self>, func: u32, args: &[Value]) {
        if self.handle.get() == ENDED {
            return;
        }
        let Ok(engine) = self.engine() else { return };
        for (name, pos) in self.ctx.doc().injected(func) {
            let mut e = Error::new(format!(
                "Parameter \"{name}\" is not declared. Injection of parameters into signal handlers is deprecated. Use \
                 JavaScript functions with formal parameters instead."
            ))
            .at(self.ctx.doc().url(), pos);
            e.tight = true;
            e.category = Some("qt.qml.context");
            engine.warn(&e);
        }
        let result = if self.ctx.doc().has_parameters(func) {
            // Closures made in there may use the parameters later, so they live in a scope of their own.
            let own = Self::make(self.obj.clone(), &self.ctx);
            engine.set_parameters(own.handle(), args.to_vec());
            let (result, kept) = engine.call_code_tracked(&own, func, args);
            if kept {
                engine.retire_scope(own);
            } else {
                own.leave();
            }
            result
        } else {
            engine.call_code(self, func, args)
        };
        if let Err(e) = result {
            engine.warn(&self.place(e, func));
        }
    }

    // Names

    /// Loads don't need the source of a value type for writeback. Once a
    /// local name is resolved, read it once even when it isn't numeric.
    #[inline]
    pub fn get(self: &Rc<Self>, name: u32) -> Result<Value, Error> {
        let (obj, slot) = match self.ctx.doc().direct(name) {
            Some(Direct::Id(i)) => return Ok(Value::object(self.ctx.id(i.into()))),
            Some(Direct::Scope(s)) => (self.obj.upgrade(), s),
            Some(Direct::Root(s)) => (self.ctx.root(), s),
            Some(Direct::Param(i)) => return Ok(self.engine()?.parameter(self.handle(), i.into())),
            None => return self.get_from(name, false).map(|(v, _)| v),
        };
        Ok(obj.map_or(Value::Undefined, |o| o.read(slot.into())))
    }

    /// `Text.AlignLeft`: what a name of a type gives, without a value for the type itself.
    #[inline]
    pub(crate) fn of_type(&self, name: u32, member: Atom) -> Option<Value> {
        let doc = self.ctx.doc();
        if doc.direct(name).is_some() {
            return None;
        }
        let t = doc.found_type(name)?;
        let TypeRef::Type(ty) = &*t else { return None };
        if ty.singleton {
            return None;
        }
        // Mostly one of its enums.
        if let Some(n) = ty.enums_by_name().enum_values.get(&member) {
            return Some(Value::from(*n));
        }
        TypeValue::Type { ty: ty.clone(), on: self.obj.clone() }.get(member)
    }

    /// The same, with the property it came from: a value type keeps to it. Only where the name itself is `called` does
    /// a function come with the object it is of.
    pub fn get_from(self: &Rc<Self>, name: u32, called: bool) -> Result<(Value, Option<(Obj, usize)>), Error> {
        let read = |o: Obj, m: Member| {
            let v = match m {
                Member::Prop(slot) => o.read(slot),
                m => o.engine().js().function(&o, m, called),
            };
            let plain = matches!(v, Value::Number(_) | Value::Object(_) | Value::String(_) | Value::Bool(_));
            let from = if let Member::Prop(s) = m { (!plain).then_some((o, s)) } else { None };
            Ok((v, from))
        };
        let v = match self.find(name) {
            Found::Id { out, index } => Ok(Value::object(self.ctx.chain().nth(out as usize).and_then(|c| c.id(index)))),
            Found::Scope(m) => match self.obj.upgrade() {
                Some(o) => return read(o, m),
                None => Ok(Value::Undefined),
            },
            Found::Root { out, member } => match self.ctx.chain().nth(out as usize).and_then(Ctx::root) {
                Some(o) => return read(o, member),
                None => Ok(Value::Undefined),
            },
            Found::Type(t) => self.engine()?.type_value(self, &t),
            Found::Script(url) => self.ctx.script(&self.engine()?, &url),
            Found::Constant(v) | Found::Global(v) => Ok(v),
            Found::Param(i) => Ok(self.engine()?.parameter(self.handle(), i as usize)),
            Found::Declared(_) => match self.ctx.doc().inner_script().get() {
                Some(Value::Js(script)) => self.engine()?.js().read_of(script, &self.free_name(name)),
                _ => Err(Error::new(format!("ReferenceError: {} is not defined", self.free_name(name)))),
            },
            Found::Replaced => Ok(Value::Undefined),
            Found::Unknown | Found::Dynamic => match self.dynamic(name, true)? {
                Some(Place::Value(v)) => Ok(v),
                Some(Place::Member(o, m)) => return read(o, m),
                Some(Place::Declared(_)) => Ok(Value::Undefined),
                None => Err(Error::new(format!("ReferenceError: {} is not defined", self.free_name(name)))),
            },
        };
        v.map(|v| (v, None))
    }

    /// What a call of a free name calls.
    pub fn callee(self: &Rc<Self>, name: u32) -> Option<Place> {
        match self.find(name) {
            Found::Scope(m) => Some(Place::Member(self.obj.upgrade()?, m)),
            Found::Root { out, member } => Some(Place::Member(self.ctx.chain().nth(out as usize)?.root()?, member)),
            Found::Constant(v) | Found::Global(v) => Some(Place::Value(v)),
            Found::Unknown | Found::Dynamic => self.dynamic(name, true).ok()?,
            Found::Declared(Some(f)) if !self.ctx.doc().replaced() => Some(Place::Declared(f)),
            Found::Declared(_) => Some(Place::Value(self.get(name).ok()?)),
            Found::Id { .. } | Found::Type(_) | Found::Param(_) | Found::Script(_) | Found::Replaced => None,
        }
    }

    /// The property that a name of the document itself stands for, which needs no search.
    #[inline]
    pub(crate) fn own_property(&self, name: u32) -> Option<(Obj, Slot)> {
        match self.ctx.doc().direct(name)? {
            Direct::Scope(slot) => Some((self.obj.upgrade()?, slot.into())),
            Direct::Root(slot) => Some((self.ctx.root()?, slot.into())),
            Direct::Id(_) | Direct::Param(_) => None,
        }
    }

    pub fn set(self: &Rc<Self>, name: u32, v: Value) -> Result<(), Error> {
        let place = match self.find(name) {
            Found::Scope(m) => self.obj.upgrade().map(|o| Place::Member(o, m)),
            Found::Root { out, member } => {
                self.ctx.chain().nth(out as usize).and_then(Ctx::root).map(|o| Place::Member(o, member))
            }
            // The global object supplies values to read, never a QML assignment target.
            Found::Unknown | Found::Dynamic | Found::Global(_) => self.dynamic(name, false)?,
            Found::Replaced => {
                self.ctx.doc().replace();
                return Ok(());
            }
            Found::Id { .. }
            | Found::Type(_)
            | Found::Constant(_)
            | Found::Param(_)
            | Found::Script(_)
            | Found::Declared(_) => Some(Place::Value(Value::Undefined)),
        };
        match place {
            Some(Place::Member(o, Member::Prop(slot))) => self.engine()?.js().assign(&o, slot, v),
            Some(_) => Err(Error::new(format!("TypeError: Cannot assign to \"{}\"", self.free_name(name)))),
            None if self.ctx.doc().script_kind() == Some(ScriptKind::Module) => {
                Err(Error::new(format!("ReferenceError: {} is not defined", self.free_name(name))))
            }
            None => Err(Error::new(format!("Invalid write to global property \"{}\"", self.free_name(name)))),
        }
    }

    pub fn free_name(&self, name: u32) -> String {
        self.ctx.doc().free_atom(name).to_string()
    }

    pub fn find(self: &Rc<Self>, name: u32) -> Found {
        let doc = self.ctx.doc();
        let found = doc.found(name);
        let found = if matches!(found, Found::Unknown) {
            let f = self.search(name);
            doc.set_found(name, f.clone());
            f
        } else {
            found
        };
        if matches!(found, Found::Global(_)) && doc.free_atom(name).is_declared() {
            return Found::Dynamic;
        }
        // A type made from the document's may declare a method again.
        let last = |o: Option<Obj>, m| {
            let o = o.filter(|o| !o.ty().shadowed.is_empty());
            o.and_then(|o| o.ty().any_member(doc.free_atom(name))).unwrap_or(m)
        };
        let found = match found {
            Found::Scope(Member::Prop(_)) | Found::Root { member: Member::Prop(_), .. } => found,
            Found::Scope(m) => Found::Scope(last(self.obj.upgrade(), m)),
            Found::Root { out, member } => {
                Found::Root { out, member: last(self.ctx.chain().nth(out as usize).and_then(Ctx::root), member) }
            }
            _ => found,
        };
        // A view's names between here and there win over what is further out.
        if let Found::Root { out, .. } | Found::Id { out, .. } = found
            && out > 0
        {
            let atom = doc.free_atom(name);
            if self
                .ctx
                .chain()
                .take(out as usize)
                .any(|c| c.extra().is_some_and(|e| context_member(&e, atom).is_some()))
            {
                return Found::Dynamic;
            }
        }
        found
    }

    // In bound documents the enclosing component's ids are lexical names.
    // A binding like FileColumnsView { body: body } sees the enclosing id
    // even when the instance also has a property called body.
    fn lexical_id(&self, name: Atom) -> Option<(&Ctx, usize, u32)> {
        let doc = self.ctx.doc();
        if doc.is_bound() {
            for (out, c) in self.ctx.chain().take_while(|c| c.doc() == doc).enumerate() {
                if let Some(index) = c.ids_named(name).next() {
                    return Some((c, out, index));
                }
                if doc.component(c.component()).is_some_and(|v| v.name.is_some()) {
                    break;
                }
            }
        }
        None
    }

    /// Looks a name up where the document alone decides. What is left depends on the instance.
    fn search(self: &Rc<Self>, name: u32) -> Found {
        let Ok(engine) = self.engine() else { return Found::Dynamic };
        let doc = self.ctx.doc();
        let atom = doc.free_atom(name);
        let text = atom.str();
        if doc.script_kind() == Some(ScriptKind::Library) {
            if *text == *REPLACED {
                return Found::Replaced;
            }
            if doc.is_member(text) {
                return Found::Declared(doc.declared(atom));
            }
        }
        if text.starts_with(char::is_uppercase)
            && let Some(t) = doc.type_ref(text)
        {
            // A singleton's name is its object from the first use on.
            if let TypeRef::Type(ty) = &t
                && ty.singleton
            {
                return match engine.singleton(ty) {
                    Ok(o) => Found::Constant(Value::Object(o)),
                    Err(e) => {
                        engine.warn(&e);
                        Found::Constant(Value::Null)
                    }
                };
            }
            return Found::Type(Rc::new(t));
        }
        // Another importer can give the name another type.
        if self.inherited_type(text).is_some() {
            return Found::Dynamic;
        }
        if let Some((c, out, index)) = self.lexical_id(atom) {
            if c.ids_named(atom).nth(1).is_some() {
                return Found::Dynamic;
            }
            return Found::Id { out: out as u32, index };
        }
        for (out, c) in self.ctx.chain().take_while(|c| c.doc() == doc).enumerate() {
            let mut named = c.ids_named(atom);
            if let Some(index) = named.next() {
                if named.next().is_some() {
                    return Found::Dynamic;
                }
                return Found::Id { out: out as u32, index };
            }
            // Names a view gives come after the ids, and differ from one use of a component to the next.
            if c.extra().is_some_and(|e| context_member(&e, atom).is_some()) {
                return Found::Dynamic;
            }
            let root = c.root();
            // Only what the document's own type has is the same for all instances.
            let member = |o: &Obj| {
                let ty = o.ty();
                let own = if root.as_ref() == Some(o) { ty.level(c).unwrap_or(ty) } else { ty };
                own.any_member(atom).map(Some).or_else(|| ty.any_member(atom).map(|_| None))
            };
            if out == 0
                && let Some(m) = self.obj.upgrade().and_then(|o| member(&o))
            {
                return m.map_or(Found::Dynamic, Found::Scope);
            }
            if let Some(m) = root.as_ref().and_then(member) {
                return m.map_or(Found::Dynamic, |member| Found::Root { out: out as u32, member });
            }
            // An inline type can be instantiated directly and inside another component.
            // The distance to the enclosing document then differs between instances.
            if doc.component(c.component()).is_some_and(|component| component.name.is_some()) {
                break;
            }
        }
        if let Some(url) = doc.script(text) {
            // Without a component around it there is one instance for all, as of a library.
            let shared = engine.is_library(&url) || self.ctx.whole().root().is_none();
            if !shared {
                return Found::Script(url);
            }
            return Found::Constant(engine.script(&url, None).unwrap_or_else(|e| {
                engine.warn(&e);
                Value::Undefined
            }));
        }
        // The names of what creates the document come before globals, and differ from one instance to the next.
        if matches!(atom, known::DESTROY | known::TO_STRING) || atom.is_declared() {
            return Found::Dynamic;
        }
        engine.global(text).filter(|_| engine.js().is_fixed_global(text)).map_or(Found::Dynamic, Found::Global)
    }

    /// What a type name means in a script by the imports of its importer.
    fn inherited_type(&self, name: &str) -> Option<(&Doc, TypeRef)> {
        if !name.starts_with(char::is_uppercase) {
            return None;
        }
        self.ctx.type_scopes().skip(1).find_map(|doc| Some((doc, doc.type_ref(name)?)))
    }

    fn dynamic(self: &Rc<Self>, name: u32, globals: bool) -> Result<Option<Place>, Error> {
        let atom = self.ctx.doc().free_atom(name);
        let text = atom.str();
        let engine = self.engine()?;
        if let Some((doc, t)) = self.inherited_type(text) {
            return engine.type_value_on(doc, self.obj.clone(), &t).map(|v| Some(Place::Value(v)));
        }
        if let Some((c, _, _)) = self.lexical_id(atom) {
            return Ok(Some(Place::Value(Value::object(c.id_named(atom).flatten()))));
        }
        let member = |o: &Obj, c: &Ctx| o.member_in(Some(c), atom).or_else(|| o.ty().any_member(atom));
        let mut is_lost = false;
        for (i, c) in self.ctx.chain().enumerate() {
            if let Some(s) = c.0.scripts.get()
                && let Some((_, v)) = s.included.borrow().iter().rev().find(|(k, _)| **k == *text)
            {
                return Ok(Some(Place::Value(v.clone())));
            }
            if let Some(o) = c.id_named(atom) {
                return Ok(Some(Place::Value(Value::object(o))));
            }
            if i == 0
                && let Some(o) = self.obj.upgrade()
                && let Some(m) = member(&o, c)
            {
                return Ok(Some(Place::Member(o, m)));
            }
            if let Some(o) = c.root()
                && let Some(m) = member(&o, c)
            {
                return Ok(Some(Place::Member(o, m)));
            }
            if let Some(o) = c.extra()
                && let Some(m) = context_member(&o, atom)
            {
                // The end of a Loader's item comes after the Loader's, whose names then give way to those further out.
                if !o.is_destroyed() {
                    return Ok(Some(Place::Member(o, m)));
                }
                is_lost = true;
            }
        }
        // What every object has.
        if matches!(atom, known::DESTROY | known::TO_STRING)
            && let Some(o) = self.obj.upgrade()
        {
            return Ok(Some(Place::Value(o.engine().js().object_method(&o, atom))));
        }
        if !globals {
            return Ok(None);
        }
        Ok(engine.global(text).or(is_lost.then_some(Value::Undefined)).map(Place::Value))
    }
}

pub enum Place {
    Value(Value),
    Member(Obj, Member),
    /// A function of the same library.
    Declared(u32),
}

/// Reads a member. A method or signal becomes a JS function bound to its object.
pub fn member_value(o: &Obj, m: Member) -> Result<Value, Error> {
    match m {
        Member::Prop(slot) => Ok(o.read(slot)),
        Member::Method(_) | Member::Signal(_) | Member::Changed(_) => Ok(o.engine().js().member_function(o, m)),
    }
}

/// The value of `atom` on `o` for the native evaluator of code in `ctx`: properties only.
pub fn property(ctx: &Ctx, o: &Obj, atom: Atom) -> Option<Value> {
    match o.member_in(Some(ctx), atom)? {
        m @ Member::Prop(_) => member_value(o, m).ok(),
        _ => None,
    }
}
