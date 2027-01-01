//! The UTF-16 code units of long texts beyond ASCII, kept while a program reads them by position.
//!
//! Strings are UTF-8 here, so the n-th code unit of a text beyond ASCII is only found by walking there, and a loop
//! over a text would walk it once for every character. Once as much was walked as making a text's units takes, they are
//! made instead, and the reads after that index them. That is two bytes a unit on top of the string, so only the texts
//! read last keep theirs, and only until the turn is over (`Strings::forget_units`): a string at rest costs what it
//! always did, and one that is shorter or ASCII never has any.
//!
//! A string's text only ever grows at its end, and never changes under its id otherwise. What is kept of a text is
//! therefore right for the start of a longer one in the same place, and only the rest is added: `s += x` followed by
//! `s.length` or `s[i]` costs what `x` does.
use std::ops::Deref;
use std::sync::{Arc, Mutex, PoisonError};

use crate::strings::StrId;

/// A text of fewer bytes is walked.
pub(crate) const WIDE_MIN: usize = 64;
/// How many texts keep their units at once.
const KEPT: usize = 8;
/// How much they may take together before only the last two do. Those stay however large they are, since a loop over a
/// text without its units is quadratic: two bytes for a unit, and up to four for a text that grew since they were made.
const KEPT_BYTES: usize = 8 << 20;

/// Where a string's text starts, which is all that tells it from others: see the module's text.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Place {
    Own(StrId),
    /// In a buffer of `Strings::grow`, from this byte on.
    Shared(u32, u32),
}

struct Kept {
    place: Place,
    /// How much of the text `units` is.
    bytes: usize,
    units: Arc<Vec<u16>>,
}

#[derive(Default)]
struct WideTexts {
    /// The one read last is at the end.
    texts: Vec<Kept>,
    /// The bytes and units of the text measured last: a length alone is not worth making units for.
    measured: Option<(Place, usize, usize)>,
    /// How far texts were walked for single units since that last paid for making some.
    steps: usize,
}

impl WideTexts {
    /// What is kept of a text: all of it, or else the longest start. A text and those that went on from it are in one
    /// place, and the longest is the one that is still growing.
    fn best(&self, place: Place, len: usize) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (at, t) in self.texts.iter().enumerate().rev() {
            if t.place == place && t.bytes <= len && best.is_none_or(|b| t.bytes > self.texts[b].bytes) {
                best = Some(at);
                if t.bytes == len {
                    break;
                }
            }
        }
        best
    }

    /// The text at `at` was read.
    fn read(&mut self, at: usize) {
        if at + 1 < self.texts.len() {
            self.texts[at..].rotate_left(1);
        }
    }

    /// Makes what is missing of a text's units, `at` being what is kept of it.
    fn make(&mut self, at: Option<usize>, place: Place, text: &str) -> &Arc<Vec<u16>> {
        match at {
            Some(at) => self.read(at),
            None => self.texts.push(Kept { place, bytes: 0, units: Arc::new(Vec::with_capacity(len16(text))) }),
        }
        let last = self.texts.len() - 1;
        let t = &mut self.texts[last];
        if t.bytes < text.len() {
            Arc::make_mut(&mut t.units).extend(text[t.bytes..].encode_utf16());
            t.bytes = text.len();
            self.evict();
        }
        let units = &self.texts[self.texts.len() - 1].units;
        debug_assert!(text.len() > 4096 || units.iter().copied().eq(text.encode_utf16()));
        units
    }

    fn evict(&mut self) {
        let mut bytes = self.bytes();
        while self.texts.len() > KEPT || self.texts.len() > 2 && bytes > KEPT_BYTES {
            bytes -= self.texts.remove(0).units.capacity() * 2;
        }
    }

    fn units(&mut self, place: Place, text: &str) -> &Arc<Vec<u16>> {
        self.make(self.best(place, text.len()), place, text)
    }

    fn unit(&mut self, place: Place, text: &str, i: usize) -> Option<u16> {
        let at = self.best(place, text.len());
        let (bytes, units) = at.map_or((0, 0), |at| {
            let t = &self.texts[at];
            (t.bytes, t.units.len())
        });
        if let Some(at) = at
            && (bytes == text.len() || i < units)
        {
            self.read(at);
            return self.texts[self.texts.len() - 1].units.get(i).copied();
        }
        // A program that reads each text once is better off walking. What is made is therefore no more than was walked
        // before, by this read or by others, for whatever texts and in whatever order.
        let (steps, missing) = (i - units, text.len() - bytes);
        if self.steps + steps < missing {
            self.steps += steps;
            return text[bytes..].encode_utf16().nth(steps);
        }
        self.steps -= missing.saturating_sub(steps);
        self.make(at, place, text).get(i).copied()
    }

    fn len(&mut self, place: Place, text: &str) -> usize {
        let at = self.best(place, text.len());
        let (mut bytes, mut units) = (0, 0);
        if let Some(at) = at {
            let t = &self.texts[at];
            let (room, more) = (t.units.capacity(), text.len() - t.bytes);
            // Growing doubles what it takes, at most.
            let grown = if t.units.len() + more <= room { room } else { 2 * (t.units.len() + more) };
            if self.bytes() + (grown - room) * 2 <= KEPT_BYTES || more == 0 {
                return self.make(Some(at), place, text).len();
            }
            (bytes, units) = (t.bytes, t.units.len());
        }
        if let Some((p, b, u)) = self.measured
            && p == place
            && (bytes..=text.len()).contains(&b)
        {
            (bytes, units) = (b, u);
        }
        units += len16(&text[bytes..]);
        self.measured = Some((place, text.len(), units));
        units
    }

    fn bytes(&self) -> usize {
        self.texts.iter().map(|t| t.units.capacity() * 2).sum()
    }
}

