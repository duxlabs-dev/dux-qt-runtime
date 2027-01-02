//! The types and globals the language itself needs: `QtObject`, `Component`, `Qt`, `console`, `Timer`, `Connections`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_scene::{Point, Rect, Size};
use psychoscript::Val;

use crate::atom::Atom;
use crate::class;
use crate::coerce::number as d;
use crate::color;
use crate::context::{Ctx, Scope};
use crate::create::{CustomValue, Making, Recipe};
use crate::engine::{Engine, slack};
use crate::error::Error;
use crate::incubate::{Incubator, Mode};
use crate::object::{Handler, Obj, WeakObj};
use crate::qt_values;
use crate::types::{Member, Native, PropTy, Slot, Ty};
use crate::value::Value;

type R = Result<Value, Error>;

class! {
    pub QT_OBJECT "QtObject", mod qt_object {
        props { OBJECT_NAME "objectName": Ty::String, flag::BINDABLE; }
    }
}

class! {
    pub COMPONENT_ATTACHED "ComponentAttached": QT_OBJECT, mod component_attached {
        kind: Kind::Abstract("");
        signals { COMPLETED "completed"; DESTRUCTION "destruction"; }
    }
}

class! {
    pub COMPONENT "Component": QT_OBJECT, mod component {
        state: |_| Rc::new(ComponentState::default());
        attached: COMPONENT_ATTACHED;
        props {
            PROGRESS "progress": Ty::Real, flag::READONLY => Def::Num(1.0);
            STATUS "status": Ty::Enum("Status"), flag::READONLY | flag::COMPUTED;
            URL "url": Ty::Url, flag::READONLY | flag::CONSTANT | flag::COMPUTED;
        }
        methods {
            "createObject" => component_create;
            "incubateObject" => component_incubate;
            "errorString()" => component_error;
        }
        enums {
            "Status" { Null = 0, Ready = 1, Loading = 2, Error = 3 }
            "CompilationMode" { PreferSynchronous = 0, Asynchronous = 1 }
        }
    }
}

#[derive(Default)]
pub struct ComponentState {
    recipe: RefCell<Option<Recipe>>,
    error: RefCell<Option<Box<Error>>>,
    failed_url: std::cell::OnceCell<Rc<str>>,
    /// Code called `createObject` and what it makes isn't complete yet.
    creating: Cell<bool>,
}

// A delegate can contain many implicit Components. Their shared document already
// has the URL, and creating an instance changes the status only on error.
impl Native for ComponentState {
    crate::renew!();

    fn read(&self, _: &Obj, slot: Slot) -> Value {
        match slot {
            component::STATUS => Value::Number(if self.error.borrow().is_some() { 3.0 } else { 1.0 }),
            component::URL => {
                let url = match self.recipe.borrow().as_ref() {
                    Some(Recipe::Object { doc, .. } | Recipe::Part { doc, .. }) => Some(doc.url().clone()),
                    Some(Recipe::Type(t)) => t.object.as_ref().map(|(d, _)| d.url().clone()),
                    None => self.failed_url.get().cloned(),
                };
                Value::Url(url.unwrap_or_default())
            }
            _ => Value::Undefined,
        }
    }
}

/// A component that makes what `recipe` says.
pub fn component(engine: &Engine, recipe: Recipe, parent: Option<&Obj>) -> Obj {
    component_in(engine, recipe, parent, None)
}

/// The same, for a type whose names are looked up in `within` after its own.
pub fn component_in(engine: &Engine, recipe: Recipe, parent: Option<&Obj>, within: Option<&Ctx>) -> Obj {
    #[cfg(feature = "delegate-profile")]
    if matches!(recipe, Recipe::Object { .. }) {
        crate::delegate_profile::count(|c| c.implicit_components += 1);
    }
    let c = component_shell(engine, parent, within);
    set_recipe(&c, recipe);
    c
}

// Failed loads still belong to the caller, which can inspect and destroy them.
fn component_shell(engine: &Engine, parent: Option<&Obj>, within: Option<&Ctx>) -> Obj {
    let c = Obj::of(engine, &COMPONENT);
    if let Some(within) = within {
        c.set_ctx(within);
    }
    c.set_parent(parent);
    c
}

pub fn set_recipe(c: &Obj, recipe: Recipe) {
    let Some(s) = c.state::<ComponentState>() else { return };
    *s.recipe.borrow_mut() = Some(recipe);
}

/// A component for a document. One that can't be loaded holds the reason.
pub fn component_from_url(engine: &Engine, url: &str, parent: Option<&Obj>, within: Option<&Ctx>) -> Obj {
    match engine.load(url) {
        Ok(ty) => component_in(engine, Recipe::Type(ty), parent, within),
        Err(errors) => {
            let c = component_shell(engine, parent, within);
            if let Some(s) = c.state::<ComponentState>() {
                let _ = s.failed_url.set(Rc::from(url));
                *s.error.borrow_mut() = errors.into_iter().reduce(Error::and).map(Box::new);
            }
            c
        }
    }
}

pub fn recipe(c: &Obj) -> Result<Recipe, Error> {
    let s = c.state::<ComponentState>().ok_or_else(|| Error::new("Not a component"))?;
    let recipe = s.recipe.borrow().clone();
    recipe.ok_or_else(|| s.error.borrow().as_deref().cloned().unwrap_or_else(|| Error::new("Component is not ready")))
}

/// Where what a component makes is written.
pub(crate) fn written(c: &Obj) -> Option<(Rc<str>, dux_qml::unit::Pos)> {
    match &*c.state::<ComponentState>()?.recipe.borrow() {
        Some(Recipe::Object { doc, object, .. }) => Some((doc.url().clone(), doc.object_pos(*object))),
        _ => None,
    }
}

pub fn component_message(c: &Obj) -> Option<Error> {
    c.state::<ComponentState>()?.error.borrow().as_deref().cloned()
}

/// Starts an instance of a component. The caller sets what it has to, then finishes it.
pub fn begin(c: &Obj, parent: Option<&Obj>, extra: Option<&Obj>) -> Result<Making, Error> {
    Making::start(c.engine(), &recipe(c)?, parent, extra, c.ctx().as_ref())
}

/// An instance for a view. `extra` holds the names it can use, and gives its required properties their values. `first`
/// gets the object before anything in it runs.
pub fn make(c: &Obj, extra: Option<&Obj>, first: impl FnOnce(&Obj)) -> Result<Obj, Error> {
    let mut m = begin(c, None, extra)?;
    if let Some(e) = extra {
        crate::models::delegates::fill_required(&mut m, e, Default::default())?;
    }
    first(m.root());
    m.finish()
}

fn create(c: &Obj, args: &[Value]) -> Result<Option<Obj>, Error> {
    let parent = match args.first() {
        None | Some(Value::Undefined | Value::Null) => None,
        Some(Value::Object(p)) => Some(p.clone()),
        Some(_) => return Err(Error::new("createObject: parent is not an object")),
    };
    struct Creating<'a>(&'a Cell<bool>);
    impl Drop for Creating<'_> {
        fn drop(&mut self) {
            self.0.set(false);
        }
    }
    let state = c.state::<ComponentState>();
    if state.is_some_and(|s| s.creating.replace(true)) {
        let m = "QQmlComponent: Cannot create new component instance before completing the previous";
        c.engine().warn(&Error::new(m));
        return Ok(None);
    }
    let _creating = state.map(|s| Creating(&s.creating));
    if c.ctx().is_some_and(|c| c.has_ended()) {
        c.engine().warn(&Error::new("QQmlComponent: Cannot create a component in an invalid context"));
        return Ok(None);
    }
    let mut m = begin(c, None, None)?;
    if let Some(p) = &parent {
        adopt(m.root(), p);
    }
    let mut fine = true;
    if let Some(Value::Js(props)) = args.get(1) {
        let mut values = c.engine().js().entries(props);
        // Qt keeps them in a map on the way.
        values.sort_by(|(a, _), (b, _)| a.encode_utf16().cmp(b.encode_utf16()));
        fine = initial(&mut m, values);
    }
    let error = &state.unwrap().error;
    let refused = |e: Error| {
        c.engine().warn(&e);
        *error.borrow_mut() = Some(Box::new(e));
    };
    // Told while the object is still there.
    let Some(o) = m.finish_or(refused) else { return Ok(None) };
    if !fine {
        o.destroy();
        return Ok(None);
    }
    // Not before: its `Component.onCompleted` can't destroy it yet.
    o.keep(false);
    o.set_script_owned(parent.is_none());
    Ok(Some(o))
}

