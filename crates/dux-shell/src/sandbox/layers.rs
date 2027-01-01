// Ported from dux-qt-runtime (LGPL-3.0-only).
//! The windows that a worker puts on the screens itself. Each of its layer surfaces shows in a layer-shell window of the
//! shell's own, set up the way the worker asked, and each window that it means to stand among the user's in one that does.
use super::session::{Kind, Session, Surface, Window, screen_size};
use super::*;
use crate::window::{self as host, window as base};
use crate::{geometry, panel};
use dux_engine::{Atom, Making, Recipe, SigId};
use dux_quick::item::{self, item as i};
use dux_sandbox::server::limits;
use dux_sandbox::window::{Layer, WindowOrder};

const PANEL: &str = "qrc:/qt/qml/Quickshell/_Sandbox/SandboxPanel.qml";
const FLOATING: &str = "qrc:/qt/qml/Quickshell/_Sandbox/SandboxFloating.qml";
pub(super) const POPUP: &str = "qrc:/qt/qml/Quickshell/_Sandbox/SandboxPopup.qml";

pub(super) fn register(e: &Engine) {
    for (name, url, source) in [
        ("SandboxPanel", PANEL, include_str!("../../qml/SandboxPanel.qml")),
        ("SandboxFloating", FLOATING, include_str!("../../qml/SandboxFloating.qml")),
        ("SandboxPopup", POPUP, include_str!("../../qml/SandboxPopup.qml")),
    ] {
        e.register_embedded("Quickshell._Sandbox", name, url, source);
    }
}

// The anchors of wlr-layer-shell.
const TOP: u32 = 1;
const BOTTOM: u32 = 2;
const LEFT: u32 = 4;
const RIGHT: u32 = 8;
/// One part in this many of a screen is the most a worker's windows keep free for themselves, and what the panels of
/// others are taken to at most.
const PANEL_SHARE: i32 = 4;

/// Makes one of the shell's windows from a document of ours. `set` gets it with its `SandboxSurface` before any binding
/// runs and before it shows.
pub(super) fn make(parent: &Obj, url: &str, set: impl FnOnce(&Obj, &Obj)) -> Result<Obj, String> {
    let e = parent.engine();
    let ty = e.load(url).map_err(|e| e.first().map(ToString::to_string).unwrap_or_default())?;
    let making = Making::start(e, &Recipe::Type(ty), Some(parent), None, None).map_err(|e| e.to_string())?;
    let window = making.root().clone();
    let Some(content) = window.get_named("content").and_then(|c| c.as_object()) else {
        return Err("it has no content".into());
    };
    set(&window, &content);
    making.finish().map_err(|e| e.to_string())
}

/// A layer surface the way the shell shows it.
#[derive(Clone, Debug, PartialEq)]
struct Placed {
    layer: Layer,
    screen: (i32, i32),
    /// What of the screen its zone takes.
    taken: (i32, i32),
    /// The top of the window can end up above the screen.
    at_bottom: bool,
}

/// Bounds the margins to what keeps all of the window in `room`. One only counts on a side the window is anchored to, and
/// between two the window is as large as they leave it.
fn bound_margins(layer: &mut Layer, room: (i32, i32)) {
    let bounded = |start: i32, end: i32, at_start: bool, at_end: bool, spare: i32| {
        let start = if at_start { start.clamp(0, spare.max(0)) } else { 0 };
        (start, if at_end { end.clamp(0, (spare - start).max(0)) } else { 0 })
    };
    let has = |edge| layer.anchor & edge != 0;
    let [top, right, bottom, left] = layer.margins;
    let spare = |room: i32, size: i32| room.saturating_sub(size.max(1));
    let (left, right) = bounded(left, right, has(LEFT), has(RIGHT), spare(room.0, layer.size.0));
    let (top, bottom) = bounded(top, bottom, has(TOP), has(BOTTOM), spare(room.1, layer.size.1));
    layer.margins = [top, right, bottom, left];
}

