//! A text being edited: its caret, selection and undo. It knows nothing of items. Positions are byte offsets, and QML's
//! are turned into them by [`from_utf16`].

use std::borrow::Cow;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use icu_properties::CodePointSetData;
use icu_properties::props::{Emoji, EmojiModifier, EmojiModifierBase, EmojiPresentation};
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::rich::{Difference, Document, is_break};

/// What differs between `TextInput` and `TextEdit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rules {
    /// Moving the caret ends an undo step. Backspace takes a code point, so that an accent can be typed again.
    Line,
    /// What touches the last change joins its undo step.
    Document,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Typing,
    Backspace,
    Delete,
    /// `insert()`. The caret goes to it when undone.
    Insert,
    /// `remove()`.
    Remove,
    /// Ctrl with Backspace or Delete, a step for each press. As with a selection that went, what follows joins it.
    Word,
    /// From the clipboard or an input method. In a document what is typed right behind it joins it.
    Paste,
    /// Never joined.
    Single,
}

#[derive(Debug)]
struct Change {
    at: usize,
    removed: String,
    inserted: String,
}

#[derive(Debug)]
struct Step {
    /// Of the last change.
    kind: How,
    /// The last change only took a selection, or was `remove()`.
    emptied: bool,
    /// A word erase starts with an implicit selection, visible only on redo.
    word_caret: Option<usize>,
    changes: Vec<Change>,
    /// The caret before, and the selection's other end if the selection is what went first.
    before: (usize, usize),
    docs: Docs,
}

/// The formatted text before and after a step, if it was one. There can be thousands of steps, so what a long one has
/// in both is left out.
#[derive(Debug)]
enum Docs {
    Whole([Option<Rc<Document>>; 2]),
    Differing(Box<Difference>),
}

impl Docs {
    fn new(old: Option<Rc<Document>>, new: Option<Rc<Document>>) -> Self {
        match (&old, &new) {
            (Some(a), Some(b)) if Rc::ptr_eq(&a.base, &b.base) => Self::Differing(Box::new(Difference::new(a, b))),
            _ => Self::Whole([old, new]),
        }
    }

    /// The one before or after, given the other as it is now.
    fn get(&self, after: bool, other: Option<&Rc<Document>>) -> Option<Rc<Document>> {
        match self {
            Self::Whole(docs) => docs[usize::from(after)].clone(),
            Self::Differing(d) => other.map(|doc| Rc::new(d.apply(doc, after))),
        }
    }
}

/// What happened to the text since a document last heard of it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pending {
    /// How many bytes at the start and at the end are as they were.
    pub same: [usize; 2],
    /// It was set anew, which counts as a change of all of it.
    pub anew: bool,
}

impl Pending {
    fn and(before: Option<Self>, [head, tail]: [usize; 2], anew: bool) -> Self {
        let Self { same: [a, b], anew: was } = before.unwrap_or(Self { same: [usize::MAX; 2], anew });
        Self { same: [a.min(head), b.min(tail)], anew: was || anew }
    }
}

#[derive(Debug)]
pub struct Editor {
    rules: Rules,
    text: String,
    /// The same with its formats, unless it has none.
    doc: Option<Rc<Document>>,
    cursor: usize,
    /// The selection's other end.
    anchor: usize,
    /// An undo can restore selected text without publishing new selection bounds.
    pub restored_selection: bool,
    done: Vec<Step>,
    undone: Vec<Step>,
    /// The next change starts a step.
    sealed: bool,
    /// How many steps were done when the text was last loaded or saved. `None` when undoing doesn't lead there.
    clean: Option<usize>,
    /// Counts the texts there were.
    version: u64,
    /// How many bytes at the start and at the end no change has touched since somebody asked.
    kept: Cell<Option<[usize; 2]>>,
    /// A part of the text that somebody asked about, until it or its place changes.
    followed: Cell<Option<(usize, usize)>>,
    // Edits are published even when there is no text layout yet.
    pub(crate) pending: Cell<Option<Pending>>,
    /// A position in bytes and in UTF-16, near which the next one asked for often is, and the length in UTF-16.
    near: Cell<(usize, usize)>,
    units: Cell<Option<usize>>,
}

