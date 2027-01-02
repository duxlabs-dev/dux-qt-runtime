//! A compiled document as one block of bytes, read in place: nothing is taken out of it before something asks.
//!
//! The block is an entry of the cache in memory, so that a loaded document costs no more than a few numbers, and what
//! linking read is gone after it. Its parts, all without alignment:
//!
//! - `Layout`: the size of each part.
//! - The operations of all programs and the numbers in them, eight bytes each, see [`crate::program`].
//! - Tables of fixed records: where each object is, with its component and end, each function with its first free name and its program, the free
//!   names of all functions, where each program is, the names of literal objects' fields, and where each string ends.
//! - The text of all strings.
//! - The records, in the encoding of [`crate::encoding`]: the head, the components, objects and functions.
//! - The bytecode.

use std::fmt;
use std::sync::Arc;

use psychoscript::SharedBytes;
use rustc_hash::FxHashMap;

use crate::encoding::{Read, Reader, Strings, Word, Write, Writer, word};
use crate::program::{Ops, Packer, Span, unpack};
use crate::unit::*;

/// Bytes that never change: an entry of the cache mapped into memory, or a vector.
pub type Bytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// Words of an object's entry: its record, its component and its end.
const OBJECT: usize = 3;
/// Words of a function's entry: its record, its first free name, and its program counted from one.
const FUNCTION: usize = 3;
/// Words of a free name's: the name with whether it is written, and the id's component, counted from one, and position.
const FREE: usize = 3;
/// Words of a program's: where its operations start, and how many there are.
const PROGRAM: usize = 2;

/// The parts by where they end.
#[derive(Clone, Copy, Default)]
struct Layout {
    ops: u32,
    numbers: u32,
    objects: u32,
    functions: u32,
    free: u32,
    natives: u32,
    fields: u32,
    strings: u32,
    text: u32,
    records: u32,
    /// In the records.
    components: u32,
}

/// One word is spare, so that the operations after it don't cross cache lines: an entry's header has 32 bytes.
const LAYOUT: usize = 12 * 4;

/// A compiled document. Clones share the bytes.
///
/// It is what [`crate::compile`] made, or an entry of the cache whose checksum was right. A part that can't be read is
/// missing then only for a mistake in the compiler, and what reads it gives None.
#[derive(Clone)]
pub struct Unit {
    bytes: Bytes,
    /// Where it starts in there.
    start: usize,
    at: Layout,
    /// Installed URL of a packaged document. Never written into the shared bytes.
    installed: Option<Name>,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Unit>() <= 104 && size_of::<Layout>() <= 64);

impl Unit {
    /// None when the bytes from `start` on are no unit. Only [`Unit::tree`] reads all of it.
    pub fn open(bytes: Bytes, start: usize) -> Option<Self> {
        let all = (*bytes).as_ref().get(start..)?;
        let table = all.get(..LAYOUT)?;
        let size = |i: usize| word(table, i).map(|n| n as usize);
        let mut end = LAYOUT;
        let mut part = |size: usize| {
            end = end.checked_add(size)?;
            (end <= all.len()).then(|| u32::try_from(end).ok())?
        };
        let at = Layout {
            ops: part(size(0)?.checked_mul(8)?)?,
            numbers: part(size(1)?.checked_mul(8)?)?,
            objects: part(size(2)?.checked_mul(OBJECT * 4)?)?,
            functions: part(size(3)?.checked_add(1)?.checked_mul(FUNCTION * 4)?)?,
            free: part(size(4)?.checked_mul(FREE * 4)?)?,
            natives: part(size(5)?.checked_mul(PROGRAM * 4)?)?,
            fields: part(size(6)?.checked_mul(4)?)?,
            strings: part(size(7)?.checked_mul(4)?)?,
            text: part(size(8)?)?,
            records: part(size(9)?)?,
            components: size(10)?.try_into().ok()?,
        };
        Some(Self { bytes, start, at, installed: None })
    }

