//! Keys, buttons and cursors by Qt's numbers.

use dux_scene::{Button, CursorShape, Modifiers};
use kbvm::{Keysym, ModifierMask};
use rune_wayland::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;

/// `Qt.GroupSwitchModifier`.
const GROUP_SWITCH: Modifiers = Modifiers(0x4000_0000);

/// The first keysym of a run, how many there are, and the `Qt.Key` of the first. This is what Qt 6.12.1 on Wayland
/// answered to every keysym that isn't a character. Those left out it doesn't know.
const RUNS: &[(u32, u32, u32)] = &[
    (0xfe03, 1, 0x0100_1103),
    (0xfe20, 1, 0x0100_0002),
    (0xfe50, 32, 0x0100_1250),
    (0xfe80, 1, 0x0100_1280),
    (0xfe81, 1, 0x0100_1280),
    (0xfe82, 1, 0x0100_1282),
    (0xfe83, 1, 0x0100_1282),
    (0xfe84, 1, 0x0100_1284),
    (0xfe85, 1, 0x0100_1284),
    (0xfe86, 1, 0x0100_1286),
    (0xfe87, 1, 0x0100_1286),
    (0xfe88, 1, 0x0100_1288),
    (0xfe89, 1, 0x0100_1288),
    (0xfe8a, 3, 0x0100_128a),
    (0xfe90, 4, 0x0100_1290),
    (0xff08, 1, 0x0100_0003),
    (0xff09, 1, 0x0100_0001),
    (0xff0b, 1, 0x0100_0007),
    (0xff0d, 1, 0x0100_0004),
    (0xff13, 1, 0x0100_0008),
    (0xff14, 1, 0x0100_0026),
    (0xff15, 1, 0x0100_000a),
    (0xff1b, 1, 0x0100_0000),
    (0xff20, 32, 0x0100_1120),
    (0xff50, 1, 0x0100_0010),
    (0xff51, 6, 0x0100_0012),
    (0xff57, 1, 0x0100_0011),
    (0xff61, 1, 0x0100_0009),
    (0xff63, 1, 0x0100_0006),
    (0xff65, 2, 0x0100_0123),
    (0xff67, 1, 0x0100_0055),
    (0xff68, 1, 0x0100_0122),
    (0xff69, 1, 0x0102_0001),
    (0xff6a, 1, 0x0100_0058),
    (0xff7e, 1, 0x0100_117e),
    (0xff7f, 1, 0x0100_0025),
    (0xff89, 1, 0x0100_0001),
    (0xff8d, 1, 0x0100_0005),
    (0xff95, 1, 0x0100_0010),
    (0xff96, 6, 0x0100_0012),
    (0xff9c, 1, 0x0100_0011),
    (0xff9d, 1, 0x0100_000b),
    (0xff9e, 2, 0x0100_0006),
    (0xffbe, 35, 0x0100_0030),
    (0xffe1, 1, 0x0100_0020),
    (0xffe2, 2, 0x0100_0020),
    (0xffe4, 1, 0x0100_0021),
    (0xffe5, 1, 0x0100_0024),
    (0xffe6, 1, 0x0100_0020),
    (0xffe7, 1, 0x0100_0022),
    (0xffe8, 2, 0x0100_0022),
    (0xffea, 1, 0x0100_0023),
    (0xffeb, 1, 0x0100_0022),
    (0xffec, 1, 0x0100_0022),
    (0xffed, 1, 0x0100_0022),
    (0xffee, 1, 0x0100_0022),
    (0xffff, 1, 0x0100_0007),
    (0x1008_11bd, 2, 0x0110_0004),
    (0x1008_1200, 10, 0x30),
    (0x1008_120a, 1, 0x2a),
    (0x1008_120b, 1, 0x23),
    (0x1008_ff02, 5, 0x0100_00b2),
    (0x1008_ff10, 1, 0x0100_0093),
    (0x1008_ff11, 3, 0x0100_0070),
    (0x1008_ff14, 4, 0x0100_0080),
    (0x1008_ff18, 1, 0x0100_0090),
    (0x1008_ff19, 1, 0x0100_00a0),
    (0x1008_ff1b, 1, 0x0100_0092),
    (0x1008_ff1c, 1, 0x0100_0084),
    (0x1008_ff1d, 1, 0x0100_00cb),
    (0x1008_ff1e, 1, 0x0100_00bc),
    (0x1008_ff1f, 1, 0x0100_00cc),
    (0x1008_ff20, 1, 0x0100_00e4),
    (0x1008_ff21, 1, 0x0100_010b),
    (0x1008_ff22, 1, 0x0100_010d),
    (0x1008_ff26, 4, 0x0100_0061),
    (0x1008_ff2b, 2, 0x0100_00b8),
    (0x1008_ff2e, 1, 0x0100_00bb),
    (0x1008_ff2f, 1, 0x0102_0004),
    (0x1008_ff30, 1, 0x0100_0091),
    (0x1008_ff31, 1, 0x0100_0085),
    (0x1008_ff32, 1, 0x0100_00a1),
    (0x1008_ff33, 1, 0x0100_00a1),
    (0x1008_ff35, 3, 0x0100_00bd),
    (0x1008_ff38, 1, 0x0100_0094),
    (0x1008_ff39, 7, 0x0100_00c0),
    (0x1008_ff40, 16, 0x0100_00a2),
    (0x1008_ff50, 5, 0x0100_00c7),
    (0x1008_ff55, 1, 0x0100_000b),
    (0x1008_ff56, 14, 0x0100_00ce),
    (0x1008_ff65, 3, 0x0100_00dc),
    (0x1008_ff68, 1, 0x0100_0120),
    (0x1008_ff69, 2, 0x0100_00df),
    (0x1008_ff6b, 1, 0x0100_0121),
    (0x1008_ff6c, 3, 0x0100_00e1),
    (0x1008_ff72, 6, 0x0100_00e5),
    (0x1008_ff7b, 8, 0x0100_00eb),
    (0x1008_ff87, 1, 0x0100_00f3),
    (0x1008_ff89, 19, 0x0100_00f4),
    (0x1008_ff9f, 1, 0x0100_0107),
    (0x1008_ffa0, 1, 0x0101_0000),
    (0x1008_ffa1, 2, 0x0100_0109),
    (0x1008_ffa3, 4, 0x0100_0114),
    (0x1008_ffa7, 1, 0x0100_010c),
    (0x1008_ffa8, 1, 0x0100_0108),
    (0x1008_ffa9, 1, 0x0100_0110),
    (0x1008_ffb0, 3, 0x0100_0111),
    (0x1008_ffb3, 1, 0x0100_011f),
];

