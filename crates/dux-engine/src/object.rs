//! Objects: a type, a row of slots, and who listens to them.

use std::cell::{Cell, OnceCell, RefCell};
use std::fmt;
use std::rc::{Rc, Weak};

use smallvec::SmallVec;

use crate::atom::Atom;
use crate::binding::Binding;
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

struct Inner {
    engine: Engine,
    /// Unique for the life of the process.
    id: u64,
    ty: Rc<Type>,
    slots: RefCell<Vec<Value>>,
    /// One for each class with `state`, base first.
    natives: OnceCell<SmallVec<[Rc<dyn Native>; 3]>>,
    /// By slot, and by field for a value type's: `font.bold`.
    bindings: RefCell<SmallVec<[(BindKey, Rc<Binding>); 4]>>,
    /// Bindings that read a slot.
    readers: RefCell<SmallVec<[(u32, SmallVec<[Weak<Binding>; 2]>); 2]>>,
    handlers: RefCell<SmallVec<[(SigId, u64, Handler); 1]>>,
    parent: RefCell<WeakObj>,
    children: RefCell<Vec<Obj>>,
    /// Where the object was written.
    ctx: RefCell<Option<Ctx>>,
    extra: RefCell<Extra>,
    destroyed: Cell<bool>,
    complete: Cell<bool>,
    /// No QML parent and no native owner: it goes when JavaScript lets go of it.
    script_owned: Cell<bool>,
}

type BindKey = (u32, Option<Atom>);

