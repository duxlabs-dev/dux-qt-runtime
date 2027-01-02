//! Values as properties hold them.

use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

use dux_scene::{Color, FontSpec, Point, Rect, Size};

use crate::atom::Atom;
use crate::js::JsRef;
use crate::link::Doc;
use crate::object::{Obj, WeakObj};
use crate::types::{EnumValues, Type};

#[derive(Clone, Default)]
// With a tag of a word a value is written in the pieces that it is read in again right after: a shorter one costs a wait.
#[repr(u64)]
pub enum Value {
    #[default]
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(Rc<str>),
    Url(Rc<str>),
    Color(Color),
    Point(Point),
    Size(Size),
    /// Of whole numbers, as Qt has for pixels: `QPoint` and `QSize`.
    IntPoint(Point),
    IntSize(Size),
    /// Apart, as the only value of more than two words: there are many more places for a value than rectangles.
    Rect(Rc<Rect>),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    /// Scalar first, as `Qt.quaternion`.
    Quat([f32; 4]),
    /// Row major, as `Qt.matrix4x4`.
    Matrix(Rc<[f32; 16]>),
    Font(Rc<crate::Font>),
    /// Milliseconds since the epoch, UTC. NaN for an invalid date.
    Date(f64),
    Easing(Rc<Easing>),
    Object(Obj),
    /// A numbered line of an object: `item.left`, for anchors.
    Edge(WeakObj, u8),
    List(ObjList),
    /// A native sequence, such as `list<string>` or a `QStringList`. JavaScript gets a copy.
    Array(Rc<Vec<Value>>),
    /// A type name or an import's alias, as an expression: `Text` in `Text.AlignRight`.
    Type(Rc<TypeValue>),
    /// Anything that lives in the JS heap: plain objects, arrays, functions.
    Js(JsRef),
    /// A colour, a list or the like that compiled code got from a property and keeps. Only there: whatever takes a
    /// value from it takes [`Value::settled`].
    Live(Rc<crate::js::Boxed>),
}

// An object has a place for the value of each property, set or not.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Value>() == 24);

pub enum TypeValue {
    /// With the object whose attached properties the name reaches.
    Type {
        ty: Rc<Type>,
        on: WeakObj,
    },
    Namespace {
        doc: Doc,
        alias: Atom,
        on: WeakObj,
    },
    /// `Text.HAlignment`, which says nothing of its names but gives the value of each.
    Enum {
        ty: Rc<Type>,
        name: Atom,
    },
}

impl TypeValue {
    /// A type with attached properties stands for those of its object.
    fn same(&self, o: &Self) -> bool {
        match (self, o) {
            (Self::Type { ty: a, on: x }, Self::Type { ty: b, on: y }) => {
                Rc::ptr_eq(a, b) && (a.class.attached.is_none() || x.upgrade() == y.upgrade())
            }
            (Self::Namespace { doc: x, alias: a, .. }, Self::Namespace { doc: y, alias: b, .. }) => a == b && x == y,
            _ => false,
        }
    }

    /// The attached properties the type has for the object the code belongs to.
    pub(crate) fn attached(&self) -> Option<Obj> {
        let Self::Type { ty, on } = self else { return None };
        Some(on.upgrade()?.attached(ty.class.attached?))
    }

    /// `Text.AlignRight`, `Layout.fillWidth` for the object the code belongs to, `Q.Item`.
    pub fn get(&self, name: Atom) -> Option<Value> {
        match self {
            Self::Type { ty, .. } => {
                if let Some(n) = ty.enums_by_name().enum_values.get(&name) {
                    return Some(Value::from(*n));
                }
                if ty.enums_by_name().enums.contains_key(&name) {
                    return Some(Value::Type(Rc::new(Self::Enum { ty: ty.clone(), name })));
                }
                let a = self.attached()?;
                a.member(name)
                    .or_else(|| a.ty().any_member(name))
                    .and_then(|m| crate::context::member_value(&a, m).ok())
            }
            Self::Namespace { doc, alias, on } => {
                let loc = doc.find_type(Some(*alias), name)?;
                let ty = doc.resolve(loc).ok()?;
                if ty.singleton {
                    // Code that outlives its object still finds it.
                    return doc.engine().ok()?.singleton(&ty).ok().map(Value::Object);
                }
                Some(Value::Type(Rc::new(Self::Type { ty, on: on.clone() })))
            }
            Self::Enum { .. } => self.enum_values()?.get(name).map(Value::from),
        }
    }

