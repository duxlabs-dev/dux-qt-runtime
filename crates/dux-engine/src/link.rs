//! Linking: from units to types, and from an object in a unit to the steps that make one.
//!
//! Names and assignments are checked on load, including unused component bodies.
//! A component's creation steps are shared from its first use onward.

use std::cell::{Cell, OnceCell, RefCell};
use std::ops::Range;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use dux_qml::Word;
use dux_qml::unit::{self, Bound, FunctionKind, ImportKind, Op, Pos, PropertyType, TypeName, Unit};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::atom::{Atom, known};
use crate::body::{Body, Names, Signature};
use crate::builtin;
use crate::coerce;
use crate::context::{Found, TypeRef};
use crate::engine::{Engine, WeakEngine};
use crate::error::Error;
use crate::models::list_model;
use crate::types::{Class, Def, MethodInfo, ObjTy, Origin, PropInfo, PropTy, SigId, SigInfo, Slot, Ty, Type, flag};
use crate::value::Value;

mod faults;
mod places;

/// A loaded document or script.
#[derive(Clone)]
pub struct Doc(Rc<DocInner>);

type TextPage = [OnceCell<Rc<str>>; 16];

struct DocInner {
    engine: WeakEngine,
    url: Rc<str>,
    atom: Atom,
    unit: Arc<Unit>,
    /// `pragma ComponentBehavior: Bound`.
    bound: bool,
    script_kind: Option<ScriptKind>,
    imports: Vec<Imported>,
    components: Box<[Component]>,
    /// The ids of all components: names and objects.
    ids: Box<[(Atom, u32)]>,
    root_id: Option<u32>,
    names: Names,
    atoms: RefCell<Box<[Option<Atom>]>>,
    strings: OnceCell<Box<[OnceCell<Box<TextPage>>]>>,
    /// Handlers that use a parameter their signal has and they don't name. Each is told once.
    injected: RefCell<Vec<(u32, Atom, Pos)>>,
    /// The handlers of these that were told, for when they are linked again.
    told: RefCell<Vec<u32>>,
    /// The properties that were told to clash with one of the base.
    clashes: RefCell<Vec<(u32, Atom)>>,
    #[cfg(feature = "profile-qml")]
    counts: Vec<crate::profile::Counts>,
    literals: RefCell<FxHashMap<u32, Option<psychoscript::LiteralTemplate>>>,
    bodies: Box<[OnceCell<Box<Body>>]>,
    /// By object: its type.
    types: RefCell<Box<[Option<Rc<Type>>]>>,
    building: RefCell<Vec<u32>>,
    /// By object with an id: see [`Doc::implicit_component`].
    implicit: RefCell<FxHashMap<u32, Option<u32>>>,
    plans: RefCell<Vec<Option<Rc<Plan>>>>,
    /// The objects that got a plan when it was needed since somebody last asked.
    planned: RefCell<Vec<u32>>,
    /// How many instances each component has.
    life: Box<[Life]>,
    pub(crate) code: OnceCell<crate::js::Code>,
    /// What a script file's statements left: its members by name.
    pub(crate) script: OnceCell<Value>,
    /// Why this module can't be linked, for each that imports it.
    link_error: OnceCell<Error>,
    /// The functions of a library that have a program.
    declared: OnceCell<Box<[(Atom, u32)]>>,
    /// Whether an importer gave the name of one of them another value.
    replaced: Cell<bool>,
    /// A script whose statements leave something on the global object.
    leaves_globals: bool,
    /// Whether the scripts it imports may still have to run for that.
    waits: Cell<bool>,
}

/// One the document has or is: see [`unit::Component`].
#[derive(Clone)]
pub struct Component {
    pub name: Option<Atom>,
    pub root: u32,
    pub outer: Option<u32>,
    ids: Range<u32>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ScriptKind {
    /// With an instance for each document that imports it.
    Shared,
    Library,
    Module,
}

struct Imported {
    alias: Option<Atom>,
    what: What,
}

enum What {
    Module(Rc<Module>, Option<(u32, u32)>),
    /// A folder's documents by type name.
    Dir(Rc<Dir>),
    Script(Rc<str>),
}

/// What `import Some.Module` brings.
#[derive(Default)]
pub struct Module {
    pub types: RefCell<FxHashMap<Atom, TypeLoc>>,
    /// Earliest import version exposing a type. Unlisted names are always visible.
    pub since: RefCell<FxHashMap<Atom, (u32, u32)>>,
    /// An application can pin unversioned imports without changing explicit versions.
    pub default_version: Cell<Option<(u32, u32)>>,
    /// Modules it imports for its users.
    pub also: Vec<Rc<Self>>,
    /// Its place among the modules that documents import, in the order they first do. 0 before.
    pub used: Cell<u32>,
    /// All its types are provided by an implicit import, behind explicit imports.
    pub indirect: Cell<bool>,
}

/// The types of a folder: its documents, and what its `qmldir` names.
#[derive(Default)]
pub struct Dir {
    pub types: FxHashMap<Atom, Atom>,
    /// Those that only documents of the folder see.
    internal: FxHashSet<Atom>,
    scripts: Vec<(Atom, Rc<str>)>,
    /// Those its `qmldir` names, with their documents.
    singletons: Vec<(Atom, Atom)>,
    folder: Atom,
}

impl Dir {
    /// `folder` ends with a slash, and `qmldir` is the text of that file.
    pub(crate) fn new(folder: &str, files: &[String], qmldir: Option<&str>) -> Self {
        let mut dir = Self { folder: Atom::new(folder), ..Self::default() };
        for f in files {
            if let Some(name) = f.strip_suffix(".qml").filter(|n| n.starts_with(char::is_uppercase)) {
                let url = Atom::new(&format!("{folder}{f}"));
                // Local forms are a fallback for Type.qml, independent of directory order.
                if let Some(form) = name.strip_suffix(".ui") {
                    dir.types.entry(Atom::new(form)).or_insert(url);
                } else {
                    dir.types.insert(Atom::new(name), url);
                }
            }
        }
        let mut versions = FxHashMap::<Atom, (u32, u32)>::default();
        for line in qmldir.unwrap_or_default().lines() {
            let line = line.split_once('#').map_or(line, |(before, _)| before);
            let words: smallvec::SmallVec<[&str; 4]> = line.split_whitespace().collect();
            let (kind, rest) = match *words {
                [kind @ ("singleton" | "internal"), ref rest @ ..] => (kind, rest),
                [..] => ("", &words[..]),
            };
            let (name, version, file) = match *rest {
                [name, file] => (name, "", file),
                [name, version, file] => (name, version, file),
                _ => continue,
            };
            if !name.starts_with(char::is_uppercase) {
                continue;
            }
            let (name, url) = (Atom::new(name), resolve_url(folder, file));
            // Of several versions the newest. One without a version is newer than any.
            let version = match version.split_once('.') {
                Some((major, minor)) => (major.parse().unwrap_or(0), minor.parse().unwrap_or(0)),
                None => (version.parse().unwrap_or(u32::MAX), 0),
            };
            if versions.get(&name).is_some_and(|known| *known > version) {
                continue;
            }
            versions.insert(name, version);
            if file.ends_with(".js") || file.ends_with(".mjs") {
                dir.scripts.push((name, url.into()));
                continue;
            }
            let url = Atom::new(&url);
            dir.types.insert(name, url);
            dir.singletons.retain(|(n, _)| *n != name);
            if kind == "singleton" {
                dir.singletons.push((name, url));
            }
            if kind == "internal" {
                dir.internal.insert(name);
            } else {
                dir.internal.remove(&name);
            }
        }
        dir
    }

    fn find(&self, name: Atom, from: &str) -> Option<Atom> {
        let url = self.types.get(&name)?;
        (!self.internal.contains(&name) || folder(from) == self.folder.str()).then_some(*url)
    }
}

/// Where a type is, before it is loaded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TypeLoc {
    Class(&'static Class),
    Qml(Origin),
}

impl Module {
    pub fn find(&self, name: Atom) -> Option<TypeLoc> {
        self.types.borrow().get(&name).copied().or_else(|| self.also.iter().rev().find_map(|m| m.find(name)))
    }
}

/// How to make one object, in the order Qt does it.
pub struct Plan {
    /// Whether creation used this plan or the idle linker already knows about it.
    noted: Cell<bool>,
    pub(crate) binding_count: Cell<usize>,
    pub(crate) layout: RefCell<Option<Rc<crate::object::Layout>>>,
    pub ty: Rc<Type>,
    pub id: Option<u32>,
    pub pos: Pos,
    pub steps: Box<[Step]>,
    /// Declared aliases: slot and target path.
    pub aliases: Vec<(Slot, Rc<[Atom]>, Pos)>,
    /// Required properties that nothing written here sets.
    pub required: Vec<Slot>,
    /// Code runs with this object as its scope.
    pub scoped: bool,
}

pub struct Step {
    pub pos: Pos,
    pub kind: StepKind,
}

/// Keep common literals in the step without sizing every step for a rectangle.
pub enum Initial {
    Number(f64),
    Bool(bool),
    Null,
    Undefined,
    Other(Box<Value>),
}

impl Initial {
    fn new(value: Value) -> Self {
        match value {
            Value::Number(x) => Self::Number(x),
            Value::Bool(b) => Self::Bool(b),
            Value::Null => Self::Null,
            Value::Undefined => Self::Undefined,
            v => Self::Other(Box::new(v)),
        }
    }

