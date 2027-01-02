//! Units as bytes: small numbers in few of them, and each string once. For the cache of the same build only, so there
//! are no versions in it. [`crate::block`] says how the records are put together.

use std::fmt;
use std::ops::Deref;
use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::unit::*;

#[derive(Default)]
pub(crate) struct Writer {
    pub out: Vec<u8>,
    pub strings: Vec<Name>,
    index: FxHashMap<Name, u32>,
}

/// The strings of a unit, by number.
#[derive(Clone, Copy, Default)]
pub(crate) struct Strings<'a> {
    /// Where each ends in the text, four bytes for one.
    pub ends: &'a [u8],
    pub text: &'a [u8],
}

impl<'a> Strings<'a> {
    fn bytes(&self, at: u32) -> Option<&'a [u8]> {
        let start = if at == 0 { 0 } else { word(self.ends, at as usize - 1)? };
        let end = word(self.ends, at as usize)?;
        self.text.get(start as usize..end as usize)
    }

    pub fn get(&self, at: u32) -> Option<&'a str> {
        std::str::from_utf8(self.bytes(at)?).ok()
    }

    pub fn word(&self, number: u32) -> Option<Word<'a>> {
        self.bytes(number).map(|bytes| Word { bytes, number })
    }
}

/// A string of a unit with its number there, under which its reader can keep what it made of it. The bytes are checked
/// to be text only when they are read as one.
#[derive(Clone, Copy)]
pub struct Word<'a> {
    bytes: &'a [u8],
    number: u32,
}

/// The empty text, which is no string of a unit and has no number of one.
impl Default for Word<'_> {
    fn default() -> Self {
        Self { bytes: &[], number: u32::MAX }
    }
}

impl<'a> Word<'a> {
    /// The same for the same text, and less than [`crate::Unit::string_count`] for what was read from the unit.
    pub fn number(self) -> u32 {
        self.number
    }

    pub fn text(self) -> &'a str {
        std::str::from_utf8(self.bytes).unwrap_or_default()
    }

    pub fn as_bytes(self) -> &'a [u8] {
        self.bytes
    }

    pub fn is_empty(self) -> bool {
        self.bytes.is_empty()
    }
}

impl Deref for Word<'_> {
    type Target = str;

    fn deref(&self) -> &str {
        self.text()
    }
}

impl PartialEq for Word<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl fmt::Display for Word<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text().fmt(f)
    }
}

impl fmt::Debug for Word<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.text().fmt(f)
    }
}

/// The number at a position of a table.
pub(crate) fn word(table: &[u8], at: usize) -> Option<u32> {
    let from = at.checked_mul(4)?;
    Some(u32::from_le_bytes(table.get(from..from.checked_add(4)?)?.try_into().ok()?))
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Reader<'a> {
    pub data: &'a [u8],
    pub strings: Strings<'a>,
}

/// A program refers to the function's free names by position. Even expressions
/// on different properties often have the same program. Use the cache encoding
/// as the key so that double literals compare by bits, including signed zeros.
#[derive(Default)]
pub(crate) struct Programs {
    key: Writer,
    table: FxHashMap<Vec<u8>, Arc<Native>>,
}

impl Programs {
    pub(crate) fn intern(&mut self, mut n: Native) -> Arc<Native> {
        self.key.out.clear();
        n.write(&mut self.key);
        if let Some(shared) = self.table.get(&self.key.out) {
            return shared.clone();
        }
        n.ops.shrink_to_fit();
        n.names.shrink_to_fit();
        n.strings.shrink_to_fit();
        let shared = Arc::new(n);
        self.table.insert(self.key.out.clone(), shared.clone());
        shared
    }
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.data.split_at_checked(count)?;
        self.data = rest;
        Some(taken)
    }
}

pub(crate) trait Write {
    fn write(&self, w: &mut Writer);
}

/// None when the bytes are no such thing.
pub(crate) trait Read<'a>: Sized {
    fn read(r: &mut Reader<'a>) -> Option<Self>;
}

impl Write for u8 {
    fn write(&self, w: &mut Writer) {
        w.out.push(*self);
    }
}

impl Read<'_> for u8 {
    fn read(r: &mut Reader) -> Option<u8> {
        let (&first, rest) = r.data.split_first()?;
        r.data = rest;
        Some(first)
    }
}

impl Write for bool {
    fn write(&self, w: &mut Writer) {
        w.out.push(*self as u8);
    }
}

impl Read<'_> for bool {
    fn read(r: &mut Reader) -> Option<bool> {
        u8::read(r).map(|b| b != 0)
    }
}

/// Seven bits a byte, the lowest first. The top bit says that more follow.
impl Write for u32 {
    fn write(&self, w: &mut Writer) {
        let mut n = *self;
        while n >= 0x80 {
            w.out.push(n as u8 | 0x80);
            n >>= 7;
        }
        w.out.push(n as u8);
    }
}