    /// Validate every operand, name and free-name range.
    pub fn check_programs(&self) -> Option<()> {
        let field_count = (self.at.fields as usize - self.at.natives as usize) / 4;
        let text = |n| std::str::from_utf8(self.word(n)?.as_bytes()).ok().map(|_| ());
        for n in 0..field_count {
            text(self.field(n as u32)?)?;
        }
        let mut free = Vec::with_capacity(self.program_count());
        for program in 0..self.program_count() {
            let ops = self.program_at(self.program_span(program as u32)?)?;
            let mut required = 0;
            for at in 0..ops.len() {
                let op = ops.get(at)?;
                match op {
                    Op::String(n)
                    | Op::Get(n)
                    | Op::GetOptional(n, _)
                    | Op::Set(n)
                    | Op::Call(n, _)
                    | Op::Callee(n)
                    | Op::CallHeld(n, _)
                    | Op::FindField(_, n) => text(n)?,
                    Op::RegExp(source, flags) => {
                        text(source)?;
                        text(flags)?;
                    }
                    Op::Object(first, count) if first.checked_add(count)? as usize > field_count => return None,
                    _ => {}
                }
                match op {
                    Op::Load(n)
                    | Op::SetFree(n)
                    | Op::TypeOfFree(n)
                    | Op::CallFree(n, _)
                    | Op::CalleeFree(n)
                    | Op::CallFreeHeld(n, _)
                    | Op::FindField(n, _)
                    | Op::NewDate(n, _) => {
                        required = required.max(n.checked_add(1)?);
                    }
                    _ => {}
                }
                match op {
                    Op::Jump(to)
                    | Op::JumpIfFalse(to)
                    | Op::JumpIfFalsyKeep(to)
                    | Op::JumpIfTruthyKeep(to)
                    | Op::JumpIfNotNullishKeep(to)
                    | Op::SkipNullish(to)
                    | Op::GetOptional(_, to)
                    | Op::Try(to) => {
                        if to as usize <= at || to as usize > ops.len() {
                            return None;
                        }
                    }
                    Op::Loop(to) if to as usize > at => return None,
                    Op::Counted(_, end) if at != 0 || end < 1 || end as usize > ops.len() => return None,
                    _ => {}
                }
            }
            free.push(required);
        }
        for function in 0..self.function_count() {
            let names = self.free_of(function as u32);
            if names.start > names.end || names.end as usize > self.free_count() {
                return None;
            }
            let program = self.entry(function, 2)?;
            if program != 0 && *free.get(program as usize - 1)? > names.end - names.start {
                return None;
            }
        }
        Some(())
    }

    /// The bytes themselves.
    pub fn bytes(&self) -> &[u8] {
        &(*self.bytes).as_ref()[self.start..]
    }

    fn table(&self, from: usize, to: usize) -> &[u8] {
        &self.bytes()[from..to]
    }

