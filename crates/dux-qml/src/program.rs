//! The operations of a compiled document, eight bytes each and the same in the cache's file as in memory: what runs
//! them reads the file itself, and nothing is decoded or copied before.
//!
//! The lowest byte says which operation it is, the three above it are the second operand and the upper four the first.
//! Positions in a program's `names` and `strings` have become numbers of the unit's strings there, those of an object's
//! fields a place in the unit's list of fields. Numbers that aren't small and whole are in a table of the unit.

use rustc_hash::FxHashMap;

use crate::native::compile::position;
use crate::unit::{BitFn, MathFn, Native, Op};

/// The operations of a program, or what is left of them from one on.
#[derive(Clone, Copy, Default)]
pub struct Ops<'a> {
    words: &'a [[u8; 8]],
    /// All of the file, and where the unit's numbers start in there. Few programs need them.
    file: &'a [u8],
    numbers: usize,
}

/// Where a program is, in bytes from the start of the file, so that a run finds it in one step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub(crate) start: u32,
    pub(crate) end: std::num::NonZeroU32,
}

impl<'a> Ops<'a> {
    #[inline(always)]
    pub(crate) fn new(file: &'a [u8], numbers: usize, span: Span) -> Option<Self> {
        let (words, tail) = file.get(span.start as usize..span.end.get() as usize)?.as_chunks();
        if words.is_empty() || !tail.is_empty() {
            return None;
        }
        Some(Self { words, file, numbers })
    }

    pub fn len(self) -> usize {
        self.words.len()
    }

    pub fn is_empty(self) -> bool {
        self.words.is_empty()
    }

    /// Also nothing for a word that is no operation.
    #[inline(always)]
    pub fn get(self, at: usize) -> Option<Op> {
        read(u64::from_le_bytes(*self.words.get(at)?), at, self.len(), |i| {
            let at = self.numbers.checked_add((i as usize).checked_mul(8)?)?;
            Some(f64::from_le_bytes(*self.file.get(at..)?.first_chunk()?))
        })
    }

    /// The next few from there on.
    #[inline]
    pub fn next<const N: usize>(self, at: usize) -> [Option<Op>; N] {
        std::array::from_fn(|i| at.checked_add(i).and_then(|at| self.get(at)))
    }

    pub fn iter(self) -> impl Iterator<Item = Op> + 'a {
        (0..self.len()).map_while(move |i| self.get(i))
    }

    /// All of them in the buffer, if they fit.
    pub fn read(self, buffer: &mut [Op]) -> Option<&[Op]> {
        let into = buffer.get_mut(..self.len())?;
        for (i, op) in into.iter_mut().enumerate() {
            *op = self.get(i)?;
        }
        Some(into)
    }
}

trait Operand: Copy + Sized {
    fn put(self) -> u32;
    fn take(n: u32) -> Option<Self>;
}

impl Operand for u32 {
    fn put(self) -> u32 {
        self
    }

    #[inline(always)]
    fn take(n: u32) -> Option<Self> {
        Some(n)
    }
}

impl Operand for u8 {
    fn put(self) -> u32 {
        self.into()
    }

    #[inline(always)]
    fn take(n: u32) -> Option<Self> {
        n.try_into().ok()
    }
}

impl Operand for bool {
    fn put(self) -> u32 {
        self.into()
    }