/// Bounds the zone the window keeps others out of to `most` on its axis, the margin next to it included, and returns what
/// it takes of the screen.
fn bound_zone(layer: &mut Layer, most: (i32, i32)) -> (i32, i32) {
    if layer.exclusive_zone <= 0 {
        return (0, 0);
    }
    let has = |edge| layer.anchor & edge != 0;
    let (across, along) = (has(LEFT) != has(RIGHT), has(TOP) != has(BOTTOM));
    // In a corner, or held to no one edge, it has no zone.
    if across == along {
        layer.exclusive_zone = 0;
        return (0, 0);
    }
    // They are within the screen by now, and the other of the two is zero.
    let [top, right, bottom, left] = layer.margins;
    let (margin, most) = if along { (top + bottom, most.1) } else { (left + right, most.0) };
    layer.exclusive_zone = layer.exclusive_zone.clamp(0, (most - margin).max(0));
    if layer.exclusive_zone == 0 {
        return (0, 0);
    }
    let taken = layer.exclusive_zone + margin;
    if along { (0, taken) } else { (taken, 0) }
}

/// The mark is at the top centre of a window, and a worker must not get it off the screen while the rest of the window
/// shows. So neither a size nor a margin reaches past the screen, and the zones the worker's windows keep free, which move
/// its other windows, are small and are taken off the room for margins. Zones of other programs still move a window that is
/// not held at the top: one that reaches nearly as far up as the screen can lose its top to them but never its bottom, so
/// it is marked there too.
///
/// `layers` with the sizes of their screens, in the order they were made: an earlier window's zone does not give way to a
/// later one's.
fn place(layers: Vec<(Layer, (i32, i32))>, hidden: bool) -> Vec<Placed> {
    let taken_by_others = |all: &[Placed], own: &Layer, at: usize| {
        let mut taken = (0i32, 0i32);
        for (_, other) in all.iter().enumerate().filter(|(i, _)| *i != at) {
            let apart = own.screen.is_some() && other.layer.screen.is_some() && own.screen != other.layer.screen;
            if !apart {
                taken = (taken.0 + other.taken.0, taken.1 + other.taken.1);
            }
        }
        taken
    };
    let less = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0, a.1 - b.1);
    let mut all: Vec<Placed> = Vec::with_capacity(layers.len());
    for (mut layer, screen) in layers {
        if hidden {
            layer.keyboard = 0;
        }
        layer.size = (layer.size.0.clamp(0, screen.0.max(0)), layer.size.1.clamp(0, screen.1.max(0)));
        bound_margins(&mut layer, screen);
        let most = (screen.0 / PANEL_SHARE, screen.1 / PANEL_SHARE);
        let others = taken_by_others(&all, &layer, all.len());
        let taken = bound_zone(&mut layer, less(most, others));
        all.push(Placed { layer, screen, taken, at_bottom: false });
    }
    for at in 0..all.len() {
        let mut layer = all[at].layer.clone();
        // Below zero it is not moved by the zones of others.
        if layer.exclusive_zone >= 0 {
            let screen = all[at].screen;
            let room = less(screen, taken_by_others(&all, &layer, at));
            bound_margins(&mut layer, room);
            let reach = layer.size.1 + layer.margins[2];
            all[at].at_bottom = layer.anchor & TOP == 0 && reach > room.1 - screen.1 / PANEL_SHARE;
            all[at].layer = layer;
        }
    }
    all
}