    fn reader(&self, at: usize) -> Option<Reader<'_>> {
        let bytes = self.bytes();
        let data = bytes[self.at.text as usize..self.at.records as usize].get(at..)?;
        Some(Reader { data, strings: self.strings(bytes) })
    }

    fn strings<'a>(&self, bytes: &'a [u8]) -> Strings<'a> {
        Strings {
            ends: &bytes[self.at.fields as usize..self.at.strings as usize],
            text: &bytes[self.at.strings as usize..self.at.text as usize],
        }
    }

    /// Reads a record this far into them.
    fn record<'a, T: Read<'a>>(&'a self, at: usize) -> Option<T> {
        T::read(&mut self.reader(at)?)
    }

    pub(crate) fn install(&mut self, url: &str) {
        self.installed = Some(url.into());
    }

    pub fn head(&self) -> Option<Head<&str>> {
        let mut head: Head<&str> = self.record(0)?;
        if let Some(url) = &self.installed {
            head.url = url;
        }
        Some(head)
    }

    pub fn components(&self) -> Option<Vec<Component<&str>>> {
        self.record(self.at.components as usize)
    }

    pub fn string_count(&self) -> usize {
        (self.at.strings as usize - self.at.fields as usize) / 4
    }

    pub fn object_count(&self) -> usize {
        (self.at.objects as usize - self.at.numbers as usize) / (OBJECT * 4)
    }

    fn object_entry(&self, i: u32, field: usize) -> Option<u32> {
        word(self.table(self.at.numbers as usize, self.at.objects as usize), i as usize * OBJECT + field)
    }

    fn object_record<'a, T: Read<'a>>(&'a self, i: u32) -> Option<T> {
        self.record(self.object_entry(i, 0)? as usize)
    }

    /// [`Object::component`].
    pub fn component_of(&self, object: u32) -> u32 {
        self.object_entry(object, 1).unwrap_or_default()
    }

    /// [`Object::end`].
    pub fn end_of(&self, object: u32) -> u32 {
        self.object_entry(object, 2).unwrap_or_default()
    }

    pub fn object(&self, i: u32) -> Option<Object<Word<'_>>> {
        self.object_record(i)
    }

    /// An object with what it declares, and no bindings: those are most of it, and its type needs none.
    pub fn declaration(&self, i: u32) -> Option<Object<Word<'_>>> {
        let mut r = self.reader(self.object_entry(i, 0)? as usize)?;
        let Place { ty, component, id, end, pos } = Read::read(&mut r)?;
        Some(Object {
            ty,
            component,
            id,
            end,
            pos,
            properties: Read::read(&mut r)?,
            signals: Read::read(&mut r)?,
            methods: Read::read(&mut r)?,
            enums: Read::read(&mut r)?,
            bindings: Vec::new(),
        })
    }

    /// The start of an object, without reading its members.
    pub fn place(&self, i: u32) -> Option<Place<Word<'_>>> {
        self.object_record(i)
    }

    /// The type of an object, and what it declares that has types too, without reading the rest of it.
    pub fn declared(&self, object: u32) -> Option<(TypeName<&str>, Vec<Property<&str>>, Vec<Signal<&str>>)> {
        let mut r = self.reader(self.object_entry(object, 0)? as usize)?;
        let place = Place::<&str>::read(&mut r)?;
        Some((place.ty, Read::read(&mut r)?, Read::read(&mut r)?))
    }

    pub fn function_count(&self) -> usize {
        // One entry more says where the free names of the last end.
        (self.at.functions as usize - self.at.objects as usize) / (FUNCTION * 4) - 1
    }

    fn entry(&self, function: usize, field: usize) -> Option<u32> {
        word(self.table(self.at.objects as usize, self.at.functions as usize), function.checked_mul(FUNCTION)? + field)
    }

    fn function_reader(&self, function: u32) -> Option<Reader<'_>> {
        let at = self.entry(function as usize, 0).filter(|_| (function as usize) < self.function_count())?;
        self.reader(at as usize)
    }

    pub fn outline(&self, function: u32) -> Option<Outline<&str>> {
        Read::read(&mut self.function_reader(function)?)
    }

    /// [`Function::kind`].
    pub fn kind(&self, function: u32) -> Option<FunctionKind> {
        let mut r = self.function_reader(function)?;
        <&str>::read(&mut r)?;
        Read::read(&mut r)
    }

    /// [`Function::shown`] and [`Function::places`], for an error or a stack.
    pub fn places(&self, function: u32) -> Option<(&str, Vec<(u32, Pos)>)> {
        let mut r = self.function_reader(function)?;
        Outline::<&str>::read(&mut r)?;
        Read::read(&mut r)
    }

    /// How many free names all functions have.
    pub fn free_count(&self) -> usize {
        (self.at.free as usize - self.at.functions as usize) / (FREE * 4)
    }

    /// The free names of a function by their unit-wide number, which is the bytecode's.
    pub fn free_of(&self, function: u32) -> std::ops::Range<u32> {
        let at = |i| self.entry(i, 1);
        match (at(function as usize), at(function as usize + 1)) {
            (Some(from), Some(to)) => from..to,
            _ => 0..0,
        }
    }

    pub fn free(&self, name: u32) -> Option<Free<Word<'_>>> {
        let table = self.table(self.at.functions as usize, self.at.free as usize);
        let at = |field| word(table, name as usize * FREE + field);
        let (text, component, index) = (at(0)?, at(1)?, at(2)?);
        Some(Free {
            name: self.strings(self.bytes()).word(text >> 1)?,
            id: component.checked_sub(1).map(|c| (c, index)),
            written: text & 1 != 0,
        })
    }

    /// Number of distinct native programs in the unit.
    pub fn program_count(&self) -> usize {
        (self.at.natives as usize - self.at.free as usize) / (PROGRAM * 4)
    }

    /// Which program a function has. Functions that compute the same share one.
    pub fn program(&self, function: u32) -> Option<u32> {
        self.entry(function as usize, 2)?.checked_sub(1)
    }

    /// Where the function's program is, for [`Unit::program_at`].
    pub fn span(&self, function: u32) -> Option<Span> {
        self.program_span(self.program(function)?)
    }

    fn program_span(&self, program: u32) -> Option<Span> {
        let table = self.table(self.at.free as usize, self.at.natives as usize);
        let at = (program as usize).checked_mul(PROGRAM)?;
        let (first, count) = (word(table, at)? as usize, word(table, at + 1)? as usize);
        let place = |op: usize| {
            let at = op.checked_mul(8)?.checked_add(LAYOUT)?;
            (at <= self.at.ops as usize).then(|| u32::try_from(self.start + at).ok())?
        };
        Some(Span { start: place(first)?, end: place(first.checked_add(count)?)?.try_into().ok()? })
    }

    /// A program, read in place. Names and strings in it are numbers for [`Unit::word`], those of an object's fields
    /// places for [`Unit::field`].
    #[inline]
    pub fn program_at(&self, span: Span) -> Option<Ops<'_>> {
        Ops::new(
            &(*self.bytes).as_ref()[..self.start + self.at.numbers as usize],
            self.start + self.at.ops as usize,
            span,
        )
    }

    pub fn ops(&self, function: u32) -> Option<Ops<'_>> {
        self.program_at(self.span(function)?)
    }

    /// A string by its number.
    pub fn word(&self, number: u32) -> Option<Word<'_>> {
        self.strings(self.bytes()).word(number)
    }

    /// The number of the string that names a field of a literal object.
    pub fn field(&self, place: u32) -> Option<u32> {
        word(self.table(self.at.natives as usize, self.at.fields as usize), place as usize)
    }

    /// The function's program as the compiler had it.
    pub fn native(&self, function: u32) -> Option<Native> {
        unpack(
            self.ops(function)?,
            |n| Some(std::str::from_utf8(self.word(n)?.as_bytes()).ok()?.into()),
            |i| self.field(i),
        )
    }

    /// `psychoscript::CompiledFunctions`, in which nothing is copied.
    pub fn code(&self) -> SharedBytes {
        let end = (*self.bytes).as_ref().len();
        SharedBytes::new(self.bytes.clone(), self.start + self.at.records as usize..end)
            .expect("the block was measured")
    }

    /// All of it, if all of it can be read.
    pub fn tree(&self) -> Option<Tree> {
        let Head { url, singleton, pragmas, script, imports } = self.record(0)?;
        let objects = (0..self.object_count() as u32).map(|i| self.object_record(i)).collect::<Option<_>>()?;
        let mut natives: FxHashMap<u32, Arc<Native>> = FxHashMap::default();
        let functions = (0..self.function_count() as u32).map(|i| {
            let o: Outline = self.record(self.entry(i as usize, 0)? as usize)?;
            let own = |f: Free<Word<'_>>| Free { name: f.name.text().into(), id: f.id, written: f.written };
            let native = match self.program(i) {
                None => None,
                Some(p) if natives.contains_key(&p) => natives.get(&p).cloned(),
                Some(p) => {
                    let native = Arc::new(self.native(i)?);
                    natives.insert(p, Arc::clone(&native));
                    Some(native)
                }
            };
            Some(Function {
                name: o.name,
                kind: o.kind,
                params: o.params,
                returns: o.returns,
                component: o.component,
                object: o.object,
                pos: o.pos,
                free: self.free_of(i).map(|n| self.free(n).map(own)).collect::<Option<_>>()?,
                shown: self.places(i)?.0.into(),
                places: self.places(i)?.1.into(),
                native,
                #[cfg(feature = "profile-qml")]
                rejection: o.rejection,
                is_generator: o.is_generator,
                uses_arguments: o.uses_arguments,
                gives_function: o.gives_function,
                gives_nothing: o.gives_nothing,
            })
        });
        Some(Tree {
            url: self.installed.clone().unwrap_or(url),
            singleton,
            pragmas,
            script,
            imports,
            objects,
            components: self.record(self.at.components as usize)?,
            functions: functions.collect::<Option<_>>()?,
            code: Arc::from(&(*self.bytes).as_ref()[self.start + self.at.records as usize..]),
        })
    }
}

