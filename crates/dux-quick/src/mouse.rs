//! `MouseArea`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use dux_engine::{Engine, Native, Obj, SigId, Slot, Value, class, qt_api};
use dux_scene::{Button, CursorShape, Point};

use crate::events::{self, mouse as mouse_event, wheel as wheel_event};
use crate::item::{self, ITEM, item as i, parent_item};
use crate::pointer::{self, Hover, Phase, Pointer, Wheel, to_local};
use crate::scene::{self, Input};

const X_AXIS: u32 = 1;
const Y_AXIS: u32 = 2;
pub(crate) const FAR: f64 = f32::MAX as f64;

class! {
    pub MOUSE_AREA "MouseArea": ITEM, mod area {
        state: |_| Rc::new(Area::default());
        filters: Area;
        props {
            MOUSE_X "mouseX": Ty::Real, flag::READONLY;
            MOUSE_Y "mouseY": Ty::Real, flag::READONLY;
            CONTAINS_MOUSE "containsMouse": Ty::Bool, flag::READONLY;
            PRESSED "pressed": Ty::Bool, flag::READONLY;
            // Hides the item's: what is in a disabled area stays enabled.
            ENABLED "enabled": Ty::Bool, flag::VIRTUAL => Def::Bool(true);
            SCROLL_GESTURE_ENABLED "scrollGestureEnabled": Ty::Bool => Def::Bool(true);
            PRESSED_BUTTONS "pressedButtons": Ty::Enum("MouseButton"), flag::READONLY;
            ACCEPTED_BUTTONS "acceptedButtons": Ty::Enum("MouseButton") => Def::Num(1.0);
            HOVER_ENABLED "hoverEnabled": Ty::Bool;
            DRAG "drag": Ty::Group(&DRAG_GROUP), flag::READONLY | flag::CONSTANT;
            PREVENT_STEALING "preventStealing": Ty::Bool;
            PROPAGATE_COMPOSED_EVENTS "propagateComposedEvents": Ty::Bool;
            CURSOR_SHAPE "cursorShape": Ty::Enum("CursorShape"), flag::RESET;
            CONTAINS_PRESS "containsPress": Ty::Bool, flag::READONLY;
            PRESS_AND_HOLD_INTERVAL "pressAndHoldInterval": Ty::Int, flag::RESET => Def::Num(800.0);
        }
        signals {
            POSITION_CHANGED "positionChanged"("mouse");
            ON_PRESSED "pressed"("mouse");
            PRESS_AND_HOLD "pressAndHold"("mouse");
            RELEASED "released"("mouse");
            CLICKED "clicked"("mouse");
            DOUBLE_CLICKED "doubleClicked"("mouse");
            WHEEL "wheel"("wheel");
            ENTERED "entered";
            EXITED "exited";
            CANCELED "canceled";
            HOVERED_CHANGED "hoveredChanged";
        }
    }
}

class! {
    pub DRAG_GROUP "QQuickDrag": dux_engine::builtin::QT_OBJECT, mod dragging {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Dragging);
        props {
            TARGET "target": Ty::Object("Item"), flag::RESET | flag::FINAL;
            AXIS "axis": Ty::Enum("Axis"), flag::FINAL => Def::Num(3.0);
            MINIMUM_X "minimumX": Ty::Real, flag::FINAL => Def::Num(-FAR);
            MAXIMUM_X "maximumX": Ty::Real, flag::FINAL => Def::Num(FAR);
            MINIMUM_Y "minimumY": Ty::Real, flag::FINAL => Def::Num(-FAR);
            MAXIMUM_Y "maximumY": Ty::Real, flag::FINAL => Def::Num(FAR);
            ACTIVE "active": Ty::Bool, flag::READONLY | flag::FINAL;
            FILTER_CHILDREN "filterChildren": Ty::Bool, flag::FINAL;
            SMOOTHED "smoothed": Ty::Bool, flag::FINAL => Def::Bool(true);
            THRESHOLD "threshold": Ty::Real, flag::RESET | flag::FINAL => Def::Num(10.0);
        }
    }
}

struct Dragging;

impl Native for Dragging {
    fn renew(&mut self) -> bool {
        true
    }

    fn begin(&self, g: &Obj) {
        g.set_quiet(dragging::THRESHOLD, qt_api::drag_distance(g.engine()));
    }

    fn reset(&self, g: &Obj, slot: Slot) -> bool {
        if slot != dragging::THRESHOLD {
            return false;
        }
        g.set(slot, qt_api::drag_distance(g.engine()));
        true
    }