    pub fn enum_values(&self) -> Option<&EnumValues> {
        let Self::Enum { ty, name } = self else { return None };
        ty.enums_by_name().enums.get(name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Easing {
    /// `Easing.Type` by number.
    pub kind: u32,
    pub amplitude: f64,
    pub overshoot: f64,
    pub period: f64,
    /// Six numbers a segment, as `bezierCurve`.
    pub bezier: Vec<f64>,
}

impl Default for Easing {
    fn default() -> Self {
        Self { kind: 0, amplitude: 1.0, overshoot: 1.70158, period: 0.3, bezier: Vec::new() }
    }
}

impl Value {
    pub fn rect(r: Rect) -> Self {
        Self::Rect(Rc::new(r))
    }

    pub fn str(s: impl AsRef<str>) -> Self {
        Self::String(Rc::from(s.as_ref()))
    }

    pub fn object(o: Option<Obj>) -> Self {
        o.map_or(Self::Null, Self::Object)
    }

    /// What a property or a native method gets of it.
    #[inline]
    pub(crate) fn settled(self) -> Self {
        if let Self::Live(b) = &self { b.now() } else { self }
    }

    /// What a typed function gets of it, or gives. It copies all but lists.
    pub(crate) fn passed(self) -> Self {
        match &self {
            Self::Live(b) if b.list_of().is_none() => b.now(),
            _ => self,
        }
    }

    pub fn is_nullish(&self) -> bool {
        matches!(self, Self::Undefined | Self::Null)
    }

    /// JavaScript's `ToBoolean`.
    pub fn truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null => false,
            Self::Bool(b) => *b,
            Self::Number(n) => *n != 0.0 && !n.is_nan(),
            Self::String(s) => !s.is_empty(),
            Self::Object(o) => !o.is_destroyed(),
            _ => true,
        }
    }

    /// JavaScript's `ToNumber`, for the values that have one without running code.
    pub fn number(&self) -> f64 {
        match self {
            Self::Null => 0.0,
            Self::Bool(b) => f64::from(u8::from(*b)),
            Self::Number(n) | Self::Date(n) => *n,
            Self::String(s) | Self::Url(s) => string_to_number(s),
            // By its text, as JavaScript has it.
            Self::Array(a) => match &a[..] {
                [] => 0.0,
                [Self::Bool(_) | Self::Date(_)] => f64::NAN,
                [one] if !one.is_nullish() => one.number(),
                [_] => 0.0,
                _ => f64::NAN,
            },
            Self::Live(b) => b.now().number(),
            _ => f64::NAN,
        }
    }

    pub fn as_number(&self) -> Option<f64> {
        if let Self::Number(n) = self { Some(*n) } else { None }
    }

    pub fn as_object(&self) -> Option<Obj> {
        if let Self::Object(o) = self
            && !o.is_destroyed()
        {
            Some(o.clone())
        } else {
            None
        }
    }

    pub fn as_str(&self) -> Option<&Rc<str>> {
        match self {
            Self::String(s) | Self::Url(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_color(&self) -> Option<Color> {
        match self {
            Self::Color(c) => Some(*c),
            Self::String(s) => crate::color::parse(s),
            _ => None,
        }
    }

    pub fn as_font(&self) -> Option<Rc<FontSpec>> {
        if let Self::Font(f) = self { Some(f.spec.clone()) } else { None }
    }

    /// The text JavaScript's string conversion gives, for everything but JS objects.
    pub fn text(&self) -> Rc<str> {
        match self {
            Self::String(s) => s.clone(),
            Self::Url(s) => match crate::url_text::shown(s) {
                Cow::Borrowed(whole) if whole.len() == s.len() => s.clone(),
                text => Rc::from(text),
            },
            other => Rc::from(other.to_string()),
        }
    }

    /// Whether a property holding `self` counts as unchanged by a write of `o`.
    pub fn same(&self, o: &Self) -> bool {
        match (self, o) {
            (Self::Undefined, Self::Undefined) | (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            // As in Qt, a NaN is always news.
            (Self::Number(a), Self::Number(b)) => a == b,
            (Self::Date(a), Self::Date(b)) => a == b || (a.is_nan() && b.is_nan()),
            (Self::String(a), Self::String(b)) => Rc::ptr_eq(a, b) || a == b,
            // `a b.png` and `a%20b.png` are one.
            (Self::Url(a), Self::Url(b)) => {
                Rc::ptr_eq(a, b) || a == b || {
                    let shown = crate::url_text::shown(a);
                    !shown.is_empty() && shown == crate::url_text::shown(b)
                }
            }
            (Self::Color(a), Self::Color(b)) => a == b,
            (Self::Point(a) | Self::IntPoint(a), Self::Point(b) | Self::IntPoint(b)) => {
                near(a.x, b.x) && near(a.y, b.y)
            }
            (Self::Size(a) | Self::IntSize(a), Self::Size(b) | Self::IntSize(b)) => near(a.w, b.w) && near(a.h, b.h),
            (Self::Rect(a), Self::Rect(b)) => near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h),
            (Self::Vec2(a), Self::Vec2(b)) => a == b,
            (Self::Vec3(a), Self::Vec3(b)) => a == b,
            (Self::Vec4(a), Self::Vec4(b)) | (Self::Quat(a), Self::Quat(b)) => a == b,
            (Self::Matrix(a), Self::Matrix(b)) => a == b,
            (Self::Font(a), Self::Font(b)) => Rc::ptr_eq(a, b) || a == b,
            (Self::Easing(a), Self::Easing(b)) => a == b,
            (Self::Object(a), Self::Object(b)) => a == b,
            (Self::Edge(a, x), Self::Edge(b, y)) => x == y && a.same(b),
            (Self::List(a), Self::List(b)) => a.same(b),
            (Self::Array(a), Self::Array(b)) => {
                Rc::ptr_eq(a, b) || (a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.same(y)))
            }
            (Self::Js(a), Self::Js(b)) => a == b,
            (Self::Live(a), b) => a.now().same(b),
            (a, Self::Live(b)) => a.same(&b.now()),
            (Self::Type(a), Self::Type(b)) => a.same(b),
            _ => false,
        }
    }
}

/// How Qt compares the numbers of a point, size or rectangle: an infinite one equals only its opposite.
fn near(a: f64, b: f64) -> bool {
    let far = (a - b).abs();
    if a == 0.0 || b == 0.0 { far <= 1e-12 } else { far * 1e12 <= a.abs().min(b.abs()) }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reals = |f: &mut fmt::Formatter<'_>, name: &str, v: &[f64]| {
            write!(f, "{name}(")?;
            for (i, n) in v.iter().enumerate() {
                write!(f, "{}{}", if i > 0 { ", " } else { "" }, crate::strings::six_digits(*n))?;
            }
            f.write_str(")")
        };
        let list = |f: &mut fmt::Formatter<'_>, name: &str, v: &[f32]| {
            reals(f, name, &v.iter().map(|n| f64::from(*n)).collect::<Vec<_>>())
        };
        match self {
            Self::Live(b) => write!(f, "{}", b.now()),
            Self::Undefined => f.write_str("undefined"),
            Self::Null => f.write_str("null"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Number(n) => f.write_str(&number_to_string(*n)),
            Self::String(s) => f.write_str(s),
            Self::Url(s) => f.write_str(&crate::url_text::shown(s)),
            Self::Color(c) => f.write_str(&crate::color::name(*c)),
            Self::Point(p) => reals(f, "QPointF", &[p.x, p.y]),
            Self::Size(s) => reals(f, "QSizeF", &[s.w, s.h]),
            Self::IntPoint(p) => write!(f, "QPoint({}, {})", p.x, p.y),
            Self::IntSize(s) => write!(f, "QSize({}, {})", s.w, s.h),
            Self::Rect(r) => reals(f, "QRectF", &[r.x, r.y, r.w, r.h]),
            Self::Vec2(v) => list(f, "QVector2D", v),
            Self::Vec3(v) => list(f, "QVector3D", v),
            Self::Vec4(v) => list(f, "QVector4D", v),
            Self::Quat(v) => list(f, "QQuaternion", v),
            Self::Matrix(m) => list(f, "QMatrix4x4", &**m),
            Self::Font(font) => f.write_str(&crate::font_string::display(font)),
            Self::Date(ms) => write!(f, "{}", number_to_string(*ms)),
            Self::Easing(e) => f.write_str(&crate::font_string::easing(e)),
            Self::Edge(..) => f.write_str("QQuickAnchorLine()"),
            Self::Object(o) => write!(f, "{o}"),
            Self::List(_) => f.write_str("[object Object]"),
            Self::Array(a) => {
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        f.write_str(",")?;
                    }
                    if !v.is_nullish() {
                        write!(f, "{v}")?;
                    }
                }
                Ok(())
            }
            Self::Type(t) => match &**t {
                TypeValue::Type { ty, on } => match (ty.class.attached, on.upgrade()) {
                    (Some(class), Some(on)) => write!(f, "{}", Value::Object(on.attached(class))),
                    (None, Some(on)) if ty.object.is_none() => f.write_str(&on.engine().qualified(ty.class)),
                    _ => write!(f, "{}", ty.name),
                },
                TypeValue::Namespace { .. } => f.write_str("Unknown Type"),
                TypeValue::Enum { .. } => f.write_str("[object Object]"),
            },
            Self::Js(_) => f.write_str("[object Object]"),
        }
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(s) => write!(f, "{s:?}"),
            Self::Url(s) => write!(f, "url({s:?})"),
            other => write!(f, "{other}"),
        }
    }
}

