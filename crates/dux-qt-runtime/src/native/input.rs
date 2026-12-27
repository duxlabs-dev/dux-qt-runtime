use dux_quick::{
    drag::{self, Content, DragMove},
    focus,
    pointer::{Hover, Phase, Pointer, Wheel},
    scene::{Input, Scene},
};
use dux_scene::{Button, CursorShape, ImeEvent, ImeState, KeyEvent, Modifiers, Point, Rect, ScrollPhase};
use rune::runtime::input::gesture::WheelStart;
use rune::runtime::{AppDriver, RuntimeCore};
use rune::{
    Cursor, DragOperation, DragOperations, GesturePhase, Ime, Key, Mods, PhysicalInput, PointerButton, TouchPhase,
    WheelEvent,
};

use super::*;

/// `Qt.ImhHiddenText`.
const HIDDEN_TEXT: u32 = 1;

fn mods(raw: Modifiers) -> Mods {
    let control = raw.contains(Modifiers::CONTROL);
    let meta = raw.contains(Modifiers::META);
    Mods {
        shift: raw.contains(Modifiers::SHIFT),
        cmd: control,
        ctrl: if cfg!(target_os = "macos") { meta } else { control },
        logo: if cfg!(target_os = "macos") { control } else { meta },
        alt: raw.contains(Modifiers::ALT),
    }
}

fn key(e: &KeyEvent) -> Option<rune::KeyEvent> {
    let mut mods = mods(e.modifiers);
    let key = match e.key {
        0x0100_0000 => Key::Escape,
        0x0100_0001 => Key::Tab,
        0x0100_0002 => {
            mods.shift = true;
            Key::Tab
        }
        0x0100_0003 => Key::Backspace,
        0x0100_0004 | 0x0100_0005 => Key::Enter,
        0x0100_0006 => Key::Insert,
        0x0100_0007 => Key::Delete,
        0x0100_0010 => Key::Home,
        0x0100_0011 => Key::End,
        0x0100_0012 => Key::Left,
        0x0100_0013 => Key::Up,
        0x0100_0014 => Key::Right,
        0x0100_0015 => Key::Down,
        0x0100_0016 => Key::PageUp,
        0x0100_0017 => Key::PageDown,
        0x0100_0030..=0x0100_0052 => Key::Function((e.key - 0x0100_002f) as u8),
        0x0100_0055 => Key::ContextMenu,
        0x41..=0x5a if mods.cmd => Key::Text(char::from(e.key as u8).to_ascii_lowercase().to_string()),
        _ if !e.text.is_empty() => Key::Text(e.text.clone()),
        _ => return None,
    };
    Some(rune::KeyEvent { key, mods })
}

fn button(raw: u32) -> PointerButton {
    match Button(raw) {
        Button::LEFT => PointerButton::Primary,
        Button::RIGHT => PointerButton::Secondary,
        Button::MIDDLE => PointerButton::Middle,
        Button::BACK => PointerButton::Back,
        Button::FORWARD => PointerButton::Forward,
        _ => PointerButton::Other(raw.trailing_zeros() as u16),
    }
}

fn hears(core: &RuntimeCore, x: f32, y: f32, button: PointerButton) -> bool {
    let hit = core.top_hit_id_at(x, y).and_then(|id| core.tree.slot_of_id(id));
    std::iter::successors(hit, |&i| core.tree.node(i).parent())
        .take_while(|&i| !core.subtree_exiting(i) && core.allowed(i))
        .filter(|&i| !core.node_disabled(i))
        .any(|i| {
            let h = &core.tree.node(i).handlers;
            let is_pressed = core.takes_button(i, button) && (h.on_press.is_some() || h.on_drag.is_some());
            is_pressed || button == PointerButton::Middle && h.on_middle_press.is_some()
        })
}

fn has_menu(rt: &RuntimeCore) -> bool {
    std::iter::successors(rt.focused_index(), |&i| rt.tree.node(i).parent())
        .any(|i| rt.tree.node(i).handlers.on_secondary_press.is_some())
}

/// Whether the view takes the press.
fn press(rt: &mut RuntimeCore, app: &mut dyn AppDriver, x: f32, y: f32, button: PointerButton) -> bool {
    match button {
        PointerButton::Primary => {
            rt.primary_target(x, y).is_some() && rt.dispatch_window_button(app, x, y, button, true)
        }
        PointerButton::Secondary => {
            rt.dispatch_window_button(app, x, y, button, true);
            let is_taken = rt.secondary_claim() == "app";
            if !is_taken {
                rt.secondary_abandon();
            }
            is_taken
        }
        _ => hears(rt, x, y, button) && rt.dispatch_window_button(app, x, y, button, true),
    }
}

