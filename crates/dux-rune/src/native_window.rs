//! What the windows of macOS and Windows have in common, on rune-window.

use dux_scene::{CursorShape, Size, TouchPhase, WindowRole, WindowSpec, WindowState};
use rune_window::event::TouchPhase as RunePhase;
use rune_window::window::{Fullscreen, ResizeDirection, Window as RuneWindow};

use crate::keys;

/// Of a window that asks for no size.
const UNSIZED: Size = Size { w: 160.0, h: 160.0 };
pub(crate) const FRAMELESS: u32 = 0x800;
pub(crate) const STAYS_ON_TOP: u32 = 0x4_0000;
pub(crate) const NO_FOCUS: u32 = 0x20_0000;

/// The size a window opens with.
pub(crate) fn first_size(spec: &WindowSpec) -> Size {
    match spec.size {
        s if s == Size::default() && !matches!(spec.role, WindowRole::Popup { .. }) => UNSIZED,
        s => Size::new(s.w.max(1.0), s.h.max(1.0)),
    }
}

pub(crate) fn state_of(w: &RuneWindow) -> WindowState {
    if w.is_minimized() == Some(true) {
        WindowState::Minimized
    } else if w.fullscreen().is_some() {
        WindowState::Fullscreen
    } else if w.is_maximized() {
        WindowState::Maximized
    } else {
        WindowState::Normal
    }
}

pub(crate) fn set_state(w: &RuneWindow, state: WindowState) {
    let full = state == WindowState::Fullscreen;
    if w.fullscreen().is_some() != full {
        w.set_fullscreen(full.then_some(Fullscreen::Borderless(None)));
    }
    if !full && w.is_maximized() != (state == WindowState::Maximized) {
        w.set_maximized(state == WindowState::Maximized);
    }
    w.set_minimized(state == WindowState::Minimized);
}

pub(crate) fn show_cursor(w: &RuneWindow, cursor: CursorShape) {
    let icon = keys::cursor(cursor);
    w.set_cursor_visible(icon.is_some());
    if let Some(icon) = icon {
        w.set_cursor_icon(icon);
    }
}

pub(crate) fn touch_phase(phase: RunePhase) -> TouchPhase {
    match phase {
        RunePhase::Started => TouchPhase::Begin,
        RunePhase::Moved => TouchPhase::Update,
        RunePhase::Ended => TouchPhase::End,
        RunePhase::Cancelled => TouchPhase::Cancel,
    }
}

pub(crate) fn resize_direction(edges: u32) -> Option<ResizeDirection> {
    // `Qt.Edges`: top 1, left 2, right 4, bottom 8.
    Some(match edges {
        1 => ResizeDirection::North,
        2 => ResizeDirection::West,
        3 => ResizeDirection::NorthWest,
        4 => ResizeDirection::East,
        5 => ResizeDirection::NorthEast,
        8 => ResizeDirection::South,
        10 => ResizeDirection::SouthWest,
        12 => ResizeDirection::SouthEast,
        _ => return None,
    })
}
