//! `WorkerScript`: a script with an engine of its own, on a thread that all of them share.
//!
//! Nothing but [`Data`] crosses between the threads. A `ListModel` in a message becomes a copy that the script keeps,
//! and its `sync()` brings the changes back.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Instant;

use dux_qml::unit::Unit;
use dux_scene::Waker;
use rustc_hash::{FxHashMap, FxHashSet};

use crate::builtin::{Level, QT_OBJECT};
use crate::class;
use crate::engine::{Engine, Source};
use crate::error::Error;
use crate::models::list_copy::{self, Table};
use crate::models::list_model::LIST_MODEL;
use crate::object::{Obj, WeakObj};
use crate::types::{Native, Slot, Ty};
use crate::value::Value;
use crate::xhr::Network;

class! {
    pub WORKER_SCRIPT "WorkerScript": QT_OBJECT, mod worker_script {
        state: |_| Rc::new(State::default());
        props {
            SOURCE "source": Ty::Url;
            READY "ready": Ty::Bool, flag::READONLY;
        }
        signals { MESSAGE "message"("messageObject"); }
        methods {
            "sendMessage" => |o, a| {
                if !o.is_complete() {
                    o.warn("Attempt to send message before WorkerScript establishment");
                    return Ok(Value::Undefined);
                }
                let w = Workers::of(o)?;
                let data = pack(o.engine(), a.first().unwrap_or(&Value::Undefined), &mut |m| w.lend(m), 0);
                w.tell(Order::Message(o.id(), data));
                Ok(Value::Undefined)
            };
        }
    }
}

/// A value on its way to another thread.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Data {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Url(String),
    Date(f64),
    RegExp(String, String),
    Array(Vec<Self>),
    Map(Vec<(String, Self)>),
    /// A list in a row of a model.
    List(Table),
    /// A model by its number, with what is in it the first time.
    Model(u64, Option<Table>),
    /// Something in a row that can't go. The model holds on to it.
    Kept,
}

/// Objects refer to each other in circles.
const DEEPEST: u32 = 64;

/// What can't go is undefined on the other side, as in Qt.
pub(crate) fn pack(e: &Engine, v: &Value, model: &mut dyn FnMut(&Obj) -> Data, depth: u32) -> Data {
    if depth > DEEPEST {
        return Data::Undefined;
    }
    let js = e.js();
    match v {
        Value::Undefined | Value::Edge(..) | Value::Type(_) => Data::Undefined,
        Value::Null => Data::Null,
        Value::Bool(b) => Data::Bool(*b),
        Value::Number(n) => Data::Number(*n),
        Value::String(s) => Data::String(s.to_string()),
        Value::Url(u) => Data::Url(u.to_string()),
        Value::Date(ms) => Data::Date(*ms),
        Value::Object(o) if o.is_class(&LIST_MODEL) => model(o),
        Value::Object(_) => Data::Undefined,
        Value::List(l) => {
            Data::Array(l.to_vec().into_iter().map(|o| pack(e, &Value::Object(o), model, depth + 1)).collect())
        }
        Value::Array(a) => Data::Array(a.iter().map(|v| pack(e, v, model, depth + 1)).collect()),
        Value::Js(r) => {
            if js.is_function(v) {
                return Data::Undefined;
            }
            if let Some(Value::Array(a)) = js.unpack(r, Ty::Array) {
                return Data::Array(a.iter().map(|v| pack(e, v, model, depth + 1)).collect());
            }
            if let Some(ms) = js.date(r) {
                return Data::Date(ms);
            }
            if !js.is_plain(r)
                && let (Value::String(s), Value::String(f)) = (js.get(r, "source"), js.get(r, "flags"))
            {
                return Data::RegExp(s.to_string(), f.to_string());
            }
            if js.is_symbol(r) {
                return Data::Undefined;
            }
            let fields = js.entries(r);
            Data::Map(fields.into_iter().map(|(n, v)| (n.to_string(), pack(e, &v, model, depth + 1))).collect())
        }
        // A colour, a point and the like, as their fields.
        v => pack(e, &js.as_map(v), model, depth + 1),
    }
}

