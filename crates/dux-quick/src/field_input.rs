//! Keys, the mouse and input methods for text fields.

use std::ops::Range;

use dux_engine::{Obj, qt_api};
use dux_scene::{Button, ClipboardKind, ImeEvent, ImeState, KeyEvent, Modifiers, Point};

use crate::edit::{self, Editor, How};
use crate::edit_keys::{Action, To, action};
use crate::field::{self, enter, field as f, publish, read, select, select_to, state};
use crate::focus;
use crate::item::{self, item as i};
use crate::keys::{KEY_BACKSPACE, KEY_LEFT, KEY_RIGHT};
use crate::pointer::{self, Hover, Pointer};
use crate::rich_field;
use crate::scene::{self, Input};
use crate::text_edit::text_edit as e;
use crate::text_input;

const MAC: bool = cfg!(target_os = "macos");
/// Selecting with the mouse copies there, and the middle button pastes it.
const PRIMARY: bool = cfg!(all(unix, not(target_os = "macos")));

/// How far apart the presses of a triple click may be.
const NEAR: f64 = 5.0;

const TYPING: u32 = Modifiers::SHIFT.0 | Modifiers::KEYPAD.0;

/// The presses of a double or triple click, and what a drag after them selects from.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clicks {
    count: u8,
    ms: u64,
    at: Point,
    /// The selection's ends when the button went down.
    from: (usize, usize),
    dragging: bool,
}

pub fn begin(o: &Obj) {
    scene::set_input(o, INPUT);
    scene::set_buttons(o, if PRIMARY { Button::LEFT.0 | Button::MIDDLE.0 } else { Button::LEFT.0 });
}

/// Moves the caret or erases up to there. `None` where nothing is that way.
fn goal(o: &Obj, to: To) -> Option<usize> {
    let s = state(o);
    let len = read(o, |e| e.text().len());
    if s.is_line() {
        if let Some(at) = text_input::goal(o, to) {
            return at;
        }
        match to {
            To::Up | To::Down => return None,
            // Left to the view around it, but on a Mac these are what Home and End do.
            To::Start | To::End if !MAC => return None,
            To::LineStart | To::ParagraphStart | To::Start => return Some(0),
            To::LineEnd | To::ParagraphEnd | To::End => return Some(len),
            _ => {}
        }
    }
    match to {
        To::Up | To::Down => field::line_up_or_down(o, to == To::Down),
        To::LineStart | To::LineEnd => Some(field::line_end(o, to == To::LineEnd)),
        _ => read(o, |e| {
            let (text, at) = (e.text(), e.cursor());
            match to {
                To::Previous => (at > 0).then(|| e.previous()),
                To::Next => (at < len).then(|| e.next()),
                To::PreviousWord => (at > 0).then(|| edit::previous_word(text, at)),
                To::NextWord => (at < len).then(|| edit::next_word(text, at)),
                To::ParagraphStart => Some(edit::paragraph_at(text, at).start),
                To::ParagraphEnd => Some(edit::paragraph_at(text, at).end),
                To::Start => Some(0),
                _ => Some(len),
            }
        }),
    }
}

fn go(o: &Obj, to: To, extend: bool) -> bool {
    let s = state(o);
    let chosen = read(o, Editor::selection);
    s.drop_preedit();
    let column = s.column.get();
    let at = match to {
        // Out of a selection at the side the key points to.
        To::Previous if !extend && !chosen.is_empty() => Some(chosen.start),
        To::Next if !extend && !chosen.is_empty() => Some(chosen.end),
        To::PreviousWord | To::NextWord if !extend => {
            // An outward word move only collapses an announced selection.
            goal(o, to).or_else(|| read(o, |e| (!chosen.is_empty() && !e.restored_selection).then(|| e.cursor())))
        }
        To::Down if extend && !s.is_line() => goal(o, to).or(Some(read(o, |e| e.text().len()))),
        _ => goal(o, to),
    };
    let Some(at) = at else {
        s.column.set(column);
        publish(o, false);
        return false;
    };
    let column = s.column.get().filter(|_| matches!(to, To::Up | To::Down));
    s.editor.borrow_mut().move_to(at, extend);
    s.column.set(column);
    publish(o, false);
    true
}

/// What goes instead of the selection. Never more than that on a Mac, although Qt's fields erase it there too.
fn beyond_selection(o: &Obj, to: To) -> Option<Range<usize>> {
    if MAC {
        return None;
    }
    let from = match (state(o).is_line(), to) {
        (true, To::LineEnd) => read(o, Editor::cursor),
        (true, To::NextWord) | (false, To::LineEnd) => read(o, Editor::anchor),
        _ => return None,
    };
    let to = goal(o, to)?;
    Some(from.min(to)..from.max(to))
}

