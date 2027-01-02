// Ported from dux-qt-runtime (LGPL-3.0-only).
//! `SandboxSurface`: draws one window of a worker and passes the input it gets on to it.
//!
//! It shows a window found by its name, or one that it was handed: a popup, a window for a screen, or one of the worker's
//! among the user's.
use super::session::{Kind, Session, WeakSession, Window};
use super::types::surface as own;
use super::*;
use dux_quick::item::{self, Change, Visual, item as i};
use dux_quick::pointer::{Hover, Pointer, Wheel};
use dux_quick::scene::{self, Input, SceneChange, WeakScene};
use dux_sandbox::window::WindowOrder;
use dux_scene::{
    Cmd, Color, CursorShape, DisplayList, ImageCmd, KeyEvent, Point, Rect, Sampling, ScrollPhase, Size, TextureSource,
};

/// What the item shows.
#[derive(Clone)]
struct Bound {
    session: WeakSession,
    window: Rc<Window>,
}

#[derive(Default)]
pub struct Item {
    bound: RefCell<Option<Bound>>,
    /// It was handed the window, and looks for none by its name.
    is_handed: Cell<bool>,
    /// The largest it may say that a popup is.
    most: Cell<Option<(i32, i32)>>,
    sandbox: RefCell<WeakObj>,
    scene: RefCell<Option<(WeakScene, u64)>>,
    /// The buttons that were pressed here, by their Qt numbers.
    pressed: Cell<u32>,
    /// What this item gave the window, and no other item that shows it: only that is taken back.
    gave_pointer: Cell<bool>,
    gave_keyboard: Cell<bool>,
    /// How far the picture is drawn from the item's own place, to land on whole pixels.
    offset: Cell<Point>,
    /// It was drawn since it was last asked to be.
    is_drawn: Cell<bool>,
}

fn state(o: &Obj) -> Option<&Item> {
    o.state::<Item>()
}
fn bound(o: &Obj) -> Option<(Rc<Session>, Rc<Window>)> {
    let bound = state(o)?.bound.borrow().clone()?;
    Some((bound.session.upgrade().filter(|s| !s.has_ended())?, bound.window))
}

impl Native for Item {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &Picture);
        // The worker's window is drawn at the size the worker gave it, which is not the item's to say. What of it falls
        // outside of the item is not drawn.
        o.set_quiet(i::CLIP, true);
        scene::set_input(o, &Forward);
        scene::set_buttons(o, 31);
        scene::set_hovers(o, true);
        o.set_quiet(own::SIZE, Value::IntSize(Size::default()));
        item::watch(o, |o, change| match change {
            Change::Geometry(old) => {
                let new = item::geometry(o);
                let follows = o.flag(own::FILL) || bound(o).is_some_and(|(_, w)| w.kind == Kind::Layer);
                if follows && (new.w, new.h) != (old.w, old.h) {
                    ask_for_size(o)
                }
            }
            Change::Scene => scene_changed(o),
            Change::Visible => showing_changed(o),
            _ => {}
        });
        scene_changed(o);
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            own::SANDBOX => {
                if let Some(old) = self.sandbox.take().upgrade() {
                    system::forget_viewer(&old, o);
                }
                if let Some(sandbox) = o.obj(slot) {
                    self.sandbox.replace(sandbox.downgrade());
                    system::add_viewer(&sandbox, o);
                }
                rebind(o)
            }
            own::NAME => rebind(o),
            own::FILL => ask_for_size(o),
            _ => {}
        }
    }
    fn leaving(&self, o: &Obj) {
        bind(o, None);
        if let Some(sandbox) = self.sandbox.take().upgrade() {
            system::forget_viewer(&sandbox, o);
        }
        if let Some((scene, id)) = self.scene.take()
            && let Some(scene) = scene.upgrade()
        {
            scene.unwatch(id);
        }
    }
}