#[derive(Default)]
struct Extra {
    aliases: Vec<(u32, Alias)>,
    interceptors: Vec<(u32, Obj)>,
    attached: Vec<(&'static Class, Obj)>,
    scopes: Vec<(Ctx, Rc<Scope>)>,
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
    Qml { scope: Rc<Scope>, func: u32 },
    /// `signal.connect(f)`, with the `this` it was given.
    Js { f: Value, this: Value },
    Native(NativeHandler),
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
        let class = self.0.ty.class.name;
        if std::ptr::eq(self.0.ty.class.name, &*self.0.ty.name.str()) || *class == *self.0.ty.name.str() {
            write!(f, "{class}(0x{:x})", self.0.id)
        } else {
            write!(f, "{}_QML(0x{:x})", self.0.ty.name, self.0.id)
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

    pub fn is(&self, o: &Obj) -> bool {
        std::ptr::eq(self.0.as_ptr(), Rc::as_ptr(&o.0))
    }
}

impl Obj {
    /// Makes an object with its defaults and native state. Bindings and completion are up to the caller.
    pub fn new(engine: &Engine, ty: Rc<Type>, ctx: Option<Ctx>) -> Self {
        let obj = Self(Rc::new(Inner {
            engine: engine.clone(),
            id: engine.next_id(),
            slots: RefCell::new(Vec::with_capacity(ty.props.len())),
            ty,
            natives: OnceCell::new(),
            bindings: RefCell::default(),
            readers: RefCell::default(),
            handlers: RefCell::default(),
            parent: RefCell::default(),
            children: RefCell::default(),
            ctx: RefCell::new(ctx),
            extra: RefCell::default(),
            destroyed: Cell::new(false),
            complete: Cell::new(false),
            script_owned: Cell::new(false),
        }));
        for (slot, info) in obj.0.ty.props.iter().enumerate() {
            let v = initial_for(&obj, slot, info);
            obj.0.slots.borrow_mut().push(v);
        }
        let mut classes: SmallVec<[&'static Class; 6]> =
            std::iter::successors(Some(obj.0.ty.class), |c| c.base).collect();
        classes.reverse();
        let natives = classes.iter().filter_map(|c| c.state).map(|make| make(&obj)).collect();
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

    pub fn engine(&self) -> &Engine {
        &self.0.engine
    }

    pub fn id(&self) -> u64 {
        self.0.id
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

    pub fn is_complete(&self) -> bool {
        self.0.complete.get()
    }

    pub fn ctx(&self) -> Option<Ctx> {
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

    // Reading

    /// Reads as a binding does: the running binding will run again when the value changes.
    pub fn read(&self, slot: Slot) -> Value {
        if !self.0.ty.props[slot].has(flag::CONSTANT) {
            self.0.engine.track(self, slot);
        }
        self.get(slot)
    }

    /// Reads for native code.
    pub fn get(&self, slot: Slot) -> Value {
        if self.is_destroyed() {
            return Value::Undefined;
        }
        let info = &self.0.ty.props[slot];
        if info.flags & (flag::ALIAS | flag::COMPUTED) != 0 {
            return if info.has(flag::ALIAS) { self.read_alias(slot) } else { self.compute(slot) };
        }
        if !self.0.complete.get() {
            self.settle(slot);
        }
        let v = &self.0.slots.borrow()[slot];
        match v {
            Value::Object(o) if o.is_destroyed() => Value::Null,
            v => v.clone(),
        }
    }

    /// Runs a binding that waits for the object's creation to end, so that nothing reads a value that is about to
    /// be replaced.
    fn settle(&self, slot: Slot) {
        let waiting = self.0.bindings.borrow().iter().find(|(k, b)| k.0 == slot as u32 && b.is_waiting()).cloned();
        if let Some((_, b)) = waiting {
            b.run_first();
        }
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

    pub fn alias(&self, slot: Slot) -> Option<Alias> {
        self.0.extra.borrow().aliases.iter().find(|(s, _)| *s == slot as u32).map(|(_, a)| a.clone())
    }

    pub fn set_alias(&self, slot: Slot, alias: Alias) {
        // The alias announces what its target does.
        if let (Some(target), Some(s)) = (alias.obj.upgrade(), alias.slot) {
            let me = self.downgrade();
            target.connect(
                SigId::changed(s),
                Handler::Native(Rc::new(move |_, _| {
                    if let Some(me) = me.upgrade() {
                        me.announce(slot);
                    }
                })),
            );
        }
        self.0.extra.borrow_mut().aliases.push((slot as u32, alias));
    }

    pub fn num(&self, slot: Slot) -> f64 {
        if let Value::Number(n) = self.get(slot) { n } else { 0.0 }
    }

    pub fn flag(&self, slot: Slot) -> bool {
        matches!(self.get(slot), Value::Bool(true))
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

    /// Writes for native code: like a C++ setter, it leaves a binding in place.
    pub fn set(&self, slot: Slot, value: impl Into<Value>) {
        self.store(slot, value.into(), true);
    }

    /// Writes past any `Behavior`, as animations do.
    pub fn set_direct(&self, slot: Slot, value: impl Into<Value>) {
        self.store(slot, value.into(), false);
    }

    /// An assignment in QML: the binding on the property goes.
    pub fn assign(&self, slot: Slot, value: Value) -> Result<(), Error> {
        let info = &self.0.ty.props[slot];
        if info.has(flag::READONLY) {
            return Err(Error::new(format!("Cannot assign to read-only property \"{}\"", info.name)));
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
        if matches!(value, Value::Undefined) && info.has(flag::RESET) {
            self.set(slot, initial_for(self, slot, info));
            return Ok(());
        }
        if let Value::List(list) = &self.0.slots.borrow()[slot]
            && let Some(items) = crate::coerce::objects(&value)
        {
            let list = list.clone();
            // Checked and copied: the borrow of the slots ends before anything runs.
            return self.0.engine.clone().defer_list(self, slot, list, items);
        }
        let v = crate::coerce::to(&self.0.engine, &info.ty, value).map_err(|v| {
            Error::new(format!("Cannot assign {} to {}", crate::coerce::describe(&v), crate::coerce::type_name(&info.ty)))
        })?;
        self.set(slot, v);
        Ok(())
    }

    pub fn write_field(&self, slot: Slot, field: Atom, value: Value) -> Result<(), Error> {
        let old = self.get(slot);
        if let Value::Object(group) = &old {
            let s = group.ty().slot(field).ok_or_else(|| Error::new(format!("Cannot assign to \"{field}\"")))?;
            return group.write(s, value);
        }
        let new = crate::valuetype::set(&old, field, &value)
            .ok_or_else(|| Error::new(format!("Cannot assign {} to \"{field}\"", crate::coerce::describe(&value))))?;
        self.set(slot, new);
        Ok(())
    }

    fn store(&self, slot: Slot, value: Value, intercept: bool) {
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
        let mut value = value;
        for n in self.0.natives.get().into_iter().flatten() {
            match n.filter(self, slot, value) {
                Some(v) => value = v,
                None => return,
            }
        }
        if intercept {
            let i = self.0.extra.borrow().interceptors.iter().find(|(s, _)| *s == slot as u32).map(|(_, i)| i.clone());
            if let Some(i) = i
                && let Some(act) = i.as_interceptor()
                && act.intercept(&i, self, slot, &value)
            {
                return;
            }
        }
        let always = self.0.ty.props[slot].has(flag::ALWAYS);
        let old = {
            let mut slots = self.0.slots.borrow_mut();
            let Some(held) = slots.get_mut(slot) else { return };
            if !always && held.same(&value) {
                return;
            }
            std::mem::replace(held, value)
        };
        self.changed(slot, &old);
    }

    /// Stores without telling anyone, for native state kept in a slot.
    pub fn set_quiet(&self, slot: Slot, value: impl Into<Value>) {
        let old = std::mem::replace(&mut self.0.slots.borrow_mut()[slot], value.into());
        drop(old);
    }

    fn changed(&self, slot: Slot, old: &Value) {
        self.each_native(|n| n.changed(self, slot, old));
        self.announce(slot);
    }

    pub fn list_changed(&self, slot: Slot) {
        self.each_native(|n| n.list_changed(self, slot));
        self.announce(slot);
    }

    /// Runs the bindings that read a slot, then its change signal's handlers.
    pub fn announce(&self, slot: Slot) {
        if self.is_destroyed() {
            return;
        }
        let readers: SmallVec<[Rc<Binding>; 8]> = {
            let mut all = self.0.readers.borrow_mut();
            match all.iter_mut().find(|(s, _)| *s == slot as u32) {
                Some((_, list)) => {
                    list.retain(|w| w.strong_count() > 0);
                    list.iter().filter_map(Weak::upgrade).collect()
                }
                None => SmallVec::new(),
            }
        };
        for b in readers {
            b.dirty();
        }
        self.emit(SigId::changed(slot), &[]);
    }

    pub(crate) fn add_reader(&self, slot: Slot, b: &Rc<Binding>) {
        let mut all = self.0.readers.borrow_mut();
        let w = Rc::downgrade(b);
        match all.iter_mut().find(|(s, _)| *s == slot as u32) {
            Some((_, list)) => list.push(w),
            None => all.push((slot as u32, smallvec::smallvec![w])),
        }
    }

    pub(crate) fn remove_reader(&self, slot: Slot, b: &Binding) {
        let mut all = self.0.readers.borrow_mut();
        if let Some((_, list)) = all.iter_mut().find(|(s, _)| *s == slot as u32)
            && let Some(i) = list.iter().position(|w| std::ptr::eq(w.as_ptr(), b))
        {
            list.swap_remove(i);
        }
    }

    // Bindings

    pub fn bind(&self, slot: Slot, field: Option<Atom>, b: Rc<Binding>) {
        self.unbind(slot, field);
        self.0.bindings.borrow_mut().push(((slot as u32, field), b));
    }

    /// Drops the binding on a slot. For a whole value its fields' bindings go too.
    pub fn unbind(&self, slot: Slot, field: Option<Atom>) {
        let mut gone: SmallVec<[Rc<Binding>; 2]> = SmallVec::new();
        self.0.bindings.borrow_mut().retain(|((s, f), b)| {
            let hit = *s == slot as u32 && (field.is_none() || *f == field || f.is_none());
            if hit {
                gone.push(b.clone());
            }
            !hit
        });
        gone.iter().for_each(|b| b.stop());
    }

    pub fn binding(&self, slot: Slot) -> Option<Rc<Binding>> {
        self.0.bindings.borrow().iter().find(|(k, _)| *k == (slot as u32, None)).map(|(_, b)| b.clone())
    }

    pub fn intercept(&self, slot: Slot, by: &Self) {
        let target = match self.alias(slot) {
            Some(Alias { obj, slot: Some(s), field: None }) => obj.upgrade().map(|o| (o, s)),
            Some(_) => None,
            None => Some((self.clone(), slot)),
        };
        let Some((obj, slot)) = target else { return };
        obj.0.extra.borrow_mut().interceptors.push((slot as u32, by.clone()));
        if let Some(i) = by.as_interceptor() {
            i.attach(by, &obj, slot);
        }
    }

    // Signals

    pub fn connect(&self, signal: SigId, h: Handler) -> u64 {
        let id = self.0.engine.next_id();
        let first = {
            let mut all = self.0.handlers.borrow_mut();
            all.push((signal, id, h));
            all.iter().filter(|(s, ..)| *s == signal).count() == 1
        };
        if first {
            self.each_native(|n| n.listened(self, signal, true));
        }
        id
    }

    pub fn on(&self, signal: SigId, f: impl Fn(&Self, &[Value]) + 'static) -> u64 {
        self.connect(signal, Handler::Native(Rc::new(f)))
    }

    pub fn disconnect(&self, id: u64) -> bool {
        self.disconnect_where(|h, _| h == id)
    }

    pub fn disconnect_where(&self, mut f: impl FnMut(u64, &Handler) -> bool) -> bool {
        let mut gone = Vec::new();
        self.0.handlers.borrow_mut().retain(|(s, id, h)| {
            let hit = f(*id, h);
            if hit {
                gone.push((*s, h.clone()));
            }
            !hit
        });
        for (s, _) in &gone {
            if !self.is_listened(*s) {
                self.each_native(|n| n.listened(self, *s, false));
            }
        }
        !gone.is_empty()
    }

    pub fn is_listened(&self, signal: SigId) -> bool {
        self.0.handlers.borrow().iter().any(|(s, ..)| *s == signal)
    }

    pub fn emit(&self, signal: SigId, args: &[Value]) {
        let ids: SmallVec<[(u64, Handler); 4]> = {
            let all = self.0.handlers.borrow();
            if all.is_empty() {
                return;
            }
            all.iter().filter(|(s, ..)| *s == signal).map(|(_, id, h)| (*id, h.clone())).collect()
        };
        for (id, h) in ids {
            // An earlier handler may have disconnected this one, or destroyed the object.
            if self.is_destroyed() || !self.0.handlers.borrow().iter().any(|(_, i, _)| *i == id) {
                continue;
            }
            self.0.engine.untracked(|| match &h {
                Handler::Native(f) => f(self, args),
                Handler::Qml { scope, func } => scope.run_handler(*func, args),
                Handler::Js { f, this } => {
                    if let Err(e) = self.0.engine.call(f, this, args) {
                        self.0.engine.warn(&e);
                    }
                }
            });
        }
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
        if let Some(p) = old {
            p.0.children.borrow_mut().retain(|c| c != self);
        }
        *self.0.parent.borrow_mut() = parent.map(Self::downgrade).unwrap_or_default();
        if let Some(p) = parent {
            p.0.children.borrow_mut().push(self.clone());
            self.0.script_owned.set(false);
        }
    }

    pub fn owned_children(&self) -> Vec<Self> {
        self.0.children.borrow().clone()
    }

    /// Keeps `o` until this object is destroyed, and destroys it then.
    pub fn own(&self, o: Self) {
        self.0.extra.borrow_mut().owned.push(o);
    }

    pub fn set_script_owned(&self, on: bool) {
        self.0.script_owned.set(on);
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
        *a.0.parent.borrow_mut() = self.downgrade();
        self.0.extra.borrow_mut().attached.push((class, a.clone()));
        a.each_native(|n| n.listened(&a, SigId::signal(usize::MAX >> 33), true));
        if self.is_complete() {
            a.mark_complete();
        }
        a
    }

    pub fn attached_if(&self, class: &'static Class) -> Option<Self> {
        self.0.extra.borrow().attached.iter().find(|(c, _)| std::ptr::eq(*c, class)).map(|(_, a)| a.clone())
    }

    pub fn attached_all(&self) -> Vec<Self> {
        self.0.extra.borrow().attached.iter().map(|(_, a)| a.clone()).collect()
    }

    /// The scope code in `ctx` runs in when it belongs to this object.
    pub fn scope(&self, ctx: &Ctx) -> Rc<Scope> {
        let known = self.0.extra.borrow().scopes.iter().find(|(c, _)| c == ctx).map(|(_, s)| s.clone());
        known.unwrap_or_else(|| {
            let s = Scope::new(&self.0.engine, self, ctx);
            self.0.extra.borrow_mut().scopes.push((ctx.clone(), s.clone()));
            s
        })
    }

    /// The group object behind a [`Ty::Group`] slot, made on first use.
    pub fn group(&self, slot: Slot) -> Option<Self> {
        let PropTy::Native(Ty::Group(class)) = self.0.ty.props[slot].ty else { return self.obj(slot) };
        if let Value::Object(o) = &self.0.slots.borrow()[slot] {
            return Some(o.clone());
        }
        let g = Self::new(&self.0.engine, self.0.engine.native_type(class), self.ctx());
        *g.0.parent.borrow_mut() = self.downgrade();
        self.0.slots.borrow_mut()[slot] = Value::Object(g.clone());
        g.0.complete.set(true);
        Some(g)
    }

    /// Whether a group was ever used: unused ones cost nothing.
    pub fn has_group(&self, slot: Slot) -> bool {
        matches!(self.0.slots.borrow()[slot], Value::Object(_))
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

    /// Destroys the object and all it owns, now.
    pub fn destroy(&self) {
        if self.is_destroyed() {
            return;
        }
        self.0.engine.about_to_destroy(self);
        if self.0.destroyed.replace(true) {
            return;
        }
        let bindings = std::mem::take(&mut *self.0.bindings.borrow_mut());
        bindings.iter().for_each(|(_, b)| b.stop());
        if let Some(p) = self.0.parent.take().upgrade() {
            p.0.children.borrow_mut().retain(|c| c != self);
        }
        let extra = std::mem::take(&mut *self.0.extra.borrow_mut());
        self.each_native(|n| n.destroyed(self));
        for c in std::mem::take(&mut *self.0.children.borrow_mut()) {
            c.destroy();
        }
        extra.owned.iter().for_each(Self::destroy);
        extra.attached.iter().for_each(|(_, a)| a.destroy());
        extra.scopes.iter().for_each(|(_, s)| s.end());
        // Those that read this object see it as null from now on.
        let readers = std::mem::take(&mut *self.0.readers.borrow_mut());
        self.0.handlers.borrow_mut().clear();
        let slots = std::mem::take(&mut *self.0.slots.borrow_mut());
        for (v, info) in slots.iter().zip(&self.0.ty.props) {
            if let (Value::Object(g), PropTy::Native(Ty::Group(_))) = (v, &info.ty) {
                g.destroy();
            }
        }
        self.0.ctx.take();
        drop((slots, readers));
    }

    // By name

    pub fn member(&self, name: Atom) -> Option<Member> {
        self.0.ty.member(name)
    }

    pub fn get_named(&self, name: &str) -> Option<Value> {
        self.0.ty.slot(Atom::new(name)).map(|s| self.read(s))
    }

    pub fn call_method(&self, index: u32, args: &[Value]) -> Result<Value, Error> {
        self.0.engine.call_method(self, index, args)
    }
}
