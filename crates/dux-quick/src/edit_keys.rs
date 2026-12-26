//! What keys do in a text field, on macOS and elsewhere.
//!
//! Outside macOS they are what Qt 6.12 was recorded doing (tests/editing in dux-conformance), with the bindings Qt has
//! on Linux desktops. Those of macOS are the ones of <https://doc.qt.io/qt-6/qkeysequence.html#standard-shortcuts>.

use dux_scene::{KeyEvent, Modifiers};

use crate::key_sequence::Sequence;
use crate::keys::{KEY_BACKSPACE, KEY_ENTER, KEY_RETURN};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Previous,
    Next,
    PreviousWord,
    NextWord,
    LineStart,
    LineEnd,
    Up,
    Down,
    ParagraphStart,
    ParagraphEnd,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Move {
        to: To,
        select: bool,
    },
    Erase(To),
    /// The whole line goes to the clipboard.
    EraseAll,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Undo,
    Redo,
    /// Return and Enter: a new line, or the field is done.
    Return,
    Type,
}

impl Action {
    /// What an arrow does where the text runs from right to left.
    pub fn mirrored(self) -> Self {
        let Self::Move { to, select } = self else { return self };
        let to = match to {
            To::Previous => To::Next,
            To::Next => To::Previous,
            To::PreviousWord => To::NextWord,
            To::NextWord => To::PreviousWord,
            to => to,
        };
        Self::Move { to, select }
    }
}

const fn go(to: To) -> Action {
    Action::Move { to, select: false }
}

/// Moves select with Shift held as well.
const COMMON: &[(&str, Action)] = &[
    ("Left", go(To::Previous)),
    ("Right", go(To::Next)),
    ("Up", go(To::Up)),
    ("Down", go(To::Down)),
    ("Backspace", Action::Erase(To::Previous)),
    ("Shift+Backspace", Action::Erase(To::Previous)),
    ("Del", Action::Erase(To::Next)),
    ("Ctrl+A", Action::SelectAll),
    ("Ctrl+C", Action::Copy),
    ("Ctrl+V", Action::Paste),
    ("Ctrl+X", Action::Cut),
    ("Ctrl+Z", Action::Undo),
    ("Ctrl+Shift+Z", Action::Redo),
];

const ELSEWHERE: &[(&str, Action)] = &[
    ("Ctrl+Left", go(To::PreviousWord)),
    ("Ctrl+Right", go(To::NextWord)),
    ("Home", go(To::LineStart)),
    ("End", go(To::LineEnd)),
    ("Ctrl+Home", go(To::Start)),
    ("Ctrl+End", go(To::End)),
    ("Ctrl+Backspace", Action::Erase(To::PreviousWord)),
    ("Ctrl+Del", Action::Erase(To::NextWord)),
    ("Ctrl+D", Action::Erase(To::Next)),
    ("Ctrl+E", go(To::LineEnd)),
    ("Ctrl+K", Action::Erase(To::LineEnd)),
    ("Ctrl+Ins", Action::Copy),
    ("Shift+Ins", Action::Paste),
    ("Ctrl+Shift+Ins", Action::Paste),
    ("Shift+Del", Action::Cut),
];

const ELSEWHERE_IN_A_LINE: &[(&str, Action)] = &[("Ctrl+U", Action::EraseAll)];

const MAC: &[(&str, Action)] = &[
    ("Alt+Left", go(To::PreviousWord)),
    ("Alt+Right", go(To::NextWord)),
    ("Ctrl+Left", go(To::LineStart)),
    ("Meta+Left", go(To::LineStart)),
    ("Ctrl+Right", go(To::LineEnd)),
    ("Meta+Right", go(To::LineEnd)),
    ("Alt+Up", go(To::ParagraphStart)),
    ("Alt+Down", go(To::ParagraphEnd)),
    ("Ctrl+Up", go(To::Start)),
    ("Ctrl+Down", go(To::End)),
    ("Home", go(To::Start)),
    ("End", go(To::End)),
    ("Meta+B", go(To::Previous)),
    ("Meta+F", go(To::Next)),
    ("Meta+P", go(To::Up)),
    ("Meta+N", go(To::Down)),
    ("Meta+A", go(To::ParagraphStart)),
    ("Meta+E", go(To::ParagraphEnd)),
    ("Meta+H", Action::Erase(To::Previous)),
    ("Meta+D", Action::Erase(To::Next)),
    ("Meta+K", Action::Erase(To::ParagraphEnd)),
    ("Meta+Backspace", Action::Erase(To::Previous)),
    ("Alt+Backspace", Action::Erase(To::PreviousWord)),
    ("Ctrl+Backspace", Action::Erase(To::LineStart)),
    ("Alt+Del", Action::Erase(To::NextWord)),
    ("Ctrl+Del", Action::Erase(To::LineEnd)),
];