/// Looks for the window with the item's name again.
pub(super) fn rebind(o: &Obj) {
    let Some(item) = state(o).filter(|i| !i.is_handed.get()) else { return };
    let sandbox = item.sandbox.borrow().upgrade();
    let session = sandbox.and_then(|s| system::session(&s));
    let window = session.and_then(|s| Some((s.named(&o.string(own::NAME))?, s)));
    bind(o, window.map(|(w, s)| (s, w)));
}
/// Shows this window of the worker's, whatever its name.
pub(super) fn show(o: &Obj, s: &Rc<Session>, w: &Rc<Window>) {
    if let Some(item) = state(o) {
        item.is_handed.set(true);
        bind(o, Some((s.clone(), w.clone())));
    }
}
/// The same for a popup, which is no larger than `most`.
pub(super) fn show_popup(o: &Obj, s: &Rc<Session>, w: &Rc<Window>, most: (i32, i32)) {
    if let Some(item) = state(o) {
        item.most.set(Some(most));
        show(o, s, w)
    }
}
pub(super) fn shows(o: &Obj, w: &Window) -> bool {
    bound(o).is_some_and(|(_, shown)| shown.key == w.key)
}
/// The window is gone.
pub(super) fn unbind(o: &Obj, w: &Window) {
    if shows(o, w) {
        bind(o, None)
    }
}

/// The popups of a window that open on this item.
fn hosted_popups(o: &Obj, s: &Session, w: &Window) -> Vec<Rc<Window>> {
    // One that goes together with the item is still its own.
    let host = |popup: &Rc<Window>| popup.host.borrow().upgrade();
    let is_here = |popup: &Rc<Window>| host(popup).is_some_and(|host| host.parent().as_ref() == Some(o));
    s.popups(w.key).into_iter().filter(is_here).collect()
}

pub(super) fn bind(o: &Obj, to: Option<(Rc<Session>, Rc<Window>)>) {
    let Some(item) = state(o) else { return };
    let before = item.bound.borrow().clone();
    if before.as_ref().map(|b| b.window.key) == to.as_ref().map(|(_, w)| w.key) {
        return;
    }
    let mut left = None;
    if let Some(Bound { session, window }) = before {
        window.surface.viewers.borrow_mut().retain(|v| !v.is(o));
        if let Some(s) = session.upgrade().filter(|s| !s.has_ended()) {
            window.surface.viewers().iter().for_each(take_scale);
            take_pointer_back(o);
            leave_keyboard(o);
            s.release_size(&window, o);
            // The popups that go with the window go with the item that shows it. Not at once: this can be the answer to a
            // click on something of the shell's in one of them.
            let popups = hosted_popups(o, &s, &window);
            for popup in &popups {
                if let Some(host) = popup.host.take().upgrade() {
                    // The press that one answers was on this item.
                    if host.flag(crate::window::popup::GRAB) {
                        s.dismiss(popup)
                    }
                    popup.surface.viewers().iter().for_each(|v| unbind(v, popup));
                    host.destroy_later();
                }
            }
            left = Some((s, popups));
        }
        item.pressed.set(0);
        item.gave_pointer.set(false);
        item.gave_keyboard.set(false);
        scene::set_cursor(o, None);
    }
    item.bound.take();
    match to.filter(|_| !o.is_ending()) {
        Some((s, w)) => bind_to(o, item, s, w),
        None => {
            if let Some(scene) = scene::of(o) {
                scene.forget_frames(o)
            }
            content_changed(o)
        }
    }
    // Another item can show them. Last, as what the shell draws on them can change what this one shows.
    if let Some((s, popups)) = left {
        popups.iter().for_each(|popup| popups::added(&s, popup))
    }
}
fn bind_to(o: &Obj, item: &Item, s: Rc<Session>, w: Rc<Window>) {
    item.bound.replace(Some(Bound { session: Rc::downgrade(&s), window: w.clone() }));
    w.surface.viewers.borrow_mut().push(o.downgrade());
    follow_frames(o);
    popups::open_all(o, &s, &w);
    take_scale(o);
    ask_for_size(o);
    // First whether the new window has contents.
    content_changed(o);
    focus_again(o);
}