    pub(crate) fn value(&self) -> Value {
        match self {
            Self::Number(x) => Value::Number(*x),
            Self::Bool(b) => Value::Bool(*b),
            Self::Null => Value::Null,
            Self::Undefined => Value::Undefined,
            Self::Other(v) => (**v).clone(),
        }
    }
}

pub enum StepKind {
    Set {
        slot: Slot,
        field: Option<Atom>,
        value: Initial,
    },
    Bind {
        slot: Slot,
        code: Rc<crate::binding::Code>,
    },
    Translate {
        slot: Slot,
        field: Option<Atom>,
        text: Box<Translation>,
    },
    Handle {
        signal: SigId,
        func: u32,
    },
    /// An object as a property's value.
    Object {
        slot: Slot,
        object: u32,
        /// See [`flag::DELAYED`].
        delayed: bool,
    },
    /// An object given where a component is asked for.
    Component {
        slot: Slot,
        object: u32,
    },
    /// The body of a `Component {}`.
    Body {
        object: u32,
    },
    Resource {
        slot: Slot,
        object: u32,
    },
    Append {
        slot: Slot,
        object: u32,
    },
    /// `Behavior on x {}`.
    On {
        slot: Slot,
        object: u32,
    },
    /// What the steps are on has this id.
    Id(u32),
    /// Steps on the object a property holds: `anchors.fill: parent`.
    Group {
        slot: Slot,
        steps: Box<[Step]>,
    },
    Attached {
        class: &'static Class,
        steps: Box<[Step]>,
    },
    /// What a native type makes of names it doesn't declare, such as the ones in `PropertyChanges`.
    Custom {
        name: Atom,
        value: Box<Custom>,
    },
}

#[derive(Clone)]
pub enum Custom {
    Value(Value),
    Script(u32),
    Translate(Box<Translation>),
    Object(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Translation {
    pub context: Rc<str>,
    pub text: Rc<str>,
    pub comment: Rc<str>,
    pub plural: i32,
    pub id: bool,
}

/// Of the instances of a component.
#[derive(Default)]
struct Life {
    count: Cell<u32>,
    /// There will be some, so what is linked for them stays.
    kept: Cell<bool>,
}

impl Life {
    fn is_over(&self) -> bool {
        self.count.get() == 0 && !self.kept.get()
    }
}

impl PartialEq for Doc {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

type R<T> = Result<T, Error>;

/// A script that a `qmldir` names is imported under that name.
fn scripts_of(d: &Dir) -> impl Iterator<Item = Imported> {
    d.scripts.iter().map(|(name, url)| Imported { alias: Some(*name), what: What::Script(url.clone()) })
}

/// The checksum of a cached unit was right, so only a mistake in the compiler can bring this.
fn unreadable() -> Error {
    Error::new("The compiled document can't be read")
}

impl Doc {
    pub fn new(engine: &Engine, unit: Arc<Unit>) -> R<Self> {
        let head = unit.head().ok_or_else(unreadable)?;
        let url: Rc<str> = Rc::from(head.url);
        let mut imports = Vec::new();
        // The document's own folder comes last: whatever is imported wins over it.
        if head.script.is_none()
            && let Some(d) = engine.dir(folder(&url))
        {
            imports.extend(scripts_of(&d));
            imports.push(Imported { alias: None, what: What::Dir(d) });
        }
        let mut fallback = imports.len();
        for i in &head.imports {
            let fail = |m: String| Error::new(m).at(&url, i.pos);
            let what = match &i.kind {
                ImportKind::Module(uri) => match (engine.module(uri), engine.module_dir(uri)) {
                    (_, Some(d)) => What::Dir(d),
                    (Some(m), None) => {
                        if m.used.get() == 0 {
                            m.used.set(engine.next_import())
                        }
                        let version = i.version.or(m.default_version.get());
                        What::Module(m, version)
                    }
                    (None, None) => return Err(fail(format!("module \"{uri}\" is not installed"))),
                },
                ImportKind::Directory(path) => {
                    let dir = resolve_url(&url, path);
                    match engine.dir(&dir) {
                        Some(d) => What::Dir(d),
                        None => return Err(fail(format!("\"{path}\": no such directory"))),
                    }
                }
                ImportKind::Script(path) => What::Script(Rc::from(resolve_url(&url, path))),
            };
            if let (What::Dir(d), None) = (&what, i.alias) {
                imports.extend(scripts_of(d));
            }
            let entry = Imported { alias: i.alias.map(Atom::new), what };
            if matches!(&entry.what, What::Module(m, _) if m.indirect.get()) {
                imports.insert(fallback, entry);
                fallback += 1;
            } else {
                imports.push(entry);
            }
            if let ImportKind::Module(uri) = &i.kind {
                let stand_ins = engine.stand_ins(uri).into_iter();
                imports.extend(stand_ins.map(|d| Imported { alias: i.alias.map(Atom::new), what: What::Dir(d) }));
            }
        }
        let mut ids = Vec::new();
        let components = unit.components().ok_or_else(|| unreadable().at(&url, Pos::default()))?;
        let components = components.iter().map(|c| {
            let first = ids.len() as u32;
            ids.extend(c.ids.iter().map(|(name, object)| {
                let name = Atom::new(name);
                name.declare();
                (name, *object)
            }));
            Component { name: c.name.map(Atom::new), root: c.root, outer: c.outer, ids: first..ids.len() as u32 }
        });
        let components: Box<[Component]> = components.collect();
        let bound = head.pragmas.iter().any(|(n, v)| *n == "ComponentBehavior" && v.contains(&"Bound"));
        let script_kind = head.script.as_ref().map(|s| match (&s.module, s.library) {
            (Some(_), _) => ScriptKind::Module,
            (None, true) => ScriptKind::Library,
            (None, false) => ScriptKind::Shared,
        });
        let has_scripts = imports.iter().any(|i| matches!(i.what, What::Script(_)));
        Ok(Self(Rc::new(DocInner {
            engine: engine.downgrade(),
            atom: Atom::new(&url),
            url,
            imports,
            bound,
            script_kind,
            life: components.iter().map(|_| Life::default()).collect(),
            components,
            ids: ids.into(),
            root_id: unit.place(0).and_then(|p| p.id),
            names: Names::new(unit.free_count()),
            atoms: RefCell::default(),
            strings: OnceCell::new(),
            injected: RefCell::default(),
            told: RefCell::default(),
            clashes: RefCell::default(),
            #[cfg(feature = "profile-qml")]
            counts: (0..unit.function_count()).map(|_| Default::default()).collect(),
            literals: RefCell::default(),
            bodies: (0..unit.function_count()).map(|_| OnceCell::new()).collect(),
            types: RefCell::new(vec![None; unit.object_count()].into_boxed_slice()),
            building: RefCell::default(),
            implicit: RefCell::default(),
            plans: RefCell::new(vec![None; unit.object_count()]),
            planned: RefCell::default(),
            code: OnceCell::new(),
            script: OnceCell::new(),
            link_error: OnceCell::new(),
            declared: OnceCell::new(),
            replaced: Cell::new(false),
            leaves_globals: head.script.is_some_and(|s| s.uses_this),
            waits: Cell::new(has_scripts),
            unit,
        })))
    }

    #[cfg(feature = "profile-qml")]
    pub(crate) fn counts(&self, func: u32) -> &crate::profile::Counts {
        &self.0.counts[func as usize]
    }

    pub fn unit(&self) -> &Unit {
        &self.0.unit
    }

    pub fn url(&self) -> &Rc<str> {
        &self.0.url
    }

    pub fn atom(&self) -> Atom {
        self.0.atom
    }

    pub(crate) fn inner_code(&self) -> &OnceCell<crate::js::Code> {
        &self.0.code
    }

    pub(crate) fn inner_script(&self) -> &OnceCell<Value> {
        &self.0.script
    }

    pub(crate) fn link_error(&self) -> &OnceCell<Error> {
        &self.0.link_error
    }

    pub fn weak(&self) -> WeakDoc {
        WeakDoc(Rc::downgrade(&self.0))
    }

    pub(crate) fn engine(&self) -> R<Engine> {
        self.0.engine.upgrade().ok_or_else(|| Error::new("The engine is gone"))
    }

    pub(crate) fn script_kind(&self) -> Option<ScriptKind> {
        self.0.script_kind
    }

    /// Whether a script declares it at the top.
    pub(crate) fn is_member(&self, name: &str) -> bool {
        self.0.unit.head().and_then(|h| h.script).is_some_and(|s| s.members.contains(&name))
    }

    /// The function of a library that this name always means, if it has a program.
    pub(crate) fn declared(&self, name: Atom) -> Option<u32> {
        let all = self.0.declared.get_or_init(|| {
            let unit = &self.0.unit;
            let functions = (1..unit.function_count() as u32).filter_map(|i| Some((i, unit.outline(i)?)));
            let declared = functions.filter(|(i, f)| f.kind == FunctionKind::Declared && unit.program(*i).is_some());
            declared.map(|(i, f)| (Atom::new(f.name), i)).collect()
        });
        all.iter().find(|(n, _)| *n == name).map(|(_, i)| *i)
    }

    pub(crate) fn replaced(&self) -> bool {
        self.0.replaced.get()
    }

    pub(crate) fn replace(&self) {
        self.0.replaced.set(true);
    }

    /// Whether it is a script that sees its importer's imports, having none.
    pub(crate) fn inherits_imports(&self) -> bool {
        self.0.script_kind == Some(ScriptKind::Shared) && self.0.imports.is_empty()
    }

    pub fn component(&self, i: u32) -> Option<&Component> {
        self.0.components.get(i as usize)
    }

    /// The ids in a component, with their objects.
    pub fn ids(&self, component: u32) -> &[(Atom, u32)] {
        self.component(component).map_or(&[], |c| &self.0.ids[c.ids.start as usize..c.ids.end as usize])
    }

    pub(crate) fn root_id(&self) -> Option<u32> {
        self.0.root_id
    }

    pub fn object_pos(&self, i: u32) -> Pos {
        self.0.unit.place(i).map_or_else(Pos::default, |p| p.pos)
    }

    fn object(&self, i: u32) -> R<unit::Object<Word<'_>>> {
        self.0.unit.object(i).ok_or_else(|| unreadable().at(&self.0.url, Pos::default()))
    }

    /// The name a string of the unit is. Looked up among all names once.
    fn name_of(&self, word: Word) -> Atom {
        let at = word.number() as usize;
        if let Some(Some(known)) = self.0.atoms.borrow().get(at) {
            return *known;
        }
        let atom = Atom::new(word.text());
        let mut atoms = self.0.atoms.borrow_mut();
        if atoms.is_empty() {
            *atoms = vec![None; self.0.unit.string_count()].into();
        }
        if let Some(known) = atoms.get_mut(at) {
            *known = Some(atom);
        }
        atom
    }

    fn type_name(&self, n: &TypeName<Word>) -> TypeName<Atom> {
        TypeName { qualifier: n.qualifier.map(|q| self.name_of(q)), name: self.name_of(n.name) }
    }

    /// Only what the object did not set itself is asked of whoever makes one.
    fn missing(&self, t: &Type, o: &unit::Object<Word>, default: Option<Slot>) -> Vec<Slot> {
        if t.required.is_empty() {
            return Vec::new();
        }
        let set: Vec<Atom> = o
            .bindings
            .iter()
            .filter_map(|b| {
                if b.name.is_empty() && matches!(b.value, Bound::Object(_)) {
                    Some(t.props[default?].name)
                } else {
                    Some(self.name_of(b.name))
                }
            })
            .collect();
        t.required.iter().copied().filter(|s| !set.contains(&t.props[*s].name)).collect()
    }

    fn outline(&self, func: u32) -> R<unit::Outline<&str>> {
        self.0.unit.outline(func).ok_or_else(|| unreadable().at(&self.0.url, Pos::default()))
    }

    /// Whether a free name is an id in the component that its function is written in.
    pub(crate) fn is_own_id(&self, name: u32) -> bool {
        let Some((component, _)) = self.0.unit.free(name).and_then(|f| f.id) else { return false };
        let is_in = |f: &u32| self.0.unit.free_of(*f).contains(&name);
        let function = (0..self.0.unit.function_count() as u32).find(is_in);
        function.is_some_and(|f| self.function(f).component == component)
    }

    pub fn free_atom(&self, name: u32) -> Atom {
        self.0.names.atom(name, &self.0.unit)
    }

    #[inline]
    pub(crate) fn direct(&self, name: u32) -> Option<crate::body::Direct> {
        self.0.names.direct(name)
    }

    /// An object held as a constant or named in an outer component.
    #[inline]
    pub(crate) fn receiver(&self, name: u32, ctx: &crate::context::Ctx) -> Option<crate::Obj> {
        self.0.names.receiver(name, ctx)
    }

    /// The enum's value that the operations after `at` read from this name.
    pub(crate) fn known_enum(&self, name: u32, at: usize) -> Option<i32> {
        self.0.names.enums.borrow().get(&(name, at as u32)).copied()
    }

    pub(crate) fn keep_enum(&self, name: u32, at: usize, value: i32) {
        self.0.names.enums.borrow_mut().insert((name, at as u32), value);
    }

    #[inline]
    pub fn found(&self, name: u32) -> Found {
        self.0.names.found(name)
    }

    #[inline]
    pub fn found_type(&self, name: u32) -> Option<Rc<TypeRef>> {
        self.0.names.found_type(name)
    }

    pub fn set_found(&self, name: u32, f: Found) {
        self.0.names.set_found(name, f);
    }

    #[inline]
    pub fn function(&self, func: u32) -> &Body {
        self.0.bodies[func as usize].get_or_init(|| Box::new(Body::read(&self.0.unit, func)))
    }

    /// Where it is in the source: only messages ask.
    pub(crate) fn function_pos(&self, func: u32) -> Pos {
        self.0.unit.outline(func).map(|o| o.pos).unwrap_or_default()
    }

    /// What compiled code runs, out of the unit itself.
    #[inline]
    pub(crate) fn program(&self, body: &Body) -> Option<unit::Ops<'_>> {
        self.0.unit.program_at(body.native?)
    }

    /// A string of the unit by its number, as the operations name them. There is one for each they hold.
    #[inline]
    pub(crate) fn string(&self, number: u32) -> Atom {
        let known = self.0.atoms.borrow().get(number as usize).copied().flatten();
        known.unwrap_or_else(|| self.first_use(number))
    }

    #[cold]
    fn first_use(&self, number: u32) -> Atom {
        self.name_of(self.0.unit.word(number).unwrap_or_default())
    }

    #[inline]
    pub(crate) fn text(&self, number: u32) -> Rc<str> {
        let pages = self
            .0
            .strings
            .get_or_init(|| (0..self.0.unit.string_count().div_ceil(16)).map(|_| OnceCell::new()).collect());
        let page = pages[number as usize / 16].get_or_init(Box::default);
        page[number as usize % 16].get_or_init(|| self.0.unit.word(number).unwrap_or_default().text().into()).clone()
    }

    /// The names of a literal object's fields.
    pub(crate) fn fields(&self, first: u32, count: usize) -> impl Iterator<Item = Atom> {
        (first..).take(count).map(|i| self.0.unit.field(i).map_or_else(Atom::default, |n| self.string(n)))
    }

    /// The field names never change at a given literal in a native function.
    pub(crate) fn literal(
        &self,
        first: u32,
        make: impl FnOnce() -> Option<psychoscript::LiteralTemplate>,
    ) -> Option<psychoscript::LiteralTemplate> {
        self.0.literals.borrow_mut().entry(first).or_insert_with(make).clone()
    }

    pub fn is_bound(&self) -> bool {
        self.0.bound
    }

    // Names of types

    fn inline(&self, name: Atom) -> Option<TypeLoc> {
        let has = self.inline_component(name).is_some();
        has.then_some(TypeLoc::Qml(Origin { url: self.0.atom, inline: Some(name) }))
    }

    fn import(&self, i: &Imported, name: Atom) -> Option<TypeLoc> {
        match &i.what {
            What::Module(m, version) => {
                if let Some(v) = version
                    && m.since.borrow().get(&name).is_some_and(|first| first > v)
                {
                    return None;
                }
                m.find(name)
            }
            What::Dir(d) => d.find(name, &self.0.url).map(|url| TypeLoc::Qml(Origin { url, inline: None })),
            What::Script(_) => None,
        }
    }

    pub fn find_type(&self, qualifier: Option<Atom>, name: Atom) -> Option<TypeLoc> {
        let Some(q) = qualifier else {
            return self.inline(name).or_else(|| {
                self.0.imports.iter().rev().filter(|i| i.alias.is_none()).find_map(|i| self.import(i, name))
            });
        };
        let mut known = self.0.imports.iter().rev().filter(|i| i.alias == Some(q)).peekable();
        if known.peek().is_some() {
            return known.find_map(|i| self.import(i, name));
        }
        // `Ui.Motion.Tint`, the inline component of a type from an import with a name.
        let outer = match q.str().split_once('.') {
            Some((alias, ty)) => self.find_type(Some(Atom::new(alias)), Atom::new(ty)),
            None => self.find_type(None, q),
        };
        match outer? {
            TypeLoc::Qml(Origin { url, inline: None }) => {
                let doc = self.engine().ok()?.doc(url.str()).ok()?;
                doc.inline(name)
            }
            _ => None,
        }
    }

    fn is_alias(&self, name: Atom) -> bool {
        self.0.imports.iter().any(|i| i.alias == Some(name) && !matches!(i.what, What::Script(_)))
    }

    fn named(&self, t: &TypeName<Atom>, pos: Pos) -> R<TypeLoc> {
        let fail = |m| Error::new(m).at(&self.0.url, pos);
        self.find_type(t.qualifier, t.name).ok_or_else(|| match t.qualifier {
            Some(q) => fail(format!("{q}.{} is not a type", t.name)),
            None => fail(format!("{} is not a type", t.name)),
        })
    }

    pub fn resolve(&self, loc: TypeLoc) -> R<Rc<Type>> {
        let engine = self.engine()?;
        match loc {
            TypeLoc::Class(c) => Ok(engine.native_type(c)),
            TypeLoc::Qml(o) => engine.qml_type(o),
        }
    }

    pub(crate) fn has_inline_components(&self) -> bool {
        self.0.components.iter().any(|c| c.name.is_some())
    }

    /// The meaning of a capitalised name in an expression.
    pub fn type_ref(&self, name: &str) -> Option<TypeRef> {
        let atom = Atom::new(name);
        if self.is_alias(atom) {
            return Some(TypeRef::Namespace(atom));
        }
        // An explicitly named JavaScript import shadows an unqualified module type.
        if self.script(name).is_some() {
            return None;
        }
        let loc = self.find_type(None, atom)?;
        self.resolve(loc).ok().map(TypeRef::Type)
    }

    /// Runs the imported scripts that leave something on the global object, and those that they import. The others run
    /// when their name is first used.
    #[inline]
    pub(crate) fn run_scripts(&self) {
        if self.0.waits.get() {
            self.run_waiting_scripts();
        }
    }

    #[cold]
    fn run_waiting_scripts(&self) {
        self.0.waits.set(false);
        let Ok(engine) = self.engine() else { return };
        for url in self.imported_scripts() {
            // One that failed to load was told of already.
            let Ok(doc) = engine.doc(&url) else { continue };
            doc.run_scripts();
            if doc.0.leaves_globals
                && doc.0.script.get().is_none()
                && let Err(e) = engine.script(&url, None)
            {
                engine.warn(&e);
            }
        }
    }

    /// The urls of the scripts it imports, in order.
    pub(crate) fn imported_scripts(&self) -> Vec<Rc<str>> {
        let url = |i: &Imported| match &i.what {
            What::Script(url) => Some(url.clone()),
            _ => None,
        };
        self.0.imports.iter().filter_map(url).collect()
    }

    /// The url of a script imported under this name.
    pub fn script(&self, name: &str) -> Option<Rc<str>> {
        let atom = Atom::new(name);
        let i = self.0.imports.iter().rev().find(|i| i.alias == Some(atom))?;
        let What::Script(url) = &i.what else { return None };
        Some(url.clone())
    }

    // Types

    /// The type of a component's instances: the document's own for 0, or an inline component's.
    pub fn component_type(&self, component: u32) -> R<Rc<Type>> {
        self.object_type(self.component(component).ok_or_else(unreadable)?.root)
    }

    pub fn inline_component(&self, name: Atom) -> Option<u32> {
        self.0.components.iter().position(|c| c.name == Some(name)).map(|i| i as u32)
    }

    /// The type of an object in the document. One that declares nothing has its base's.
    pub fn object_type(&self, i: u32) -> R<Rc<Type>> {
        if let Some(t) = self.0.types.borrow().get(i as usize).and_then(Option::as_ref) {
            return Ok(t.clone());
        }
        let o = self.0.unit.declaration(i).ok_or_else(|| unreadable().at(&self.0.url, Pos::default()))?;
        self.type_of(i, &o)
    }

    /// `o` may lack its bindings.
    fn type_of(&self, i: u32, o: &unit::Object<Word>) -> R<Rc<Type>> {
        if let Some(t) = self.0.types.borrow().get(i as usize).and_then(Option::as_ref) {
            return Ok(t.clone());
        }
        let fail = |m: &str, pos| Error::new(m).at(&self.0.url, pos);
        if self.0.building.borrow().contains(&i) {
            return Err(fail(&format!("{} is instantiated recursively", o.ty.name), o.pos));
        }
        self.0.building.borrow_mut().push(i);
        let made = self
            .named(&self.type_name(&o.ty), o.pos)
            .and_then(|l| self.resolve(l).map_err(|e| e.at(&self.0.url, o.pos)));
        let made = made.and_then(|base| self.build_type(i, o, base));
        self.0.building.borrow_mut().pop();
        let t = made?;
        self.0.types.borrow_mut()[i as usize] = Some(t.clone());
        Ok(t)
    }

    /// Holds what an object declares against what its base has under the same name.
    fn check_overrides(&self, i: u32, o: &unit::Object<Word>, t: &Type) -> R<()> {
        let fail = |m: &str, pos| Err(Error::new(m).at(&self.0.url, pos));
        let declared = o.properties.iter().filter(|p| !matches!(p.ty, PropertyType::Inherited));
        let (aliases, others): (Vec<_>, Vec<_>) = declared.partition(|p| p.alias.is_some());
        for p in others.into_iter().chain(aliases) {
            let name = p.name;
            let atom = self.name_of(name);
            let old = t.slot(atom).filter(|_| !t.hides(atom)).map(|old| t.props[old].flags);
            let is = |f| old.is_some_and(|flags| flags & f != 0);
            let warn = |text: &dyn Fn(&str) -> String| {
                let Ok(engine) = self.engine() else { return };
                if self.0.clashes.borrow().contains(&(i, atom)) {
                    return;
                }
                self.0.clashes.borrow_mut().push((i, atom));
                let category = Some("qt.qml.propertyCache.append");
                let mut e = Error::new(text(&t.printed(&engine)));
                e.category = category;
                engine.warn(&e);
            };
            if is(flag::FINAL) {
                warn(&|c| format!("Final member {name} is overridden in class {c}. The override won't be used."));
                return fail("Cannot override FINAL property", p.pos);
            }
            // Qt doesn't look at the words before an alias.
            let (is_override, is_final) = if p.alias.is_some() { (false, false) } else { (p.is_override, p.is_final) };
            if is_override && old.is_none() {
                warn(&|c| {
                    format!(
                        "Member {name} of the object {c} does not override anything. Consider removing \"override\". "
                    )
                });
                return fail("Nothing to override. Remove \"override\" keyword", p.pos);
            }
            if is_override && !is(flag::VIRTUAL) {
                warn(&|c| {
                    format!(
                        "Member {name} of the object {c} overrides a non-virtual member. Consider renaming it or mark it \
                         virtual in the base object"
                    )
                });
                let text = "Cannot override non virtual property. Add \"virtual\" to the property of the base object";
                return fail(text, p.pos);
            }
            // Nobody can do anything about the documents that come with the runtime.
            if is(flag::VIRTUAL) && !is_final && !is_override && !self.0.url.starts_with("qrc:") {
                warn(&|c| {
                    format!(
                        "Member {name} of the object {c} overrides a member of the base object. Consider renaming it \
                         or adding final or override specifier"
                    )
                });
            }
        }
        Ok(())
    }

    fn build_type(&self, i: u32, o: &unit::Object<Word>, base: Rc<Type>) -> R<Rc<Type>> {
        let components = &self.0.components;
        let component = components.iter().position(|c| c.root == i && (c.name.is_some() || c.outer.is_none()));
        let named = component.filter(|c| *c == 0 || components[*c].name.is_some());
        if named.is_none()
            && o.properties.is_empty()
            && o.signals.is_empty()
            && o.methods.is_empty()
            && o.enums.is_empty()
        {
            return Ok(base);
        }
        let fail = |m: String, pos| Error::new(m).at(&self.0.url, pos);
        if base.singleton && i != 0 {
            return Err(fail(format!("{} is a singleton and can't be created", base.name), o.pos));
        }
        let inline = named.and_then(|c| components[c].name);
        let name = match (inline, named) {
            (Some(n), _) => n,
            (None, Some(_)) => {
                let file = without_query(&self.0.url).rsplit('/').next().unwrap_or("");
                Atom::new(file.strip_suffix(".qml").unwrap_or(file))
            }
            _ => base.name,
        };
        let class = base.class;
        let mut t = Type::derived(name, Some(base), class);
        let declared = o.properties.iter().filter(|p| !matches!(p.ty, PropertyType::Inherited)).count();
        t.reserve_members(declared, o.signals.len(), o.methods.len());
        t.object = Some((self.clone(), i));
        t.origin = named.map(|_| Origin { url: self.0.atom, inline });
        t.singleton = i == 0 && self.0.unit.head().is_some_and(|h| h.singleton);
        let doc = t.docs.len() as u32;
        t.docs.push(self.clone());
        for (name, values) in &o.enums {
            t.add_enum(self.name_of(*name), values.iter().map(|(n, v)| (self.name_of(*n), *v)));
        }
        self.check_overrides(i, o, &t)?;
        for p in &o.properties {
            let atom = self.name_of(p.name);
            if let PropertyType::Inherited = p.ty {
                continue;
            }
            let own = p.alias.is_none();
            let is_virtual = own && p.is_virtual || t.slot(atom).is_some_and(|old| t.props[old].has(flag::VIRTUAL));
            let mut flags = 0;
            for (on, f) in [
                (p.readonly, flag::READONLY),
                (p.fixed, flag::CONSTANT),
                (p.required, flag::REQUIRED),
                (own && p.is_final, flag::FINAL),
                (is_virtual, flag::VIRTUAL),
                (p.alias.is_some(), flag::ALIAS),
            ] {
                flags |= if on { f } else { 0 };
            }
            let ty = match &p.ty {
                PropertyType::Named(n) => self.property_type(&t, &self.type_name(n), p.pos)?,
                PropertyType::List(n) => self.list_type(&self.type_name(n), p.pos)?,
                PropertyType::Alias | PropertyType::Inherited => PropTy::Native(Ty::Var),
            };
            if matches!(ty, PropTy::Native(Ty::Seq(Ty::Var))) {
                // Qt doesn't look whether such a list is as before.
                flags |= flag::ALWAYS;
            }
            let slot = t.add_prop(PropInfo { name: atom, ty, default: &Def::Declared, flags });
            if p.default {
                t.default = Some(slot);
            }
        }
        // `required x` may come before the `property` it is about.
        for p in o.properties.iter().filter(|p| matches!(p.ty, PropertyType::Inherited)) {
            let slot = t
                .slot(self.name_of(p.name))
                .ok_or_else(|| fail(format!("Required property {} was not declared", p.name), p.pos))?;
            // Who makes one gives it a value of its own.
            t.props[slot].flags = t.props[slot].flags & !flag::CONSTANT | flag::REQUIRED;
            if !t.required.contains(&slot) {
                t.required.push(slot);
            }
        }
        for s in &o.signals {
            let params = s
                .params
                .iter()
                .map(|(n, ty)| {
                    let ty = ty.as_ref().map(|ty| self.property_type(&t, &self.type_name(ty), s.pos)).transpose()?;
                    Ok((self.name_of(*n), ty))
                })
                .collect::<R<Vec<_>>>()?;
            t.add_signal(SigInfo { name: self.name_of(s.name), params });
        }
        for &f in &o.methods {
            t.add_method(MethodInfo::Qml { name: Atom::new(self.outline(f)?.name), func: f, doc });
        }
        // Aliases may name each other, in any order.
        let i_own = (i, o.component);
        let mut left: Vec<&unit::Property<Word>> = o.properties.iter().filter(|p| p.alias.is_some()).collect();
        while !left.is_empty() {
            let before = left.len();
            let mut unknown = None;
            let mut i = 0;
            while i < left.len() {
                let p = left[i];
                match self.alias_type(&t, i_own, p, &left) {
                    Ok(ty) => {
                        if let Some(slot) = t.slot(self.name_of(p.name)) {
                            t.props[slot].ty = ty.0;
                            t.props[slot].flags |= ty.1;
                        }
                        left.remove(i);
                    }
                    Err(e) => {
                        unknown = Some(e.at(&self.0.url, p.pos));
                        i += 1;
                    }
                }
            }
            if left.len() == before {
                return Err(unknown.unwrap_or_else(|| fail("Invalid alias".into(), o.pos)));
            }
        }
        if !t.required.is_empty() {
            t.required = self.missing(&t, &self.object(i)?, t.base.as_ref().and_then(|b| b.default));
        }
        Ok(Rc::new(t))
    }

    fn property_type(&self, t: &Type, n: &TypeName<Atom>, pos: Pos) -> R<PropTy> {
        if n.qualifier.is_none() {
            let ty = match n.name.str() {
                "int" => Ty::Int,
                "real" | "double" => Ty::Real,
                "bool" => Ty::Bool,
                "string" => Ty::String,
                "url" => Ty::Url,
                "color" => Ty::Color,
                "var" | "variant" => Ty::Var,
                "date" => Ty::Date,
                "font" => Ty::Font,
                "point" => Ty::Point,
                "size" => Ty::Size,
                "rect" => Ty::Rect,
                "vector2d" => Ty::Vec2,
                "vector3d" => Ty::Vec3,
                "vector4d" => Ty::Vec4,
                "quaternion" => Ty::Quat,
                "matrix4x4" => Ty::Matrix,
                "void" => Ty::Var,
                name if name.starts_with("list<") => {
                    let inner = name.trim_start_matches("list<").trim_end_matches('>');
                    let (q, n) = inner.rsplit_once('.').map_or((None, inner), |(q, n)| (Some(Atom::new(q)), n));
                    return self.list_type(&TypeName { qualifier: q, name: Atom::new(n) }, pos);
                }
                _ => return self.object_ty(t, n, pos),
            };
            return Ok(PropTy::Native(ty));
        }
        self.object_ty(t, n, pos)
    }

    fn object_ty(&self, t: &Type, n: &TypeName<Atom>, pos: Pos) -> R<PropTy> {
        match self.find_type(n.qualifier, n.name) {
            Some(TypeLoc::Class(c)) if *c == builtin::COMPONENT => Ok(PropTy::Native(Ty::Component)),
            // A value type, `eventPoint`: there is always one.
            Some(TypeLoc::Class(c)) if n.name.str().starts_with(char::is_lowercase) => Ok(PropTy::Native(Ty::Group(c))),
            Some(TypeLoc::Class(c)) => Ok(PropTy::Object(ObjTy::Class(c))),
            Some(TypeLoc::Qml(o)) => {
                // One that is broken keeps nobody from naming it.
                _ = self.engine()?.expect_doc(o.url);
                Ok(PropTy::Object(ObjTy::Qml(o)))
            }
            None => {
                // An enum: of the type itself, or `Text.HAlignment`.
                let of = match n.qualifier {
                    None => t.enums.contains_key(&n.name),
                    Some(q) => match self.find_type(None, q) {
                        Some(TypeLoc::Class(c)) => c.chain().any(|c| c.enums.iter().any(|e| *e.name == *n.name.str())),
                        Some(l) => self.resolve(l)?.enums.contains_key(&n.name),
                        None => false,
                    },
                };
                if of { Ok(PropTy::QmlEnum) } else { self.named(n, pos).map(|_| PropTy::QmlEnum) }
            }
        }
    }

    fn list_type(&self, n: &TypeName<Atom>, pos: Pos) -> R<PropTy> {
        let named = |ty| {
            Ok(match ty {
                PropTy::Object(o) => PropTy::ListOf(o),
                PropTy::Native(Ty::Component) => PropTy::ListOf(ObjTy::Class(&builtin::COMPONENT)),
                PropTy::Native(ty) => PropTy::Native(seq(ty)),
                PropTy::ListOf(_) => PropTy::Native(Ty::Array),
                PropTy::QmlEnum => PropTy::Native(Ty::Seq(&Ty::Int)),
            })
        };
        let none = self.engine()?.native_type(&builtin::QT_OBJECT);
        named(self.property_type(&none, n, pos)?)
    }

    /// The type an alias stands for, and flags it takes over.
    fn alias_type(
        &self,
        own: &Type,
        (at, component): (u32, u32),
        declared: &unit::Property<Word>,
        open: &[&unit::Property<Word>],
    ) -> R<(PropTy, u16)> {
        let path = declared.alias.as_deref().unwrap_or_default();
        let Some((id, rest)) = path.split_first() else { return Err(Error::new("Invalid alias")) };
        let name = Atom::new(id);
        let known = self.ids(component).iter().enumerate().find(|(_, (n, _))| *n == name);
        let Some((id, &(_, object))) = known else {
            return Err(Error::new(format!("Invalid alias reference. Unable to find id \"{id}\"")));
        };
        let me = object == at;
        let held;
        let t: &Type = if me {
            own
        } else {
            held = self.object_type(object)?;
            &held
        };
        let within;
        let t = match self.0.unit.object(object) {
            Some(o) if o.id != Some(id as u32) => match group_with(&o.bindings, id as u32) {
                Some(path) => {
                    let grouped = path.iter().try_fold(None::<Rc<Type>>, |at, name| {
                        let t = at.as_deref().unwrap_or(t);
                        let slot = t.slot(self.name_of(*name))?;
                        self.held_type(&t.props[slot].ty).ok()?.map(Some)
                    });
                    within = grouped.flatten().filter(|_| !rest.is_empty());
                    within.as_deref().ok_or_else(|| Error::new("Invalid alias target"))?
                }
                None => t,
            },
            _ => t,
        };
        let Some(prop) = rest.first() else {
            return Ok(match t.origin {
                Some(o) => (PropTy::Object(ObjTy::Qml(o)), flag::READONLY),
                None => (PropTy::Object(ObjTy::Class(t.class)), flag::READONLY),
            });
        };
        let bad = || Error::new(format!("Invalid alias target location: {prop}"));
        if me && declared.name != *prop && open.iter().any(|p| p.name == *prop) {
            return Err(bad());
        }
        let name = self.name_of(*prop);
        let slot = if me && declared.name == *prop {
            t.base.as_ref().and_then(|b| b.slot(name)).ok_or_else(|| Error::new("Cyclic alias"))?
        } else {
            t.slot(name).ok_or_else(bad)?
        };
        let info = &t.props[slot];
        let Some(field) = rest.get(1) else { return Ok((info.ty, info.flags & flag::READONLY)) };
        let field = self.name_of(*field);
        match self.held_type(&info.ty)? {
            Some(t) => {
                let info = &t.props[t.slot(field).ok_or_else(bad)?];
                Ok((info.ty, info.flags & flag::READONLY))
            }
            None => {
                let ty = field_type(&info.ty, field).ok_or_else(bad)?;
                Ok((PropTy::Native(ty), info.flags & flag::READONLY))
            }
        }
    }

    /// The type of the object a property holds.
    fn held_type(&self, ty: &PropTy) -> R<Option<Rc<Type>>> {
        Ok(match ty {
            PropTy::Native(Ty::Group(c)) | PropTy::Object(ObjTy::Class(c)) => Some(self.engine()?.native_type(c)),
            PropTy::Object(ObjTy::Qml(o)) => Some(self.engine()?.qml_type(*o)?),
            _ => None,
        })
    }

    // Plans

    /// Links every object. Gives all the errors there are.
    pub fn check(&self) -> Vec<Error> {
        let mut errors = Vec::new();
        if self.0.script_kind.is_none() {
            errors = self.check_scripts(&mut Vec::new());
            errors.extend(self.check_uses());
        }
        // Objects of a component occupy a contiguous range. An implicit
        // component is known only after resolving the receiving property.
        let mut roots = vec![false; self.0.unit.object_count()];
        for component in self.0.components.iter().skip(1) {
            roots[component.root as usize] = true;
        }
        let mut end = 0;
        for i in 0..roots.len() as u32 {
            if i >= end && roots[i as usize] {
                end = self.0.unit.end_of(i);
            }
            if i < end {
                if self.cached_plan(i).is_none()
                    && let Err(e) = self.make_plan(i, true)
                {
                    errors.push(e);
                }
            } else {
                match self.link_plan(i) {
                    Ok(plan) => component_roots(&plan.steps, &mut roots),
                    // Read again in the order in which mistakes are told.
                    Err(e) => errors.push(self.make_plan(i, true).err().unwrap_or(e)),
                }
            }
        }
        errors
    }

    /// What keeps the scripts it imports from loading, with the way there.
    fn check_scripts(&self, seen: &mut Vec<Rc<str>>) -> Vec<Error> {
        let (Ok(engine), Some(head)) = (self.engine(), self.0.unit.head()) else { return Vec::new() };
        let mut errors = Vec::new();
        for (i, import) in head.imports.iter().enumerate() {
            let ImportKind::Script(path) = &import.kind else { continue };
            let url: Rc<str> = resolve_url(&self.0.url, path).into();
            if seen.contains(&url) || head.imports[..i].iter().any(|b| b.kind == import.kind) {
                continue;
            }
            seen.push(url.clone());
            let inner = match engine.doc(&url) {
                Ok(d) => d.check_scripts(seen),
                Err(e) => vec![e],
            };
            if !inner.is_empty() {
                let module = self.0.script_kind == Some(ScriptKind::Module);
                let pos = if module { unit::Pos::default() } else { import.pos };
                errors.push(Error::new(format!("Script {url} unavailable")).at(&self.0.url, pos));
                errors.extend(inner);
            }
        }
        errors
    }

    pub(crate) fn cached_plan(&self, i: u32) -> Option<Rc<Plan>> {
        self.0.plans.borrow()[i as usize].clone()
    }

    pub fn plan(&self, i: u32) -> R<Rc<Plan>> {
        let plan = self.link_plan(i)?;
        if !plan.noted.replace(true) {
            self.0.planned.borrow_mut().push(i);
        }
        Ok(plan)
    }

    // Checking a document can link many types that are never instantiated.
    // Leave the idle budget for plans that creation actually reached.
    fn link_plan(&self, i: u32) -> R<Rc<Plan>> {
        if let Some(p) = &self.0.plans.borrow()[i as usize] {
            return Ok(p.clone());
        }
        let p = Rc::new(self.make_plan(i, false)?.expect("building a plan"));
        self.0.plans.borrow_mut()[i as usize] = Some(p.clone());
        // Only now: to know what is a component of its own can take the plans around this one.
        if self.repeats_id(i) {
            self.0.plans.borrow_mut()[i as usize] = None;
            return Err(Error::new("id is not unique").at(&self.0.url, p.pos));
        }
        Ok(p)
    }

    /// Whether an earlier object of its component has an id of this one.
    fn repeats_id(&self, object: u32) -> bool {
        let ids = self.ids(self.0.unit.component_of(object));
        ids.iter().enumerate().filter(|(_, (_, o))| *o == object).any(|(i, (name, _))| {
            let same = |o: u32| o == object || self.implicit_component(o) == self.implicit_component(object);
            ids[..i].iter().any(|(n, o)| n == name && same(*o))
        })
    }

    /// The innermost object around `object`, or itself, that was assigned to a `Component` property without being
    /// written as one. The ids in it belong to what is made of it, not to the component around it.
    pub(crate) fn implicit_component(&self, object: u32) -> Option<u32> {
        if let Some(known) = self.0.implicit.borrow().get(&object) {
            return *known;
        }
        let mut at = self.component(self.0.unit.component_of(object))?.root;
        let mut found = None;
        while at != object {
            let Some((next, implicit)) = self.link_plan(at).ok().and_then(|p| self.step_around(&p.steps, object))
            else {
                break;
            };
            if implicit {
                found = Some(next);
            }
            at = next;
        }
        self.0.implicit.borrow_mut().insert(object, found);
        found
    }

    /// The object of these steps that is or holds `object`, and whether it becomes a component.
    fn step_around(&self, steps: &[Step], object: u32) -> Option<(u32, bool)> {
        steps.iter().find_map(|s| {
            let (o, implicit) = match &s.kind {
                StepKind::Component { object: o, .. } => (*o, true),
                StepKind::Object { object: o, .. }
                | StepKind::Resource { object: o, .. }
                | StepKind::Append { object: o, .. }
                | StepKind::On { object: o, .. }
                | StepKind::Body { object: o } => (*o, false),
                StepKind::Group { steps, .. } | StepKind::Attached { steps, .. } => {
                    return self.step_around(steps, object);
                }
                _ => return None,
            };
            (o..self.0.unit.end_of(o)).contains(&object).then_some((o, implicit))
        })
    }

    pub(crate) fn instance_made(&self, component: u32) {
        if let Some(l) = self.0.life.get(component as usize) {
            l.count.set(l.count.get() + 1);
        }
    }

    pub(crate) fn instance_gone(&self, component: u32) {
        if let Some(l) = self.0.life.get(component as usize) {
            l.count.set(l.count.get() - 1);
        }
    }

    /// Whether an object belongs to a component without instances.
    fn is_unused(&self, object: u32) -> bool {
        self.0.life.get(self.0.unit.component_of(object) as usize).is_none_or(Life::is_over)
    }

    /// Forgets how to make the objects of components that have no instance. The next one links them again.
    pub(crate) fn release_plans(&self) {
        self.0.atoms.take();
        let mut plans = self.0.plans.borrow_mut();
        // The objects of a singleton are there for good, and no others follow.
        let once = self.0.unit.head().is_some_and(|h| h.singleton);
        for (i, plan) in plans.iter_mut().enumerate().filter(|(_, p)| p.is_some()) {
            if self.is_unused(i as u32) || once && self.0.unit.component_of(i as u32) == 0 {
                *plan = None;
            }
        }
        if self.0.life.iter().all(Life::is_over) {
            self.0.literals.take();
            self.0.names.unlink();
        }
    }

    /// The same for types that nothing else uses. Says whether there were any: they may have been the last use of others.
    pub(crate) fn release_types(&self) -> bool {
        let unused: Vec<_> = {
            let mut types = self.0.types.borrow_mut();
            // One that declares nothing is another's, which its document has too.
            let own = |i: u32, t: &Type| matches!(&t.object, Some((d, at)) if d == self && *at == i);
            types
                .iter_mut()
                .enumerate()
                .filter_map(|(i, entry)| {
                    let t = entry.as_ref()?;
                    let i = i as u32;
                    if self.is_unused(i) && (Rc::strong_count(t) == 1 || !own(i, t)) { entry.take() } else { None }
                })
                .collect()
        };
        !unused.is_empty()
    }

    /// Plans and cached names can hold a type that points back to this document.
    pub(crate) fn unlink(&self) {
        self.0.plans.borrow_mut().fill(None);
        self.0.literals.take();
        self.0.types.borrow_mut().fill(None);
        self.0.names.unlink();
    }

    /// The objects that were planned since the last call, but for those planned ahead.
    pub(crate) fn take_planned(&self) -> Vec<u32> {
        let mut planned = self.0.planned.take();
        planned.sort_unstable();
        planned.dedup();
        planned
    }

    /// Plans an object before it is made, and keeps that while its component has no instances too. What can't be
    /// planned is left for whoever makes it, to tell what is wrong.
    pub(crate) fn plan_ahead(&self, object: u32) {
        if object as usize >= self.0.unit.object_count() {
            return;
        }
        if let Some(life) = self.0.life.get(self.0.unit.component_of(object) as usize) {
            life.kept.set(true);
        }
        if let Ok(plan) = self.link_plan(object) {
            plan.noted.set(true);
        }
    }

    fn make_plan(&self, i: u32, checking: bool) -> R<Option<Plan>> {
        let o = &self.object(i)?;
        let ty = self.type_of(i, o)?;
        let declares = matches!(&ty.object, Some((d, at)) if d == self && *at == i);
        let base = if declares { ty.base.clone() } else { Some(ty.clone()) };
        // Children go to the default property of the base: the one declared here is for its users.
        let default = base.as_ref().and_then(|b| b.default);
        let mut steps = self.steps(&ty, &o.bindings, default, Some(o), checking)?;
        if let crate::types::Kind::Abstract(why) = ty.class.kind {
            let m = if why.is_empty() {
                format!("{} is not creatable", base.map_or(ty.name, |b| b.name))
            } else {
                why.into()
            };
            return Err(Error::new(m).at(&self.0.url, o.pos));
        }
        if checking {
            return Ok(None);
        }
        // A value given in a declaration has the declaration's place.
        let declared: FxHashMap<Atom, Pos> = o.properties.iter().map(|p| (self.name_of(p.name), p.pos)).collect();
        for s in &mut steps {
            if let StepKind::Bind { slot, ref mut code } = s.kind
                && let Some(pos) = declared.get(&ty.props[slot].name)
            {
                s.pos = *pos;
                Rc::make_mut(code).pos = *pos;
            } else if let StepKind::Set { slot, value: Initial::Undefined, .. } = s.kind
                && let Some(pos) = declared.get(&ty.props[slot].name)
            {
                s.pos = *pos;
            }
        }
        let aliases = o
            .properties
            .iter()
            .filter_map(|p| {
                let alias = p.alias.as_ref()?;
                Some((ty.slot(self.name_of(p.name))?, alias.iter().map(|part| self.name_of(*part)).collect(), p.pos))
            })
            .collect();
        let required = self.missing(&ty, o, default);
        let scoped = !o.methods.is_empty() || uses_code(&o.bindings);
        Ok(Some(Plan {
            noted: Cell::default(),
            binding_count: Cell::default(),
            layout: RefCell::default(),
            ty,
            id: o.id,
            pos: o.pos,
            steps,
            aliases,
            required,
            scoped,
        }))
    }

    /// Qt's order: an object's own values from the last to the first, then the children of the default property,
    /// then handlers, then groups and attached properties, again from the last on.
    fn steps(
        &self,
        t: &Rc<Type>,
        bindings: &[unit::Binding<Word>],
        default: Option<Slot>,
        o: Option<&unit::Object<Word>>,
        checking: bool,
    ) -> R<Box<[Step]>> {
        let mut values = Vec::with_capacity(bindings.len());
        let (mut children, mut handlers, mut groups) = (Vec::new(), Vec::new(), Vec::new());
        let mut out = Vec::new();
        if checking {
            for b in told_first(bindings) {
                self.step(t, b, default, o, &mut out, true)?;
                out.clear();
            }
            return Ok(Box::default());
        }
        for b in bindings {
            self.step(t, b, default, o, &mut out, false)?;
            // Values run last declaration first, and before them the groups, of which a value type's fields are one.
            // Keep the order within one declaration.
            match out.first().map(|s| &s.kind) {
                Some(StepKind::Handle { .. }) => handlers.append(&mut out),
                Some(StepKind::Group { .. } | StepKind::Attached { .. }) => groups.extend(out.drain(..).rev()),
                _ if matches!(b.value, Bound::Group(_)) => groups.extend(out.drain(..).rev()),
                _ if b.name.is_empty() => children.append(&mut out),
                _ => values.extend(out.drain(..).rev()),
            }
        }
        values.reverse();
        if t.class.is(&list_model::LIST_MODEL) {
            // Its elements come before `dynamicRoles`.
            values.splice(0..0, children);
        } else {
            values.extend(children);
        }
        values.extend(handlers.into_iter().rev());
        // Preserve the position of each group in the initialization queue.
        // Handlers and deeper paths always need a real group at this point.
        for step in groups.into_iter().rev() {
            if let StepKind::Group { slot, steps } = &step.kind
                && t.props[*slot].has(flag::INLINE_GROUP)
                && let PropTy::Native(Ty::Group(class)) = t.props[*slot].ty
                && steps.iter().all(|s| match &s.kind {
                    StepKind::Set { field, .. } => field.is_none(),
                    StepKind::Bind { code, .. } => code.field.is_none(),
                    _ => false,
                })
            {
                let ty = self.engine()?.native_type(class);
                let StepKind::Group { slot, steps } = step.kind else { unreachable!() };
                for mut s in steps {
                    match &mut s.kind {
                        StepKind::Set { slot: at, field, .. } => {
                            *field = Some(ty.props[*at].name);
                            *at = slot;
                        }
                        StepKind::Bind { slot: at, code } => {
                            let c = Rc::make_mut(code);
                            c.field = Some(ty.props[*at].name);
                            c.slot = slot;
                            *at = slot;
                        }
                        _ => unreachable!(),
                    }
                    values.push(s);
                }
            } else {
                values.push(step);
            }
        }
        Ok(values.into_boxed_slice())
    }

    fn step(
        &self,
        t: &Rc<Type>,
        b: &unit::Binding<Word>,
        default: Option<Slot>,
        o: Option<&unit::Object<Word>>,
        out: &mut Vec<Step>,
        checking: bool,
    ) -> R<()> {
        let fail = |m: String| Error::new(m).at(&self.0.url, b.pos);
        let mut add = |kind| out.push(Step { pos: b.pos, kind });
        if let Bound::Id(id) = b.value {
            add(StepKind::Id(id));
            return Ok(());
        }
        let name = self.name_of(b.name);
        if b.name.is_empty() {
            if default.is_none() && t.class.is(&builtin::COMPONENT) {
                let Bound::Object(object) = b.value else {
                    return Err(fail("Component elements may not contain properties other than id".into()));
                };
                add(StepKind::Body { object });
                return Ok(());
            }
            // An empty name stands for the children themselves.
            if t.class.custom && t.class.default == Some("") {
                self.check_element(t, b)?;
                return self.custom(b, String::new(), out);
            }
            let Some(slot) = default else {
                return Err(fail("Cannot assign to non-existent default property".into()));
            };
            return self.value(t, slot, None, b, out, checking);
        }
        // Attached properties, and types behind an import's alias.
        if let Bound::Group(inner) = &b.value
            && b.name.starts_with(char::is_uppercase)
        {
            if self.is_alias(name) {
                for g in inner {
                    let Bound::Group(steps) = &g.value else {
                        return Err(fail(format!("Invalid attached property {}.{}", b.name, g.name)));
                    };
                    let class = self
                        .attached(Some(name), self.name_of(g.name))
                        .ok_or_else(|| fail(format!("Non-existent attached object: {}.{}", b.name, g.name)))?;
                    let ty = self.engine()?.native_type(class);
                    add(StepKind::Attached { class, steps: self.steps(&ty, steps, None, None, checking)? });
                }
                return Ok(());
            }
            let class = self.attached(None, name).ok_or_else(|| fail("Non-existent attached object".into()))?;
            let ty = self.engine()?.native_type(class);
            add(StepKind::Attached { class, steps: self.steps(&ty, inner, None, None, checking)? });
            return Ok(());
        }
        let signal = if b.name.as_bytes().starts_with(b"on") { t.handler_signal(&b.name) } else { None };
        let changed = signal.and_then(SigId::slot).map(|s| t.props[s].name);
        if t.hides(changed.unwrap_or(name)) {
            return Err(self.misnamed(format!("Cannot assign to non-existent property \"{}\"", b.name), b));
        }
        // The handler of what the object itself declares comes before a property that has the handler's name:
        // `property color onAccent: "white"` beside a property `accent` is black in Qt.
        let is_value = !matches!(b.value, Bound::Group(_) | Bound::On(_));
        let nothing = is_value && signal.is_none() && o.is_some_and(|o| handles_own_property(o, &b.name));
        if is_value && (signal.is_some() || nothing) {
            match (&b.value, signal) {
                (Bound::Handler(func) | Bound::Script(func), Some(signal)) if !checking => {
                    self.name_parameters(t, signal, *func, b.pos);
                    add(StepKind::Handle { signal, func: *func });
                }
                (Bound::Handler(_) | Bound::Script(_), _) | (Bound::Object(_) | Bound::List(_), None) => {}
                _ => {
                    let m = "Cannot assign a value to a signal (expecting a script to be run)";
                    return Err(self.misnamed(m.into(), b));
                }
            }
            return Ok(());
        }
        if let Some(slot) = t.slot(name) {
            let info = &t.props[slot];
            if info.has(flag::DEFERRED) {
                let mut steps = Vec::new();
                self.custom(b, String::new(), &mut steps)?;
                add(StepKind::Group { slot, steps: steps.into_boxed_slice() });
                return Ok(());
            }
            let own = || o.is_some_and(|o| o.properties.iter().any(|p| p.name == b.name));
            if info.has(flag::READONLY) && !matches!(b.value, Bound::Group(_)) && !own() {
                let m = format!("Invalid property assignment: \"{}\" is a read-only property", b.name);
                return Err(self.misgiven(m, b));
            }
            return self.value(t, slot, None, b, out, checking);
        }
        if t.class.custom {
            self.check_element(t, b)?;
            return self.custom(b, String::new(), out);
        }
        Err(self.misnamed(format!("Cannot assign to non-existent property \"{}\"", b.name), b))
    }

    /// In a handler that isn't a function, the signal's parameters are names like any other.
    fn name_parameters(&self, t: &Type, signal: SigId, func: u32, pos: Pos) {
        let unit = &self.0.unit;
        if !unit.outline(func).is_some_and(|f| f.kind == FunctionKind::Handler) {
            return;
        }
        let names = || unit.free_of(func).filter_map(|n| Some((n, unit.free(n)?.name)));
        let told = |name| {
            let mut all = self.0.injected.borrow_mut();
            if !all.iter().any(|(f, n, _)| *f == func && *n == name) && !self.0.told.borrow().contains(&func) {
                all.push((func, name, pos));
            }
        };
        if let Some(slot) = signal.slot() {
            // The one change signal of these that comes with its value.
            if slot == builtin::qt_object::OBJECT_NAME && names().any(|(_, name)| name.text() == "objectName") {
                told(known::OBJECT_NAME);
            }
            return;
        }
        let params = &t.signals[signal.index()].params;
        for (free, name) in names().filter(|_| !params.is_empty()) {
            let atom = self.name_of(name);
            if let Some(p) = params.iter().position(|(n, _)| *n == atom) {
                self.set_found(free, Found::Param(p as u32));
                told(atom);
            }
        }
    }

    /// Takes the undeclared parameters of a handler that is about to run.
    pub(crate) fn injected(&self, func: u32) -> Vec<(Atom, Pos)> {
        let mut all = self.0.injected.borrow_mut();
        if all.is_empty() {
            return Vec::new();
        }
        let mine: Vec<_> = all.iter().filter(|(f, ..)| *f == func).map(|(_, n, p)| (*n, *p)).collect();
        if !mine.is_empty() {
            all.retain(|(f, ..)| *f != func);
            self.0.told.borrow_mut().push(func);
        }
        mine
    }

    pub fn has_parameters(&self, func: u32) -> bool {
        let known = &self.function(func).names_parameters;
        known.get().unwrap_or_else(|| {
            let any = self.0.names.any_parameter(self.0.unit.free_of(func));
            known.set(Some(any));
            any
        })
    }

    /// The name of a function and where in the source this op of it is, for a stack.
    pub(crate) fn place(&self, func: u32, op: u32, object: bool) -> (String, unit::Pos) {
        let unit = &self.0.unit;
        let (name, places) = unit.places(func).unwrap_or_default();
        let mut at = places.partition_point(|(first, _)| *first <= op);
        // A call has the place of what it is on before its own, if that is another.
        if object && at > 1 && places[at - 2].0 == places[at - 1].0 {
            at -= 1;
        }
        let pos = at.checked_sub(1).map_or_else(|| self.function_pos(func), |i| places[i].1);
        (name.to_owned(), pos)
    }

    /// Arguments as a function's annotated parameters take them.
    pub(crate) fn coerce_arguments(&self, engine: &Engine, func: u32, args: &[Value]) -> R<Vec<Value>> {
        // A typed call gives the body exactly the declared arguments, also
        // visible through arguments.length. Evaluate extra arguments at the caller.
        let count = self.signature(engine, func)?.params.len();
        (0..count).map(|i| self.coerce_argument(engine, func, i, args.get(i).cloned().unwrap_or_default())).collect()
    }

    pub(crate) fn coerce_argument(&self, engine: &Engine, func: u32, i: usize, v: Value) -> R<Value> {
        let ty = self.signature(engine, func)?.params.get(i).and_then(Option::as_ref);
        Ok(if let Some(ty) = ty { coerce::for_call(engine, ty, v) } else { v })
    }

    /// The types a function is annotated with: of its parameters, and of what it gives.
    pub(crate) fn signature(&self, engine: &Engine, func: u32) -> R<&Signature> {
        let known = &self.function(func).signature;
        if let Some(s) = known.get() {
            return Ok(s);
        }
        let f = self.outline(func)?;
        let none = engine.native_type(&builtin::QT_OBJECT);
        let of = |ty: &TypeName<&str>| {
            let ty = TypeName { qualifier: ty.qualifier.map(Atom::new), name: Atom::new(ty.name) };
            self.property_type(&none, &ty, f.pos)
        };
        let params = f.params.iter().map(|p| p.ty.as_ref().map(of).transpose()).collect::<R<_>>()?;
        let void = f.returns.as_ref().is_some_and(|t| t.qualifier.is_none() && t.name == "void");
        let returns = f.returns.as_deref().map(of).transpose()?;
        Ok(known.get_or_init(|| Box::new(Signature::new(params, returns, void))))
    }

    /// The same, if it was asked for before.
    pub(crate) fn known_signature(&self, func: u32) -> Option<&Signature> {
        self.function(func).signature.get().map(|s| &**s)
    }

    /// What a function gives, as the type it is annotated with.
    pub(crate) fn coerce_result_if_typed(&self, engine: &Engine, func: u32, v: Value) -> R<Value> {
        if self.function(func).typed_result { self.coerce_result(engine, func, v) } else { Ok(v) }
    }

    /// Whether a typed function declares no result: Qt remarks on one that gives something, and keeps it.
    pub(crate) fn is_void(&self, engine: &Engine, func: u32) -> bool {
        self.signature(engine, func).is_ok_and(Signature::is_void)
    }

    pub(crate) fn coerce_result(&self, engine: &Engine, func: u32, v: Value) -> R<Value> {
        let s = self.signature(engine, func)?;
        Ok(match &s.returns {
            Some(ty) if !s.is_void() => coerce::for_call(engine, ty, v),
            _ => v,
        })
    }

    pub(crate) fn attached(&self, qualifier: Option<Atom>, name: Atom) -> Option<&'static Class> {
        match self.find_type(qualifier, name)? {
            TypeLoc::Class(c) => c.attached,
            loc @ TypeLoc::Qml(_) => self.resolve(loc).ok()?.class.attached,
        }
    }

