//! `TextEdit.textDocument`, which loads and saves its text, and `TextSelection`.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;

use dux_engine::{Engine, Error, Native, Obj, SigId, Slot, Value, builtin::QT_OBJECT, class};
use dux_scene::{Color, HAlign};

use crate::edit::{self, Editor, How};
use crate::field::{self, publish, read, state};
use crate::text_edit::{TEXT_EDIT, text_edit};
use crate::{image, rich_field, text};

pub mod lines;

/// A document cursor edits independently of the visible caret. U+2028 is
/// a soft line break, even in the middle of a larger replacement.
pub fn replace(o: &Obj, range: Range<usize>, text: &str) {
    let normalized;
    let text = if text.contains(['\r', '\u{2029}']) {
        normalized = text.replace("\r\n", "\n").replace(['\r', '\u{2029}'], "\n");
        &normalized
    } else {
        text
    };
    if field::replace_document(o, range, text, How::Single, true) {
        publish(o, false)
    }
}

type R = Result<Value, Error>;

class! {
    pub TEXT_DOCUMENT "TextDocument": QT_OBJECT, mod document {
        kind: Kind::Abstract("TextDocument is only available as a property of TextEdit or TextArea.");
        state: |_| Rc::new(Document::default());
        props {
            SOURCE "source": Ty::Url;
            MODIFIED "modified": Ty::Bool;
            STATUS "status": Ty::Enum("Status"), flag::READONLY;
            ERROR_STRING "errorString": Ty::String, flag::READONLY;
        }
        signals {
            TEXT_DOCUMENT_CHANGED "textDocumentChanged";
        }
        methods {
            "save()" => |d, _| {
                save(d, &d.get(document::SOURCE).text());
                Ok(Value::Undefined)
            };
            "saveAs(QUrl)" => |d, a| {
                let url = a.first().map(Value::text).ok_or_else(|| Error::new("Insufficient arguments"))?;
                if save(d, &url) {
                    d.set_quiet(document::SOURCE, Value::Url(url));
                    d.announce(document::SOURCE);
                }
                Ok(Value::Undefined)
            };
        }
        enums {
            "Status" {
                Null = 0, Loading = 1, Loaded = 2, Saving = 3, Saved = 4, ReadError = 5, WriteError = 6,
                NonLocalFileError = 7
            }
        }
    }
}

const NULL: f64 = 0.0;
const LOADING: f64 = 1.0;
const LOADED: f64 = 2.0;
const SAVING: f64 = 3.0;
const SAVED: f64 = 4.0;
const READ_ERROR: f64 = 5.0;
const WRITE_ERROR: f64 = 6.0;
const NOT_LOCAL: f64 = 7.0;

#[derive(Default)]
pub(crate) struct Document {
    pub(crate) lines: RefCell<lines::Lines>,
}

impl Native for Document {
    fn adopted(&self, d: &Obj, o: &Obj) {
        d.set_quiet(document::MODIFIED, read(o, Editor::is_modified));
    }

    fn filter(&self, d: &Obj, slot: Slot, value: Value) -> Option<Value> {
        let (document::SOURCE, Some(o)) = (slot, d.parent()) else { return Some(value) };
        let url = value.text();
        let value = Value::Url(if url.is_empty() { url } else { image::resolve(&o, &url).into() });
        if d.get(slot).same(&value) {
            return None;
        }
        if d.flag(document::MODIFIED) {
            d.warn(
                "Existing document modified: you should save(), or set modified=false before setting a different source",
            );
            return None;
        }
        d.set_quiet(slot, value.clone());
        d.announce(slot);
        if o.is_complete() {
            load(d, &value.text(), false);
        }
        None
    }

    fn changed(&self, d: &Obj, slot: Slot, _: &Value) {
        if slot == document::MODIFIED
            && let Some(o) = d.parent()
            && read(&o, Editor::is_modified) != d.flag(slot)
        {
            state(&o).editor.borrow_mut().set_modified(d.flag(slot));
        }
    }
}

