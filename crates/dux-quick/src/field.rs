//! What `TextInput` and `TextEdit` share: the text with its caret and selection as properties, its layout and its
//! drawing. The rules of editing are those of `edit`, and `field_input` brings the keys and the mouse.

use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use dux_engine::{Error, Native, Obj, SigId, Slot, Value, builtin, class};
use dux_scene::{
    Clipboard, ClipboardKind, Cmd, DisplayList, HAlign, Paint, Point, Rect, RectCmd, TextCmd, TextRequest,
    TextStyleEffect, TextWrap,
};

use crate::edit::{self, Editor, How, Rules};
pub use crate::field_input::INPUT;
use crate::field_input::{self, Clicks};
use crate::field_view::{Echo, Page, Row, View, document_rtl, shift};
use crate::item::{self, ITEM, Visual, item as i};
use crate::mask::Mask;
use crate::rich::{self, is_break};
use crate::rich_field::{self, Written};
use crate::text_document;
use crate::text_edit::text_edit as e;
use crate::text_input::{self, TEXT_INPUT, text_input as t};
use crate::{fonts, host, pictures, text};

type R = Result<Value, Error>;

class! {
    pub FIELD "QQuickField": ITEM, mod field {
        kind: Kind::Abstract("");
        state: |o| Rc::new(Field::new(if o.is_class(&TEXT_INPUT) { Rules::Line } else { Rules::Document }));
        fixed: ["implicitWidth", "implicitHeight"];
        props {
            TEXT "text": Ty::String, flag::COMPUTED;
            LENGTH "length": Ty::Int, flag::READONLY;
            COLOR "color": Ty::Color;
            SELECTION_COLOR "selectionColor": Ty::Color => Def::Color(0.0, 0.0, 128.0 / 255.0, 1.0);
            SELECTED_TEXT_COLOR "selectedTextColor": Ty::Color => Def::Color(1.0, 1.0, 1.0, 1.0);
            FONT "font": Ty::Font;
            H_ALIGN "horizontalAlignment": Ty::Enum("HAlignment"), flag::RESET => Def::Num(1.0);
            EFFECTIVE_H_ALIGN "effectiveHorizontalAlignment": Ty::Enum("HAlignment"), flag::READONLY => Def::Num(1.0);
            V_ALIGN "verticalAlignment": Ty::Enum("VAlignment") => Def::Num(32.0);
            WRAP "wrapMode": Ty::Enum("WrapMode");
            READ_ONLY "readOnly": Ty::Bool;
            CURSOR_VISIBLE "cursorVisible": Ty::Bool;
            CURSOR_POSITION "cursorPosition": Ty::Int;
            CURSOR_RECTANGLE "cursorRectangle": Ty::Rect, flag::READONLY;
            CURSOR_DELEGATE "cursorDelegate": Ty::Component;
            OVERWRITE "overwriteMode": Ty::Bool;
            SELECTION_START "selectionStart": Ty::Int, flag::READONLY;
            SELECTION_END "selectionEnd": Ty::Int, flag::READONLY;
            SELECTED_TEXT "selectedText": Ty::String, flag::READONLY | flag::COMPUTED;
            HINTS "inputMethodHints": Ty::Enum("");
            FOCUS_ON_PRESS "activeFocusOnPress": Ty::Bool => Def::Bool(true);
            PERSISTENT "persistentSelection": Ty::Bool;
            BY_MOUSE "selectByMouse": Ty::Bool => Def::Bool(true);
            MOUSE_MODE "mouseSelectionMode": Ty::Enum("SelectionMode");
            PREEDIT "preeditText": Ty::String, flag::READONLY;
            CAN_PASTE "canPaste": Ty::Bool, flag::READONLY | flag::COMPUTED;
            CAN_UNDO "canUndo": Ty::Bool, flag::READONLY;
            CAN_REDO "canRedo": Ty::Bool, flag::READONLY;
            COMPOSING "inputMethodComposing": Ty::Bool, flag::READONLY;
            CONTENT_WIDTH "contentWidth": Ty::Real, flag::READONLY;
            CONTENT_HEIGHT "contentHeight": Ty::Real, flag::READONLY;
            RENDER_TYPE "renderType": Ty::Enum("RenderType");
            PADDING "padding": Ty::Real, flag::RESET;
            TOP_PADDING "topPadding": Ty::Real, flag::RESET;
            LEFT_PADDING "leftPadding": Ty::Real, flag::RESET;
            RIGHT_PADDING "rightPadding": Ty::Real, flag::RESET;
            BOTTOM_PADDING "bottomPadding": Ty::Real, flag::RESET;
        }
        signals {
            CONTENT_SIZE "contentSizeChanged";
            EDITED "textEdited"();
            FINISHED "editingFinished"();
        }
        methods {
            "selectAll()" => |o, _| {
                select_all(o);
                Ok(Value::Undefined)
            };
            "selectWord()" => |o, _| {
                let word = read(o, |e| e.word_at(e.cursor()));
                select(o, word.start, word.end);
                Ok(Value::Undefined)
            };
            "select(int,int)" => |o, a| {
                let (from, to) = (position(o, a.first()), position(o, a.get(1)));
                if let (Some(from), Some(to)) = (from, to) {
                    select(o, from, to);
                }
                Ok(Value::Undefined)
            };
            "deselect()" => |o, _| {
                deselect(o);
                Ok(Value::Undefined)
            };
            "isRightToLeft(int,int)" => is_right_to_left;
            "cut()" => |o, _| {
                cut(o, by_method(o));
                Ok(Value::Undefined)
            };
            "copy()" => |o, _| {
                copy(o, ClipboardKind::Clipboard);
                Ok(Value::Undefined)
            };
            "paste()" => |o, _| {
                paste(o, ClipboardKind::Clipboard, by_method(o));
                Ok(Value::Undefined)
            };
            "undo()" => |o, _| {
                undo(o, by_method(o));
                Ok(Value::Undefined)
            };
            "redo()" => |o, _| {
                redo(o, by_method(o));
                Ok(Value::Undefined)
            };
            "insert(int,QString)" => |o, a| {
                if let (Some(at), Some(text)) = (position(o, a.first()), a.get(1)) {
                    let text = text.text();
                    let changed = if rich_field::is_rich(o) {
                        state(o).column.set(None);
                        rich_field::insert_text(o, at, &text);
                        true
                    } else {
                        replace(o, at..at, &text, How::Insert, true)
                    };
                    publish(o, by_method(o) && changed);
                }
                Ok(Value::Undefined)
            };
            "remove(int,int)" => |o, a| {
                let changed = replace(o, range(o, a), "", How::Remove, true);
                publish(o, by_method(o) && changed);
                Ok(Value::Undefined)
            };
            "clear()" => |o, _| {
                state(o).drop_preedit();
                let all = read(o, |e| 0..e.text().len());
                replace(o, all, "", How::Single, false);
                publish(o, false);
                Ok(Value::Undefined)
            };
            "positionToRectangle(int)" => |o, a| {
                let pos = units(a.first()).and_then(|n| read(o, |e| e.rectangle_position(n)));
                Ok(pos.map_or(Value::rect(Rect::default()), |at| {
                    let mut r = rectangle(o, at);
                    if state(o).is_line() {
                        // A TextInput's is without its padding, unlike `cursorRectangle`.
                        r.x -= o.num(field::LEFT_PADDING);
                        r.y -= o.num(field::TOP_PADDING);
                    }
                    Value::rect(r)
                }))
            };
            "moveCursorSelection(int,QQuickTextEdit::SelectionMode)(int)" => |o, a| {
                if let Some(at) = position(o, a.first()) {
                    let words = a.get(1).is_some_and(|m| m.number() == 1.0);
                    select_to(o, read(o, Editor::anchor), at, words);
                }
                Ok(Value::Undefined)
            };
            "getText(int,int)" => |o, a| Ok(rich_field::part(o, range(o, a)).into());
        }
        enums {
            "HAlignment" { AlignLeft = 1, AlignRight = 2, AlignHCenter = 4 }
            "VAlignment" { AlignTop = 32, AlignBottom = 64, AlignVCenter = 128 }
            "WrapMode" { NoWrap = 0, WordWrap = 1, WrapAnywhere = 3, WrapAtWordBoundaryOrAnywhere = 4, Wrap = 4 }
            "SelectionMode" { SelectCharacters = 0, SelectWords = 1 }
            "RenderType" { QtRendering = 0, NativeRendering = 1, CurveRendering = 2 }
        }
    }
}