    /// What a `ListModel` and a `ListElement` take: elements, and values that need no code.
    fn check_element(&self, t: &Type, b: &unit::Binding<Word>) -> R<()> {
        let fail = |m: &str, pos| Err(Error::new(m).at(&self.0.url, pos));
        let nested = "ListElement: cannot contain nested elements";
        let is_element = t.class.is(&list_model::LIST_ELEMENT);
        if !is_element && !t.class.is(&list_model::LIST_MODEL) {
            return Ok(());
        }
        if !is_element && !b.name.is_empty() {
            return fail(&format!("ListModel: undefined property '{}'", b.name), b.pos);
        }
        let element = |i: u32| {
            let Some(o) = self.0.unit.place(i) else { return Ok(()) };
            let ty = self.type_name(&o.ty);
            let loc = self.find_type(ty.qualifier, ty.name);
            let ours = matches!(loc, Some(TypeLoc::Class(c)) if c.is(&list_model::LIST_ELEMENT));
            if !ours || is_element && b.name.is_empty() {
                return fail(nested, o.pos);
            }
            if o.id.is_some() {
                return fail("ListElement: cannot use reserved \"id\" property", o.pos);
            }
            Ok(())
        };
        match &b.value {
            Bound::Object(i) => element(*i),
            Bound::List(all) => all.iter().try_for_each(|v| match v {
                Bound::Object(i) => element(*i),
                _ => Ok(()),
            }),
            Bound::Group(_) => fail(nested, b.pos),
            Bound::Script(f) if matches!(self.short(*f, &mut [Op::Return; 2]), [Op::Array(0), Op::Return]) => Ok(()),
            v if !self.is_plain(v) => fail("ListElement: cannot use script for property value", b.pos),
            _ => Ok(()),
        }
    }