/// Sets the values given with `createObject`. `false` when one doesn't fit: there is no object then.
fn initial(m: &mut Making, values: Vec<(Rc<str>, Value)>) -> bool {
    values.into_iter().fold(true, |fine, (name, v)| {
        let done = init_path(m, &name, v, true);
        if let Err(Unfit::Value(_) | Unfit::Handler) = done {
            let what = Error::new(format!("Could not set initial property {name}"));
            let url = m.root().ty().object.as_ref().map(|(d, _)| d.url().clone());
            m.root().engine().warn(&match url {
                Some(u) => what.at(&u, dux_qml::unit::Pos::default()),
                None => what,
            });
        }
        if let Err(Unfit::Member(name)) = &done {
            m.root().engine().warn(&unknown_member(m.root(), name));
        }
        // A name nobody knows is let pass.
        matches!(done, Ok(()) | Err(Unfit::Name)) && fine
    })
}

/// Sets the values given with `incubateObject` or `setSource`, which make the object whatever they are. `by` is the
/// document that asked.
pub fn initial_for(m: &mut Making, values: Vec<(Rc<str>, Value)>, by: Option<&Rc<str>>) {
    for (name, v) in values {
        let e = match init_path(m, &name, v, false) {
            Ok(()) => continue,
            Err(Unfit::Value(e)) => scripted(m.root(), &e.message),
            Err(Unfit::Member(name)) => unknown_member(m.root(), &name),
            Err(Unfit::Name | Unfit::Handler) => unknown_member(m.root(), &name),
            Err(Unfit::Path) => {
                let e = Error::new(format!("Cannot resolve property \"{name}\"."));
                by.map_or(e.clone(), |by| e.at(by, dux_qml::unit::Pos::default()))
            }
        };
        m.root().engine().warn(&e);
    }
}

fn unknown_member(o: &Obj, name: &str) -> Error {
    scripted(o, &format!("Cannot assign to non-existent property \"{name}\""))
}

/// An error at the call that is running.
fn scripted(o: &Obj, message: &str) -> Error {
    let place = o.engine().script_places().into_iter().next();
    Error::new(format!("{}: Error: {message}", place.as_deref().unwrap_or("<Unknown File>")))
}

/// Why an initial property isn't set.
enum Unfit {
    Name,
    /// Of an object on the path.
    Member(String),
    Handler,
    /// It doesn't lead through objects.
    Path,
    Value(Error),
}

/// What `createObject` makes of a value for a number or a flag, where a script is less strict.
fn convert(e: &Engine, ty: &PropTy, v: Value) -> Result<Value, Unfit> {
    let bad = || Unfit::Value(Error::new("It doesn't fit"));
    let PropTy::Native(ty @ (Ty::Int | Ty::Real | Ty::Bool)) = ty else { return Ok(v) };
    let number = match (&v, ty) {
        (Value::String(s), Ty::Bool) => return Ok(Value::Bool(!matches!(&*s.to_lowercase(), "" | "0" | "false"))),
        (Value::Bool(_), Ty::Bool) => return Ok(v),
        (Value::Bool(b), _) => f64::from(*b),
        (Value::Number(n), _) => *n,
        (Value::String(s), Ty::Int) => s.trim().parse::<i32>().map_err(|_| bad())?.into(),
        (Value::String(s), _) => s.trim().parse().map_err(|_| bad())?,
        (Value::Js(r), _) if e.js().is_array(r) || e.js().is_plain(r) => return Err(bad()),
        // A binding, or what a script would refuse as well.
        (Value::Js(_), _) => return Ok(v),
        _ => return Err(bad()),
    };
    match ty {
        Ty::Int if number.is_nan() => Err(bad()),
        Ty::Int => Ok(Value::Number(number.round())),
        Ty::Bool => Ok(Value::Bool(number != 0.0 && !number.is_nan())),
        _ => Ok(Value::Number(number)),
    }
}

fn init_path(m: &mut Making, name: &str, mut v: Value, strict: bool) -> Result<(), Unfit> {
    let root = m.root().clone();
    let e = root.engine().clone();
    let Some((head, field)) = name.split_once('.') else {
        let Some(slot) = root.ty().slot(Atom::new(name)) else {
            return Err(if root.ty().handler_signal(name).is_some() { Unfit::Handler } else { Unfit::Name });
        };
        let info = &root.ty().props[slot];
        let is_list = matches!(info.ty, PropTy::ListOf(_) | PropTy::Native(Ty::List(_)));
        if strict {
            // One that doesn't fit is given all the same.
            m.supplied(slot);
            if !matches!(v, Value::Undefined) || !info.has(crate::types::flag::RESET) {
                v = convert(&e, &info.ty, v)?;
            }
        }
        let given = v.as_object().filter(|_| strict && matches!(info.ty, PropTy::Native(Ty::Var)));
        let done = match &v {
            // `Qt.binding` works here too.
            Value::Js(_) => m.init_with(slot, |root| e.js().assign(root, slot, v)),
            _ => m.init(slot, v),
        };
        if let Some(o) = given {
            // Qt has no guard on this way in, on all others it has.
            root.hold_untold(slot, &o);
        }
        return if is_list { Ok(()) } else { done.map_err(Unfit::Value) };
    };
    let slot = root.ty().slot(Atom::new(head)).ok_or(Unfit::Path)?;
    let known = match root.get(slot) {
        Value::Object(o) if o.ty().slot(Atom::new(field)).is_some() => true,
        Value::Object(_) if matches!(root.ty().props[slot].ty, PropTy::Native(Ty::Group(_))) => return Ok(()),
        Value::Object(_) => return Err(Unfit::Member(field.into())),
        Value::Null | Value::Undefined | Value::Number(_) | Value::Bool(_) | Value::String(_) => false,
        _ if field.is_empty() || field.starts_with('.') => false,
        // Unknown ones of a value are let pass.
        old if crate::valuetype::get(&old, Atom::new(field)).is_none() => return Ok(()),
        _ => true,
    };
    if !known {
        return Err(Unfit::Path);
    }
    if strict
        && let Value::Object(o) = root.get(slot)
        && let Some(slot) = o.ty().slot(Atom::new(field))
    {
        v = convert(&e, &o.ty().props[slot].ty, v)?;
    }
    root.write_field(slot, Atom::new(field), v).map_err(Unfit::Value)
}

/// Gives an object made by code its parent. Items also get a visual one, through their own type.
pub fn adopt(o: &Obj, parent: &Obj) {
    o.set_parent(Some(parent));
    o.adopted(parent);
}

fn component_create(c: &Obj, args: &[Value]) -> R {
    let Some(s) = c.state::<ComponentState>() else { return Ok(Value::Null) };
    let loaded = s.recipe.borrow().is_some();
    if loaded {
        // What went wrong with the last one doesn't count any more.
        s.error.take();
    }
    match create(c, args) {
        Ok(o) => Ok(Value::object(o)),
        Err(e) => {
            c.engine().warn(&e);
            if loaded {
                *s.error.borrow_mut() = Some(Box::new(e));
            }
            Ok(Value::Null)
        }
    }
}

class! {
    /// What `incubateObject` gives.
    pub INCUBATOR "QmlIncubatorObject": QT_OBJECT, mod incubator {
        kind: Kind::Abstract("");
        state: |_| Rc::new(IncubatorState::default());
        props {
            STATUS "status": Ty::Int, flag::READONLY;
            OBJECT "object": Ty::Object(""), flag::READONLY;
            ON_STATUS "onStatusChanged": Ty::Var;
        }
        methods {
            "forceCompletion" => |o, _| {
                let i = o.state::<IncubatorState>().and_then(|s| s.0.borrow().clone());
                if let Some(i) = i {
                    i.force();
                }
                Ok(Value::Undefined)
            };
        }
    }
}

#[derive(Default)]
struct IncubatorState(RefCell<Option<Incubator>>);

impl Native for IncubatorState {}

