//! Types: what native classes declare, and the tables made from them and from QML documents.

mod briefs;
mod names;
mod table;
use briefs::Briefs;
pub(crate) use briefs::ready_defaults;
pub use briefs::{Brief, Kept};
use names::Names;
pub use table::Table;

use std::any::Any;
use std::borrow::Cow;
use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use dux_scene::{Color, Point, Rect, Size};
use rustc_hash::FxHashMap;

use crate::atom::{Atom, known};
use crate::engine::Engine;
use crate::error::Error;
use crate::link::Doc;
use crate::object::Obj;
use crate::value::{Easing, ObjList, Value};

/// A property's position in its object. A derived type keeps its base's.
pub type Slot = usize;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ty {
    Var,
    Bool,
    Int,
    Real,
    String,
    Url,
    Color,
    Point,
    Size,
    /// `QPoint` and `QSize`: of whole numbers.
    IntPoint,
    IntSize,
    Rect,
    Vec2,
    Vec3,
    Vec4,
    Quat,
    Matrix,
    Font,
    Date,
    Easing,
    /// A native enum or flags: numbers, and the names of the named enum in literals.
    Enum(&'static str),
    /// An object of this class, or of any with an empty name.
    Object(&'static str),
    /// A [`Value::Edge`].
    Edge,
    /// The object is made with its owner and can't be replaced: `anchors`, `border`.
    Group(&'static Class),
    /// `Component`. A plain object given in a document is wrapped in one.
    Component,
    List(&'static str),
    /// A native sequence of anything.
    Array,
    /// `list<int>`: a sequence of this type. Code that reads the property gets the property's own.
    Seq(&'static Self),
}

/// A default that can stand in a `static`. `Zero` is the type's own.
#[derive(Clone, Copy, Debug)]
pub enum Def {
    Zero,
    Bool(bool),
    Num(f64),
    Str(&'static str),
    Color(f32, f32, f32, f32),
    Vec3(f32, f32, f32),
    Undefined,
    /// Of a property declared in a document.
    Declared,
}

pub mod flag {
    pub const READONLY: u16 = 1;
    /// Never changes: reads record no dependency. Also what a document declares as `readonly` with a literal.
    pub const CONSTANT: u16 = 1 << 1;
    /// [`super::Native::read`] gives the value.
    pub const COMPUTED: u16 = 1 << 2;
    pub const REQUIRED: u16 = 1 << 3;
    pub const FINAL: u16 = 1 << 4;
    pub const ALIAS: u16 = 1 << 5;
    /// Every write notifies, also of the same value.
    pub const ALWAYS: u16 = 1 << 6;
    /// Writing `undefined` restores the default.
    pub const RESET: u16 = 1 << 7;
    /// Qt has it as a bindable property. These settle on demand or after ordinary bindings, in declaration order.
    pub const BINDABLE: u16 = 1 << 8;
    /// Give the group the unevaluated declaration through Native::custom_at.
    pub const DEFERRED: u16 = 1 << 9;
    /// The change signal carries the new value: `onVisibilityChanged: v => ...` of a window.
    pub const VALUED: u16 = 1 << 10;
    /// The owner calls Obj::execute_deferred when it needs these unnamed children.
    pub const DEFER_CHILDREN: u16 = 1 << 11;
    /// Simple grouped assignments may be held by the native owner.
    pub const INLINE_GROUP: u16 = 1 << 12;
    /// Documents that declare it again are expected to say `override`.
    pub const VIRTUAL: u16 = 1 << 13;
    /// An object given in a document is made when something reads the property, or else once its owner is otherwise
    /// complete. So one that a derived document replaces is never made. Not when an id is in it.
    pub const DELAYED: u16 = 1 << 14;
    /// Set by the type itself: its getter makes the group.
    pub(crate) const GROUPED: u16 = 1 << 15;
    /// Read by more than looking at what is stored.
    pub(crate) const INDIRECT: u16 = ALIAS | COMPUTED | GROUPED;
}

#[derive(Debug)]
pub struct Prop {
    pub name: &'static str,
    pub ty: Ty,
    pub default: Def,
    pub flags: u16,
}

#[derive(Debug)]
pub struct Sig {
    pub name: &'static str,
    pub params: &'static [&'static str],
}

pub type NativeFn = fn(&Obj, &[Value]) -> Result<Value, Error>;

pub struct Method {
    /// With what Qt's functions of that name take: `lighter(QJSValue)(QJSValue,double)`. Without, it is called with
    /// whatever it is given.
    pub name: &'static str,
    pub f: NativeFn,
}

#[derive(Debug)]
pub struct Enum {
    pub name: &'static str,
    /// Its values are only found behind its own name.
    pub scoped: bool,
    pub values: &'static [(&'static str, i32)],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Creatable,
    /// Can be named, for its enums and attached properties, but not made. Holds the reason.
    Abstract(&'static str),
    Singleton,
}

pub type StateFactory = fn(&Obj) -> Rc<dyn Native>;

/// [`Native::renew`] for a class whose `state` is the default.
#[macro_export]
macro_rules! renew {
    () => {
        fn renew(&mut self) -> bool {
            *self = Self::default();
            true
        }
    };
}

/// Declare the slots and their filter in one match. A guard may depend on the
/// proposed value or native state, so its slot always reaches the filter.
#[macro_export]
macro_rules! filter_slots {
    (|$this:ident, $obj:ident, $slot:ident, $value:ident| {
        $($pattern:pat $(if $guard:expr)? => $body:block)+
    }) => {
        fn filters(slot: $crate::Slot) -> bool {
            matches!(slot, $($pattern)|+)
        }

        #[cfg(debug_assertions)]
        fn ignores_slot(&self, slot: $crate::Slot) -> bool {
            !Self::filters(slot)
        }

        fn filter(&$this, $obj: &$crate::Obj, $slot: $crate::Slot, $value: $crate::Value) -> Option<$crate::Value> {
            match $slot {
                $($pattern $(if $guard)? => $body)+
                _ => {}
            }
            Some($value)
        }
    };
}

fn filter_masks(line: &[&Class], slots: usize) -> Rc<[u8]> {
    let states = line.iter().filter(|c| c.state.is_some());
    let count = states.clone().count();
    if count == 0 {
        return Rc::from([0]);
    }
    if count > 8 || !states.clone().any(|c| c.filters.is_some()) {
        return Rc::from([u8::MAX]);
    }
    let mut masks = vec![0; slots + 1];
    for (i, class) in states.enumerate() {
        for (slot, mask) in masks.iter_mut().enumerate() {
            if class.filters.is_none_or(|handles| handles(slot)) {
                *mask |= 1 << i;
            }
        }
    }
    masks.into()
}

/// A native type. Always a `static`, made with [`crate::class!`].
pub struct Class {
    pub name: &'static str,
    /// The C++ class, where it isn't what [`qt_class`] makes of the name.
    pub qt: Option<&'static str>,
    pub base: Option<&'static Self>,
    /// How many bases it has, from [`Self::below`].
    pub depth: u8,
    pub kind: Kind,
    pub props: &'static [Prop],
    pub signals: &'static [Sig],
    /// Properties whose change signal isn't named after them, with that name first.
    pub notify: &'static [(&'static str, &'static str)],
    pub methods: &'static [Method],
    pub enums: &'static [Enum],
    pub default: Option<&'static str>,
    pub state: Option<StateFactory>,
    /// Slots the state's filter can handle. Without a declaration it sees every write.
    pub filters: Option<fn(Slot) -> bool>,
    /// What `Name.property` on another object reaches.
    pub attached: Option<&'static Self>,
    /// Takes names it doesn't declare, through [`Native::custom`].
    pub custom: bool,
    /// Members of its base that documents can't set, and may declare again. In Qt the class has another base than here.
    pub absent: &'static [&'static str],
    /// Properties of its base that only it writes.
    pub fixed: &'static [&'static str],
    /// Those of [`Self::fixed`] in its base that can be written on it again.
    pub freed: &'static [&'static str],
    /// Asks for [`Native::announced`]: the type has a signal that follows those of its properties.
    pub tells: bool,
    /// Only code has to do with such an object: no document names its properties, and neither a write to one that nobody
    /// listens to nor a method of it runs other code or changes what else code can read.
    /// Code that the conversion of an argument runs may do both, as it ends what the VM keeps.
    pub alone: bool,
    /// Handler-only attachments have no work at completion or destruction.
    /// Their event source looks them up with attached_if before dispatch.
    pub defer_handlers: bool,
}

impl std::fmt::Debug for Class {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Class({})", self.name)
    }
}