    /// Known without running anything, which is all that a `ListElement` takes.
    fn is_plain(&self, v: &Bound<Word>) -> bool {
        match v {
            Bound::Script(f) | Bound::Handler(f) => {
                let mut buffer = [Op::Return; 4];
                let ops = self.short(*f, &mut buffer);
                self.0.unit.outline(*f).is_some_and(|f| f.gives_function) || self.constant(*f, ops).is_some()
            }
            Bound::Undefined => false,
            _ => true,
        }
    }

    fn custom(&self, b: &unit::Binding<Word>, prefix: String, out: &mut Vec<Step>) -> R<()> {
        let path = format!("{prefix}{}", b.name);
        let value = match &b.value {
            Bound::Bool(v) => Custom::Value(Value::Bool(*v)),
            Bound::Number(n) => Custom::Value(Value::Number(*n)),
            Bound::String(s) => Custom::Value(Value::str(s.text())),
            Bound::Null => Custom::Value(Value::Null),
            Bound::Undefined => Custom::Value(Value::Undefined),
            Bound::Script(f) | Bound::Handler(f) => Custom::Script(*f),
            Bound::Object(o) => Custom::Object(*o),
            Bound::Translation(_) => Custom::Translate(translation(&b.value)),
            Bound::Group(inner) => {
                return inner.iter().try_for_each(|g| self.custom(g, format!("{path}."), out));
            }
            Bound::List(items) if items.is_empty() => Custom::Value(Value::Array(Rc::default())),
            Bound::List(items) => {
                for i in items {
                    let one = unit::Binding { name: b.name, pos: b.pos, value: i.clone() };
                    self.custom(&one, prefix.clone(), out)?;
                }
                return Ok(());
            }
            Bound::On(_) => return Err(Error::new("Invalid property value source").at(&self.0.url, b.pos)),
            Bound::Id(_) => {
                let m = "You cannot assign an id to an object assigned to a deferred property.";
                return Err(Error::new(m).at(&self.0.url, b.pos));
            }
        };
        out.push(Step { pos: b.pos, kind: StepKind::Custom { name: Atom::new(&path), value: Box::new(value) } });
        Ok(())
    }