pub(crate) fn document_of(o: &Obj) -> Option<Obj> {
    // TextInput can store an unrelated QML property at the same slot.
    (o.is_class(&TEXT_EDIT) && o.has_group(text_edit::TEXT_DOCUMENT)).then(|| o.group(text_edit::TEXT_DOCUMENT))?
}

/// A `TextEdit` is made: its file is read, though a text it was given stays.
pub(crate) fn completed(o: &Obj) {
    let Some(d) = document_of(o) else { return };
    let url = d.get(document::SOURCE).text();
    if url.is_empty() {
        return;
    }
    let own = read(o, |e| !e.text().is_empty());
    load(&d, &url, own);
}

/// The text of a `TextEdit` may have changed, and nobody knows yet.
pub(crate) fn changed(o: &Obj) {
    if let Some(d) = document_of(o) {
        d.set(document::MODIFIED, read(o, Editor::is_modified));
    }
}

/// The text came as a whole, from code or from a file.
pub(crate) fn renewed(o: &Obj) {
    state(o).editor.borrow_mut().set_modified(false);
    changed(o);
}

fn local(url: &str) -> Option<PathBuf> {
    crate::local_path(&url::Url::parse(url).ok().filter(|u| u.scheme() == "file")?)
}

fn fail(d: &Obj, status: f64, error: String) {
    d.set(document::STATUS, status);
    d.set(document::ERROR_STRING, Value::str(&error));
    d.warn(&error);
}

/// Reads a file. With `keep` the item has a text that stays.
fn load(d: &Obj, url: &str, keep: bool) {
    let Some(o) = d.parent() else { return };
    if url.is_empty() {
        return d.set(document::STATUS, NULL);
    }
    let Some(path) = local(url) else {
        return fail(d, READ_ERROR, format!("{url} is not a local file, and others are not supported yet"));
    };
    if !path.exists() {
        return fail(d, READ_ERROR, format!("{} does not exist", dux_engine::path_text(&path)));
    }
    d.set(document::STATUS, LOADING);
    d.set(document::ERROR_STRING, Value::str(""));
    match crate::decode::read(&path) {
        Ok(bytes) => {
            if !keep {
                rich_field::load_file(&o, &path, &String::from_utf8_lossy(&bytes));
            }
            d.set(document::STATUS, LOADED);
            renewed(&o);
        }
        Err(e) => fail(d, READ_ERROR, format!("Cannot read: {}", reason(&e))),
    }
}

/// Whether there is a file for it, written or not.
fn save(d: &Obj, url: &str) -> bool {
    let Some(o) = d.parent() else { return false };
    let Some(path) = local(url) else {
        fail(d, NOT_LOCAL, "Can only save to local files".into());
        return false;
    };
    if let Err(e) = std::fs::write(&path, rich_field::for_file(&o, &path)) {
        fail(d, WRITE_ERROR, format!("Cannot save: {}", reason(&e)));
        return true;
    }
    d.set(document::STATUS, SAVING);
    d.set(document::STATUS, SAVED);
    renewed(&o);
    true
}

/// The system's words, without the number Rust adds.
fn reason(e: &std::io::Error) -> String {
    let all = e.to_string();
    all.split(" (os error").next().unwrap_or_default().into()
}

class! {
    pub TEXT_SELECTION "TextSelection": QT_OBJECT, mod selection {
        state: |_| Rc::new(Ends::default());
        props {
            DOCUMENT "document": Ty::Object("TextDocument"), flag::COMPUTED | flag::FINAL;
            START "selectionStart": Ty::Int, flag::COMPUTED | flag::FINAL;
            END "selectionEnd": Ty::Int, flag::COMPUTED | flag::FINAL;
            TEXT "text": Ty::String, flag::COMPUTED | flag::FINAL;
            FONT "font": Ty::Font, flag::COMPUTED | flag::FINAL;
            COLOR "color": Ty::Color, flag::COMPUTED | flag::FINAL;
            ALIGNMENT "alignment": Ty::Int, flag::COMPUTED | flag::FINAL;
        }
        methods {
            "moveSelectionStart(QQuickTextSelection::MoveOperation)(QQuickTextSelection::MoveOperation,int)" => |s, a| shift(s, a, true);
            "moveSelectionEnd(QQuickTextSelection::MoveOperation)(QQuickTextSelection::MoveOperation,int)" => |s, a| shift(s, a, false);
        }
        enums {
            "MoveOperation" {
                NoMove = 0, Start = 1, Up = 2, StartOfLine = 3, StartOfBlock = 4, StartOfWord = 5, PreviousBlock = 6,
                PreviousCharacter = 7, PreviousWord = 8, Left = 9, WordLeft = 10, End = 11, Down = 12, EndOfLine = 13,
                EndOfWord = 14, EndOfBlock = 15, NextBlock = 16, NextCharacter = 17, NextWord = 18, Right = 19,
                WordRight = 20, NextCell = 21, PreviousCell = 22, NextRow = 23, PreviousRow = 24
            }
        }
    }
}

