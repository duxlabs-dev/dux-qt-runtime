//! Keys, buttons and cursors by Qt's numbers, from Rune's.

use dux_scene::{Button, CursorShape};
use rune_window::cursor::CursorIcon;
use rune_window::event::MouseButton;
use rune_window::keyboard::{Key, KeyEvent, KeyLocation, NamedKey};

pub(crate) const UNKNOWN: u32 = 0x01ff_ffff;

/// The key without Shift, if it types something.
pub(crate) fn plain(e: &KeyEvent) -> u32 {
    match &e.key_without_modifiers {
        Key::Character(s) => character(s),
        _ => 0,
    }
}

pub(crate) fn character(s: &str) -> u32 {
    let Some(c) = s.chars().next() else { return UNKNOWN };
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) => u as u32,
        _ => c as u32,
    }
}

pub(crate) fn named(k: NamedKey, location: KeyLocation, shift: bool) -> u32 {
    use NamedKey as N;
    match k {
        N::Space => 0x20,
        N::Escape => 0x0100_0000,
        N::Tab if shift => 0x0100_0002,
        N::Tab => 0x0100_0001,
        N::Backspace => 0x0100_0003,
        N::Enter if location == KeyLocation::Numpad => 0x0100_0005,
        N::Enter => 0x0100_0004,
        N::Insert => 0x0100_0006,
        N::Delete => 0x0100_0007,
        N::Pause => 0x0100_0008,
        N::PrintScreen => 0x0100_0009,
        N::Clear => 0x0100_000b,
        N::Home => 0x0100_0010,
        N::End => 0x0100_0011,
        N::ArrowLeft => 0x0100_0012,
        N::ArrowUp => 0x0100_0013,
        N::ArrowRight => 0x0100_0014,
        N::ArrowDown => 0x0100_0015,
        N::PageUp => 0x0100_0016,
        N::PageDown => 0x0100_0017,
        N::Shift => 0x0100_0020,
        // Qt swaps these two on macOS.
        N::Super if cfg!(target_os = "macos") => 0x0100_0021,
        N::Control if cfg!(target_os = "macos") => 0x0100_0022,
        N::Control => 0x0100_0021,
        N::Super => 0x0100_0022,
        N::Alt => 0x0100_0023,
        N::CapsLock => 0x0100_0024,
        N::NumLock => 0x0100_0025,
        N::ScrollLock => 0x0100_0026,
        N::ContextMenu => 0x0100_0055,
        N::Help => 0x0100_0058,
        k => k.name().strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).map_or(UNKNOWN, |n| 0x0100_002f + n),
    }
}

pub(crate) fn button(b: MouseButton) -> Button {
    match b {
        MouseButton::Left => Button::LEFT,
        MouseButton::Right => Button::RIGHT,
        MouseButton::Middle => Button::MIDDLE,
        MouseButton::Back => Button::BACK,
        MouseButton::Forward => Button::FORWARD,
        // X11 numbers buttons from one and reserves 4 through 7 for the wheel.
        #[cfg(target_os = "linux")]
        MouseButton::Other(n @ 10..) => Button(1u32.checked_shl(u32::from(n - 5)).unwrap_or(0)),
        // `Qt.ExtraButton3` on, a bit each. Rune counts from the left button.
        MouseButton::Other(n) => Button(1u32.checked_shl(u32::from(n)).unwrap_or(0)),
    }
}

/// `None` hides the pointer.
pub(crate) fn cursor(shape: CursorShape) -> Option<CursorIcon> {
    use CursorIcon as C;
    Some(match shape.0 {
        1 => C::NResize,
        2 => C::Crosshair,
        3 => C::Wait,
        4 => C::Text,
        5 => C::NsResize,
        6 => C::EwResize,
        7 => C::NeswResize,
        8 => C::NwseResize,
        9 => C::AllScroll,
        10 => return None,
        11 => C::RowResize,
        12 => C::ColResize,
        13 => C::Pointer,
        14 => C::NotAllowed,
        15 => C::Help,
        16 => C::Progress,
        17 => C::Grab,
        18 => C::Grabbing,
        19 => C::Copy,
        20 => C::Move,
        21 => C::Alias,
        _ => C::Default,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use rune_window::event::ElementState;
    use rune_window::keyboard::{NativeKeyCode, PhysicalKey};

    use super::*;

    pub(crate) fn press(logical: Key, plain: Key, text: &str) -> KeyEvent {
        KeyEvent {
            physical_key: PhysicalKey::Unidentified(NativeKeyCode::Unidentified),
            logical_key: logical,
            text: Some(text.into()),
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: None,
            key_without_modifiers: plain,
        }
    }

    pub(crate) fn ch(s: &str) -> Key {
        Key::Character(s.into())
    }

    #[test]
    fn letters_without_one_capital_stay() {
        assert_eq!(["a", "ä", "ß", ""].map(character), [0x41, 0xc4, 0xdf, UNKNOWN]);
    }

    #[test]
    fn buttons_are_bits() {
        let all = [MouseButton::Left, MouseButton::Right, MouseButton::Middle, MouseButton::Back, MouseButton::Forward];
        assert_eq!(all.map(|b| button(b).0), [1, 2, 4, 8, 16]);
        assert_eq!(button(MouseButton::Other(5)).0, 32);
        #[cfg(target_os = "linux")]
        assert_eq!(button(MouseButton::Other(10)).0, 32);
        assert_eq!(button(MouseButton::Other(900)).0, 0);
    }
}