    fn value(
        &self,
        t: &Rc<Type>,
        slot: Slot,
        field: Option<Atom>,
        b: &unit::Binding<Word>,
        out: &mut Vec<Step>,
        checking: bool,
    ) -> R<()> {
        let info = &t.props[slot];
        let ty = match field {
            Some(f) => PropTy::Native(
                field_type(&info.ty, f)
                    .ok_or_else(|| self.misnamed(format!("Cannot assign to non-existent property \"{f}\""), b))?,
            ),
            None => info.ty,
        };
        let fail = |m: String| Error::new(m).at(&self.0.url, b.pos);
        let mut add = |kind| out.push(Step { pos: b.pos, kind });
        match &b.value {
            Bound::Script(func) | Bound::Handler(func) => {
                let mut buffer = [Op::Return; 8];
                let ops = self.short(*func, &mut buffer);
                // Looking up an enum can itself load a document. Keep doing
                // that during validation, but defer code and slot descriptors.
                let constant = self.constant(*func, ops);
                if checking {
                    return Ok(());
                }
                match constant {
                    Some(n)
                        if matches!(
                            ty,
                            // To any other it comes when the bindings run, and is told of.
                            PropTy::Native(Ty::Enum(_) | Ty::Int) | PropTy::QmlEnum
                        ) =>
                    {
                        add(StepKind::Set { slot, field, value: Initial::Number(f64::from(n)) });
                    }
                    _ => {
                        let first = self.0.unit.free_of(*func).start;
                        let scalar = crate::binding::Scalar::link(ops, first, |n| self.string(n));
                        let pos = b.pos;
                        let code = Rc::new(crate::binding::Code {
                            slot,
                            field,
                            func: *func,
                            scalar,
                            pos,
                            resolved: if info.has(flag::ALIAS) {
                                OnceCell::from(crate::binding::Resolved::Other)
                            } else {
                                OnceCell::new()
                            },
                        });
                        add(StepKind::Bind { slot, code });
                    }
                }
            }
            Bound::Translation(_) if checking => {}
            Bound::Translation(_) => add(StepKind::Translate { slot, field, text: translation(&b.value) }),
            Bound::Object(object) => {
                let given = self.object_type(*object)?;
                let unit = &self.0.unit;
                let delayed = info.has(flag::DELAYED)
                    && !(*object..unit.end_of(*object)).any(|i| unit.place(i).is_some_and(|o| o.id.is_some()));
                add(match ty {
                    PropTy::Native(Ty::Component) if !given.is_class(&builtin::COMPONENT) => {
                        StepKind::Component { slot, object: *object }
                    }
                    PropTy::Object(ObjTy::Class(c)) | PropTy::ListOf(ObjTy::Class(c))
                        if *c == builtin::COMPONENT && !given.is_class(&builtin::COMPONENT) =>
                    {
                        StepKind::Component { slot, object: *object }
                    }
                    PropTy::ListOf(want) if Type::accepts(want, &given) => StepKind::Append { slot, object: *object },
                    PropTy::Native(Ty::List(want)) if want.is_empty() || given.class.is_named(want) => {
                        if given.docs.is_empty() && given.is_class(&builtin::COMPONENT) {
                            StepKind::Resource { slot, object: *object }
                        } else {
                            StepKind::Append { slot, object: *object }
                        }
                    }
                    PropTy::Object(want) if Type::accepts(want, &given) => {
                        StepKind::Object { slot, object: *object, delayed }
                    }
                    PropTy::Native(Ty::Object(want)) if want.is_empty() || given.class.is_named(want) => {
                        StepKind::Object { slot, object: *object, delayed }
                    }
                    // One with colors of its own, as `palette: Palette {}`.
                    PropTy::Native(Ty::Group(want)) if given.is_class(want) && !info.has(flag::READONLY) => {
                        StepKind::Object { slot, object: *object, delayed }
                    }
                    PropTy::Native(Ty::Var | Ty::Component) => StepKind::Object { slot, object: *object, delayed },
                    _ => return Err(self.misplaced(t, slot, &ty, &given, b)),
                });
            }
            Bound::List(items) => {
                if !matches!(ty, PropTy::ListOf(_) | PropTy::Native(Ty::List(_) | Ty::Array | Ty::Seq(_) | Ty::Var)) {
                    return Err(fail("Cannot assign multiple values to a singular property".into()));
                }
                for i in items {
                    // Without the name, for it is one of the values of a list.
                    let one = unit::Binding { name: Word::default(), pos: b.pos, value: i.clone() };
                    self.value(t, slot, field, &one, out, checking)?;
                }
            }
            Bound::On(object) => {
                self.object_type(*object)?;
                add(StepKind::On { slot, object: *object });
            }
            Bound::Group(inner) => {
                let group = match ty {
                    PropTy::Native(Ty::Group(c)) | PropTy::Object(ObjTy::Class(c)) => self.engine()?.native_type(c),
                    PropTy::Object(ObjTy::Qml(o)) => self.engine()?.qml_type(o)?,
                    PropTy::Native(Ty::Object(n)) => match self.engine()?.class_named(n) {
                        Some(c) => self.engine()?.native_type(c),
                        None => return Err(fail(format!("Invalid grouped property access: {}", info.name))),
                    },
                    PropTy::QmlEnum | PropTy::Native(Ty::Bool | Ty::Int | Ty::Real | Ty::String | Ty::Enum(_)) => {
                        let wanted = coerce::type_name(&self.engine()?, &ty);
                        let m = format!("Property \"{}\" with primitive type \"{wanted}\".", info.name);
                        return Err(self.misnamed(format!("Invalid grouped property access: {m}"), b));
                    }
                    // A value type: its fields one by one, from the last to the first as any values.
                    _ => {
                        for g in inner.iter().rev() {
                            if matches!(g.value, Bound::Id(_)) {
                                return Err(fail("Invalid use of id property with a value type".into()));
                            }
                            if matches!(g.value, Bound::Group(_)) {
                                return Err(fail(format!("Invalid grouped property access: {}", g.name)));
                            }
                            self.value(t, slot, Some(self.name_of(g.name)), g, out, checking)?;
                        }
                        return Ok(());
                    }
                };
                let steps = self.steps(&group, inner, group.default, None, checking)?;
                add(StepKind::Group { slot, steps });
            }
            // Resets a property that can be reset. Others say that they can't when the object is made.
            Bound::Undefined => {
                add(StepKind::Set { slot, field, value: Initial::Undefined });
            }
            literal => {
                let native = coerce::enumeration(t.class, info, field);
                let value = match (native, literal) {
                    // Only the name of a value will do in a literal.
                    (Some(_), Bound::Number(_)) => None,
                    (Some(of), Bound::String(s)) => {
                        coerce::enum_literal(of, s, |name| t.enum_values.get(&Atom::new(name)).copied())
                    }
                    (None, Bound::Bool(_) | Bound::Number(_) | Bound::String(_) | Bound::Null)
                        if matches!(ty, PropTy::Native(Ty::Seq(_))) && b.name.text() == info.name.str() =>
                    {
                        None
                    }
                    // Not a native property's.
                    (None, Bound::Null)
                        if matches!(info.default, Def::Declared)
                            && matches!(ty, PropTy::Native(Ty::Color | Ty::Font)) =>
                    {
                        Some(crate::types::initial(&ty, Def::Zero))
                    }
                    _ => literal_value(&ty, literal, |s| t.enum_values.get(&Atom::new(s)).copied()),
                };
                let value = value.ok_or_else(|| self.mistyped(t, slot, &ty, native.is_some(), b))?;
                add(StepKind::Set { slot, field, value: Initial::new(value) });
            }
        }
        Ok(())
    }