impl Read<'_> for u32 {
    fn read(r: &mut Reader) -> Option<u32> {
        let mut n = 0;
        for shift in (0..32).step_by(7) {
            let byte = u8::read(r)?;
            n |= u32::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(n);
            }
        }
        None
    }
}

impl Write for i32 {
    fn write(&self, w: &mut Writer) {
        // Small negative numbers stay short.
        (((self << 1) ^ (self >> 31)) as u32).write(w);
    }
}

impl Read<'_> for i32 {
    fn read(r: &mut Reader) -> Option<i32> {
        u32::read(r).map(|n| (n >> 1) as i32 ^ -((n & 1) as i32))
    }
}

/// By its bits: -0 and NaN stay what they are.
impl Write for f64 {
    fn write(&self, w: &mut Writer) {
        w.out.extend_from_slice(&self.to_le_bytes());
    }
}

impl Read<'_> for f64 {
    fn read(r: &mut Reader) -> Option<f64> {
        Some(f64::from_le_bytes(r.take(8)?.try_into().ok()?))
    }
}

impl Writer {
    pub fn string(&mut self, s: &Name) -> u32 {
        *self.index.entry(s.clone()).or_insert_with(|| {
            self.strings.push(s.clone());
            self.strings.len() as u32 - 1
        })
    }
}

impl Write for Name {
    fn write(&self, w: &mut Writer) {
        w.string(self).write(w);
    }
}

impl<'a> Read<'a> for &'a str {
    fn read(r: &mut Reader<'a>) -> Option<Self> {
        let at = u32::read(r)?;
        r.strings.get(at)
    }
}

impl<'a> Read<'a> for Word<'a> {
    fn read(r: &mut Reader<'a>) -> Option<Self> {
        let number = u32::read(r)?;
        r.strings.word(number)
    }
}

impl Read<'_> for Name {
    fn read(r: &mut Reader) -> Option<Self> {
        <&str>::read(r).map(Name::from)
    }
}

impl<T: Write> Write for Box<T> {
    fn write(&self, w: &mut Writer) {
        (**self).write(w);
    }
}

impl<'a, T: Read<'a>> Read<'a> for Box<T> {
    fn read(r: &mut Reader<'a>) -> Option<Self> {
        T::read(r).map(Box::new)
    }
}

impl<T: Write> Write for [T] {
    fn write(&self, w: &mut Writer) {
        (self.len() as u32).write(w);
        self.iter().for_each(|one| one.write(w));
    }
}

impl<T: Write> Write for Box<[T]> {
    fn write(&self, w: &mut Writer) {
        (**self).write(w);
    }
}

impl<'a, T: Read<'a>> Read<'a> for Box<[T]> {
    fn read(r: &mut Reader<'a>) -> Option<Self> {
        Vec::read(r).map(Vec::into_boxed_slice)
    }
}

impl<T: Write> Write for Vec<T> {
    fn write(&self, w: &mut Writer) {
        (**self).write(w);
    }
}

impl<'a, T: Read<'a>> Read<'a> for Vec<T> {
    fn read(r: &mut Reader<'a>) -> Option<Vec<T>> {
        let count = u32::read(r)? as usize;
        // Everything takes a byte at least, so a wrong count can't reserve much.
        let mut all = Vec::with_capacity(count.min(r.data.len()));
        for _ in 0..count {
            all.push(T::read(r)?);
        }
        Some(all)
    }
}

impl<T: Write> Write for Option<T> {
    fn write(&self, w: &mut Writer) {
        self.is_some().write(w);
        if let Some(value) = self {
            value.write(w);
        }
    }
}

impl<'a, T: Read<'a>> Read<'a> for Option<T> {
    fn read(r: &mut Reader<'a>) -> Option<Option<T>> {
        if bool::read(r)? { T::read(r).map(Some) } else { Some(None) }
    }
}

impl<A: Write, B: Write> Write for (A, B) {
    fn write(&self, w: &mut Writer) {
        self.0.write(w);
        self.1.write(w);
    }
}

impl<'a, A: Read<'a>, B: Read<'a>> Read<'a> for (A, B) {
    fn read(r: &mut Reader<'a>) -> Option<(A, B)> {
        Some((A::read(r)?, B::read(r)?))
    }
}