    fn changed(&self, g: &Obj, slot: Slot, _: &Value) {
        if matches!(slot, dragging::TARGET | dragging::FILTER_CHILDREN)
            && let Some(o) = g.parent()
        {
            scene::set_filters(&o, g.flag(dragging::FILTER_CHILDREN) && g.obj(dragging::TARGET).is_some());
        }
    }
}

#[derive(Default)]
struct Area {
    takes_all: Cell<bool>,
    hold: Cell<Option<u64>>,
    /// `pressAndHold` was handled, so that the release isn't a click.
    held: Cell<bool>,
    /// The second press of a double click was handled.
    doubled: Cell<bool>,
    /// Beyond the threshold: the target follows from the next move on.
    dragged: Cell<bool>,
    /// Whose press it is, 0 for the mouse.
    pointer: Cell<u64>,
    /// Where the pointer and the target were when the drag began, in the target's parent.
    from: Cell<(Point, Point)>,
}

fn area(o: &Obj) -> &Area {
    o.state().expect("only mouse areas get its input")
}

struct Mouse;

/// An area that ever held a pointer handler takes every button from then on, whatever `acceptedButtons` is set to.
pub(crate) fn take_all_buttons(o: &Obj) {
    if !o.is_class(&MOUSE_AREA) || area(o).takes_all.replace(true) {
        return;
    }
    o.set(area::ACCEPTED_BUTTONS, Button::ALL.0);
}

impl Native for Area {
    fn ignores_declared(&self) -> bool {
        true
    }

    dux_engine::renew!();

    fn begin(&self, o: &Obj) {
        scene::set_input(o, &Mouse);
        scene::set_buttons(o, Button::LEFT.0);
        scene::set_cursor(o, Some(CursorShape::default()));
    }

    dux_engine::filter_slots! {
        |self, o, slot, value| {
            area::ACCEPTED_BUTTONS if self.takes_all.get() && value.number() != f64::from(Button::ALL.0) => {
                if o.num(slot) == f64::from(Button::ALL.0) {
                    o.announce(slot);
                    return None;
                }
                return Some(Button::ALL.0.into());
            }
        }
    }

    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        match slot {
            area::ENABLED | area::ACCEPTED_BUTTONS | area::HOVER_ENABLED => {
                // A literal can arrive while later ids are still unset. Pending
                // bindings will update the input state when their own turn comes.
                let on = o.stored_flag(area::ENABLED);
                scene::set_buttons(o, if on { o.stored_num(area::ACCEPTED_BUTTONS) as u32 } else { 0 });
                scene::set_hovers(o, on && o.stored_flag(area::HOVER_ENABLED));
                if let Some(s) = scene::of(o) {
                    s.look_again();
                }
            }
            area::CURSOR_SHAPE => scene::set_cursor(o, Some(CursorShape(o.num(slot) as u32))),
            area::PREVENT_STEALING => scene::set_keeps_grab(o, o.flag(slot)),
            _ => {}
        }
    }

    fn reset(&self, o: &Obj, slot: Slot) -> bool {
        if slot != area::CURSOR_SHAPE {
            return false;
        }
        o.set(slot, 0.0);
        scene::set_cursor(o, None);
        true
    }

    fn destroyed(&self, o: &Obj) {
        self.stop_hold(o);
    }
}

impl Area {
    fn stop_hold(&self, o: &Obj) {
        if let Some(id) = self.hold.take() {
            o.engine().cancel(id);
        }
    }

    fn start_hold(&self, o: &Obj, e: &Pointer) {
        self.stop_hold(o);
        let (me, e) = (o.downgrade(), e.clone());
        let after = Duration::from_millis(o.num(area::PRESS_AND_HOLD_INTERVAL).max(0.0) as u64);
        let id = o.engine().after(after, move || {
            if let Some(o) = me.upgrade() {
                area(&o).hold.set(None);
                hold(&o, &e);
            }
        });
        self.hold.set(Some(id));
    }

    fn event(&self, o: &Obj, e: &Pointer) -> Obj {
        let ev = events::of_mouse(o, e);
        ev.set_quiet(mouse_event::WAS_HELD, self.held.get());
        ev
    }
}