impl PartialEq for Class {
    fn eq(&self, o: &Self) -> bool {
        std::ptr::eq(self, o)
    }
}

impl Class {
    pub const fn slot_count(&self) -> usize {
        self.first_slot() + self.props.len() + self.is_named_by_itself() as usize
    }

    /// Of its own properties.
    pub const fn first_slot(&self) -> usize {
        if let Some(b) = self.base { b.slot_count() } else { 0 }
    }

    /// All are a QObject, which has an `objectName`. Classes without a base that don't declare it get it after their
    /// own properties, but for value types: they say that it is [`Self::absent`].
    const fn is_named_by_itself(&self) -> bool {
        if self.base.is_some() || !self.absent.is_empty() {
            return false;
        }
        let mut i = 0;
        while i < self.props.len() {
            if is_object_name(self.props[i].name) {
                return false;
            }
            i += 1
        }
        true
    }

    /// The slot of the `objectName` that its root class doesn't declare.
    pub(crate) fn added_name(&self) -> Option<Slot> {
        let root = self.chain().last()?;
        if root.is_named_by_itself() { Some(root.props.len()) } else { None }
    }

    pub const fn signal_count(&self) -> usize {
        self.signals.len() + if let Some(b) = self.base { b.signal_count() } else { 0 }
    }

    fn notifies(&'static self) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
        std::iter::successors(Some(self), |c| c.base).flat_map(|c| c.notify)
    }

    /// The depth of a class with this base.
    pub const fn below(base: Option<&Self>) -> u8 {
        if let Some(b) = base { b.depth + 1 } else { 0 }
    }

    /// All are a QObject, also those that don't name it as their base.
    pub fn is(&self, o: &Self) -> bool {
        std::ptr::eq(o, &raw const crate::builtin::QT_OBJECT)
            || self.depth >= o.depth
                && self.chain().nth((self.depth - o.depth).into()).is_some_and(|c| std::ptr::eq(c, o))
    }

    /// The same for `instanceof` and `as`.
    fn shows_as(&self, o: &Self) -> bool {
        let last = self.chain().find(|c| !c.absent.is_empty()).filter(|c| !std::ptr::eq(*c, o));
        self.is(o) && last.is_none_or(|c| !c.is(o) || std::ptr::eq(o, &raw const crate::builtin::QT_OBJECT))
    }

    /// The name of the C++ class behind it, as Qt prints it.
    pub fn qt_name(&self) -> Cow<'static, str> {
        if let Some(name) = self.qt {
            return Cow::Borrowed(name);
        }
        qt_class(self.name)
    }

    pub fn is_named(&self, name: &str) -> bool {
        name == crate::builtin::QT_OBJECT.name || self.chain().any(|c| c.name == name)
    }

    /// The class itself first.
    pub fn chain(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |c| c.base)
    }
}

const fn is_object_name(name: &str) -> bool {
    let (a, b) = (name.as_bytes(), b"objectName");
    let mut i = 0;
    while i < b.len() && i < a.len() && a[i] == b[i] {
        i += 1
    }
    i == b.len() && a.len() == b.len()
}