fn component_incubate(c: &Obj, args: &[Value]) -> R {
    let engine = c.engine();
    let parent = match args.first() {
        None | Some(Value::Undefined | Value::Null) => None,
        Some(Value::Object(p)) => Some(p.clone()),
        Some(_) => return Err(Error::new("incubateObject: parent is not an object")),
    };
    let values = if let Some(Value::Js(r)) = args.get(1) { engine.js().entries(r) } else { Vec::new() };
    let mode = if args.get(2).is_some_and(|m| m.number() == 1.0) { Mode::Nested } else { Mode::Later };
    if let Err(e) = recipe(c) {
        engine.warn(&e);
        return Ok(Value::Null);
    }
    let i = Obj::of(engine, &INCUBATOR);
    i.set_script_owned(true);
    i.set(incubator::STATUS, 2.0);
    let (component, given) = (c.clone(), parent.clone());
    let start = move || {
        let mut m = begin(&component, None, None)?;
        if let Some(p) = &given {
            adopt(m.root(), p);
        }
        initial_for(&mut m, values, component.ctx().as_ref().map(|c| c.doc().url()));
        Ok(m)
    };
    // Keeps the object code has for as long as something is to happen to it.
    let shown = i.clone();
    let done = move |r: Result<Obj, Error>| {
        let status = match r {
            Ok(o) => {
                o.keep(false);
                o.set_script_owned(parent.is_none());
                shown.set(incubator::OBJECT, o);
                1.0
            }
            // Its status is all that is heard of it.
            Err(_) => 3.0,
        };
        shown.set(incubator::STATUS, status);
        let f = shown.get(incubator::ON_STATUS);
        if shown.engine().js().is_function(&f) {
            shown.engine().run(&f, &Value::Object(shown.clone()), &[Value::Number(status)]);
        }
        if let Some(s) = shown.state::<IncubatorState>() {
            s.0.take();
        }
    };
    let made = engine.incubate(mode, start, done);
    if made.status() == crate::incubate::Status::Loading
        && let Some(s) = i.state::<IncubatorState>()
    {
        *s.0.borrow_mut() = Some(made);
    }
    Ok(Value::Object(i))
}

fn component_error(c: &Obj, _: &[Value]) -> R {
    let e = component_message(c);
    Ok(Value::str(e.map(|e| format!("{e}\n")).unwrap_or_default()))
}

// Timer

class! {
    pub TIMER "Timer": QT_OBJECT, mod timer {
        state: |_| Rc::new(TimerState::default());
        props {
            INTERVAL "interval": Ty::Int => Def::Num(1000.0);
            RUNNING "running": Ty::Bool;
            REPEAT "repeat": Ty::Bool;
            TRIGGERED_ON_START "triggeredOnStart": Ty::Bool;
            PARENT "parent": Ty::Object(""), flag::READONLY | flag::CONSTANT | flag::COMPUTED;
        }
        signals { TRIGGERED "triggered"; }
        methods {
            "start()" => |o, _| set_running(o, true);
            "stop()" => |o, _| set_running(o, false);
            "restart()" => |o, _| { set_running(o, false)?; set_running(o, true) };
        }
    }
}

#[derive(Default)]
struct TimerState {
    pending: Cell<Option<u64>>,
    due: Cell<Option<Instant>>,
    /// Tells the current wait from ones that were given up.
    turn: Cell<u64>,
    /// The engine's turn it was started in.
    began: Cell<u64>,
    /// A trigger for the start is on its way.
    starting: Cell<bool>,
}

fn set_running(o: &Obj, on: bool) -> R {
    o.assign(timer::RUNNING, Value::Bool(on))?;
    Ok(Value::Undefined)
}

impl TimerState {
    fn update(&self, o: &Obj) {
        self.due.set(None);
        self.wait(o);
    }

    /// Whether it is told is decided a turn later: it may be stopped by then, or have the flag only then.
    fn start_trigger(&self, o: &Obj, starts: bool) {
        let wanted = |o: &Obj| o.flag(timer::RUNNING) && o.flag(timer::TRIGGERED_ON_START);
        let now = o.engine().turns();
        if starts && o.flag(timer::RUNNING) {
            self.began.set(now);
        }
        if !wanted(o) || self.began.get() != now || self.starting.replace(true) {
            return;
        }
        let me = o.downgrade();
        o.engine().later(move || {
            let Some(o) = me.upgrade() else { return };
            if o.state::<Self>().is_some_and(|s| s.starting.replace(false)) && !o.is_ending() && wanted(&o) {
                o.emit(timer::TRIGGERED, &[]);
            }
        });
    }

    fn wait(&self, o: &Obj) {
        if let Some(id) = self.pending.take() {
            o.engine().cancel(id);
        }
        self.turn.set(self.turn.get() + 1);
        if !o.is_complete() || !o.flag(timer::RUNNING) {
            return;
        }
        let interval = o.num(timer::INTERVAL);
        // Qt repeats an animation without a length forever, and is never done with the first round.
        if interval < 0.0 || interval == 0.0 && o.flag(timer::REPEAT) {
            return;
        }
        let me = o.downgrade();
        let wait = Duration::from_millis(interval as u64);
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        let fire = move || {
            let Some(o) = me.upgrade() else { return };
            let Some(s) = o.state::<Self>().filter(|s| s.turn.get() == turn) else { return };
            s.pending.set(None);
            o.trace_timer(interval as u64);
            if o.flag(timer::REPEAT) {
                s.wait(&o);
                return o.emit(timer::TRIGGERED, &[]);
            }
            // The handler finds it stopped, and those who watch `running` hear of it after.
            o.set_quiet(timer::RUNNING, false);
            o.emit(timer::TRIGGERED, &[]);
            if !o.is_destroyed() && !o.flag(timer::RUNNING) {
                o.announce(timer::RUNNING);
            }
        };
        if wait.is_zero() {
            o.engine().later(fire);
            return;
        }
        // Being late once must not move all that follow.
        let now = Instant::now();
        let next = self.due.get().and_then(|last| last.checked_add(wait)).filter(|next| *next > now);
        let Some(due) = next.or_else(|| now.checked_add(wait)) else { return };
        self.due.set(Some(due));
        self.pending.set(Some(o.engine().at(due, slack(wait), move |_| fire())));
    }
}

impl Native for TimerState {
    crate::renew!();

    fn read(&self, o: &Obj, _: Slot) -> Value {
        o.parent().map_or(Value::Null, Value::Object)
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if matches!(slot, timer::RUNNING | timer::INTERVAL | timer::REPEAT) {
            self.update(o);
        }
        if o.is_complete() && matches!(slot, timer::RUNNING | timer::TRIGGERED_ON_START) {
            self.start_trigger(o, slot == timer::RUNNING);
        }
    }

    fn complete(&self, o: &Obj) {
        self.update(o);
        self.start_trigger(o, true);
    }

    fn destroyed(&self, o: &Obj) {
        if let Some(id) = self.pending.take() {
            o.engine().cancel(id);
        }
    }
}

// Connections

class! {
    pub CONNECTIONS "Connections": QT_OBJECT, mod connections {
        state: |_| Rc::new(ConnectionsState::default());
        custom: true;
        props {
            TARGET "target": Ty::Object("") => Def::Undefined;
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            IGNORE_UNKNOWN "ignoreUnknownSignals": Ty::Bool;
        }
    }
}

#[derive(Default)]
struct ConnectionsState {
    /// Handlers in the old form, `onClicked: ...`.
    old: RefCell<Vec<(Atom, Rc<Scope>, u32)>>,
    made: RefCell<Vec<(WeakObj, u64)>>,
}

impl ConnectionsState {
    fn disconnect(&self) {
        for (target, id) in self.made.take() {
            target.disconnect(id);
        }
    }

    fn connect(&self, o: &Obj) {
        self.disconnect();
        if !o.is_complete() || !o.flag(connections::ENABLED) {
            return;
        }
        let target = match o.get(connections::TARGET) {
            Value::Undefined => o.parent(),
            v => v.as_object(),
        };
        let Some(target) = target else { return };
        let unknown = |name: Atom| {
            if !o.flag(connections::IGNORE_UNKNOWN) {
                let e = Error::new(format!(
                    "QML Connections: Detected function \"{name}\" in Connections element. This is probably intended \
                     to be a signal handler but no signal of the target matches the name."
                ));
                o.engine().warn(&match o.ty().object.as_ref() {
                    Some((d, i)) => e.at(d.url(), d.object_pos(*i)),
                    None => e,
                });
            }
        };
        let mut made = Vec::new();
        for (name, scope, func) in self.old.borrow().iter() {
            match target.ty().handler_signal(name.str()) {
                Some(s) => made.push(target.connect(s, Handler::Qml { scope: scope.clone(), func: *func })),
                None => unknown(*name),
            }
        }
        for (i, m) in o.ty().methods.iter().enumerate() {
            let name = m.name();
            if !matches!(m, crate::types::MethodInfo::Qml { .. }) || !name.str().starts_with("on") {
                continue;
            }
            let Some(s) = target.ty().handler_signal(name.str()) else {
                unknown(name);
                continue;
            };
            made.push(target.connect_method(s, o, i as u32));
        }
        *self.made.borrow_mut() = made.into_iter().map(|id| (target.downgrade(), id)).collect();
    }
}

impl Native for ConnectionsState {
    crate::renew!();

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if matches!(slot, connections::TARGET | connections::ENABLED) {
            self.connect(o);
        }
    }

    fn complete(&self, o: &Obj) {
        self.connect(o);
    }

    fn destroyed(&self, _: &Obj) {
        self.disconnect();
    }

    fn custom(&self, o: &Obj, name: Atom, value: CustomValue) {
        match value {
            CustomValue::Script { scope, func } if name.str().starts_with("on") => {
                self.old.borrow_mut().push((name, scope, func));
            }
            _ => o.engine().warn(&Error::new(format!("Cannot assign to non-existent property \"{name}\""))),
        }
    }
}