fn hold(o: &Obj, pressed: &Pointer) {
    let a = area(o);
    if !o.flag(area::PRESSED) || a.dragged.get() || !o.flag(area::CONTAINS_MOUSE) {
        return;
    }
    let now = scene::of(o).and_then(|s| s.pressed(pressed.id)).unwrap_or_else(|| pressed.clone());
    a.held.set(true);
    if !compose(o, area::PRESS_AND_HOLD, &Pointer { button: pressed.button, ..now }, false) && !o.is_destroyed() {
        a.held.set(false);
    }
}

/// Emits an event made of others. The areas below may have it when the topmost doesn't take it.
fn compose(o: &Obj, signal: SigId, e: &Pointer, click: bool) -> bool {
    let one = |o: &Obj| {
        let ev = area(o).event(o, e);
        ev.set_quiet(mouse_event::IS_CLICK, click);
        o.emit(signal, &[Value::Object(ev.clone())]);
        ev.flag(mouse_event::ACCEPTED)
    };
    if o.is_listened(signal) && one(o) {
        return true;
    }
    if o.is_destroyed() || !o.flag(area::PROPAGATE_COMPOSED_EVENTS) {
        return false;
    }
    let Some(s) = scene::of(o) else { return false };
    let below = pointer::under(s.content(), e.scene).into_iter().skip_while(|x| x != o).skip(1);
    below.filter(|x| x.is_class(&MOUSE_AREA) && x.is_listened(signal)).any(|x| !x.is_destroyed() && one(&x))
}

fn set_hovered(o: &Obj, on: bool) {
    if o.flag(area::CONTAINS_MOUSE) == on {
        return;
    }
    o.set(area::CONTAINS_MOUSE, on);
    o.emit(area::HOVERED_CHANGED, &[]);
    o.emit(if on { area::ENTERED } else { area::EXITED }, &[]);
}

fn is_pressed_inside(o: &Obj) -> bool {
    o.flag(area::PRESSED) && o.flag(area::CONTAINS_MOUSE)
}

/// Notes where the mouse is. Whether that has to be told, once the event's own signal had its turn.
fn move_to(o: &Obj, at: Point) -> bool {
    let changed = o.num(area::MOUSE_X) != at.x || o.num(area::MOUSE_Y) != at.y;
    o.set_quiet(area::MOUSE_X, at.x);
    o.set_quiet(area::MOUSE_Y, at.y);
    changed
}

fn tell_moved(o: &Obj, ev: &Obj) {
    for slot in [area::MOUSE_X, area::MOUSE_Y] {
        o.emit(SigId::changed(slot), &[Value::Object(ev.clone())]);
    }
}

fn tell_position(o: &Obj, e: &Pointer) {
    if o.is_destroyed() {
        return;
    }
    let ev = area(o).event(o, e);
    move_to(o, e.at(o));
    tell_moved(o, &ev);
    o.emit(area::POSITION_CHANGED, &[Value::Object(ev)]);
}

/// The buttons now held. The properties know before the signal `signal`, and tell after it.
fn set_pressed(o: &Obj, buttons: u32, moved: bool, signal: impl FnOnce() -> Obj) -> Obj {
    let was = (o.flag(area::PRESSED), o.num(area::PRESSED_BUTTONS) as u32);
    o.set_quiet(area::PRESSED, buttons != 0);
    o.set_quiet(area::PRESSED_BUTTONS, f64::from(buttons));
    o.set_quiet(area::CONTAINS_PRESS, is_pressed_inside(o));
    let ev = signal();
    if moved {
        tell_moved(o, &ev);
    }
    let refused = buttons != 0 && !o.flag(area::PRESSED);
    if refused {
        leave_unless_hovering(o);
    }
    if was.0 != (buttons != 0) {
        o.announce(area::PRESSED);
    }
    o.set_quiet(area::CONTAINS_PRESS, is_pressed_inside(o));
    if was.0 != (buttons != 0) {
        o.announce(area::CONTAINS_PRESS);
    }
    if was.1 != buttons {
        o.announce(area::PRESSED_BUTTONS);
    }
    ev
}

/// The mouse is let go of, or taken away.
fn finish(o: &Obj) {
    if o.is_destroyed() {
        return;
    }
    let a = area(o);
    a.stop_hold(o);
    a.dragged.set(false);
    scene::set_keeps_grab(o, o.flag(area::PREVENT_STEALING));
    if o.has_group(area::DRAG)
        && let Some(g) = o.group(area::DRAG)
    {
        g.set(dragging::ACTIVE, false);
    }
}