fn cursor(cursor: Cursor) -> Option<CursorShape> {
    Some(CursorShape(match cursor {
        Cursor::Default => return None,
        Cursor::Pointer => 13,
        Cursor::Text => 4,
        Cursor::Grab => 17,
        Cursor::Grabbing => 18,
        Cursor::NotAllowed => 14,
        Cursor::Move | Cursor::AllScroll => 9,
        Cursor::ResizeColumn | Cursor::ResizeEw | Cursor::ResizeE | Cursor::ResizeW => 6,
        Cursor::ResizeRow | Cursor::ResizeNs | Cursor::ResizeN | Cursor::ResizeS => 5,
        Cursor::ResizeNwse => 8,
        Cursor::ResizeNesw => 7,
        Cursor::Crosshair => 2,
        Cursor::Help => 15,
        Cursor::Progress => 16,
        Cursor::Wait => 3,
        Cursor::Hidden => 10,
        Cursor::Copy => 19,
        _ => return None,
    }))
}

/// Of `Qt.DropActions`.
pub(super) const ACTIONS: [(u32, DragOperation); 3] =
    [(1, DragOperation::Copy), (2, DragOperation::Move), (4, DragOperation::Link)];

fn operations(actions: u32) -> DragOperations {
    let allowed = ACTIONS.into_iter().filter(|(action, _)| actions & action != 0);
    allowed.fold(DragOperations::NONE, |all, (_, operation)| all.with(operation))
}

fn begin_drag(rt: &mut RuntimeCore, content: &Content, at: (f32, f32), allowed: DragOperations) {
    let (at, mods) = (Some(at), Mods::default());
    if !content.has_files() {
        return rt.drag_text_with(at, mods, allowed);
    }
    let unknown = || vec![std::path::PathBuf::new()];
    rt.drag_files_and_text_with_selected(content.files().unwrap_or_else(unknown), at, mods, allowed, None);
}

/// What the view would do with what is dragged here.
fn operation(
    rt: &RuntimeCore,
    app: &dyn AppDriver,
    content: &Content,
    at: (f32, f32),
    allowed: DragOperations,
) -> Option<DragOperation> {
    let under = rt.drop_hit_chain(Some(at));
    let files = content.files();
    let is_unknown = content.has_files() && files.is_none();
    let files = files.unwrap_or_default();
    let takes = |&i: &usize| {
        rt.tree.node(i).handlers.drop.as_ref().is_some_and(|drop| {
            let takes_files = is_unknown || !drop.split(Some(app.states_ref()), &files).0.is_empty();
            drop.takes_drop() && takes_files || drop.takes_text_drop() && content.has_text()
        })
    };
    if under.iter().any(takes) {
        let asked = rt.drop_feedback().map(|feedback| feedback.resolved_operation(Mods::default()));
        return asked.unwrap_or_else(|| allowed.resolve(Mods::default()));
    }
    let is_field = content.has_text() && rt.input_text_drop_target_in_chain(&under).is_some();
    is_field.then_some(DragOperation::Copy)
}

impl<S: View> Mount<S> {
    fn drag(&self, o: &Obj, e: &DragMove) -> bool {
        let content = e.content();
        if !content.has_files() && !content.has_text() {
            return false;
        }
        let (p, allowed) = (e.at(o), operations(e.supported()));
        let at = (p.x as f32, p.y as f32);
        let taken = self.send(o, |rt, app| {
            match e.phase() {
                drag::Phase::Enter | drag::Phase::Drop => begin_drag(rt, &content, at, allowed),
                drag::Phase::Move => _ = rt.drag_files_to_with(Some(at), Mods::default(), allowed),
                drag::Phase::Leave => {}
            }
            let taken = operation(rt, app, &content, at, allowed);
            match (e.phase(), taken) {
                (drag::Phase::Drop, Some(_)) => {
                    let files = content.files().unwrap_or_default();
                    rt.drop_files_and_text_with(files, content.text(), Some(at), Mods::default(), allowed, taken);
                }
                (drag::Phase::Leave | drag::Phase::Drop, _) | (drag::Phase::Enter, None) => rt.drag_files_leave(),
                _ => {}
            }
            taken
        });
        self.schedule(o);
        let action = ACTIONS.into_iter().find(|(_, operation)| Some(*operation) == taken);
        e.take(action.map_or(0, |(action, _)| action));
        taken.is_some()
    }