macro_rules! from {
    ($($t:ty => |$v:ident| $e:expr),* $(,)?) => {
        $(impl From<$t> for Value { fn from($v: $t) -> Self { $e } })*
    };
}

from! {
    bool => |v| Self::Bool(v),
    f64 => |v| Self::Number(v),
    f32 => |v| Self::Number(f64::from(v)),
    i32 => |v| Self::Number(f64::from(v)),
    u32 => |v| Self::Number(f64::from(v)),
    i64 => |v| Self::Number(v as f64),
    u64 => |v| Self::Number(v as f64),
    usize => |v| Self::Number(v as f64),
    &str => |v| Self::str(v),
    String => |v| Self::String(Rc::from(v)),
    Rc<str> => |v| Self::String(v),
    Color => |v| Self::Color(v),
    Point => |v| Self::Point(v),
    Size => |v| Self::Size(v),
    Rect => |v| Self::rect(v),
    Obj => |v| Self::Object(v),
    Option<Obj> => |v| Self::object(v),
    FontSpec => |v| Self::Font(Rc::new(v.into())),
    Vec<Self> => |v| Self::Array(Rc::new(v)),
}

impl Value {
    /// A size, whichever numbers it has.
    pub fn as_size(&self) -> Option<Size> {
        if let Self::Size(s) | Self::IntSize(s) = self { Some(*s) } else { None }
    }
}