pub(crate) fn unpack(e: &Engine, d: &Data, model: &mut dyn FnMut(u64, Option<&Table>) -> Value) -> Value {
    match d {
        Data::Undefined | Data::Kept | Data::List(_) => Value::Undefined,
        Data::Null => Value::Null,
        Data::Bool(b) => Value::Bool(*b),
        Data::Number(n) => Value::Number(*n),
        Data::String(s) => Value::str(s),
        Data::Url(s) => Value::Url(Rc::from(&**s)),
        Data::Date(ms) => Value::Date(*ms),
        Data::RegExp(s, f) => e.js().regexp(s, f),
        Data::Array(a) => {
            let all: Vec<_> = a.iter().map(|d| unpack(e, d, model)).collect();
            e.js().array(&all)
        }
        Data::Map(m) => {
            let all: Vec<_> = m.iter().map(|(n, d)| (&**n, unpack(e, d, model))).collect();
            e.js().object(&all)
        }
        Data::Model(id, t) => model(*id, t.as_ref()),
    }
}

/// An [`Error`] without what belongs to its thread.
struct Failure {
    message: String,
    url: Option<String>,
    line: u32,
    column: u32,
    tight: bool,
}

impl From<&Error> for Failure {
    fn from(e: &Error) -> Self {
        let url = e.url.as_ref().map(ToString::to_string);
        Self { message: e.message.clone(), url, line: e.line, column: e.column, tight: e.tight }
    }
}

impl From<Failure> for Error {
    fn from(f: Failure) -> Self {
        let mut e = Self::new(f.message);
        (e.url, e.line, e.column, e.tight) = (f.url.map(Rc::from), f.line, f.column, f.tight);
        e
    }
}

enum Order {
    Load(u64, String),
    Message(u64, Data),
    Gone(u64),
    /// Something else in an engine there is ready.
    Wake,
    Stop,
}

enum Report {
    Loaded(u64),
    Message(u64, Data),
    Warning(Failure),
    Log(Level, String),
    Sync(u64, Table, Sender<()>),
    Unit(String, Sender<Result<Arc<Unit>, Vec<Failure>>>),
    List(String, Sender<Option<Vec<String>>>),
    Text(String, Sender<Option<String>>),
    Module(String, Sender<Option<String>>),
}

// The engine's side

#[derive(Default)]
struct State {
    /// How many sources the thread has yet to load.
    loading: Cell<u32>,
}

impl State {
    fn load(&self, o: &Obj) {
        o.set(worker_script::READY, false);
        let mut source = o.get(worker_script::SOURCE).to_string();
        if source.is_empty() {
            return;
        }
        if let Some(c) = o.ctx() {
            source = crate::link::resolve_url(c.doc().url(), &source);
        }
        match Workers::of(o) {
            Ok(w) => {
                self.loading.set(self.loading.get() + 1);
                w.tell(Order::Load(o.id(), source));
            }
            Err(e) => o.warn(&e.message),
        }
    }
}

impl Native for State {
    fn complete(&self, o: &Obj) {
        self.load(o);
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == worker_script::SOURCE && o.is_complete() {
            self.load(o);
        }
    }

    fn leaving(&self, o: &Obj) {
        if let Some(w) = o.engine().provided::<Workers>()
            && w.scripts.borrow_mut().remove(&o.id()).is_some()
        {
            w.tell(Order::Gone(o.id()));
        }
    }
}

struct Workers {
    to: Sender<Order>,
    from: Receiver<Report>,
    scripts: RefCell<FxHashMap<u64, WeakObj>>,
    models: RefCell<FxHashMap<u64, WeakObj>>,
    /// The models that the thread has a copy of.
    lent: RefCell<FxHashSet<u64>>,
}

impl Drop for Workers {
    fn drop(&mut self) {
        let _ = self.to.send(Order::Stop);
    }
}

