//! The engine: documents and types by name, the running binding, timers, and calls into JavaScript.

use std::any::{Any, TypeId};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::link::ScriptKind;
use dux_qml::unit::Unit;
use psychoscript::Waiting;
use rustc_hash::{FxHashMap, FxHashSet};
use smallvec::SmallVec;

use crate::atom::Atom;
use crate::binding::{Handle, Known, WeakHandle};
use crate::builtin;
use crate::context::{Ctx, Scope, TypeRef};
use crate::create::{Making, Recipe};
use crate::error::Error;
use crate::expr::Frame;
use crate::incubate::Incubator;
use crate::js::Js;
use crate::link::{Dir, Doc, Module, Translation, TypeLoc};
use crate::object::{Ending, Obj, WeakObj};
use crate::suspend::Ran;
use crate::types::{Class, MethodInfo, Origin, SigId, Slot, Type};
use crate::value::{TypeValue, Value};

/// Where documents come from. Urls are whatever the implementation says they are.
pub trait Source {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>>;
    /// The file names in a folder, given with its slash. `None` when there is no such folder.
    fn list(&self, _folder: &str) -> Option<Vec<String>> {
        None
    }
    /// A file that isn't a document: the `qmldir` of a folder.
    fn text(&self, _url: &str) -> Option<String> {
        None
    }
    /// The folder of a module made of documents, such as `qs.Common`.
    fn module(&self, _uri: &str) -> Option<String> {
        None
    }
    /// Folders of documents whose types take the place of those with the same names in a native module.
    fn stand_ins(&self, _uri: &str) -> Vec<String> {
        Vec::new()
    }
    /// Whether a document, and all that it uses, is known to be free of mistakes, so that it needs no check.
    fn trusts(&self, _url: &str) -> bool {
        false
    }
    /// Tells that these documents, and all that they use, have no mistakes.
    fn checked(&self, _urls: &[Atom]) {}
}

type PollHook = fn(&Engine);
type Task = Box<dyn FnOnce()>;
type Warn = Rc<dyn Fn(&Error)>;
type Log = Rc<dyn Fn(builtin::Level, &str)>;

#[derive(Clone)]
pub struct Engine(Rc<Inner>);

#[derive(Clone, Default)]
pub struct WeakEngine(Weak<Inner>);

struct Inner {
    buffers: crate::object::Buffers,
    ids: Cell<u64>,
    ownership_changed: Cell<bool>,
    /// The objects told of their destruction, while handlers of it run. They can destroy what is told next.
    told_of_end: RefCell<FxHashSet<u64>>,
    destruction_walk: RefCell<Vec<Obj>>,
    call_frames: RefCell<Vec<Vec<Frame>>>,
    source: Box<dyn Source>,
    natives: RefCell<FxHashMap<*const Class, Rc<Type>>>,
    modules: RefCell<FxHashMap<String, Rc<Module>>>,
    by_name: RefCell<FxHashMap<&'static str, &'static Class>>,
    dirs: RefCell<FxHashMap<String, Option<Rc<Dir>>>>,
    docs: RefCell<FxHashMap<Atom, Result<Doc, Error>>>,
    embedded: RefCell<FxHashMap<Atom, &'static str>>,
    /// The document given as text that is being checked.
    given_text: RefCell<Option<(Atom, Rc<str>)>>,
    /// Loaded and not checked yet.
    unchecked: RefCell<Vec<Doc>>,
    /// What is wrong, by document.
    mistakes: RefCell<FxHashMap<Atom, Vec<Error>>>,
    /// Known to be free of mistakes with all they use, while others are not.
    sound: RefCell<FxHashSet<Atom>>,
    /// The binding being evaluated, which depends on what is read.
    running: RefCell<Option<Handle>>,
    /// What the running binding read, if it takes long to go through.
    known: Cell<Option<Box<Known>>>,
    /// Only the active reads need a guard against a notification while they settle.
    reads: RefCell<Vec<(Handle, u64, Slot)>>,
    scopes: RefCell<Scopes>,
    /// See [`Engine::library`].
    libraries: RefCell<FxHashMap<psychoscript::Root, Rc<Scope>>>,
    tasks: RefCell<VecDeque<Task>>,
    after_turn: RefCell<Vec<Task>>,
    poll_hooks: RefCell<Vec<PollHook>>,
    timers: RefCell<Vec<Timer>>,
    warn: RefCell<Option<Warn>>,
    log: RefCell<Option<Log>>,
    /// Its one property is read by every translated text.
    language: RefCell<Option<Obj>>,
    worker_wake: RefCell<dux_scene::Waker>,
    wake: RefCell<Option<Rc<dyn Fn()>>>,
    polling: Cell<bool>,
    turns: Cell<u64>,
    /// See [`Engine::work`] and [`Engine::objects`].
    work: Cell<u64>,
    objects: Cell<usize>,
    singletons: RefCell<Vec<Obj>>,
    provided: RefCell<FxHashMap<TypeId, Rc<dyn Any>>>,
    frame_slice: Cell<bool>,
    /// Objects being made between events, the ones to go on with last.
    incubators: RefCell<Vec<Incubator>>,
    incubating: RefCell<Option<Incubator>>,
    js: Js,
    depth: Cell<u32>,
    /// How much native stack nested calls may use of the thread's own.
    stack: Cell<usize>,
    types: Cell<u32>,
    /// How many trees are being made.
    making: Cell<u32>,
    /// Parts that something read while their owner was being made. They go on when it is completed.
    parts: RefCell<Vec<(WeakObj, Slot, Making)>>,
    /// Objects are being put together: what their bindings name may not be there yet.
    assembling: Cell<bool>,
    /// How many waiting bindings run because something reads their property.
    settling: Cell<u32>,
    /// The bindable properties whose change is being told, by object and slot, and who hears it now.
    telling: RefCell<Vec<(u64, Slot, usize)>>,
    /// The bindable property that the innermost binding of one gives its value to.
    bound: Cell<(u64, Slot)>,
    /// Counts the changes told to more than one.
    clock: Cell<u64>,
    /// How many modules documents imported.
    imports: Cell<u32>,
    /// By an object's id, the properties of documents that hold it.
    holders: RefCell<FxHashMap<u64, Vec<(WeakObj, u32)>>>,
    #[cfg(feature = "profile-qml")]
    startup: Cell<Option<(Instant, Instant)>>,
    /// Bindings that failed meanwhile. One that comes right before the end is not worth a word.
    failed: RefCell<Vec<(WeakHandle, Error)>>,
}

#[derive(Default)]
struct Scopes {
    all: Vec<Option<Weak<Scope>>>,
    free: Vec<u64>,
    /// Those of libraries and modules, for closures in them. They stay for as long as the engine lives.
    scripts: Vec<Rc<Scope>>,
    /// Scopes of handlers that have run, for closures that outlive them.
    kept: VecDeque<Rc<Scope>>,
    /// What the signal gave, for the scopes of handlers.
    parameters: FxHashMap<u64, Vec<Value>>,
}

pub(crate) fn trace_timers() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("DUX_TRACE_TIMERS").is_some());
    *ON
}

struct Timer {
    id: u64,
    // An unrepresentable deadline can still be postponed or cancelled.
    due: Option<Instant>,
    slack: Duration,
    f: Box<dyn FnOnce(&Engine)>,
}

impl Timer {
    fn latest(&self) -> Option<Instant> {
        self.due?.checked_add(self.slack)
    }
}

/// How late a timer may be to share a wakeup with others: 5 %, as Qt's coarse timers.
pub(crate) fn slack(wait: Duration) -> Duration {
    const EXACT: Duration = Duration::from_millis(20);
    if wait <= EXACT { Duration::ZERO } else { wait / 20 }
}

impl WeakEngine {
    pub fn upgrade(&self) -> Option<Engine> {
        self.0.upgrade().map(Engine)
    }
}

/// Standalone pollers without a surface or a refresh clock.
const STANDALONE_SLICE: Duration = Duration::from_millis(4);

/// How deep native code may call into QML and back before it counts as endless recursion, about as deep
/// as in Qt. A signal and its handler count as two.
const MAX_DEPTH: u32 = 1800;

thread_local!(static RUNS: Cell<u64> = const { Cell::new(0) });
/// Counts whatever may run code.
#[inline(always)]
pub(crate) fn note_run() {
    RUNS.set(RUNS.get() + 1);
}
#[inline(always)]
pub(crate) fn runs() -> u64 {
    RUNS.get()
}
/// After how many such calls to look at the stack. JavaScript looks for itself, and that many others need little.
const LOOK_EVERY: u32 = 8;

#[cold]
fn too_deep() -> Error {
    Error::new("RangeError: Maximum call stack size exceeded.")
}

impl Engine {
    pub(crate) fn buffers(&self) -> &crate::object::Buffers {
        &self.0.buffers
    }

