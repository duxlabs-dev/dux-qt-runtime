//! `TextInput`: one line of text, with what restricts it: a length, a validator, a mask. And passwords.

use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

use dux_engine::{Native, Obj, Slot, Value, class};

use crate::edit::{self, How};
use crate::edit_keys::To;
use crate::field::{self, FIELD, field as f, publish, read, state};
use crate::field_view::Echo;
use crate::host;
use crate::mask::Mask;
use crate::validator::{self, State};

class! {
    pub TEXT_INPUT "TextInput": FIELD, mod text_input {
        state: |_| Rc::new(Line);
        props {
            MAX_LENGTH "maximumLength": Ty::Int => Def::Num(32767.0);
            VALIDATOR "validator": Ty::Object("Validator");
            MASK "inputMask": Ty::String;
            ACCEPTABLE "acceptableInput": Ty::Bool, flag::READONLY => Def::Bool(true);
            ECHO "echoMode": Ty::Enum("EchoMode");
            PASSWORD_SIGN "passwordCharacter": Ty::String => Def::Str("●");
            PASSWORD_DELAY "passwordMaskDelay": Ty::Int, flag::RESET;
            DISPLAY_TEXT "displayText": Ty::String, flag::READONLY;
            AUTO_SCROLL "autoScroll": Ty::Bool => Def::Bool(true);
        }
        signals {
            ACCEPTED "accepted"();
        }
        methods {
            "positionAt(double)(double,double)(double,double,QQuickTextInput::CursorPosition)" => field::position_at;
            "ensureVisible(int)" => |o, a| {
                let at = a.first().map(Value::number).filter(|n| *n >= 0.0);
                if let Some(at) = at.and_then(|n| read(o, |e| edit::from_utf16(e.text(), n as usize))) {
                    field::ensure_visible(o, at);
                }
                Ok(Value::Undefined)
            };
        }
        enums {
            "EchoMode" { Normal = 0, NoEcho = 1, Password = 2, PasswordEchoOnEdit = 3 }
            "CursorPosition" { CursorBetweenCharacters = 0, CursorOnCharacter = 1 }
        }
    }
}

const NO_ECHO: i32 = 1;
const PASSWORD: i32 = 2;
const ECHO_ON_EDIT: i32 = 3;

fn echo_mode(o: &Obj) -> i32 {
    if state(o).is_line() { o.num(text_input::ECHO) as i32 } else { 0 }
}

/// Whether the text is a secret, though it may show while it is typed.
pub fn is_password(o: &Obj) -> bool {
    echo_mode(o) != 0
}

pub fn echo(o: &Obj) -> Echo {
    let s = state(o);
    match echo_mode(o) {
        NO_ECHO => Echo::Nothing,
        ECHO_ON_EDIT if s.plain.get() => Echo::Line,
        PASSWORD | ECHO_ON_EDIT => {
            let sign = o.string(text_input::PASSWORD_SIGN).chars().next().unwrap_or('●');
            Echo::Signs { sign, reveal: s.reveal.get().map(|r| r.0) }
        }
        _ => Echo::Line,
    }
}

/// What passwords ask of an input method, as `Qt.InputMethodHints`: `ImhHiddenText`, `ImhSensitiveData`,
/// `ImhNoAutoUppercase` and `ImhNoPredictiveText`.
pub fn hints(o: &Obj) -> u32 {
    if is_password(o) { 0x1 | 0x2 | 0x4 | 0x40 } else { 0 }
}

/// With `PasswordEchoOnEdit` the first change since the field got the focus is to a new password, which shows.
pub fn begins_password(o: &Obj) -> bool {
    let s = state(o);
    echo_mode(o) == ECHO_ON_EDIT && {
        s.plain.set(true);
        s.fresh.replace(false)
    }
}