impl Workers {
    fn of(o: &Obj) -> Result<Rc<Self>, Error> {
        let e = o.engine();
        let w = match e.provided::<Self>() {
            Some(w) => w,
            None => {
                let w = Rc::new(Self::start(e)?);
                e.provide(w.clone());
                e.on_poll(drain);
                w
            }
        };
        w.scripts.borrow_mut().entry(o.id()).or_insert_with(|| o.downgrade());
        Ok(w)
    }

    fn start(e: &Engine) -> Result<Self, Error> {
        let ((to, orders), (reports, from)) = (mpsc::channel(), mpsc::channel());
        let link = Link { to: reports, wake: e.waker() };
        let network = e.provided::<Network>().map(|n| n.0.clone());
        let own = to.clone();
        std::thread::Builder::new()
            .name("qml-worker".into())
            .stack_size(STACK)
            .spawn(move || {
                let set_up = |e: &Engine| {
                    if let Some(n) = &network {
                        e.provide(Rc::new(Network(n.clone())));
                    }
                    let own = own.clone();
                    e.set_waker(Arc::new(move || {
                        let _ = own.send(Order::Wake);
                    }));
                };
                work(&orders, &link, &set_up);
            })
            .map_err(|e| Error::new(e.to_string()))?;
        Ok(Self { to, from, scripts: RefCell::default(), models: RefCell::default(), lent: RefCell::default() })
    }

    fn tell(&self, what: Order) {
        // Without a thread there is nobody to hear it.
        let _ = self.to.send(what);
    }

    fn lend(&self, model: &Obj) -> Data {
        let id = model.id();
        self.models.borrow_mut().entry(id).or_insert_with(|| model.downgrade());
        let first = self.lent.borrow_mut().insert(id);
        Data::Model(id, first.then(|| list_copy::copy(model)))
    }

    fn script(&self, id: u64) -> Option<Obj> {
        self.scripts.borrow().get(&id)?.upgrade()
    }
}

/// Does what the thread asks and passes on what it says.
fn drain(e: &Engine) {
    let Some(w) = e.provided::<Workers>() else { return };
    while let Ok(m) = w.from.try_recv() {
        match m {
            Report::Loaded(id) => {
                let Some(o) = w.script(id) else { continue };
                let s = o.state::<State>().expect("a WorkerScript has its state");
                s.loading.set(s.loading.get() - 1);
                if s.loading.get() == 0 && !o.get(worker_script::SOURCE).to_string().is_empty() {
                    o.set(worker_script::READY, true);
                }
            }
            Report::Message(id, d) => {
                if let Some(o) = w.script(id) {
                    let v = unpack(e, &d, &mut |_, _| Value::Undefined);
                    o.emit(worker_script::MESSAGE, &[v]);
                }
            }
            Report::Warning(f) => e.warn(&f.into()),
            Report::Log(level, text) => e.log(level, &text),
            Report::Sync(id, t, done) => {
                let model = w.models.borrow().get(&id).and_then(WeakObj::upgrade);
                if let Some(o) = model {
                    list_copy::apply(&o, &t);
                }
                let _ = done.send(());
            }
            Report::Unit(url, to) => {
                let _ = to.send(e.source().unit(&url).map_err(|all| all.iter().map(Failure::from).collect()));
            }
            Report::List(folder, to) => {
                let _ = to.send(e.source().list(&folder));
            }
            Report::Text(url, to) => {
                let _ = to.send(e.source().text(&url));
            }
            Report::Module(uri, to) => {
                let _ = to.send(e.source().module(&uri));
            }
        }
    }
}

// The thread's side

/// Of the thread, as much as the main one has.
const STACK: usize = 8 << 20;

#[derive(Clone)]
struct Link {
    to: Sender<Report>,
    wake: Waker,
}

impl Link {
    fn tell(&self, what: Report) {
        if self.to.send(what).is_ok() {
            (self.wake)();
        }
    }