    /// An empty slice also means the program is longer than the pattern.
    fn short<'a>(&self, func: u32, buffer: &'a mut [Op]) -> &'a [Op] {
        self.0.unit.ops(func).and_then(|ops| ops.read(buffer)).unwrap_or_default()
    }

    /// The value of `Text.AlignRight` and the like, which needs no binding.
    fn constant(&self, func: u32, ops: &[Op]) -> Option<i32> {
        let (first, names) = match ops[..] {
            [Op::Load(l), Op::Get(a), Op::Return] => (l, [Some(a), None]),
            [Op::Load(l), Op::Get(a), Op::Get(b), Op::Return] => (l, [Some(a), Some(b)]),
            _ => return None,
        };
        let unit = &self.0.unit;
        let name = unit.free(unit.free_of(func).start + first)?.name;
        if !name.starts_with(char::is_uppercase) || self.script(&name).is_some() {
            return None;
        }
        let atom = self.name_of(name);
        if name.text() == "Qt" && !self.is_alias(atom) && names[1].is_none() {
            let t = self.engine().ok()?.native_type(&builtin::QT);
            return t.enum_value(self.string(names[0]?));
        }
        let (loc, rest) = if self.is_alias(atom) {
            (self.find_type(Some(atom), self.string(names[0]?))?, names[1])
        } else if names[1].is_some() {
            // `Type.Enum.Value`.
            let t = self.resolve(self.find_type(None, atom)?).ok()?;
            return t.enums_by_name().enums.get(&self.string(names[0]?))?.get(self.string(names[1]?));
        } else {
            (self.find_type(None, atom)?, names[0])
        };
        self.resolve(loc).ok()?.enums_by_name().enum_values.get(&self.string(rest?)).copied()
    }
}