/// What `Strings` keeps, made when it is first asked for. Reading a string changes it, and threads share the strings of
/// a compiled program, so it has a lock. Nobody ever waits for that of a running one.
#[derive(Default)]
pub(crate) struct LazyWide(Mutex<Option<Box<WideTexts>>>);

/// It can be made again at any time.
impl Clone for LazyWide {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl LazyWide {
    fn with<R>(&self, f: impl FnOnce(&mut WideTexts) -> R) -> R {
        let mut wide = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        f(wide.get_or_insert_default())
    }

    fn get_mut(&mut self) -> &mut Option<Box<WideTexts>> {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn units(&self, place: Place, text: &str) -> Arc<Vec<u16>> {
        self.with(|w| Arc::clone(w.units(place, text)))
    }

    pub(crate) fn unit(&self, place: Place, text: &str, i: usize) -> Option<u16> {
        self.with(|w| w.unit(place, text, i))
    }

    pub(crate) fn len(&self, place: Place, text: &str) -> usize {
        self.with(|w| w.len(place, text))
    }

    /// The string `id` is gone, and another may get its id.
    pub(crate) fn forget_own(&mut self, id: StrId) {
        self.forget(|p| p == Place::Own(id));
    }

    /// The shared buffer `grow` was emptied, and another may get its index.
    pub(crate) fn forget_shared(&mut self, grow: usize) {
        self.forget(|p| matches!(p, Place::Shared(g, _) if g as usize == grow));
    }

    fn forget(&mut self, gone: impl Fn(Place) -> bool) {
        if let Some(w) = self.get_mut() {
            w.texts.retain(|t| !gone(t.place));
            w.measured.take_if(|m| gone(m.0));
        }
    }

    pub(crate) fn clear(&mut self) {
        *self.get_mut() = None;
    }

    pub(crate) fn heap_bytes(&self) -> usize {
        let wide = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        wide.as_ref().map_or(0, |w| size_of::<WideTexts>() + crate::mem_stats::vec_bytes(&w.texts) + w.bytes())
    }
}

/// All code units of a string (`Strings::units16`).
pub enum Units<'a> {
    /// Of a carrier, which has them beside it.
    Lent(&'a [u16]),
    Made(Vec<u16>),
    Kept(Arc<Vec<u16>>),
}

impl Deref for Units<'_> {
    type Target = [u16];

    #[inline]
    fn deref(&self) -> &[u16] {
        match self {
            Units::Lent(u) => u,
            Units::Made(u) => u,
            Units::Kept(u) => u,
        }
    }
}

/// How many code units a text has that is no carrier: one for each character, and one more for a character of four
/// bytes. Counted in bytes, which the compiler does many at a time.
pub(crate) fn len16(text: &str) -> usize {
    let count = |block: &[u8]| {
        let (mut chars, mut pairs) = (0_u8, 0_u8);
        for &b in block {
            chars += u8::from(b & 0xc0 != 0x80);
            pairs += u8::from(b >= 0xf0);
        }
        usize::from(chars) + usize::from(pairs)
    };
    text.as_bytes().chunks(255).map(count).sum()
}

/// Where code unit `i` starts in a text, for one of the first that is not the second half of a pair.
pub(crate) fn byte_of(text: &str, i: usize) -> Option<usize> {
    if i >= WIDE_MIN {
        return None;
    }
    let mut at = 0;
    for (byte, c) in text.char_indices() {
        if at >= i {
            return (at == i).then_some(byte);
        }
        at += c.len_utf16();
    }
    None
}

/// Where `needle` first is in `units`.
pub(crate) fn find_units(units: &[u16], needle: &[u16]) -> Option<usize> {
    let Some(&first) = needle.first() else {
        return Some(0);
    };
    let starts = &units[..(units.len() + 1).checked_sub(needle.len())?];
    let mut at = 0;
    while let Some(block) = starts.get(at..).filter(|b| !b.is_empty()) {
        // Whether a block has the unit at all is asked of all its units at once.
        let block = &block[..block.len().min(32)];
        if !block.iter().fold(false, |any, u| any | (*u == first)) {
            at += block.len();
            continue;
        }
        for (i, _) in block.iter().enumerate().filter(|(_, u)| **u == first) {
            if units[at + i..].starts_with(needle) {
                return Some(at + i);
            }
        }
        at += block.len();
    }
    None
}