/// How long a selection is before its text is only made when it is read.
const MUCH: usize = 4096;
const PADDINGS: [Slot; 4] = [field::TOP_PADDING, field::LEFT_PADDING, field::RIGHT_PADDING, field::BOTTOM_PADDING];

/// What is told after a change, in this order.
#[derive(Clone, Copy, Debug)]
enum Told {
    Edited,
    Text,
    Implicit,
    Lines,
    Content,
    Baseline,
    Display,
    Preedit,
    Composing,
    Acceptable,
    SelectedText,
    SelectionStart,
    SelectionEnd,
    CursorPosition,
    CursorRectangle,
    CanUndo,
    CanRedo,
}

/// `TextEdit` tells of its size first, `TextInput` of its text.
const PAGE: [Told; 12] = [
    Told::CanUndo,
    Told::CanRedo,
    Told::SelectionStart,
    Told::SelectionEnd,
    Told::CursorPosition,
    Told::CursorRectangle,
    Told::SelectedText,
    Told::Content,
    Told::Implicit,
    Told::Lines,
    Told::Text,
    Told::Edited,
];

/// With another `text`, and after an undo.
const PAGE_REPLACED: &[Told] = PAGE.split_at(7).1;
const PAGE_UNDONE: &[Told] = PAGE.split_at(2).1;

/// A `TextInput` with nothing selected tells of its cursor before the empty selection there.
const LINE: [Told; 11] = [
    Told::Edited,
    Told::Text,
    Told::Implicit,
    Told::Lines,
    Told::Content,
    Told::Baseline,
    Told::Display,
    Told::CanUndo,
    Told::CanRedo,
    Told::CursorRectangle,
    Told::CursorPosition,
];

const ORDER: [Told; 17] = [
    Told::Edited,
    Told::Text,
    Told::Implicit,
    Told::Lines,
    Told::Content,
    Told::Baseline,
    Told::Display,
    Told::Preedit,
    Told::Composing,
    Told::Acceptable,
    Told::SelectedText,
    Told::SelectionStart,
    Told::SelectionEnd,
    Told::CanUndo,
    Told::CanRedo,
    Told::CursorRectangle,
    Told::CursorPosition,
];

pub struct Field {
    rules: Rules,
    can_paste: Cell<Option<bool>>,
    /// `text` is being set: the cursor's place is told after it, and before it when the text is edited.
    replacing: Cell<bool>,
    /// `text` changed before the item was complete, which is told of then.
    held: Cell<bool>,
    pub(crate) editor: RefCell<Editor>,
    pub(crate) mask: RefCell<Option<Rc<Mask>>>,
    /// A cursor attribute alone keeps a line composing, even with no preedit text.
    pub(crate) ime_cursor: Cell<bool>,
    /// Text being composed, and the caret in it.
    pub(crate) preedit: RefCell<(String, usize)>,
    /// Which paddings don't follow `padding`.
    own: Cell<[bool; 4]>,
    /// `horizontalAlignment` was set, and doesn't follow the direction of the text.
    aligned: Cell<bool>,
    /// A slot is written from here, not by its owner.
    following: Cell<bool>,
    /// `implicitWidth` and `implicitHeight` that someone else gives.
    sized: Cell<(bool, bool)>,
    /// `selectByKeyboard` was set, and holds for a text that is read only too.
    pub(crate) by_keyboard: Cell<bool>,
    /// `text`. A document's is only made when it is read: a key typed in a long one would copy or write all of it.
    pub(crate) text: RefCell<Option<Value>>,
    /// The editor's text that was told.
    version: Cell<u64>,
    /// Whether much is selected: `selectedText` is then only made when it is read, as `text` is.
    much: Cell<bool>,
    page: RefCell<Option<Rc<Page>>>,
    /// The paragraphs of a long text as they were painted, some to a list.
    lists: RefCell<Vec<Rc<DisplayList>>>,
    /// The content's corner from the padding's, with the alignment.
    offset: Cell<Point>,
    /// What still has to be told, by bit.
    untold: Cell<u32>,
    cursor: RefCell<Option<Obj>>,
    /// The timer that turns the caret off or on again, and whether it shows.
    blink: Cell<(Option<u64>, bool)>,
    pub(crate) clicks: Cell<Clicks>,
    /// Where Up and Down lead along.
    pub(crate) column: Cell<Option<f64>>,
    /// `PasswordEchoOnEdit`: the next change replaces the password, and it shows until the focus goes.
    pub(crate) fresh: Cell<bool>,
    pub(crate) plain: Cell<bool>,
    /// The letter of a password that shows for `passwordMaskDelay`.
    pub(crate) reveal: Cell<Option<(usize, u64)>>,
    pub(crate) validator: RefCell<Option<(Obj, u64)>>,
    pub(crate) rich: rich_field::State,
}

impl Field {
    fn new(rules: Rules) -> Self {
        Self {
            rules,
            can_paste: Cell::default(),
            replacing: Cell::default(),
            held: Cell::default(),
            editor: RefCell::new(Editor::new(rules)),
            mask: RefCell::default(),
            preedit: RefCell::default(),
            ime_cursor: Cell::default(),
            own: Cell::default(),
            aligned: Cell::default(),
            following: Cell::default(),
            sized: Cell::default(),
            by_keyboard: Cell::default(),
            text: RefCell::default(),
            version: Cell::default(),
            much: Cell::default(),
            page: RefCell::default(),
            lists: RefCell::default(),
            offset: Cell::default(),
            untold: Cell::default(),
            cursor: RefCell::default(),
            blink: Cell::new((None, true)),
            clicks: Cell::default(),
            column: Cell::default(),
            fresh: Cell::new(true),
            plain: Cell::default(),
            reveal: Cell::default(),
            validator: RefCell::default(),
            rich: rich_field::State::default(),
        }
    }

    pub fn is_line(&self) -> bool {
        self.rules == Rules::Line
    }

    pub fn composing(&self) -> bool {
        self.ime_cursor.get() || !self.preedit.borrow().0.is_empty()
    }

    pub fn drop_preedit(&self) {
        self.ime_cursor.set(false);
        self.preedit.take();
    }

    fn follow(&self, o: &Obj, slot: Slot) {
        let before = self.following.replace(true);
        o.set(slot, o.num(field::PADDING));
        self.following.set(before);
    }
}

pub(crate) fn mirror_changed(o: &Obj) {
    if state(o).aligned.get() {
        let effective = crate::attached::alignment(o, o.stored_num(field::H_ALIGN));
        if effective != o.stored_num(field::EFFECTIVE_H_ALIGN) {
            o.set(field::EFFECTIVE_H_ALIGN, effective);
            publish(o, false);
        }
    }
}

pub fn state(o: &Obj) -> &Field {
    o.state().expect("only text fields are asked for their state")
}

pub fn read<T>(o: &Obj, f: impl FnOnce(&Editor) -> T) -> T {
    f(&state(o).editor.borrow())
}

/// Methods count as the user's edits in a `TextInput` only.
fn by_method(o: &Obj) -> bool {
    state(o).is_line()
}

fn units(v: Option<&Value>) -> Option<usize> {
    v.map(Value::number).filter(|n| *n >= 0.0).map(|n| n as usize)
}