    pub fn new(source: impl Source + 'static) -> Self {
        let e = Self(Rc::new(Inner {
            buffers: Default::default(),
            ids: Cell::new(1),
            ownership_changed: Cell::new(false),
            told_of_end: RefCell::default(),
            destruction_walk: RefCell::default(),
            call_frames: RefCell::default(),
            source: Box::new(source),
            natives: RefCell::default(),
            modules: RefCell::default(),
            by_name: RefCell::default(),
            dirs: RefCell::default(),
            docs: RefCell::default(),
            embedded: RefCell::default(),
            given_text: RefCell::default(),
            unchecked: RefCell::default(),
            mistakes: RefCell::default(),
            sound: RefCell::default(),
            running: RefCell::default(),
            known: Cell::default(),
            reads: RefCell::default(),
            scopes: RefCell::default(),
            libraries: RefCell::default(),
            tasks: RefCell::default(),
            after_turn: RefCell::default(),
            poll_hooks: RefCell::default(),
            timers: RefCell::default(),
            warn: RefCell::default(),
            log: RefCell::default(),
            language: RefCell::default(),
            worker_wake: RefCell::new(Arc::new(|| {})),
            wake: RefCell::default(),
            polling: Cell::default(),
            turns: Cell::default(),
            work: Cell::default(),
            objects: Cell::default(),
            singletons: RefCell::default(),
            provided: RefCell::default(),
            frame_slice: Cell::default(),
            incubators: RefCell::default(),
            incubating: RefCell::default(),
            js: Js::new(),
            depth: Cell::new(0),
            // Match the default live session budget, including callbacks that never enter JS.
            stack: Cell::new(512 << 10),
            types: Cell::new(0),
            making: Cell::new(0),
            parts: RefCell::default(),
            assembling: Cell::default(),
            settling: Cell::default(),
            telling: RefCell::default(),
            bound: Cell::new((u64::MAX, 0)),
            clock: Cell::default(),
            imports: Cell::default(),
            holders: RefCell::default(),
            #[cfg(feature = "profile-qml")]
            startup: Cell::new(None),
            failed: RefCell::default(),
        }));
        e.js().start(&e);
        builtin::register(&e);
        e
    }

    pub fn downgrade(&self) -> WeakEngine {
        WeakEngine(Rc::downgrade(&self.0))
    }

    #[cfg(feature = "profile-qml")]
    fn report(&self, stage: &str) {
        eprint!("{}", crate::profile::report(stage, self.0.docs.borrow().values().flatten()));
    }

    pub(crate) fn source(&self) -> &dyn Source {
        &*self.0.source
    }

