//! A key event of Windows by Qt's numbers.

use dux_scene::Modifiers;
use rune_window::keyboard::{Key, KeyEvent, KeyLocation, ModifiersState};

pub(crate) use crate::keys::{UNKNOWN, button, character, named, plain};

pub(crate) fn modifiers(m: ModifiersState) -> Modifiers {
    let pairs = [
        (m.shift_key(), Modifiers::SHIFT),
        (m.control_key(), Modifiers::CONTROL),
        (m.super_key(), Modifiers::META),
        (m.alt_key(), Modifiers::ALT),
    ];
    pairs.into_iter().filter(|p| p.0).fold(Modifiers::NONE, |all, p| all.with(p.1))
}

/// `Qt.Key_*`, the text and the modifiers of a key event.
pub(crate) fn key(e: &KeyEvent, held: ModifiersState) -> (u32, String, Modifiers) {
    let mut mods = modifiers(held);
    if e.location == KeyLocation::Numpad {
        mods = mods.with(Modifiers::KEYPAD);
    }
    let code = match &e.logical_key {
        Key::Named(n) => named(*n, e.location, held.shift_key()),
        // Control turns letters into control codes. The key is still the letter.
        Key::Character(s) if !held.control_key() => character(s),
        _ => match &e.key_without_modifiers {
            Key::Character(s) => character(s),
            Key::Named(n) => named(*n, e.location, held.shift_key()),
            _ => UNKNOWN,
        },
    };
    let text = e.text_with_all_modifiers.as_deref().or(e.text.as_deref()).unwrap_or_default();
    (code, text.into(), mods)
}

#[cfg(test)]
mod tests {
    use rune_window::keyboard::NamedKey;

    use super::*;
    use crate::keys::tests::{ch, press};

    #[test]
    fn keys_have_qts_numbers() {
        let none = ModifiersState::empty();
        assert_eq!(key(&press(ch("a"), ch("a"), "a"), none), (0x41, "a".into(), Modifiers::NONE));
        assert_eq!(key(&press(ch("!"), ch("1"), "!"), ModifiersState::SHIFT).0, 0x21);
        let copy = key(&press(ch("c"), ch("c"), "\u{3}"), ModifiersState::CONTROL);
        assert_eq!(copy, (0x43, "\u{3}".into(), Modifiers::CONTROL));
        assert_eq!(key(&press(ch("e"), ch("e"), "e"), ModifiersState::SUPER).2, Modifiers::META);
        let named = |n, m| key(&press(Key::Named(n), Key::Named(n), ""), m);
        assert_eq!(named(NamedKey::Tab, ModifiersState::SHIFT).0, 0x0100_0002);
        assert_eq!(named(NamedKey::Control, ModifiersState::CONTROL).0, 0x0100_0021);
        assert_eq!(named(NamedKey::Super, ModifiersState::SUPER).0, 0x0100_0022);
        // Unlike on macOS the arrows aren't part of the keypad.
        assert_eq!(named(NamedKey::ArrowUp, none), (0x0100_0013, String::new(), Modifiers::NONE));
    }
}