/// A position QML gives. `None` outside of the text.
fn position(o: &Obj, v: Option<&Value>) -> Option<usize> {
    let n = units(v)?;
    read(o, |e| e.from_utf16(n))
}

/// The one a method's two arguments give, up to the end where they are outside of the text.
pub fn range(o: &Obj, a: &[Value]) -> Range<usize> {
    read(o, |e| {
        let end = |v: Option<&Value>| units(v).and_then(|n| e.from_utf16(n)).unwrap_or(e.text().len());
        let (a, b) = (end(a.first()), end(a.get(1)));
        a.min(b)..a.max(b)
    })
}

// Changing the text

/// Puts `with` in place of a range, as far as the field takes it: whether anything changed. The caret goes after it, or
/// stays where it is with `aside`. [`publish`] tells of it.
pub fn replace(o: &Obj, range: Range<usize>, with: &str, kind: How, aside: bool) -> bool {
    let s = state(o);
    s.column.set(None);
    // TextInput keeps the original characters and counts them in cursor positions.
    if s.is_line() {
        return text_input::replace(o, range, with, kind, aside);
    }
    // Shift and Return break a line without starting a block.
    let with = &*if with == "\u{2028}" { with.into() } else { edit::unix(with) };
    replace_document(o, range, with, kind, aside)
}

pub(crate) fn replace_document(o: &Obj, range: Range<usize>, with: &str, kind: How, aside: bool) -> bool {
    let s = state(o);
    let changes = !range.is_empty() || !with.is_empty();
    if changes && rich_field::replace(o, range.clone(), with, kind, aside) {
        return true;
    }
    let mut e = s.editor.borrow_mut();
    if aside {
        e.replace_aside(range, with, kind)
    } else {
        e.replace(range, with, kind)
    }
    changes
}

/// Text typed, composed or pasted: it takes the place of the selection.
pub fn enter(o: &Obj, with: &str, kind: How) -> bool {
    let s = state(o);
    let mut range = read(o, Editor::selection);
    if text_input::begins_password(o) {
        range = 0..read(o, |e| e.text().len());
    } else if range.is_empty() && kind == How::Typing && o.flag(field::OVERWRITE) && s.mask.borrow().is_none() {
        range.end = read(o, |e| if e.text()[e.cursor()..].starts_with(is_break) { e.cursor() } else { e.next() });
    }
    replace(o, range, with, kind, false)
}

/// Another text from outside.
fn set_text(o: &Obj, text: &str) {
    let s = state(o);
    s.drop_preedit();
    s.column.set(None);
    if s.is_line() {
        let text = text_input::taken(o, text);
        s.editor.borrow_mut().set_text(text);
    } else {
        if !rich_field::set_text(o, text) {
            return;
        }
        // Until `renewed`: whoever listens hears of both, as in Qt.
        s.editor.borrow_mut().set_modified(true);
    }
    s.replacing.set(true);
    publish(o, false);
    s.replacing.set(false);
}

pub fn select(o: &Obj, anchor: usize, cursor: usize) {
    let s = state(o);
    s.column.set(None);
    s.editor.borrow_mut().select(anchor, cursor);
    publish(o, false);
}

pub fn select_all(o: &Obj) {
    select(o, 0, read(o, |e| e.text().len()));
}

pub fn deselect(o: &Obj) {
    let at = read(o, Editor::cursor);
    select(o, at, at);
}

/// Selects from a position to another, by whole words if asked.
pub fn select_to(o: &Obj, from: usize, to: usize, words: bool) {
    let (mut a, mut b) = (from, to);
    if words && from != to {
        read(o, |e| {
            let (first, last) = (e.word_at(a.min(b)), e.word_at(a.max(b)));
            (a, b) = if from < to { (first.start, last.end) } else { (last.end, first.start) };
        });
    }
    select(o, a, b);
}

pub fn undo(o: &Obj, edited: bool) {
    if read(o, Editor::can_undo) {
        change_back(o, edited, Editor::undo);
    }
}

pub fn redo(o: &Obj, edited: bool) {
    if read(o, Editor::can_redo) {
        change_back(o, edited, Editor::redo);
    }
}

pub(crate) fn empty_word(o: &Obj) {
    let pending = &state(o).untold;
    pending.set(
        pending.get()
            | 1 << Told::SelectedText as u32
            | 1 << Told::SelectionStart as u32
            | 1 << Told::SelectionEnd as u32,
    );
    publish(o, false);
}

fn change_back(o: &Obj, edited: bool, f: impl FnOnce(&mut Editor)) {
    if o.flag(field::READ_ONLY) && state(o).is_line() {
        return;
    }
    state(o).drop_preedit();
    f(&mut state(o).editor.borrow_mut());
    if state(o).is_line() {
        let pending = &state(o).untold;
        pending.set(pending.get() | 1 << Told::Text as u32);
    }
    publish(o, edited);
}

pub fn clipboard(o: &Obj, kind: ClipboardKind) -> Option<Rc<dyn Clipboard>> {
    Some(host::platform(o.engine())?.clipboard(kind))
}

fn accepts_paste(o: &Obj, mime: &str) -> bool {
    if state(o).is_line() { matches!(mime, "text/plain" | "text/uri-list") } else { mime.starts_with("text/") }
}

fn can_paste(o: &Obj) -> bool {
    !o.stored_flag(field::READ_ONLY)
        && clipboard(o, ClipboardKind::Clipboard).is_some_and(|c| c.formats().iter().any(|f| accepts_paste(o, f)))
}

fn watch_paste(o: &Obj) -> bool {
    let last = &state(o).can_paste;
    let available = can_paste(o);
    if last.get().is_some() || o.is_ending() {
        return available;
    }
    if let Some(host) = o.engine().provided::<host::Host>() {
        last.set(Some(available));
        host.paste_fields.borrow_mut().push(o.downgrade());
    }
    available
}

pub(crate) fn update_paste(o: &Obj) {
    if o.is_ending() {
        return;
    }
    let last = &state(o).can_paste;
    let Some(old) = last.get() else { return };
    let next = can_paste(o);
    if old != next {
        last.set(Some(next));
        o.announce(field::CAN_PASTE);
    }
}

pub(crate) fn copied(o: &Obj) {
    if let Some(host) = o.engine().provided::<host::Host>() {
        host.clipboard_changed();
    }
}

/// Not the signs of a password.
pub fn shows_letters(o: &Obj) -> bool {
    matches!(view(o).echo, Echo::Plain | Echo::Line)
}

/// `false` for a password and without a selection.
pub fn copy(o: &Obj, to: ClipboardKind) -> bool {
    let selected = read(o, |e| e.text()[e.selection()].to_owned());
    if selected.is_empty() || !shows_letters(o) || text_input::is_password(o) {
        return false;
    }
    if let Some(c) = clipboard(o, to) {
        if rich_field::is_rich(o) {
            rich_field::copy(o, &*c)
        } else {
            c.set_text(&selected)
        }
        if to == ClipboardKind::Clipboard {
            copied(o);
        }
    }
    !o.is_ending()
}

pub fn cut(o: &Obj, edited: bool) {
    if o.flag(field::READ_ONLY) {
        return;
    }
    // With no selection a plain TextInput cuts like Delete, leaving the clipboard alone.
    if state(o).is_line() && !text_input::is_password(o) && read(o, Editor::selection).is_empty() {
        field_input::erase(o, crate::edit_keys::To::Next);
    } else if copy(o, ClipboardKind::Clipboard) {
        let changed = replace(o, read(o, Editor::selection), "", How::Single, false);
        publish(o, edited && changed);
    }
}

