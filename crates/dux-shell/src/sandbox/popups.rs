// Ported from dux-qt-runtime (LGPL-3.0-only).
//! The popups of a worker's windows. The shell opens one of its own where the worker asked, on the item that shows the
//! window, and shows the worker's in it.
use super::session::{Kind, Session, Window, screen_name, screen_size};
use super::*;
use crate::geometry::{ANCHOR, anchor, area};
use crate::window::{self as host, popup, window as base};
use dux_engine::SigId;
use dux_quick::scene;
use dux_sandbox::server::limits;
use dux_sandbox::window::Placement;

/// The worker's window has one more.
pub(super) fn added(s: &Rc<Session>, w: &Rc<Window>) {
    let Kind::Popup(parent) = w.kind else { return };
    if s.hidden.get() {
        return s.dismiss(w);
    }
    let Some(parent) = s.window(parent) else { return s.dismiss(w) };
    for viewer in parent.surface.viewers() {
        open(&viewer, s, &parent, w);
    }
}

/// An item shows the window `w` from now on: its popups may have waited for that.
pub(super) fn open_all(o: &Obj, s: &Rc<Session>, w: &Window) {
    for popup in s.popups(w.key) {
        if s.hidden.get() { s.dismiss(&popup) } else { open(o, s, w, &popup) }
    }
}

/// Of the items that show the window one opens the popup: the one last given input, or any while that is not shown. While
/// none is, the popup waits for the first that is.
fn is_host(o: &Obj, parent: &Window, w: &Window) -> bool {
    if w.host().is_some() || w.dismissed.get() || !surface::is_showing(o) {
        return false;
    }
    let used = there(&parent.last_used.borrow());
    used.is_none_or(|used| used == *o || !surface::shows(&used, parent) || !surface::is_showing(&used))
}

fn open(o: &Obj, s: &Rc<Session>, parent: &Window, w: &Rc<Window>) {
    if s.has_ended() || !is_host(o, parent, w) {
        return;
    }
    let screen = scene::of(o).and_then(|s| screen_name(o, s.screen()));
    let screen = screen_size(o, screen.as_deref());
    let most = (limits::POPUP_AXIS.min(screen.0), limits::POPUP_AXIS.min(screen.1));
    let made = layers::make(o, layers::POPUP, |window, content| {
        // From here on it has one.
        w.host.replace(window.downgrade());
        if let Some(anchor) = window.group(popup::ANCHOR) {
            anchor.set(anchor::ITEM, o.clone());
        }
        place(w);
        surface::show_popup(content, s, w, most);
    });
    let window = match made {
        Ok(window) => window,
        Err(why) => {
            log(o.engine(), &SHELL, Level::Warning, &format!("Could not open a popup for a worker: {why}"));
            return s.dismiss(w);
        }
    };
    if s.has_ended() {
        return window.destroy_later();
    }
    // Closed from outside, as by a click next to it: the worker is told its popup is gone.
    let (session, weak) = (Rc::downgrade(s), Rc::downgrade(w));
    window.on(SigId::changed(base::VISIBLE), move |window, _| {
        if let (Some(s), Some(w)) = (session.upgrade(), weak.upgrade())
            && !window.flag(base::VISIBLE)
            && w.mapped.get()
            // Otherwise the worker took it away itself, and can show it again.
            && w.surface.shown.get().has_picture
            && w.host.borrow().is(window)
        {
            s.dismiss(&w);
        }
    });
    layers::add_mark(s, &window);
    let session = Rc::downgrade(s);
    window.on(SigId::changed(base::HEIGHT), move |_, _| {
        if let Some(s) = session.upgrade() {
            layers::refresh_marks(&s)
        }
    });
}

/// The keyboard is only for a popup that answers the last press there was in any of the shell's windows, if the worker had
/// that one.
pub(super) fn grab(s: &Session, w: &Window, press: Option<u64>) {
    let Some(window) = w.host().filter(|w| w.is_class(&host::POPUP)) else { return };
    let given = press.and_then(|press| s.input.answers(window.engine(), press));
    host::set_press(&window, given.flatten());
    window.set(popup::GRAB, given.is_some());
}

/// The popup is gone for good.
pub(super) fn gone(w: &Window) {
    if let Some(window) = w.host.take().upgrade() {
        window.destroy_later()
    }
}

fn edges(value: u32) -> u32 {
    const TOP: u32 = 1;
    const LEFT: u32 = 2;
    const RIGHT: u32 = 4;
    const BOTTOM: u32 = 8;
    match value {
        1 => TOP,
        2 => BOTTOM,
        3 => LEFT,
        4 => RIGHT,
        5 => TOP | LEFT,
        6 => BOTTOM | LEFT,
        7 => TOP | RIGHT,
        8 => BOTTOM | RIGHT,
        _ => 0,
    }
}

/// What the popup hangs off, in the coordinates of a window of which the shell shows `shown`: that window or a place close
/// by, not anywhere on the screen.
fn anchor_rect(placement: &Placement, shown: (i32, i32)) -> [i32; 4] {
    let reach = limits::POPUP_OFFSET;
    let axis = |at: i32, offset: i32, length: i32, shown: i32| {
        let end = shown.max(0).saturating_add(reach);
        let at = at.saturating_add(offset).clamp(-reach, end - 1);
        // One without a size would stand for the whole window.
        (at, length.clamp(1, end - at))
    };
    let (rect, offset) = (placement.anchor_rect, placement.offset);
    let (x, width) = axis(rect.x, offset.0, rect.width, shown.0);
    let (y, height) = axis(rect.y, offset.1, rect.height, shown.1);
    [x, y, width, height]
}

/// Puts the shell's popup where the worker asks for it now.
pub(super) fn place(w: &Window) {
    let Some(window) = w.host().filter(|w| w.is_class(&host::POPUP)) else { return };
    let Some(anchor) = window.group(popup::ANCHOR).filter(|a| a.is_class(&ANCHOR)) else { return };
    let Some(rect) = anchor.group(anchor::RECT) else { return };
    let placement = w.placement.get();
    let shown = anchor.obj(anchor::ITEM).map_or((0, 0), |o| surface::shown_size(&o));
    for (slot, to) in [area::X, area::Y, area::W, area::H].into_iter().zip(anchor_rect(&placement, shown)) {
        rect.set(slot, to);
    }
    anchor.set(anchor::EDGES, edges(placement.anchor));
    anchor.set(anchor::GRAVITY, edges(placement.gravity));
    // Moved to be on the screen as a whole, whether or not the worker asks for that: the shell's mark is at its top.
    let slide = 3;
    anchor.set(anchor::ADJUST, placement.adjustment & 63 | slide);
    anchor.emit(anchor::UPDATED, &[]);
}

#[test]
fn a_popup_stays_close_to_its_window() {
    use dux_sandbox::window::Area;
    let at = |x, y, width, height, offset| {
        let anchor_rect = Area { x, y, width, height };
        self::anchor_rect(&Placement { anchor_rect, offset, ..Default::default() }, (300, 200))
    };
    assert_eq!(at(10, 20, 30, 40, (5, -5)), [15, 15, 30, 40]);
    assert_eq!(at(i32::MAX, i32::MIN, 50, 50, (i32::MAX, i32::MIN)), [811, -512, 1, 50]);
    assert_eq!(at(-600, 0, i32::MAX, i32::MAX, (0, 0)), [-512, 0, 1324, 712]);
}