// Qt

class! {
    pub QT "Qt": QT_OBJECT, mod qt {
        kind: Kind::Singleton;
        state: |_| Rc::new(QtState::default());
        props {
            PLATFORM "platform": Ty::Object(""), flag::CONSTANT;
            APPLICATION "application": Ty::Object(""), flag::CONSTANT;
            HINTS "styleHints": Ty::Object(""), flag::CONSTANT;
            UI_LANGUAGE "uiLanguage": Ty::String;
            INPUT_METHOD "inputMethod": Ty::Object(""), flag::CONSTANT;
        }
        signals { QUIT "quitRequested"("code"); }
        methods {
            "url(QUrl)" => |_, a| Ok(a[0].clone());
            "md5(QString)" => crate::qt_api::md5;
            "btoa(QVariantList)(QByteArray)(QString)" => |o,a| crate::qt_api::base64(o,a,true);
            "atob(QVariantList)(QByteArray)(QString)" => |o,a| crate::qt_api::base64(o,a,false);
            "enumStringToValue(QJSManagedValue,QString)" => |_,a| crate::qt_api::enumeration(a,0);
            "enumValueToString(QJSManagedValue,double)" => |_,a| crate::qt_api::enumeration(a,1);
            "enumValueToStrings(QJSManagedValue,double)" => |_,a| crate::qt_api::enumeration(a,2);
            "fontFamilies()" => crate::qt_api::families;
            "escapeHtml(QString)" => qt_values::escape;
            "openUrlExternally(QUrl)" => crate::qt_api::open;
            "include(QString)(QString,QJSValue)" => crate::qt_api::include;
            "locale(QString)()" => crate::locale::make;
            "formatDate(QString)(QString,QLocale)(QString,QLocale,QLocale::FormatType)(QDateTime)(QDateTime,QLocale)(QDateTime,QLocale,QLocale::FormatType)(QDate)(QDate,QLocale)(QDate,QLocale,QLocale::FormatType)(QString,Qt::DateFormat)(QDateTime,Qt::DateFormat)(QDate,Qt::DateFormat)(QString,QString)(QDateTime,QString)(QDate,QString)" => |o,a| crate::civil::qt(o.engine(),a,0);
            "formatTime(QString)(QString,QLocale)(QString,QLocale,QLocale::FormatType)(QDateTime)(QDateTime,QLocale)(QDateTime,QLocale,QLocale::FormatType)(QTime)(QTime,QLocale)(QTime,QLocale,QLocale::FormatType)(QString,Qt::DateFormat)(QDateTime,Qt::DateFormat)(QTime,Qt::DateFormat)(QString,QString)(QDateTime,QString)(QTime,QString)" => |o,a| crate::civil::qt(o.engine(),a,1);
            "formatDateTime(QString)(QString,QLocale)(QString,QLocale,QLocale::FormatType)(QDateTime)(QDateTime,QLocale)(QDateTime,QLocale,QLocale::FormatType)(QString,Qt::DateFormat)(QDateTime,Qt::DateFormat)(QString,QString)(QDateTime,QString)" => |o,a| crate::civil::qt(o.engine(),a,2);
            "rgba(double,double,double)(double,double,double,double)" => |_, a| qt_values::channels(a, color::clamped);
            "hsva(double,double,double)(double,double,double,double)" => |_, a| qt_values::hue_channels(a, color::from_hsv);
            "hsla(double,double,double)(double,double,double,double)" => |_, a| qt_values::hue_channels(a, color::from_hsl);
            "color(QString)" => qt_values::color;
            "colorEqual(QVariant,QVariant)" => qt_values::color_equal;
            "lighter(QJSValue)(QJSValue,double)" => |o, a| qt_values::of_color(o, a, "lighter");
            "darker(QJSValue)(QJSValue,double)" => |o, a| qt_values::of_color(o, a, "darker");
            "alpha(QJSValue,double)" => |o, a| qt_values::of_color(o, a, "alpha");
            "tint(QJSValue,QJSValue)" => |o, a| qt_values::of_color(o, a, "tint");
            "point(double,double)" => |_, a| Ok(Value::Point(Point::new(d(a, 0), d(a, 1))));
            "size(double,double)" => |_, a| Ok(Value::Size(Size::new(d(a, 0), d(a, 1))));
            "rect(double,double,double,double)" => |_, a| Ok(Value::rect(Rect::new(d(a, 0), d(a, 1), d(a, 2), d(a, 3))));
            "vector2d(double,double)" => |_, a| Ok(Value::Vec2([n(a, 0), n(a, 1)]));
            "vector3d(double,double,double)" => |_, a| Ok(Value::Vec3([n(a, 0), n(a, 1), n(a, 2)]));
            "vector4d(double,double,double,double)" => |_, a| Ok(Value::Vec4([n(a, 0), n(a, 1), n(a, 2), n(a, 3)]));
            "quaternion(double,double,double,double)" => |_, a| Ok(Value::Quat([n(a, 0), n(a, 1), n(a, 2), n(a, 3)]));
            "matrix4x4(QJSValue)(double,double,double,double,double,double,double,double,double,double,double,double,double,double,double,double)()" => qt_values::matrix;
            "font(QJSValue)" => qt_values::font;
            "binding(QJSValue)" => qt_binding;
            "callLater" => qt_call_later;
            "createComponent(QString,QString)(QString,QString,QQmlComponent::CompilationMode)(QString,QString,QQmlComponent::CompilationMode,QObject*)(QString,QString,QObject*)(QUrl)(QUrl,QQmlComponent::CompilationMode)(QUrl,QQmlComponent::CompilationMode,QObject*)(QUrl,QObject*)" => qt_create_component;
            "createQmlObject(QString,QObject*)(QString,QObject*,QUrl)" => qt_create_object;
            "resolvedUrl(QUrl,QObject*)(QUrl)" => qt_resolved_url;
            "isQtObject(QJSValue)" => |_, a| Ok(Value::Bool(matches!(a.first(), Some(Value::Object(_)))));
            "quit()" => |o, _| { o.emit(qt::QUIT, &[Value::Number(0.0)]); Ok(Value::Undefined) };
            "exit(int)" => |o, a| { o.emit(qt::QUIT, &[Value::Number(d(a, 0))]); Ok(Value::Undefined) };
        }
        enums {
            "ItemDataRole" {
                DisplayRole=0, DecorationRole=1, EditRole=2, ToolTipRole=3, StatusTipRole=4,
                WhatsThisRole=5, FontRole=6, TextAlignmentRole=7, BackgroundRole=8, ForegroundRole=9,
                CheckStateRole=10, AccessibleTextRole=11, AccessibleDescriptionRole=12, SizeHintRole=13,
                InitialSortOrderRole=14, DisplayPropertyRole=27, DecorationPropertyRole=28,
                ToolTipPropertyRole=29, StatusTipPropertyRole=30, WhatsThisPropertyRole=31, UserRole=256
            }
            "MatchFlag" {
                MatchExactly = 0, MatchContains = 1, MatchStartsWith = 2, MatchEndsWith = 3,
                MatchRegularExpression = 4, MatchWildcard = 5, MatchFixedString = 8, MatchTypeMask = 15,
                MatchCaseSensitive = 16, MatchWrap = 32, MatchRecursive = 64
            }
            "LoadingMode" { Asynchronous = 0, Synchronous = 1 }
            "AlignmentFlag" {
                AlignLeft = 1, AlignRight = 2, AlignHCenter = 4, AlignJustify = 8, AlignAbsolute = 16,
                AlignHorizontal_Mask = 31, AlignVertical_Mask = 480, AlignTop = 32, AlignBottom = 64, AlignVCenter = 128, AlignBaseline = 256, AlignCenter = 132,
            }
            "Orientation" { Horizontal = 1, Vertical = 2 }
            "LayoutDirection" { LeftToRight = 0, RightToLeft = 1, LayoutDirectionAuto = 2 }
            "MouseButton" {
                NoButton = 0, LeftButton = 1, RightButton = 2, MiddleButton = 4, BackButton = 8, ForwardButton = 16,
                AllButtons = 134217727,
            }
            "MouseEventSource" {
                MouseEventNotSynthesized = 0, MouseEventSynthesizedBySystem = 1,
                MouseEventSynthesizedByQt = 2, MouseEventSynthesizedByApplication = 3,
            }
            "KeyboardModifier" {
                NoModifier = 0, ShiftModifier = 0x0200_0000, ControlModifier = 0x0400_0000, AltModifier = 0x0800_0000,
                MetaModifier = 0x1000_0000, KeypadModifier = 0x2000_0000, GroupSwitchModifier = 0x4000_0000,
                KeyboardModifierMask = -0x0200_0000,
            }
            "CursorShape" {
                ArrowCursor = 0, UpArrowCursor = 1, CrossCursor = 2, WaitCursor = 3, IBeamCursor = 4,
                SizeVerCursor = 5, SizeHorCursor = 6, SizeBDiagCursor = 7, SizeFDiagCursor = 8, SizeAllCursor = 9,
                BlankCursor = 10, SplitVCursor = 11, SplitHCursor = 12, PointingHandCursor = 13, ForbiddenCursor = 14,
                WhatsThisCursor = 15, BusyCursor = 16, OpenHandCursor = 17, ClosedHandCursor = 18,
                DragCopyCursor = 19, DragMoveCursor = 20, DragLinkCursor = 21,
            }
            "Key" {
                Key_Space = 32, Key_Exclam = 33, Key_QuoteDbl = 34, Key_NumberSign = 35, Key_Dollar = 36,
                Key_Percent = 37, Key_Ampersand = 38, Key_Apostrophe = 39, Key_ParenLeft = 40, Key_ParenRight = 41,
                Key_Asterisk = 42, Key_Plus = 43, Key_Comma = 44, Key_Minus = 45, Key_Period = 46, Key_Slash = 47,
                Key_0 = 48, Key_1 = 49, Key_2 = 50, Key_3 = 51, Key_4 = 52, Key_5 = 53, Key_6 = 54, Key_7 = 55,
                Key_8 = 56, Key_9 = 57, Key_Colon = 58, Key_Semicolon = 59, Key_Less = 60, Key_Equal = 61,
                Key_Greater = 62, Key_Question = 63, Key_At = 64, Key_A = 65, Key_B = 66, Key_C = 67, Key_D = 68,
                Key_E = 69, Key_F = 70, Key_G = 71, Key_H = 72, Key_I = 73, Key_J = 74, Key_K = 75, Key_L = 76,
                Key_M = 77, Key_N = 78, Key_O = 79, Key_P = 80, Key_Q = 81, Key_R = 82, Key_S = 83, Key_T = 84,
                Key_U = 85, Key_V = 86, Key_W = 87, Key_X = 88, Key_Y = 89, Key_Z = 90, Key_BracketLeft = 91,
                Key_Backslash = 92, Key_BracketRight = 93, Key_AsciiCircum = 94, Key_Underscore = 95,
                Key_QuoteLeft = 96, Key_BraceLeft = 123, Key_Bar = 124, Key_BraceRight = 125, Key_AsciiTilde = 126,
                Key_nobreakspace = 160, Key_exclamdown = 161, Key_cent = 162, Key_sterling = 163, Key_currency = 164,
                Key_yen = 165, Key_brokenbar = 166, Key_section = 167, Key_diaeresis = 168, Key_copyright = 169,
                Key_ordfeminine = 170, Key_guillemotleft = 171, Key_notsign = 172, Key_hyphen = 173,
                Key_registered = 174, Key_macron = 175, Key_degree = 176, Key_plusminus = 177, Key_twosuperior = 178,
                Key_threesuperior = 179, Key_acute = 180, Key_micro = 181, Key_paragraph = 182,
                Key_periodcentered = 183, Key_cedilla = 184, Key_onesuperior = 185, Key_masculine = 186,
                Key_guillemotright = 187, Key_onequarter = 188, Key_onehalf = 189, Key_threequarters = 190,
                Key_questiondown = 191, Key_Agrave = 192, Key_Aacute = 193, Key_Acircumflex = 194, Key_Atilde = 195,
                Key_Adiaeresis = 196, Key_Aring = 197, Key_AE = 198, Key_Ccedilla = 199, Key_Egrave = 200,
                Key_Eacute = 201, Key_Ecircumflex = 202, Key_Ediaeresis = 203, Key_Igrave = 204, Key_Iacute = 205,
                Key_Icircumflex = 206, Key_Idiaeresis = 207, Key_ETH = 208, Key_Ntilde = 209, Key_Ograve = 210,
                Key_Oacute = 211, Key_Ocircumflex = 212, Key_Otilde = 213, Key_Odiaeresis = 214, Key_multiply = 215,
                Key_Ooblique = 216, Key_Ugrave = 217, Key_Uacute = 218, Key_Ucircumflex = 219, Key_Udiaeresis = 220,
                Key_Yacute = 221, Key_THORN = 222, Key_ssharp = 223, Key_division = 247, Key_ydiaeresis = 255,
                Key_Escape = 0x0100_0000, Key_Tab = 0x0100_0001, Key_Backtab = 0x0100_0002,
                Key_Backspace = 0x0100_0003, Key_Return = 0x0100_0004, Key_Enter = 0x0100_0005,
                Key_Insert = 0x0100_0006, Key_Delete = 0x0100_0007, Key_Pause = 0x0100_0008, Key_Print = 0x0100_0009,
                Key_SysReq = 0x0100_000a, Key_Clear = 0x0100_000b, Key_Home = 0x0100_0010, Key_End = 0x0100_0011,
                Key_Left = 0x0100_0012, Key_Up = 0x0100_0013, Key_Right = 0x0100_0014, Key_Down = 0x0100_0015,
                Key_PageUp = 0x0100_0016, Key_PageDown = 0x0100_0017, Key_Shift = 0x0100_0020,
                Key_Control = 0x0100_0021, Key_Meta = 0x0100_0022, Key_Alt = 0x0100_0023, Key_CapsLock = 0x0100_0024,
                Key_NumLock = 0x0100_0025, Key_ScrollLock = 0x0100_0026, Key_F1 = 0x0100_0030, Key_F2 = 0x0100_0031,
                Key_F3 = 0x0100_0032, Key_F4 = 0x0100_0033, Key_F5 = 0x0100_0034, Key_F6 = 0x0100_0035,
                Key_F7 = 0x0100_0036, Key_F8 = 0x0100_0037, Key_F9 = 0x0100_0038, Key_F10 = 0x0100_0039,
                Key_F11 = 0x0100_003a, Key_F12 = 0x0100_003b, Key_F13 = 0x0100_003c, Key_F14 = 0x0100_003d,
                Key_F15 = 0x0100_003e, Key_F16 = 0x0100_003f, Key_F17 = 0x0100_0040, Key_F18 = 0x0100_0041,
                Key_F19 = 0x0100_0042, Key_F20 = 0x0100_0043, Key_F21 = 0x0100_0044, Key_F22 = 0x0100_0045,
                Key_F23 = 0x0100_0046, Key_F24 = 0x0100_0047, Key_F25 = 0x0100_0048, Key_F26 = 0x0100_0049,
                Key_F27 = 0x0100_004a, Key_F28 = 0x0100_004b, Key_F29 = 0x0100_004c, Key_F30 = 0x0100_004d,
                Key_F31 = 0x0100_004e, Key_F32 = 0x0100_004f, Key_F33 = 0x0100_0050, Key_F34 = 0x0100_0051,
                Key_F35 = 0x0100_0052, Key_Super_L = 0x0100_0053, Key_Super_R = 0x0100_0054, Key_Menu = 0x0100_0055,
                Key_Hyper_L = 0x0100_0056, Key_Hyper_R = 0x0100_0057, Key_Help = 0x0100_0058,
                Key_Direction_L = 0x0100_0059, Key_Direction_R = 0x0100_0060, Key_AltGr = 0x0100_1103,
                Key_Multi_key = 0x0100_1120, Key_Codeinput = 0x0100_1137, Key_SingleCandidate = 0x0100_113c,
                Key_MultipleCandidate = 0x0100_113d, Key_PreviousCandidate = 0x0100_113e,
                Key_Mode_switch = 0x0100_117e, Key_Kanji = 0x0100_1121, Key_Muhenkan = 0x0100_1122,
                Key_Henkan = 0x0100_1123, Key_Romaji = 0x0100_1124, Key_Hiragana = 0x0100_1125,
                Key_Katakana = 0x0100_1126, Key_Hiragana_Katakana = 0x0100_1127, Key_Zenkaku = 0x0100_1128,
                Key_Hankaku = 0x0100_1129, Key_Zenkaku_Hankaku = 0x0100_112a, Key_Touroku = 0x0100_112b,
                Key_Massyo = 0x0100_112c, Key_Kana_Lock = 0x0100_112d, Key_Kana_Shift = 0x0100_112e,
                Key_Eisu_Shift = 0x0100_112f, Key_Eisu_toggle = 0x0100_1130, Key_Hangul = 0x0100_1131,
                Key_Hangul_Start = 0x0100_1132, Key_Hangul_End = 0x0100_1133, Key_Hangul_Hanja = 0x0100_1134,
                Key_Hangul_Jamo = 0x0100_1135, Key_Hangul_Romaja = 0x0100_1136, Key_Hangul_Jeonja = 0x0100_1138,
                Key_Hangul_Banja = 0x0100_1139, Key_Hangul_PreHanja = 0x0100_113a, Key_Hangul_PostHanja = 0x0100_113b,
                Key_Hangul_Special = 0x0100_113f, Key_Dead_Grave = 0x0100_1250, Key_Dead_Acute = 0x0100_1251,
                Key_Dead_Circumflex = 0x0100_1252, Key_Dead_Tilde = 0x0100_1253, Key_Dead_Macron = 0x0100_1254,
                Key_Dead_Breve = 0x0100_1255, Key_Dead_Abovedot = 0x0100_1256, Key_Dead_Diaeresis = 0x0100_1257,
                Key_Dead_Abovering = 0x0100_1258, Key_Dead_Doubleacute = 0x0100_1259, Key_Dead_Caron = 0x0100_125a,
                Key_Dead_Cedilla = 0x0100_125b, Key_Dead_Ogonek = 0x0100_125c, Key_Dead_Iota = 0x0100_125d,
                Key_Dead_Voiced_Sound = 0x0100_125e, Key_Dead_Semivoiced_Sound = 0x0100_125f,
                Key_Dead_Belowdot = 0x0100_1260, Key_Dead_Hook = 0x0100_1261, Key_Dead_Horn = 0x0100_1262,
                Key_Dead_Stroke = 0x0100_1263, Key_Dead_Abovecomma = 0x0100_1264,
                Key_Dead_Abovereversedcomma = 0x0100_1265, Key_Dead_Doublegrave = 0x0100_1266,
                Key_Dead_Belowring = 0x0100_1267, Key_Dead_Belowmacron = 0x0100_1268,
                Key_Dead_Belowcircumflex = 0x0100_1269, Key_Dead_Belowtilde = 0x0100_126a,
                Key_Dead_Belowbreve = 0x0100_126b, Key_Dead_Belowdiaeresis = 0x0100_126c,
                Key_Dead_Invertedbreve = 0x0100_126d, Key_Dead_Belowcomma = 0x0100_126e,
                Key_Dead_Currency = 0x0100_126f, Key_Dead_a = 0x0100_1280, Key_Dead_A = 0x0100_1281,
                Key_Dead_e = 0x0100_1282, Key_Dead_E = 0x0100_1283, Key_Dead_i = 0x0100_1284,
                Key_Dead_I = 0x0100_1285, Key_Dead_o = 0x0100_1286, Key_Dead_O = 0x0100_1287,
                Key_Dead_u = 0x0100_1288, Key_Dead_U = 0x0100_1289, Key_Dead_Small_Schwa = 0x0100_128a,
                Key_Dead_Capital_Schwa = 0x0100_128b, Key_Dead_Greek = 0x0100_128c, Key_Dead_Lowline = 0x0100_1290,
                Key_Dead_Aboveverticalline = 0x0100_1291, Key_Dead_Belowverticalline = 0x0100_1292,
                Key_Dead_Longsolidusoverlay = 0x0100_1293, Key_Back = 0x0100_0061, Key_Forward = 0x0100_0062,
                Key_Stop = 0x0100_0063, Key_Refresh = 0x0100_0064, Key_VolumeDown = 0x0100_0070,
                Key_VolumeMute = 0x0100_0071, Key_VolumeUp = 0x0100_0072, Key_BassBoost = 0x0100_0073,
                Key_BassUp = 0x0100_0074, Key_BassDown = 0x0100_0075, Key_TrebleUp = 0x0100_0076,
                Key_TrebleDown = 0x0100_0077, Key_MediaPlay = 0x0100_0080, Key_MediaStop = 0x0100_0081,
                Key_MediaPrevious = 0x0100_0082, Key_MediaNext = 0x0100_0083, Key_MediaRecord = 0x0100_0084,
                Key_MediaPause = 0x0100_0085, Key_MediaTogglePlayPause = 0x0100_0086, Key_HomePage = 0x0100_0090,
                Key_Favorites = 0x0100_0091, Key_Search = 0x0100_0092, Key_Standby = 0x0100_0093,
                Key_OpenUrl = 0x0100_0094, Key_LaunchMail = 0x0100_00a0, Key_LaunchMedia = 0x0100_00a1,
                Key_Launch0 = 0x0100_00a2, Key_Launch1 = 0x0100_00a3, Key_Launch2 = 0x0100_00a4,
                Key_Launch3 = 0x0100_00a5, Key_Launch4 = 0x0100_00a6, Key_Launch5 = 0x0100_00a7,
                Key_Launch6 = 0x0100_00a8, Key_Launch7 = 0x0100_00a9, Key_Launch8 = 0x0100_00aa,
                Key_Launch9 = 0x0100_00ab, Key_LaunchA = 0x0100_00ac, Key_LaunchB = 0x0100_00ad,
                Key_LaunchC = 0x0100_00ae, Key_LaunchD = 0x0100_00af, Key_LaunchE = 0x0100_00b0,
                Key_LaunchF = 0x0100_00b1, Key_MonBrightnessUp = 0x0100_00b2, Key_MonBrightnessDown = 0x0100_00b3,
                Key_KeyboardLightOnOff = 0x0100_00b4, Key_KeyboardBrightnessUp = 0x0100_00b5,
                Key_KeyboardBrightnessDown = 0x0100_00b6, Key_PowerOff = 0x0100_00b7, Key_WakeUp = 0x0100_00b8,
                Key_Eject = 0x0100_00b9, Key_ScreenSaver = 0x0100_00ba, Key_WWW = 0x0100_00bb, Key_Memo = 0x0100_00bc,
                Key_LightBulb = 0x0100_00bd, Key_Shop = 0x0100_00be, Key_History = 0x0100_00bf,
                Key_AddFavorite = 0x0100_00c0, Key_HotLinks = 0x0100_00c1, Key_BrightnessAdjust = 0x0100_00c2,
                Key_Finance = 0x0100_00c3, Key_Community = 0x0100_00c4, Key_AudioRewind = 0x0100_00c5,
                Key_BackForward = 0x0100_00c6, Key_ApplicationLeft = 0x0100_00c7, Key_ApplicationRight = 0x0100_00c8,
                Key_Book = 0x0100_00c9, Key_CD = 0x0100_00ca, Key_Calculator = 0x0100_00cb,
                Key_ToDoList = 0x0100_00cc, Key_ClearGrab = 0x0100_00cd, Key_Close = 0x0100_00ce,
                Key_Copy = 0x0100_00cf, Key_Cut = 0x0100_00d0, Key_Display = 0x0100_00d1, Key_DOS = 0x0100_00d2,
                Key_Documents = 0x0100_00d3, Key_Excel = 0x0100_00d4, Key_Explorer = 0x0100_00d5,
                Key_Game = 0x0100_00d6, Key_Go = 0x0100_00d7, Key_iTouch = 0x0100_00d8, Key_LogOff = 0x0100_00d9,
                Key_Market = 0x0100_00da, Key_Meeting = 0x0100_00db, Key_MenuKB = 0x0100_00dc,
                Key_MenuPB = 0x0100_00dd, Key_MySites = 0x0100_00de, Key_News = 0x0100_00df,
                Key_OfficeHome = 0x0100_00e0, Key_Option = 0x0100_00e1, Key_Paste = 0x0100_00e2,
                Key_Phone = 0x0100_00e3, Key_Calendar = 0x0100_00e4, Key_Reply = 0x0100_00e5,
                Key_Reload = 0x0100_00e6, Key_RotateWindows = 0x0100_00e7, Key_RotationPB = 0x0100_00e8,
                Key_RotationKB = 0x0100_00e9, Key_Save = 0x0100_00ea, Key_Send = 0x0100_00eb, Key_Spell = 0x0100_00ec,
                Key_SplitScreen = 0x0100_00ed, Key_Support = 0x0100_00ee, Key_TaskPane = 0x0100_00ef,
                Key_Terminal = 0x0100_00f0, Key_Tools = 0x0100_00f1, Key_Travel = 0x0100_00f2,
                Key_Video = 0x0100_00f3, Key_Word = 0x0100_00f4, Key_Xfer = 0x0100_00f5, Key_ZoomIn = 0x0100_00f6,
                Key_ZoomOut = 0x0100_00f7, Key_Away = 0x0100_00f8, Key_Messenger = 0x0100_00f9,
                Key_WebCam = 0x0100_00fa, Key_MailForward = 0x0100_00fb, Key_Pictures = 0x0100_00fc,
                Key_Music = 0x0100_00fd, Key_Battery = 0x0100_00fe, Key_Bluetooth = 0x0100_00ff,
                Key_WLAN = 0x0100_0100, Key_UWB = 0x0100_0101, Key_AudioForward = 0x0100_0102,
                Key_AudioRepeat = 0x0100_0103, Key_AudioRandomPlay = 0x0100_0104, Key_Subtitle = 0x0100_0105,
                Key_AudioCycleTrack = 0x0100_0106, Key_Time = 0x0100_0107, Key_Hibernate = 0x0100_0108,
                Key_View = 0x0100_0109, Key_TopMenu = 0x0100_010a, Key_PowerDown = 0x0100_010b,
                Key_Suspend = 0x0100_010c, Key_ContrastAdjust = 0x0100_010d, Key_LaunchG = 0x0100_010e,
                Key_LaunchH = 0x0100_010f, Key_TouchpadToggle = 0x0100_0110, Key_TouchpadOn = 0x0100_0111,
                Key_TouchpadOff = 0x0100_0112, Key_MicMute = 0x0100_0113, Key_Red = 0x0100_0114,
                Key_Green = 0x0100_0115, Key_Yellow = 0x0100_0116, Key_Blue = 0x0100_0117,
                Key_ChannelUp = 0x0100_0118, Key_ChannelDown = 0x0100_0119, Key_Guide = 0x0100_011a,
                Key_Info = 0x0100_011b, Key_Settings = 0x0100_011c, Key_MicVolumeUp = 0x0100_011d,
                Key_MicVolumeDown = 0x0100_011e, Key_Keyboard = 0x0100_011f, Key_New = 0x0100_0120,
                Key_Open = 0x0100_0121, Key_Find = 0x0100_0122, Key_Undo = 0x0100_0123, Key_Redo = 0x0100_0124,
                Key_MediaLast = 0x0100_ffff, Key_Select = 0x0101_0000, Key_Yes = 0x0101_0001, Key_No = 0x0101_0002,
                Key_Cancel = 0x0102_0001, Key_Printer = 0x0102_0002, Key_Execute = 0x0102_0003,
                Key_Sleep = 0x0102_0004, Key_Play = 0x0102_0005, Key_Zoom = 0x0102_0006, Key_Exit = 0x0102_000a,
                Key_Context1 = 0x0110_0000, Key_Context2 = 0x0110_0001, Key_Context3 = 0x0110_0002,
                Key_Context4 = 0x0110_0003, Key_Call = 0x0110_0004, Key_Hangup = 0x0110_0005, Key_Flip = 0x0110_0006,
                Key_ToggleCallHangup = 0x0110_0007, Key_VoiceDial = 0x0110_0008, Key_LastNumberRedial = 0x0110_0009,
                Key_Camera = 0x0110_0020, Key_CameraFocus = 0x0110_0021, Key_unknown = 0x01ff_ffff,
            }
            "FocusReason" {
                MouseFocusReason = 0, TabFocusReason = 1, BacktabFocusReason = 2, ActiveWindowFocusReason = 3,
                PopupFocusReason = 4, ShortcutFocusReason = 5, MenuBarFocusReason = 6, OtherFocusReason = 7,
            }
            "TextFormat" { PlainText = 0, RichText = 1, AutoText = 2, MarkdownText = 3 }
            "TextElideMode" { ElideLeft = 0, ElideRight = 1, ElideMiddle = 2, ElideNone = 3 }
            "Edge" { TopEdge = 1, LeftEdge = 2, RightEdge = 4, BottomEdge = 8 }
            "ColorScheme" { Unknown = 0, Light = 1, Dark = 2 }
            "CheckState" { Unchecked = 0, PartiallyChecked = 1, Checked = 2 }
            "ShortcutContext" {
                WidgetShortcut = 0, WindowShortcut = 1, ApplicationShortcut = 2, WidgetWithChildrenShortcut = 3,
            }
            "FocusPolicy" { NoFocus = 0, TabFocus = 1, ClickFocus = 2, StrongFocus = 11, WheelFocus = 15 }
            "PermissionStatus" { Undetermined = 0, Granted = 1, Denied = 2 }
            "SortOrder" { AscendingOrder = 0, DescendingOrder = 1 }
            "CaseSensitivity" { CaseInsensitive = 0, CaseSensitive = 1 }
            "ApplicationState" {
                ApplicationSuspended = 0, ApplicationHidden = 1, ApplicationInactive = 2, ApplicationActive = 4,
            }
            "DateFormat" { TextDate = 0, ISODate = 1, RFC2822Date = 8, ISODateWithMs = 9 }
            "DropAction" { CopyAction = 1, MoveAction = 2, LinkAction = 4, IgnoreAction = 0 }
            "ScrollPhase" { NoScrollPhase = 0, ScrollBegin = 1, ScrollUpdate = 2, ScrollEnd = 3, ScrollMomentum = 4 }
            "ScreenOrientation" { PrimaryOrientation = 0, PortraitOrientation = 1, LandscapeOrientation = 2 }
            "EnterKeyType" {
                EnterKeyDefault = 0, EnterKeyReturn = 1, EnterKeyDone = 2, EnterKeyGo = 3, EnterKeySend = 4,
                EnterKeySearch = 5, EnterKeyNext = 6, EnterKeyPrevious = 7,
            }
            "InputMethodHint" {
                ImhNone = 0, ImhHiddenText = 1, ImhSensitiveData = 2, ImhNoAutoUppercase = 4, ImhPreferNumbers = 8,
                ImhPreferUppercase = 16, ImhPreferLowercase = 32, ImhNoPredictiveText = 64, ImhDate = 128,
                ImhTime = 256, ImhPreferLatin = 512, ImhMultiLine = 1024, ImhDigitsOnly = 0x0001_0000,
                ImhFormattedNumbersOnly = 0x0002_0000, ImhUppercaseOnly = 0x0004_0000, ImhLowercaseOnly = 0x0008_0000,
                ImhDialableCharactersOnly = 0x0010_0000, ImhEmailCharactersOnly = 0x0020_0000,
                ImhUrlCharactersOnly = 0x0040_0000, ImhLatinOnly = 0x0080_0000,
            }
            "WindowState" {
                WindowNoState = 0, WindowMinimized = 1, WindowMaximized = 2, WindowFullScreen = 4, WindowActive = 8,
            }
            "WindowModality" { NonModal = 0, WindowModal = 1, ApplicationModal = 2 }
            "WindowType" {
                Widget = 0, Window = 1, Dialog = 3, Sheet = 5, Popup = 9, Tool = 11, ToolTip = 13, SplashScreen = 15,
                FramelessWindowHint = 0x0800, WindowTitleHint = 0x1000, WindowSystemMenuHint = 0x2000,
                WindowMinimizeButtonHint = 0x4000, WindowMaximizeButtonHint = 0x8000, WindowStaysOnTopHint = 0x0004_0000,
                WindowTransparentForInput = 0x0008_0000, WindowDoesNotAcceptFocus = 0x0020_0000,
                WindowCloseButtonHint = 0x0800_0000, WindowStaysOnBottomHint = 0x0400_0000,
                NoDropShadowWindowHint = 0x4000_0000,
            }
        }
    }
}