/// Text shared by the shell clipboard property and editable fields. An
/// explicit plain offer wins even when empty. Otherwise Qt presents a file
/// selection as one URL, or a newline-terminated list for several.
pub fn clipboard_text(from: &dyn Clipboard) -> String {
    let text = from.text();
    if !text.is_empty() {
        return text;
    }
    let types = from.formats();
    if !types.iter().any(|t| t == "text/uri-list") || types.iter().any(|t| t == "text/plain") {
        return text;
    }
    let Some(bytes) = from.data("text/uri-list") else { return text };
    let list = String::from_utf8_lossy(&bytes);
    let mut urls = list.lines().map(str::trim).filter(|s| !s.is_empty()).peekable();
    let mut out = String::new();
    while let Some(url) = urls.next() {
        let several = !out.is_empty() || urls.peek().is_some();
        out.push_str(&Value::Url(url.into()).text());
        if several {
            out.push('\n');
        }
    }
    out
}

pub fn paste(o: &Obj, from: ClipboardKind, edited: bool) {
    if o.flag(field::READ_ONLY) {
        return;
    }
    // A middle click inserts like typing at the clicked position. Only
    // the regular clipboard forces its own undo step in TextInput.
    let how = if from == ClipboardKind::Selection && state(o).is_line() { How::Typing } else { How::Paste };
    let Some(from) = clipboard(o, from) else { return };
    if rich_field::paste(o, &*from) {
        state(o).drop_preedit();
        return publish(o, edited);
    }
    let text = clipboard_text(&*from);
    // An empty paste still replaces the selection in TextInput.
    if !text.is_empty() || (state(o).is_line() && !read(o, Editor::selection).is_empty()) {
        state(o).drop_preedit();
        let changed = enter(o, &text, how);
        publish(o, edited && changed);
    }
}

// Where things are

fn view(o: &Obj) -> View {
    let s = state(o);
    let (preedit, caret) = s.preedit.borrow().clone();
    let echo = if s.is_line() { text_input::echo(o) } else { Echo::Plain };
    let mut v = View { echo, cursor: read(o, Editor::cursor), preedit, caret };
    match echo {
        Echo::Signs { .. } => {
            let hidden = View { cursor: 0, preedit: String::new(), caret: 0, ..v.clone() };
            (v.caret, v.preedit) = (hidden.to(&v.preedit, caret), hidden.shown(&v.preedit).into_owned());
        }
        Echo::Nothing => (v.caret, v.preedit) = (0, String::new()),
        Echo::Plain | Echo::Line => {}
    }
    v
}

fn wraps(o: &Obj) -> bool {
    o.num(field::WRAP) != 0.0 && item::has_width(o)
}

fn margin(o: &Obj) -> f64 {
    if state(o).is_line() { 0.0 } else { o.num(e::MARGIN) }
}

/// The room between the paddings, below nothing when they pass each other.
fn room(o: &Obj, across: bool) -> f64 {
    let (size, a, b) = if across {
        (i::WIDTH, field::LEFT_PADDING, field::RIGHT_PADDING)
    } else {
        (i::HEIGHT, field::TOP_PADDING, field::BOTTOM_PADDING)
    };
    o.num(size) - o.num(a) - o.num(b) - 2.0 * margin(o)
}

fn h_align(o: &Obj) -> HAlign {
    if !state(o).aligned.get() {
        return HAlign::Start;
    }
    text::h_align_of(o.num(field::EFFECTIVE_H_ALIGN))
}

/// The page there is, for the next one to go on from.
pub fn take_page(o: &Obj) -> Option<Page> {
    state(o).page.take().map(Rc::unwrap_or_clone)
}

fn lay_out(o: &Obj, view: &View) -> Option<Rc<Page>> {
    if !o.is_complete() {
        return None;
    }
    let engine = host::text(o.engine())?;
    let s = state(o);
    let mut r = TextRequest::new("", (*fonts::font(o, field::FONT)).clone());
    r.align = h_align(o);
    let mut within = f64::INFINITY;
    if has_room(o, true) {
        within = room(o, true).max(0.0);
    }
    // A text whose padding takes all the width and more isn't wrapped, a line is.
    if wraps(o) && (s.is_line() || room(o, true) >= 0.0) {
        r.width = Some(within);
        r.wrap = match o.num(field::WRAP) as i32 {
            1 => TextWrap::Word,
            3 => TextWrap::Anywhere,
            _ => TextWrap::WordOrAnywhere,
        };
    }
    if s.is_line() {
        // Where its one line goes is up to scrolling.
        within = 0.0;
    } else {
        r.tab_stop = o.num(e::TAB_STOP);
        r.leading = true;
    }
    if let Some(page) = rich_field::page(o, &*engine, view, &r, within) {
        return Some(Rc::new(page));
    }
    let editor = s.editor.borrow();
    let composed = view.caret(editor.text()) - view.caret;
    let composed = composed..composed + view.preedit.len();
    let before = take_page(o);
    let text = view.laid_out(editor.text());
    let plain = view.echo == Echo::Plain;
    let kept = editor.take_kept();
    let kept = before.as_ref().map_or([0; 2], |b| match plain {
        true => b.kept_beside(kept, text.len(), &composed),
        false => b.kept_in(&text),
    });
    let direction = (!s.is_line()).then(|| document_rtl(&text));
    if let Some(rtl) = direction
        && r.align == HAlign::Start
    {
        r.align = if rtl { HAlign::Right } else { HAlign::Left };
    }
    let document = plain.then(|| text_document::document_of(o)).flatten();
    let mut lines = document.as_ref().and_then(|d| d.state::<text_document::Document>()).map(|d| d.lines.borrow_mut());
    let kept = lines.as_mut().map_or(kept, |l| l.keep(kept));
    let mut page = Page::new(&*engine, &text, kept, composed, r, within, before, lines.as_deref());
    if let Some(rtl) = direction {
        page.right_to_left = rtl;
    }
    Some(Rc::new(if plain { page } else { page.with_text(text.into()) }))
}

/// Whether the size is another than the text's own: set, or implied by a control on top of the field.
fn has_room(o: &Obj, across: bool) -> bool {
    let (w, h) = state(o).sized.get();
    if across { w || item::has_width(o) } else { h || item::has_height(o) }
}

/// Where the content goes in its room: aligned, or scrolled to the caret when there is more of it. `within` keeps
/// scrolling to what isn't there yet.
fn settle(o: &Obj, page: &Page, caret: Rect) -> Point {
    let s = state(o);
    let across = match (h_align(o), page.right_to_left) {
        (HAlign::Start, true) => HAlign::Right,
        (a, _) => a,
    };
    let down = match o.num(field::V_ALIGN) as i32 {
        64 => HAlign::Right,
        128 => HAlign::Center,
        _ => HAlign::Left,
    };
    let free_down = if has_room(o, false) { room(o, false).max(0.0) - page.size.h } else { 0.0 };
    if !s.is_line() {
        return Point::new(0.0, shift(down, free_down));
    }
    let free = if has_room(o, true) && !wraps(o) { room(o, true).max(0.0) - page.size.w } else { 0.0 };
    let follow = o.flag(t::AUTO_SCROLL);
    let old = s.offset.get();
    Point::new(
        if follow && free < 0.0 { scrolled(old.x, free, page.size.w, caret.x, caret.x) } else { shift(across, free) },
        // A line's last pixel doesn't count, as Qt has it.
        if follow && free_down < 0.0 {
            scrolled(old.y, free_down, page.size.h, caret.y, caret.bottom() - 1.0)
        } else {
            shift(down, free_down)
        },
    )
}

/// Moves as little as it takes to show `from` to `to`, without leaving room behind the end. `free` is below nothing.
fn scrolled(old: f64, free: f64, size: f64, from: f64, to: f64) -> f64 {
    let room = size + free;
    let at = old.min(0.0).max(free);
    // The end goes first, also when it just fits: the start may not.
    if to + at >= room {
        room - to
    } else if from + at < 0.0 {
        -from
    } else {
        at
    }
}

pub fn page(o: &Obj) -> Option<Rc<Page>> {
    state(o).page.borrow().clone()
}