/// What the worker drew in the window, if it is to be seen.
fn picture(o: &Obj) -> Option<session::Shown> {
    bound(o).filter(|(_, w)| w.mapped.get()).map(|(_, w)| w.surface.shown.get()).filter(|s| s.has_picture)
}
/// The window has another picture or size, came or went.
pub(super) fn content_changed(o: &Obj) {
    let Some(item) = state(o).filter(|_| !o.is_ending()) else { return };
    let mut size = picture(o).map_or((0, 0), |s| s.size);
    // The shell's window for a popup is as large as this says, which is no more than a popup may ask for and the screen
    // holds, whatever it then drew.
    if let Some(most) = item.most.get() {
        size = (size.0.min(most.0), size.1.min(most.1));
    }
    item::update(o);
    let new = Value::IntSize(Size::new(size.0.into(), size.1.into()));
    if !o.get(own::SIZE).same(&new) {
        o.set_quiet(own::SIZE, new);
        item::set_implicit_size(o, size.0.into(), size.1.into());
        o.announce(own::SIZE);
    }
    if !o.is_ending() {
        // Who heard of the size may have stopped the worker.
        let was_mapped = o.flag(own::MAPPED);
        o.set(own::MAPPED, picture(o).is_some());
        // The mouse is over it from now on, or over what is below.
        if o.flag(own::MAPPED) != was_mapped
            && let Some(scene) = scene::of(o)
        {
            scene.look_again()
        }
        match o.flag(own::MAPPED) {
            _ if o.is_ending() => {}
            true if !was_mapped => focus_again(o),
            // The item keeps its focus, and the mouse may still be over it.
            false if was_mapped => {
                take_pointer_back(o);
                leave_keyboard(o)
            }
            _ => {}
        }
    }
}

pub(super) fn is_showing(o: &Obj) -> bool {
    let is_shown = scene::of(o).is_some_and(|s| s.is_visible()) && o.flag(i::VISIBLE);
    is_shown && bound(o).is_none_or(|(s, w)| w.kind != Kind::Layer || !s.hidden.get())
}
/// The item shows now, or doesn't any more. The size and the popups of its window may have waited for that.
pub(super) fn showing_changed(o: &Obj) {
    let Some((s, w)) = bound(o) else { return };
    tell_screen(&s, &w);
    if !is_showing(o) {
        // The scene of a window that goes keeps its focus and who has the mouse, and so the item isn't told.
        take_pointer_back(o);
        leave_keyboard(o);
        // The shell's window for one only goes with the window the item is in.
        hosted_popups(o, &s, &w).iter().for_each(|popup| s.dismiss(popup));
        // Who heard of that may have shown it again.
        if !is_showing(o) {
            s.pass_size_on(&w, o)
        }
        return;
    }
    focus_again(o);
    if w.kind == Kind::Toplevel {
        ask_for_size(o)
    }
    popups::open_all(o, &s, &w)
}
/// It is seen, and its window is to be as large as it is.
pub(super) fn fills(o: &Obj) -> bool {
    let (width, height) = own_size(o);
    o.flag(own::FILL) && is_showing(o) && width > 0 && height > 0
}
/// Another item shows the window where it can be seen.
pub(super) fn is_seen_besides(w: &Window, o: &Obj) -> bool {
    w.surface.viewers().iter().any(|other| other != o && is_showing(other))
}
/// What the item shows of its window.
pub(super) fn shown_size(o: &Obj) -> (i32, i32) {
    let size = bound(o).map_or((0, 0), |(_, w)| w.surface.shown.get().size);
    let item = own_size(o);
    if item.0 <= 0 || item.1 <= 0 { size } else { (size.0.min(item.0), size.1.min(item.1)) }
}
fn own_size(o: &Obj) -> (i32, i32) {
    (o.num(i::WIDTH).round() as i32, o.num(i::HEIGHT).round() as i32)
}

/// Tells the worker the size that the item has, if that decides.
pub(super) fn ask_for_size(o: &Obj) {
    let Some((s, w)) = bound(o) else { return };
    let size = own_size(o);
    match w.kind {
        // As large as the shell's window for it, once that has the size the shell's own compositor gave it.
        Kind::Layer => {
            if w.host().is_some_and(|h| crate::window::is_mapped(&h)) && size.0 > 0 && size.1 > 0 {
                s.order_window(WindowOrder::LayerSize { window: w.key, size });
            }
        }
        // While nobody sees it, it isn't drawn for every size on the way to the one it shows with.
        Kind::Toplevel if o.flag(own::FILL) && !fills(o) && (s.has_size(&w) || is_seen_besides(&w, o)) => {
            s.pass_size_on(&w, o);
            if is_showing(o) {
                s.take_size_from_hidden(&w)
            }
        }
        Kind::Toplevel if o.flag(own::FILL) => s.set_size(&w, o, size),
        Kind::Toplevel => {
            s.release_size(&w, o);
            if is_showing(o) {
                s.take_size_from_hidden(&w)
            }
        }
        Kind::Popup(_) => {}
    }
}