/// JavaScript's `Number::toString` in base ten.
pub fn number_to_string(n: f64) -> String {
    ryu_js::Buffer::new().format(n).to_owned()
}

/// JavaScript's `StringToNumber`.
pub fn string_to_number(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = t.strip_prefix(prefix) {
            return if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
                f64::NAN
            } else {
                digits.chars().fold(0.0, |n, c| n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0)))
            };
        }
    }
    match t {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ if t.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-')) => {
            t.parse().unwrap_or(f64::NAN)
        }
        _ => f64::NAN,
    }
}

/// The live contents of a list property.
#[derive(Clone)]
pub struct ObjList(Rc<ListInner>, Read);

/// Which read of a property gave a list, and the turn a `var` took it in.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Read(u32, u32);

struct ComponentEntry {
    at: usize,
    ctx: crate::context::Ctx,
    id: Option<u32>,
    body: u32,
    object: u32,
}

#[derive(Clone)]
pub(crate) struct WeakList(std::rc::Weak<ListInner>);
impl WeakList {
    pub fn materialize(&self) {
        if let Some(list) = self.0.upgrade() {
            ObjList(list, Read::default()).materialize();
        }
    }
}

/// A list that a class shows of what its owner has. As in Qt one that a script holds shows what is there by now.
pub struct Late {
    /// `None` if all must be looked through for it, and for an item those before it.
    pub count: Option<fn(&Obj) -> usize>,
    pub at: fn(&Obj, usize) -> Option<Obj>,
    pub ready: Option<Ready>,
    pub all: fn(&Obj) -> Vec<Obj>,
}