/// Whether the page has the text as it is, without signs in its place or something being composed in it.
pub fn is_laid_out_as_is(o: &Obj) -> bool {
    let view = view(o);
    let whole = match view.echo {
        Echo::Plain => true,
        // It leaves out line breaks.
        Echo::Line => read(o, |e| !e.text().contains('\n')),
        _ => false,
    };
    whole && view.preedit.is_empty()
}

/// From the item's corner to the content's.
pub fn origin(o: &Obj) -> Point {
    let (at, m) = (state(o).offset.get(), margin(o));
    Point::new(o.num(field::LEFT_PADDING) + m + at.x, o.num(field::TOP_PADDING) + m + at.y)
}

fn placed(o: &Obj, r: Rect) -> Rect {
    let from = origin(o);
    Rect::new(r.x + from.x, r.y + from.y, 1.0, r.h)
}

/// The caret's box at a position.
pub fn rectangle(o: &Obj, at: usize) -> Rect {
    let page = state(o).page.borrow().clone();
    let at = read(o, |e| view(o).to(e.text(), at));
    page.map_or(Rect::default(), |p| placed(o, p.caret(at)))
}

/// The same for a position as QML counts it. Past the end there is none.
pub fn rectangle_at(o: &Obj, at: f64) -> Rect {
    units(Some(&at.into()))
        .and_then(|n| read(o, |e| e.rectangle_position(n)))
        .map_or(Rect::default(), |at| rectangle(o, at))
}

/// Scrolls to a position, whether the caret is there or not.
pub fn ensure_visible(o: &Obj, at: usize) {
    let s = state(o);
    let Some(page) = s.page.borrow().clone() else { return };
    let free = room(o, true).max(0.0) - page.size.w;
    if !has_room(o, true) || wraps(o) || free >= 0.0 {
        return;
    }
    let x = page.caret(read(o, |e| view(o).to(e.text(), at))).x;
    let old = s.offset.get();
    s.offset.set(Point::new(scrolled(old.x, free, page.size.w, x, x), old.y));
    // Whoever hears of it may lay the text out again, which would copy a page somebody holds.
    drop(page);
    item::update(o);
    let mut told = 0;
    keep(o, &mut told, Told::CursorRectangle, field::CURSOR_RECTANGLE, Value::rect(caret(o)));
    tell(o, told);
}

fn caret(o: &Obj) -> Rect {
    let page = state(o).page.borrow().clone();
    let at = read(o, |e| view(o).caret(e.text()));
    page.map_or(Rect::default(), |p| placed(o, p.caret(at)))
}

/// The position nearest to a point, or before the letter under it.
pub fn at(o: &Obj, p: Point, on_letter: bool) -> usize {
    let s = state(o);
    let Some(page) = s.page.borrow().clone() else { return 0 };
    let from = origin(o);
    let mut p = Point::new(p.x - from.x, p.y - from.y);
    if s.is_line() {
        p.y = p.y.clamp(0.0, (page.size.h - 0.5).max(0.0));
    }
    let view = view(o);
    read(o, |e| {
        let at = view.from(e.text(), page.hit(p));
        let before = edit::previous_letter(e.text(), at);
        let range = view.to(e.text(), before)..view.to(e.text(), at);
        if on_letter && before < at && page.covers(range, p) { before } else { at }
    })
}

pub fn position_at(o: &Obj, a: &[Value]) -> R {
    let n = |i: usize| a.get(i).map_or(0.0, Value::number);
    let at = at(o, Point::new(n(0), n(1)), n(2) == 1.0);
    Ok(read(o, |e| e.to_utf16(at)).into())
}

fn is_right_to_left(o: &Obj, a: &[Value]) -> R {
    let ends = (position(o, a.first()), position(o, a.get(1)));
    let (Some(from), Some(to)) = ends else { return Ok(false.into()) };
    let Some(page) = state(o).page.borrow().clone() else { return Ok(false.into()) };
    let view = view(o);
    let (a, b) = read(o, |e| (view.to(e.text(), from.min(to)), view.to(e.text(), from.max(to))));
    Ok((a != b && page.caret(b).x < page.caret(a).x).into())
}

pub fn is_leftward(o: &Obj) -> bool {
    let Some(page) = state(o).page.borrow().clone() else { return false };
    let view = view(o);
    read(o, |e| page.is_leftward(view.caret(e.text())))
}

/// The caret's place in the content a line up or down. `None` past the first and the last.
pub fn line_up_or_down(o: &Obj, down: bool) -> Option<usize> {
    let s = state(o);
    let page = s.page.borrow().clone()?;
    let view = view(o);
    read(o, |e| {
        let now = view.caret(e.text());
        let x = s.column.get().unwrap_or(page.caret(now).x);
        s.column.set(Some(x));
        Some(view.from(e.text(), page.next_line(now, x, down)?))
    })
}

/// Where the caret's line starts or ends.
pub fn line_end(o: &Obj, end: bool) -> usize {
    let Some(page) = state(o).page.borrow().clone() else { return read(o, Editor::cursor) };
    let view = view(o);
    read(o, |e| view.from(e.text(), page.line_end(view.caret(e.text()), end)))
}

/// The same for any place.
pub(crate) fn line_from(o: &Obj, at: usize, down: bool) -> Option<usize> {
    let page = state(o).page.borrow().clone()?;
    let view = view(o);
    read(o, |e| {
        let now = view.to(e.text(), at);
        Some(view.from(e.text(), page.next_line(now, page.caret(now).x, down)?))
    })
}

pub(crate) fn line_end_at(o: &Obj, at: usize, end: bool) -> usize {
    let Some(page) = state(o).page.borrow().clone() else { return at };
    let view = view(o);
    read(o, |e| view.from(e.text(), page.line_end(view.to(e.text(), at), end)))
}

// Telling

/// A geometry change during construction can precede the text binding.
/// Reading it then would run the setter while the editor is borrowed.
fn is_waiting(o: &Obj, slot: Slot) -> bool {
    !o.is_complete() && o.binding(slot).is_some_and(|b| b.is_waiting())
}

/// `text`, as [`keep`] has the others.
fn keep_text(o: &Obj, told: &mut u32, value: Value) {
    if is_waiting(o, field::TEXT) {
        return;
    }
    let s = state(o);
    let same = s.text.borrow().as_ref().map_or_else(|| value.same(&Value::str("")), |old| old.same(&value));
    if !same {
        s.text.replace(Some(value));
        *told |= 1 << Told::Text as u32;
    }
}

/// Stores a value and marks it as untold when it is another one.
fn keep(o: &Obj, told: &mut u32, what: Told, slot: Slot, value: Value) {
    if is_waiting(o, slot) {
        return;
    }
    if !o.get(slot).same(&value) {
        o.set_quiet(slot, value);
        *told |= 1 << what as u32;
    }
}