/// Its `Qt.Key`, and zero for one Qt has no number for.
pub(crate) fn code(sym: Keysym) -> u32 {
    if let Some((from, _, to)) = RUNS.iter().find(|r| (r.0..r.0 + r.1).contains(&sym.0)) {
        return to + sym.0 - from;
    }
    let Some(c) = sym.char() else { return 0 };
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) => u as u32,
        _ => c as u32,
    }
}

pub(crate) fn modifiers(held: ModifierMask) -> Modifiers {
    let pairs = [
        (ModifierMask::SHIFT, Modifiers::SHIFT),
        (ModifierMask::CONTROL, Modifiers::CONTROL),
        (ModifierMask::ALT, Modifiers::ALT),
        (ModifierMask::SUPER, Modifiers::META),
    ];
    pairs.into_iter().filter(|p| held.contains(p.0)).fold(Modifiers::NONE, |all, p| all.with(p.1))
}

/// The modifier that a key is, by its `Qt.Key`. The compositor counts it in only after the key's own event.
pub(crate) fn modifier_of(code: u32) -> Modifiers {
    match code {
        0x0100_0020 => Modifiers::SHIFT,
        0x0100_0021 => Modifiers::CONTROL,
        0x0100_0022 => Modifiers::META,
        0x0100_0023 => Modifiers::ALT,
        0x0100_1103 => GROUP_SWITCH,
        _ => Modifiers::NONE,
    }
}

/// From the kernel's `BTN_LEFT` on, a bit each.
pub(crate) fn button(code: u32) -> Button {
    Button(code.checked_sub(0x110).and_then(|n| 1u32.checked_shl(n)).unwrap_or(0))
}

/// `None` hides the pointer.
pub(crate) fn cursor(shape: CursorShape) -> Option<Shape> {
    Some(match shape.0 {
        1 => Shape::NResize,
        2 => Shape::Crosshair,
        3 => Shape::Wait,
        4 => Shape::Text,
        5 => Shape::NsResize,
        6 => Shape::EwResize,
        7 => Shape::NeswResize,
        8 => Shape::NwseResize,
        9 => Shape::AllScroll,
        10 => return None,
        11 => Shape::RowResize,
        12 => Shape::ColResize,
        13 => Shape::Pointer,
        14 => Shape::NotAllowed,
        15 => Shape::Help,
        16 => Shape::Progress,
        17 => Shape::Grab,
        18 => Shape::Grabbing,
        19 => Shape::Copy,
        20 => Shape::Move,
        21 => Shape::Alias,
        _ => Shape::Default,
    })
}

/// Over the edges in `Qt.Edges` bits.
pub(crate) fn edge_cursor(edges: u32) -> Shape {
    match edges {
        1 | 8 => Shape::NsResize,
        2 | 4 => Shape::EwResize,
        3 | 12 => Shape::NwseResize,
        _ => Shape::NeswResize,
    }
}

#[cfg(test)]
mod tests {
    use kbvm::syms;

    use super::*;

    #[test]
    fn keys_have_qts_numbers() {
        let known = [
            (syms::a, 0x41),
            (syms::exclam, 0x21),
            (syms::ssharp, 0xdf),
            (syms::Adiaeresis, 0xc4),
            (syms::Cyrillic_es, 0x421),
            (syms::EuroSign, 0x20ac),
            (syms::KP_5, 0x35),
            (syms::KP_Enter, 0x0100_0005),
            (syms::KP_Begin, 0x0100_000b),
            (syms::ISO_Left_Tab, 0x0100_0002),
            (syms::F35, 0x0100_0052),
            (syms::Down, 0x0100_0015),
            (syms::dead_caron, 0x0100_125a),
            (syms::dead_E, 0x0100_1282),
            (syms::Hyper_L, 0x0100_0022),
            (syms::XF86AudioMicMute, 0x0100_0113),
            (syms::XF86Launch5, 0x0100_00a7),
            (syms::Execute, 0),
            (syms::XF86Fn, 0),
        ];
        for (sym, key) in known {
            assert_eq!(code(sym), key, "{sym:?}");
        }
    }

    #[test]
    fn runs_are_in_order_and_apart() {
        assert!(RUNS.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0));
    }

    #[test]
    fn buttons_are_bits() {
        assert_eq!([0x110, 0x111, 0x112, 0x113, 0x115, 0x100].map(|c| button(c).0), [1, 2, 4, 8, 32, 0]);
    }
}