    pub(super) fn read<T: Default>(&self, f: impl FnOnce(&RuntimeCore) -> T) -> T {
        self.tree.borrow().as_ref().map_or_else(T::default, |tree| f(tree.core()))
    }

    fn send<T: Default>(&self, o: &Obj, f: impl FnOnce(&mut RuntimeCore, &mut dyn AppDriver) -> T) -> T {
        Self::guard(o, || self.with_tree(o, |tree| tree.dispatch(f)).unwrap_or_default())
    }

    fn follow_tab_setting(&self, o: &Obj) {
        let all = focus::tab_to_all(o);
        self.send(o, |rt, _| rt.set_full_keyboard_access(all));
    }

    /// The focus that the view's own code asked for is the scene's too.
    pub(super) fn follow_focus(&self, o: &Obj, scene: &Scene) {
        let is_focused = || scene.focus_item().as_ref() == Some(o);
        if S::HOSTS || !self.read(RuntimeCore::has_focus) || is_focused() {
            return;
        }
        focus::force(o, focus::OTHER);
        if !is_focused() {
            self.rest_focus(o);
        }
    }

    fn rest_focus(&self, o: &Obj) {
        let resting = self.send(o, |rt, app| {
            let at = rt.focused_index()?;
            let resting = RestingFocus { path: rt.tree.node(at).path.to_string(), ring: rt.focus_ring_visible(at) };
            rt.set_focus(app, None, false);
            Some(resting)
        });
        self.resting_focus.set(resting);
    }

    pub(super) fn wake_button(&self, o: &Obj) {
        if !S::SNAPSHOT_BUTTON || self.dispatching.get() || self.tree.borrow().is_some() {
            return;
        }
        let Some(scene) = scene::of(o) else { return };
        Self::guard(o, || {
            self.create_tree(o);
            let rect = item::local_rect(o);
            let size = Size::new(rect.w.max(0.), rect.h.max(0.));
            self.step(o, clock::now(o.engine()), size, scene.scale());
            self.schedule(o);
        });
    }

    fn finger(&self, phase: Phase, accepted: bool) {
        if !S::SNAPSHOT_BUTTON {
            return;
        }
        let count = self.fingers.get();
        match phase {
            Phase::Press if accepted => self.fingers.set(count + 1),
            Phase::Release => self.fingers.set(count.saturating_sub(1)),
            _ => {}
        }
    }

    fn point(&self, o: &Obj, e: &Pointer, phase: Phase) -> bool {
        let p = e.at(o);
        let (x, y) = (p.x as f32, p.y as f32);
        let held = self.buttons.get();
        if phase == Phase::Release && held & e.button == 0 {
            return false;
        }
        self.wake_button(o);
        let mods = mods(Modifiers(e.modifiers));
        let (accepted, given) = self.send(o, |rt, app| {
            if rt.held_mods() != mods {
                rt.physical_input(PhysicalInput::Modifiers(mods));
            }
            let usual = rt.double_click_interval;
            if e.is_second || phase == Phase::Release {
                // Rune goes by when it hears of an event, which is late while the app is busy.
                rt.double_click_interval = f64::INFINITY;
            }
            let accepted = match phase {
                Phase::Press => press(rt, app, x, y, button(e.button)),
                Phase::Move => rt.observe_window_pointer(app, x, y),
                Phase::Release => rt.dispatch_window_button(app, x, y, button(e.button), false),
            };
            rt.double_click_interval = usual;
            (accepted, rt.take_drag_out())
        });
        match phase {
            Phase::Press if accepted => self.buttons.set(held | e.button),
            Phase::Release => self.buttons.set(held & !e.button),
            _ => {}
        }
        if let Some(start) = given {
            self.give_away(o, start);
        }
        if !accepted {
            if S::SNAPSHOT_BUTTON {
                self.schedule(o);
            }
            return false;
        }
        self.advance(o);
        if phase == Phase::Press && e.button == Button::LEFT.0 && self.read(RuntimeCore::has_focus) {
            focus::force(o, focus::BY_MOUSE);
        }
        scene::set_cursor(o, self.read(|rt| cursor(rt.cursor())));
        true
    }