/// Has the shell's window be what the worker asked for.
fn apply(window: &Obj, layer: &Layer) {
    let (Some(anchors), Some(margins)) = (window.group(panel::panel::ANCHORS), window.group(panel::panel::MARGINS))
    else {
        return;
    };
    for (slot, edge) in [
        (panel::anchors::TOP, TOP),
        (panel::anchors::BOTTOM, BOTTOM),
        (panel::anchors::LEFT, LEFT),
        (panel::anchors::RIGHT, RIGHT),
    ] {
        anchors.set(slot, layer.anchor & edge != 0);
    }
    use geometry::margins;
    for (slot, margin) in [margins::TOP, margins::RIGHT, margins::BOTTOM, margins::LEFT].into_iter().zip(layer.margins)
    {
        margins.set(slot, margin);
    }
    // The worker's numbers for the layer and the keyboard are the window's own.
    let options = window.attached(&panel::ATTACHED);
    options.set(panel::attached::LAYER, layer.layer.min(3));
    options.set(panel::attached::KEYBOARD, layer.keyboard.min(2));
    window.set(base::IMPLICIT_WIDTH, layer.size.0.max(1));
    window.set(base::IMPLICIT_HEIGHT, layer.size.1.max(1));
    // Below zero the window ignores the zones of others, and has none.
    if layer.exclusive_zone < 0 {
        window.set(panel::panel::MODE, 1);
    } else {
        window.set(panel::panel::ZONE, layer.exclusive_zone);
    }
}

fn hosted(s: &Session) -> Vec<Rc<Window>> {
    s.windows().into_iter().filter(|w| w.hosted.get()).collect()
}
/// A worker may have the same few windows, of either kind.
fn has_room(s: &Session) -> bool {
    hosted(s).len() < limits::LAYER_SURFACES
}
/// Where its layers are to be by what it asks for now.
fn places(s: &Session, o: &Obj) -> Vec<(Rc<Window>, Layer)> {
    let layers = hosted(s).into_iter().filter_map(|w| {
        let layer = w.layer.borrow().clone()?;
        let screen = screen_size(o, layer.screen.as_deref());
        Some((w, (layer, screen)))
    });
    let (windows, layers): (Vec<_>, Vec<_>) = layers.unzip();
    let placed = place(layers, s.hidden.get());
    let set = |(w, placed): (Rc<Window>, Placed)| {
        w.at_bottom.set(placed.at_bottom);
        (w, placed.layer)
    };
    windows.into_iter().zip(placed).map(set).collect()
}

/// Sets the windows and their marks up for what the worker asks for now.
pub(super) fn refresh(s: &Session) {
    let Some(o) = s.owner() else { return };
    for (w, layer) in places(s, &o) {
        if let Some(window) = w.host() {
            apply(&window, &layer);
            show(s, &w, &window);
        }
        if s.has_ended() {
            return;
        }
    }
    refresh_marks(s);
}

/// While the worker's windows are hidden, the shell's stays where it is and shows nothing of it: for its place among the
/// others, and so that the worker is not told it was closed.
fn show(s: &Session, w: &Window, window: &Obj) {
    let hidden = s.hidden.get();
    if let Some(content) = window.obj(base::CONTENT) {
        content.set(i::OPACITY, if hidden { 0. } else { 1. });
    }
    let whole = |n: i32| f64::from(n);
    let input = w.surface.input.borrow().as_ref().map(|areas| {
        let rect = |a: &dux_sandbox::window::Area| dux_scene::Rect {
            x: whole(a.x),
            y: whole(a.y),
            w: whole(a.width),
            h: whole(a.height),
        };
        areas.iter().map(rect).collect()
    });
    host::set_region(window, if hidden { Some(Vec::new()) } else { input });
}

/// The surface takes input somewhere else.
pub(super) fn take_region(s: &Session, surface: &Rc<Surface>) {
    for w in hosted(s).iter().filter(|w| w.kind == Kind::Layer && Rc::ptr_eq(&w.surface, surface)) {
        if let Some(window) = w.host() {
            show(s, w, &window)
        }
    }
}