/// Lays the text out and tells what changed since the last time. `edited` for a change by the user.
pub fn publish(o: &Obj, edited: bool) {
    if o.is_destroyed() {
        return;
    }
    let s = state(o);
    let document = if s.is_line() { None } else { text_document::document_of(o) };
    let delta = document.as_ref().and_then(|d| text_document::lines::prepare(d, o));
    let view = view(o);
    let mut told = u32::from(edited) << Told::Edited as u32;
    // Before the layout, which goes by its font.
    let written = if s.is_line() { Written::Same } else { rich_field::written(o) };
    let written = match written {
        // Whether it is another one is only asked before anybody can have read it.
        Written::Anew if !o.is_complete() => Written::Given(rich_field::text(o)),
        w => w,
    };
    let page = lay_out(o, &view);
    // Before the alignment, whose handlers read them.
    if let Written::Given(text) = written {
        keep_text(o, &mut told, text);
    } else if let Written::Anew = written {
        // Told even if only formats changed that `text` doesn't show.
        s.text.take();
        told |= 1 << Told::Text as u32;
    } else if s.is_line() {
        let text =
            read(o, |e| s.mask.borrow().as_ref().map_or_else(|| e.text().into(), |m| m.stripped(e.text()).into()));
        // Another mask has another length around the same text, which is told as in Qt.
        if o.stored_num(field::LENGTH) != read(o, |e| e.to_utf16(e.text().len())) as f64 && !is_waiting(o, field::TEXT)
        {
            s.text.replace(Some(text));
            told |= 1 << Told::Text as u32;
        } else {
            keep_text(o, &mut told, text);
        }
    } else if !rich_field::is_rich(o) && s.version.get() != read(o, Editor::version) && !is_waiting(o, field::TEXT) {
        s.text.take();
        told |= 1 << Told::Text as u32;
    }
    read(o, |e| {
        s.version.set(e.version());
        o.set_quiet(field::LENGTH, e.to_utf16(e.text().len()));
    });
    if let Some(page) = page {
        let caret = page.caret(read(o, |e| view.caret(e.text())));
        s.page.replace(Some(page.clone()));
        s.offset.set(settle(o, &page, caret));
        let m = 2.0 * margin(o);
        keep(o, &mut told, Told::Content, field::CONTENT_WIDTH, (page.size.w + m).into());
        keep(o, &mut told, Told::Content, field::CONTENT_HEIGHT, (page.size.h + m).into());
        if !s.is_line() {
            keep(o, &mut told, Told::Content, e::PAINTED_WIDTH, (page.size.w + m).into());
            keep(o, &mut told, Told::Content, e::PAINTED_HEIGHT, (page.size.h + m).into());
            keep(o, &mut told, Told::Lines, e::LINE_COUNT, page.lines().into());
        }
        let side = if page.right_to_left { 2.0 } else { 1.0 };
        // Another alignment lays the text out again, which would copy a page somebody holds.
        drop(page);
        if !s.aligned.get() {
            let before = s.following.replace(true);
            o.set(field::H_ALIGN, side);
            s.following.set(before);
            o.set(field::EFFECTIVE_H_ALIGN, side);
        }
        told |= 1 << Told::Implicit as u32 | 1 << Told::Baseline as u32;
    }
    let changeable = !(s.is_line() && o.flag(field::READ_ONLY));
    {
        let e = s.editor.borrow();
        let of = e.selection();
        let much = !s.is_line() && of.len() > MUCH;
        let was = e.follow(much.then_some(&of));
        let is_other = s.much.replace(much) != much || much && was.as_ref() != Some(&of);
        // Empty when it is made later.
        let selected = rich_field::part(o, if much { 0..0 } else { of.clone() }).into();
        if e.restored_selection {
            // TextInput undo restores selectedText silently. The last reported
            // bounds remain until the next cursor or selection operation.
            o.set_quiet(field::SELECTED_TEXT, selected);
        } else {
            told |= u32::from(is_other) << Told::SelectedText as u32;
            if !much {
                keep(o, &mut told, Told::SelectedText, field::SELECTED_TEXT, selected);
            }
            keep(o, &mut told, Told::SelectionStart, field::SELECTION_START, e.to_utf16(of.start).into());
            keep(o, &mut told, Told::SelectionEnd, field::SELECTION_END, e.to_utf16(of.end).into());
        }
        keep(o, &mut told, Told::CursorPosition, field::CURSOR_POSITION, e.to_utf16(e.cursor()).into());
        keep(o, &mut told, Told::CanUndo, field::CAN_UNDO, (changeable && e.can_undo()).into());
        keep(o, &mut told, Told::CanRedo, field::CAN_REDO, (changeable && e.can_redo()).into());
        if s.is_line() {
            keep(o, &mut told, Told::Display, t::DISPLAY_TEXT, view.shown(e.text()).into_owned().into());
        }
    }
    keep(o, &mut told, Told::Preedit, field::PREEDIT, s.preedit.borrow().0.as_str().into());
    keep(o, &mut told, Told::Composing, field::COMPOSING, s.composing().into());
    if s.is_line() {
        let fine = text_input::is_acceptable(o);
        keep(o, &mut told, Told::Acceptable, t::ACCEPTABLE, fine.into());
    }
    keep(o, &mut told, Told::CursorRectangle, field::CURSOR_RECTANGLE, Value::rect(caret(o)));
    let moved = told & (1 << Told::CursorRectangle as u32 | 1 << Told::Text as u32) != 0;
    item::update(o);
    if moved {
        blink(o);
        put_cursor(o);
    }
    if !s.is_line() {
        if let Some(d) = document {
            text_document::lines::notify(&d, delta);
        }
        text_document::changed(o);
    }
    tell(o, told);
    if !s.is_line() {
        text_document::selected(o);
    }
}

/// Everything is in place before anyone hears of it. A handler that changes the text again tells the rest itself.
fn tell(o: &Obj, told: u32) {
    let s = state(o);
    s.untold.set(s.untold.get() | told);
    if s.following.get() {
        // The size changed on the way: whoever set it tells this after it.
        return;
    }
    while !o.is_destroyed() && s.untold.get() != 0 {
        tell_each(o);
    }
}

fn tell_text(o: &Obj) {
    state(o).held.set(false);
    o.announce(field::TEXT);
    o.announce(field::LENGTH);
}

fn tell_each(o: &Obj) {
    let s = state(o);
    // What was told in the first round isn't left for the second.
    let untold = |what: Told| s.untold.get() & 1 << what as u32 != 0;
    let selects = untold(Told::SelectedText);
    let undone = untold(Told::CanRedo) && read(o, |e| e.can_redo());
    let first: &[Told] = match (s.is_line(), selects) {
        (true, true) => &[],
        (true, false) => &LINE,
        (false, _) if s.replacing.get() => PAGE_REPLACED,
        (false, _) if undone => PAGE_UNDONE,
        (false, _) => &PAGE,
    };
    for &what in first.iter().chain(&ORDER) {
        let bit = 1 << what as u32;
        if o.is_destroyed() {
            return;
        }
        if s.untold.get() & bit == 0 {
            continue;
        }
        s.untold.set(s.untold.get() & !bit);
        match what {
            Told::Edited => o.emit(field::EDITED, &[]),
            // A document only takes its text when it is complete, so that handlers hear of the one it came with, once. A
            // binding tells them earlier.
            Told::Text if !o.is_complete() && !s.is_line() && o.binding(field::TEXT).is_none() => {
                // Handlers don't hear of an empty one, but a binding that has read another by now has to.
                if read(o, |e| e.text().is_empty()) && (o.is_read(field::TEXT) || o.is_read(field::LENGTH)) {
                    tell_text(o);
                } else {
                    s.held.set(true);
                }
            }
            Told::Text => tell_text(o),
            Told::Implicit => size(o),
            Told::Lines => o.announce(e::LINE_COUNT),
            Told::Content => {
                o.announce(field::CONTENT_WIDTH);
                o.announce(field::CONTENT_HEIGHT);
                o.emit(field::CONTENT_SIZE, &[]);
                if !s.is_line() {
                    o.announce(e::PAINTED_WIDTH);
                    o.announce(e::PAINTED_HEIGHT);
                }
            }
            Told::Baseline => set_baseline(o),
            Told::Display => o.announce(t::DISPLAY_TEXT),
            Told::Preedit => o.announce(field::PREEDIT),
            Told::Composing => o.announce(field::COMPOSING),
            Told::Acceptable => o.announce(t::ACCEPTABLE),
            Told::SelectedText => o.announce(field::SELECTED_TEXT),
            Told::SelectionStart => o.announce(field::SELECTION_START),
            Told::SelectionEnd => o.announce(field::SELECTION_END),
            Told::CursorPosition => o.announce(field::CURSOR_POSITION),
            Told::CursorRectangle => o.announce(field::CURSOR_RECTANGLE),
            Told::CanUndo => o.announce(field::CAN_UNDO),
            Told::CanRedo => o.announce(field::CAN_REDO),
        }
    }
}