/// The same answers where no code has to run for them, else `None`.
pub struct Ready {
    pub count: fn(&Obj) -> Option<usize>,
    pub last: fn(&Obj) -> Option<Option<Obj>>,
}

/// An [`ObjList::kept`] that stays right.
const ALWAYS: u64 = u64::MAX;
thread_local!(static TURN: std::cell::Cell<u64> = const { std::cell::Cell::new(1) });
/// Another turn: a [`Late`] list may have others by now than the ones it keeps. Each change of a list is one, and a
/// class tells of what else decides what is in its own.
pub fn lists_changed() {
    TURN.set(TURN.get() + 1)
}

/// What a list doesn't hold yet.
type Pending = smallvec::SmallVec<[ComponentEntry; 1]>;

struct ListInner {
    pending: std::cell::Cell<Option<Box<Pending>>>,
    /// Who knows all of it, as long as it holds nothing itself.
    late: std::cell::Cell<Option<&'static Late>>,
    /// See [`ObjList::read_again`].
    reads: std::cell::Cell<u32>,
    owner: WeakObj,
    slot: u32,
    /// Code wrote an item into it, and may have put it there twice.
    repeats: std::cell::Cell<bool>,
    /// Nothing may have changed since someone looked through it, see [`ObjList::look`].
    seen: std::cell::Cell<bool>,
    /// The turn until which `items` are all that is in it. A loop over a late list looks for them once.
    kept: std::cell::Cell<u64>,
    items: RefCell<Items>,
}

/// Where one that fits is, looked for from both ends. Repeaters add rows at the end, and let go of them from there or
/// from the start.
#[inline]
pub(crate) fn position_from_ends<T>(all: &[T], fits: impl Fn(&T) -> bool) -> Option<usize> {
    let (mut start, mut end) = (0, all.len());
    while start < end {
        end -= 1;
        if fits(&all[end]) {
            return Some(end);
        }
        if fits(&all[start]) {
            return Some(start);
        }
        start += 1;
    }
    None
}

/// Most lists of a row's objects have one or two.
pub type Items = smallvec::SmallVec<[Obj; 2]>;

impl ObjList {
    pub fn new(owner: &Obj, slot: usize) -> Self {
        let inner = ListInner {
            pending: Default::default(),
            late: Default::default(),
            reads: Default::default(),
            owner: owner.downgrade(),
            slot: slot as u32,
            repeats: Default::default(),
            seen: Default::default(),
            kept: std::cell::Cell::new(ALWAYS),
            items: RefCell::default(),
        };
        Self(Rc::new(inner), Read::default())
    }

    /// A list of its own, for results of native methods.
    pub fn detached(items: Vec<Obj>) -> Self {
        let inner = ListInner {
            pending: Default::default(),
            late: Default::default(),
            reads: Default::default(),
            owner: WeakObj::default(),
            slot: 0,
            repeats: Default::default(),
            seen: Default::default(),
            kept: std::cell::Cell::new(ALWAYS),
            items: RefCell::new(items.into()),
        };
        Self(Rc::new(inner), Read::default())
    }

    /// What a list property holds that a class puts together when it is read. Scripts change it through its [`Ends`].
    ///
    /// [`Ends`]: crate::types::Ends
    pub fn copied(owner: &Obj, slot: usize, items: Vec<Obj>) -> Self {
        let l = Self::new(owner, slot);
        l.edit(|all| *all = items.into());
        l
    }

    /// What `late` says at any time. Nothing is copied for who only adds to it or asks how many there are.
    pub fn late(owner: &Obj, slot: usize, late: &'static Late) -> Self {
        let l = Self::new(owner, slot);
        l.0.late.set(Some(late));
        l.0.kept.set(0);
        l
    }

    /// Whether all that is in it is in `items`.
    #[inline]
    fn is_kept(&self) -> bool {
        let kept = self.0.kept.get();
        kept == ALWAYS || kept == TURN.get()
    }

    /// Whether it shows what its owner has.
    pub(crate) fn is_of_owner(&self) -> bool {
        self.0.kept.get() != ALWAYS && self.fill().is_some()
    }