#[derive(Clone)]
pub struct WeakDoc(Weak<DocInner>);

impl WeakDoc {
    pub fn upgrade(&self) -> Option<Doc> {
        self.0.upgrade().map(Doc)
    }
}

/// `list<ty>`.
pub fn seq(ty: Ty) -> Ty {
    Ty::Seq(match ty {
        Ty::Bool => &Ty::Bool,
        Ty::Int | Ty::Enum(_) => &Ty::Int,
        Ty::Real => &Ty::Real,
        Ty::String => &Ty::String,
        Ty::Url => &Ty::Url,
        Ty::Color => &Ty::Color,
        Ty::Point => &Ty::Point,
        Ty::Size => &Ty::Size,
        Ty::IntPoint => &Ty::IntPoint,
        Ty::IntSize => &Ty::IntSize,
        Ty::Rect => &Ty::Rect,
        Ty::Vec2 => &Ty::Vec2,
        Ty::Vec3 => &Ty::Vec3,
        Ty::Vec4 => &Ty::Vec4,
        Ty::Quat => &Ty::Quat,
        Ty::Matrix => &Ty::Matrix,
        Ty::Font => &Ty::Font,
        Ty::Date => &Ty::Date,
        _ => &Ty::Var,
    })
}

fn translation(b: &Bound<Word>) -> Box<Translation> {
    let Bound::Translation(t) = b else {
        unreachable!("only called for translations");
    };
    let unit::Translation { context, text, comment, plural, id } = &**t;
    Box::new(Translation {
        context: Rc::from(context.text()),
        text: Rc::from(text.text()),
        comment: Rc::from(comment.text()),
        plural: *plural,
        id: *id,
    })
}

/// The order in which mistakes are told: from the last of an object's own values to the first, then its children.
fn told_first<'a, 'b>(bindings: &'a [unit::Binding<Word<'b>>]) -> impl Iterator<Item = &'a unit::Binding<Word<'b>>> {
    let children = bindings.iter().filter(|b| b.name.is_empty());
    bindings.iter().rev().filter(|b| !b.name.is_empty()).chain(children)
}

/// Whether `name` would handle a signal of a property `o` declares. Qt takes the value for a handler then, though
/// there is no such signal.
fn handles_own_property(o: &unit::Object<Word>, name: &str) -> bool {
    let own = |p: &unit::Property<Word>| p.alias.is_none() && !matches!(p.ty, PropertyType::Inherited);
    name.starts_with("on")
        && dux_qml::handled(name).is_some_and(|of| o.properties.iter().any(|p| own(p) && *p.name == *of))
}

/// The names that lead to the group with an id.
fn group_with<'a>(bindings: &[unit::Binding<Word<'a>>], id: u32) -> Option<Vec<Word<'a>>> {
    bindings.iter().find_map(|b| match &b.value {
        Bound::Group(inner) if inner.iter().any(|i| i.value == Bound::Id(id)) => Some(vec![b.name]),
        Bound::Group(inner) => group_with(inner, id).map(|path| [vec![b.name], path].concat()),
        _ => None,
    })
}

fn component_roots(steps: &[Step], roots: &mut [bool]) {
    for step in steps {
        match &step.kind {
            StepKind::Component { object, .. } | StepKind::Body { object } => roots[*object as usize] = true,
            StepKind::Group { steps, .. } | StepKind::Attached { steps, .. } => component_roots(steps, roots),
            _ => {}
        }
    }
}

fn uses_code(b: &[unit::Binding<Word>]) -> bool {
    b.iter().any(|b| match &b.value {
        Bound::Script(_) | Bound::Handler(_) => true,
        Bound::Group(g) => uses_code(g),
        _ => false,
    })
}

fn literal_value(ty: &PropTy, b: &Bound<Word>, named: impl Fn(&str) -> Option<i32>) -> Option<Value> {
    let ty = match ty {
        PropTy::Native(t) => *t,
        PropTy::QmlEnum => Ty::Enum(""),
        PropTy::Object(_) => return matches!(b, Bound::Null).then_some(Value::Null),
        PropTy::ListOf(_) => return None,
    };
    Some(match (ty, b) {
        (Ty::Var | Ty::Bool, Bound::Bool(v)) => Value::Bool(*v),
        (Ty::Var | Ty::Real, Bound::Number(n)) => Value::Number(*n),
        (Ty::Int | Ty::Enum(_), Bound::Number(n)) if n.fract() == 0.0 && n.abs() < 2_147_483_649.0 => Value::Number(*n),
        (Ty::Var, Bound::String(s)) => Value::str(s.text()),
        (Ty::Enum(_), Bound::String(s)) => Value::from(named(s)?),
        (Ty::Seq(of), one) => Value::from(vec![literal_value(&PropTy::Native(*of), one, named)?]),
        (Ty::Array, Bound::Bool(v)) => Value::from(vec![Value::Bool(*v)]),
        (Ty::Array, Bound::Number(n)) => Value::from(vec![Value::Number(*n)]),
        (Ty::Array, Bound::String(s)) => Value::from(vec![Value::str(s.text())]),
        (_, Bound::String(s)) => coerce::literal(ty, s)?,
        (Ty::Var | Ty::Object(_) | Ty::Component, Bound::Null) => Value::Null,
        (Ty::Easing, Bound::Number(n)) => {
            Value::Easing(Rc::new(crate::value::Easing { kind: *n as u32, ..Default::default() }))
        }
        _ => return None,
    })
}