fn scene_changed(o: &Obj) {
    let Some(item) = state(o) else { return };
    if let Some((scene, id)) = item.scene.take()
        && let Some(scene) = scene.upgrade()
    {
        scene.unwatch(id);
        // The shell's window for a popup stays on the one it opened on.
        if let Some((s, w)) = bound(o) {
            hosted_popups(o, &s, &w).iter().for_each(|popup| s.dismiss(popup))
        }
    }
    if let Some(scene) = scene::of(o) {
        let weak = o.downgrade();
        let id = scene.watch(move |_, change| {
            let Some(o) = there(&weak) else { return };
            match change {
                SceneChange::Visibility => showing_changed(&o),
                SceneChange::Scale | SceneChange::Screen => take_scale(&o),
                SceneChange::Shown => ask_for_size(&o),
                SceneChange::Active => focus_again(&o),
                _ => {}
            }
        });
        item.scene.replace(Some((scene.downgrade(), id)));
    }
    follow_frames(o);
    take_scale(o);
    // A panel's contents can come into it after it is on the screen.
    ask_for_size(o);
    showing_changed(o);
}
fn take_scale(o: &Obj) {
    if let Some((s, w)) = bound(o) {
        tell_screen(&s, &w)
    }
}
/// The worker hears of one screen: of those that show the window, or will if none does now, the one with the largest
/// scale. So it is sharp on all.
fn tell_screen(s: &Session, w: &Window) {
    let of = |viewer: Obj| {
        let scene = scene::of(&viewer)?;
        Some((is_showing(&viewer), scene.scale(), session::screen_name(&viewer, scene.screen())))
    };
    let place = |a: &(bool, f64, _), b: &(bool, f64, _)| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1));
    let Some((_, scale, screen)) = w.surface.viewers().into_iter().filter_map(of).max_by(place) else { return };
    let told = Some((scale, screen));
    if *w.surface.place.borrow() == told {
        return;
    }
    w.surface.place.replace(told.clone());
    let Some((scale, screen)) = told else { return };
    s.order_window(WindowOrder::Entered { surface: w.surface.key, screen });
    s.order_window(WindowOrder::Scale { surface: w.surface.key, scale });
}

/// Nothing says when something around the item moved it, as scrolling does. A frame that drew it between two pixels is
/// followed by one that doesn't, and by no more if that one leaves the item out.
fn follow_frames(o: &Obj) {
    if let Some(scene) = scene::of(o).filter(|_| bound(o).is_some()) {
        scene.after_frames(o, |o| {
            let Some(item) = state(o).filter(|_| o.flag(own::MAPPED)) else { return };
            let (now, drawn) = (to_grid(o), item.offset.get());
            let is_off = (now.x - drawn.x).abs() > 0.01 || (now.y - drawn.y).abs() > 0.01;
            if is_off && item.is_drawn.replace(false) {
                item::update(o)
            }
        });
    }
}
/// A layout can put the item between two pixels, where every pixel of the worker's would be a mix of two. This is how far
/// it is from there to the grid that the picture was drawn for.
fn to_grid(o: &Obj) -> Point {
    let scale = scene::of(o).map_or(1., |s| s.scale());
    let origin = item::to_scene(o).map(Point::default());
    let off = |n: f64| ((n * scale).round() - n * scale) / scale;
    Point::new(off(origin.x), off(origin.y))
}