    #[inline(always)]
    fn take(n: u32) -> Option<Self> {
        match n {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

macro_rules! listed {
    ($($ty:ident { $($one:ident),* $(,)? })*) => {$(
        impl Operand for $ty {
            fn put(self) -> u32 {
                self as u32
            }

            #[inline(always)]
            fn take(n: u32) -> Option<Self> {
                const ALL: &[$ty] = &[$($ty::$one),*];
                ALL.get(n as usize).copied()
            }
        }
    )*};
}

// In the order of their declaration.
listed! {
    BitFn { And, Or, Xor, Shl, Shr, UShr }
    MathFn {
        Abs, Ceil, Floor, Round, Trunc, Sign, Sqrt, Pow, Min, Max, Sin, Cos, Tan, Atan, Atan2, Exp, Log, Hypot,
    }
}

macro_rules! words {
    ($($op:ident $(($first:ident $(, $second:ident)?))?),* $(,)?) => {
        /// `Whole` is a number in the operand, `Number` one in the table.
        enum Tag { Whole, Number, $($op),* }

        #[allow(non_upper_case_globals)]
        mod tag {
            $(pub const $op: u8 = super::Tag::$op as u8;)*
        }

        #[inline(always)]
        fn read(word: u64, at: usize, len: usize, number: impl FnOnce(u32) -> Option<f64>) -> Option<Op> {
            const WHOLE: u8 = Tag::Whole as u8;
            const NUMBER: u8 = Tag::Number as u8;
            let first = (word >> 32) as u32;
            Some(match word as u8 {
                WHOLE => Op::Number((first as i32).into()),
                NUMBER => Op::Number(number(first)?),
                $(tag::$op => {
                    control::<{ tag::$op }>(word, at, len)?;
                    Op::$op $(({
                        let $first = Operand::take(first)?;
                        $first
                    } $(, {
                        let $second = Operand::take(word as u32 >> 8)?;
                        $second
                    })?))?
                },)*
                _ => return None,
            })
        }

        /// None when an operand is too large.
        fn write(op: Op, numbers: &mut Numbers) -> Option<u64> {
            let (tag, first, second) = match op {
                Op::Number(n) => match n as i32 {
                    whole if f64::from(whole).to_bits() == n.to_bits() => (Tag::Whole, whole as u32, 0),
                    _ => (Tag::Number, numbers.place(n), 0),
                },
                $(Op::$op $(($first $(, $second)?))? => (Tag::$op, 0 $(+ $first.put())?, 0 $($(+ $second.put())?)?),)*
            };
            (second < 1 << 24).then_some(tag as u64 | u64::from(second) << 8 | u64::from(first) << 32)
        }
    };
}

#[inline(always)]
fn control<const TAG: u8>(word: u64, at: usize, len: usize) -> Option<()> {
    let first = (word >> 32) as usize;
    let second = (word as u32 >> 8) as usize;
    let to = match TAG {
        tag::Jump
        | tag::JumpIfFalse
        | tag::JumpIfFalsyKeep
        | tag::JumpIfTruthyKeep
        | tag::JumpIfNotNullishKeep
        | tag::SkipNullish
        | tag::Try => first,
        tag::GetOptional => second,
        tag::Loop => return (first <= at).then_some(()),
        tag::Counted => return (at == 0 && second > 0 && second <= len).then_some(()),
        _ => return Some(()),
    };
    (to > at && to <= len).then_some(())
}

words! {
    Bool(b), String(s), Null, Undefined, Load(free), Get(name), GetOptional(name, to),
    Add, Sub, Mul, Div, Rem, Neg, Plus, Not, Lt, Le, Gt, Ge, Eq, Ne, StrictEq, StrictNe,
    Jump(to), Loop(to), Leave, JumpIfFalse(to), JumpIfFalsyKeep(to), JumpIfTruthyKeep(to), JumpIfNotNullishKeep(to),
    Math(f, count), As, Index, SkipNullish(to), Local(at), Bit(f), Call(name, count), CallFree(free, count),
    Set(name), SetFree(free), Counted(bound, end), Pop, Return, Array(count), Object(first, count),
    SetLocal(at), Dup, TypeOf, Text, TypeOfFree(free), SetIndex, Throw, New(count), CallValue(count),
    Callee(name), CalleeFree(free), CallHeld(name, count), CallFreeHeld(free, count),
    Try(to), EndTry, RegExp(source, flags), FindField(free, name), NewDate(free, count),
}

/// The numbers of a unit, each once.
#[derive(Default)]
struct Numbers {
    all: Vec<f64>,
    index: FxHashMap<u64, u32>,
}

impl Numbers {
    /// By its bits: -0 and NaN stay what they are.
    fn place(&mut self, n: f64) -> u32 {
        *self.index.entry(n.to_bits()).or_insert_with(|| {
            self.all.push(n);
            self.all.len() as u32 - 1
        })
    }
}

/// Collects the programs of a unit.
#[derive(Default)]
pub(crate) struct Packer {
    words: Vec<u64>,
    numbers: Numbers,
    /// The names of objects' fields, by the number of the string.
    pub fields: Vec<u32>,
}

impl Packer {
    /// Adds a program. `string` gives the number of one in the unit. Gives the
    /// place of its first operation and their count. A program that is too large for this is none: the
    /// VM does what it would.
    pub fn add<N>(&mut self, program: &Native<N>, mut string: impl FnMut(&N) -> u32) -> Option<(u32, u32)> {
        let start = self.words.len();
        let fields = self.fields.len();
        for &op in &program.ops {
            let mut name = |i: u32| program.names.get(i as usize).map(&mut string);
            let op = match op {
                Op::Get(n) => name(n).map(Op::Get),
                Op::GetOptional(n, to) => name(n).map(|n| Op::GetOptional(n, to)),
                Op::Set(n) => name(n).map(Op::Set),
                Op::Call(n, count) => name(n).map(|n| Op::Call(n, count)),
                Op::Callee(n) => name(n).map(Op::Callee),
                Op::CallHeld(n, count) => name(n).map(|n| Op::CallHeld(n, count)),
                Op::FindField(free, n) => name(n).map(|n| Op::FindField(free, n)),
                Op::Object(first, count) => {
                    let place = self.fields.len() as u32;
                    self.fields.extend((first..first + count).map_while(name));
                    (self.fields.len() as u32 == place + count).then_some(Op::Object(place, count))
                }
                Op::String(s) => program.strings.get(s as usize).map(|s| Op::String(string(s))),
                Op::RegExp(source, flags) => program
                    .strings
                    .get(source as usize)
                    .zip(program.strings.get(flags as usize))
                    .map(|(source, flags)| Op::RegExp(string(source), string(flags))),
                op => Some(op),
            };
            let Some(word) = op.and_then(|op| write(op, &mut self.numbers)) else {
                self.words.truncate(start);
                self.fields.truncate(fields);
                return None;
            };
            self.words.push(word);
        }
        Some((start.try_into().ok()?, (self.words.len() - start) as u32))
    }

    pub fn ops(&self) -> impl ExactSizeIterator<Item = u64> {
        self.words.iter().copied()
    }

    pub fn numbers(&self) -> impl ExactSizeIterator<Item = u64> {
        self.numbers.all.iter().map(|n| n.to_bits())
    }
}

/// The program as the compiler had it. `string` gives those of the unit, `field` the numbers of the fields' names.
pub(crate) fn unpack<N: Clone + PartialEq>(
    ops: Ops,
    string: impl Fn(u32) -> Option<N>,
    field: impl Fn(u32) -> Option<u32>,
) -> Option<Native<N>> {
    let (mut names, mut strings) = (Vec::new(), Vec::new());
    let mut all = Vec::with_capacity(ops.len());
    for i in 0..ops.len() {
        let mut name = |n| Some(position(&mut names, string(n)?));
        all.push(match ops.get(i)? {
            Op::Get(n) => Op::Get(name(n)?),
            Op::GetOptional(n, to) => Op::GetOptional(name(n)?, to),
            Op::Set(n) => Op::Set(name(n)?),
            Op::Call(n, count) => Op::Call(name(n)?, count),
            Op::Callee(n) => Op::Callee(name(n)?),
            Op::CallHeld(n, count) => Op::CallHeld(name(n)?, count),
            Op::FindField(free, n) => Op::FindField(free, name(n)?),
            Op::Object(first, count) => {
                let place = names.len() as u32;
                for i in 0..count {
                    names.push(string(field(first.checked_add(i)?)?)?);
                }
                Op::Object(place, count)
            }
            Op::String(s) => Op::String(position(&mut strings, string(s)?)),
            Op::RegExp(source, flags) => {
                let source = position(&mut strings, string(source)?);
                Op::RegExp(source, position(&mut strings, string(flags)?))
            }
            op => op,
        });
    }
    Some(Native { ops: all, names, strings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operations_fit_in_eight_bytes() {
        let ops = [
            Op::Number(7.),
            Op::Number(-1.),
            Op::Number(-0.),
            Op::Number(0.5),
            Op::Number(f64::NAN),
            Op::Number(2_147_483_648.),
            Op::Number(0.5),
            Op::Bool(true),
            Op::Load(u32::MAX),
            Op::Math(MathFn::Hypot, 255),
            Op::Bit(BitFn::UShr),
            Op::NewDate(9, 1),
            Op::Return,
        ];
        let program = Native::<()> { ops: ops.to_vec(), ..Native::default() };
        let mut packer = Packer::default();
        packer.add(&program, |()| 0).unwrap();
        let (start, count) = packer.add(&program, |()| 0).unwrap();
        assert_eq!((start as usize, count as usize), (ops.len(), ops.len()));
        // -0, a half, no number and the large one.
        assert_eq!(packer.numbers().len(), 4);
        let file: Vec<u8> = packer.ops().chain(packer.numbers()).flat_map(u64::to_le_bytes).collect();
        let numbers = packer.ops().len() * 8;
        let span = Span { start: start * 8, end: ((start + count) * 8).try_into().unwrap() };
        let read = Ops::new(&file, numbers, span).unwrap();
        assert_eq!(format!("{:?}", read.iter().collect::<Vec<_>>()), format!("{ops:?}"));
        let counted = Op::Counted(3, (1 << 24) - 1);
        let encoded = write(counted, &mut Numbers::default()).unwrap();
        assert_eq!(super::read(encoded, 0, usize::MAX, |_| None), Some(counted));
        // One that doesn't fit leaves nothing behind.
        let large = Native::<()> { ops: vec![Op::Dup, Op::Counted(0, 1 << 24)], ..Native::default() };
        assert!(packer.add(&large, |()| 0).is_none());
        assert_eq!(packer.ops().len(), 2 * ops.len());
    }

    #[test]
    fn control_flow_stays_in_the_program() {
        let check = |ops: &[Op]| {
            let mut numbers = Numbers::default();
            let file: Vec<u8> = ops.iter().flat_map(|op| write(*op, &mut numbers).unwrap().to_le_bytes()).collect();
            let span = Span { start: 0, end: (file.len() as u32).try_into().unwrap() };
            let ops = Ops::new(&file, file.len(), span).unwrap();
            (0..ops.len()).all(|at| ops.get(at).is_some())
        };
        let forward: [fn(u32) -> Op; 8] = [
            Op::Jump,
            Op::JumpIfFalse,
            Op::JumpIfFalsyKeep,
            Op::JumpIfTruthyKeep,
            Op::JumpIfNotNullishKeep,
            Op::SkipNullish,
            Op::Try,
            |to| Op::GetOptional(0, to),
        ];
        for jump in forward {
            assert!(check(&[jump(1), Op::Return]));
            assert!(check(&[jump(2), Op::Return]));
            assert!(!check(&[Op::Null, jump(0)]));
            assert!(!check(&[Op::Null, jump(1)]));
            assert!(!check(&[jump(3), Op::Return]));
        }
        assert!(check(&[Op::Null, Op::Loop(0)]));
        assert!(!check(&[Op::Loop(1), Op::Return]));
        assert!(check(&[Op::Counted(0, 1), Op::Return]));
        assert!(check(&[Op::Counted(0, 2), Op::Return]));
        assert!(!check(&[Op::Counted(0, 0), Op::Return]));
        assert!(!check(&[Op::Counted(0, 3), Op::Return]));
        assert!(!check(&[Op::Null, Op::Counted(0, 2)]));
    }

    #[test]
    fn anything_else_is_no_operation() {
        for tag in 0..=255 {
            let word = u64::from_le_bytes([tag, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
            let _ = read(word, 0, usize::MAX, |_| Some(0.));
        }
        assert_eq!(read(0xff, 0, usize::MAX, |_| None), None);
        assert_eq!(read(Tag::Number as u64, 0, usize::MAX, |_| None), None);
        assert_eq!(read(Tag::Bit as u64 | 99 << 32, 0, usize::MAX, |_| None), None);
    }
}