fn leave_unless_hovering(o: &Obj) {
    if !o.is_destroyed() && !(o.flag(area::HOVER_ENABLED) && o.flag(area::ENABLED) && o.flag(i::VISIBLE)) {
        set_hovered(o, false);
    }
}

fn drag_target(o: &Obj) -> Option<(Obj, Obj)> {
    let g = o.has_group(area::DRAG).then(|| o.group(area::DRAG))??;
    let target = g.obj(dragging::TARGET)?;
    Some((g, target))
}

pub(crate) fn is_area(o: &Obj) -> bool {
    o.is_class(&MOUSE_AREA)
}

pub(crate) fn has_drag_target(o: &Obj) -> bool {
    drag_target(o).is_some()
}

fn in_parent(target: &Obj, scene: Point) -> Point {
    parent_item(target).map_or(scene, |p| to_local(&p, scene))
}

fn drag(o: &Obj, e: &Pointer) {
    let Some((g, target)) = drag_target(o) else { return };
    let a = area(o);
    let axis = g.num(dragging::AXIS) as u32;
    let now = in_parent(&target, e.scene);
    let (start, place) = a.from.get();
    if !a.dragged.get() {
        let limit = g.num(dragging::THRESHOLD);
        let beyond = |on: u32, d: f64| axis & on != 0 && d.abs() > limit;
        let (x, y) = (beyond(X_AXIS, now.x - start.x), beyond(Y_AXIS, now.y - start.y));
        if !x && !y {
            return;
        }
        a.dragged.set(true);
        a.stop_hold(o);
        scene::set_keeps_grab(o, true);
        if g.flag(dragging::SMOOTHED) {
            a.from.set((now, place));
        }
        return;
    }
    let clamp = |n: f64, low: Slot, high: Slot| n.min(g.num(high)).max(g.num(low));
    let mut to = Point::new(target.num(i::X), target.num(i::Y));
    if axis & X_AXIS != 0 {
        to.x = clamp(place.x + now.x - start.x, dragging::MINIMUM_X, dragging::MAXIMUM_X);
    }
    if axis & Y_AXIS != 0 {
        to.y = clamp(place.y + now.y - start.y, dragging::MINIMUM_Y, dragging::MAXIMUM_Y);
    }
    if to == Point::new(target.num(i::X), target.num(i::Y)) {
        return;
    }
    g.set(dragging::ACTIVE, true);
    item::set_position(&target, to);
}

fn is_dragging(o: &Obj) -> bool {
    drag_target(o).is_some_and(|(g, _)| g.flag(dragging::ACTIVE))
}

impl Input for Mouse {
    fn press(&self, o: &Obj, e: &Pointer) -> bool {
        let a = area(o);
        let before = o.num(area::PRESSED_BUTTONS) as u32;
        // `filter` had it for an item in here that didn't want it.
        if before & e.button != 0 {
            return true;
        }
        move_to(o, e.at(o));
        if before == 0 {
            a.held.set(false);
            a.doubled.set(false);
            a.dragged.set(false);
            a.pointer.set(e.id);
            if let Some((_, t)) = drag_target(o) {
                a.from.set((in_parent(&t, e.scene), Point::new(t.num(i::X), t.num(i::Y))));
            }
            set_hovered(o, true);
            a.start_hold(o, e);
        }
        let ev = set_pressed(o, before | e.button, true, || {
            let ev = a.event(o, e);
            o.emit(area::ON_PRESSED, &[Value::Object(ev.clone())]);
            if !ev.flag(mouse_event::ACCEPTED) && !o.is_destroyed() {
                o.set_quiet(area::PRESSED, before != 0);
                o.set_quiet(area::PRESSED_BUTTONS, f64::from(before));
            }
            ev
        });
        if ev.flag(mouse_event::ACCEPTED) {
            return !o.is_destroyed();
        }
        finish(o);
        false
    }

    fn double_press(&self, o: &Obj, e: &Pointer) -> bool {
        if !o.flag(area::PRESSED) {
            return false;
        }
        let taken = compose(o, area::DOUBLE_CLICKED, e, false);
        if taken && !o.is_destroyed() {
            area(o).doubled.set(true);
        }
        taken
    }

    fn moved(&self, o: &Obj, e: &Pointer) {
        // The filter of an area around this one runs for moves before a press too.
        if !o.flag(area::PRESSED) {
            return;
        }
        set_hovered(o, pointer::reaches(o, e.scene, 0.0));
        o.set(area::CONTAINS_PRESS, is_pressed_inside(o));
        drag(o, e);
        tell_position(o, e);
    }