const HELD: u32 = Modifiers::SHIFT.0 | Modifiers::CONTROL.0 | Modifiers::ALT.0 | Modifiers::META.0;

/// `None` for a key that a `TextInput`, which is a line, or a `TextEdit` has no use for.
pub fn action(e: &KeyEvent, line: bool, mac: bool) -> Option<Action> {
    let held = e.modifiers.0 & HELD;
    let find = |held: u32| {
        let all = COMMON.iter().chain(if mac { MAC } else { ELSEWHERE });
        let all = all.chain(if line && !mac { ELSEWHERE_IN_A_LINE } else { &[] });
        all.into_iter().find(|(keys, _)| Sequence::parse(keys).0 == [e.key | held]).map(|(_, a)| *a)
    };
    if let Some(a) = find(held) {
        return Some(a);
    }
    if mac && e.key == KEY_BACKSPACE {
        return find(held & !Modifiers::SHIFT.0);
    }
    if line && !mac && e.key == KEY_BACKSPACE {
        let word = held & Modifiers::CONTROL.0 != 0;
        return Some(Action::Erase(if word { To::PreviousWord } else { To::Previous }));
    }
    if held == Modifiers::CONTROL.0 | Modifiers::SHIFT.0 && matches!(char::from_u32(e.key), Some('D' | 'E')) {
        return None;
    }
    if held & Modifiers::SHIFT.0 != 0
        && let Some(Action::Move { to, .. }) = find(held & !Modifiers::SHIFT.0)
    {
        return Some(Action::Move { to, select: true });
    }
    if matches!(e.key, KEY_RETURN | KEY_ENTER) {
        let plain = held & (Modifiers::ALT.0 | Modifiers::META.0) == 0;
        return (line || mac || plain).then_some(Action::Return);
    }
    // Alt and Control together are AltGr, and Alt alone types signs on a Mac.
    let commands = if mac { Modifiers::CONTROL.0 | Modifiers::META.0 } else { Modifiers::CONTROL.0 };
    let command = held & commands != 0 && held & Modifiers::ALT.0 == 0;
    let typed = e.text.chars().next().is_some_and(|c| !c.is_control() && !is_private(c) || c == '\t');
    (typed && !command).then_some(Action::Type)
}

/// macOS gives keys without a character one of these.
fn is_private(c: char) -> bool {
    matches!(c, '\u{e000}'..='\u{f8ff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(keys: &str, text: &str) -> KeyEvent {
        let k = Sequence::parse(keys).0[0];
        let (key, modifiers) = (k & !HELD, Modifiers(k & HELD));
        KeyEvent { pressed: true, key, text: text.into(), modifiers, repeat: false, scan_code: 0, plain: 0, time_ms: 0 }
    }

    #[test]
    fn by_platform() {
        let select = |to| Some(Action::Move { to, select: true });
        for (keys, text, elsewhere, mac) in [
            ("Left", "", Some(go(To::Previous)), Some(go(To::Previous))),
            ("Shift+Left", "", select(To::Previous), select(To::Previous)),
            ("Ctrl+Shift+Left", "", select(To::PreviousWord), select(To::LineStart)),
            ("Alt+Shift+Right", "", None, select(To::NextWord)),
            ("Home", "", Some(go(To::LineStart)), Some(go(To::Start))),
            ("Ctrl+Backspace", "\u{8}", Some(Action::Erase(To::PreviousWord)), Some(Action::Erase(To::LineStart))),
            ("Ctrl+Shift+Z", "\u{1a}", Some(Action::Redo), Some(Action::Redo)),
            ("Shift+Del", "\u{7f}", Some(Action::Cut), None),
            ("Alt+Shift+Backspace", "\u{8}", Some(Action::Erase(To::Previous)), Some(Action::Erase(To::PreviousWord))),
            ("Meta+Backspace", "\u{8}", Some(Action::Erase(To::Previous)), Some(Action::Erase(To::Previous))),
            ("A", "a", Some(Action::Type), Some(Action::Type)),
            ("Alt+E", "´", Some(Action::Type), Some(Action::Type)),
            ("Ctrl+B", "\u{2}", None, None),
            ("Ctrl+1", "1", None, None),
            ("Ctrl+Alt+Q", "@", Some(Action::Type), Some(Action::Type)),
            ("Meta+E", "e", Some(Action::Type), Some(go(To::ParagraphEnd))),
            ("Esc", "\u{1b}", None, None),
            ("F5", "\u{f708}", None, None),
            ("Shift+Return", "\r", Some(Action::Return), Some(Action::Return)),
        ] {
            assert_eq!(action(&press(keys, text), true, false), elsewhere, "{keys}");
            assert_eq!(action(&press(keys, text), true, true), mac, "{keys} on macOS");
        }
    }
}