    fn key(&self, o: &Obj, event: rune::KeyEvent, repeat: bool) -> bool {
        self.send(o, |rt, _| if repeat { rt.repeat_key(event) } else { rt.key(event) });
        self.advance(o);
        if let Some(scene) = scene::of(o) {
            scene.update_ime();
        }
        let (used, exit) = self.send(o, |rt, _| (rt.take_key_consumed(), rt.take_tab_exit()));
        used && exit.is_none()
    }
}

impl<S: View> Input for Draw<S> {
    fn hover_at(&self, o: &Obj, local: Point) -> bool {
        self.heeds_hover(o, local)
            || Mount::<S>::of(o).read(|rt| {
                let is_inside = |_, [l, t, r, b]: [f32; 4], _| {
                    (l..r).contains(&(local.x as f32)) && (t..b).contains(&(local.y as f32))
                };
                rt.top_help_at(local.x as f32, local.y as f32, is_inside).is_some()
            })
    }

    fn heeds_hover(&self, o: &Obj, local: Point) -> bool {
        S::SNAPSHOT_BUTTON
            || Mount::<S>::of(o).read(|rt| {
                let (x, y) = (local.x as f32, local.y as f32);
                rt.top_hover_hit(x, y).is_some() || rt.cursor_target(x, y).is_some()
            })
    }