/// The C++ class of a type that goes by `name` in QML.
pub fn qt_class(name: &'static str) -> Cow<'static, str> {
    Cow::Borrowed(match name {
        "" | "QtObject" => "QObject",
        "Component" => "QQmlComponent",
        "ComponentAttached" => "QQmlComponentAttached",
        "Timer" => "QQmlTimer",
        "Connections" => "QQmlConnections",
        "Binding" => "QQmlBind",
        "Instantiator" => "QQmlInstantiator",
        "ListModel" => "QQmlListModel",
        "ListElement" => "QQmlListElement",
        "DelegateModel" => "QQmlDelegateModel",
        "DelegateModelGroup" => "QQmlDelegateModelGroup",
        "ObjectModel" => "QQmlObjectModel",
        "SortFilterProxyModel" => "QQmlSortFilterProxyModel",
        "ValueFilter" => "QQmlValueFilter",
        "RangeFilter" => "QQmlRangeFilter",
        "RegExpFilter" => "QQmlRegExpFilter",
        "FunctionFilter" => "QQmlFunctionFilter",
        "AllOfFilter" => "QQmlAllOfFilter",
        "AnyOfFilter" => "QQmlAnyOfFilter",
        "RoleSorter" => "QQmlRoleSorter",
        "StringSorter" => "QQmlStringSorter",
        "FunctionSorter" => "QQmlFunctionSorter",
        "Locale" => "QQmlLocale",
        "LoggingCategory" => "QQmlLoggingCategory",
        "Window" => "QQuickWindowQmlImpl",
        "Canvas" => "QQuickCanvasItem",
        "Keys" => "QQuickKeysAttached",
        "KeyNavigation" => "QQuickKeyNavigationAttached",
        "Drag" => "QQuickDragAttached",
        "Positioner" => "QQuickPositionerAttached",
        "ContextMenuAttached" => "QQuickContextMenu",
        "Loader" => "QQuickLoader",
        n if n.starts_with('Q') && n[1..].starts_with(char::is_uppercase) => n,
        n => return Cow::Owned(format!("QQuick{n}")),
    })
}

/// What [`Native::ends`] gives.
pub enum Ends {
    /// Functions of the owner and the object that comes last or leaves.
    Open { add: fn(&Obj, &Obj), take: fn(&Obj, &Obj) },
    /// Scripts can only read it.
    Fixed,
}

/// The Rust side of an object, one for each class in its chain that declares `state`. Every hook runs without any
/// borrow held by the engine, and may be re-entered: QML handlers run inside most calls.
#[allow(unused_variables)]
pub trait Native: Any {
    /// Text of a value backed by an object, for conversion to a string and for console output.
    fn printed(&self, obj: &Obj) -> Option<String> {
        None
    }
    /// A slot of this object changed, inherited and derived ones included. Runs before the change is announced.
    fn changed(&self, obj: &Obj, slot: Slot, old: &Value) {}
    /// Whether what a document declares is nothing to it: it only looks at properties of its own class and those below.
    fn ignores_declared(&self) -> bool {
        false
    }
    /// Generated together with the filter by [`crate::filter_slots!`].
    fn filters(slot: Slot) -> bool
    where
        Self: Sized,
    {
        true
    }

    /// Check the mask against the actual state, including arms that only change state.
    #[cfg(debug_assertions)]
    fn ignores_slot(&self, slot: Slot) -> bool {
        false
    }

    /// Adjusts a value on its way in. `None` drops the write.
    fn filter(&self, obj: &Obj, slot: Slot, value: Value) -> Option<Value> {
        Some(value)
    }
    /// Code gives a property of an object that is [`Class::alone`] a text. `true` if this stored what it means, which
    /// has to come to the same as the filter and [`Native::changed`].
    fn take_text(&self, obj: &Obj, slot: Slot, text: &str) -> bool {
        false
    }
    /// A property that this class filters gets another object, or none, and this is the only native state of `obj`.
    /// `true` if it stored that itself with all that the filter and [`Native::changed`] would do.
    fn take_object(&self, obj: &Obj, slot: Slot, value: Option<&Obj>) -> bool {
        false
    }
    /// The same for a number that code writes to a property of this class which nobody hears of. No code may run here.
    fn take_number(&self, obj: &Obj, slot: Slot, n: f64) -> bool {
        false
    }
    /// Keep a plain field write until something asks for the group object.
    /// On promotion the group's adopted hook copies any values across.
    fn init_field(&self, obj: &Obj, slot: Slot, field: Atom, value: &Value) -> bool {
        false
    }
    /// A document sets properties of the object in this slot, which is still null: makes the one it has by default.
    fn make_default(&self, obj: &Obj, slot: Slot) {}
    /// Assigns a value to the fields of a group without replacing the group object.
    fn write_group(&self, obj: &Obj, slot: Slot, value: &Value) -> bool {
        false
    }
    /// Code wrote `undefined` to a [`flag::RESET`] slot. `false` for its default.
    fn reset(&self, obj: &Obj, slot: Slot) -> bool {
        false
    }
    /// The change of a slot was announced. Only for classes with `tells: true`.
    fn announced(&self, obj: &Obj, slot: Slot) {}
    /// The value of a [`flag::COMPUTED`] property. Asked of the class that declares it.
    fn read(&self, obj: &Obj, slot: Slot) -> Value {
        Value::Undefined
    }
    /// The object exists and nothing is set yet.
    fn begin(&self, obj: &Obj) {}
    /// The object is gone and nobody else has this: makes it what the class's `state` gives a new object, for the next
    /// one. `false` if it can't be.
    fn renew(&mut self) -> bool {
        false
    }
    /// All its bindings ran once.
    fn complete(&self, obj: &Obj) {}
    /// The object is about to go and still whole.
    fn leaving(&self, obj: &Obj) {}
    /// It is gone: its properties read as undefined.
    fn destroyed(&self, obj: &Obj) {}
    /// Code made the object for `parent`: an item gets it as its visual one.
    fn adopted(&self, obj: &Obj, parent: &Obj) {}
    /// A list property's contents changed.
    fn list_changed(&self, obj: &Obj, slot: Slot) {}
    /// A list property was given new contents, without `before`. Appends of the new ones follow.
    fn list_cleared(&self, obj: &Obj, slot: Slot, before: &[Obj]) {}
    /// Takes an implicit component literal. A computed component property
    /// may keep its recipe until the first read instead of wrapping it now.
    fn init_component(&self, obj: &Obj, slot: Slot, recipe: &crate::Recipe) -> bool {
        false
    }

    /// Where a plain Component appended here would be stored.
    fn component_list(&self, obj: &Obj, slot: Slot) -> Option<crate::ObjList> {
        None
    }

    /// Whether a script owns the object changed, or it is new to scripts again: calls [`Obj::keep_for`] of it and of what
    /// it holds.
    fn pins(&self, obj: &Obj) {}

    /// For a list property whose class keeps the objects itself: how scripts change it, at its end only.
    fn ends(&self, slot: Slot) -> Option<&'static Ends> {
        None
    }

    /// Takes an object appended to a list property. `false` stores it in the list.
    fn append(&self, obj: &Obj, slot: Slot, item: &Obj) -> bool {
        false
    }
    /// The first handler for a signal was connected, or the last one left.
    fn listened(&self, obj: &Obj, signal: SigId, on: bool) {}
    /// A member that the type doesn't have, for objects whose names come with their contents.
    fn lookup(&self, obj: &Obj, name: Atom) -> Option<Value> {
        None
    }
    /// Acts for `Type on property`.
    fn as_interceptor(&self) -> Option<&dyn Interceptor> {
        None
    }
    fn as_model(&self) -> Option<&dyn crate::model::Model> {
        None
    }
    /// Has a view's items ready, or makes them itself: `ObjectModel`, `DelegateModel`.
    fn as_instances(&self, obj: &Obj) -> Option<Rc<dyn crate::models::delegates::Instances>> {
        None
    }
    /// A custom parser can install an attached handler on its target later.
    fn attached_handler(&self, class: &'static Class, signal: SigId, handler: &crate::Handler) -> bool {
        false
    }
    /// A name in a document that a [`Class::custom`] type doesn't declare.
    fn custom(&self, obj: &Obj, name: Atom, value: crate::create::CustomValue) {}
    /// Deferred assignments need the declaration's location for diagnostics.
    fn custom_at(&self, obj: &Obj, name: Atom, value: crate::create::CustomValue, pos: crate::create::Pos) {
        self.custom(obj, name, value);
    }
}

/// `Behavior on x`, `NumberAnimation on x`.
pub trait Interceptor {
    /// After native completion of this component, before its QML completion handlers.
    fn finalize(&self) {}
    fn attach(&self, obj: &Obj, target: &Obj, slot: Slot);
    /// Value sources only need the initial attachment. A Behavior can
    /// intercept assignments to the same property in either declaration order.
    fn is_source(&self) -> bool {
        false
    }
    /// A new value for the target. `true` when the interceptor takes care of it.
    fn intercept(&self, obj: &Obj, target: &Obj, slot: Slot, value: &Value) -> bool;
}

/// A signal of an object: a declared one, or a property's change signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SigId(u32);

impl SigId {
    const CHANGED: u32 = 1 << 31;

    pub const fn signal(index: usize) -> Self {
        Self(index as u32)
    }

    pub const fn changed(slot: Slot) -> Self {
        Self(slot as u32 | Self::CHANGED)
    }

    pub const fn slot(self) -> Option<Slot> {
        if self.0 & Self::CHANGED != 0 { Some((self.0 & !Self::CHANGED) as usize) } else { None }
    }