/// What was last told of a selection.
#[derive(Clone)]
struct Seen {
    range: Range<usize>,
    text: String,
    font: Value,
    color: Color,
    align: HAlign,
}

impl Seen {
    fn new(o: &Obj, range: Range<usize>, cursor: usize) -> Self {
        let (font, color, align) = rich_field::format_at(o, cursor);
        Self { text: rich_field::part(o, range.clone()).replace('\n', "\u{2029}"), range, font, color, align }
    }
}

/// The ends in the text as it was last seen, for one that is not a `TextEdit`'s own.
#[derive(Default)]
struct Ends {
    anchor: Cell<usize>,
    cursor: Cell<usize>,
    seen: RefCell<String>,
    told: RefCell<Option<Seen>>,
    document: RefCell<Option<(Obj, u64)>>,
}

impl Native for Ends {
    fn adopted(&self, _: &Obj, o: &Obj) {
        if o.is_class(&TEXT_EDIT) {
            let (range, cursor) = read(o, |e| (e.selection(), e.cursor()));
            self.told.replace(Some(Seen::new(o, range, cursor)));
        }
    }

    fn read(&self, s: &Obj, slot: Slot) -> Value {
        let Some(o) = editor(s) else {
            return match slot {
                selection::DOCUMENT => Value::Null,
                selection::TEXT => "".into(),
                selection::FONT => Value::Font(Rc::default()),
                selection::COLOR => Value::Color(Color::BLACK),
                selection::ALIGNMENT => 1.0.into(),
                _ => Value::Number(-1.0),
            };
        };
        if slot == selection::DOCUMENT {
            return o.group(text_edit::TEXT_DOCUMENT).map_or(Value::Null, Value::Object);
        }
        let of = range(s, &o);
        match slot {
            selection::START => read(&o, |e| e.to_utf16(of.start).into()),
            selection::END => read(&o, |e| e.to_utf16(of.end).into()),
            // As Qt has it between paragraphs.
            selection::TEXT => rich_field::part(&o, of).replace('\n', "\u{2029}").into(),
            _ => {
                let (font, color, align) = rich_field::format_at(&o, both(s, &o).1);
                match slot {
                    selection::FONT => font,
                    selection::COLOR => Value::Color(color),
                    _ => match align {
                        HAlign::Start | HAlign::Left => 1.0,
                        HAlign::Right => 2.0,
                        HAlign::Center => 4.0,
                        HAlign::Justify => 8.0,
                    }
                    .into(),
                }
            }
        }
    }