/// Lists the fields of a struct. A field added to the struct and not here is an error of the compiler.
macro_rules! record {
    ($($ty:ident $(<$n:ident>)? { $($(#[$attr:meta])* $field:ident),* $(,)? })*) => {$(
        impl Write for $ty {
            fn write(&self, w: &mut Writer) {
                let $ty { $($(#[$attr])* $field),* } = self;
                $($(#[$attr])* $field.write(w);)*
            }
        }
        impl<'a $(, $n: Read<'a>)?> Read<'a> for $ty $(<$n>)? {
            #[inline]
            fn read(r: &mut Reader<'a>) -> Option<Self> {
                Some($ty { $($(#[$attr])* $field: Read::read(r)?),* })
            }
        }
    )*};
}

/// Lists the variants of an enum, with names for what they hold. Here too the compiler finds a missing one.
macro_rules! choice {
    ($($ty:ident $(<$n:ident>)? { $($variant:ident $(($($part:ident),*))? $({$($field:ident),*})?),* $(,)? })*) => {$(
        impl Write for $ty {
            fn write(&self, w: &mut Writer) {
                enum Tag { $($variant),* }
                match self {
                    $($ty::$variant $(($($part),*))? $({$($field),*})? => {
                        w.out.push(Tag::$variant as u8);
                        $($($part.write(w);)*)?
                        $($($field.write(w);)*)?
                    })*
                }
            }
        }
        impl<'a $(, $n: Read<'a>)?> Read<'a> for $ty $(<$n>)? {
            #[inline]
            fn read(r: &mut Reader<'a>) -> Option<Self> {
                enum Tag { $($variant),* }
                let tag = u8::read(r)?;
                $(if tag == Tag::$variant as u8 {
                    $($(let $part = Read::read(r)?;)*)?
                    $($(let $field = Read::read(r)?;)*)?
                    return Some($ty::$variant $(($($part),*))? $({$($field),*})?);
                })*
                None
            }
        }
    )*};
}

record! {
    Pos { line, column }
    Head<N> { url, singleton, pragmas, script, imports }
    Script<N> { library, members, uses_this, module }
    Module<N> { needs, stars }
    Import<N> { kind, version, alias, pos }
    Component<N> { name, root, outer, ids }
    TypeName<N> { qualifier, name }
    Place<N> { ty, component, id, end, pos }
    // Starts as `Place` does.
    Object<N> { ty, component, id, end, pos, properties, signals, methods, enums, bindings }
    Property<N> { name, ty, readonly, fixed, required, default, is_final, is_virtual, is_override, alias, pos }
    Signal<N> { name, params, pos }
    Binding<N> { name, pos, value }
    Translation<N> { context, text, comment, plural, id }
    Outline<N> {
        name, kind, params, returns, component, object, pos, #[cfg(feature = "profile-qml")] rejection, is_generator, uses_arguments, gives_function, gives_nothing,
    }
    Param<N> { name, ty }
    Native<N> { ops, names, strings }
}

choice! {
    ImportKind<N> { Module(name), Directory(path), Script(path) }
    PropertyType<N> { Alias, Inherited, Named(ty), List(ty) }
    Bound<N> {
        Bool(value), Number(value), String(value), Null, Undefined,
        Translation(text),
        Script(function), Handler(function), Object(object), List(values), Group(bindings), Id(id), On(object),
    }
    FunctionKind { Binding, Handler, HandlerFunction, Method, Script, Declared }
    Op {
        Number(n), Bool(b), String(s), Null, Undefined, Load(free), Get(name), GetOptional(name, to),
        Add, Sub, Mul, Div, Rem, Neg, Plus, Not, Lt, Le, Gt, Ge, Eq, Ne, StrictEq, StrictNe,
        Jump(to), Loop(to), Leave, JumpIfFalse(to), JumpIfFalsyKeep(to), JumpIfTruthyKeep(to), JumpIfNotNullishKeep(to),
        Math(f, count), As, Index, SkipNullish(to), Local(at), Bit(f), Call(name, count), CallFree(free, count), Set(name), SetFree(free), Counted(bound, end),
        Pop, Return, Array(count), Object(first, count), FindField(free, name), NewDate(free, count),
        SetLocal(at), Dup, TypeOf, Text, TypeOfFree(free), SetIndex, Throw, New(count), CallValue(count),
        Callee(name), CalleeFree(free), CallHeld(name, count), CallFreeHeld(free, count),
        Try(to), EndTry, RegExp(source, flags),
    }
    BitFn { And, Or, Xor, Shl, Shr, UShr }
    MathFn {
        Abs, Ceil, Floor, Round, Trunc, Sign, Sqrt, Pow, Min, Max, Sin, Cos, Tan, Atan, Atan2, Exp, Log, Hypot,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        fn check<T: for<'a> Read<'a> + Write + std::fmt::Debug>(values: &[T], bits: impl Fn(&T) -> u64) {
            let mut w = Writer::default();
            values.iter().for_each(|v| v.write(&mut w));
            let mut r = Reader { data: &w.out, ..Reader::default() };
            for value in values {
                assert_eq!(T::read(&mut r).map(|v| bits(&v)), Some(bits(value)), "{value:?}");
            }
            assert!(r.data.is_empty());
        }
        check(&[0, 1, 127, 128, 16_383, 16_384, 1 << 28, u32::MAX - 1, u32::MAX], |n| u64::from(*n));
        check(&[0, 1, -1, 63, 64, -64, -65, i32::MAX, i32::MIN], |n| *n as u64);
        check(&[0.0, -0.0, f64::NAN, f64::INFINITY, 5e-324, 0.1], |n: &f64| n.to_bits());
    }
}