#[derive(Default)]
struct QtState {
    /// Calls put off with `callLater`: the function, and the arguments of its last mention.
    later: RefCell<Vec<DeferredCall>>,
}

/// Let the visual module prepare a component before its delayed code reads geometry.
pub struct BeforeDelayedCall(pub fn(&Obj));

struct DeferredCall {
    function: Value,
    /// Set for a method, which is quicker to compare than the functions.
    method: Option<(u64, Member)>,
    args: Vec<Value>,
    caller: Option<Ctx>,
}

impl Native for QtState {
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == qt::UI_LANGUAGE {
            o.engine().retranslate();
        }
    }
}

fn n(a: &[Value], i: usize) -> f32 {
    d(a, i) as f32
}

fn qt_binding(o: &Obj, a: &[Value]) -> R {
    let f = a.first().cloned().unwrap_or_default();
    if !o.engine().js().is_function(&f) {
        return Err(Error::new("binding(): argument (binding expression) must be a function"));
    }
    Ok(o.engine().js().binding(f, Value::Undefined))
}

fn qt_call_later(o: &Obj, a: &[Value]) -> R {
    let Some((f, args)) = a.split_first() else { return Err(Error::new("Qt.callLater: no arguments given")) };
    if !o.engine().js().is_function(f) {
        return Err(Error::new("Qt.callLater: first argument not a function or signal"));
    }
    let Some(s) = o.state::<QtState>() else { return Ok(Value::Undefined) };
    let method = if let Value::Js(f) = f { f.method() } else { None };
    let same = |v: &Value| matches!((v, f), (Value::Js(a), Value::Js(b)) if a == b);
    let first = {
        let old = match method {
            Some(_) => s.later.borrow().iter().position(|call| call.method == method),
            None => s.later.borrow().iter().position(|call| same(&call.function)),
        };
        let mut later = s.later.borrow_mut();
        if let Some(i) = old {
            later.remove(i);
        }
        later.push(DeferredCall { function: f.clone(), method, args: args.to_vec(), caller: o.engine().js().caller() });
        later.len() == 1 && old.is_none()
    };
    if first {
        let o = o.clone();
        o.engine().clone().later(move || {
            let Some(s) = o.state::<QtState>() else { return };
            let prepare = o.engine().provided::<BeforeDelayedCall>();
            for call in s.later.take() {
                if o.engine().js().is_orphan(&call.function) {
                    continue;
                }
                if let Some(prepare) = &prepare
                    && let Some(root) = call.caller.as_ref().and_then(|c| c.chain().find_map(Ctx::root))
                {
                    (prepare.0)(&root);
                }
                let run = || o.engine().run_function(&call.function, &Value::Undefined, &call.args);
                let result = match &call.caller {
                    Some(ctx) => o.engine().js().with_caller(ctx, run),
                    None => run(),
                };
                if let Err(mut e) = result {
                    e.message.push_str(" (exception occurred during delayed function evaluation)");
                    o.engine().warn(&e);
                }
            }
        });
    }
    Ok(Value::Undefined)
}