    fn filter(&self, s: &Obj, slot: Slot, value: Value) -> Option<Value> {
        match slot {
            selection::DOCUMENT => {
                self.join(s, value.as_object());
                return None;
            }
            _ if (selection::START..=selection::ALIGNMENT).contains(&slot) => {}
            _ => return Some(value),
        }
        let Some(o) = editor(s) else {
            s.warn("a TextSelection without a document selects nothing");
            return None;
        };
        let of = range(s, &o);
        if slot == selection::TEXT {
            let with = value.text();
            field::replace(&o, of.clone(), &with, How::Single, !is_own(s));
            publish(&o, false);
            let end = of.start + edit::unix(&with).len();
            put(s, &o, end, end);
            return None;
        }
        match (slot, &value) {
            (selection::FONT, Value::Font(font)) => rich_field::set_font(&o, of.clone(), font),
            (selection::COLOR, _) => rich_field::set_color(&o, of.clone(), value.as_color()),
            (selection::ALIGNMENT, _) => {
                rich_field::set_align(&o, of.clone(), text::h_align_of(value.number()));
            }
            _ => {}
        }
        if matches!(slot, selection::FONT | selection::COLOR | selection::ALIGNMENT) {
            tell(s);
            return None;
        }
        let n = value.number();
        let Some(at) = read(&o, |e| e.from_utf16(n as usize)).filter(|_| n >= 0.0) else {
            s.warn(&format!("position {n} is out of range"));
            return None;
        };
        match slot {
            selection::START if at != of.start => put(s, &o, at, at),
            selection::END if at != of.end => put(s, &o, both(s, &o).0, at),
            _ => {}
        }
        None
    }

    fn destroyed(&self, _: &Obj) {
        self.leave();
    }
}

impl Ends {
    fn leave(&self) {
        if let Some((o, id)) = self.document.take() {
            o.disconnect(id);
        }
    }

    fn join(&self, s: &Obj, document: Option<Obj>) {
        if is_own(s) {
            return s.warn("the document of a cursorSelection is its TextEdit's");
        }
        self.leave();
        self.anchor.set(0);
        self.cursor.set(0);
        if let Some(o) = document.and_then(|d| d.parent()) {
            *self.seen.borrow_mut() = read(&o, |e| e.text().into());
            let w = s.downgrade();
            let id = o.on(SigId::changed(field::field::TEXT), move |_, _| {
                let Some(s) = w.upgrade() else { return };
                tell(&s);
            });
            self.told.replace(Some(Seen::new(&o, 0..0, 0)));
            *self.document.borrow_mut() = Some((o, id));
        }
        s.announce(selection::DOCUMENT);
    }

    /// Follows what others did to the text: positions after a change move along with what is behind it.
    fn catch_up(&self, now: &str) {
        let old = self.seen.replace(now.into());
        if old == now {
            return;
        }
        let same = |(a, b): &((usize, char), char)| a.1 == *b;
        let before: usize = old.char_indices().zip(now.chars()).take_while(same).map(|(_, c)| c.len_utf8()).sum();
        let ends = old[before..].chars().rev().zip(now[before..].chars().rev());
        let after: usize = ends.take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum();
        for end in [&self.anchor, &self.cursor] {
            let at = end.get();
            end.set(if at >= old.len() - after { now.len() - (old.len() - at) } else { at.min(before) });
        }
    }
}

fn is_own(s: &Obj) -> bool {
    s.parent().is_some_and(|o| {
        o.is_class(&TEXT_EDIT)
            && o.has_group(text_edit::CURSOR_SELECTION)
            && o.group(text_edit::CURSOR_SELECTION).as_ref() == Some(s)
    })
}

fn ends(s: &Obj) -> &Ends {
    s.state().expect("only selections have ends")
}

fn editor(s: &Obj) -> Option<Obj> {
    if is_own(s) {
        return s.parent();
    }
    ends(s).document.borrow().as_ref().map(|(o, _)| o.clone()).filter(|o| !o.is_destroyed())
}

/// The fixed end and the one that moves.
fn both(s: &Obj, o: &Obj) -> (usize, usize) {
    if is_own(s) {
        return read(o, |e| (e.anchor(), e.cursor()));
    }
    read(o, |e| ends(s).catch_up(e.text()));
    settled(o, ends(s).anchor.get(), ends(s).cursor.get())
}

fn settled(o: &Obj, anchor: usize, cursor: usize) -> (usize, usize) {
    read(o, |e| e.doc().map_or((anchor, cursor), |d| d.settle(anchor, cursor)))
}

fn range(s: &Obj, o: &Obj) -> Range<usize> {
    let (a, b) = both(s, o);
    a.min(b)..a.max(b)
}