    /// Whether it shows what this one has.
    pub(crate) fn is_shown_by(&self, o: &Obj) -> bool {
        self.0.late.get().is_some() && self.0.owner.is(o)
    }

    /// Whether a look at it may run code.
    pub(crate) fn is_late(&self) -> bool {
        !self.is_kept() && self.fill().is_some()
    }

    fn now<R>(&self, late: impl FnOnce(&'static Late, &Obj) -> R) -> Option<Option<R>> {
        if self.is_kept() {
            return None;
        }
        let what = self.fill()?;
        Some(self.owner().map(|o| o.engine().untracked(|| late(what, &o))))
    }

    fn late_at(&self, late: &'static Late, o: &Obj, i: usize) -> Option<Obj> {
        // Who asks for the second one goes through them all.
        if i == 0 || i > 1 && late.count.is_some() {
            return (late.at)(o, i);
        }
        self.keep(late, o);
        self.0.items.borrow().get(i).cloned()
    }

    fn keep(&self, late: &Late, o: &Obj) -> usize {
        let turn = TURN.get();
        let all = (late.all)(o);
        let count = all.len();
        self.0.items.replace(all.into());
        self.0.kept.set(turn);
        count
    }

    pub fn owner(&self) -> Option<Obj> {
        self.0.owner.upgrade()
    }

    pub fn slot(&self) -> usize {
        self.0.slot as usize
    }

    pub(crate) fn reserve_component(&self, ctx: &crate::context::Ctx, id: Option<u32>, body: u32, object: u32) {
        let mut entries = self.0.pending.take().unwrap_or_default();
        let at = self.0.items.borrow().len() + entries.len();
        entries.push(ComponentEntry { at, ctx: ctx.clone(), id, body, object });
        self.0.pending.set(Some(entries));
        self.0.kept.set(0);
        if let Some(i) = id {
            ctx.reserve_id(i, WeakList(Rc::downgrade(&self.0)));
        }
    }

    // Id lookup and list inspection share the same identities. Preserve the
    // positions between resources that did need eager construction.
    fn materialize(&self) {
        let Some(late) = self.fill() else { return };
        // Somebody changes it, and has a list of its own from now on.
        self.0.late.set(None);
        self.0.kept.set(ALWAYS);
        if let Some(owner) = self.owner() {
            let all = owner.engine().untracked(|| (late.all)(&owner));
            self.0.items.replace(all.into());
        }
    }

    /// Gives what a late list has still to ask.
    fn fill(&self) -> Option<&'static Late> {
        if self.0.kept.get() == ALWAYS {
            return None;
        }
        if let Some(late) = self.0.late.get() {
            return Some(late);
        }
        let entries = self.0.pending.take()?;
        self.0.seen.set(false);
        self.0.kept.set(ALWAYS);
        let owner = self.owner()?;
        for r in *entries {
            let recipe = crate::Recipe::Object { doc: r.ctx.doc().clone(), object: r.body, ctx: r.ctx.clone() };
            let o = crate::builtin::component_in(owner.engine(), recipe, Some(&owner), Some(&r.ctx));
            o.set_written(r.object);
            if let Some(id) = r.id {
                r.ctx.set_id(id, &o);
            }
            self.0.items.borrow_mut().insert(r.at, o);
        }
        None
    }

    /// Append without inspecting earlier entries.
    pub fn push(&self, obj: Obj) {
        self.0.seen.set(false);
        lists_changed();
        self.0.items.borrow_mut().push(obj);
    }

    pub fn len(&self) -> usize {
        if let Some(count) = self.now(|late, o| late.count.map_or_else(|| self.keep(late, o), |count| count(o))) {
            return count.unwrap_or(0);
        }
        self.0.items.borrow().len()
    }

    /// Whether it holds all that is in it.
    pub(crate) fn is_settled(&self) -> bool {
        self.0.kept.get() == ALWAYS
    }

    /// How many there are where no code has to run for it.
    pub(crate) fn ready_len(&self) -> Option<usize> {
        if self.is_kept() { Some(self.0.items.borrow().len()) } else { (self.ready()?.count)(&self.owner()?) }
    }

    /// The same for the last one.
    pub(crate) fn ready_last(&self) -> Option<Option<Obj>> {
        if self.is_kept() { Some(self.0.items.borrow().last().cloned()) } else { (self.ready()?.last)(&self.owner()?) }
    }