    /// Waits for an answer. `None` when the engine is gone.
    fn ask<T>(&self, what: impl FnOnce(Sender<T>) -> Report) -> Option<T> {
        let (to, answer) = mpsc::channel();
        self.tell(what(to));
        answer.recv().ok()
    }
}

/// Only the engine's own thread knows its documents.
impl Source for Link {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        match self.ask(|to| Report::Unit(url.into(), to)) {
            Some(r) => r.map_err(|all| all.into_iter().map(Error::from).collect()),
            None => Err(vec![Error::new(format!("{url}: The engine is gone"))]),
        }
    }

    fn list(&self, folder: &str) -> Option<Vec<String>> {
        self.ask(|to| Report::List(folder.into(), to)).flatten()
    }

    fn text(&self, url: &str) -> Option<String> {
        self.ask(|to| Report::Text(url.into(), to)).flatten()
    }

    fn module(&self, uri: &str) -> Option<String> {
        self.ask(|to| Report::Module(uri.into(), to)).flatten()
    }
}

/// What an engine on the thread is for.
struct Mine {
    id: u64,
    link: Link,
    models: RefCell<Vec<Lent>>,
    copies: Copies,
}

/// The models as the scripts last left them, with how often one did: all scripts share one copy, though each engine
/// needs an object of its own for it.
type Copies = Rc<RefCell<FxHashMap<u64, (u64, Table)>>>;

struct Lent {
    id: u64,
    object: Obj,
    /// The state of the shared copy that this one has.
    version: Cell<u64>,
    /// What [`list_copy::edits`] said then.
    edits: Cell<Option<u64>>,
}

impl Mine {
    /// Takes over what other scripts did to a model.
    fn refresh(&self, m: &Lent) {
        let copies = self.copies.borrow();
        if let Some((version, t)) = copies.get(&m.id).filter(|(v, _)| *v != m.version.get()) {
            let (version, t) = (*version, t.clone());
            drop(copies);
            list_copy::apply(&m.object, &t);
            m.version.set(version);
            m.edits.set(list_copy::edits(&m.object));
        }
    }

    fn all(&self, f: impl Fn(&Self, &Lent)) {
        let models = self.models.take();
        models.iter().for_each(|m| f(self, m));
        // Nothing else adds one meanwhile.
        *self.models.borrow_mut() = models;
    }

    /// Lets the other scripts have what this one did.
    fn publish(&self, m: &Lent) {
        let edits = list_copy::edits(&m.object);
        if edits.is_some() && edits == m.edits.replace(edits) {
            return;
        }
        let t = list_copy::copy(&m.object);
        let mut copies = self.copies.borrow_mut();
        let known = copies.entry(m.id).or_default();
        if known.1 != t {
            *known = (known.0 + 1, t);
        }
        m.version.set(known.0);
    }
}

struct Script {
    engine: Engine,
    mine: Rc<Mine>,
    /// `WorkerScript` in the script.
    object: Value,
}

fn work(orders: &Receiver<Order>, link: &Link, set_up: &dyn Fn(&Engine)) {
    let mut scripts: FxHashMap<u64, Script> = FxHashMap::default();
    let copies = Copies::default();
    loop {
        let due = scripts.values().filter_map(|s| s.engine.next_due()).min();
        let order = match due {
            Some(t) => orders.recv_timeout(t.saturating_duration_since(Instant::now())),
            None => orders.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match order {
            Ok(Order::Load(id, url)) => {
                scripts.entry(id).or_insert_with(|| Script::new(id, link, set_up, &copies)).run(|s| s.load(&url));
                link.tell(Report::Loaded(id));
            }
            Ok(Order::Message(id, d)) => {
                scripts.entry(id).or_insert_with(|| Script::new(id, link, set_up, &copies)).run(|s| s.receive(&d));
            }
            Ok(Order::Gone(id)) => {
                if let Some(s) = scripts.remove(&id) {
                    s.end();
                }
            }
            Ok(Order::Wake) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Order::Stop) | Err(RecvTimeoutError::Disconnected) => break,
        }
        scripts.values().for_each(|s| s.run(|s| s.engine.poll()));
    }
    scripts.into_values().for_each(Script::end);
}