fn qt_create_component(o: &Obj, a: &[Value]) -> R {
    let e = o.engine();
    let path = a[0].as_str().cloned().unwrap_or_default();
    if path.is_empty() {
        return Ok(Value::Null);
    }
    match a.get(1) {
        Some(Value::Number(n)) if !matches!(*n as i32, 0 | 1) => {
            return Err(Error::new(format!("Invalid compilation mode {n}")));
        }
        _ => {}
    }
    let url = e.js().caller_url().map_or_else(|| path.to_string(), |base| crate::link::resolve_url(&base, &path));
    let parent = a.iter().skip(1).find_map(Value::as_object);
    if let Some(name) = a.get(1).and_then(Value::as_str)
        && let Some(loc) = e.module(&path).and_then(|m| m.find(Atom::new(name)))
    {
        let ty = match loc {
            crate::link::TypeLoc::Class(c) if c.kind == crate::Kind::Creatable => e.native_type(c),
            crate::link::TypeLoc::Class(_) => return Err(Error::new(format!("{name} is not creatable"))),
            crate::link::TypeLoc::Qml(origin) => e.qml_type(origin)?,
        };
        return Ok(Value::Object(component_in(e, Recipe::Type(ty), parent.as_ref(), e.js().caller().as_ref())));
    }
    Ok(Value::Object(component_from_url(e, &url, parent.as_ref(), e.js().caller().as_ref())))
}