fn field_type(ty: &PropTy, f: Atom) -> Option<Ty> {
    let PropTy::Native(ty) = ty else { return None };
    // The value's own answer: fields are the same for every value of a type.
    let v = crate::types::initial(&PropTy::Native(*ty), Def::Zero);
    if *ty == Ty::Var {
        return Some(Ty::Var);
    }
    Some(match (crate::valuetype::get(&v, f)?, f) {
        (Value::Bool(_), _) => Ty::Bool,
        (Value::String(_), _) => Ty::String,
        (Value::Array(_), known::FEATURES | known::AXES) => Ty::Var,
        (Value::Array(_), _) => Ty::Array,
        (_, known::WEIGHT | known::PIXEL_SIZE | known::CAPITALIZATION | known::HINTING | known::TYPE) => Ty::Int,
        _ => Ty::Real,
    })
}

/// The folder of a url, with its slash.
pub fn folder(url: &str) -> &str {
    let url = without_query(url);
    url.rfind('/').map_or("", |i| &url[..=i])
}

/// A url without what follows a `?` or `#`: that tells documents apart, but not where they are.
pub fn without_query(url: &str) -> &str {
    url.find(['?', '#']).map_or(url, |i| &url[..i])
}

/// Resolves `path` against a document's url, as `Qt.resolvedUrl` does.
pub fn resolve_url(base: &str, path: &str) -> String {
    if crate::url_text::scheme(path).is_some() || path.is_empty() {
        return if path.is_empty() { base.into() } else { path.into() };
    }
    if path.starts_with("//")
        && let Some(end) = crate::url_text::scheme(base)
    {
        return format!("{}{path}", &base[..=end]);
    }
    let (path, query) = path.split_at(without_query(path).len());
    let base = without_query(base);
    if path.is_empty() {
        return format!("{base}{query}");
    }
    // The part of the base that `..` can't leave: `file://`, `qs:@/`.
    let root = match base.find("://") {
        Some(i) => base[i + 3..].find('/').map_or(base.len(), |j| i + 3 + j),
        None => base.find('/').unwrap_or(0),
    };
    let (head, dir) = base.split_at(root);
    let full = if path.starts_with('/') { path.to_owned() } else { format!("{}{path}", folder(dir)) };
    let trailing = full.ends_with('/') || full.ends_with("/.") || full.ends_with("/..");
    let mut parts: Vec<&str> = Vec::new();
    for p in full.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    let mut out = format!("{head}/{}", parts.join("/"));
    if trailing && !out.ends_with('/') {
        out.push('/');
    }
    out.push_str(query);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Obj;

    #[test]
    fn shared_programs_keep_their_own_free_names() {
        let engine = Engine::new(crate::engine::tests::Empty);
        let url = "file:///Shared.qml";
        engine.register_embedded(
            "Local",
            "Shared",
            url,
            r#"import QtQml
            QtObject {
                property int a: 10
                property int b: 20
                property int x: a + 1
                property int y: b + 1
            }"#,
        );
        let o = engine.create(url).unwrap();
        let doc = engine.doc(url).unwrap();
        let a = doc.function(0);
        let b = doc.function(1);
        assert!(a.native.is_some() && a.native == b.native);
        assert_ne!(a.first, b.first);
        assert_eq!(o.get_named("x").unwrap().number(), 11.);
        assert_eq!(o.get_named("y").unwrap().number(), 21.);
        o.destroy();
        engine.shut_down();
    }

    #[test]
    fn an_alias_can_expose_an_inherited_property_of_the_same_name() {
        let engine = Engine::new(crate::engine::tests::Empty);
        engine.register_embedded(
            "Local",
            "Base",
            "file:///Base.qml",
            r#"import QtQml
            QtObject {
                property int value: 17
                property int calls: 0
                onValueChanged: calls++
                function get() { return value }
                function set(n) { value = n }
            }"#,
        );
        engine.register_embedded(
            "Local",
            "Derived",
            "file:///Derived.qml",
            "import Local\nBase { id: root; property alias value: root.value }",
        );
        let url = "file:///Use.qml";
        engine.register_embedded(
            "Local",
            "Use",
            url,
            r#"import QtQml
            import Local
            Derived {
                property int observed: 0
                property string log: ""
                onValueChanged: observed++
                function record() { log += [value, get(), calls, observed].join(",") + "|" }
                Component.onCompleted: {
                    record()
                    value = 42
                    record()
                    set(63)
                    record()
                }
            }"#,
        );
        let root = engine.create(url).unwrap();
        assert_eq!(root.get_named("log").unwrap().to_string(), "17,17,0,0|42,42,1,1|63,63,2,2|");
        root.destroy();
        let bad = "file:///Cycle.qml";
        engine.register_embedded(
            "Local",
            "Cycle",
            bad,
            "import QtQml\nQtObject { id: root; property alias x: root.x }",
        );
        assert!(engine.load(bad).is_err());
        engine.shut_down();
    }

    #[test]
    fn unused_bodies_are_checked_but_planned_on_first_creation() {
        let engine = Engine::new(crate::engine::tests::Empty);
        engine.on_warning(|e| panic!("{e}"));
        let url = "file:///LazyBodies.qml";
        engine.register_embedded(
            "Local",
            "LazyBodies",
            url,
            r#"import QtQml
            QtObject {
                id: row
                property int height: 40
                property Component cell: QtObject {
                    property QtObject child: QtObject { property int size: row.height + 2 }
                }
                property Component spare: Component {
                    QtObject { property int size: row.height + 1 }
                }
            }"#,
        );
        let row = engine.create(url).unwrap();
        let doc = engine.doc(url).unwrap();
        let planned = || (0..5).map(|i| doc.cached_plan(i).is_some()).collect::<Vec<_>>();
        assert_eq!(planned(), [true, false, false, true, false]);
        let component = row.get_named("cell").unwrap().as_object().unwrap();
        for _ in 0..2 {
            let cell = builtin::make(&component, None, |_| {}).unwrap();
            assert_eq!(planned(), [true, true, true, true, false]);
            let child = cell.get_named("child").unwrap().as_object().unwrap();
            assert_eq!(child.get_named("size").unwrap().number(), 42.);
            cell.destroy();
        }
        row.destroy();
        let bad = "file:///InvalidBody.qml";
        engine.register_embedded(
            "Local",
            "InvalidBody",
            bad,
            r#"import QtQml
            QtObject {
                property Component cell: QtObject { missing: 5 }
                property Component spare: Component { QtObject { absent: 6 } }
            }"#,
        );
        let errors = engine.load(bad).err().unwrap();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("absent"));
        engine.shut_down();
    }

    #[test]
    fn urls_resolve_against_their_document() {
        for (base, path, want) in [
            ("file:///a/b/C.qml", "D.qml", "file:///a/b/D.qml"),
            ("file:///a/b/C.qml", "../x/D.qml", "file:///a/x/D.qml"),
            ("file:///a/b/C.qml", "/D.qml", "file:///D.qml"),
            ("qs:@/qs/shell.qml", "Common", "qs:@/qs/Common"),
            ("qs:@/qs/a/B.qml", "..", "qs:@/qs/"),
            ("qs:@/qs/a/B.qml", "../../../../x", "qs:@/x"),
            ("file:///a/C.qml", "https://x.y/z", "https://x.y/z"),
            ("file:///a/C.qml", "", "file:///a/C.qml"),
            ("file:///a/C.qml", "./q/", "file:///a/q/"),
            ("file:///a/C.qml?x=/b/1", "D.qml", "file:///a/D.qml"),
            ("file:///a/C.qml", "../D.qml?x=/b/../1#e", "file:///D.qml?x=/b/../1#e"),
            ("file:///a/C.qml?x=1", "?x=2", "file:///a/C.qml?x=2"),
        ] {
            assert_eq!(resolve_url(base, path), want, "{base} + {path}");
        }
    }

    #[test]
    fn an_id_is_unique_in_its_component() {
        struct One(String);
        impl crate::Source for One {
            fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
                Ok(Arc::new(dux_qml::compile(url, &self.0).unwrap()))
            }
            fn list(&self, _: &str) -> Option<Vec<String>> {
                Some(vec!["A.qml".into()])
            }
        }
        let load = |inside: &str| {
            let text = format!("import QtQml\nQtObject {{ property QtObject o; property Component c\n{inside} }}");
            let e = Engine::new(One(text));
            let made = e.create("file:///A.qml").map(|o| o.destroy()).map_err(|e| e[0].to_string());
            e.shut_down();
            made
        };
        assert_eq!(load("id: a; o: QtObject { id: a }"), Err("file:///A.qml:3:11: id is not unique".into()));
        assert_eq!(load("id: a; c: QtObject { id: a }"), Ok(()));
        assert_eq!(load("id: a; c: Component { QtObject { id: a } }"), Ok(()));
    }

    struct Files;
    impl crate::Source for Files {
        fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
            let text = match url {
                "file:///Base.qml" => "import QtQml\nQtObject { property int base: 1; signal hit(int n) }",
                "file:///Popup.qml" => {
                    "import QtQml\nBase {\n property int hits\n property int twice: base * 2\n onHit: hits += n\n \
                     property Component more: Component { Base { property int more: 7 } } }"
                }
                _ => "import QtQml\nQtObject { property Component popup: Component { Popup { base: 5 } } }",
            };
            Ok(Arc::new(dux_qml::compile(url, text).unwrap()))
        }
        fn list(&self, _: &str) -> Option<Vec<String>> {
            Some(["Base.qml", "Popup.qml"].map(String::from).into())
        }
    }

    #[test]
    fn names_by_number() {
        let e = Engine::new(Files);
        let doc = e.doc("file:///Popup.qml").unwrap();
        assert_eq!(doc.name_of(Word::default()), Atom::new(""));
        for f in (0..doc.unit().free_count() as u32).filter_map(|n| doc.unit().free(n)) {
            // The second time from the table.
            assert_eq!([doc.name_of(f.name), doc.name_of(f.name)], [Atom::new(&f.name); 2]);
        }
        let first = doc.object(0).unwrap();
        assert_eq!(doc.type_name(&first.ty).name, Atom::new(&first.ty.name));
        e.shut_down();
    }

    #[test]
    fn literal_text_is_shared_and_leaves_with_its_document() {
        let e = Engine::new(Files);
        let doc = e.doc("file:///Popup.qml").unwrap();
        assert!(doc.0.strings.get().is_none());
        let before = doc.0.atoms.borrow().iter().filter(|v| v.is_some()).count();
        let text = doc.text(0);
        assert!(Rc::ptr_eq(&text, &doc.text(0)));
        assert_eq!(before, doc.0.atoms.borrow().iter().filter(|v| v.is_some()).count());
        let weak = Rc::downgrade(&text);
        drop(text);
        drop(doc);
        e.shut_down();
        assert!(weak.upgrade().is_none());
        assert_eq!(size_of::<OnceCell<Box<[OnceCell<Box<TextPage>>]>>>(), 2 * size_of::<usize>());
    }

    #[test]
    fn unused_components_are_linked_again() {
        let e = Engine::new(Files);
        let warnings = Rc::new(Cell::new(0));
        let count = warnings.clone();
        e.on_warning(move |_| count.set(count.get() + 1));
        let main = e.create("file:///Main.qml").unwrap();
        let doc = e.doc("file:///Popup.qml").unwrap();
        assert!(doc.object_type(u32::MAX).is_err());
        assert_eq!(doc.0.types.borrow().len(), doc.0.unit.object_count());
        let linked = || {
            let types = doc.0.types.borrow().iter().flatten().filter(|t| t.origin.is_some()).count();
            (doc.0.plans.borrow().iter().flatten().count(), types)
        };
        let value = |o: &Obj, name: &str| o.get(o.ty().slot(Atom::new(name)).unwrap());
        for _ in 0..2 {
            let Value::Object(component) = value(&main, "popup") else { panic!() };
            let Some(Ok(Value::Object(popup))) = e.invoke(&component, "createObject", &[]) else { panic!() };
            assert_eq!(value(&popup, "twice").number(), 10.);
            e.invoke(&popup, "hit", &[Value::from(3.)]);
            assert_eq!(value(&popup, "hits").number(), 3.);
            e.release_unused();
            assert_eq!(linked().0, 2, "without what the component in it makes");
            popup.destroy();
            drop(popup);
            e.js().collect_garbage();
            e.release_unused();
            assert_eq!(linked(), (0, 0));
        }
        // About the undeclared parameter, once.
        assert_eq!(warnings.get(), 1);
        e.shut_down();
    }
}

#[test]
fn creation_step_size() {
    assert!(size_of::<Step>() <= 40, "{} bytes", size_of::<Step>());
}