impl Script {
    fn new(id: u64, link: &Link, set_up: &dyn Fn(&Engine), copies: &Copies) -> Self {
        let engine = Engine::new(link.clone());
        engine.set_stack(STACK - (STACK >> 3));
        set_up(&engine);
        let to = link.clone();
        engine.on_warning(move |e| to.tell(Report::Warning(e.into())));
        let to = link.clone();
        engine.on_log(move |level, text| to.tell(Report::Log(level, text.into())));
        let mine = Rc::new(Mine { id, link: link.clone(), models: RefCell::default(), copies: copies.clone() });
        engine.provide(mine.clone());

        let (weak, to) = (engine.downgrade(), link.clone());
        let js = engine.js();
        let object = js.with(|ctx| {
            let o = ctx.object();
            let send = ctx.local_fn("sendMessage", move |ctx, args| {
                if let Some(e) = weak.upgrade() {
                    let v = e.js().from_js(ctx, args.get(0));
                    // Models stay on their side.
                    let d = ctx.with_reentry(|| pack(&e, &v, &mut |_| Data::Undefined, 0));
                    to.tell(Report::Message(id, d));
                }
                Ok(psychoscript::Val::undefined())
            });
            if let Ok(f) = send {
                let _ = ctx.set(o, "sendMessage", f);
            }
            js.from_js(ctx, o)
        });
        js.set_global("WorkerScript", object.clone());
        Self { engine, mine, object }
    }

    /// Lets the script do something to the models as they are now.
    fn run(&self, f: impl FnOnce(&Self)) {
        self.mine.all(Mine::refresh);
        f(self);
        self.mine.all(Mine::publish);
    }

    fn load(&self, url: &str) {
        // The same file again runs again.
        self.engine.forget_documents();
        if let Err(e) = self.engine.script(url, None) {
            self.engine.warn(&e);
        }
    }

    fn receive(&self, d: &Data) {
        let e = &self.engine;
        let v = unpack(e, d, &mut |id, t| self.model(id, t));
        let Value::Js(o) = &self.object else { return };
        let f = e.js().get(o, "onMessage");
        if e.js().is_function(&f) {
            e.run(&f, &self.object, &[v]);
        }
    }

    fn model(&self, id: u64, t: Option<&Table>) -> Value {
        let known = self.mine.models.borrow().iter().find(|m| m.id == id).map(|m| m.object.clone());
        if known.is_some() {
            return Value::object(known);
        }
        let m = Obj::of(&self.engine, &LIST_MODEL);
        m.mark_complete();
        if let Some(t) = t {
            self.mine.copies.borrow_mut().insert(id, (1, t.clone()));
        }
        let lent = Lent { id, object: m.clone(), version: Cell::new(0), edits: Cell::new(None) };
        self.mine.refresh(&lent);
        self.mine.models.borrow_mut().push(lent);
        Value::Object(m)
    }

    fn end(self) {
        self.mine.models.take().into_iter().for_each(|m| m.object.destroy());
        drop((self.object, self.mine));
        self.engine.shut_down();
    }
}

/// Brings a script's copy of a model back to it, and waits until the model has the changes. `false` for a model that
/// is no copy.
pub(crate) fn sync(o: &Obj) -> bool {
    let Some(mine) = o.engine().provided::<Mine>() else { return false };
    let id = mine.models.borrow().iter().find(|m| m.object == *o).map(|m| m.id);
    id.is_some_and(|id| {
        mine.link.ask(|to| Report::Sync(id, list_copy::copy(o), to));
        true
    })
}

/// A number for a row, another one than any of the other threads' engines gives.
pub(crate) fn unique(e: &Engine) -> u64 {
    e.provided::<Mine>().map_or(0, |m| m.id << 40) + e.next_id()
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQml.WorkerScript", &[], &[("WorkerScript", &WORKER_SCRIPT)]);
}