pub(super) fn erase(o: &Obj, to: To) {
    let s = state(o);
    s.preedit.take();
    let kind = match to {
        To::Previous => How::Backspace,
        To::Next => How::Delete,
        _ => How::Word,
    };
    let mut range = read(o, Editor::selection);
    if text_input::begins_password(o) {
        range = 0..read(o, |e| e.text().len());
    } else if !range.is_empty() {
        range = beyond_selection(o, to).unwrap_or(range);
    } else {
        if text_input::erase_place(o, to) {
            publish(o, true);
            return;
        }
        if to == To::Previous && rich_field::outdent(o) {
            return publish(o, true);
        }
        let at = read(o, Editor::cursor);
        let to = if to == To::Previous { Some(read(o, Editor::back)) } else { goal(o, to) }.unwrap_or(at);
        range = at.min(to)..at.max(to);
        if rich_field::holds_table_edge(o, range.clone()) {
            return publish(o, false);
        }
    }
    let empty_word = s.is_line() && kind == How::Word && range.is_empty();
    let changed = field::replace(o, range, "", kind, false);
    if changed && empty_word {
        return field::empty_word(o);
    }
    publish(o, changed);
}

/// Whether the field does something with a key, before it does.
fn wants(o: &Obj, what: Action) -> bool {
    let line = state(o).is_line();
    if !o.flag(f::READ_ONLY) {
        return true;
    }
    match what {
        Action::Copy | Action::SelectAll => true,
        Action::Move { .. } => line || state(o).by_keyboard.get() && o.flag(e::BY_KEYBOARD),
        // A line keeps them from what is around it, and does nothing.
        Action::Return => line,
        Action::Type => false,
        _ => line,
    }
}

fn perform(o: &Obj, what: Action, text: &str) -> bool {
    if !wants(o, what) {
        return false;
    }
    let fixed = o.flag(f::READ_ONLY);
    match what {
        Action::Move { to, select } => return go(o, to, select),
        Action::Copy => {
            field::copy(o, ClipboardKind::Clipboard);
        }
        Action::SelectAll => {
            state(o).ime_cursor.set(false);
            field::select_all(o);
        }
        Action::Return if state(o).is_line() => {
            text_input::accept(o);
            // For a default button.
            return false;
        }
        _ if fixed => {}
        Action::Type if text == "\t" && state(o).is_line() => return false,
        Action::Erase(to) => erase(o, to),
        Action::EraseAll => {
            field::select_all(o);
            // Of a password nothing is copied.
            if !field::copy(o, ClipboardKind::Clipboard) && !text_input::is_password(o) {
                return true;
            }
            let changed = field::replace(o, read(o, Editor::selection), "", How::Single, false);
            publish(o, changed)
        }
        Action::Cut => field::cut(o, true),
        Action::Paste => field::paste(o, ClipboardKind::Clipboard, true),
        Action::Undo => field::undo(o, true),
        Action::Redo => field::redo(o, true),
        // Qt has a line break there in formatted text only.
        Action::Return if text == "\u{2028}" && rich_field::is_rich(o) => type_text(o, text),
        Action::Return => type_text(o, "\n"),
        Action::Type => type_text(o, text),
    }
    true
}

fn type_text(o: &Obj, text: &str) {
    take(o, text, How::Typing);
}

fn take(o: &Obj, text: &str, how: How) {
    state(o).preedit.take();
    let at = read(o, |e| e.selection().start);
    let changed = enter(o, text, how);
    if changed && state(o).is_line() {
        text_input::reveal(o, at, text);
    }
    publish(o, changed);
}

/// A press with the field's own count of clicks: the scene tells of double ones only.
fn press(o: &Obj, e: &Pointer) {
    let s = state(o);
    let p = e.at(o);
    let near = |a: Point, b: Point| (a.x - b.x).abs() <= NEAR && (a.y - b.y).abs() <= NEAR;
    let last = s.clicks.get();
    let soon = e.time_ms.saturating_sub(last.ms) < pointer::double_click_ms(o.engine());
    let mut now = Clicks { count: 1, ms: e.time_ms, at: e.scene, ..Clicks::default() };
    if last.count == 2 && soon && near(last.at, e.scene) && o.flag(f::BY_MOUSE) {
        now.count = 3;
        s.drop_preedit();
        let all = read(o, |e| {
            let line = edit::paragraph_at(e.text(), field_at(o, p));
            if s.is_line() {
                0..e.text().len()
            } else {
                line.start..line.end + usize::from(e.text()[line.end..].starts_with('\n'))
            }
        });
        now.from = (all.start, all.end);
        s.clicks.set(now);
        select(o, all.start, all.end);
        return;
    }
    let at = field_at(o, p);
    let extend = o.flag(f::BY_MOUSE) && e.modifiers & Modifiers::SHIFT.0 != 0;
    let anchor = if extend { read(o, Editor::anchor) } else { at };
    now.from = (anchor, anchor);
    s.clicks.set(now);
    s.drop_preedit();
    select(o, anchor, at);
}