struct Picture;
impl Visual for Picture {
    fn paint(&self, o: &Obj, to: &mut DisplayList) {
        let (Some(item), Some((_, w))) = (state(o), bound(o)) else { return };
        let shown = w.surface.shown.get();
        let Some(texture) = w.surface.texture().filter(|_| o.flag(own::MAPPED) && shown.has_picture) else { return };
        let offset = to_grid(o);
        item.offset.set(offset);
        item.is_drawn.set(true);
        let [sx, sy, sw, sh] = shown.source;
        to.cmds.push(Cmd::from(ImageCmd {
            source: TextureSource::External(texture),
            src: Rect { x: sx, y: sy, w: sw, h: sh },
            dst: Rect { x: offset.x, y: offset.y, w: shown.size.0.into(), h: shown.size.1.into() },
            radii: [0.; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        }));
    }
    fn contains(&self, o: &Obj, at: Point) -> bool {
        if !item::local_rect(o).reaches(at) {
            return false;
        }
        let Some((_, w)) = bound(o) else { return true };
        let (x, y) = (at.x.floor() as i64, at.y.floor() as i64);
        let within =
            |start: i32, length: i32, n: i64| (i64::from(start)..i64::from(start) + i64::from(length)).contains(&n);
        let input = w.surface.input.borrow();
        input.as_ref().is_none_or(|areas| areas.iter().any(|a| within(a.x, a.width, x) && within(a.y, a.height, y)))
    }
}

/// The pointer's shape over the window, in the numbers of `wp_cursor_shape`, or 0 for none to be seen.
pub(super) fn set_cursor(o: &Obj, shape: u32) {
    // By Qt's numbers.
    const SHAPES: [u32; 37] = [
        10, 0, 0, 15, 13, 16, 3, 2, 2, 4, 4, 21, 19, 9, 14, 14, 17, 18, 6, 5, 7, 8, 5, 8, 7, 6, 6, 5, 7, 8, 12, 11, 9,
        0, 0, 19, 9,
    ];
    let shape = SHAPES.get(shape as usize).copied().unwrap_or_default();
    scene::set_cursor(o, (shape != 0).then_some(CursorShape(shape)));
}

fn enter_pointer(o: &Obj, s: &Session, w: &Window, at: Point) {
    // Whoever heard of the mouse first may have hidden it.
    if !is_showing(o) || picture(o).is_none() {
        return;
    }
    if let Some(item) = state(o) {
        item.gave_pointer.set(true);
    }
    w.last_used.replace(o.downgrade());
    s.point(w.surface.key, (at.x, at.y));
}
fn leave_pointer(o: &Obj) {
    if let (Some(item), Some((s, w))) = (state(o), bound(o))
        && item.gave_pointer.replace(false)
    {
        s.leave(w.surface.key)
    }
}
/// A button that is down keeps the pointer in the window wherever it goes, and a finger that is gone never does.
fn leave_unless_over(o: &Obj, mouse: Option<Point>) {
    let is_over = mouse.is_some_and(|at| item::contains(o, at));
    if !is_over && state(o).is_some_and(|item| item.pressed.get() == 0) {
        leave_pointer(o)
    }
}
/// Qt's buttons by their numbers in Linux's `input-event-codes.h`.
const BUTTONS: [(u32, u32); 5] = [(1, 0x110), (2, 0x111), (4, 0x112), (8, 0x113), (16, 0x114)];
fn button(o: &Obj, button: u32, is_pressed: bool) {
    let (Some(item), Some((s, w))) = (state(o), bound(o)) else { return };
    let Some((_, code)) = BUTTONS.into_iter().find(|(qt, _)| *qt == button) else { return };
    let before = item.pressed.get();
    if is_pressed {
        item.pressed.set(before | button)
    } else if before & button == 0 {
        return;
    } else {
        item.pressed.set(before & !button)
    }
    s.button(o.engine(), w.surface.key, code, is_pressed);
}
/// Without a release: one over the window would be a click, which the user didn't make. A window that the pointer leaves
/// takes what was down as canceled.
fn take_pointer_back(o: &Obj) {
    if let Some(item) = state(o) {
        item.pressed.set(0);
    }
    leave_pointer(o)
}

/// Gives the window the keyboard if the item has it.
fn take_focus(o: &Obj) {
    let (Some(item), Some((s, w))) = (state(o), bound(o)) else { return };
    // `mapped` can still be about the window before, for a handler that hears of the new size.
    if !o.flag(i::ACTIVE_FOCUS) || !is_showing(o) || picture(o).is_none() {
        return leave_keyboard(o);
    }
    item.gave_keyboard.set(true);
    w.last_used.replace(o.downgrade());
    s.focus(o.engine(), w.surface.key);
    if w.kind == Kind::Toplevel {
        s.order_window(WindowOrder::Activated { window: w.key, activated: true });
    }
}
/// The item can have had the focus all along, while its window was away.
fn focus_again(o: &Obj) {
    let (Some(item), Some((s, _))) = (state(o), bound(o)) else { return };
    // A popup gives it back when it goes.
    let is_popup = |w: &Rc<Window>| matches!(w.kind, Kind::Popup(_)) && Some(w.surface.key) == s.focused();
    if scene::of(o).is_some_and(|s| s.is_active()) && !item.gave_keyboard.get() && !s.windows().iter().any(is_popup) {
        take_focus(o)
    }
}
fn leave_keyboard(o: &Obj) {
    let (Some(item), Some((s, w))) = (state(o), bound(o)) else { return };
    if item.gave_keyboard.replace(false) {
        s.unfocus(o.engine(), w.surface.key);
        if w.kind == Kind::Toplevel {
            s.order_window(WindowOrder::Activated { window: w.key, activated: false });
        }
        // While a popup has the keyboard the item below still counts as having it, so nothing else says it is back.
        if let Kind::Popup(parent) = w.kind
            && let Some(parent) = s.window(parent)
        {
            parent.surface.viewers().iter().for_each(take_focus)
        }
    }
}

struct Forward;
impl Input for Forward {
    fn hover_at(&self, o: &Obj, _: Point) -> bool {
        o.flag(own::MAPPED)
    }
    fn hover(&self, o: &Obj, e: &Pointer, how: Hover) {
        let (Some(item), Some((s, w))) = (state(o), bound(o)) else { return };
        match how {
            Hover::Enter | Hover::Move => enter_pointer(o, &s, &w, e.at(o)),
            Hover::Leave if item.pressed.get() == 0 => leave_pointer(o),
            Hover::Leave => {}
        }
    }
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        let Some((_, pressed)) = bound(o).filter(|_| o.flag(own::MAPPED)) else { return false };
        if o.flag(own::FOCUS) {
            dux_quick::focus::force(o, 0);
        }
        // A handler of that can have ended the worker, hidden the item, or given it another window.
        let is_same = |w: &Window| w.key == pressed.key && picture(o).is_some();
        if let Some((s, w)) = bound(o).filter(|(_, w)| !o.is_ending() && is_showing(o) && is_same(w)) {
            enter_pointer(o, &s, &w, e.at(o));
            button(o, e.button, true);
        }
        true
    }
    fn double_press(&self, _: &Obj, _: &Pointer) -> bool {
        true
    }
    fn moved(&self, o: &Obj, e: &Pointer) {
        // None is down in a window that was hidden since, or is another one by now.
        if let Some((s, w)) = bound(o).filter(|_| state(o).is_some_and(|item| item.pressed.get() != 0)) {
            enter_pointer(o, &s, &w, e.at(o))
        }
    }
    fn released(&self, o: &Obj, e: &Pointer) {
        let (Some(item), Some((s, w))) = (state(o), bound(o)) else { return };
        let at = e.at(o);
        if item.gave_pointer.get() {
            s.point(w.surface.key, (at.x, at.y));
        }
        button(o, e.button, false);
        leave_unless_over(o, (!e.is_touch()).then_some(at))
    }
    fn canceled_point(&self, o: &Obj, id: u64) {
        if state(o).is_some_and(|item| item.pressed.get() != 0) {
            return take_pointer_back(o);
        }
        // Whoever took the mouse can have seen it leave first.
        let mouse = scene::of(o).filter(|_| id == 0).and_then(|s| s.pointer());
        leave_unless_over(o, mouse.map(|at| dux_quick::pointer::to_local(o, at)))
    }
    fn wheel(&self, o: &Obj, e: &Wheel) -> bool {
        let Some((s, w)) = bound(o).filter(|_| o.flag(own::MAPPED)) else { return false };
        enter_pointer(o, &s, &w, dux_quick::pointer::to_local(o, e.scene));
        let wheel = dux_sandbox::window::Wheel {
            angle: (e.angle.x, e.angle.y),
            // A wheel has them too, by how far it would scroll. Only fingers have a beginning and an end.
            pixels: e.pixels.filter(|_| e.phase != ScrollPhase::None).map(|p| (p.x, p.y)),
            ended: e.phase == ScrollPhase::End,
        };
        s.wheel(w.surface.key, wheel);
        true
    }
    fn key(&self, o: &Obj, e: &KeyEvent) -> bool {
        // An item that is hidden can keep the focus.
        let window = bound(o).filter(|_| o.flag(own::MAPPED) && is_showing(o));
        let (Some((s, w)), Some(code)) = (window, input::code(e)) else { return false };
        // The worker repeats held keys itself.
        if !e.repeat {
            s.key(o, w.surface.key, code, e)
        }
        true
    }
    fn focused(&self, o: &Obj, _: bool, _: u32) {
        take_focus(o)
    }
}