/// The implicit size, unless a control on top of the field has its own.
fn size(o: &Obj) {
    let s = state(o);
    let Some(page) = s.page.borrow().clone() else { return };
    let m = 2.0 * margin(o);
    let across = o.num(field::LEFT_PADDING) + o.num(field::RIGHT_PADDING) + m;
    let down = o.num(field::TOP_PADDING) + o.num(field::BOTTOM_PADDING) + m;
    // A line is as wide as whole pixels take, though its width isn't when nothing sets it.
    let wide = if s.is_line() { page.natural.ceil() } else { page.natural };
    let high = page.size.h;
    // Another height lays the text out again, which would copy a page somebody holds.
    drop(page);
    let own = s.sized.get();
    let before = s.following.replace(true);
    item::set_implicit(o, (!own.0).then_some(wide + across), (!own.1).then_some(high + down));
    s.following.set(before);
}

fn set_baseline(o: &Obj) {
    let s = state(o);
    let Some(page) = s.page.borrow().clone() else { return };
    // A line's baseline knows only of a height that is set.
    let has_height = if s.is_line() { item::has_height(o) } else { has_room(o, false) };
    let free = if has_height { room(o, false) - page.size.h } else { 0.0 };
    let down = match o.num(field::V_ALIGN) as i32 {
        64 => free,
        128 => free / 2.0,
        _ => 0.0,
    };
    let baseline = page.baseline;
    drop(page);
    o.set(i::BASELINE_OFFSET, o.num(field::TOP_PADDING) + margin(o) + down + baseline);
}

// The caret

/// Half of the time a caret takes to go and come back.
const BLINK: Duration = Duration::from_millis(500);

/// The caret shows, and starts to blink.
pub fn blink(o: &Obj) {
    let s = state(o);
    let (timer, shows) = s.blink.get();
    if let Some(t) = timer {
        o.engine().cancel(t);
    }
    s.blink.set((None, true));
    if o.flag(field::CURSOR_VISIBLE) && s.cursor.borrow().is_none() && o.obj(field::CURSOR_DELEGATE).is_none() {
        turn_later(o);
        if !shows {
            item::update(o);
        }
    }
}

fn turn_later(o: &Obj) {
    let hints = host::platform(o.engine()).and_then(|p| p.style_hints().cursor_flash_ms);
    let half = hints.map_or(BLINK, |ms| Duration::from_millis(u64::from(ms / 2)));
    if half.is_zero() {
        return;
    }
    let me = o.downgrade();
    let timer = o.engine().after(half, move || {
        if let Some(o) = me.upgrade() {
            let s = state(&o);
            s.blink.set((None, !s.blink.get().1));
            item::update(&o);
            turn_later(&o);
        }
    });
    state(o).blink.set((Some(timer), state(o).blink.get().1));
}

/// Makes the caret's item when it is first needed.
fn make_cursor(o: &Obj) {
    let s = state(o);
    let Some(component) = o.obj(field::CURSOR_DELEGATE) else { return };
    if s.cursor.borrow().is_some() || !o.flag(field::CURSOR_VISIBLE) || !o.is_complete() {
        return;
    }
    let made = builtin::begin(&component, None, Some(o)).and_then(|m| {
        let made = m.root().clone();
        made.set_parent(Some(o));
        if item::is_item(&made) {
            s.cursor.replace(Some(made.clone()));
            item::set_parent_item(&made, Some(o));
            put_cursor(o);
        }
        m.finish()
    });
    if let Err(e) = made {
        o.engine().warn(&e);
    }
}

fn put_cursor(o: &Obj) {
    let cursor = state(o).cursor.borrow().clone();
    if let Some(c) = cursor.filter(|c| !c.is_destroyed()) {
        let r = caret(o);
        c.set_together(&[(i::X, r.x.into()), (i::Y, r.y.into()), (i::HEIGHT, r.h.into())]);
    }
}

fn drop_cursor(o: &Obj) {
    if let Some(c) = state(o).cursor.take() {
        c.destroy();
    }
}

impl Native for Field {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Draw);
        fonts::watch(o);
        field_input::begin(o);
    }

    fn filter(&self, o: &Obj, slot: Slot, value: Value) -> Option<Value> {
        match slot {
            field::TEXT => {
                let text = value.text();
                let old = self.text.borrow().clone();
                let is_same = match old {
                    Some(old) => old.text() == text,
                    None if rich_field::is_rich(o) => self.read(o, slot).text() == text,
                    None => read(o, |e| e.text() == &*text),
                };
                if !is_same {
                    set_text(o, &text);
                    text_document::renewed(o);
                }
                return None;
            }
            field::CURSOR_POSITION => {
                if let Some(at) = position(o, Some(&value)) {
                    select(o, at, at);
                }
                return None;
            }
            field::READ_ONLY => {
                if !o.get(slot).same(&value) {
                    o.set_quiet(slot, value);
                    update_paste(o);
                    if o.is_ending() {
                        return None;
                    }
                    o.announce(slot);
                    if o.is_complete() {
                        let end = read(o, |e| e.text().len());
                        select(o, end, end);
                        o.set(field::CURSOR_VISIBLE, !o.flag(slot) && o.flag(i::ACTIVE_FOCUS));
                    }
                }
                return None;
            }
            field::H_ALIGN if !self.following.get() => {
                if !self.aligned.replace(true) && value.number() == o.stored_num(slot) {
                    mirror_changed(o);
                }
            }
            // The width of a line isn't rounded with its implicit one.
            i::WIDTH if self.following.get() && self.is_line() && !item::has_width(o) => {
                let page = self.page.borrow().clone();
                let pads = o.num(field::LEFT_PADDING) + o.num(field::RIGHT_PADDING);
                return Some(page.filter(|_| !self.sized.get().0).map_or(value, |p| (p.natural + pads).into()));
            }
            i::IMPLICIT_WIDTH | i::IMPLICIT_HEIGHT if !self.following.get() => {
                let (w, h) = self.sized.get();
                self.sized.set((w || slot == i::IMPLICIT_WIDTH, h || slot == i::IMPLICIT_HEIGHT));
            }
            _ => {
                if let Some(at) = PADDINGS.iter().position(|p| *p == slot).filter(|_| !self.following.get()) {
                    item::set_own(&self.own, at, true);
                }
            }
        }
        Some(value)
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if slot == field::H_ALIGN {
            self.aligned.set(false);
            publish(o, false);
            return true;
        }
        let Some(at) = PADDINGS.iter().position(|p| *p == slot) else { return false };
        item::set_own(&self.own, at, false);
        self.follow(o, slot);
        true
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            field::FONT | field::WRAP | field::V_ALIGN | field::TOP_PADDING..=field::BOTTOM_PADDING => {
                publish(o, false);
            }
            i::WIDTH | i::HEIGHT if o.is_complete() => {
                // A binding reading text can resize the field while an edit is
                // still being announced. Leave the remaining signals (including
                // composing) to the outer publisher, outside that binding.
                let pending = self.untold.get() != 0;
                let before = self.following.get();
                if pending {
                    self.following.set(true);
                }
                publish(o, false);
                self.following.set(before);
            }
            field::PADDING => {
                for (p, own) in PADDINGS.iter().zip(self.own.get()) {
                    if !own {
                        self.follow(o, *p);
                    }
                }
            }
            field::H_ALIGN if !self.following.get() => {
                o.set(field::EFFECTIVE_H_ALIGN, crate::attached::alignment(o, o.stored_num(slot)));
                publish(o, false);
            }
            field::CURSOR_VISIBLE => {
                make_cursor(o);
                blink(o);
                item::update(o);
            }
            field::CURSOR_DELEGATE => {
                drop_cursor(o);
                make_cursor(o);
                blink(o);
                item::update(o);
            }
            field::COLOR | field::SELECTION_COLOR | field::SELECTED_TEXT_COLOR | field::RENDER_TYPE => item::update(o),
            _ => {}
        }
    }

    fn listened(&self, o: &Obj, signal: SigId, on: bool) {
        if on && signal == SigId::changed(field::CAN_PASTE) {
            watch_paste(o);
        }
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            field::TEXT => {
                let known = self.text.borrow().clone();
                known.unwrap_or_else(|| {
                    let text = rich_field::text(o);
                    self.text.replace(Some(text.clone()));
                    text
                })
            }
            field::SELECTED_TEXT if self.much.get() => rich_field::part(o, read(o, Editor::selection)).into(),
            field::SELECTED_TEXT => o.stored_value(slot),
            field::CAN_PASTE => watch_paste(o).into(),
            _ => Value::Undefined,
        }
    }

    fn complete(&self, o: &Obj) {
        // A delegate can receive its visual parent after the initial stores.
        if self.aligned.get() {
            o.set(field::EFFECTIVE_H_ALIGN, crate::attached::alignment(o, o.stored_num(field::H_ALIGN)));
        }
        rich_field::complete(o);
        publish(o, false);
        make_cursor(o);
        if self.held.take() && !read(o, |e| e.text().is_empty()) {
            tell_text(o);
        }
        text_document::completed(o);
    }

    fn destroyed(&self, _: &Obj) {
        self.page.take();
        self.lists.take();
        self.cursor.take();
        self.validator.take();
    }

    fn leaving(&self, o: &Obj) {
        if self.can_paste.take().is_some()
            && let Some(host) = o.engine().provided::<host::Host>()
        {
            host.paste_fields.borrow_mut().retain(|field| !field.is(o));
        }
        for timer in [self.blink.take().0, self.reveal.take().map(|r| r.1)].into_iter().flatten() {
            o.engine().cancel(timer);
        }
    }
}