/// A window of the worker for a screen is to be shown.
pub(super) fn open(s: &Rc<Session>, o: &Obj, w: &Rc<Window>) {
    if !s.may_have_layers || !has_room(s) {
        return s.order_window(WindowOrder::Close { window: w.key });
    }
    // The marks on the other windows hear of it before it shows.
    w.hosted.set(true);
    refresh(s);
    if s.has_ended() {
        return;
    }
    let Some((_, layer)) = places(s, o).into_iter().find(|(x, _)| Rc::ptr_eq(x, w)) else { return };
    let made = make(o, PANEL, |window, content| {
        window.attached(&panel::ATTACHED).set(panel::attached::NAMESPACE, layer.namespace.as_str());
        let named = |screen: &Obj| layer.screen.as_deref() == Some(&*screen.string(crate::screen::NAME));
        if let Some(screen) = screens(o.engine()).into_iter().find(named) {
            window.set(base::SCREEN, screen);
        }
        apply(window, &layer);
        show(s, w, window);
        surface::show(content, s, w);
    });
    let Some(window) = made_for(s, o, w, made) else {
        w.hosted.set(false);
        refresh(s);
        return s.order_window(WindowOrder::Close { window: w.key });
    };
    add_mark(s, &window);
    let (session, weak) = (Rc::downgrade(s), Rc::downgrade(w));
    // On the screen, the window has the size the shell's own compositor gave it.
    window.on(SigId::changed(base::BACKING), |window, _| {
        if let Some(content) = window.get_named("content").and_then(|c| c.as_object()) {
            surface::ask_for_size(&content)
        }
    });
    // Closed from outside, as by the screen going away: the worker is told its window is gone.
    window.on(SigId::changed(base::VISIBLE), move |window, _| {
        if let (Some(s), Some(w)) = (session.upgrade(), weak.upgrade())
            && !window.flag(base::VISIBLE)
            && w.host.borrow().is(window)
        {
            s.order_window(WindowOrder::Close { window: w.key });
            drop(&s, &w);
        }
    });
}

/// Takes note of the window that was made. `None`, after logging why, if it couldn't be.
fn made_for(s: &Session, o: &Obj, w: &Window, made: Result<Obj, String>) -> Option<Obj> {
    match made {
        Ok(window) if s.has_ended() => {
            window.destroy_later();
            None
        }
        Ok(window) => {
            w.host.replace(window.downgrade());
            Some(window)
        }
        Err(why) => {
            log(o.engine(), SHELL, Level::Warning, &format!("Could not open a window for a worker: {why}"));
            None
        }
    }
}

/// Takes the shell's window for one of the worker's away.
pub(super) fn drop(s: &Session, w: &Window) {
    if !w.hosted.replace(false) {
        return;
    }
    let window = w.host.take().upgrade();
    refresh(s);
    if let Some(window) = window {
        window.destroy_later()
    }
}

fn bounds(o: &Obj, w: &Window) -> [(Slot, Value); 2] {
    let screen = screen_size(o, None);
    let (min, max) = (w.minimum.get(), w.maximum.get());
    let bound = |n: i32| f64::from(if n <= 0 { limits::BUFFER_AXIS } else { n });
    let min = (min.0.clamp(0, screen.0.max(0)), min.1.clamp(0, screen.1.max(0)));
    [
        (host::floating::MIN, Value::IntSize(dux_scene::Size::new(min.0.into(), min.1.into()))),
        (host::floating::MAX, Value::IntSize(dux_scene::Size::new(bound(max.0), bound(max.1)))),
    ]
}
/// The worker set other bounds for the size of a window.
pub(super) fn bound(s: &Session, w: &Window) {
    if let (Some(o), Some(window)) = (s.owner(), w.host().filter(|_| w.kind == Kind::Toplevel)) {
        window.set_together(&bounds(&o, w))
    }
}