    /// What is written in a document, if it can still be read.
    pub(crate) fn document_text(&self, url: &str) -> Option<Cow<'static, str>> {
        let atom = Atom::new(url);
        if let Some((_, text)) = self.0.given_text.borrow().as_ref().filter(|(a, _)| *a == atom) {
            return Some(Cow::Owned(text.to_string()));
        }
        match self.0.embedded.borrow().get(&atom) {
            Some(text) => Some(Cow::Borrowed(text)),
            None => self.0.source.text(url).map(Cow::Owned),
        }
    }

    pub fn js(&self) -> &Js {
        &self.0.js
    }

    pub fn next_id(&self) -> u64 {
        self.0.ids.replace(self.0.ids.get() + 1)
    }

    pub(crate) fn count_object(&self, is_new: bool) {
        let n = self.0.objects.get();
        self.0.objects.set(if is_new { n + 1 } else { n - 1 });
        self.0.work.set(self.0.work.get() + 1);
    }

    /// How many objects were made and how many ended, together.
    pub fn work(&self) -> u64 {
        self.0.work.get()
    }

    /// How many objects there are.
    pub fn objects(&self) -> usize {
        self.0.objects.get()
    }

    /// Numbers the types objects are printed with.
    pub(crate) fn next_type(&self) -> u32 {
        self.0.types.replace(self.0.types.get() + 1)
    }

    pub(crate) fn making_starts(&self) {
        self.0.making.set(self.0.making.get() + 1);
    }

    /// Says whether objects are being put together, and returns what was said before.
    pub(crate) fn assemble(&self, on: bool) -> bool {
        self.0.assembling.replace(on)
    }

    pub(crate) fn settle(&self, f: impl FnOnce()) {
        let before = self.0.settling.replace(self.0.settling.get() + 1);
        f();
        self.0.settling.set(before);
    }

    pub(crate) fn clock(&self) -> u64 {
        self.0.clock.get()
    }

    pub(crate) fn tick(&self) -> u64 {
        self.0.clock.set(self.0.clock.get() + 1);
        self.0.clock.get()
    }

    /// Lets a reader know that a bindable property changed.
    pub(crate) fn tell(&self, o: &Obj, slot: Slot, b: &Handle) {
        self.0.telling.borrow_mut().push((o.id(), slot, b.address()));
        b.dirty(o, SigId::changed(slot));
        self.0.telling.borrow_mut().pop();
    }

    /// Whether a reader hears of a property while an earlier change of it still keeps it busy.
    pub(crate) fn tells_again(&self, o: &Obj, slot: Option<Slot>, b: &Handle) -> bool {
        let Some(slot) = slot else { return false };
        self.0.telling.borrow().iter().filter(|&&t| t == (o.id(), slot, b.address())).count() > 1
    }

    pub(crate) fn bound(&self) -> &Cell<(u64, Slot)> {
        &self.0.bound
    }

    pub(crate) fn settling(&self) -> u32 {
        self.0.settling.get()
    }

    pub(crate) fn is_assembling(&self) -> bool {
        self.0.assembling.get()
    }

    pub(crate) fn finish_later(&self, owner: &Obj, slot: Slot, mut part: Making) {
        part.pause();
        self.0.parts.borrow_mut().push((owner.downgrade(), slot, part));
    }

    pub(crate) fn has_unfinished(&self) -> bool {
        !self.0.parts.borrow().is_empty()
    }

    /// The slots of the parts that wait for their owner.
    pub(crate) fn unfinished(&self, owner: &Obj) -> SmallVec<[Slot; 4]> {
        self.0.parts.borrow().iter().filter(|p| p.0.is(owner)).map(|p| p.1).collect()
    }

    pub(crate) fn finish_part(&self, owner: &Obj, slot: Slot) {
        let part = {
            let mut all = self.0.parts.borrow_mut();
            let at = all.iter().position(|p| p.1 == slot && p.0.is(owner));
            at.map(|i| all.remove(i).2)
        };
        if let Some(mut part) = part {
            part.resume();
            if let Err(e) = part.finish() {
                self.warn(&e);
            }
        }
    }

    /// Lets go of parts whose owner never got that far.
    pub(crate) fn forget_parts(&self) {
        let gone: Vec<_> = {
            let mut all = self.0.parts.borrow_mut();
            let (kept, gone) =
                std::mem::take(&mut *all).into_iter().partition(|p| p.0.upgrade().is_some_and(|o| !o.is_destroyed()));
            *all = kept;
            gone
        };
        drop(gone);
    }

    pub(crate) fn making_ends(&self) {
        self.0.making.set(self.0.making.get() - 1);
        #[cfg(feature = "profile-qml")]
        if self.0.making.get() == 0
            && let Some((start, loaded)) = self.0.startup.take()
        {
            eprintln!(
                "QML load={:?} creation and completion={:?} total={:?}",
                loaded - start,
                loaded.elapsed(),
                start.elapsed()
            );
            self.report("tree");
        }
        while self.0.making.get() == 0 {
            let Some((b, e)) = self.0.failed.borrow_mut().pop() else { break };
            if b.upgrade().is_some_and(|b| b.is_live()) {
                self.warn(&e);
            }
        }
    }

    /// What came of a binding's last run. An error made while a tree is being made waits for its end.
    #[inline]
    pub(crate) fn binding_ran(&self, b: &Handle, e: Option<Error>) {
        if e.is_some() || !self.0.failed.borrow().is_empty() {
            self.binding_warning(b, e);
        }
    }

    fn binding_warning(&self, b: &Handle, e: Option<Error>) {
        if self.0.making.get() == 0 {
            return e.iter().for_each(|e| self.warn(e));
        }
        let mut failed = self.0.failed.borrow_mut();
        let at = failed.iter().position(|(o, _)| o.upgrade().is_some_and(|active| std::ptr::eq(&*active, &**b)));
        match (at, e) {
            (Some(i), Some(e)) => failed[i].1 = e,
            (None, Some(e)) => failed.push((b.downgrade(), e)),
            (Some(i), None) => drop(failed.remove(i)),
            (None, None) => {}
        }
    }

    /// Keeps something of the crates above for their types to find: one of each Rust type.
    pub fn provide<T: 'static>(&self, v: Rc<T>) {
        self.0.provided.borrow_mut().insert(TypeId::of::<T>(), v);
    }

    pub fn provided<T: 'static>(&self) -> Option<Rc<T>> {
        self.0.provided.borrow().get(&TypeId::of::<T>())?.clone().downcast().ok()
    }

    /// The same, made at the first use.
    pub fn provided_or<T: 'static>(&self, make: impl FnOnce() -> T) -> Rc<T> {
        self.provided().unwrap_or_else(|| {
            let v = Rc::new(make());
            self.provide(v.clone());
            v
        })
    }

    // Types

    pub fn native_type(&self, class: &'static Class) -> Rc<Type> {
        let key = std::ptr::from_ref(class);
        if let Some(t) = self.0.natives.borrow().get(&key) {
            return t.clone();
        }
        let base = class.base.map(|b| self.native_type(b));
        let t = Rc::new(Type::native(class, base));
        self.0.natives.borrow_mut().insert(key, t.clone());
        t
    }

    /// Has objects of a class made with another type from now on, one derived from the class's own.
    /// `None` brings back its own. For attached objects with properties only their view knows.
    pub fn swap_native_type(&self, class: &'static Class, to: Option<Rc<Type>>) -> Option<Rc<Type>> {
        let mut natives = self.0.natives.borrow_mut();
        let key = std::ptr::from_ref(class);
        match to {
            Some(t) => natives.insert(key, t),
            None => natives.remove(&key),
        }
    }

    /// Adds types to a module, which starts to exist with the first.
    pub fn register(&self, uri: &str, also: &[&str], classes: &[(&'static str, &'static Class)]) {
        for (name, c) in classes {
            self.0.by_name.borrow_mut().entry(name).or_insert(c);
            self.0.by_name.borrow_mut().entry(c.name).or_insert(c);
        }
        let types = classes.iter().map(|(n, c)| (Atom::new(n), TypeLoc::Class(c)));
        if let Some(m) = self.0.modules.borrow().get(uri) {
            m.types.borrow_mut().extend(types);
            return;
        }
        let also = also.iter().filter_map(|u| self.0.modules.borrow().get(*u).cloned()).collect();
        let m = Module { types: RefCell::new(types.collect()), also, ..Module::default() };
        self.0.modules.borrow_mut().insert(uri.into(), Rc::new(m));
    }

    /// Ship a QML document with a module. Compile on first use and retain its source across reloads.
    pub fn register_embedded(&self, uri: &str, name: &str, url: &str, source: &'static str) {
        self.0.embedded.borrow_mut().insert(Atom::new(url), source);
        self.register_document(uri, name, url);
    }

    /// Adds a type written in QML to a module.
    pub fn register_document(&self, uri: &str, name: &str, url: &str) {
        self.register(uri, &[], &[]);
        if let Some(m) = self.0.modules.borrow().get(uri) {
            m.types.borrow_mut().insert(Atom::new(name), TypeLoc::Qml(Origin { url: Atom::new(url), inline: None }));
        }
    }

    pub fn module(&self, uri: &str) -> Option<Rc<Module>> {
        self.0.modules.borrow().get(uri).cloned()
    }

    pub fn is_imported(&self, uri: &str) -> bool {
        self.module(uri).is_some_and(|m| m.used.get() != 0)
    }

    pub(crate) fn holders(&self) -> &RefCell<FxHashMap<u64, Vec<(WeakObj, u32)>>> {
        &self.0.holders
    }

    pub(crate) fn next_import(&self) -> u32 {
        self.0.imports.set(self.0.imports.get() + 1);
        self.0.imports.get()
    }

    pub fn module_dir(&self, uri: &str) -> Option<Rc<Dir>> {
        self.dir(&self.0.source.module(uri)?)
    }

    pub(crate) fn stand_ins(&self, uri: &str) -> Vec<Rc<Dir>> {
        self.0.source.stand_ins(uri).iter().filter_map(|folder| self.dir(folder)).collect()
    }

    /// The native class a type's name stands for in any module: for attached properties reached from JavaScript.
    pub fn class_named(&self, name: &str) -> Option<&'static Class> {
        self.0.by_name.borrow().get(name).copied()
    }

    pub fn dir(&self, folder: &str) -> Option<Rc<Dir>> {
        let folder = if folder.ends_with('/') { folder.to_owned() } else { format!("{folder}/") };
        if let Some(d) = self.0.dirs.borrow().get(&folder) {
            return d.clone();
        }
        let d = self.0.source.list(&folder).map(|files| {
            let listed = files.iter().any(|f| f == "qmldir");
            let qmldir = listed.then(|| self.0.source.text(&format!("{folder}qmldir"))).flatten();
            Rc::new(Dir::new(&folder, &files, qmldir.as_deref()))
        });
        self.0.dirs.borrow_mut().insert(folder, d.clone());
        d
    }

    // Documents

    /// The linked document, without checking what is in it.
    pub fn doc(&self, url: &str) -> Result<Doc, Error> {
        let atom = Atom::new(url);
        if let Some(d) = self.0.docs.borrow().get(&atom) {
            return d.clone();
        }
        let source = self.0.embedded.borrow().get(&atom).copied();
        let made = match source {
            Some(text) => dux_qml::compile(url, text)
                .map(Arc::new)
                .map_err(|errors| errors.into_iter().map(Error::from).collect()),
            None => self.0.source.unit(url),
        }
        .map_err(|all| {
            let mut all = all.into_iter();
            let first = all.next().unwrap_or_else(|| Error::new(format!("{url}: File not found")));
            all.fold(first, Error::and)
        })
        .and_then(|unit| Doc::new(self, unit));
        self.0.docs.borrow_mut().insert(atom, made.clone());
        if let Ok(d) = &made
            && !self.0.source.trusts(url)
        {
            self.0.unchecked.borrow_mut().push(d.clone());
        }
        made
    }

    /// Makes sure a document a property's type names gets loaded and checked with the rest.
    pub fn expect_doc(&self, url: Atom) -> Result<(), Error> {
        self.doc(url.str()).map(|_| ())
    }

    pub fn qml_type(&self, o: Origin) -> Result<Rc<Type>, Error> {
        let doc = self.doc(o.url.str())?;
        let component = match o.inline {
            None => 0,
            Some(name) => doc
                .inline_component(name)
                .ok_or_else(|| Error::new(format!("{name} is not a component of {}", doc.url())))?,
        };
        doc.component_type(component)
    }

    /// Loads a document and everything it uses. If something is wrong, tells what, with the way there.
    pub fn load(&self, url: &str) -> Result<Rc<Type>, Vec<Error>> {
        let atom = Atom::new(url);
        let ty = self.qml_type(Origin { url: atom, inline: None });
        let checked = self.check_loaded();
        self.sound(atom)?;
        if ty.is_ok() && !checked.is_empty() && self.0.mistakes.borrow().is_empty() {
            self.0.source.checked(&checked);
        }
        ty.map_err(|e| vec![e])
    }

    /// Looks for mistakes in what was loaded since the last time, and gives the urls.
    fn check_loaded(&self) -> Vec<Atom> {
        let mut checked = Vec::new();
        loop {
            let Some(d) = self.0.unchecked.borrow_mut().pop() else { break };
            let errors = d.check();
            if !errors.is_empty() {
                self.0.mistakes.borrow_mut().insert(d.atom(), errors);
            }
            checked.push(d.atom());
        }
        checked
    }

    /// Whether a document and all it uses are free of mistakes.
    fn sound(&self, url: Atom) -> Result<(), Vec<Error>> {
        if self.0.mistakes.borrow().is_empty() {
            return Ok(());
        }
        let mut seen = FxHashSet::default();
        let faults = self.faults(url, &mut seen);
        if !faults.is_empty() {
            return Err(faults);
        }
        self.0.sound.borrow_mut().extend(seen);
        Ok(())
    }

    pub(crate) fn is_sound(&self, url: Atom) -> bool {
        self.0.sound.borrow().contains(&url)
    }

    pub(crate) fn known_doc(&self, url: Atom) -> Option<Result<Doc, Error>> {
        self.0.docs.borrow().get(&url).cloned()
    }

    /// All that is wrong in a document that was loaded, where [`Self::load`] gives only the first.
    pub fn mistakes(&self, url: &str) -> Vec<Error> {
        self.0.mistakes.borrow().get(&Atom::new(url)).cloned().unwrap_or_default()
    }

    /// Forgets all documents, for a reload. Objects made from them keep working.
    pub fn forget_documents(&self) {
        for doc in self.0.docs.take().into_values().flatten() {
            doc.unlink();
        }
        self.0.dirs.borrow_mut().clear();
        self.0.unchecked.borrow_mut().clear();
        self.0.mistakes.borrow_mut().clear();
        self.0.sound.borrow_mut().clear();
    }

    /// For one of which nothing was made: no code runs that still looks names up in it.
    fn forget_document(&self, doc: &Doc) {
        self.0.docs.borrow_mut().remove(&doc.atom());
        self.0.mistakes.borrow_mut().remove(&doc.atom());
        doc.unlink();
    }

    /// Whether a document is known to be free of mistakes.
    pub(crate) fn trusts(&self, url: &str) -> bool {
        self.0.source.trusts(url)
    }

    pub(crate) fn linked(&self) -> Vec<Doc> {
        self.0.docs.borrow().values().flatten().cloned().collect()
    }

    /// Forgets what was linked for components that have no instance now, such as those of a popup that closed.
    pub fn release_unused(&self) {
        crate::Tidy::new(self, None, true).go_on(self, || true);
    }

    /// Before the garbage collection that comes before a [`crate::Tidy`]: lets go of what is kept to call the
    /// functions of documents quickly, of those that weren't called since the last time or of `all`.
    pub fn forget_calls(&self, all: bool) {
        self.linked().iter().for_each(|d| self.js().release_code(d, Some(all)));
    }

    pub(crate) fn singletons(&self) -> Vec<Obj> {
        self.0.singletons.borrow().clone()
    }

    /// Loads a document and makes its root.
    pub fn create(&self, url: &str) -> Result<Obj, Vec<Error>> {
        self.begin(url)?.finish().map_err(|e| vec![e])
    }

    /// The first half of [`Self::create`]: the objects are there, their bindings haven't run.
    pub fn begin(&self, url: &str) -> Result<Making, Vec<Error>> {
        #[cfg(feature = "profile-qml")]
        let start = Instant::now();
        let ty = self.load(url)?;
        #[cfg(feature = "profile-qml")]
        if self.0.making.get() == 0 {
            self.0.startup.set(Some((start, Instant::now())));
        }
        Making::start(self, &Recipe::Type(ty), None, None, None).map_err(|e| vec![e])
    }

    /// Makes the root of a unit that no url leads to, for a parent.
    pub fn create_unit(&self, unit: Unit, text: &str, parent: &Obj) -> Result<Obj, Vec<Error>> {
        let one = |e| vec![e];
        let doc = Doc::new(self, Arc::new(unit)).map_err(one)?;
        let outer = self.0.given_text.replace(Some((doc.atom(), text.into())));
        let checked = self.check_unit(&doc);
        self.0.given_text.replace(outer);
        let ty = checked.and_then(|()| doc.component_type(0).map_err(one));
        let ty = ty.inspect_err(|_| self.forget_document(&doc))?;
        let m = Making::start(self, &Recipe::Type(ty), None, None, parent.ctx().as_ref()).map_err(one)?;
        m.root().keep(false);
        builtin::adopt(m.root(), parent);
        m.finish().map_err(one)
    }

    fn check_unit(&self, doc: &Doc) -> Result<(), Vec<Error>> {
        // Known by its url while it is linked: its types name themselves by it.
        let previous = self.0.docs.borrow_mut().insert(doc.atom(), Ok(doc.clone()));
        if let Some(Ok(previous)) = previous {
            previous.unlink();
        }
        self.0.unchecked.borrow_mut().push(doc.clone());
        self.check_loaded();
        self.sound(doc.atom())
    }

    pub fn singleton(&self, ty: &Rc<Type>) -> Result<Obj, Error> {
        if let Some(o) = ty.instance.get() {
            return Ok(o.clone());
        }
        // A type held by its own instance cannot own that instance too.
        if let Some(o) = self.0.singletons.borrow().iter().find(|o| Rc::ptr_eq(o.ty(), ty)) {
            return Ok(o.clone());
        }
        if ty.creating.replace(true) {
            return Err(Error::new(format!("Singleton {} needs itself to be created", ty.name)));
        }
        let made = self.untracked(|| {
            let m = Making::start(self, &Recipe::Type(ty.clone()), None, None, None)?;
            // Its own code may name it from here on.
            self.0.singletons.borrow_mut().push(m.root().clone());
            m.finish()
        });
        ty.creating.set(false);
        made
    }

    pub(crate) fn is_library(&self, url: &str) -> bool {
        self.doc(url).is_ok_and(|d| matches!(d.script_kind(), Some(ScriptKind::Library | ScriptKind::Module)))
    }

    /// The members of a script: of the one instance libraries have, or of a new one for a document's.
    pub(crate) fn script(&self, url: &str, importer: Option<&Ctx>) -> Result<Value, Error> {
        let doc = self.doc(url)?;
        if let Some(root) = importer.and_then(Ctx::root) {
            // Its code goes on for as long as the document's own.
            let scope = root.scope(&Ctx::of_script(&doc, importer.cloned()));
            return self.untracked(|| self.run_script(&scope));
        }
        if doc.script_kind() == Some(ScriptKind::Module) {
            return self.module_namespace(&doc);
        }
        if let Some(v) = doc.inner_script().get() {
            return Ok(v.clone());
        }
        let ctx = Ctx::of_script(&doc, None);
        let holder = Obj::of(self, &builtin::QT_OBJECT);
        let scope = holder.scope(&ctx);
        self.0.scopes.borrow_mut().scripts.push(scope.clone());
        self.js().own(&holder);
        let v = self.untracked(|| self.run_script(&scope))?;
        let v = doc.inner_script().get_or_init(|| v).clone();
        if let Value::Js(script) = &v
            && doc.script_kind() == Some(ScriptKind::Library)
            && doc.unit().function_count() > 1
        {
            self.0.libraries.borrow_mut().insert(script.root(), scope);
        }
        Ok(v)
    }

    fn run_script(&self, scope: &Rc<Scope>) -> Result<Value, Error> {
        // What runs without the JavaScript engine doesn't use its `this`.
        if scope.function(0).native.is_some() {
            return self.call_code(scope, 0, &[]);
        }
        self.deeper(|| self.js().run_script(scope))
    }

    /// The scope of a library with programs, by its members.
    pub(crate) fn library(&self, script: &crate::js::JsRef) -> Option<Rc<Scope>> {
        self.0.libraries.borrow().get(&script.root()).filter(|s| !s.ctx.doc().replaced()).cloned()
    }

    /// The object with a JavaScript module's exports. All modules it needs are linked before the first one runs.
    fn module_namespace(&self, doc: &Doc) -> Result<Value, Error> {
        let mut bodies = Vec::new();
        let namespace = self.link_module(doc, &mut bodies)?;
        for body in bodies {
            // What it exported until it failed stays.
            if let Err(e) = self.untracked(|| self.js().module_run(&body)) {
                self.warn(&e);
            }
        }
        Ok(namespace)
    }

    /// Adds what is to run to `bodies`, with what a module imports before itself.
    fn link_module(&self, doc: &Doc, bodies: &mut Vec<Value>) -> Result<Value, Error> {
        if let Some(e) = doc.link_error().get() {
            return Err(e.clone());
        }
        if let Some(v) = doc.inner_script().get() {
            return Ok(v.clone());
        }
        self.link_new_module(doc, bodies).inspect_err(|e| {
            let _ = doc.link_error().set(e.clone());
        })
    }

    fn link_new_module(&self, doc: &Doc, bodies: &mut Vec<Value>) -> Result<Value, Error> {
        let Some(module) = doc.unit().head().and_then(|h| h.script?.module) else {
            return self.script(doc.url(), None);
        };
        let js = self.js();
        let holder = Obj::of(self, &builtin::QT_OBJECT);
        let scope = holder.scope(&Ctx::of_script(doc, None));
        self.0.scopes.borrow_mut().scripts.push(scope.clone());
        js.own(&holder);
        let body = self.untracked(|| self.call_code(&scope, 0, &[]))?;
        let namespace = js.module_open(&body)?;
        // It is there before its imports, for when they import it in turn.
        let namespace = doc.inner_script().get_or_init(|| namespace).clone();
        let mut imports = Vec::new();
        for url in doc.imported_scripts() {
            imports.push(self.link_module(&self.doc(&url)?, bodies)?);
        }
        let stars: Vec<Value> = module.stars.iter().filter_map(|i| imports.get(*i as usize).cloned()).collect();
        js.module_link(&namespace, &stars)?;
        for (from, name) in &module.needs {
            if !imports.get(*from as usize).is_some_and(|m| js.has_property(m, name)) {
                let e = Error::new(format!("ReferenceError: Unable to resolve import reference {name}"));
                return Err(e.at(doc.url(), dux_qml::unit::Pos { line: 1, column: 1 }));
            }
        }
        bodies.push(body);
        Ok(namespace)
    }

    /// What a type's name or an import's alias is in an expression.
    pub fn type_value(&self, scope: &Rc<Scope>, t: &TypeRef) -> Result<Value, Error> {
        self.type_value_on(scope.ctx.doc(), scope.obj.clone(), t)
    }

    /// The same after `item.`, whose attached objects it reaches.
    pub(crate) fn type_value_on(&self, doc: &Doc, on: WeakObj, t: &TypeRef) -> Result<Value, Error> {
        Ok(match t {
            TypeRef::Type(ty) if ty.singleton => Value::Object(self.singleton(ty)?),
            TypeRef::Type(ty) => Value::Type(Rc::new(TypeValue::Type { ty: ty.clone(), on })),
            TypeRef::Namespace(alias) => {
                Value::Type(Rc::new(TypeValue::Namespace { doc: doc.clone(), alias: *alias, on }))
            }
        })
    }

    /// `QtQuick/Item`, as Qt prints a native type that is used as a value.
    pub(crate) fn qualified(&self, class: &'static Class) -> String {
        let modules = self.0.modules.borrow();
        let has =
            |m: &Module| matches!(m.find(Atom::new(class.name)), Some(TypeLoc::Class(c)) if std::ptr::eq(c, class));
        // The shortest is the public one of those that export it.
        let uris = modules.iter().filter(|(_, m)| has(m)).map(|(uri, _)| uri);
        match uris.min_by_key(|uri| (uri.len(), uri.as_str())) {
            Some(uri) => format!("{uri}/{}", class.name),
            None => class.name.to_owned(),
        }
    }

    pub fn global(&self, name: &str) -> Option<Value> {
        self.js().global(name)
    }

    // Dependencies

    /// Notes that the running binding read a slot.
    pub fn track(&self, obj: &Obj, slot: Slot) {
        // Adding a reader only updates weak links and cannot call out.
        if let Some(b) = self.0.running.borrow().as_ref() {
            b.depend(obj, slot);
        }
    }

    pub(crate) fn capturing(&self) -> bool {
        self.0.running.borrow().is_some()
    }

    /// Runs `f`, which gets a property for the running binding. The value may be made on the way, which is no news to
    /// the one who asked for it.
    pub fn reading<T>(&self, obj: &Obj, slot: Slot, f: impl FnOnce() -> T) -> T {
        let Some(b) = self.0.running.borrow().clone() else { return f() };
        self.0.reads.borrow_mut().push((b, obj.id(), slot));
        let r = f();
        self.0.reads.borrow_mut().pop();
        r
    }

    pub(crate) fn is_reading(&self, b: &Handle, obj: &Obj, slot: Option<Slot>) -> bool {
        self.0
            .reads
            .borrow()
            .iter()
            .rev()
            .find(|(active, ..)| std::ptr::eq(&**active, &**b))
            .is_some_and(|(_, o, s)| *o == obj.id() && Some(*s) == slot)
    }

    pub(crate) fn capture<T>(&self, b: &Handle, f: impl FnOnce() -> T) -> T {
        let before = self.0.running.replace(Some(b.clone()));
        let known = self.0.known.take();
        let r = f();
        *self.0.running.borrow_mut() = before;
        self.0.known.set(known);
        r
    }

    pub(crate) fn known_inputs(&self) -> &Cell<Option<Box<Known>>> {
        &self.0.known
    }

    /// Runs `f` without its reads counting for the binding that runs now.
    pub fn untracked<T>(&self, f: impl FnOnce() -> T) -> T {
        let before = self.0.running.take();
        let r = f();
        *self.0.running.borrow_mut() = before;
        r
    }

    // Code

    pub(crate) fn add_scope(&self, s: &Rc<Scope>) -> u64 {
        let mut all = self.0.scopes.borrow_mut();
        if let Some(i) = all.free.pop() {
            all.all[i as u32 as usize] = Some(s.weak());
            return i;
        }
        // The VM has 0 for functions without one.
        if all.all.is_empty() {
            all.all.push(None);
        }
        all.all.push(Some(s.weak()));
        all.all.len() as u64 - 1
    }

    pub(crate) fn remove_scope(&self, handle: u64) {
        // A JS closure may outlive its object. Reuse the slot with a different generation.
        let mut scopes = self.0.scopes.borrow_mut();
        let index = handle as u32 as usize;
        if let Some(slot) = scopes.all.get_mut(index)
            && slot.as_ref().and_then(Weak::upgrade).is_some_and(|s| s.handle() == handle)
        {
            *slot = None;
            if let Some(next) = handle.checked_add(1 << 32) {
                scopes.free.push(next);
            }
            let parameters = if scopes.parameters.is_empty() { None } else { scopes.parameters.remove(&handle) };
            // They may be the last to hold an object, which ends scopes too.
            drop(scopes);
            drop(parameters);
        }
    }

    pub(crate) fn set_parameters(&self, scope: u64, args: Vec<Value>) {
        self.0.scopes.borrow_mut().parameters.insert(scope, args);
    }

    pub(crate) fn parameter(&self, scope: u64, i: usize) -> Value {
        let scopes = self.0.scopes.borrow();
        scopes.parameters.get(&scope).and_then(|all| all.get(i)).cloned().unwrap_or_default()
    }

    pub(crate) fn scope(&self, handle: u64) -> Option<Rc<Scope>> {
        let s = self.0.scopes.borrow().all.get(handle as u32 as usize)?.as_ref()?.upgrade()?;
        (s.handle() == handle).then_some(s)
    }

    /// Keeps a handler's scope for closures made in it. The oldest go when there are many.
    pub(crate) fn retire_scope(&self, s: Rc<Scope>) {
        const KEPT: usize = 4096;
        let gone = {
            let mut all = self.0.scopes.borrow_mut();
            all.kept.push_back(s);
            if all.kept.len() > KEPT { all.kept.pop_front() } else { None }
        };
        if let Some(s) = gone {
            s.end();
        }
    }

    /// How much native stack nested calls may use, once, before any code runs. The thread must have more. By default
    /// it is what every thread has.
    pub fn set_stack(&self, bytes: usize) {
        self.0.stack.set(bytes);
        self.js().set_stack(bytes);
    }

    pub(crate) fn stack_budget(&self) -> usize {
        self.0.stack.get()
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn on_enough_stack<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        psychoscript::with_stack(self.0.stack.get(), f)
    }

    /// None if calls are nested too deep already.
    #[inline]
    fn nested<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        let depth = self.go_deeper()?;
        let r = if Self::looks_at(depth) { self.on_enough_stack(f) } else { Some(f()) };
        self.back_to(depth);
        r
    }

    #[inline(always)]
    pub(crate) fn go_deeper(&self) -> Option<u32> {
        note_run();
        let depth = self.0.depth.get();
        self.0.depth.set(depth + 1);
        if depth < MAX_DEPTH {
            return Some(depth);
        }
        self.0.depth.set(depth);
        None
    }

    #[inline(always)]
    pub(crate) fn back_to(&self, depth: u32) {
        self.0.depth.set(depth);
    }

    #[inline(always)]
    pub(crate) fn looks_at(depth: u32) -> bool {
        depth % LOOK_EVERY == LOOK_EVERY - 1
    }

    #[cold]
    pub(crate) fn warn_too_deep(&self) {
        self.warn(&too_deep());
    }

    fn deeper<T>(&self, f: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
        self.nested(f).unwrap_or_else(|| Err(too_deep()))
    }

    /// Native callbacks can feed back into themselves without entering JavaScript.
    #[inline]
    pub(crate) fn notify(&self, f: impl FnOnce()) {
        if self.nested(f).is_none() {
            self.warn_too_deep();
        }
    }

    /// Calls a function of a document in a scope.
    pub(crate) fn call_code(&self, scope: &Rc<Scope>, func: u32, args: &[Value]) -> Result<Value, Error> {
        self.call_code_tracked(scope, func, args).0
    }

    /// The same, and whether something may still use the scope: a closure made in there.
    pub(crate) fn call_code_tracked(
        &self,
        scope: &Rc<Scope>,
        func: u32,
        args: &[Value],
    ) -> (Result<Value, Error>, bool) {
        let mut kept = false;
        let r = self.deeper(|| {
            let f = scope.function(func);
            if f.kind != dux_qml::unit::FunctionKind::Binding && f.native.is_some() {
                use dux_qml::unit::FunctionKind::{Handler, HandlerFunction};
                // Nobody needs the result of a handler.
                let r = if matches!(f.kind, Handler | HandlerFunction) {
                    crate::expr::run_waiting(scope, func, args)
                } else {
                    crate::expr::run(scope, func, args).map(|r| r.map(Ran::Ended))
                };
                match r {
                    Some(Ok(Ran::Ended(v))) => return Ok(v),
                    Some(Ok(Ran::Waits)) => {
                        kept = true;
                        return Ok(Value::Undefined);
                    }
                    Some(Err(e)) => return Err(e),
                    None => {}
                }
            }
            let (r, k) = self.js().call_code(self, scope, func, args);
            kept = k;
            r
        });
        (r, kept)
    }

    /// See [`crate::js::Js::call_live`].
    pub(crate) fn call_live(&self, scope: &Rc<Scope>, func: u32, args: &[Value], waits: bool) -> Result<Value, Error> {
        self.deeper(|| self.js().call_live(self, scope, func, args, waits))
    }

    /// Calls a function value for compiled code. `None` when it is none.
    pub(crate) fn call_value(
        &self,
        f: &Value,
        this: &Value,
        args: &[Value],
        waits: bool,
    ) -> Option<Result<Value, Error>> {
        self.deeper(|| Ok(self.js().call_value(f, this, args, waits))).unwrap_or_else(|e| Some(Err(e)))
    }

    /// Calls a method of a JavaScript object for compiled code.
    pub(crate) fn call_method_of(
        &self,
        o: &crate::js::JsRef,
        name: &str,
        args: &[Value],
        waits: bool,
    ) -> Result<Value, Error> {
        self.deeper(|| self.js().call_method_of(o, name, args, waits))
    }

    /// Calls a JavaScript function, or a method taken as one.
    pub fn call(&self, f: &Value, this: &Value, args: &[Value]) -> Result<Value, Error> {
        self.deeper(|| self.js().call(f, this, args))
    }

    /// Calls a function nobody needs the result of, so it may wait in [`Self::suspend`]. An error is a warning.
    pub fn run(&self, f: &Value, this: &Value, args: &[Value]) {
        if let Err(e) = self.run_function(f, this, args) {
            self.warn(&e);
        }
    }

    pub(crate) fn run_function(&self, f: &Value, this: &Value, args: &[Value]) -> Result<Ran, Error> {
        self.deeper(|| self.js().run_function(f, this, args))
    }

    /// Where JavaScript is, the innermost call first: `file:///a.qml:3`.
    pub fn script_places(&self) -> Vec<String> {
        let stack = self.js().with(|ctx| self.js().stack(ctx));
        crate::console::frames(&stack).map(|(_, place)| place.to_owned()).collect()
    }

    /// Runs code that waited.
    pub(crate) fn go_on(
        &self,
        waiting: &Waiting,
        result: Result<Value, Error>,
    ) -> Option<(Option<u64>, Result<Ran, Error>)> {
        self.deeper(|| Ok(self.js().go_on(waiting, result))).unwrap_or_else(|e| Some((None, Err(e))))
    }

    pub fn call_method(&self, obj: &Obj, index: u32, args: &[Value]) -> Result<Value, Error> {
        match obj.ty().methods[index as usize] {
            MethodInfo::Native { name, of } if of.name.ends_with(')') => {
                let converted = crate::signature::arguments(obj, name, of, args)?;
                (of.f)(obj, converted.as_deref().unwrap_or(args))
            }
            MethodInfo::Native { of, .. } => (of.f)(obj, args),
            MethodInfo::Qml { func, doc, name } => {
                let doc = &obj.ty().docs[doc as usize];
                let component = doc.function(func).component;
                let scope = obj
                    .scope_in(doc, component)
                    .ok_or_else(|| Error::new(format!("{name} belongs to an object that is gone")))?;
                self.call_code(&scope, func, args)
            }
        }
    }

    /// Calls a method by name, if the object has it.
    pub fn invoke(&self, obj: &Obj, name: &str, args: &[Value]) -> Option<Result<Value, Error>> {
        match obj.member(Atom::new(name))? {
            crate::types::Member::Method(i) => Some(self.call_method(obj, i, args)),
            crate::types::Member::Prop(s) => {
                let f = obj.get(s);
                matches!(f, Value::Js(_)).then(|| self.call(&f, &Value::Object(obj.clone()), args))
            }
            crate::types::Member::Signal(i) => {
                obj.emit(crate::types::SigId::signal(i as usize), args);
                Some(Ok(Value::Undefined))
            }
            crate::types::Member::Changed(_) => None,
        }
    }

    // Messages

    pub fn on_warning(&self, f: impl Fn(&Error) + 'static) {
        *self.0.warn.borrow_mut() = Some(Rc::new(f));
    }

    pub fn warn(&self, e: &Error) {
        if e.next.is_some() {
            let mut left = Some(e.clone());
            while let Some(mut e) = left {
                left = e.next.take();
                self.warn(&e);
            }
            return;
        }
        let callback = self.0.warn.borrow().clone();
        match callback {
            Some(f) => f(e),
            None => eprintln!("{e}"),
        }
    }

    pub fn on_log(&self, f: impl Fn(builtin::Level, &str) + 'static) {
        *self.0.log.borrow_mut() = Some(Rc::new(f));
    }

    pub fn log(&self, level: builtin::Level, text: &str) {
        let callback = self.0.log.borrow().clone();
        match callback {
            Some(f) => f(level, text),
            None => println!("{text}"),
        }
    }

    /// Logs under a category, if what takes the log knows of those.
    pub fn console_log(&self, category: &str, level: builtin::Level, text: &str) {
        if let Some(log) = self.provided::<crate::console::Logger>() {
            (log.0)(category, level, text)
        } else if self.0.log.borrow().is_some() {
            self.log(level, text)
        } else {
            eprintln!("{category}: {text}")
        }
    }

    // Translations

    /// Evaluates every translated text again.
    pub fn retranslate(&self) {
        let l = self.0.language.borrow().clone();
        if let Some(l) = l {
            l.announce(0);
        }
    }

    pub fn translate(&self, t: &Translation) -> Value {
        let l = self.0.language.borrow().clone();
        let l = l.unwrap_or_else(|| {
            let l = Obj::of(self, &builtin::QT_OBJECT);
            *self.0.language.borrow_mut() = Some(l.clone());
            l
        });
        self.track(&l, 0);
        let text = t.text.clone();
        Value::String(if t.plural >= 0 && text.contains("%n") {
            Rc::from(text.replace("%n", &t.plural.to_string()))
        } else {
            text
        })
    }

    // Time

    /// Called from any place that gives the event loop something to do.
    pub fn on_wake(&self, f: impl Fn() + 'static) {
        *self.0.wake.borrow_mut() = Some(Rc::new(f));
    }

    /// Install the event loop wake before starting services.
    pub fn set_waker(&self, wake: dux_scene::Waker) {
        *self.0.worker_wake.borrow_mut() = wake;
    }

    /// Workers call this handle after queuing results for an on_poll hook.
    pub fn waker(&self) -> dux_scene::Waker {
        self.0.worker_wake.borrow().clone()
    }

    fn wake(&self) {
        let wake = self.0.wake.borrow().clone();
        if let Some(f) = wake {
            f();
        }
    }

    /// For what [`Self::event_deadline`] tells of, which the loop asks for after each poll anyway.
    fn wake_for_deadline(&self) {
        if !self.0.polling.get() {
            self.wake();
        }
    }

    /// Runs `f` at the next turn of the event loop.
    pub fn later(&self, f: impl FnOnce() + 'static) {
        self.0.tasks.borrow_mut().push_back(Box::new(f));
        self.wake_for_deadline();
    }

    /// Run after the current batch of deferred calls, due timers and JS
    /// jobs. A call made outside poll runs at the end of the next turn.
    pub fn after_turn(&self, f: impl FnOnce() + 'static) {
        self.0.after_turn.borrow_mut().push(Box::new(f));
        self.wake_for_deadline();
    }

    #[track_caller]
    pub fn after(&self, d: Duration, f: impl FnOnce() + 'static) -> u64 {
        self.after_with_engine(d, move |_| f())
    }

    /// A self-rescheduling timer can use a captureless callback without
    /// retaining the engine or allocating a new closure on each wake.
    #[track_caller]
    pub fn after_with_engine(&self, d: Duration, f: impl FnOnce(&Engine) + 'static) -> u64 {
        self.add_timer(Instant::now().checked_add(d), slack(d), f)
    }

    /// Runs `f` at that time and up to `slack` later.
    #[track_caller]
    pub fn at(&self, due: Instant, slack: Duration, f: impl FnOnce(&Engine) + 'static) -> u64 {
        self.add_timer(Some(due), slack, f)
    }

    #[track_caller]
    fn add_timer(&self, due: Option<Instant>, slack: Duration, f: impl FnOnce(&Engine) + 'static) -> u64 {
        let id = self.next_id();
        if trace_timers() {
            eprintln!("dux-arm {id} {}", std::panic::Location::caller());
        }
        self.0.timers.borrow_mut().push(Timer { id, due, slack, f: Box::new(f) });
        self.wake_for_deadline();
        id
    }

    /// Lets a timer that is still waiting run `d` from now instead. The loop is not woken: it may be early, once.
    pub fn postpone(&self, id: u64, d: Duration) {
        if let Some(t) = self.0.timers.borrow_mut().iter_mut().find(|t| t.id == id) {
            t.due = Instant::now().checked_add(d);
        }
    }

    pub fn cancel(&self, id: u64) {
        let gone = {
            let mut t = self.0.timers.borrow_mut();
            t.iter().position(|t| t.id == id).map(|i| t.remove(i))
        };
        drop(gone);
    }

    /// Work started by a frame gets the intervening idle slice before the next
    /// batch of posted calls. Timers and the platform's deadline still bound it.
    pub fn frame_callbacks(&self, f: impl FnOnce()) {
        let previous = self.0.incubators.borrow().last().cloned();
        f();
        if self.0.incubators.borrow().last().is_some_and(|i| Some(i) != previous.as_ref()) {
            self.0.frame_slice.set(true);
        }
    }

    #[cfg(feature = "census")]
    pub(crate) fn is(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    #[cfg(feature = "census")]
    pub(crate) fn timer_count(&self) -> usize {
        self.0.timers.borrow().len()
    }

    /// Whether deferred work is due before the next idle slice.
    pub fn has_deferred(&self) -> bool {
        !(self.0.frame_slice.get() && self.has_incubators())
            && (!self.0.tasks.borrow().is_empty() || !self.0.after_turn.borrow().is_empty())
    }

    /// When the event loop has to call [`Self::poll`] again: now, later or never.
    pub fn next_due(&self) -> Option<Instant> {
        if self.has_incubators() {
            return Some(Instant::now());
        }
        self.event_deadline()
    }

    /// For loops that give incubation a separate post-draw budget.
    pub fn event_deadline(&self) -> Option<Instant> {
        if self.has_deferred() || self.js().has_jobs() {
            return Some(Instant::now());
        }
        let timers = self.0.timers.borrow();
        // The last that is due before one of them would be too late, so that one wakeup serves all up to there.
        let latest = timers.iter().filter_map(Timer::latest).min()?;
        timers.iter().filter_map(|t| t.due).filter(|due| *due <= latest).max()
    }

    /// Drain an external queue after a platform wake. Schedule its work with `later`.
    pub fn on_poll(&self, hook: fn(&Engine)) {
        let mut hooks = self.0.poll_hooks.borrow_mut();
        if !hooks.iter().any(|&h| std::ptr::fn_addr_eq(h, hook)) {
            hooks.push(hook);
        }
    }

    /// One turn of the event loop: what was put off until now, then timers that are due, the earliest first.
    pub fn poll(&self) {
        self.poll_inner(true);
    }

    /// Dispatch events without spending any of a due frame on incubation.
    pub fn poll_events(&self) {
        self.poll_inner(false);
    }

    fn poll_inner(&self, standalone: bool) {
        let nested = self.0.polling.replace(true);
        self.turn(standalone);
        self.0.polling.set(nested);
    }

    /// How many turns of the loop there were.
    pub(crate) fn turns(&self) -> u64 {
        self.0.turns.get()
    }

    /// The first part of [`Self::poll`]: what was put off, but no timers. Events of a window come after it.
    pub fn poll_posted(&self) {
        let nested = self.0.polling.replace(true);
        self.posted();
        self.0.polling.set(nested);
    }

    fn posted(&self) {
        let hooks = self.0.poll_hooks.borrow().clone();
        for drain in hooks {
            #[cfg(feature = "test-delays")]
            if crate::delays::hold(self, drain) {
                continue;
            }
            drain(self);
        }
        let tasks = std::mem::take(&mut *self.0.tasks.borrow_mut());
        tasks.into_iter().for_each(|t| t());
    }

    fn turn(&self, standalone: bool) {
        self.0.turns.set(self.0.turns.get() + 1);
        self.0.frame_slice.set(false);
        self.posted();
        let now = Instant::now();
        // Those started by the ones that run wait for the next turn.
        let last = self.0.ids.get();
        loop {
            let next = {
                let mut t = self.0.timers.borrow_mut();
                let i = (0..t.len())
                    .filter(|i| t[*i].due.is_some_and(|d| d <= now) && t[*i].id < last)
                    .min_by_key(|i| (t[*i].due, t[*i].id));
                i.map(|i| t.remove(i))
            };
            let Some(t) = next else { break };
            if trace_timers() {
                eprintln!("dux-fire {}", t.id);
            }
            (t.f)(self);
        }
        if standalone {
            self.incubate_until(Instant::now() + STANDALONE_SLICE);
        }
        self.js().turn();
        let mut callbacks = self.0.after_turn.take();
        for f in callbacks.drain(..) {
            f();
        }
        // These and what warned of a lost promise may have run code, and the loop may sleep now.
        self.js().forget_texts();
        if callbacks.capacity() > 0 && self.0.after_turn.borrow().is_empty() {
            self.0.after_turn.replace(callbacks);
        }
    }

    // Objects being made

    pub(crate) fn incubating(&self) -> Option<Incubator> {
        self.0.incubating.borrow().clone()
    }

    pub(crate) fn set_incubating(&self, i: Option<Incubator>) -> Option<Incubator> {
        self.0.incubating.replace(i)
    }

    pub(crate) fn add_incubator(&self, i: &Incubator) {
        self.0.incubators.borrow_mut().push(i.clone());
        self.wake();
    }

    pub(crate) fn remove_incubator(&self, i: &Incubator) {
        self.0.incubators.borrow_mut().retain(|o| o != i);
    }

    pub fn has_incubators(&self) -> bool {
        !self.0.incubators.borrow().is_empty()
    }

    /// Newest first. Check even before making the first object, since an
    /// overdue frame has no spare time. A single QML call is indivisible.
    pub fn incubate_until(&self, end: Instant) {
        self.0.frame_slice.set(false);
        #[cfg(feature = "test-delays")]
        let remaining = crate::delays::slice();
        let more = || {
            #[cfg(feature = "test-delays")]
            {
                if remaining.get() == 0 {
                    return false;
                }
                remaining.set(remaining.get() - 1);
            }
            Instant::now() < end
        };
        while more() {
            let next = self.0.incubators.borrow().last().cloned();
            let Some(i) = next else { break };
            i.resume(&more);
        }
    }

    /// Code called `Qt.quit()` or `Qt.exit(code)`.
    pub fn on_quit(&self, f: impl Fn(i32) + 'static) {
        if let Ok(qt) = self.singleton(&self.native_type(&builtin::QT)) {
            qt.on(builtin::qt::QUIT, move |_, a| f(a.first().map_or(0, |c| c.number() as i32)));
        }
    }

    /// Asks for the end of the program, as `Qt.exit()`.
    pub fn quit(&self, code: i32) {
        if let Ok(qt) = self.singleton(&self.native_type(&builtin::QT)) {
            qt.emit(builtin::qt::QUIT, &[f64::from(code).into()]);
        }
    }

    /// Destroys the singletons, and lets go of all documents and code. For the end of the program or of a reload:
    /// the objects others made have to be gone.
    pub fn shut_down(&self) {
        #[cfg(feature = "profile-qml")]
        self.report("shutdown");
        // A singleton can own delegates reading a second singleton made later.
        // End all their bindings before destroying any of those providers.
        // Keep the registry intact during onDestruction, which can itself
        // ask for a singleton we haven't made yet.
        let mut done = 0;
        loop {
            let count = self.0.singletons.borrow().len();
            if count <= done {
                break;
            }
            for i in (done..count).rev() {
                let o = self.0.singletons.borrow()[i].clone();
                o.retire();
            }
            done = count;
        }
        loop {
            let Some(o) = self.0.singletons.borrow_mut().pop() else { break };
            o.destroy();
        }
        loop {
            let Some(i) = self.0.incubators.borrow().last().cloned() else { break };
            i.cancel();
        }
        self.0.tasks.take();
        self.0.after_turn.take();
        self.0.timers.take();
        self.forget_documents();
        self.0.scopes.take();
        self.0.language.take();
        self.0.provided.take();
        self.0.warn.take();
        self.0.log.take();
        self.0.wake.take();
        self.js().shut_down();
    }

    /// Empty scratch space only. Take it out before running any handlers
    /// so that a nested destruction can safely use its own walk.
    pub(crate) fn destruction_walk(&self) -> &RefCell<Vec<Obj>> {
        &self.0.destruction_walk
    }

    /// Room for the frames of a run that calls something, empty.
    pub(crate) fn call_frames(&self) -> Vec<Frame> {
        self.0.call_frames.borrow_mut().pop().unwrap_or_default()
    }

    /// Keeps the room for the next run. Runs start inside of others, as a handler makes objects whose bindings call
    /// functions, so there is one for each of a few levels.
    pub(crate) fn keep_call_frames(&self, room: Vec<Frame>) {
        const LEVELS: usize = 8;
        const ROOM: usize = 16;
        let mut kept = self.0.call_frames.borrow_mut();
        if kept.len() < LEVELS && room.capacity() <= ROOM {
            kept.push(room);
        }
    }

    pub(crate) fn ownership_changed(&self) {
        self.0.ownership_changed.set(true);
    }

    /// Whether `run` gives an object another owner or destroys one. Such calls can be within one another.
    pub(crate) fn changes_ownership(&self, run: impl FnOnce()) -> bool {
        let before = self.0.ownership_changed.replace(false);
        run();
        let changed = self.0.ownership_changed.get();
        self.0.ownership_changed.set(before || changed);
        changed
    }

    /// Runs `end` without `Component.onDestruction` of these.
    pub(crate) fn without_end_of(&self, silent: &[Obj], end: impl FnOnce()) {
        let told = &self.0.told_of_end;
        let is_first = told.borrow().is_empty();
        told.borrow_mut().extend(silent.iter().map(Obj::id));
        end();
        if is_first {
            told.borrow_mut().clear()
        } else {
            silent.iter().for_each(|a| _ = told.borrow_mut().remove(&a.id()))
        }
    }

    /// `Component.onDestruction` of the instance that `all[0]` is the root of, with those made within it: an instance
    /// before those in it, and of these the newest first.
    ///
    /// Gives the other instances in `all` that still have something to run. Like what a handler makes there, they end
    /// when their owner is destroyed, however long that goes on. And whether something ran.
    ///
    /// What was made of the instance's components but is elsewhere hears it as well, and not again at its own end.
    pub(crate) fn about_to_destroy(
        &self,
        all: &mut Vec<Obj>,
        instance: Option<&Ctx>,
        ending: Ending,
    ) -> (SmallVec<[Obj; 2]>, bool) {
        const DESTRUCTION: SigId = builtin::component_attached::DESTRUCTION;
        type Senders = SmallVec<[Obj; 8]>;
        let is_heard = |a: &Obj| a.is_heard(DESTRUCTION);
        let senders = |all: &[Obj]| -> Senders {
            all.iter().filter(|o| !o.is_retired() && o.is_class(&builtin::COMPONENT_ATTACHED)).cloned().collect()
        };
        let mut found = senders(all);
        let root = all[0].clone();
        let outside = instance.map(|c| c.hearers_outside(&root)).unwrap_or_default();
        found.extend(outside.iter().cloned());
        let mut others = SmallVec::new();
        if !found.iter().any(is_heard) {
            return (others, false);
        }
        let mut done = FxHashSet::default();
        let is_first = self.0.told_of_end.borrow().is_empty();
        for pass in 0.. {
            others.clear();
            let mut told = SmallVec::<[_; 8]>::new();
            // Qt ends the component of a Loader twice, and then no more can be made of what is in it.
            let is_over = ending == Ending::Component && pass == 3;
            for a in found {
                let ctx = a.first_hearer(DESTRUCTION).or_else(|| a.parent().and_then(|o| o.own_ctx()));
                let is_own = |c: &Ctx| !is_over && c.chain().any(|c| Some(c) == instance);
                match ctx {
                    // A handler can connect another one, so keep even the currently silent senders.
                    None => told.push((None, a)),
                    Some(c) if is_own(&c) => told.push((Some((root.end_rank(&c, ending), c)), a)),
                    // The end of a part of an instance isn't told to it, not even later.
                    Some(c) => {
                        if is_heard(&a)
                            && let Some(o) = a.made_apart(&root, &c)
                            && !others.contains(&o)
                        {
                            others.push(o);
                        }
                    }
                }
            }
            if !told.iter().any(|(_, a)| is_heard(a)) {
                break;
            }
            // Object ids make this a total order.
            told.sort_unstable_by(|(left, a), (right, b)| {
                let order = match (left, right) {
                    (Some((i, l)), Some((j, r))) => i.cmp(j).then_with(|| l.end_order(r)),
                    _ => left.is_some().cmp(&right.is_some()),
                };
                order.then_with(|| a.id().cmp(&b.id()))
            });
            let changed = self.changes_ownership(|| {
                for (_, a) in &told {
                    if is_heard(a) && self.0.told_of_end.borrow_mut().insert(a.id()) {
                        self.untracked(|| a.emit(DESTRUCTION, &[]));
                    }
                }
            });
            // Most handlers only release application state.
            if !changed {
                break;
            }
            done.extend(told.iter().map(|(_, a)| a.id()));
            all.clear();
            root.walk_owned(all);
            found = senders(all);
            found.retain(|a| !done.contains(&a.id()));
        }
        outside.iter().for_each(Obj::told_its_end);
        if is_first {
            self.0.told_of_end.borrow_mut().clear();
        }
        (others, true)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct Empty;
    impl Source for Empty {
        fn unit(&self, _: &str) -> Result<Arc<Unit>, Vec<Error>> {
            unreachable!()
        }
    }

    #[test]
    fn closures_of_handlers_leave_libraries_alone() {
        struct Files;
        impl Source for Files {
            fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
                let text = match url.rsplit('/').next().unwrap() {
                    "inner.js" => ".pragma library\nfunction answer() { return 42 }",
                    "outer.js" => {
                        ".pragma library\n.import \"inner.js\" as Inner\nfunction answer() { return Inner.answer() }"
                    }
                    _ => {
                        r#"import QtQml
                        import "outer.js" as Outer
                        QtObject {
                            property var kept: Outer.answer
                            signal told(int n)
                            onTold: kept = () => n
                            function tell(count) { for (let i = 0; i < count; i++) told(i) }
                            function answer() { return Outer.answer() }
                        }"#
                    }
                };
                // Compiled code holds on to its scope itself.
                let mut tree = dux_qml::compile(url, text).unwrap().tree().unwrap();
                tree.functions.iter_mut().for_each(|f| f.native = None);
                Ok(Arc::new(Unit::from(&tree)))
            }
        }
        let e = Engine::new(Files);
        e.on_warning(|w| assert!(w.message.starts_with("Parameter \"n\" is not declared"), "{w}"));
        let o = e.create("file:///Main.qml").unwrap();
        e.invoke(&o, "tell", &[4200.into()]).unwrap().unwrap();
        assert_eq!(e.invoke(&o, "answer", &[]).unwrap().unwrap().number(), 42.);
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn text_with_a_mistake_leaves_nothing_behind() {
        struct Files(Rc<Cell<usize>>);
        impl Source for Files {
            fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
                let text = r#"import QtQml
                    QtObject {
                        function attempt() {
                            try { Qt.createQmlObject("import QtQml; QtObject { wrong: 1 }", this, "Text.qml") }
                            catch (e) { return e.qmlErrors[0].message }
                        }
                    }"#;
                Ok(Arc::new(dux_qml::compile(url, text).unwrap()))
            }
            fn checked(&self, urls: &[Atom]) {
                self.0.set(self.0.get() + urls.len());
            }
        }
        let checked = Rc::new(Cell::new(0));
        let e = Engine::new(Files(checked.clone()));
        let root = e.create("file:///Root.qml").unwrap();
        for _ in 0..3 {
            let told = e.invoke(&root, "attempt", &[]).unwrap().unwrap();
            assert_eq!(told.to_string(), "Cannot assign to non-existent property \"wrong\"");
        }
        assert_eq!(e.linked().len(), 1);
        assert!(e.0.mistakes.borrow().is_empty());
        e.load("file:///Next.qml").unwrap();
        assert_eq!(checked.get(), 2);
        root.destroy();
        e.shut_down();
    }

    #[test]
    fn out_of_range_timers_can_be_rescheduled() {
        let e = Engine::new(Empty);
        let id = e.after(Duration::MAX, || {});
        assert!(e.event_deadline().is_none());
        e.postpone(id, Duration::ZERO);
        assert!(e.event_deadline().unwrap() <= Instant::now());
        e.postpone(id, Duration::MAX);
        e.poll();
        assert_eq!(e.0.timers.borrow().len(), 1);
        e.cancel(id);
        assert!(e.0.timers.borrow().is_empty());
        e.shut_down();
    }

    #[test]
    fn timers_due_close_together_share_a_wakeup() {
        let e = Engine::new(Empty);
        let start = Instant::now();
        let ms = Duration::from_millis;
        let at = |due, slack| e.at(start + ms(due), ms(slack), |_| {});
        let first = at(1000, 50);
        assert_eq!(e.event_deadline(), Some(start + ms(1000)));
        at(1040, 52);
        at(1049, 0);
        at(1060, 53);
        assert_eq!(e.event_deadline(), Some(start + ms(1049)));
        e.cancel(first);
        assert_eq!(e.event_deadline(), Some(start + ms(1049)));
        let exact = at(1020, 0);
        assert_eq!(e.event_deadline(), Some(start + ms(1020)));
        e.cancel(exact);
        assert_eq!((slack(ms(16)), slack(ms(1000))), (Duration::ZERO, ms(50)));
        e.shut_down();
    }

    #[test]
    fn only_calls_from_outside_a_poll_wake_the_loop() {
        let e = Engine::new(Empty);
        let wakes = Rc::new(Cell::new(0));
        let count = wakes.clone();
        e.on_wake(move || count.set(count.get() + 1));
        let inner = e.clone();
        e.later(move || {
            inner.later(|| {});
            inner.after(Duration::from_secs(9), || {});
        });
        assert_eq!(wakes.get(), 1);
        e.poll();
        assert_eq!(wakes.get(), 1);
        assert!(e.event_deadline().unwrap() <= Instant::now());
        e.poll();
        assert!(e.event_deadline().unwrap() > Instant::now());
        e.after(Duration::from_secs(1), || {});
        assert_eq!(wakes.get(), 2);
        e.shut_down();
    }

    #[test]
    fn native_polling_and_collection_need_no_script_session() {
        let e = Engine::new(Empty);
        e.set_stack(512 << 10);
        let qt = e.global("Qt").unwrap().as_object().unwrap();
        e.poll();
        e.js().collect_garbage();
        assert!(!e.js().collect_while(|| true));
        assert_eq!(e.js().heap_bytes(), 0);
        assert!(e.global("Math").is_some());
        assert!(e.js().heap_bytes() > 0);
        // The start's garbage is left alone until someone asks.
        assert!(!e.js().collect_while(|| false));
        e.js().want_collection();
        assert!(e.js().collect_while(|| false));
        assert!(!e.js().collect_while(|| true));
        assert_eq!(qt.id(), e.global("Qt").unwrap().as_object().unwrap().id());
        e.shut_down();
    }

    #[test]
    fn nested_incubation_waits_for_connections_across_frame_boundaries() {
        let e = Engine::new(Empty);
        let url = "file:///Parent.qml";
        e.register_embedded(
            "Local",
            "Parent",
            url,
            r#"import QtQml
            QtObject {
                id: root
                signal added()
                property bool received: false
                property Connections receiver: Connections {
                    target: root
                    function onAdded() { root.received = true }
                }
                property Component delegate: Component {
                    id: factory
                    QtObject { Component.onCompleted: root.added() }
                }
                property var child: factory.incubateObject(root, {}, Qt.Synchronous)
            }"#,
        );
        let engine = e.clone();
        let parent = e.incubate(
            crate::incubate::Mode::Later,
            move || Ok(engine.begin(url).unwrap()),
            |result| {
                let root = result.unwrap();
                assert!(root.get_named("received").unwrap().truthy());
                root.destroy();
            },
        );
        parent.run(&|| e.0.incubators.borrow().len() == 1);
        assert_eq!(e.0.incubators.borrow().len(), 2);
        e.incubate_until(Instant::now() + Duration::from_secs(1));
        assert!(!e.has_incubators());
        e.shut_down();
    }

    #[test]
    fn nested_incubation_resumes_the_outermost_paused_construction() {
        let e = Engine::new(Empty);
        let url = "file:///Outer.qml";
        e.register_embedded(
            "Local",
            "Outer",
            url,
            r#"import QtQml
            QtObject {
                id: outer
                signal added(string name)
                property string trace: ""
                property Connections receiver: Connections {
                    target: outer
                    function onAdded(name) { outer.trace += name }
                }
                property Component middle: Component {
                    id: branch
                    QtObject {
                        id: parentItem
                        signal made()
                        property Connections receiver: Connections {
                            target: parentItem
                            function onMade() { outer.added("C") }
                        }
                        property Component leaf: Component {
                            id: delegate
                            QtObject { Component.onCompleted: parentItem.made() }
                        }
                        property var child: delegate.incubateObject(parentItem, {}, Qt.Synchronous)
                        Component.onCompleted: outer.added("P")
                    }
                }
                property var child: branch.incubateObject(outer, {}, Qt.Synchronous)
                Component.onCompleted: trace += "G"
            }"#,
        );
        let engine = e.clone();
        let outer = e.incubate(
            crate::incubate::Mode::Later,
            move || Ok(engine.begin(url).unwrap()),
            |result| {
                let root = result.unwrap();
                assert_eq!(root.get_named("trace").unwrap().to_string(), "GPC");
                root.destroy();
            },
        );
        outer.run(&|| e.0.incubators.borrow().len() == 1);
        let middle = e.0.incubators.borrow()[1].clone();
        middle.run(&|| e.0.incubators.borrow().len() == 2);
        assert_eq!(e.0.incubators.borrow().len(), 3);
        e.incubate_until(Instant::now() + Duration::from_secs(1));
        assert_eq!(outer.status(), crate::incubate::Status::Ready);
        e.shut_down();
    }

    #[test]
    fn a_running_parent_can_complete_a_child_synchronously() {
        use crate::incubate::{Mode, Status};

        let e = Engine::new(Empty);
        let url = "file:///Item.qml";
        e.register_embedded("Local", "Item", url, "import QtQml\nQtObject {}");
        let engine = e.clone();
        let parent = e.incubate(
            Mode::Later,
            move || {
                for mode in [Mode::Now, Mode::Nested] {
                    let child_engine = engine.clone();
                    let child = engine.incubate(
                        mode,
                        move || Ok(child_engine.begin(url).unwrap()),
                        |result| result.unwrap().destroy(),
                    );
                    if mode == Mode::Nested {
                        child.force();
                    }
                    assert_eq!(child.status(), Status::Ready);
                }
                Ok(engine.begin(url).unwrap())
            },
            |result| result.unwrap().destroy(),
        );
        e.incubate_until(Instant::now() + Duration::from_secs(1));
        assert_eq!(parent.status(), Status::Ready);
        e.shut_down();
    }

    #[test]
    fn expired_frame_budget_never_starts_a_delegate() {
        let e = Engine::new(Empty);
        let made = Rc::new(Cell::new(false));
        let mark = made.clone();
        e.incubate(
            crate::incubate::Mode::Later,
            move || {
                mark.set(true);
                Err(Error::new("end of test"))
            },
            |_| {},
        );
        e.poll_events();
        assert!(e.has_incubators());
        assert!(e.event_deadline().is_none());
        e.incubate_until(Instant::now());
        assert!(!made.get());
        e.incubate_until(Instant::now() + Duration::from_secs(1));
        assert!(made.get());
        assert!(!e.has_incubators());
        e.shut_down();
    }

    #[test]
    fn destruction_orders_ancestors_and_whole_sibling_subtrees() {
        let e = Engine::new(Empty);
        let url = "file:///Tree.qml";
        e.register_embedded("Local", "Tree", url, "import QtQml\nQtObject {}");
        let o = e.create(url).unwrap();
        let root = o.ctx().unwrap();
        let child = |parent: &Ctx| Ctx::new(root.doc(), 0, Some(parent.clone()));
        let first = child(&root);
        let last = child(&root);
        let a = child(&first);
        let b = child(&last);
        let c = child(&first);
        // Even the newest grandchild under first follows all of last.
        let expected = [&root, &last, &b, &first, &c, &a];
        for (i, x) in expected.iter().enumerate() {
            for (j, y) in expected.iter().enumerate() {
                assert_eq!(x.end_order(y), i.cmp(&j));
            }
        }
        o.destroy();
        e.shut_down();
    }

    #[test]
    fn native_only_scope_never_reserves_a_vm_slot() {
        let e = Engine::new(Empty);
        let url = "file:///Native.qml";
        e.register_embedded("Local", "Native", url, "import QtQml\nQtObject { property int value: 3 }");
        let o = e.create(url).unwrap();
        let before = e.0.scopes.borrow().all.len();
        let s = o.scope(&o.ctx().unwrap());
        assert_eq!(e.0.scopes.borrow().all.len(), before);
        o.destroy();
        assert!(e.scope(s.handle()).is_none());
        assert_eq!(e.0.scopes.borrow().all.len(), before);
        e.shut_down();
    }

    #[test]
    fn scope_storage_follows_live_instances_and_old_handles_stay_dead() {
        let e = Engine::new(Empty);
        let url = "file:///Scope.qml";
        e.register_embedded("Local", "Scope", url, "import QtQml\nQtObject { property var data: [objectName] }");
        let mut previous = None;
        for _ in 0..if cfg!(miri) { 10 } else { 1000 } {
            let o = e.create(url).unwrap();
            let scope = o.scope(&o.ctx().unwrap());
            if let Some(old) = previous {
                assert!(e.scope(old).is_none());
                e.remove_scope(old);
            }
            assert!(e.scope(scope.handle()).is_some());
            previous = Some(scope.handle());
            o.destroy();
        }
        // The first place is never used.
        assert_eq!(e.0.scopes.borrow().all.len(), 2);
        e.shut_down();
    }
}