struct Draw;

/// How many paragraphs of a long text go into a list, which stays while one in another is typed in.
const TOGETHER: usize = 32;

impl Visual for Draw {
    fn paint(&self, o: &Obj, list: &mut DisplayList) {
        let s = state(o);
        let Some(page) = s.page.borrow().clone() else { return };
        let color = |slot| o.get(slot).as_color().unwrap_or_default();
        let (from, ink, view) = (origin(o), color(field::COLOR), view(o));
        let chosen = read(o, |e| {
            let of = e.selection();
            view.to(e.text(), of.start)..view.to(e.text(), of.end)
        });
        let render = text::render(o.num(field::RENDER_TYPE));
        rich::paint(&page.shapes, from, ink, list);
        pictures::paint(&page.pictures, from, list);
        let long = page.rows.len() > 2 * TOGETHER;
        list.cmds.reserve_exact(page.marks.len() + page.rows.len() / if long { TOGETHER } else { 1 } + 2);
        for m in &page.marks {
            list.cmds.push(Cmd::from(TextCmd {
                layout: m.layout.clone(),
                origin: Point::new(from.x + m.at.x, from.y + m.at.y),
                color: ink,
                style: TextStyleEffect::Normal,
                render,
                selection: None,
            }));
        }
        let colors = (color(field::SELECTED_TEXT_COLOR), color(field::SELECTION_COLOR));
        let part = |r: &Row| {
            let (a, b) = (chosen.start.max(r.start), chosen.end.min(r.start + r.len));
            (a < b).then(|| (a - r.start..b - r.start, colors.0, colors.1))
        };
        let at = |r: &Row| Point::new(from.x + r.at.x, from.y + r.at.y);
        let paint = |r: &Row| {
            let (layout, style) = (r.layout.clone(), TextStyleEffect::Normal);
            Cmd::from(TextCmd { layout, origin: at(r), color: ink, style, render, selection: part(r) })
        };
        let mut lists = s.lists.borrow_mut();
        if !long {
            lists.clear();
            list.cmds.extend(page.rows.iter().map(paint));
        } else {
            let is_same = |(r, c): (&Row, &Cmd)| {
                let Cmd::Text(c) = c else { return false };
                let how = (c.origin, c.color, c.render) == (at(r), ink, render);
                how && Rc::ptr_eq(&c.layout, &r.layout) && c.selection == part(r)
            };
            let mut before = std::mem::take(&mut *lists).into_iter();
            for rows in page.rows.chunks(TOGETHER) {
                let same =
                    before.next().filter(|l| l.cmds.len() == rows.len() && rows.iter().zip(&l.cmds).all(is_same));
                let l = same.unwrap_or_else(|| Rc::new(DisplayList { cmds: rows.iter().map(paint).collect() }));
                list.cmds.push(Cmd::List(l.clone()));
                lists.push(l);
            }
        }
        drop(lists);
        if !s.is_line()
            && view.preedit.is_empty()
            && let Some(d) = text_document::document_of(o)
        {
            text_document::lines::with_runs(&d, |l| l.spell(&page, from, list));
        }
        if o.flag(field::CURSOR_VISIBLE) && s.blink.get().1 && o.obj(field::CURSOR_DELEGATE).is_none() {
            list.cmds.push(Cmd::from(RectCmd {
                rect: caret(o),
                radii: [0.0; 4],
                fill: Paint::Solid(ink),
                border: 0.0,
                border_color: ink,
                antialias: false,
            }));
        }
    }
}

#[test]
fn formatted_text_is_written_when_it_is_read() {
    let o = crate::fixture::create("import QtQuick\nTextEdit { textFormat: TextEdit.RichText; text: '<b>a</b>' }");
    let heard = Rc::new(Cell::new(0));
    let hears = heard.clone();
    o.on(SigId::changed(field::TEXT), move |_, _| hears.set(hears.get() + 1));
    for i in 1..=3 {
        rich_field::append(&o, "<i>b</i>");
        publish(&o, false);
        assert!(state(&o).text.borrow().is_none(), "nobody asked for it");
        assert_eq!(heard.get(), i);
    }
    let text = o.string(field::TEXT);
    assert_eq!(text.matches("font-style:italic;\">b</span>").count(), 3, "{text}");
    // The same again is no change.
    o.set(field::TEXT, text.clone());
    assert_eq!((heard.get(), o.string(field::TEXT)), (3, text));
}

#[test]
fn a_line_keeps_separators_from_the_clipboard() {
    let line = crate::fixture::create("import QtQuick\nTextInput {}");
    let text = "a\r\nb\rc\u{2028}d\u{2029}e";
    enter(&line, text, How::Paste);
    publish(&line, true);
    assert_eq!(line.string(field::TEXT).as_ref(), text);
    set_text(&line, "a\r\nb");
    assert_eq!(read(&line, Editor::cursor), 4);
}

#[test]
fn a_line_needs_text_or_urls_to_enable_paste() {
    let line = crate::fixture::create("import QtQuick\nTextInput {}");
    assert!(accepts_paste(&line, "text/plain"));
    assert!(accepts_paste(&line, "text/uri-list"));
    assert!(!accepts_paste(&line, "text/html"));
    assert!(!accepts_paste(&line, "text/calendar"));
}

#[test]
fn files_on_the_clipboard_read_as_urls_when_no_text_was_offered() {
    struct Files(&'static str, bool);
    impl Clipboard for Files {
        fn formats(&self) -> Vec<String> {
            let mut types = vec!["text/uri-list".into()];
            if self.1 {
                types.push("text/plain".into())
            }
            types
        }
        fn data(&self, mime: &str) -> Option<Vec<u8>> {
            (mime == "text/uri-list").then(|| self.0.as_bytes().to_vec())
        }
        fn text(&self) -> String {
            String::new()
        }
        fn set_text(&self, _: &str) {
            unreachable!()
        }
        fn set(&self, _: Vec<(String, Vec<u8>)>) {
            unreachable!()
        }
    }
    assert_eq!(clipboard_text(&Files("file:///a%20b%23x\r\n", false)), "file:///a b%23x");
    assert_eq!(clipboard_text(&Files("file:///a\r\nfile:///b\r\n", false)), "file:///a\nfile:///b\n");
    assert_eq!(clipboard_text(&Files("file:///a\r\n", true)), "");
}