    fn hover(&self, o: &Obj, e: &Pointer, how: Hover) {
        let mount = Mount::<S>::of(o);
        mount.hovering.set(how != Hover::Leave);
        if how == Hover::Leave {
            mount.send(o, |rt, _| rt.pointer_leave());
            scene::set_cursor(o, None);
            return mount.schedule(o);
        }
        mount.point(o, e, Phase::Move);
    }

    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        Mount::<S>::of(o).point(o, e, Phase::Press)
    }

    fn moved(&self, o: &Obj, e: &Pointer) {
        Mount::<S>::of(o).point(o, e, Phase::Move);
    }

    fn released(&self, o: &Obj, e: &Pointer) {
        Mount::<S>::of(o).point(o, e, Phase::Release);
    }

    fn canceled_point(&self, o: &Obj, id: u64) {
        let mount = Mount::<S>::of(o);
        match id {
            0 => mount.buttons.set(0),
            _ => mount.finger(Phase::Release, true),
        }
        mount.send(o, |rt, app| match id {
            0 => rt.cancel_pointer(),
            _ => rt.touch(app, id, TouchPhase::Cancelled, 0., 0., rt.clock),
        });
        if (id == 0 || !o.flag(item::item::VISIBLE) || !o.flag(item::item::ENABLED))
            && let Some(drag) = o.attached_if(&dux_quick::drag::DRAG)
        {
            drag.set(dux_quick::drag::drag::ACTIVE, false);
        }
        mount.schedule(o);
    }

    fn drag(&self, o: &Obj, e: &DragMove) -> bool {
        Mount::<S>::of(o).drag(o, e)
    }

    fn touch(&self, o: &Obj, e: &Pointer) -> bool {
        let mount = Mount::<S>::of(o);
        let p = e.at(o);
        let (x, y) = (p.x as f32, p.y as f32);
        mount.wake_button(o);
        let is_lent = mount.bars.is_lent();
        let (accepted, given) = mount.send(o, |rt, app| {
            let phase = match e.phase {
                Phase::Press if rt.primary_target(x, y).is_none() && (is_lent || rt.scroll_at(x, y).is_none()) => {
                    return (false, None);
                }
                Phase::Press => TouchPhase::Started,
                Phase::Move => TouchPhase::Moved,
                Phase::Release => TouchPhase::Ended,
            };
            let at = rt.map_window_point(app, x, y);
            let time = e.time_ms as f64 / 1000.;
            let pointer = rune::runtime::cx::PrimaryPointer::Touch;
            let accepted = rt.dispatch_mapped_touch(app, e.id, phase, at, time, pointer);
            (accepted, rt.take_drag_out())
        });
        if let Some(start) = given {
            mount.give_away(o, start);
        }
        mount.finger(e.phase, accepted);
        if !accepted && S::SNAPSHOT_BUTTON {
            mount.schedule(o);
        }
        if accepted {
            mount.bars.push();
            mount.advance(o);
            if mount.read(RuntimeCore::has_focus) {
                focus::force(o, focus::BY_MOUSE);
            }
        }
        accepted
    }

    fn wheel(&self, o: &Obj, e: &Wheel) -> bool {
        let Some(m) = item::to_scene(o).inverse() else { return false };
        let p = m.map(e.scene);
        let (x, y) = (p.x as f32, p.y as f32);
        let turned = Point::new(e.angle.x * S::NOTCH / 120., e.angle.y * S::NOTCH / 120.);
        let delta = e.pixels.filter(|_| e.is_gesture()).unwrap_or(turned);
        let (dx, dy) = (delta.x as f32, delta.y as f32);
        let mount = Mount::<S>::of(o);
        if mount.bars.is_lent() {
            return false;
        }
        mount.wake_button(o);
        if e.scrolled() && !mount.parts.is_empty() {
            return true;
        }
        let boundary = dx == 0. && dy == 0. && matches!(e.phase, ScrollPhase::Begin | ScrollPhase::End);
        let accepted = mount.send(o, |core, _| {
            if !boundary
                && !core.has_gesture_in_chain(x, y, |g| g.wheel.is_some())
                && core.wheel_target(x, y, dy, WheelStart::Unknown).is_none()
                && core.wheel_x_target(x, y, dx, dy, WheelStart::Unknown).is_none()
            {
                return false;
            }
            let mut wheel = WheelEvent::new(dx, dy).at(x, y);
            wheel.mods = mods(Modifiers(e.modifiers));
            wheel.phase = match e.phase {
                ScrollPhase::Begin => GesturePhase::Began,
                ScrollPhase::End => GesturePhase::Ended,
                _ => GesturePhase::Moved,
            };
            wheel.momentum = e.phase == ScrollPhase::Momentum;
            wheel.precise = e.is_gesture();
            wheel.notch = !wheel.precise;
            core.wheel_event_with_source(wheel, true, false);
            !boundary
        });
        if accepted {
            mount.bars.push();
            mount.schedule(o);
        }
        accepted
    }

    fn key(&self, o: &Obj, e: &KeyEvent) -> bool {
        let Some(event) = key(e) else { return false };
        let mount = Mount::<S>::of(o);
        if !e.pressed {
            return mount.send(o, |rt, app| rt.key_up(app, event));
        }
        let asks_menu = event.key == Key::ContextMenu || event.key == Key::Function(10) && event.mods.shift;
        if asks_menu && !mount.read(has_menu) {
            return false;
        }
        let tabs = event.key == Key::Tab && !event.mods.ctrl && !event.mods.alt && !event.mods.cmd;
        if !tabs {
            return mount.key(o, event, e.repeat);
        }
        if !mount.parts.is_empty() {
            return false;
        }
        mount.follow_tab_setting(o);
        if mount.key(o, event.clone(), e.repeat) {
            return true;
        }
        focus::next_in_chain(o, !event.mods.shift) == *o && mount.key(o, event, e.repeat)
    }

    fn takes_tab(&self, o: &Obj) -> bool {
        let mount = Mount::<S>::of(o);
        mount.follow_tab_setting(o);
        mount.read(|rt| !rt.tab_order().is_empty())
    }

    fn tab_order(&self, o: &Obj) -> Option<Vec<focus::TabEntry>> {
        let mount = Mount::<S>::of(o);
        mount.follow_tab_setting(o);
        let parts = &mount.parts;
        if parts.is_empty() {
            return None;
        }
        mount.return_to_focus(o);
        let order = mount.read(|rt| {
            let current = rt.focused_index();
            let entry = |id: usize| {
                let mark = rt.tree.node(id).vis.mark;
                let entry = match parts.find(mark) {
                    Some(part) => focus::TabEntry::Child(part.viewport.clone()),
                    None => focus::TabEntry::Local { id, active: current == Some(id) },
                };
                (mark, entry)
            };
            rt.tab_order().into_iter().map(entry).collect()
        });
        Some(mount.with_unmade(o, order))
    }

    fn focus_tab(&self, o: &Obj, id: usize, reason: u32) -> bool {
        let mount = Mount::<S>::of(o);
        if let Some(row) = mount.make_unmade(o, id) {
            return focus::enter(&row, reason != focus::BACKTAB);
        }
        if !mount.send(o, |rt, app| {
            let path = rt.tree.node(id).path.to_string();
            rt.set_focus(app, Some(path), true);
            rt.invalidate();
            rt.has_focus()
        }) {
            return false;
        }
        focus::force(o, reason);
        mount.advance(o);
        if let Some(scene) = scene::of(o) {
            scene.update_ime();
        }
        true
    }

    fn tabbed_into(&self, o: &Obj, inner: &Obj) {
        Mount::<S>::of(o).show_in_slot(o, inner);
    }

    fn overrides_shortcut(&self, o: &Obj, e: &KeyEvent) -> bool {
        self.editable(o)
            && e.modifiers.contains(Modifiers::CONTROL)
            && matches!(e.key, 0x41 | 0x43 | 0x56 | 0x58 | 0x59 | 0x5a)
    }

    fn focused(&self, o: &Obj, on: bool, reason: u32) {
        let mount = Mount::<S>::of(o);
        if S::HOSTS {
            mount.send(o, |rt, app| rt.window_focus_keep_hover(app, on));
            return mount.schedule(o);
        }
        if !on {
            mount.rest_focus(o);
            return mount.schedule(o);
        }
        mount.wake_button(o);
        let rested = mount.resting_focus.take();
        if mount.read(RuntimeCore::has_focus) {
            return;
        }
        if matches!(reason, focus::TAB | focus::BACKTAB) {
            mount.follow_tab_setting(o);
            let mods = if reason == focus::TAB { Mods::NONE } else { Mods::SHIFT };
            mount.key(o, rune::KeyEvent { key: Key::Tab, mods }, false);
            return;
        }
        let Some(RestingFocus { path, ring }) = rested else { return };
        mount.send(o, |rt, app| {
            if rt.node_index(&path).is_some() {
                rt.set_focus(app, Some(path), ring);
                rt.invalidate();
            }
        });
        mount.schedule(o);
    }

    fn editable(&self, o: &Obj) -> bool {
        Mount::<S>::of(o).read(|rt| rt.ime_area().is_some())
    }

    fn ime_state(&self, o: &Obj) -> Option<ImeState> {
        let map = item::to_scene(o);
        Mount::<S>::of(o).read(|rt| {
            let [x, y, w, h] = rt.window_ime_area()?;
            let caret = map.map_rect(Rect::new(x.into(), y.into(), w.into(), h.into()));
            // Nothing while it composes, or for a password.
            let Some(near) = rt.ime_text() else {
                let (hints, text) = (HIDDEN_TEXT, String::new());
                return Some(ImeState { caret, hints, text, cursor: 0, anchor: 0, composing: true });
            };
            let (cursor, anchor) = (near.selection.end, near.selection.start);
            Some(ImeState { caret, hints: 0, text: near.text, cursor, anchor, composing: false })
        })
    }

    fn ime(&self, o: &Obj, e: &ImeEvent) -> bool {
        if !self.editable(o) {
            return false;
        }
        let mount = Mount::<S>::of(o);
        let accepted = mount.send(o, |rt, _| {
            match e {
                ImeEvent::Preedit { text, caret } => {
                    rt.ime(Ime::Preedit(text.clone(), caret.map(|i| (i, i)), Vec::new()))
                }
                ImeEvent::Commit(text) | ImeEvent::CommitWithCursor(text) => rt.ime(Ime::Commit(text.clone())),
                ImeEvent::Delete { before, after } => {
                    let Some(near) = rt.ime_text() else { return false };
                    let start = near.selection.start.saturating_sub(*before);
                    let end = near.selection.end.saturating_add(*after).min(near.text.len());
                    if !near.text.is_char_boundary(start) || !near.text.is_char_boundary(end) {
                        return false;
                    }
                    rt.ime(Ime::Select(near.start + start..near.start + end));
                    rt.ime(Ime::Commit(String::new()));
                }
                ImeEvent::Replace { range, text } => {
                    let Some(near) = rt.ime_text().filter(|t| t.text.get(range.clone()).is_some()) else {
                        return false;
                    };
                    rt.ime(Ime::Select(near.start + range.start..near.start + range.end));
                    rt.ime(Ime::Commit(text.clone()));
                }
            }
            true
        });
        if accepted {
            mount.advance(o);
        }
        accepted
    }

    fn ime_end(&self, o: &Obj, commit: bool) {
        let mount = Mount::<S>::of(o);
        mount.send(o, |rt, _| {
            if commit {
                rt.finish_composition();
            } else {
                rt.ime(Ime::Disabled);
            }
        });
        mount.schedule(o);
    }
}