fn put(s: &Obj, o: &Obj, anchor: usize, cursor: usize) {
    if is_own(s) {
        return field::select(o, anchor, cursor);
    }
    ends(s).anchor.set(anchor);
    ends(s).cursor.set(settled(o, anchor, cursor).1);
    tell(s);
}

/// Announces what is no longer as it was last told.
fn tell(s: &Obj) {
    let Some(o) = editor(s) else { return };
    let now = Seen::new(&o, range(s, &o), both(s, &o).1);
    let old = ends(s).told.replace(Some(now.clone()));
    let told = |same: fn(&Seen, &Seen) -> bool| old.as_ref().is_some_and(|old| same(old, &now));
    for (slot, same) in [
        (selection::START, told(|a, b| a.range.start == b.range.start)),
        (selection::END, told(|a, b| a.range.end == b.range.end)),
        (selection::TEXT, told(|a, b| a.text == b.text)),
        (selection::FONT, told(|a, b| a.font.same(&b.font))),
        (selection::COLOR, told(|a, b| a.color == b.color)),
        (selection::ALIGNMENT, told(|a, b| a.align == b.align)),
    ] {
        if !same {
            s.announce(slot);
        }
    }
}

/// The selection of a `TextEdit` may have changed, or how it looks.
pub(crate) fn selected(o: &Obj) {
    if o.has_group(text_edit::CURSOR_SELECTION)
        && let Some(s) = o.group(text_edit::CURSOR_SELECTION)
    {
        tell(&s);
    }
}

/// `false` when it couldn't go all the way.
fn shift(s: &Obj, a: &[Value], start: bool) -> R {
    let Some(op) = a.first().map(|v| v.number() as u32) else { return Err(Error::new("Insufficient arguments")) };
    let Some(o) = editor(s) else { return Ok(false.into()) };
    let (anchor, cursor) = both(s, &o);
    let of = range(s, &o);
    let (mut at, mut moved) = (cursor, true);
    // As with arrow keys, the first letter goes to the end of what is selected.
    let count = a.get(1).map_or(1, |n| n.number() as usize);
    if count == 0 {
        return Ok(true.into());
    }
    let mut end = (start && !of.is_empty()).then_some(match op {
        7 | 9 => Some(of.start),
        17 | 19 => Some(of.end),
        _ => None,
    });
    for _ in 0..count {
        let to = end.take().flatten().or_else(|| step(&o, at, op));
        moved = op == 0 || to.is_some_and(|to| to != at);
        at = to.unwrap_or(at);
        if !moved {
            break;
        }
    }
    if start {
        put(s, &o, at, at)
    } else {
        put(s, &o, anchor, at)
    }
    Ok(moved.into())
}

fn step(o: &Obj, at: usize, op: u32) -> Option<usize> {
    match op {
        2 | 12 => return field::line_from(o, at, op == 12),
        3 | 13 => return Some(field::line_end_at(o, at, op == 13)),
        _ => {}
    }
    read(o, |e| {
        let text = e.text();
        let paragraph = edit::paragraph_at(text, at);
        Some(match op {
            0 => at,
            1 => 0,
            4 => paragraph.start,
            5 => e.word_at(at).start.min(at),
            6 => edit::paragraph_at(text, text[..paragraph.start].char_indices().next_back()?.0).start,
            7 | 9 => edit::previous_letter(text, at),
            8 | 10 => edit::previous_word(text, at),
            11 => text.len(),
            14 => e.word_at(at).end.max(at),
            15 => paragraph.end,
            16 => paragraph.end + text[paragraph.end..].chars().next()?.len_utf8(),
            17 | 19 => edit::next_letter(text, at),
            18 | 20 => edit::next_word(text, at),
            21..=24 => e.doc()?.next_cell(at, op % 2 == 1, op > 22)?,
            _ => return None,
        })
    })
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("TextDocument", &TEXT_DOCUMENT), ("TextSelection", &TEXT_SELECTION)]);
}

#[test]
fn a_text_input_object_property_is_not_a_document() {
    let input = crate::fixture::create("import QtQuick\nTextInput { property Item keyCatcher: Item {} }");
    assert!(document_of(&input).is_none());
}
