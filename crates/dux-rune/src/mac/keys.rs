//! Keys, buttons and cursors by Qt's numbers.

use dux_scene::{CursorShape, Modifiers};
use objc2::rc::Retained;
use objc2_app_kit::NSCursor;
use rune_window::keyboard::{Key, KeyEvent, KeyLocation, ModifiersState, NamedKey};

pub(crate) use crate::keys::{UNKNOWN, button, character, named, plain};

/// Command and Control trade places, as Qt does on macOS.
pub(crate) fn modifiers(m: ModifiersState) -> Modifiers {
    let pairs = [
        (m.shift_key(), Modifiers::SHIFT),
        (m.super_key(), Modifiers::CONTROL),
        (m.control_key(), Modifiers::META),
        (m.alt_key(), Modifiers::ALT),
    ];
    pairs.into_iter().filter(|p| p.0).fold(Modifiers::NONE, |all, p| all.with(p.1))
}

/// `Qt.Key_*`, the text and the modifiers of a key event.
pub(crate) fn key(e: &KeyEvent, held: ModifiersState) -> (u32, String, Modifiers) {
    let mut mods = modifiers(held);
    // Qt counts the arrows as part of the keypad on macOS.
    let arrow = matches!(
        e.logical_key,
        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight | NamedKey::ArrowUp | NamedKey::ArrowDown)
    );
    if e.location == KeyLocation::Numpad || arrow {
        mods = mods.with(Modifiers::KEYPAD);
    }
    let code = match &e.logical_key {
        Key::Named(n) => named(*n, e.location, held.shift_key()),
        // Option and Control turn letters into symbols and control codes. The key is still the letter.
        Key::Character(s) if !held.alt_key() && !held.control_key() => character(s),
        _ => match &e.key_without_modifiers {
            Key::Character(s) => character(s),
            Key::Named(n) => named(*n, e.location, held.shift_key()),
            _ => UNKNOWN,
        },
    };
    let text = e.text_with_all_modifiers.as_deref().or(e.text.as_deref()).unwrap_or_default();
    // AppKit gives function keys code points of its private range.
    // Qt has none for a command, so that nobody takes Cmd+B for a typed letter.
    let command = held.super_key() && !held.control_key() && !held.alt_key();
    let control = held.control_key() && !held.super_key() && matches!(e.logical_key, Key::Character(_));
    let typed = |c: &char| !(command || control || ('\u{f700}'..='\u{f8ff}').contains(c));
    let text = text.chars().filter(typed).collect();
    (code, text, mods)
}

/// Sets the pointer now, for windows whose cursor AppKit doesn't look after.
pub(crate) fn set_cursor(shape: CursorShape) {
    let to = match shape.0 {
        2 => NSCursor::crosshairCursor(),
        4 => NSCursor::IBeamCursor(),
        5 | 11 => resize(true),
        6 | 12 => resize(false),
        13 => NSCursor::pointingHandCursor(),
        14 => NSCursor::operationNotAllowedCursor(),
        9 | 17 | 20 => NSCursor::openHandCursor(),
        18 => NSCursor::closedHandCursor(),
        19 => NSCursor::dragCopyCursor(),
        21 => NSCursor::dragLinkCursor(),
        _ => NSCursor::arrowCursor(),
    };
    if NSCursor::currentCursor() != to {
        to.set();
    }
}

/// The successors came with macOS 15.
#[expect(deprecated)]
fn resize(up_down: bool) -> Retained<NSCursor> {
    if up_down { NSCursor::resizeUpDownCursor() } else { NSCursor::resizeLeftRightCursor() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::tests::{ch, press};

    #[test]
    fn keys_have_qts_numbers() {
        let none = ModifiersState::empty();
        assert_eq!(key(&press(ch("a"), ch("a"), "a"), none), (0x41, "a".into(), Modifiers::NONE));
        assert_eq!(key(&press(ch("!"), ch("1"), "!"), ModifiersState::SHIFT).0, 0x21);
        // Option-e is still the E key.
        assert_eq!(key(&press(ch("´"), ch("e"), ""), ModifiersState::ALT).0, 0x45);
        let copy = key(&press(ch("c"), ch("c"), "c"), ModifiersState::SUPER);
        assert_eq!(copy, (0x43, String::new(), Modifiers::CONTROL));
        assert_eq!(key(&press(ch("\u{2}"), ch("b"), "\u{2}"), ModifiersState::CONTROL).1, "");
        assert_eq!(key(&press(ch("∫"), ch("b"), "∫"), ModifiersState::SUPER | ModifiersState::ALT).1, "∫");
        let named = |n, m| key(&press(Key::Named(n), Key::Named(n), "\u{f704}"), m);
        assert_eq!(named(NamedKey::F1, none), (0x0100_0030, String::new(), Modifiers::NONE));
        assert_eq!(named(NamedKey::F12, none).0, 0x0100_003b);
        assert_eq!(named(NamedKey::Tab, ModifiersState::SHIFT).0, 0x0100_0002);
        assert_eq!(named(NamedKey::ArrowUp, none).2, Modifiers::KEYPAD);
        assert_eq!(named(NamedKey::Super, ModifiersState::SUPER).0, 0x0100_0021);
        assert_eq!(named(NamedKey::Control, ModifiersState::CONTROL).0, 0x0100_0022);
    }
}