impl From<&Tree> for Unit {
    fn from(tree: &Tree) -> Self {
        let mut w = Writer::default();
        // The whole record table is usually smaller than the bytecode.
        w.out.reserve(tree.code.len());
        let at = |w: &Writer| w.out.len() as u32;
        let count = |all: &[u32], words: usize| (all.len() / words) as u32;
        let head = Head {
            url: tree.url.clone(),
            singleton: tree.singleton,
            pragmas: tree.pragmas.clone(),
            script: tree.script.clone(),
            imports: tree.imports.clone(),
        };
        head.write(&mut w);
        let components = at(&w);
        tree.components.write(&mut w);
        let mut tables: Vec<u32> = Vec::new();
        for o in &tree.objects {
            tables.extend([at(&w), o.component, o.end]);
            o.write(&mut w);
        }
        let mut natives: Vec<u32> = Vec::new();
        let mut packer = Packer::default();
        let mut programs: FxHashMap<*const Native, u32> = FxHashMap::default();
        let mut free: Vec<u32> = Vec::new();
        for f in &tree.functions {
            let first = (free.len() / FREE) as u32;
            for n in &f.free {
                let (component, index) = n.id.map_or((0, 0), |(c, i)| (c + 1, i));
                free.extend([w.string(&n.name) << 1 | u32::from(n.written), component, index]);
            }
            let program = f.native.as_ref().map_or(0, |n| {
                *programs.entry(Arc::as_ptr(n)).or_insert_with(|| {
                    let Some((start, ops)) = packer.add(n, |s| w.string(s)) else { return 0 };
                    natives.extend([start, ops]);
                    count(&natives, PROGRAM)
                })
            });
            tables.extend([at(&w), first, program]);
            let outline = Outline {
                name: f.name.clone(),
                kind: f.kind,
                params: f.params.clone(),
                returns: f.returns.clone(),
                component: f.component,
                object: f.object,
                pos: f.pos,
                #[cfg(feature = "profile-qml")]
                rejection: f.rejection.clone(),
                is_generator: f.is_generator,
                uses_arguments: f.uses_arguments,
                gives_function: f.gives_function,
                gives_nothing: f.gives_nothing,
            };
            outline.write(&mut w);
            f.shown.write(&mut w);
            f.places.write(&mut w);
        }
        tables.extend([0, count(&free, FREE), 0]);
        let text: usize = w.strings.iter().map(|s| s.len()).sum();
        let layout = [
            packer.ops().len() as u32,
            packer.numbers().len() as u32,
            tree.objects.len() as u32,
            tree.functions.len() as u32,
            count(&free, FREE),
            count(&natives, PROGRAM),
            count(&packer.fields, 1),
            w.strings.len() as u32,
            text as u32,
            w.out.len() as u32,
            components,
            0,
        ];
        let eights = packer.ops().len() + packer.numbers().len();
        let words = layout.len() + 2 * eights + tables.len() + free.len() + natives.len();
        let words = words + packer.fields.len() + w.strings.len();
        let mut out = Vec::with_capacity(words * 4 + text + w.out.len() + tree.code.len());
        let mut end = 0;
        let ends = w.strings.iter().map(|s| {
            end += s.len() as u32;
            end
        });
        layout.iter().for_each(|n| out.extend_from_slice(&n.to_le_bytes()));
        packer.ops().chain(packer.numbers()).for_each(|n| out.extend_from_slice(&n.to_le_bytes()));
        for n in tables.into_iter().chain(free).chain(natives).chain(packer.fields).chain(ends) {
            out.extend_from_slice(&n.to_le_bytes());
        }
        w.strings.iter().for_each(|s| out.extend_from_slice(s.as_bytes()));
        out.extend_from_slice(&w.out);
        out.extend_from_slice(&tree.code);
        let unit = Self::open(Arc::new(out), 0).expect("what was just written");
        unit.check_programs().expect("programs just compiled");
        unit
    }
}