    fn ready(&self) -> Option<&'static Ready> {
        self.0.late.get()?.ready.as_ref()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, i: usize) -> Option<Obj> {
        if let Some(found) = self.now(|late, o| self.late_at(late, o, i)) {
            return found.flatten();
        }
        self.0.items.borrow().get(i).cloned()
    }

    pub fn to_vec(&self) -> Vec<Obj> {
        if let Some(all) = self.now(|late, o| (late.all)(o)) {
            return all.unwrap_or_default();
        }
        self.0.items.borrow().to_vec()
    }

    /// Changes the contents without telling anyone: callers follow with [`Obj::list_changed`].
    pub fn edit<R>(&self, f: impl FnOnce(&mut Items) -> R) -> R {
        self.materialize();
        self.0.seen.set(false);
        lists_changed();
        f(&mut self.0.items.borrow_mut())
    }

    pub fn view<R>(&self, f: impl FnOnce(&[Obj]) -> R) -> R {
        if self.is_late() { f(&self.to_vec()) } else { f(&self.0.items.borrow()) }
    }

    /// The same for the one that keeps what it saw: nothing when it can't have changed since.
    pub fn look<R>(&self, f: impl FnOnce(&[Obj]) -> R) -> Option<R> {
        self.materialize();
        (!self.0.seen.replace(true)).then(|| f(&self.0.items.borrow()))
    }

    /// Takes an item out. Tells nobody, as [`Self::edit`]. `false` when it wasn't in it.
    pub fn remove(&self, o: &Obj) -> bool {
        self.edit(|all| self.take(all, o))
    }

    /// Puts an item right before or after another. It goes last when that one isn't here. Tells nobody either.
    pub fn place(&self, o: &Obj, sibling: &Obj, after: bool) {
        self.edit(|all| {
            self.take(all, o);
            let at = position_from_ends(all, |x| x == sibling).map_or(all.len(), |i| i + usize::from(after));
            all.insert(at, o.clone());
        });
    }

    #[inline]
    fn take(&self, all: &mut Items, o: &Obj) -> bool {
        let before = all.len();
        if self.0.repeats.get() {
            all.retain(|x| x != o);
        } else if let Some(at) = position_from_ends(all, |x| x == o) {
            all.remove(at);
        }
        all.len() < before
    }

    pub(crate) fn may_repeat(&self) {
        self.0.repeats.set(true);
    }

    pub fn same(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }

    /// The same list for another reader of its property. In Qt that gets a list of its own.
    pub(crate) fn read_again(&self) -> Self {
        let reads = &self.0.reads;
        reads.set(reads.get().wrapping_add(1));
        Self(self.0.clone(), Read(reads.get(), 0))
    }

    /// A `var` takes it. What it took before is another list once one changed: reads in a row may have given the same.
    pub(crate) fn taken(&mut self) {
        self.1.1 = TURN.get() as u32;
    }

    /// Whether both came from one read, and nothing changed since.
    pub(crate) fn is_same_read(&self, o: &Self) -> bool {
        self.same(o) && self.1 == o.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_as_in_javascript() {
        for (n, s) in [
            (0.1, "0.1"),
            (-1.5, "-1.5"),
            (1e21, "1e+21"),
            (123456789012345680000.0, "123456789012345680000"),
            (1.0 / 3.0, "0.3333333333333333"),
            (1e-7, "1e-7"),
            (0.000001, "0.000001"),
            (1.5e-9, "1.5e-9"),
            (5e-324, "5e-324"),
            (-0.0, "0"),
            (1e15, "1000000000000000"),
        ] {
            assert_eq!(number_to_string(n), s);
        }
    }

    #[test]
    fn strings_read_as_in_javascript() {
        for (s, n) in [("", 0.0), (" 12 ", 12.0), ("0x1F", 31.0), ("1e3", 1000.0), (".5", 0.5), ("5.", 5.0)] {
            assert_eq!(string_to_number(s), n, "{s:?}");
        }
        for s in ["1px", "0x", "inf", "nan", "--1", "0b12", "1 2"] {
            assert!(string_to_number(s).is_nan(), "{s:?}");
        }
    }
}