fn qt_create_object(o: &Obj, a: &[Value]) -> R {
    let e = o.engine();
    let (Some(source), Some(parent)) = (a.first().and_then(Value::as_str), a.get(1).and_then(Value::as_object)) else {
        return Err(Error::new("Qt.createQmlObject(): Missing parent object"));
    };
    let name = a.get(2).and_then(Value::as_str).map_or("inline", |s| s);
    let base = e.js().caller_url().unwrap_or_else(|| Rc::from("file:///"));
    if source.is_empty() {
        return Ok(Value::Null);
    }
    // Every call is a document of its own.
    let url = format!("{}#{}", crate::link::resolve_url(&base, name), e.next_id());
    let made = dux_qml::compile(&url, source)
        .map_err(|d| d.into_iter().map(Error::from).collect())
        .and_then(|unit| e.create_unit(unit, source, &parent));
    made.map(Value::Object).map_err(|errors: Vec<Error>| {
        let shown = crate::link::resolve_url(&base, name);
        let mut text = String::from("Qt.createQmlObject(): failed to create object: ");
        let shown: Rc<str> = Rc::from(shown);
        // A file it uses keeps its own name.
        let here = |e: &Error| e.url.as_ref().is_none_or(|u| **u == *url);
        let place = |mut e: Error| {
            if here(&e) {
                e.url = Some(shown.clone());
            }
            e
        };
        let errors: Vec<Error> = errors.into_iter().map(place).collect();
        for e in &errors {
            text.push_str(&format!("\n    {e}"));
        }
        e.js().error_with(&text, &errors)
    })
}