/// Shows the letter just typed for a while.
pub fn reveal(o: &Obj, at: usize, typed: &str) {
    let s = state(o);
    let delay = o.num(text_input::PASSWORD_DELAY);
    if echo_mode(o) != PASSWORD || delay <= 0.0 {
        return;
    }
    if let Some((_, timer)) = s.reveal.take() {
        o.engine().cancel(timer);
    }
    let last = at + typed.char_indices().next_back().map_or(0, |(i, _)| i);
    let me = o.downgrade();
    let timer = o.engine().after(Duration::from_millis(delay as u64), move || {
        if let Some(o) = me.upgrade() {
            state(&o).reveal.take();
            publish(&o, false);
        }
    });
    s.reveal.set(Some((last, timer)));
}

fn check(o: &Obj, text: &str) -> State {
    let v = state(o).validator.borrow().as_ref().map(|v| v.0.clone());
    v.filter(|v| !v.is_destroyed()).map_or(State::Acceptable, |v| validator::validate(&v, text))
}

/// Whether the text may become this. What is invalid already can be mended.
fn allows(o: &Obj, text: &str) -> bool {
    let now = read(o, |e| e.text().to_owned());
    check(o, text) != State::Invalid || check(o, &now) == State::Invalid
}

/// `acceptableInput`. Always for a `TextEdit`.
pub fn is_acceptable(o: &Obj) -> bool {
    if !state(o).is_line() {
        return true;
    }
    let text = read(o, |e| e.text().to_owned());
    let whole = state(o).mask.borrow().as_ref().is_none_or(|m| m.is_complete(&text));
    whole && check(o, &text) == State::Acceptable
}

pub fn accept(o: &Obj) {
    if is_acceptable(o) {
        o.emit(f::FINISHED, &[]);
        if !o.is_destroyed() {
            o.emit(text_input::ACCEPTED, &[]);
        }
    }
}

fn limit(o: &Obj) -> usize {
    o.num(text_input::MAX_LENGTH).max(0.0) as usize
}

fn units(text: &str) -> usize {
    edit::to_utf16(text, text.len())
}

/// The byte a place of a mask starts at.
fn byte(text: &str, place: usize) -> usize {
    text.char_indices().nth(place).map_or(text.len(), |(i, _)| i)
}

fn place(text: &str, at: usize) -> usize {
    text[..at].chars().count()
}

fn mask(o: &Obj) -> Option<Rc<Mask>> {
    state(o).mask.borrow().clone()
}

/// What stays of a text given from outside.
pub fn taken(o: &Obj, text: &str) -> String {
    match mask(o) {
        Some(m) => m.filled(&m.empty(), 0, text).0,
        None => edit::shortened(text, limit(o)).to_owned(),
    }
}

/// As [`field::replace`], within what the field accepts.
pub fn replace(o: &Obj, range: Range<usize>, with: &str, kind: How, aside: bool) -> bool {
    if let Some(m) = mask(o) {
        return fill(o, &m, range, with);
    }
    let s = state(o);
    let (new, with) = read(o, |e| {
        let stays = units(e.text()) - units(&e.text()[range.clone()]);
        let with = edit::shortened(with, limit(o).saturating_sub(stays));
        (e.preview(range.clone(), with), with)
    });
    if range.is_empty() && with.is_empty() && kind != How::Word || !allows(o, &new) {
        return false;
    }
    let mut e = s.editor.borrow_mut();
    if aside {
        e.replace_aside(range, with, kind)
    } else {
        e.replace(range, with, kind)
    }
    true
}

/// Blanks the places of a range and fills those from its start on.
fn fill(o: &Obj, m: &Mask, range: Range<usize>, with: &str) -> bool {
    let (old, from, to) = read(o, |e| (e.text().to_owned(), place(e.text(), range.start), place(e.text(), range.end)));
    let (new, end) = m.filled(&m.cleared(&old, from..to), from, with);
    write(o, &old, &new, end)
}

fn write(o: &Obj, old: &str, new: &str, end: usize) -> bool {
    if new != old && !allows(o, new) {
        return false;
    }
    let mut e = state(o).editor.borrow_mut();
    if new != old {
        e.replace(0..old.len(), new, How::Single);
    }
    let end = byte(new, end);
    e.move_to(end, false);
    new != old
}