/// Which of the worker's windows stand among the user's own is known when they first show.
pub(super) fn floating_mapped(s: &Rc<Session>, o: &Obj, w: &Rc<Window>) {
    if !w.mapped.get() {
        drop(s, w);
        return w.dismissed.set(false);
    }
    if !w.floating.get() || w.hosted.get() || w.dismissed.get() {
        return;
    }
    let refuse = || {
        w.dismissed.set(true);
        s.order_window(WindowOrder::Close { window: w.key });
    };
    if !has_room(s) {
        return refuse();
    }
    // No larger than a screen, or the mark at its top could be off it.
    let (screen, size) = (screen_size(o, None), w.surface.shown.get().size);
    w.hosted.set(true);
    let made = make(o, FLOATING, |window, content| {
        window.set(host::floating::TITLE, w.title.borrow().clone());
        window.set(base::IMPLICIT_WIDTH, size.0.min(screen.0).max(1));
        window.set(base::IMPLICIT_HEIGHT, size.1.min(screen.1).max(1));
        window.set_together(&bounds(o, w));
        surface::show(content, s, w);
    });
    let Some(window) = made_for(s, o, w, made) else {
        w.hosted.set(false);
        return refuse();
    };
    add_mark(s, &window);
    refresh_marks(s);
    let (session, weak) = (Rc::downgrade(s), Rc::downgrade(w));
    // Closed by the user: the worker is asked to close its own, and this one is gone either way.
    window.on(SigId::changed(base::VISIBLE), move |window, _| {
        if let (Some(s), Some(w)) = (session.upgrade(), weak.upgrade())
            && !window.flag(base::VISIBLE)
            && w.host.borrow().is(window)
        {
            w.dismissed.set(true);
            s.order_window(WindowOrder::Close { window: w.key });
            drop(&s, &w);
        }
    });
}