fn field_at(o: &Obj, p: Point) -> usize {
    field::at(o, p, false)
}

struct Fields;

/// For the fields of controls, which do more with a press.
pub const INPUT: &dyn Input = &Fields;

impl Fields {
    /// Whether the field is still there.
    fn focus(&self, o: &Obj) -> bool {
        if o.flag(f::FOCUS_ON_PRESS) && !o.flag(i::ACTIVE_FOCUS) {
            focus::force(o, focus::BY_MOUSE);
        }
        !o.is_destroyed()
    }

    fn take(&self, o: &Obj, e: &Pointer) -> bool {
        if e.button == Button::MIDDLE.0 {
            if o.flag(f::READ_ONLY) {
                return false;
            }
            return true;
        }
        // Only a handler inside brings the others, and a line takes them for the left one.
        if e.button != Button::LEFT.0 && !state(o).is_line() {
            return false;
        }
        rich_field::press(o, e.at(o));
        press(o, e);
        true
    }
}

impl Input for Fields {
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        if !e.is_touch() {
            return self.take(o, e) & self.focus(o);
        }
        // A finger gives the focus, and says with its release where the caret goes.
        let there = self.focus(o);
        if there {
            rich_field::press(o, e.at(o));
        }
        there
    }

    fn double_press(&self, o: &Obj, e: &Pointer) -> bool {
        let s = state(o);
        let mut now = s.clicks.get();
        // The third press comes first, and is one here as well when it's the fourth.
        if e.is_touch() || now.count != 1 || e.button != Button::LEFT.0 || !o.flag(f::BY_MOUSE) {
            return true;
        }
        // Near its end, a word loses to what follows it.
        let gap = field_at(o, e.at(o));
        let word = read(o, |e| {
            if !field::shows_letters(o) {
                return 0..e.text().len();
            }
            e.word_at(gap)
        });
        if s.is_line() && read(o, |e| e.selection().is_empty()) {
            select(o, word.start, word.start);
        }
        now.count = 2;
        now.from = (word.start, word.end);
        s.clicks.set(now);
        select(o, word.start, word.end);
        true
    }

    fn moved(&self, o: &Obj, e: &Pointer) {
        let s = state(o);
        // Dragging a finger is for the view around the field.
        if !o.flag(f::BY_MOUSE) || (e.buttons & Button::LEFT.0 == 0 && !s.is_line()) || e.is_touch() {
            return;
        }
        let mut clicks = s.clicks.get();
        if clicks.count == 3 {
            return;
        }
        let at = field_at(o, e.at(o));
        if !clicks.dragging {
            if clicks.count == 1 && at == clicks.from.0 {
                return;
            }
            clicks.dragging = true;
            s.clicks.set(clicks);
            scene::set_keeps_grab(o, true);
        }
        let (from, to) = clicks.from;
        if clicks.count == 2 && !s.is_line() {
            // Word by word, and never less than the one it began with.
            let over = read(o, |e| e.word_at(at));
            if at < from { select(o, to, over.start) } else { select(o, from, over.end.max(to)) }
        } else {
            select_to(o, from, at, clicks.count == 1 && o.num(f::MOUSE_MODE) == 1.0);
        }
    }

    fn released(&self, o: &Obj, e: &Pointer) {
        let s = state(o);
        scene::set_keeps_grab(o, false);
        let limit = qt_api::drag_distance(o.engine());
        if e.is_touch() && (s.is_line() || (e.scene.y - e.press.y).abs() <= limit) {
            press(o, e);
        }
        let mut clicks = s.clicks.get();
        rich_field::release(o, (!clicks.dragging).then(|| e.at(o)));
        if o.is_destroyed() {
            return;
        }
        clicks.dragging = false;
        s.clicks.set(clicks);
        match Button(e.button) {
            Button::LEFT if PRIMARY => {
                field::copy(o, ClipboardKind::Selection);
            }
            // Not at the press: another program's selection is only offered once that has brought the focus.
            Button::MIDDLE if !o.flag(f::READ_ONLY) => {
                let at = field_at(o, e.at(o));
                select(o, at, at);
                field::paste(o, ClipboardKind::Selection, true);
            }
            _ => {}
        }
    }

    fn canceled(&self, o: &Obj) {
        scene::set_keeps_grab(o, false);
        state(o).clicks.take();
    }

    fn hover(&self, o: &Obj, e: &Pointer, how: Hover) {
        rich_field::hover(o, (how != Hover::Leave).then(|| e.at(o)));
    }

    fn key(&self, o: &Obj, e: &KeyEvent) -> bool {
        e.pressed
            && action(e, state(o).is_line(), MAC).is_some_and(|a| {
                // TextInput collapses a selection to its logical start on Left and end
                // on Right, even when the arrows otherwise move in reverse.
                let collapse = matches!(a, Action::Move { to: To::Previous | To::Next, select: false })
                    && state(o).is_line()
                    && !read(o, Editor::selection).is_empty();
                let rtl = matches!(e.key, KEY_LEFT | KEY_RIGHT) && field::is_leftward(o);
                // At a line boundary Qt leaves the outward arrow to the parent
                // if undo restored the text but did not announce a selection.
                if collapse
                    && matches!(e.key, KEY_LEFT | KEY_RIGHT)
                    && read(o, |editor| {
                        let edge = if (e.key == KEY_LEFT) != rtl { 0 } else { editor.text().len() };
                        editor.restored_selection && editor.cursor() == edge
                    })
                {
                    return false;
                }
                let a = if !collapse && rtl { a.mirrored() } else { a };
                let held = |m: Modifiers| e.modifiers.0 & m.0 != 0;
                if a == Action::Return && held(Modifiers::CONTROL) && !state(o).is_line() {
                    return false;
                }
                let breaks = a == Action::Return && held(Modifiers::SHIFT);
                let used = perform(o, a, if breaks { "\u{2028}" } else { &e.text });
                let selects = matches!(a, Action::SelectAll | Action::Move { select: true, .. });
                // As in Qt, a line leaves this to the pointer.
                if PRIMARY && used && selects && !o.is_destroyed() && !state(o).is_line() {
                    field::copy(o, ClipboardKind::Selection);
                }
                used
            })
    }

    fn editable(&self, o: &Obj) -> bool {
        !o.flag(f::READ_ONLY)
    }

    fn overrides_shortcut(&self, o: &Obj, e: &KeyEvent) -> bool {
        if o.flag(f::READ_ONLY) {
            return false;
        }
        let line = state(o).is_line();
        // Qt leaves these to a shortcut of the program.
        let held = e.modifiers.0 & !TYPING;
        let letter = char::from_u32(e.key);
        if !MAC
            && (matches!(letter, Some('D' | 'E'))
                || matches!(e.key, KEY_BACKSPACE) && held & !Modifiers::CONTROL.0 != 0)
            && held != 0
        {
            return false;
        }
        match action(e, line, MAC) {
            // Return goes to a default button.
            None => false,
            Some(Action::Return) => !line && e.modifiers.0 & Modifiers::CONTROL.0 == 0,
            Some(Action::Move { to: To::Up | To::Down, .. }) => !line,
            Some(Action::Type) => e.modifiers.0 & !TYPING == 0 && (!line || e.text != "\t"),
            Some(Action::Erase(to)) => matches!(to, To::Previous | To::Next),
            Some(a) => wants(o, a),
        }
    }

    fn focusing(&self, o: &Obj, on: bool, reason: u32) {
        let s = state(o);
        if on {
            text_input::entered(o);
            o.set(f::CURSOR_VISIBLE, !o.flag(f::READ_ONLY));
            return;
        }
        // What was composed stays.
        s.ime_cursor.set(false);
        let composed = s.preedit.take().0;
        if !composed.is_empty() {
            type_text(o, &composed);
            if o.is_destroyed() {
                return;
            }
        }
        s.plain.set(false);
        s.fresh.set(true);
        let stays = o.flag(f::PERSISTENT) || matches!(reason, focus::ACTIVE_WINDOW | focus::POPUP);
        if !stays {
            field::deselect(o);
        }
        publish(o, false);
        o.set(f::CURSOR_VISIBLE, false);
        if !o.is_destroyed() && text_input::is_acceptable(o) {
            o.emit(f::FINISHED, &[]);
        }
    }

    fn ime_state(&self, o: &Obj) -> Option<ImeState> {
        if o.flag(f::READ_ONLY) {
            return None;
        }
        let caret = o.get(f::CURSOR_RECTANGLE);
        let caret = if let dux_engine::Value::Rect(r) = caret { *r } else { item::local_rect(o) };
        let hints = o.num(f::HINTS) as u32 | text_input::hints(o);
        let (text, cursor, anchor) = if text_input::is_password(o) {
            (String::new(), 0, 0)
        } else {
            // Its paragraph is all an input method looks at.
            read(o, |e| {
                let near = edit::paragraph_at(e.text(), e.cursor());
                let anchor = e.anchor().clamp(near.start, near.end) - near.start;
                (e.text()[near.clone()].to_owned(), e.cursor() - near.start, anchor)
            })
        };
        let composing = state(o).composing();
        Some(ImeState { caret: item::to_scene(o).map_rect(caret), hints, text, cursor, anchor, composing })
    }

    fn ime(&self, o: &Obj, e: &ImeEvent) -> bool {
        if o.flag(f::READ_ONLY) {
            return false;
        }
        let s = state(o);
        match e {
            ImeEvent::Preedit { text, caret } => {
                // Composing takes the selection's place from the start.
                let chosen = read(o, Editor::selection);
                let first = !text.is_empty() && s.preedit.borrow().0.is_empty();
                let begins = first && text_input::begins_password(o);
                let all = read(o, |e| 0..e.text().len());
                let gone = if begins { all } else { chosen };
                // In a line, what is composed then belongs to the same undo step.
                let how = if s.is_line() { How::Typing } else { How::Single };
                let erased = first && !gone.is_empty() && field::replace(o, gone, "", how, false);
                let at = caret.filter(|c| text.is_char_boundary(*c)).unwrap_or(text.len());
                s.ime_cursor.set(s.is_line() && text.is_empty() && caret.is_some());
                s.preedit.replace((text.clone(), at));
                publish(o, erased);
            }
            ImeEvent::Commit(text) | ImeEvent::CommitWithCursor(text) => {
                s.ime_cursor.set(s.is_line() && matches!(e, ImeEvent::CommitWithCursor(_)));
                if text.is_empty() {
                    s.drop_preedit();
                    publish(o, false);
                } else {
                    // In a document each is a step for undo.
                    take(o, text, if s.is_line() { How::Typing } else { How::Paste });
                }
            }
            ImeEvent::Delete { before, after } => {
                let range = read(o, |e| {
                    let (text, at) = (e.text(), e.cursor());
                    let edge = |mut i: usize| {
                        while !text.is_char_boundary(i) {
                            i -= 1;
                        }
                        i
                    };
                    edge(at.saturating_sub(*before))..edge((at + after).min(text.len()))
                });
                let changed = field::replace(o, range, "", How::Single, true);
                publish(o, changed);
            }
            ImeEvent::Replace { range, text } => {
                let Some(range) = read(o, |e| {
                    let near = edit::paragraph_at(e.text(), e.cursor());
                    let range = near.start + range.start..near.start + range.end;
                    (range.end <= near.end && e.text().get(range.clone()).is_some()).then_some(range)
                }) else {
                    return false;
                };
                s.drop_preedit();
                let changed = field::replace(o, range, text, How::Single, true);
                publish(o, changed);
            }
        }
        true
    }

    fn ime_end(&self, o: &Obj, commit: bool) {
        state(o).ime_cursor.set(false);
        let composed = state(o).preedit.take().0;
        if commit && !composed.is_empty() {
            type_text(o, &composed);
        } else {
            publish(o, false);
        }
    }
}

#[test]
fn a_commit_with_a_cursor_is_composing_during_the_edit() {
    let line = crate::fixture::create(
        r#"import QtQuick
        TextInput {
            property string trace: ""
            onTextEdited: trace += inputMethodComposing ? "edit+" : "edit-"
            onInputMethodComposingChanged: trace += inputMethodComposing ? "start" : "stop"
        }"#,
    );
    let trace = || line.get_named("trace").unwrap().to_string();
    assert!(INPUT.ime(&line, &ImeEvent::CommitWithCursor("a".into())));
    assert_eq!(trace(), "edit+start");
    assert!(INPUT.ime(&line, &ImeEvent::Preedit { text: "か".into(), caret: Some(3) }));
    assert!(INPUT.ime(&line, &ImeEvent::CommitWithCursor("仮".into())));
    assert_eq!(trace(), "edit+startedit+");
    perform(&line, Action::SelectAll, "");
    assert_eq!(trace(), "edit+startedit+stop");
    assert!(INPUT.ime(&line, &ImeEvent::Commit("b".into())));
    assert_eq!(trace(), "edit+startedit+stopedit-");
}