/// Blanks the place a key points to. `false` without a mask, or for keys that erase more.
pub fn erase_place(o: &Obj, to: To) -> bool {
    let Some(m) = mask(o) else { return false };
    let (old, at) = read(o, |e| (e.text().to_owned(), place(e.text(), e.cursor())));
    let (which, end) = match to {
        To::Previous => {
            let Some(p) = m.previous(at) else { return true };
            (p, p)
        }
        To::Next => (m.next(at), at),
        _ => return false,
    };
    write(o, &old, &m.cleared(&old, which..which + 1), end);
    true
}

/// Where a key leads if a mask or a password decides: past what is fixed, and not to words nobody may know of.
pub fn goal(o: &Obj, to: To) -> Option<Option<usize>> {
    let len = read(o, |e| e.text().len());
    if is_password(o) {
        match to {
            To::PreviousWord => return Some(Some(0)),
            To::NextWord => return Some(Some(len)),
            _ => {}
        }
    }
    let m = mask(o)?;
    read(o, |e| {
        let at = place(e.text(), e.cursor());
        let to = match to {
            To::Previous => m.previous(at),
            To::Next => (at < m.places()).then(|| m.next(at + 1)),
            To::LineEnd | To::ParagraphEnd | To::End => Some(m.end(e.text(), at)),
            _ => return None,
        };
        Some(to.map(|p| byte(e.text(), p)))
    })
}

/// The field got the focus.
pub fn entered(o: &Obj) {
    if let Some(m) = mask(o) {
        let at = read(o, |e| byte(e.text(), m.next(0)));
        field::select(o, at, at);
    }
}

struct Line;

impl Line {
    fn watch(&self, o: &Obj) {
        let s = state(o);
        if let Some((old, id)) = s.validator.take() {
            old.disconnect(id);
        }
        if let Some(v) = o.obj(text_input::VALIDATOR) {
            let me = o.downgrade();
            let id = v.on(validator::CHANGED, move |_, _| {
                if let Some(o) = me.upgrade() {
                    publish(&o, false);
                }
            });
            s.validator.replace(Some((v, id)));
        }
    }
}

impl Native for Line {
    fn begin(&self, o: &Obj) {
        if let Some(c) = host::platform(o.engine()).and_then(|p| p.style_hints().password_character) {
            o.set_quiet(text_input::PASSWORD_SIGN, c.to_string());
        }
    }

    fn filter(&self, _: &Obj, slot: Slot, value: Value) -> Option<Value> {
        (slot != text_input::PASSWORD_SIGN || !value.text().is_empty()).then_some(value)
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if slot != text_input::PASSWORD_DELAY {
            return false;
        }
        o.set(slot, 0.0);
        true
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        let s = state(o);
        match slot {
            text_input::MAX_LENGTH => {
                let text = read(o, |e| e.text().to_owned());
                if mask(o).is_none() && units(&text) > limit(o) {
                    s.editor.borrow_mut().set_text(edit::shortened(&text, limit(o)).to_owned());
                    publish(o, false);
                }
            }
            text_input::VALIDATOR => {
                self.watch(o);
                publish(o, false);
            }
            text_input::MASK => {
                // With its blanks: they lead past fixed ones of the new mask.
                let old = read(o, |e| e.text().to_owned());
                s.mask.replace(Mask::parse(&o.string(slot)).map(Rc::new));
                // Without a mask nothing of what filled the last one stays.
                let (text, at) = mask(o).map_or_else(Default::default, |m| {
                    let text = m.filled(&m.empty(), 0, &old).0;
                    let at = byte(&text, m.next(0));
                    (text, at)
                });
                let mut e = s.editor.borrow_mut();
                e.set_text(text);
                e.move_to(at, false);
                drop(e);
                publish(o, true);
            }
            text_input::ECHO => {
                s.plain.set(false);
                s.fresh.set(true);
                publish(o, false);
            }
            text_input::PASSWORD_SIGN | text_input::AUTO_SCROLL => publish(o, false),
            _ => {}
        }
    }
}

pub(crate) fn register(e: &dux_engine::Engine) {
    e.register("QtQuick", &[], &[("TextInput", &TEXT_INPUT)]);
}