impl Editor {
    pub fn new(rules: Rules) -> Self {
        let (done, undone) = (Vec::new(), Vec::new());
        let text = String::new();
        Self {
            rules,
            text,
            doc: None,
            cursor: 0,
            anchor: 0,
            restored_selection: false,
            done,
            undone,
            sealed: true,
            clean: Some(0),
            version: 0,
            kept: Cell::default(),
            followed: Cell::default(),
            pending: Cell::default(),
            near: Cell::default(),
            units: Cell::default(),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Another one for each text.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// How many bytes at the start and at the end are as they were the last time this was asked. All of them twice
    /// when nothing changed.
    pub fn take_kept(&self) -> [usize; 2] {
        self.kept.take().unwrap_or([self.text.len(); 2])
    }

    /// Gives the part followed so far if it is as it was, and follows another.
    pub fn follow(&self, part: Option<&Range<usize>>) -> Option<Range<usize>> {
        self.followed.replace(part.map(|r| (r.start, r.end))).map(|(start, end)| start..end)
    }

    /// Before a range is replaced.
    fn touch(&mut self, range: &Range<usize>, with: &str) {
        let after = self.text.len() - range.end;
        self.pending.set(Some(Pending::and(self.pending.get(), [range.start, after], false)));
        let [head, tail] = self.kept.get().unwrap_or([range.start, after]);
        self.kept.set(Some([head.min(range.start), tail.min(after)]));
        self.followed.update(|part| part.filter(|(_, end)| range.start >= *end));
        if self.near.get().0 > range.start {
            let n = self.to_utf16(range.start);
            self.near.set((range.start, n));
        }
        if let Some(n) = self.units.get() {
            self.units.set(Some(n + units(with.as_bytes()) - units(&self.text.as_bytes()[range.clone()])));
        }
        self.version += 1;
    }

    /// Like the function, without counting from the start each time.
    pub fn to_utf16(&self, at: usize) -> usize {
        let (byte, before) = self.near.get();
        let n = if at == 0 {
            // Where the caret of a new text is. It leads nowhere.
            return 0;
        } else if at == self.text.len()
            && let Some(n) = self.units.get()
        {
            n
        } else if at >= byte {
            before + units(&self.text.as_bytes()[byte..at])
        } else if at < byte - at {
            to_utf16(&self.text, at)
        } else {
            before - units(&self.text.as_bytes()[at..byte])
        };
        if at == self.text.len() {
            self.units.set(Some(n));
        } else {
            self.near.set((at, n));
        }
        n
    }

    pub fn from_utf16(&self, at: usize) -> Option<usize> {
        let (mut byte, mut before) = self.near.get();
        while before > at {
            let to = self.text.floor_char_boundary(byte.saturating_sub(1024));
            before -= units(&self.text.as_bytes()[to..byte]);
            byte = to;
        }
        let found = byte + from_utf16(&self.text[byte..], at - before)?;
        self.near.set((found, before + units(&self.text.as_bytes()[byte..found])));
        Some(found)
    }

    /// Qt locates an interior UTF-16 position at the next grapheme boundary.
    /// Editing ranges still use the original position.
    pub fn rectangle_position(&self, units: usize) -> Option<usize> {
        let at = self.from_utf16(units)?;
        let mut cursor = GraphemeCursor::new(at, self.text.len(), true);
        if self.to_utf16(at) == units && cursor.is_boundary(&self.text, 0).ok()? {
            Some(at)
        } else {
            Some(next_letter(&self.text, at))
        }
    }

    pub fn doc(&self) -> Option<&Rc<Document>> {
        self.doc.as_ref()
    }

    /// The same text for another font.
    pub fn set_doc(&mut self, doc: Document) {
        self.doc = Some(Rc::new(doc));
    }

    pub fn is_modified(&self) -> bool {
        self.clean != Some(self.done.len())
    }

    pub fn set_modified(&mut self, on: bool) {
        self.clean = (!on).then_some(self.done.len());
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn word_at(&self, at: usize) -> Range<usize> {
        word_at(self.rules, &self.text, at)
    }

    /// The selection's fixed end.
    pub fn anchor(&self) -> usize {
        self.settled(self.cursor).0
    }

    pub fn selection(&self) -> Range<usize> {
        let anchor = self.anchor();
        self.cursor.min(anchor)..self.cursor.max(anchor)
    }

    /// Tables have a say in what is selected.
    fn settled(&self, cursor: usize) -> (usize, usize) {
        self.doc.as_ref().map_or((self.anchor, cursor), |d| d.settle(self.anchor, cursor))
    }

    /// Another text, without a way back.
    pub fn set_text(&mut self, text: String) {
        self.restored_selection = false;
        if self.text != text {
            // A log that grows stays what it was at its start.
            let [head, tail] = common(self.text.as_bytes(), text.as_bytes());
            // They overlap where lines repeat, as in "aa" and "aaa", and a part can't be kept as both.
            let tail = tail.min(self.text.len().min(text.len()) - head);
            self.pending.set(Some(Pending::and(self.pending.get(), [head, tail], true)));
            let [before, after] = self.kept.get().unwrap_or([usize::MAX; 2]);
            self.kept.set(Some([head.min(before), tail.min(after)]));
            self.followed.take();
            self.version += 1;
        }
        self.near.take();
        self.units.take();
        self.text = text;
        self.doc = None;
        self.cursor = if self.rules == Rules::Line { self.text.len() } else { 0 };
        self.anchor = self.cursor;
        self.forget();
    }

    /// The same with formatted text.
    pub fn set_rich(&mut self, doc: Document) {
        self.set_text(doc.flat());
        self.set_doc(doc);
    }

    pub fn forget(&mut self) {
        self.done.clear();
        self.undone.clear();
        self.sealed = true;
        self.clean = Some(0);
    }

    /// Moves the caret. The selection stays with it, or goes.
    pub fn move_to(&mut self, at: usize, select: bool) {
        self.restored_selection = false;
        let at = at.min(self.text.len());
        if !select {
            self.anchor = at;
        }
        let from = std::mem::replace(&mut self.cursor, at);
        self.cursor = self.settled(at).1;
        self.sealed |= self.cursor != from;
    }

    pub fn select(&mut self, anchor: usize, cursor: usize) {
        self.sealed |= self.rules == Rules::Line && self.anchor != anchor;
        self.restored_selection = false;
        self.anchor = anchor;
        let from = std::mem::replace(&mut self.cursor, cursor);
        self.cursor = self.settled(cursor).1;
        self.sealed |= self.cursor != from;
    }

    /// The text with `with` in place of `range`.
    pub fn preview(&self, range: Range<usize>, with: &str) -> String {
        [&self.text[..range.start], with, &self.text[range.end..]].concat()
    }

    /// Puts `with` in place of `range` and the caret after it.
    pub fn replace(&mut self, range: Range<usize>, with: &str, kind: How) {
        let end = range.start + with.len();
        self.change(range, with, kind, None);
        (self.cursor, self.anchor) = (end, end);
    }

    /// The same away from the caret, which stays at its letter, as the selection's ends do.
    pub fn replace_aside(&mut self, range: Range<usize>, with: &str, kind: How) {
        let ends = self.after(&range, with.len());
        self.change(range, with, kind, None);
        (self.cursor, self.anchor) = ends;
    }

    /// Where the caret and the selection's other end are once a range has another length.
    fn after(&self, range: &Range<usize>, len: usize) -> (usize, usize) {
        let follow = |p: usize| match p {
            p if p >= range.end => p - range.len() + len,
            // As if the old text went first, and the new one came where they then are.
            p if p >= range.start => range.start + len,
            p => p,
        };
        (follow(self.cursor), follow(self.anchor))
    }

    /// Another version of the formatted text, which differs from this one in a range only. The caret goes to `cursor`, or
    /// stays at its letter.
    pub fn rewrite(&mut self, doc: Document, range: Range<usize>, cursor: Option<usize>, kind: How) {
        let with = &*doc.part(range.start..doc.len() - (self.text.len() - range.end));
        let ends = cursor.map_or_else(|| self.after(&range, with.len()), |c| (c, c));
        self.change(range, with, kind, Some(Rc::new(doc)));
        (self.cursor, self.anchor) = ends;
    }

    /// The same text with other formats.
    pub fn restyle(&mut self, doc: Document) {
        let doc = Some(Rc::new(doc));
        let docs = Docs::new(std::mem::replace(&mut self.doc, doc.clone()), doc);
        self.forget_undone();
        self.done.push(Step {
            kind: How::Single,
            emptied: false,
            word_caret: None,
            changes: Vec::new(),
            before: (self.cursor, self.cursor),
            docs,
        });
    }

    fn forget_undone(&mut self) {
        self.undone.clear();
        self.clean = self.clean.filter(|n| *n <= self.done.len());
    }

    fn change(&mut self, range: Range<usize>, with: &str, kind: How, doc: Option<Rc<Document>>) {
        self.restored_selection = false;
        // Even at a word boundary TextInput keeps the command for undo.
        if range.is_empty() && with.is_empty() && !(self.rules == Rules::Line && kind == How::Word) {
            return;
        }
        let anchor = if range == self.selection() { self.anchor } else { self.cursor };
        let emptied = with.is_empty() && (range == self.selection() || matches!(kind, How::Remove | How::Word));
        let word_caret = (kind == How::Word && anchor == self.cursor).then_some(if self.cursor == range.start {
            range.end
        } else {
            range.start
        });
        let change = Change { at: range.start, removed: self.text[range.clone()].into(), inserted: with.into() };
        if change.removed != with {
            self.touch(&range, with);
        }
        self.text.replace_range(range, with);
        let old = std::mem::replace(&mut self.doc, doc.clone());
        self.forget_undone();
        // What was saved can be come back to.
        let saved = self.clean == Some(self.done.len());
        let joined = self.done.last_mut().filter(|s| joins(self.rules, self.sealed, s, &change, kind));
        match joined.filter(|_| !saved) {
            Some(s) => {
                (s.kind, s.emptied) = (kind, emptied);
                s.changes.push(change);
                s.docs = Docs::new(s.docs.get(false, old.as_ref()), doc);
            }
            None => self.done.push(Step {
                kind,
                emptied,
                word_caret,
                changes: vec![change],
                before: (self.cursor, anchor),
                docs: Docs::new(old, doc),
            }),
        }
        self.sealed = false;
    }

    pub fn undo_steps(&self) -> usize {
        self.done.len()
    }

    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn undo(&mut self) {
        let Some(step) = self.done.pop() else { return };
        let was_selected = self.cursor != self.anchor;
        for c in step.changes.iter().rev() {
            let range = c.at..c.at + c.inserted.len();
            self.touch(&range, &c.removed);
            self.text.replace_range(range, &c.removed);
            self.cursor = c.at + c.removed.len();
        }
        self.doc = step.docs.get(false, self.doc.as_ref());
        if step.kind == How::Delete {
            self.cursor = step.changes[0].at + step.changes.iter().map(|c| c.removed.len()).sum::<usize>();
        }
        self.anchor = self.cursor;
        if self.rules == Rules::Line && step.kind != How::Insert {
            (self.cursor, self.anchor) = step.before;
        }
        self.restored_selection = !was_selected && self.cursor != self.anchor;
        self.undone.push(step);
        self.sealed = true;
    }

    pub fn redo(&mut self) {
        self.restored_selection = false;
        let Some(step) = self.undone.pop() else { return };
        for c in &step.changes {
            let range = c.at..c.at + c.removed.len();
            self.touch(&range, &c.inserted);
            self.text.replace_range(range, &c.inserted);
            self.cursor = c.at + c.inserted.len();
        }
        self.doc = step.docs.get(true, self.doc.as_ref());
        self.anchor = self.cursor;
        self.done.push(step);
        self.sealed = true;
        // In Qt what the next step takes away is selected again.
        let next = self.undone.last().filter(|s| self.rules == Rules::Line && s.kind != How::Insert);
        if let Some((cursor, anchor)) =
            next.map(|s| (s.word_caret.unwrap_or(s.before.0), s.before.1)).filter(|(cursor, anchor)| cursor != anchor)
        {
            (self.cursor, self.anchor) = (cursor, anchor);
        }
    }

    // Where the keys lead

    pub fn next(&self) -> usize {
        next_letter(&self.text, self.cursor)
    }

    pub fn previous(&self) -> usize {
        previous_letter(&self.text, self.cursor)
    }

    /// Where Backspace erases from.
    pub fn back(&self) -> usize {
        let Some((last, c)) = self.text[..self.cursor].char_indices().next_back() else { return 0 };
        if self.rules == Rules::Line || c.is_ascii() {
            return last;
        }
        let start = self.previous();
        if start < last && emoji_presentation(&self.text[start..self.cursor]) { start } else { last }
    }
}

fn emoji_presentation(cluster: &str) -> bool {
    let mut chars = cluster.chars();
    let Some(base) = chars.next() else { return false };
    match chars.next() {
        Some('\u{fe0e}') => false,
        Some('\u{fe0f}' | '\u{200d}') => CodePointSetData::new::<Emoji>().contains(base),
        Some(c) if CodePointSetData::new::<EmojiModifier>().contains(c) => {
            CodePointSetData::new::<EmojiModifierBase>().contains(base)
        }
        _ => CodePointSetData::new::<EmojiPresentation>().contains(base),
    }
}

fn joins(rules: Rules, sealed: bool, step: &Step, new: &Change, kind: How) -> bool {
    let Some(last) = step.changes.last() else { return false };
    match (rules, kind) {
        (_, How::Single | How::Word | How::Insert | How::Paste) => false,
        (Rules::Line, _) if sealed => false,
        // Pasting even an empty string ends its own undo step.
        (Rules::Line, _) if step.kind == How::Paste => false,
        // Whatever comes after a selection went is one step with that.
        _ if step.emptied => rules == Rules::Line,
        _ if step.kind != kind && (rules, step.kind, kind) != (Rules::Document, How::Paste, How::Typing) => false,
        // A new line is a step of its own.
        (_, How::Typing) => {
            let follows = new.removed.is_empty() && new.at == last.at + last.inserted.len();
            follows && !new.inserted.starts_with('\n') && !last.inserted.ends_with('\n')
        }
        (_, How::Backspace) => new.at + new.removed.len() == last.at,
        (_, How::Delete) => new.at == last.at,
        (_, How::Remove) => false,
    }
}

pub fn next_letter(text: &str, at: usize) -> usize {
    let mut c = GraphemeCursor::new(at, text.len(), true);
    c.next_boundary(text, 0).ok().flatten().unwrap_or(text.len())
}

pub fn previous_letter(text: &str, at: usize) -> usize {
    let mut c = GraphemeCursor::new(at, text.len(), true);
    c.prev_boundary(text, 0).ok().flatten().unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Line,
    /// ASCII punctuation. Other signs are part of their word, as Qt has it.
    Sign,
    Word,
}

fn class(c: char) -> Class {
    match c {
        '\u{2028}' | '\u{2029}' => Class::Line,
        c if is_break(c) => Class::Line,
        c if c.is_whitespace() => Class::Space,
        c if c.is_ascii_punctuation() && c != '_' => Class::Sign,
        _ => Class::Word,
    }
}

/// The start of the next word: after this one, the spaces behind it too.
pub fn next_word(text: &str, at: usize) -> usize {
    let rest = &text[at..];
    let Some(first) = rest.chars().next() else { return at };
    let kind = class(first);
    if kind == Class::Line {
        return at + first.len_utf8();
    }
    let after = rest.trim_start_matches(|c| class(c) == kind);
    text.len() - after.trim_start_matches(|c| class(c) == Class::Space).len()
}

pub fn previous_word(text: &str, at: usize) -> usize {
    let before = text[..at].trim_end_matches(|c| class(c) == Class::Space);
    let Some(last) = before.chars().next_back() else { return 0 };
    let kind = class(last);
    if kind == Class::Line {
        return if before.len() < at { before.len() } else { at - last.len_utf8() };
    }
    before.trim_end_matches(|c| class(c) == kind).len()
}

/// The word or sign at a position, or the one that ends there. In a gap it's the last one before it, which in a line
/// takes the spaces up to the position along.
fn word_at(rules: Rules, text: &str, at: usize) -> Range<usize> {
    let line = rules == Rules::Line;
    let is_gap = |c| matches!(class(c), Class::Space) || line && matches!(class(c), Class::Line);
    let solid = |c: char| Some(class(c)).filter(|c| matches!(c, Class::Word | Class::Sign));
    let after = text[at..].chars().next().and_then(solid);
    if let Some(kind) = after {
        let same = |c| class(c) == kind;
        return text[..at].trim_end_matches(same).len()..text.len() - text[at..].trim_start_matches(same).len();
    }
    let end = text[..at].trim_end_matches(is_gap).len();
    let start = match text[..end].chars().next_back().and_then(solid) {
        Some(kind) => text[..end].trim_end_matches(|c| class(c) == kind).len(),
        None if line => end,
        None => return at..at,
    };
    start..if line { at } else { end }
}

/// The paragraph around a position, without its line break.
pub fn paragraph_at(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].char_indices().rfind(|(_, c)| is_break(*c)).map_or(0, |(i, c)| i + c.len_utf8());
    start..text[at..].find(is_break).map_or(text.len(), |i| at + i)
}

/// How many bytes two texts have in common at their start and at their end.
pub fn common(a: &[u8], b: &[u8]) -> [usize; 2] {
    let same = |n: usize| a.chunks_exact(n).zip(b.chunks_exact(n)).take_while(|(a, b)| a == b).count() * n;
    let at = same(4096);
    let head = at + a[at..].iter().zip(&b[at..]).take_while(|(a, b)| a == b).count();
    let same = |n: usize| a.rchunks_exact(n).zip(b.rchunks_exact(n)).take_while(|(a, b)| a == b).count() * n;
    let n = same(4096);
    let (a, b) = (&a[..a.len() - n], &b[..b.len() - n]);
    [head, n + a.iter().rev().zip(b.iter().rev()).take_while(|(a, b)| a == b).count()]
}

/// QML counts in UTF-16.
pub fn to_utf16(text: &str, at: usize) -> usize {
    units(&text.as_bytes()[..at])
}

/// How many units of UTF-16 the letters that start in here have.
fn units(text: &[u8]) -> usize {
    // Few enough at a time for the sum to fit a byte, which is what makes it fast.
    let of = |b: &u8| u8::from(*b as i8 >= -64) + u8::from(*b >= 0xf0);
    text.chunks(127).map(|c| usize::from(c.iter().map(of).sum::<u8>())).sum()
}

/// Gives `None` past the end. Inside a pair of surrogates it's the pair's start.
pub fn from_utf16(text: &str, at: usize) -> Option<usize> {
    let (mut start, mut units) = (0, 0);
    for part in text.as_bytes().chunks(1024) {
        let more = units + self::units(part);
        if more >= at {
            break;
        }
        (start, units) = (start + part.len(), more);
    }
    // The letter it ends in was counted.
    let start = text.ceil_char_boundary(start);
    for (i, c) in text[start..].char_indices() {
        let i = start + i;
        if units >= at {
            return Some(i);
        }
        units += c.len_utf16();
        if units > at {
            return Some(i);
        }
    }
    (units >= at).then_some(text.len())
}

/// At most `units` of UTF-16, cut between letters.
pub fn shortened(text: &str, units: usize) -> &str {
    if text.len() <= units {
        return text;
    }
    let mut left = units;
    let mut end = 0;
    for g in text.graphemes(true) {
        let n = g.encode_utf16().count();
        if n > left {
            break;
        }
        left -= n;
        end += g.len();
    }
    &text[..end]
}

/// Line breaks as one character each.
pub fn unix(text: &str) -> Cow<'_, str> {
    if !text.contains(['\r', '\u{2028}', '\u{2029}']) {
        return text.into();
    }
    text.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n").into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_editor_knows_what_changed_and_counts_from_nearby() {
        let mut seed = 5u32;
        let mut random = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) as usize % n
        };
        let mut e = Editor::new(Rules::Document);
        e.set_text("aé😀\nb".repeat(1500));
        let mut old = String::new();
        for i in 0..3000 {
            let version = e.version();
            let before = e.text().to_owned();
            let near = |n: usize| e.text().floor_char_boundary(n.min(e.text().len()));
            let from = near(random(e.text().len() + 1));
            let range = from..near(from + random(9));
            match random(8) {
                0 => e.undo(),
                1 => e.redo(),
                2 => e.set_text(format!("{}{}", &e.text()[..range.start], &e.text()[range.end..])),
                _ => e.replace(range, ["", "x", "é", "😀😀", "\n"][random(5)], How::Typing),
            }
            assert!(e.version() != version || e.text() == before, "{i}");
            if random(3) > 0 {
                let at = e.text().floor_char_boundary(random(e.text().len() + 1));
                assert_eq!(e.to_utf16(at), to_utf16(e.text(), at), "{i}");
                let n = random(e.text().len() + 9);
                assert_eq!(e.from_utf16(n), from_utf16(e.text(), n), "{i}");
                assert_eq!(e.to_utf16(e.text().len()), to_utf16(e.text(), e.text().len()), "{i}");
            }
            if random(3) == 0 {
                let ([a, b], [most, end]) = (e.take_kept(), common(old.as_bytes(), e.text().as_bytes()));
                assert!(a <= most && b <= end, "{i}: {a} {b} of {most} {end}");
                old = e.text().to_owned();
            }
        }
        e.take_kept();
        let len = e.text().len();
        assert_eq!(e.take_kept(), [len; 2]);
        let at = e.text().floor_char_boundary(9);
        e.replace(at..at, "x", How::Insert);
        assert_eq!(e.take_kept(), [at, len - at]);
    }

    #[test]
    fn rectangles_inside_a_grapheme_use_its_end() {
        for rules in [Rules::Line, Rules::Document] {
            let mut editor = Editor::new(rules);
            for cluster in ["e\u{301}", "א\u{5b0}", "👩🏽‍💻", "🇨🇦", "👨‍👩‍👧‍👦"] {
                editor.set_text(format!("a{cluster}x"));
                assert_eq!(editor.rectangle_position(1), Some(1));
                for i in 2..=1 + cluster.encode_utf16().count() {
                    assert_eq!(editor.rectangle_position(i), Some(1 + cluster.len()), "{cluster} at {i}");
                }
            }
        }
    }

    #[test]
    fn positions_count_in_utf16() {
        let s = "a😀é";
        assert_eq!([0, 1, 2, 3, 4].map(|i| from_utf16(s, i)), [Some(0), Some(1), Some(1), Some(5), Some(7)]);
        assert_eq!(from_utf16(s, 5), None);
        assert_eq!([0, 1, 5, 7].map(|i| to_utf16(s, i)), [0, 1, 3, 4]);
        let long = s.repeat(700);
        for (units, (i, _)) in (0..).step_by(4).zip(long.char_indices().step_by(3)) {
            assert_eq!([to_utf16(&long, i), from_utf16(&long, units).unwrap()], [units, i]);
            assert_eq!(from_utf16(&long, units + 2), Some(i + 1), "inside of a pair");
        }
        assert_eq!([0, 2, 3, 9].map(|n| shortened(s, n)), ["", "a", "a😀", s]);
    }

    #[test]
    fn typing_after_empty_paste_undoes_separately() {
        for kind in [How::Paste, How::Delete] {
            let mut e = Editor::new(Rules::Line);
            e.set_text("abc".into());
            e.move_to(0, false);
            e.move_to(3, true);
            e.replace(e.selection(), "", kind);
            e.replace(e.selection(), "x", How::Typing);
            e.undo();
            if kind == How::Paste {
                assert_eq!(e.text(), "");
                e.undo();
            }
            assert_eq!(e.text(), "abc");
            assert_eq!(e.selection(), 0..3);
        }
    }

    #[test]
    fn redoing_a_word_deletion_selects_the_next_word_to_go() {
        for joined in [false, true] {
            for (start, first, second, cursor, result) in [(13, 8..13, 4..8, 4, "one X"), (0, 0..4, 0..4, 4, "Xthree")]
            {
                let mut e = Editor::new(Rules::Line);
                e.set_text("one two three".into());
                e.move_to(start, false);
                e.replace(first, "", How::Word);
                e.replace(second, "", How::Word);
                if joined {
                    e.replace(e.selection(), "z", How::Typing);
                }
                e.undo();
                assert!(e.selection().is_empty());
                e.undo();
                e.redo();
                assert_eq!(e.cursor(), cursor);
                assert_eq!(&e.text()[e.selection()], "two ");
                e.replace(e.selection(), "X", How::Typing);
                assert_eq!(e.text(), result);
            }
        }
    }

    #[test]
    fn words() {
        let s = "one, two  x\n  y";
        let mut at = 0;
        let mut stops = Vec::new();
        while at < s.len() {
            at = next_word(s, at);
            stops.push(at);
        }
        assert_eq!(stops, [3, 5, 10, 11, 12, 14, 15]);
        let words = |r| [3, 4, 6, 9, 10, 11, 13].map(|i| &s[word_at(r, s, i)]);
        assert_eq!(words(Rules::Document), [",", ",", "two", "two", "x", "x", ""]);
        assert_eq!(words(Rules::Line), [",", ",", "two", "two ", "x", "x", "x\n "]);
        assert_eq!([15, 14, 12, 10, 4].map(|i| previous_word(s, i)), [14, 12, 11, 5, 3]);
    }

    #[test]
    fn a_step_takes_what_was_typed_in_one_go() {
        let mut e = Editor::new(Rules::Document);
        for c in ["a", "b", "\n", "c"] {
            e.replace(e.selection(), c, How::Typing);
        }
        e.undo();
        assert_eq!((e.text(), e.cursor()), ("ab\n", 3));
        e.undo();
        assert_eq!((e.text(), e.cursor()), ("ab", 2));
        e.redo();
        e.redo();
        assert_eq!((e.text(), e.cursor()), ("ab\nc", 4));
        e.move_to(0, false);
        e.replace_aside(1..2, "xyz", How::Single);
        assert_eq!((e.text(), e.cursor(), e.can_redo()), ("axyz\nc", 0, false));
    }
}