    pub const fn index(self) -> usize {
        (self.0 & !Self::CHANGED) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Member {
    Prop(Slot),
    /// A property's change signal: `xChanged`.
    Changed(Slot),
    Signal(u32),
    Method(u32),
}

#[derive(Clone)]
pub struct PropInfo {
    pub name: Atom,
    pub ty: PropTy,
    pub default: &'static Def,
    pub flags: u16,
}

impl PropInfo {
    /// The `model` of a view and the like. It has a copy of an array that a script gives, and `view.model.push(3)`
    /// adds a row. A `var` of a document holds the script's own array.
    pub(crate) fn is_model(&self) -> bool {
        self.name == known::MODEL
            && matches!(self.ty, PropTy::Native(Ty::Var))
            && !matches!(self.default, Def::Declared)
            && self.flags & (flag::READONLY | flag::COMPUTED | flag::CONSTANT) == 0
    }

    pub fn has(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PropTy {
    Native(Ty),
    Object(ObjTy),
    ListOf(ObjTy),
    /// An enum declared in QML: a number.
    QmlEnum,
}

/// What an object property accepts. A QML type is named by where it is declared, so that documents can refer to each
/// other in a circle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ObjTy {
    Class(&'static Class),
    Qml(Origin),
}

/// A document, or an inline component of one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Origin {
    pub url: Atom,
    pub inline: Option<Atom>,
}

#[derive(Clone)]
pub struct SigInfo {
    pub name: Atom,
    pub params: Vec<(Atom, Option<PropTy>)>,
}

#[derive(Clone, Copy)]
pub enum MethodInfo {
    Native {
        name: Atom,
        of: &'static Method,
    },
    /// A function of the document that declares the type: `Type::docs` by number.
    Qml {
        name: Atom,
        func: u32,
        doc: u32,
    },
}

impl MethodInfo {
    pub fn name(&self) -> Atom {
        match self {
            Self::Native { name, .. } | Self::Qml { name, .. } => *name,
        }
    }
}

/// A native class, a QML document, an inline component, or one object in a document that declares members.
// In this order: what every read, write and lookup touches comes first, and what only linking asks for last.
#[repr(C)]
pub struct Type {
    /// No other type has it. Never zero.
    pub(crate) number: u32,
    members: Names,
    /// One bit per name modulo 64, to skip small tables on inherited reads.
    local: u64,
    pub base: Option<Rc<Self>>,
    /// The nearest native class.
    pub class: &'static Class,
    briefs: OnceCell<Briefs>,
    /// The class and its bases, each at its [depth](Class::depth).
    line: Rc<[&'static Class]>,
    /// Names a level of QML declares again: see [`Obj::member_in`](crate::object::Obj::member_in).
    pub shadowed: Vec<Atom>,
    pub singleton: bool,
    /// Of any class in the chain: [`Class::tells`].
    pub(crate) tells: bool,
    /// [`Class::alone`].
    pub(crate) alone: bool,
    pub creating: Cell<bool>,
    pub(crate) slot_bucket: Cell<Option<usize>>,
    pub(crate) factories: Rc<[StateFactory]>,
    /// One bit per native state in factory order. The last entry also covers QML slots.
    filters: Rc<[u8]>,
    pub(crate) groups: Vec<Slot>,
    pub enum_values: Rc<FxHashMap<Atom, i32>>,
    pub enums: Rc<FxHashMap<Atom, EnumValues>>,
    pub props: Table<PropInfo>,
    pub signals: Table<SigInfo>,
    pub methods: Table<MethodInfo>,
    pub name: Atom,
    pub default: Option<Slot>,
    /// The object that declares the type, for all but native classes.
    pub object: Option<(Doc, u32)>,
    /// Set when it can be made by name.
    pub origin: Option<Origin>,
    /// The documents its methods are from.
    pub docs: Vec<Doc>,
    /// Required properties nothing in the type sets.
    pub required: Vec<Slot>,
    pub instance: OnceCell<Obj>,
    /// See [`Self::printed`].
    pub(crate) printed: OnceCell<Rc<str>>,
}

impl std::fmt::Debug for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Type({})", self.name)
    }
}

/// The names of an enum in the order of their declaration, in which `Qt.enumValueToStrings` gives them.
#[derive(Clone, Default)]
pub struct EnumValues(Vec<(Atom, i32)>);

impl EnumValues {
    pub fn get(&self, name: Atom) -> Option<i32> {
        self.0.iter().find(|(n, _)| *n == name).map(|(_, v)| *v)
    }

    pub fn iter(&self) -> impl Iterator<Item = (Atom, i32)> {
        self.0.iter().copied()
    }

    fn set(&mut self, name: Atom, value: i32) {
        match self.0.iter_mut().find(|(n, _)| *n == name) {
            Some((_, v)) => *v = value,
            None => self.0.push((name, value)),
        }
    }
}

impl FromIterator<(Atom, i32)> for EnumValues {
    fn from_iter<T: IntoIterator<Item = (Atom, i32)>>(values: T) -> Self {
        Self(values.into_iter().collect())
    }
}

impl Type {
    /// Made on first use, after aliases have been linked.
    #[inline]
    fn briefs(&self) -> &Briefs {
        self.briefs.get().unwrap_or_else(|| self.make_briefs())
    }

    #[cold]
    fn make_briefs(&self) -> &Briefs {
        self.briefs.get_or_init(|| {
            let base = self.base.as_ref().filter(|b| b.props.shares_native(&self.props));
            Briefs::new(&self.props, base.map(|b| (&b.props, b.briefs())))
        })
    }

    /// What reads and writes ask of a property. The indirect flags say how to get its value.
    #[inline]
    pub fn brief(&self, slot: Slot) -> Brief {
        self.briefs().get(slot)
    }

    /// How many properties there are, with the inherited ones.
    #[inline]
    pub fn slot_count(&self) -> usize {
        self.briefs().len()
    }

    /// The slots of what a document declared.
    pub fn declared(&self) -> std::ops::Range<usize> {
        self.class.slot_count()..self.props.len()
    }

    #[inline]
    pub(crate) fn read_flags(&self, slot: Slot) -> u16 {
        self.brief(slot).flags
    }

    #[inline]
    pub(crate) fn filters(&self, slot: Slot) -> u8 {
        self.filters[slot.min(self.filters.len() - 1)]
    }

    /// The default, for all but the few kinds of which each object has its own.
    #[inline]
    pub(crate) fn shared_default(&self, slot: Slot) -> Option<&Value> {
        self.briefs().default(slot)
    }

    pub fn native(class: &'static Class, base: Option<Rc<Self>>) -> Self {
        debug_assert_eq!(class.base.map(|b| b as *const _), base.as_ref().map(|b| std::ptr::from_ref(b.class)));
        let mut t = Self::from_base(Atom::new(class.name), base, class, true);
        t.singleton = class.kind == Kind::Singleton;
        for name in class.fixed.iter().chain(class.freed) {
            let slot = t.slot(Atom::new(name)).expect("a property of the base");
            let fixed = class.fixed.contains(name);
            let flags = &mut t.props[slot].flags;
            *flags = if fixed { *flags | flag::READONLY } else { *flags & !flag::READONLY };
        }
        t.members.reserve(class.props.len() + class.signals.len() + class.methods.len());
        for p in class.props {
            t.add_prop(PropInfo {
                name: Atom::new(p.name),
                ty: PropTy::Native(p.ty),
                default: &p.default,
                flags: p.flags,
            });
        }
        if class.is_named_by_itself() {
            t.add_prop(PropInfo {
                name: known::OBJECT_NAME,
                ty: PropTy::Native(Ty::String),
                default: &Def::Zero,
                flags: flag::BINDABLE,
            });
        }
        for s in class.signals {
            t.add_signal(SigInfo {
                name: Atom::new(s.name),
                params: s.params.iter().map(|p| (Atom::new(p), None)).collect(),
            });
        }
        for m in class.methods {
            t.add_method(MethodInfo::Native { name: Atom::new(crate::signature::split(m.name).0), of: m });
        }
        for e in class.enums {
            let values = e.values.iter().map(|(n, v)| (Atom::new(n), *v));
            if e.scoped {
                Rc::make_mut(&mut t.enums).insert(Atom::new(e.name), values.collect());
            } else {
                t.add_enum(Atom::new(e.name), values);
            }
        }
        if let Some(d) = class.default {
            t.default = t.slot(Atom::new(d));
        }
        t.shadowed.clear();
        t
    }

    /// Whether it is one of a document whose URL `fits`, or derives from one.
    pub fn is_from(&self, fits: impl Fn(&str) -> bool) -> bool {
        let mut chain = std::iter::successors(Some(self), |t| t.base.as_deref());
        chain.any(|t| t.origin.is_some_and(|o| fits(o.url.str())))
    }

    /// Starts a type with everything its base has.
    pub fn derived(name: Atom, base: Option<Rc<Self>>, class: &'static Class) -> Self {
        Self::from_base(name, base, class, false)
    }

    fn from_base(name: Atom, base: Option<Rc<Self>>, class: &'static Class, native: bool) -> Self {
        let (line, factories, filters) = match &base {
            Some(b) if std::ptr::eq(b.class, class) => (b.line.clone(), b.factories.clone(), b.filters.clone()),
            _ => {
                let mut line: Vec<_> = std::iter::successors(Some(class), |c| c.base).collect();
                line.reverse();
                let factories = line.iter().filter_map(|c| c.state).collect();
                let filters = filter_masks(&line, class.slot_count());
                (line.into(), factories, filters)
            }
        };
        thread_local!(static COUNT: Cell<u32> = const { Cell::new(0) });
        COUNT.set(COUNT.get() + 1);
        let mut t = Self {
            number: COUNT.get(),
            name,
            class,
            line,
            props: Table::inherited(
                base.as_ref().map(|b| &b.props),
                if native { class.props.len() + usize::from(class.is_named_by_itself()) } else { 0 },
            ),
            groups: Vec::new(),
            slot_bucket: Cell::default(),
            briefs: OnceCell::new(),
            factories,
            filters,
            signals: Table::inherited(base.as_ref().map(|b| &b.signals), if native { class.signals.len() } else { 0 }),
            methods: Table::inherited(base.as_ref().map(|b| &b.methods), if native { class.methods.len() } else { 0 }),
            members: Names::default(),
            local: 0,
            shadowed: Vec::new(),
            enums: base.as_ref().map(|b| b.enums.clone()).unwrap_or_default(),
            enum_values: base.as_ref().map(|b| b.enum_values.clone()).unwrap_or_default(),
            default: None,
            object: None,
            origin: None,
            docs: Vec::new(),
            required: Vec::new(),
            singleton: false,
            tells: class.chain().any(|c| c.tells),
            alone: class.alone,
            instance: OnceCell::new(),
            creating: Cell::new(false),
            printed: OnceCell::new(),
            base: None,
        };
        if let Some(b) = &base {
            t.shadowed.clone_from(&b.shadowed);
            t.default = b.default;
            t.docs.clone_from(&b.docs);
            t.groups.clone_from(&b.groups);
            t.required.clone_from(&b.required);
        }
        t.base = base;
        t
    }

    pub(crate) fn reserve_members(&mut self, properties: usize, signals: usize, methods: usize) {
        self.props.reserve(properties);
        self.signals.reserve(signals);
        self.methods.reserve(methods);
        self.members.reserve(properties + signals + methods);
    }

    fn name_member(&mut self, name: Atom, m: Member) {
        let inherited = self.base.as_ref().is_some_and(|b| b.member(name).is_some());
        self.local |= 1u64 << (name.number() % 64);
        name.declare();
        if (self.members.insert(name, m) || inherited) && !self.shadowed.contains(&name) {
            self.shadowed.push(name);
        }
    }

    pub fn add_prop(&mut self, mut p: PropInfo) -> Slot {
        let slot = self.props.len();
        if p.has(flag::REQUIRED) {
            self.required.push(slot);
        }
        if matches!(p.ty, PropTy::Native(Ty::Group(_))) {
            self.groups.push(slot);
            p.flags |= flag::GROUPED;
        }
        self.name_member(p.name, Member::Prop(slot));
        self.briefs.take();
        self.props.push(p);
        slot
    }

    pub fn add_signal(&mut self, s: SigInfo) -> u32 {
        let i = self.signals.len() as u32;
        // A native property can share a name with a signal. Reads still see the property.
        if self.slot(s.name).is_none() || self.hides(s.name) {
            self.name_member(s.name, Member::Signal(i));
        }
        self.signals.push(s);
        i
    }

    pub fn add_method(&mut self, m: MethodInfo) -> u32 {
        let i = self.methods.len() as u32;
        self.name_member(m.name(), Member::Method(i));
        self.methods.push(m);
        i
    }

    pub fn add_enum(&mut self, name: Atom, values: impl IntoIterator<Item = (Atom, i32)>) {
        let e = Rc::make_mut(&mut self.enums).entry(name).or_default();
        for (n, v) in values {
            e.set(n, v);
            Rc::make_mut(&mut self.enum_values).insert(n, v);
        }
    }

    pub fn enum_value(&self, name: Atom) -> Option<i32> {
        let known = self.enum_values.get(&name).copied();
        if known.is_none() && self.class.is(&crate::builtin::QT) {
            return crate::qt_enums::value(name.str());
        }
        known
    }

    pub fn member(&self, name: Atom) -> Option<Member> {
        let bit = 1u64 << (name.number() % 64);
        let mut ty = self;
        loop {
            if ty.local & bit != 0
                && let Some(m) = ty.members.get(name)
            {
                return Some(m);
            }
            ty = ty.base.as_deref()?;
        }
    }

    /// Whether a member is one of [`Class::absent`].
    pub(crate) fn hides(&self, name: Atom) -> bool {
        let Some(class) = self.class.chain().find(|c| !c.absent.is_empty()) else { return false };
        let (Some(base), Some(m)) = (class.base, self.member(name)) else { return false };
        class.absent.contains(&name.str())
            && match m {
                Member::Prop(s) | Member::Changed(s) => s < base.slot_count(),
                Member::Signal(i) => (i as usize) < base.signal_count(),
                Member::Method(i) => (i as usize) < base.chain().map(|c| c.methods.len()).sum::<usize>(),
            }
    }

    /// The same, with the change signals of properties.
    pub fn any_member(&self, name: Atom) -> Option<Member> {
        self.member(name).or_else(|| {
            let slot = self.changes(name.str())?;
            self.shared_notify(slot).is_none().then_some(Member::Changed(slot))
        })
    }

    fn shared_notify(&self, slot: Slot) -> Option<Slot> {
        let prop = self.props[slot].name.str();
        let (notify, _) = self.class.notifies().find(|(_, p)| *p == prop)?;
        let other = self.slot(Atom::new(notify.strip_suffix("Changed")?))?;
        (other != slot).then_some(other)
    }

    /// The type of the document or inline component whose instance `ctx` is, of those this one is made from.
    pub fn level(&self, ctx: &crate::context::Ctx) -> Option<&Self> {
        let root = ctx.doc().component(ctx.component())?.root;
        std::iter::successors(Some(self), |t| t.base.as_deref())
            .find(|t| t.object.as_ref().is_some_and(|(d, i)| *i == root && d == ctx.doc()))
    }

    /// Its class as Qt prints it: `QQuickItem`, `QQuickItem_QML_3` for an object that declares members, and
    /// `Part_QMLTYPE_4` for a document. An inline component goes by its name. Numbers are given at the first use.
    pub fn printed(&self, engine: &Engine) -> Rc<str> {
        let made = self.printed.get_or_init(|| {
            let Some(base) = self.base.as_ref().filter(|_| self.object.is_some()) else {
                return Rc::from(&*self.class.qt_name());
            };
            if let Some(inline) = self.origin.as_ref().and_then(|o| o.inline) {
                return Rc::from(inline.str());
            }
            if self.is_file() {
                return Rc::from(format!("{}_QMLTYPE_{}", self.name, engine.next_type()));
            }
            let (doc, i) = self.object.as_ref().expect("just checked");
            let declares = doc.unit().object(*i);
            if declares.is_none_or(|o| {
                o.properties.is_empty() && o.signals.is_empty() && o.methods.is_empty() && o.enums.is_empty()
            }) && !(*i == 0 && doc.has_inline_components())
            {
                return base.printed(engine);
            }
            Rc::from(format!("{}_QML_{}", base.printed(engine), engine.next_type()))
        });
        made.clone()
    }

    /// The root of a file whose name can be a type's. Qt makes it a class of its own, whatever it declares.
    pub(crate) fn is_file(&self) -> bool {
        self.object.as_ref().is_some_and(|(_, i)| *i == 0) && self.name.str().starts_with(char::is_uppercase)
    }

    /// An inline component.
    pub(crate) fn is_part(&self) -> bool {
        self.origin.as_ref().is_some_and(|o| o.inline.is_some())
    }

    /// The document and the number of the object in it, before the class: `Bar.qml#3 QQuickItem`.
    #[cfg(feature = "census")]
    pub(crate) fn place(&self) -> String {
        let class = self.class.qt_name();
        self.object.as_ref().map_or_else(
            || class.to_string(),
            |(doc, i)| format!("{}#{i} {class}", doc.url().rsplit('/').next().unwrap_or_default()),
        )
    }

    pub fn slot(&self, name: Atom) -> Option<Slot> {
        if let Some(Member::Prop(s)) = self.member(name) { Some(s) } else { None }
    }

    /// The signal a handler property names: `onClicked`, `onWidthChanged`.
    pub fn handler_signal(&self, handler: &str) -> Option<SigId> {
        // Underscores stay in front: `on_FooChanged` handles `_fooChanged`.
        let name = dux_qml::handled(handler)?;
        let signal = self.signal_named(&name).or_else(|| self.signal_named(&handler[2..]))?;
        let Some(slot) = signal.slot() else { return Some(signal) };
        Some(SigId::changed(self.shared_notify(slot).unwrap_or(slot)))
    }

    /// `clicked`, or `widthChanged` for a property's change signal.
    pub fn signal_named(&self, name: &str) -> Option<SigId> {
        let atom = Atom::new(name);
        match self.member(atom) {
            Some(Member::Signal(i)) => return Some(SigId::signal(i as usize)),
            Some(Member::Prop(_)) => {
                if let Some(i) = self.signals.iter().rposition(|s| s.name == atom) {
                    return Some(SigId::signal(i));
                }
            }
            _ => {}
        }
        self.changes(name).map(SigId::changed)
    }

    /// The property a change signal is of.
    fn changes(&self, name: &str) -> Option<Slot> {
        let of = name.strip_suffix("Changed")?;
        self.slot(Atom::new(of)).or_else(|| self.slot(Atom::new(self.class.notifies().find(|(n, _)| *n == name)?.1)))
    }

    /// The name of a property's change signal.
    pub(crate) fn change_name(&self, slot: Slot) -> String {
        let name = self.props[slot].name.str();
        let odd = self.class.notifies().find(|(_, p)| **p == *name);
        odd.map_or_else(|| format!("{name}Changed"), |(n, _)| (*n).to_owned())
    }

    /// The type whose enums its name leads to. As in Qt, an inline component's own are not among them.
    pub fn enums_by_name(&self) -> &Self {
        match (&self.origin, &self.base) {
            (Some(Origin { inline: Some(_), .. }), Some(base)) => base.enums_by_name(),
            _ => self,
        }
    }

    pub fn is(&self, other: &Self) -> bool {
        if other.object.is_none() {
            return self.class.shows_as(other.class);
        }
        std::iter::successors(Some(self), |t| t.base.as_deref()).any(|t| std::ptr::eq(t, other))
    }

    /// [`Class::is`] of its class. Styles and controls ask for every font and size, so it takes no walk.
    #[inline]
    pub fn is_class(&self, class: &'static Class) -> bool {
        self.line.get(usize::from(class.depth)).is_some_and(|c| std::ptr::eq(*c, class))
            || std::ptr::eq(class, &raw const crate::builtin::QT_OBJECT)
    }

    pub fn accepts(want: ObjTy, given: &Self) -> bool {
        match want {
            ObjTy::Class(c) => given.is_class(c),
            ObjTy::Qml(o) => std::iter::successors(Some(given), |t| t.base.as_deref()).any(|t| t.origin == Some(o)),
        }
    }
}

/// What a slot of this type holds before anything is written.
pub fn initial(ty: &PropTy, default: Def) -> Value {
    thread_local! {
        static EMPTY: Rc<str> = Rc::from("");
        static IDENTITY: Rc<[f32; 16]> = {
            let mut m = [0.0; 16];
            (0..4).for_each(|i| m[i * 5] = 1.0);
            Rc::new(m)
        };
        static EASING: Rc<Easing> = Rc::default();
        static SEQUENCE: Rc<Vec<Value>> = Rc::default();
    }
    match default {
        Def::Bool(b) => return Value::Bool(b),
        Def::Num(n) => return Value::Number(n),
        Def::Str(s) if matches!(ty, PropTy::Native(Ty::Url)) => return Value::Url(s.into()),
        Def::Str(s) => return Value::String(s.into()),
        Def::Color(r, g, b, a) => return Value::Color(Color::rgba(r, g, b, a)),
        Def::Vec3(x, y, z) => return Value::Vec3([x, y, z]),
        Def::Undefined => return Value::Undefined,
        Def::Zero | Def::Declared => {}
    }
    let PropTy::Native(ty) = ty else {
        return if matches!(ty, PropTy::QmlEnum) { Value::Number(0.0) } else { Value::Null };
    };
    match ty {
        Ty::Var => Value::Undefined,
        Ty::Bool => Value::Bool(false),
        Ty::Int | Ty::Real | Ty::Enum(_) => Value::Number(0.0),
        Ty::String => Value::String(EMPTY.with(Rc::clone)),
        Ty::Url => Value::Url(EMPTY.with(Rc::clone)),
        Ty::Color => Value::Color(Color::BLACK),
        Ty::Point => Value::Point(Point::default()),
        Ty::Size => Value::Size(Size::new(-1., -1.)),
        Ty::IntPoint => Value::IntPoint(Point::default()),
        Ty::IntSize => Value::IntSize(Size::new(-1., -1.)),
        Ty::Rect => Value::rect(Rect::default()),
        Ty::Vec2 => Value::Vec2([0.0; 2]),
        Ty::Vec3 => Value::Vec3([0.0; 3]),
        Ty::Vec4 => Value::Vec4([0.0; 4]),
        Ty::Quat => Value::Quat([1.0, 0.0, 0.0, 0.0]),
        Ty::Matrix => Value::Matrix(IDENTITY.with(Rc::clone)),
        Ty::Font => Value::Font(crate::valuetype::base_font()),
        Ty::Date => Value::Date(f64::NAN),
        Ty::Easing => Value::Easing(EASING.with(Rc::clone)),
        Ty::Array | Ty::Seq(_) => Value::Array(SEQUENCE.with(Rc::clone)),
        Ty::Object(_) | Ty::Group(_) | Ty::Component | Ty::List(_) => Value::Null,
        Ty::Edge => Value::Undefined,
    }
}

/// Fills list slots, which need their owner.
pub fn initial_for(obj: &Obj, slot: Slot, info: &PropInfo) -> Value {
    match info.ty {
        PropTy::Native(Ty::List(_)) | PropTy::ListOf(_) => Value::List(ObjList::new(obj, slot)),
        _ => initial(&info.ty, *info.default),
    }
}

/// Declares a native class and constants for its slots and signals.
///
/// ```ignore
/// class! {
///     pub RECTANGLE "Rectangle": ITEM, mod rectangle {
///         state: |o| Rc::new(RectState::new(o));
///         default: "data";
///         props {
///             COLOR "color": Ty::Color => Def::Color(1.0, 1.0, 1.0, 1.0);
///             RADIUS "radius": Ty::Real;
///             AREA "area": Ty::Real, flag::READONLY | flag::COMPUTED;
///         }
///         signals { CLICKED "clicked"("mouse"); }
///         notify { "sizeChanged" => "width"; }
///         methods { "reset" => reset; }
///         enums { "Shape" { Round = 0, Square = 1 } }
///     }
/// }
/// ```
///
/// gives `pub static RECTANGLE: Class` and `pub mod rectangle { pub const COLOR: Slot; pub const CLICKED: SigId; .. }`.
#[macro_export]
macro_rules! class {
    (
        $(#[$doc:meta])*
        $vis:vis $id:ident $name:literal $(: $base:path)?, mod $module:ident {
            $(qt: $qt:literal;)?
            $(kind: $kind:expr;)?
            $(state: $state:expr;)?
            $(filters: $filters:ty;)?
            $(default: $default:literal;)?
            $(attached: $attached:path;)?
            $(custom: $custom:expr;)?
            $(absent: [$($absent:literal),* $(,)?];)?
            $(fixed: [$($fixed:literal),* $(,)?];)?
            $(freed: [$($freed:literal),* $(,)?];)?
            $(tells: $tells:expr;)?
            $(alone: $alone:expr;)?
            $(defer_handlers: $defer:expr;)?
            $(props { $($p:ident $pname:literal: $ty:expr $(, $flags:expr)? $(=> $def:expr)?;)* })?
            $(signals { $($s:ident $sname:literal $(($($param:literal),* $(,)?))?;)* })?
            $(notify { $($nname:literal => $np:literal;)* })?
            $(methods { $($mname:literal => $f:expr;)* })?
            $(enums { $($ename:literal $($scoped:ident)? { $($e:ident = $ev:expr),* $(,)? })* })?
        }
    ) => {
        $(#[$doc])*
        $vis static $id: $crate::types::Class = {
            #[allow(unused_imports)]
            use $crate::types::{flag, Def, Kind, Ty};
            #[allow(unused_mut, unused_assignments)]
            const KIND: Kind = { let mut k = Kind::Creatable; $(k = $kind;)? k };
            $crate::types::Class {
                name: $name,
                qt: $crate::class!(@opt $($qt)?),
                base: $crate::class!(@opt $(&$base)?),
                depth: $crate::types::Class::below($crate::class!(@opt $(&$base)?)),
                kind: KIND,
                props: &[$($($crate::types::Prop {
                    name: $pname,
                    ty: $ty,
                    default: $crate::class!(@def $($def)?),
                    flags: $crate::class!(@flags $($flags)?),
                }),*)?],
                signals: &[$($($crate::types::Sig { name: $sname, params: &[$($($param),*)?] }),*)?],
                notify: &[$($(($nname, $np)),*)?],
                methods: &[$($($crate::types::Method { name: $mname, f: $f }),*)?],
                enums: &[$($($crate::types::Enum {
                    name: $ename,
                    scoped: $crate::class!(@scoped $($scoped)?),
                    values: &[$((stringify!($e), $ev)),*],
                }),*)?],
                default: $crate::class!(@opt $($default)?),
                state: $crate::class!(@state $($state)?),
                filters: $crate::class!(@opt $(<$filters as $crate::types::Native>::filters)?),
                attached: $crate::class!(@opt $(&$attached)?),
                custom: $crate::class!(@bool $($custom)?),
                absent: &[$($($absent),*)?],
                fixed: &[$($($fixed),*)?],
                freed: &[$($($freed),*)?],
                tells: $crate::class!(@bool $($tells)?),
                alone: $crate::class!(@bool $($alone)?),
                defer_handlers: $crate::class!(@bool $($defer)?),
            }
        };
        #[allow(dead_code, non_camel_case_types, clippy::upper_case_acronyms)]
        $vis mod $module {
            enum PropertyIndex { $($($p,)*)? _Count }
            enum SignalIndex { $($($s,)*)? _Count }
            const SLOTS: usize = super::$id.first_slot();
            const SIGNALS: usize = super::$id.signal_count() - SignalIndex::_Count as usize;
            $($(pub const $p: $crate::types::Slot = SLOTS + PropertyIndex::$p as usize;)*)?
            $($(pub const $s: $crate::types::SigId = $crate::types::SigId::signal(SIGNALS + SignalIndex::$s as usize);)*)?
        }
    };
    (@opt) => { None };
    (@opt $e:expr) => { Some($e) };
    (@scoped) => { false };
    (@scoped scoped) => { true };
    (@bool) => { false };
    (@bool $e:expr) => { $e };
    (@def) => { $crate::types::Def::Zero };
    (@def $e:expr) => { $e };
    (@flags) => { 0 };
    (@flags $e:expr) => { $e };
    (@state) => { None };
    (@state $e:expr) => { Some($e) };
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::class! { VIEW "View", mod view {
            props { READY "ready": Ty::Bool; }
            signals { DONE "ready"; }
            notify {
                "stateChanged" => "ready";
            }
        }
    }
    crate::class! { LIST_VIEW "ListView": VIEW, mod list_view {} }
    crate::class! { GRID_VIEW "GridView": VIEW, mod grid_view {} }
    crate::class! { TREE_VIEW "TreeView": LIST_VIEW, mod tree_view {} }
    #[test]
    fn a_type_is_its_class_and_the_bases_of_that() {
        use crate::builtin::QT_OBJECT;
        fn made(class: &'static Class) -> Rc<Type> {
            Rc::new(Type::native(class, class.base.map(made)))
        }
        let all = [&VIEW, &LIST_VIEW, &GRID_VIEW, &TREE_VIEW, &QT_OBJECT];
        for (class, bases) in [(&VIEW, 0..1), (&LIST_VIEW, 0..2), (&TREE_VIEW, 0..4), (&QT_OBJECT, 0..0)] {
            let native = made(class);
            let document = Type::derived(Atom::new("A"), Some(native.clone()), class);
            for (i, other) in all.into_iter().enumerate() {
                let is = bases.contains(&i) && !std::ptr::eq(other, &raw const GRID_VIEW) || i == 4;
                assert_eq!(
                    [native.is_class(other), document.is_class(other), class.is(other)],
                    [is; 3],
                    "{class:?} {other:?}"
                );
            }
        }
    }

    struct Selective;

    impl Native for Selective {
        crate::filter_slots! {
            |self, _obj, slot, value| {
                filtered::A | filtered::C if value.truthy() => { return None; }
                filtered::B => { return Some(Value::Bool(false)); }
            }
        }
    }

    crate::class! { FILTERED "Filtered", mod filtered {
        state: |_| Rc::new(Selective);
        filters: Selective;
        props { A "a": Ty::Bool; B "b": Ty::Bool; C "c": Ty::Bool; D "d": Ty::Bool; }
    }}
    crate::class! { PASS "Pass": FILTERED, mod pass {} }
    crate::class! { UNRESTRICTED "Unrestricted": PASS, mod unrestricted {
        state: |_| Rc::new(Selective);
        props { E "e": Ty::Bool; }
    }}

    #[test]
    fn filter_bits_follow_states_and_keep_slots_with_guards() {
        let base = Rc::new(Type::native(&FILTERED, None));
        let pass = Rc::new(Type::native(&PASS, Some(base.clone())));
        let sub = Rc::new(Type::native(&UNRESTRICTED, Some(pass)));
        let doc = Type::derived(Atom::new("Doc"), Some(sub), &UNRESTRICTED);
        let engine = Engine::new(crate::engine::tests::Empty);
        let obj = Obj::new(&engine, base.clone(), None);
        for slot in 0..UNRESTRICTED.slot_count() + 2 {
            let handles = !matches!(Selective.filter(&obj, slot, Value::Bool(true)), Some(Value::Bool(true)));
            assert_eq!(base.filters(slot), u8::from(handles));
            assert_eq!(doc.filters(slot), 2 | u8::from(handles));
        }
        for slot in [filtered::A, filtered::B, filtered::C, filtered::D] {
            obj.set(slot, true);
            assert_eq!(obj.flag(slot), slot == filtered::D);
        }
        assert_eq!(&*filter_masks(&[&FILTERED; 9], 5), &[u8::MAX]);
        obj.destroy();
        engine.shut_down();
    }

    #[test]
    fn change_signals_can_have_names_of_their_own() {
        let t = Type::derived(Atom::new("A"), Some(Rc::new(Type::native(&VIEW, None))), &VIEW);
        assert_eq!(t.handler_signal("onStateChanged"), Some(SigId::changed(view::READY)));
        assert_eq!(t.any_member(Atom::new("stateChanged")), Some(Member::Changed(view::READY)));
        assert_eq!(t.signal_named("otherModeChanged"), None);
    }
    #[test]
    fn property_and_signal_can_share_a_name() {
        let t = Type::native(&VIEW, None);
        assert_eq!(t.slot(Atom::new("ready")), Some(view::READY));
        assert_eq!(t.handler_signal("onReady"), Some(view::DONE));
        assert_eq!(t.handler_signal("onStateChanged"), Some(SigId::changed(view::READY)));
        assert_eq!(t.handler_signal("onReadyChanged"), Some(SigId::changed(view::READY)));
    }

    crate::class! { CHILD "Child": VIEW, mod child {
        props { EXTRA "extra": Ty::Bool; }
    }}

    #[test]
    fn native_subclasses_share_unextended_member_tables() {
        let base = Rc::new(Type::native(&VIEW, None));
        let child = Type::native(&CHILD, Some(base.clone()));
        assert!(std::ptr::eq(&child.signals[0], &base.signals[0]));
        assert_eq!(child.slot(Atom::new("ready")), Some(view::READY));
        assert_eq!(child.slot(Atom::new("extra")), Some(child::EXTRA));
        assert_eq!(base.props.len() + 1, child.props.len());
        assert_eq!(base.slot(Atom::new("extra")), None);
    }

    #[test]
    fn derived_tables_share_the_base_until_an_inherited_declaration_changes() {
        let base = Rc::new(Type::native(&VIEW, None));
        let mut a = Type::derived(Atom::new("A"), Some(base.clone()), &VIEW);
        let extra = Atom::new("extra");
        let s = a.add_prop(PropInfo { name: extra, ty: PropTy::Native(Ty::Int), default: &Def::Declared, flags: 0 });
        a.add_enum(Atom::new("Numbers"), [(extra, 42)]);
        let a = Rc::new(a);
        let mut b = Type::derived(Atom::new("B"), Some(a.clone()), &VIEW);
        assert!(std::ptr::eq(&b.props[0], &base.props[0]));
        assert!(std::ptr::eq(&b.props[s], &a.props[s]));
        assert!(std::ptr::eq(&b.signals[0], &base.signals[0]));
        assert!(std::ptr::eq(b.shared_default(s).unwrap(), a.shared_default(s).unwrap()));
        assert_eq!(b.enum_values.get(&extra), Some(&42));
        assert!(base.enum_values.is_empty());
        let s2 = b.add_prop(PropInfo { name: extra, ty: PropTy::Native(Ty::Bool), default: &Def::Declared, flags: 0 });
        assert_eq!(b.slot(extra), Some(s2));
        assert_eq!(a.slot(extra), Some(s));
        assert!(b.shadowed.contains(&extra));
        b.props[s].flags |= flag::REQUIRED;
        assert_eq!(a.read_flags(s), 0);
        assert_eq!(b.read_flags(s), flag::REQUIRED);
        assert_eq!(b.read_flags(s2), 0);
        assert_eq!(b.read_flags(0), base.read_flags(0));
        assert!(!a.props[s].has(flag::REQUIRED));
        assert!(b.props[s].has(flag::REQUIRED));
        assert!(std::ptr::eq(&b.props[0], &base.props[0]));
        assert_eq!(
            b.props.iter().map(|p| p.name).collect::<Vec<_>>(),
            [Atom::new("ready"), Atom::new("objectName"), extra, extra]
        );
    }
}