fn qt_resolved_url(o: &Obj, a: &[Value]) -> R {
    let path = match a.first() {
        // One without a scheme can turn into a valid url here.
        Some(Value::Url(s)) if crate::url_text::scheme(s).is_none() => s.clone(),
        path => path.map(Value::text).unwrap_or_default(),
    };
    if path.is_empty() {
        return Ok(Value::Url(path));
    }
    let base = o.engine().js().caller_url();
    Ok(Value::Url(match base {
        Some(b) => Rc::from(crate::link::resolve_url(&b, &path)),
        None => path,
    }))
}

// Registration

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Debug,
    Info,
    Warning,
    Error,
}

pub(crate) fn register(e: &Engine) {
    e.register(
        "QtQml.Base",
        &[],
        &[
            ("QtObject", &QT_OBJECT),
            ("Component", &COMPONENT),
            ("Timer", &TIMER),
            ("Binding", &crate::bind::BINDING),
            ("Connections", &CONNECTIONS),
        ],
    );
    crate::models::register(e);
    crate::worker::register(e);
    e.register("QtQml", &["QtQml.Base", "QtQml.Models", "QtQml.WorkerScript"], &[]);
    e.register("QtQuick", &["QtQml"], &[]);
    let qt = e.singleton(&e.native_type(&QT)).expect("Qt needs nothing to be made");
    crate::qt_api::register(&qt);
    e.js().native_qt(qt);
    e.register("QtQml", &[], &[("LoggingCategory", &crate::console::CATEGORY)]);
}

pub(crate) fn register_script(e: &Engine) {
    let js = e.js();
    js.set_global("Qt", js.global("Qt").expect("registered with the engine"));
    crate::locale::register(e);
    crate::console::register(e);
    crate::xhr::register(e);
    for id in [false, true] {
        let weak = e.downgrade();
        js.set_global_fn(if id { "qsTrId" } else { "qsTr" }, move |ctx, args| {
            let Some(e) = weak.upgrade() else { return Ok(Val::undefined()) };
            let text = |i: usize| ctx.text(args.get(i)).map(|s| Rc::<str>::from(&*s)).unwrap_or_default();
            let (first, second) = (text(0), text(1));
            let plural = args.get(if id { 1 } else { 2 }).as_f64().map_or(-1, |n| n as i32);
            let context = ctx.with_reentry(|| e.js().caller_url()).map(|u| context_of(&u)).unwrap_or_default();
            let t = crate::link::Translation { context, text: first, comment: second, plural, id };
            let v = ctx.with_reentry(|| e.translate(&t));
            Ok(e.js().to_js(ctx, &v))
        });
    }
    js.set_global_fn("qsTranslate", {
        let weak = e.downgrade();
        move |ctx, args| {
            let Some(e) = weak.upgrade() else { return Ok(Val::undefined()) };
            let text = |i: usize| ctx.text(args.get(i)).map(|s| Rc::<str>::from(&*s)).unwrap_or_default();
            let (context, first, second) = (text(0), text(1), text(2));
            let plural = args.get(3).as_f64().map_or(-1, |n| n as i32);
            let t = crate::link::Translation { context, text: first, comment: second, plural, id: false };
            let v = ctx.with_reentry(|| e.translate(&t));
            Ok(e.js().to_js(ctx, &v))
        }
    });
    for name in ["QT_TR_NOOP", "QT_TRID_NOOP"] {
        js.set_global_fn(name, |_, args| Ok(args.get(0)));
    }
    js.set_global_fn("QT_TRANSLATE_NOOP", |_, args| Ok(args.get(1)));
    js.set_global_fn("gc", |_, _| Ok(Val::undefined()));
    js.set_global_fn(dux_qml::unit::AS, {
        let weak = e.downgrade();
        move |ctx, args| {
            let Some(e) = weak.upgrade() else { return Ok(Val::null()) };
            let (v, ty) = (e.js().from_js(ctx, args.get(0)), e.js().from_js(ctx, args.get(1)));
            Ok(match (v, ty) {
                (Value::Object(o), Value::Type(t)) => match &*t {
                    crate::value::TypeValue::Type { ty, .. } if o.ty().is(ty) => args.get(0),
                    _ => Val::null(),
                },
                _ => Val::null(),
            })
        }
    });
}

/// The context of a document's `qsTr`: its name.
fn context_of(url: &str) -> Rc<str> {
    let file = crate::link::without_query(url).rsplit('/').next().unwrap_or("");
    Rc::from(file.split('.').next().unwrap_or(""))
}
