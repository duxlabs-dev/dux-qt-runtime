//! Native menus and tray icons.

use std::cell::{Cell, RefCell};

use dux_scene::{MenuItem, Pixels, TrayEvent, TrayIcon};
use windows_sys::Win32::UI::Shell::{NIN_SELECT, NINF_KEY};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CONTEXTMENU, WM_LBUTTONDBLCLK, WM_MBUTTONUP};

use super::ffi::{self, Helper, Icon};

/// As `NIN_SELECT`, by the keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

/// Shows a menu until it closes, and returns what was chosen.
pub(crate) fn choose(items: &[MenuItem], owner: Option<isize>, helper: &Helper, at: (i32, i32)) -> Option<u64> {
    let mut ids = Vec::new();
    let menu = build(items, &mut ids);
    let number = menu.choose(owner, helper, at);
    ids.get((number as usize).checked_sub(1)?).copied()
}

/// Windows has 32 bits for an item, of which 0 is none: it gets its place in `ids`, from 1.
fn build(items: &[MenuItem], ids: &mut Vec<u64>) -> ffi::Menu {
    let menu = ffi::Menu::new();
    for item in items {
        let MenuItem::Action { id, text, enabled, checked, shortcut, children } = item else {
            menu.separator();
            continue;
        };
        if children.is_empty() {
            ids.push(*id);
            menu.item(ids.len() as u32, &label(text, shortcut), *enabled, *checked == Some(true));
        } else {
            menu.submenu(build(children, ids), text, *enabled);
        }
    }
    menu
}

/// What follows a tab stands on the right.
fn label(text: &str, shortcut: &str) -> String {
    if shortcut.is_empty() { text.into() } else { format!("{text}\t{shortcut}") }
}

pub(crate) struct Tray {
    native: ffi::Tray,
    shown: RefCell<(Option<Icon>, String)>,
    pub menu: RefCell<Vec<MenuItem>>,
    /// The release after a double click counts as another click.
    twice: Cell<bool>,
}

impl Tray {
    pub fn new(helper: &Helper, number: u16) -> Self {
        let native = ffi::Tray::new(helper, number);
        Self { native, shown: RefCell::default(), menu: RefCell::default(), twice: Cell::new(false) }
    }

    pub fn update(&self, icon: TrayIcon) -> bool {
        let size = ffi::small_icon();
        let picture = icon.icon.as_ref().and_then(|p| Icon::new(&picture(p, size), size));
        self.menu.replace(icon.menu);
        // The one before goes once it no longer shows.
        let _before = self.shown.replace((picture, icon.tooltip));
        self.show()
    }

    /// Whether there is a tray. If one comes later, this has to be called again.
    pub fn show(&self) -> bool {
        let shown = self.shown.borrow();
        self.native.show(shown.0.as_ref(), &shown.1)
    }

    pub fn event(&self, message: u32) -> Option<TrayEvent> {
        match message {
            NIN_SELECT | NIN_KEYSELECT => (!self.twice.replace(false)).then_some(TrayEvent::Activated),
            WM_LBUTTONDBLCLK => {
                self.twice.set(true);
                Some(TrayEvent::DoubleClicked)
            }
            WM_MBUTTONUP => Some(TrayEvent::MiddleClicked),
            WM_CONTEXTMENU => Some(TrayEvent::MenuRequested),
            _ => None,
        }
    }
}

/// A picture as an `.ico` has it: a header, the pixels from the bottom up in BGRA, and a mask that is of no use beside
/// their alpha. In the middle of a square of this size, as Windows would stretch anything else.
fn picture(p: &Pixels, size: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(40 + (size * size * 4 + size * size.div_ceil(32) * 4) as usize);
    // Its height counts the mask too.
    for field in [40, size, size * 2, 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        out.extend(field.to_le_bytes());
    }
    let scale = f64::from(p.width.max(p.height).max(1)) / f64::from(size);
    let edge = |of: u32| (f64::from(size) - f64::from(of) / scale) / 2.0;
    let (left, top) = (edge(p.width), edge(p.height));
    for y in (0..size).rev() {
        for x in 0..size {
            let from = |at: u32, edge: f64| (f64::from(at) - edge) * scale;
            let [r, g, b, a] = average(p, from(x, left), from(y, top), scale);
            let straight = |c: f64| if a > 0.0 { (c * 255.0 / a).round().min(255.0) as u8 } else { 0 };
            out.extend([straight(b), straight(g), straight(r), a.round() as u8]);
        }
    }
    out.resize(out.len() + (size * size.div_ceil(32) * 4) as usize, 0);
    out
}

/// Of the pixels in a square, each by how much of it lies there. There is nothing outside of the picture.
fn average(p: &Pixels, x: f64, y: f64, side: f64) -> [f64; 4] {
    let covered = |from: f64, to: u32| {
        let cells = from.floor().max(0.0) as u32..((from + side).ceil().max(0.0) as u32).min(to);
        cells.map(move |i| (i, (from + side).min(f64::from(i) + 1.0) - from.max(f64::from(i))))
    };
    let mut sum = [0.0; 4];
    for (row, high) in covered(y, p.height) {
        for (column, wide) in covered(x, p.width) {
            let at = (row as usize * p.width as usize + column as usize) * 4;
            for (s, c) in sum.iter_mut().zip(&p.rgba[at..at + 4]) {
                *s += f64::from(*c) * high.max(0.0) * wide.max(0.0) / (side * side);
            }
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(width: u32, height: u32, rgba: Vec<u8>) -> Pixels {
        Pixels { width, height, rgba: rgba.into() }
    }

    #[test]
    fn pictures_become_icons() {
        // Red over half of a green that is half there.
        let p = pixels(1, 2, [[255, 0, 0, 255], [0, 128, 0, 128]].concat());
        let ico = picture(&p, 2);
        let head: Vec<_> = ico[..16].chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        assert_eq!((head, ico.len()), (vec![40, 2, 4, 1 | 32 << 16], 40 + 16 + 8));
        // From the bottom, and half a pixel from the left, as it is only one wide.
        assert_eq!(ico[40..48], [0, 255, 0, 64, 0, 255, 0, 64]);
        assert_eq!(ico[48..56], [0, 0, 255, 128, 0, 0, 255, 128]);
    }

    #[test]
    fn icons_shrink_smoothly() {
        let p = pixels(4, 4, [[255; 4], [0; 4]].concat().repeat(8));
        assert!(picture(&p, 2)[40..56].chunks(4).all(|c| c == [255, 255, 255, 128]));
        assert!(picture(&pixels(0, 0, Vec::new()), 16)[40..].iter().all(|b| *b == 0));
    }

    #[test]
    fn shortcuts_stand_on_the_right() {
        assert_eq!((label("&Save", "Ctrl+S"), label("&Save", "")), ("&Save\tCtrl+S".into(), "&Save".to_owned()));
    }
}