impl PartialEq for Unit {
    fn eq(&self, other: &Self) -> bool {
        self.bytes() == other.bytes()
    }
}

impl fmt::Debug for Unit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.tree().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Any bytes at all as a unit. The checksum keeps damage from getting here. Still it must not do worse than give
    /// None or some other unit.
    fn read(bytes: Vec<u8>) -> Option<Tree> {
        let unit = Unit::open(Arc::new(bytes), 0)?;
        unit.head();
        unit.components();
        for i in 0..unit.object_count() as u32 + 1 {
            unit.object(i);
            unit.declaration(i);
            unit.place(i);
        }
        for i in 0..unit.function_count() as u32 + 1 {
            unit.outline(i);
            unit.native(i);
            unit.places(i);
            if let Some(ops) = unit.ops(i) {
                ops.iter().count();
                ops.next::<3>(usize::MAX - 3);
            }
            unit.free_of(i);
        }
        unit.code();
        unit.tree()
    }

    #[test]
    fn damage() {
        let source = "Item { x: y + 1; text: qsTr('a'); v: [1, [b, 'é']]; f.g: 2; Item { onA: b() } }";
        let unit = crate::compile("a.qml", source).unwrap();
        let good = unit.bytes().to_vec();
        assert_eq!(Unit::from(&unit.tree().unwrap()), unit);
        for at in (0..good.len()).step_by(if cfg!(miri) { 37 } else { 1 }) {
            read(good[..at].to_vec());
            for byte in [0, 1, 0x7f, 0x80, 0xff, good[at] ^ 1] {
                let mut bytes = good.clone();
                bytes[at] = byte;
                read(bytes);
            }
        }
    }

    #[test]
    fn parts() {
        let source = "import a.b as C\nItem {\nid: i; property int p: i.q(3); function f(a: int): string { return b }\n\
                      Item { x: i.y + z }\n}";
        let unit = crate::compile("a.qml", source).unwrap();
        let tree = unit.tree().unwrap();
        assert_eq!(unit.head().unwrap().imports[0].alias, Some("C"));
        assert_eq!(unit.object_count(), tree.objects.len());
        for (i, o) in tree.objects.iter().enumerate() {
            let place = unit.place(i as u32).unwrap();
            assert_eq!((place.ty.name.text(), place.end, place.pos), (&*o.ty.name, o.end, o.pos));
            assert_eq!((unit.component_of(i as u32), unit.end_of(i as u32)), (o.component, o.end));
            let whole = unit.object(i as u32).unwrap();
            assert_eq!(unit.declaration(i as u32), Some(Object { bindings: Vec::new(), ..whole }));
        }
        assert_eq!(unit.function_count(), tree.functions.len());
        assert_eq!(unit.free_count(), tree.first_slot(tree.functions.len()));
        for (i, f) in tree.functions.iter().enumerate() {
            let outline = unit.outline(i as u32).unwrap();
            assert_eq!((outline.name, outline.kind, outline.params.len()), (&*f.name, f.kind, f.params.len()));
            assert_eq!(unit.free_of(i as u32).start as usize, tree.first_slot(i));
            let free: Vec<_> = unit.free_of(i as u32).map(|n| unit.free(n).unwrap()).collect();
            assert!(
                free.iter()
                    .map(|f| (f.name.text(), f.id, f.written))
                    .eq(f.free.iter().map(|f| (&*f.name, f.id, f.written)))
            );
            assert_eq!(unit.native(i as u32).as_ref(), f.native.as_deref());
            if let Some(n) = &f.native {
                let ops = unit.ops(i as u32).unwrap();
                let mut buffer = vec![Op::Return; n.ops.len()];
                assert_eq!(ops.read(&mut buffer).unwrap().len(), n.ops.len());
                for (own, op) in n.ops.iter().zip(ops.iter()) {
                    match (own, op) {
                        (Op::Get(i), Op::Get(n)) => {
                            assert_eq!(
                                f.native.as_ref().unwrap().names[*i as usize].as_ref(),
                                unit.word(n).unwrap().text()
                            );
                        }
                        (own, op) => assert_eq!(std::mem::discriminant(own), std::mem::discriminant(&op)),
                    }
                }
                assert!(ops.read(&mut []).is_none());
            }
        }
        assert_eq!(&*unit.code(), &*tree.code);
    }
}