/// Of all the worker does, what reaches the mark on one of its windows.
fn mark_properties(s: &Session, window: &Obj) -> [(&'static str, Value); 3] {
    let windows = hosted(s);
    // Any of the worker's windows can show what the user types into another of them. A floating one gets the keyboard like
    // the windows it stands among.
    let asks = |w: &Rc<Window>| w.layer.borrow().as_ref().is_none_or(|l| l.keyboard != 0);
    let keyboard = windows.iter().any(asks);
    let at_bottom = if window.is_class(&host::POPUP) {
        // The compositor may keep a popup clear of panels, and one this high does not fit there.
        let screen = window.obj(base::SCREEN).map(|s| s.string(crate::screen::NAME));
        let height = screen_size(window, screen.as_deref()).1;
        window.num(base::HEIGHT) > f64::from(height - height / PANEL_SHARE)
    } else {
        windows.iter().any(|w| w.host.borrow().is(window) && w.at_bottom.get())
    };
    [("keyboard", keyboard.into()), ("atBottom", at_bottom.into()), ("window", window.clone().into())]
}

pub(super) fn refresh_marks(s: &Session) {
    s.marks.borrow_mut().retain(|m| m.upgrade().is_some());
    let marks = s.marks.borrow().clone();
    for mark in marks.iter().filter_map(there) {
        let Some(window) = mark.parent() else { continue };
        for (name, value) in mark_properties(s, &window) {
            if let Some(slot) = mark.ty().slot(Atom::new(name)) {
                mark.set(slot, value)
            }
        }
        if s.has_ended() {
            return;
        }
    }
}

/// Puts the shell's own mark on its window for one of the worker's.
pub(super) fn add_mark(s: &Session, window: &Obj) {
    let Some(mark) = s.mark.as_ref().and_then(there).filter(|_| s.may_have_layers) else { return };
    let make = || -> Result<Obj, String> {
        let mut making = dux_engine::builtin::begin(&mark, Some(window), None).map_err(|e| e.to_string())?;
        let root = making.root().clone();
        if !item::is_item(&root) {
            return Err("it is not an Item".into());
        }
        item::set_parent_item(&root, window.obj(base::CONTENT).as_ref());
        // Before the instance is complete, for one that requires them.
        for (name, value) in mark_properties(s, window) {
            if let Some(slot) = root.ty().slot(Atom::new(name)) {
                making.init(slot, value).map_err(|e| e.to_string())?;
            }
        }
        making.finish().map_err(|e| e.to_string())
    };
    match make() {
        Ok(mark) => {
            // Over the worker's surface, whatever the component says of it.
            mark.set(i::Z, 1_000_000);
            s.marks.borrow_mut().push(mark.downgrade());
        }
        Err(why) => {
            let text = format!("Could not put the mark on a worker's window: {why}");
            log(window.engine(), SHELL, Level::Warning, &text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (i32, i32) = (1000, 800);

    fn layer(size: (i32, i32), anchor: u32, exclusive_zone: i32, margins: [i32; 4]) -> Layer {
        let (screen, namespace) = (None, String::new());
        Layer { screen, namespace, size, anchor, exclusive_zone, margins, keyboard: 1, layer: 2 }
    }
    fn placed(layers: &[Layer]) -> Vec<Placed> {
        place(layers.iter().map(|l| (l.clone(), SCREEN)).collect(), false)
    }

    #[test]
    fn a_worker_cannot_push_the_top_of_a_window_off_the_screen() {
        let far = i32::MAX;
        let all = placed(&[
            layer((far, far), TOP, 0, [-50, 0, 0, 0]),
            layer((100, 100), TOP | LEFT, 0, [far, 0, 0, i32::MIN]),
            layer((100, 100), BOTTOM, 0, [0, 0, far, 0]),
            // A margin counts on no side that the window isn't held to.
            layer((100, 100), 0, 0, [far, far, far, far]),
        ]);
        let shown: Vec<_> = all.iter().map(|p| (p.layer.size, p.layer.margins)).collect();
        assert_eq!(shown[0], (SCREEN, [0; 4]));
        assert_eq!(shown[1], ((100, 100), [700, 0, 0, 0]));
        assert_eq!(shown[2], ((100, 100), [0, 0, 700, 0]));
        assert_eq!(shown[3], ((100, 100), [0; 4]));
    }

    #[test]
    fn its_windows_together_keep_a_quarter_of_the_screen_free_at_most() {
        let all = placed(&[
            layer((0, 50), TOP | LEFT | RIGHT, 150, [0; 4]),
            layer((0, 50), BOTTOM | LEFT | RIGHT, i32::MAX, [0, 0, 20, 0]),
            layer((50, 50), TOP | LEFT, 500, [0; 4]),
            layer((0, 50), TOP | LEFT | RIGHT, 1, [0; 4]),
        ]);
        let zones: Vec<_> = all.iter().map(|p| p.layer.exclusive_zone).collect();
        // 200 in all, with the margin next to it. A corner has none.
        assert_eq!(zones, [150, 30, 0, 0]);
        // Of the room that the others leave, a margin can only use what is left.
        let all = placed(&[
            layer((0, 50), TOP | LEFT | RIGHT, 200, [0; 4]),
            layer((100, 500), BOTTOM, 0, [0, 0, i32::MAX, 0]),
        ]);
        assert_eq!(all[1].layer.margins, [0, 0, 100, 0]);
    }

    #[test]
    fn a_high_window_that_hangs_from_the_bottom_is_marked_there_too() {
        let marked = |size, anchor, zone, margins| placed(&[layer(size, anchor, zone, margins)])[0].at_bottom;
        assert!(marked((100, 700), BOTTOM, 0, [0; 4]));
        assert!(marked((100, 300), BOTTOM, 0, [0, 0, 400, 0]));
        assert!(!marked((100, 500), BOTTOM, 0, [0; 4]));
        assert!(!marked((100, 800), TOP, 0, [0; 4]));
        assert!(!marked((100, 800), BOTTOM, -1, [0; 4]), "nothing moves it");
    }
}