    fn passed_by(&self, o: &Obj, e: &Pointer) {
        if !o.flag(area::ENABLED) {
            return;
        }
        set_hovered(o, pointer::reaches(o, e.scene, 0.0));
        tell_position(o, e);
    }

    fn released(&self, o: &Obj, e: &Pointer) {
        let a = area(o);
        let before = o.num(area::PRESSED_BUTTONS) as u32;
        if before & e.button == 0 {
            return;
        }
        let click = o.flag(area::CONTAINS_MOUSE) && !is_dragging(o) && !a.doubled.get();
        move_to(o, e.at(o));
        set_pressed(o, before & !e.button, false, || {
            let ev = a.event(o, e);
            ev.set_quiet(mouse_event::IS_CLICK, click);
            o.emit(area::RELEASED, &[Value::Object(ev.clone())]);
            ev
        });
        if click && !a.held.get() && !o.is_destroyed() {
            compose(o, area::CLICKED, e, true);
        }
        if o.is_destroyed() || o.flag(area::PRESSED) {
            return;
        }
        finish(o);
        // A finger doesn't hover.
        if e.is_touch() { set_hovered(o, false) } else { leave_unless_hovering(o) }
    }

    fn canceled(&self, o: &Obj) {
        if !o.flag(area::PRESSED) {
            return;
        }
        set_pressed(o, 0, false, || {
            o.emit(area::CANCELED, &[]);
            Obj::of(o.engine(), &events::MOUSE_EVENT)
        });
        finish(o);
        // In Qt it is entered once more when the finger moves on, and left when it lifts.
        if !o.is_destroyed() && area(o).pointer.get() != 0 && o.flag(area::HOVER_ENABLED) {
            return set_hovered(o, false);
        }
        // Without `exited`, as in Qt.
        if !o.is_destroyed() && o.flag(area::CONTAINS_MOUSE) {
            o.set(area::CONTAINS_MOUSE, false);
            o.emit(area::HOVERED_CHANGED, &[]);
        }
    }

    fn hover(&self, o: &Obj, e: &Pointer, how: Hover) {
        if how == Hover::Leave {
            return set_hovered(o, false);
        }
        let at = e.at(o);
        let moved = move_to(o, at);
        if how == Hover::Enter {
            set_hovered(o, true);
        } else if !moved {
            return;
        }
        if o.is_destroyed() {
            return;
        }
        let ev = area(o).event(o, e);
        // As in Qt, it does not hear of a press that is not its own.
        ev.set_quiet(mouse_event::BUTTONS, 0.0);
        if moved {
            tell_moved(o, &ev);
        }
        o.emit(area::POSITION_CHANGED, &[Value::Object(ev)]);
    }

    fn wheel(&self, o: &Obj, w: &Wheel) -> bool {
        if !o.flag(area::ENABLED)
            || !o.is_listened(area::WHEEL)
            || w.is_gesture() && !o.flag(area::SCROLL_GESTURE_ENABLED)
        {
            return false;
        }
        let ev = events::of_wheel(o.engine(), w, to_local(o, w.scene));
        o.emit(area::WHEEL, &[Value::Object(ev.clone())]);
        ev.flag(wheel_event::ACCEPTED)
    }

    fn filter(&self, o: &Obj, child: &Obj, e: &Pointer) -> bool {
        if !(o.flag(area::ENABLED) || o.flag(area::PRESSED)) || scene::keeps_grab(child) {
            return false;
        }
        let outside = !is_dragging(o) && !pointer::reaches(o, e.scene, 0.0);
        match e.phase {
            Phase::Move if outside => false,
            Phase::Release if outside => {
                self.canceled(o);
                false
            }
            Phase::Press => {
                if o.num(area::ACCEPTED_BUTTONS) as u32 & e.button != 0 {
                    self.press(o, e);
                }
                false
            }
            Phase::Move => {
                self.moved(o, e);
                let steals = is_dragging(o);
                if steals && let Some(s) = scene::of(o) {
                    s.grab(e.id, o);
                }
                steals
            }
            Phase::Release => {
                self.released(o, e);
                false
            }
        }
    }

    fn child_canceled(&self, o: &Obj, _: &Obj) {
        // Unless this area took it for itself.
        if scene::of(o).and_then(|s| s.grabber(area(o).pointer.get())).as_ref() != Some(o) {
            self.canceled(o);
        }
    }
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("MouseArea", &MOUSE_AREA)]);
}
