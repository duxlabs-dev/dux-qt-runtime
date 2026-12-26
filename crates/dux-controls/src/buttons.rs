//! Button gestures and actions share a single checked state. Groups retain their own membership list.
use crate::{
    Connections,
    control::{CONTROL, c},
    delaying, done, register_types,
    skin::{palette, solid},
};
use dux_engine::{Engine, Native, Obj, SigId, Slot, Value, WeakObj, class, qt_api};
use dux_quick::{
    focus, host,
    item::{self, item as i},
    view_transition::Drive,
};
use dux_scene::{Cmd, DisplayList, Point, Rect, TextCmd, TextRequest};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

pub fn register(e: &Engine) {
    register_types!(
        e,
        &[
            ("AbstractButton", &ABSTRACT),
            ("Button", &BUTTON),
            ("ToolButton", &TOOL),
            ("RoundButton", &ROUND),
            ("TabButton", &TAB),
            ("CheckBox", &CHECK),
            ("CheckDelegate", &CHECK_DELEGATE),
            ("RadioButton", &RADIO),
            ("RadioDelegate", &RADIO_DELEGATE),
            ("Switch", &SWITCH),
            ("SwitchDelegate", &SWITCH_DELEGATE),
            ("ItemDelegate", &DELEGATE),
            ("DelayButton", &DELAY),
            ("ButtonGroup", &BUTTON_GROUP),
            ("Action", &ACTION),
            ("ActionGroup", &ACTION_GROUP),
        ],
    );
}

class! {
    pub ICON "Icon", mod icon {
        state: |_| Rc::new(IconFields::default());
        props {
            NAME "name": Ty::String;
            SOURCE "source": Ty::Url;
            W "width": Ty::Int;
            H "height": Ty::Int;
            COLOR "color": Ty::Color;
            CACHE "cache": Ty::Bool => Def::Bool(true);
        }
    }
}

class! {
    pub ACTION "Action": dux_engine::builtin::QT_OBJECT, mod act {
        state: |_| Rc::new(Action::default());
        filters: Action;
        props {
            TEXT "text": Ty::String, flag::FINAL;
            ICON "icon": Ty::Group(&ICON), flag::FINAL;
            ENABLED "enabled": Ty::Bool, flag::RESET | flag::FINAL => Def::Bool(true);
            CHECKABLE "checkable": Ty::Bool, flag::FINAL;
            CHECKED "checked": Ty::Bool, flag::FINAL;
            SHORTCUT "shortcut": Ty::Var, flag::FINAL;
        }
        signals {
            TRIGGERED "triggered"("source");
            TOGGLED "toggled"("source");
        }
        methods {
            "trigger()(QObject*)" => |o, a| {
                trigger(o, a.first().cloned().unwrap_or(Value::Null));
                done()
            };
            "toggle()(QObject*)" => |o, a| {
                toggle_action(o, a.first().cloned().unwrap_or(Value::Null));
                done()
            };
        }
    }
}

class! {
    pub ABSTRACT "AbstractButton": CONTROL, mod b {
        state: |_| Rc::new(Button::default());
        props {
            TEXT "text": Ty::String, flag::RESET | flag::FINAL;
            DOWN "down": Ty::Bool, flag::RESET | flag::FINAL;
            PRESSED "pressed": Ty::Bool, flag::READONLY | flag::FINAL;
            CHECKED "checked": Ty::Bool, flag::FINAL;
            CHECKABLE "checkable": Ty::Bool, flag::FINAL;
            EXCLUSIVE "autoExclusive": Ty::Bool, flag::FINAL;
            REPEAT "autoRepeat": Ty::Bool, flag::FINAL;
            INDICATOR "indicator": Ty::Object("Item"), flag::FINAL | flag::DELAYED;
            ICON "icon": Ty::Group(&ICON), flag::FINAL;
            DISPLAY "display": Ty::Enum("Display"), flag::FINAL => Def::Num(2.);
            ACTION "action": Ty::Object("Action"), flag::FINAL;
            DELAY "autoRepeatDelay": Ty::Int, flag::FINAL => Def::Num(300.);
            INTERVAL "autoRepeatInterval": Ty::Int, flag::FINAL => Def::Num(100.);
            PRESS_X "pressX": Ty::Real, flag::READONLY | flag::FINAL;
            PRESS_Y "pressY": Ty::Real, flag::READONLY | flag::FINAL;
            INDICATOR_W "implicitIndicatorWidth": Ty::Real, flag::READONLY | flag::FINAL;
            INDICATOR_H "implicitIndicatorHeight": Ty::Real, flag::READONLY | flag::FINAL;
        }
        signals {
            PRESS "pressed";
            RELEASE "released";
            CANCELED "canceled";
            CLICKED "clicked";
            HELD "pressAndHold";
            DOUBLE "doubleClicked";
            TOGGLED "toggled";
        }
        methods {
            "accessiblePressAction()" => |o, _| {
                crate::access::press(o);
                done()
            };
            "accessibleToggleAction()" => |o, _| {
                crate::access::press(o);
                done()
            };
            "click()" => |o, _| {
                click(o, false);
                done()
            };
            "animateClick()" => |o, _| {
                click(o, true);
                done()
            };
            "toggle()" => |o, _| {
                o.set(b::CHECKED, !o.flag(b::CHECKED));
                done()
            };
        }
        enums {
            "Display" { IconOnly = 0, TextOnly = 1, TextBesideIcon = 2, TextUnderIcon = 3 }
        }
    }
}

class! {
    pub BUTTON "Button": ABSTRACT, mod button {
        props {
            FLAT "flat": Ty::Bool, flag::FINAL;
            HIGHLIGHTED "highlighted": Ty::Bool, flag::FINAL;
        }
    }
}

class! {
    pub ROUND "RoundButton": BUTTON, mod round {
        props {
            RADIUS "radius": Ty::Real, flag::RESET | flag::FINAL;
        }
    }
}

class! {
    pub TOOL "ToolButton": BUTTON, mod tool {}
}

class! {
    pub TAB "TabButton": ABSTRACT, mod tab {}
}

class! {
    pub DELAY "DelayButton": BUTTON, mod delay {
        props {
            DELAY "delay": Ty::Int, flag::FINAL => Def::Num(3000.);
            PROGRESS "progress": Ty::Real, flag::FINAL;
            TRANSITION "transition": Ty::Object(""), flag::FINAL;
        }
        signals {
            ACTIVATED "activated";
        }
    }
}

class! {
    pub DELEGATE "ItemDelegate": ABSTRACT, mod delegate {
        props {
            HIGHLIGHT "highlighted": Ty::Bool, flag::FINAL;
        }
    }
}

class! {
    pub CHECK "CheckBox": ABSTRACT, mod check {
        props {
            TRI "tristate": Ty::Bool, flag::FINAL;
            STATE "checkState": Ty::Int, flag::FINAL;
            NEXT "nextCheckState": Ty::Var, flag::FINAL;
        }
    }
}

class! {
    pub CHECK_DELEGATE "CheckDelegate": CHECK, mod check_delegate {
        props {
            HIGHLIGHT "highlighted": Ty::Bool, flag::FINAL;
        }
    }
}

class! {
    pub RADIO "RadioButton": ABSTRACT, mod radio {}
}

class! {
    pub RADIO_DELEGATE "RadioDelegate": RADIO, mod radio_delegate {
        props {
            HIGHLIGHT "highlighted": Ty::Bool, flag::FINAL;
        }
    }
}

class! {
    pub SWITCH "Switch": ABSTRACT, mod switch {
        props {
            POSITION "position": Ty::Real, flag::READONLY | flag::FINAL;
            VISUAL "visualPosition": Ty::Real, flag::READONLY | flag::FINAL;
        }
    }
}

class! {
    pub SWITCH_DELEGATE "SwitchDelegate": SWITCH, mod switch_delegate {
        props {
            HIGHLIGHT "highlighted": Ty::Bool, flag::FINAL;
        }
    }
}

class! {
    pub BUTTON_GROUP "ButtonGroup": dux_engine::builtin::QT_OBJECT, mod group {
        state: |_| Rc::new(Group::default());
        default: "buttons";
        attached: BUTTON_ATT;
        props {
            MEMBERS "buttons": Ty::List("AbstractButton"), flag::FINAL;
            EXCLUSIVE "exclusive": Ty::Bool, flag::FINAL => Def::Bool(true);
            CURRENT "checkedButton": Ty::Object("AbstractButton"), flag::FINAL;
            STATE "checkState": Ty::Int, flag::FINAL;
        }
        signals {
            CLICKED "clicked"("button");
        }
        methods {
            "addButton(QQuickAbstractButton*)" => |o, a| {
                membership(o, a, true);
                done()
            };
            "removeButton(QQuickAbstractButton*)" => |o, a| {
                membership(o, a, false);
                done()
            };
        }
    }
}

class! {
    pub ACTION_GROUP "ActionGroup": dux_engine::builtin::QT_OBJECT, mod actions {
        state: |_| Rc::new(Group::default());
        default: "actions";
        attached: ACTION_ATT;
        props {
            MEMBERS "actions": Ty::List("Action"), flag::FINAL;
            EXCLUSIVE "exclusive": Ty::Bool, flag::FINAL => Def::Bool(true);
            CURRENT "checkedAction": Ty::Object("Action"), flag::FINAL;
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
        }
        signals {
            TRIGGERED "triggered"("action");
        }
        methods {
            "addAction(QQuickAction*)" => |o, a| {
                membership(o, a, true);
                done()
            };
            "removeAction(QQuickAction*)" => |o, a| {
                membership(o, a, false);
                done()
            };
        }
    }
}

class! {
    BUTTON_ATT "ButtonGroupAttached", mod button_att {
        state: |_| Rc::new(Member);
        props {
            GROUP "group": Ty::Object("ButtonGroup");
        }
    }
}

class! {
    ACTION_ATT "ActionGroupAttached", mod action_att {
        state: |_| Rc::new(Member);
        props {
            GROUP "group": Ty::Object("ActionGroup");
        }
    }
}

fn members(g: &Obj) -> Vec<Obj> {
    g.objects(group::MEMBERS)
}
fn owner(o: &Obj) -> Option<Obj> {
    o.attached_if(if o.is_class(&ACTION) { &ACTION_ATT } else { &BUTTON_ATT })?.obj(button_att::GROUP)
}
fn membership(g: &Obj, args: &[Value], add: bool) {
    if let Some(o) = args.first().and_then(Value::as_object) {
        let action = g.is_class(&ACTION_GROUP);
        if o.is_class(if action { &ACTION } else { &ABSTRACT }) {
            o.attached(if action { &ACTION_ATT } else { &BUTTON_ATT })
                .set(button_att::GROUP, Value::object(add.then(|| g.clone())))
        }
    }
}
struct Member;
impl Native for Member {
    fn changed(&self, a: &Obj, _: Slot, old: &Value) {
        let Some(o) = a.parent() else { return };
        if let Some(g) = old.as_object()
            && let Value::List(list) = g.get(group::MEMBERS)
        {
            if g.obj(group::CURRENT).as_ref() == Some(&o) {
                o.set(checked_slot(&g), false)
            }
            list.edit(|v| v.retain(|x| x != &o));
            g.list_changed(group::MEMBERS);
        }
        if let Some(g) = a.obj(button_att::GROUP)
            && let Value::List(list) = g.get(group::MEMBERS)
            && list.edit(|v| {
                if v.contains(&o) {
                    false
                } else {
                    v.push(o.clone());
                    true
                }
            })
        {
            g.list_changed(group::MEMBERS)
        }
        if o.is_class(&ACTION) && !o.is_ending() {
            follow_group(&o)
        }
    }
    fn leaving(&self, a: &Obj) {
        a.set(button_att::GROUP, Value::Null)
    }
}
#[derive(Default)]
struct Group(Cell<bool>);
fn checked_slot(g: &Obj) -> Slot {
    if g.is_class(&ACTION_GROUP) { act::CHECKED } else { b::CHECKED }
}
fn reconcile(g: &Obj, winner: Option<&Obj>) {
    let Some(state) = g.state::<Group>() else { return };
    if state.0.replace(true) {
        return;
    }
    let all = members(g);
    let s = checked_slot(g);
    if g.flag(group::EXCLUSIVE) {
        let current = winner.filter(|o| o.flag(s)).or_else(|| all.iter().find(|o| o.flag(s)));
        for o in &all {
            if o.flag(s) && Some(o) != current {
                o.set(s, false)
            }
        }
        g.set(group::CURRENT, Value::object(current.cloned()));
    }
    if g.is_class(&BUTTON_GROUP) {
        let n = all.iter().filter(|o| o.flag(s)).count();
        g.set(
            group::STATE,
            if n == 0 {
                0
            } else if n == all.len() {
                2
            } else {
                1
            },
        )
    }
    state.0.set(false)
}
impl Native for Group {
    fn list_changed(&self, g: &Obj, _: Slot) {
        for o in members(g) {
            if owner(&o).as_ref() != Some(g) {
                membership(g, &[o.into()], true)
            }
        }
        reconcile(g, None)
    }
    fn changed(&self, g: &Obj, s: Slot, _: &Value) {
        if self.0.replace(true) {
            return;
        }
        let all = members(g);
        if s == group::CURRENT {
            let target = g.obj(s);
            for o in all {
                o.set(checked_slot(g), Some(&o) == target.as_ref())
            }
        } else if s == group::STATE {
            if g.is_class(&ACTION_GROUP) {
                all.iter().for_each(follow_group)
            } else if g.num(s) != 1. {
                for b in all {
                    b.set(b::CHECKED, g.num(s) == 2.)
                }
            }
        }
        self.0.set(false);
        reconcile(g, None)
    }
}
/// `enabled` holds only while the group's does too.
struct Action {
    enabled: Cell<bool>,
}
impl Default for Action {
    fn default() -> Self {
        Self { enabled: Cell::new(true) }
    }
}
fn is_enabled_itself(a: &Obj) -> bool {
    a.state::<Action>().unwrap().enabled.get()
}
fn follow_group(a: &Obj) {
    a.set(act::ENABLED, is_enabled_itself(a))
}
impl Native for Action {
    dux_engine::filter_slots! {
        |self, o, slot, value| {
            act::ENABLED => {
                self.enabled.set(value.truthy());
                return Some((value.truthy() && owner(o).is_none_or(|g| g.flag(actions::ENABLED))).into());
            }
        }
    }
    fn write_group(&self, o: &Obj, slot: Slot, value: &Value) -> bool {
        slot == act::ICON && crate::buttons::copy_icon(o, slot, value)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == act::CHECKED
            && let Some(g) = owner(o)
        {
            reconcile(&g, Some(o))
        }
    }
}
fn toggle_action(o: &Obj, source: Value) {
    if o.flag(act::CHECKABLE) && !(o.flag(act::CHECKED) && owner(o).is_some_and(|g| g.flag(group::EXCLUSIVE))) {
        o.set(act::CHECKED, !o.flag(act::CHECKED));
        o.emit(act::TOGGLED, &[source])
    }
}
fn trigger(o: &Obj, source: Value) {
    if !is_enabled_itself(o) {
        return;
    }
    toggle_action(o, source.clone());
    o.emit(act::TRIGGERED, &[source]);
    if let Some(g) = owner(o) {
        g.emit(actions::TRIGGERED, &[o.clone().into()])
    }
}
#[derive(Default)]
pub(crate) struct Button {
    state_write: Cell<bool>,
    external_down: Cell<bool>,
    updating: Cell<bool>,
    generation: Cell<u64>,
    pub(crate) drive: Drive,
    /// The transition of the style, whose duration goes by how far it has come.
    pub(crate) default_drive: RefCell<WeakObj>,
    active: Cell<bool>,
    silent: Cell<bool>,
    double: Cell<bool>,
    tapped_twice: Cell<bool>,
    held: Cell<bool>,
    /// The focus went while the button was pressed.
    lost: Cell<bool>,
    timer: Cell<Option<u64>>,
    start: Cell<Point>,
    action: Connections,
}
fn exclusive(o: &Obj) -> bool {
    owner(o).map_or(o.flag(b::EXCLUSIVE), |g| g.flag(group::EXCLUSIVE))
}
fn state_change(o: &Obj) {
    if !o.flag(b::CHECKABLE) || exclusive(o) && o.flag(b::CHECKED) {
        return;
    }
    let old = o.flag(b::CHECKED);
    if o.is_class(&DELAY) {
        if old || o.num(delay::PROGRESS) == 1. {
            o.set(b::CHECKED, !old)
        }
        return;
    }
    if o.is_class(&CHECK) {
        let next = match o.get(check::NEXT) {
            f @ Value::Js(_) => f64::from(crate::call_or_warn(o, &f, &[]).number() as i32),
            _ if o.flag(check::TRI) => (o.num(check::STATE) + 1.) % 3.,
            _ => {
                if old {
                    0.
                } else {
                    2.
                }
            }
        };
        o.set(check::STATE, next)
    } else {
        o.set(b::CHECKED, !old)
    }
    if old != o.flag(b::CHECKED) && !(o.is_class(&CHECK) && o.flag(check::TRI)) {
        o.emit(b::TOGGLED, &[])
    }
}
/// `down` follows once `pressed` has been told.
fn set_pressed(o: &Obj, on: bool, at: Option<Point>) {
    let was = o.flag(b::PRESSED);
    match at {
        Some(at) => o.set_together(&[(b::PRESS_X, at.x.into()), (b::PRESS_Y, at.y.into()), (b::PRESSED, on.into())]),
        None => o.set(b::PRESSED, on),
    }
    let state = o.state::<Button>().unwrap();
    if !state.external_down.get() {
        state.updating.set(true);
        o.set(b::DOWN, on);
        state.updating.set(false);
    }
    if was != on && o.is_class(&DELAY) {
        delaying::pressed(o, on);
    }
}
pub fn press(o: &Obj, x: f64, y: f64) {
    if !o.flag(i::ENABLED) {
        return;
    }
    let state = o.state::<Button>().unwrap();
    cancel_timer(o);
    state.active.set(true);
    state.silent.set(false);
    state.held.set(false);
    state.double.set(false);
    state.lost.set(false);
    state.tapped_twice.set(false);
    state.start.set(Point { x, y });
    set_pressed(o, true, Some(Point { x, y }));
    o.emit(b::PRESS, &[])
}
/// The button follows the pointer from here on, and is pressed once that moves.
pub(crate) fn begin_silently(o: &Obj) {
    let state = o.state::<Button>().unwrap();
    state.active.set(true);
    state.silent.set(true);
    if o.flag(b::PRESSED) {
        o.emit(b::PRESS, &[])
    }
}
/// The focus goes: a pressed button is let go of, and says so once more with the pointer's release.
pub(crate) fn lose(o: &Obj) {
    if !o.flag(b::PRESSED) {
        return;
    }
    cancel_timer(o);
    set_pressed(o, false, None);
    o.emit(b::CANCELED, &[]);
    o.state::<Button>().unwrap().lost.set(true);
}
fn cancel_timer(o: &Obj) {
    if let Some(id) = o.state::<Button>().unwrap().timer.take() {
        o.engine().cancel(id);
    }
}
pub(crate) fn begin(o: &Obj, x: f64, y: f64, pointer: bool) {
    press(o, x, y);
    if !o.flag(b::PRESSED) {
        return;
    }
    if o.flag(b::REPEAT) {
        schedule(o, (o.num(b::DELAY).max(0.) + o.num(b::INTERVAL).max(1.)) as u64, true);
    } else if pointer && o.is_listened(b::HELD) {
        let ms = qt_api::style_hints(o.engine()).num(qt_api::hints::PRESS_AND_HOLD);
        schedule(o, ms as u64, false);
    }
}
fn schedule(o: &Obj, ms: u64, repeat: bool) {
    let w = o.downgrade();
    let id = o.engine().after(Duration::from_millis(ms), move || {
        let Some(o) = w.upgrade() else { return };
        let state = o.state::<Button>().unwrap();
        state.timer.take();
        if !o.flag(b::PRESSED) || !o.flag(i::ENABLED) {
            return;
        }
        if !repeat {
            state.held.set(true);
            o.emit(b::HELD, &[]);
        } else if o.flag(b::REPEAT) {
            o.emit(b::RELEASE, &[]);
            if let Some(a) = o.obj(b::ACTION) {
                trigger(&a, o.clone().into())
            } else {
                emit_click(&o)
            }
            o.emit(b::PRESS, &[]);
            if o.flag(b::PRESSED) && state.timer.get().is_none() {
                schedule(&o, o.num(b::INTERVAL).max(1.) as u64, true)
            }
        }
    });
    o.state::<Button>().unwrap().timer.set(Some(id));
}
/// A finger's is told of once it is lifted.
pub(crate) fn double_press(o: &Obj, touch: bool) -> bool {
    if !o.flag(b::PRESSED) || !o.is_listened(b::DOUBLE) {
        return false;
    }
    let state = o.state::<Button>().unwrap();
    state.double.set(true);
    state.tapped_twice.set(touch);
    cancel_timer(o);
    if !touch {
        o.emit(b::DOUBLE, &[]);
    }
    true
}
pub(crate) fn track(o: &Obj, pos: Point, inside: bool, end: bool) -> bool {
    let state = o.state::<Button>().unwrap();
    if !state.active.get() {
        return false;
    }
    if state.lost.get() {
        if end {
            release(o, false)
        }
        return true;
    }
    let inside = inside && !(end && state.silent.get() && !o.flag(b::PRESSED));
    if state.timer.get().is_some() {
        let start = state.start.get();
        let limit = qt_api::drag_distance(o.engine());
        if !inside || (!o.flag(b::REPEAT) && (pos.x - start.x).abs() + (pos.y - start.y).abs() > limit) {
            cancel_timer(o)
        }
    }
    set_pressed(o, inside && !end, Some(pos));
    if end {
        release(o, inside)
    }
    true
}
fn emit_click(o: &Obj) {
    if o.is_class(&crate::popup::MENU_ITEM) {
        o.emit(crate::popup::menu_item::TRIGGERED, &[]);
    }
    o.emit(b::CLICKED, &[]);
    if let Some(g) = owner(o) {
        g.emit(group::CLICKED, &[o.clone().into()])
    }
}
pub fn release(o: &Obj, inside: bool) {
    let state = o.state::<Button>().unwrap();
    if !state.active.replace(false) {
        return;
    }
    cancel_timer(o);
    let held = state.held.take();
    let double = state.double.take();
    set_pressed(o, false, None);
    if !inside {
        o.emit(b::CANCELED, &[]);
        return;
    }
    let action = o.obj(b::ACTION);
    let only_moved = state.silent.get() && o.is_class(&SWITCH);
    if action.is_none() && !held && !only_moved {
        state_change(o)
    }
    o.emit(b::RELEASE, &[]);
    if state.tapped_twice.take() {
        o.emit(b::DOUBLE, &[]);
    }
    if held || double {
        return;
    }
    if let Some(a) = action { trigger(&a, o.clone().into()) } else { emit_click(o) }
}
pub(crate) fn click(o: &Obj, animated: bool) {
    if !o.flag(i::ENABLED) {
        return;
    }
    if o.num(i::FOCUS_POLICY) as u32 & focus::BY_CLICK != 0 {
        focus::force(o, focus::BY_MOUSE);
    }
    press(o, o.num(i::WIDTH) / 2., o.num(i::HEIGHT) / 2.);
    if animated {
        let w = o.downgrade();
        let state = o.state::<Button>().unwrap();
        let id = state.generation.get() + 1;
        state.generation.set(id);
        o.engine().after(Duration::from_millis(100), move || {
            if let Some(o) = w.upgrade()
                && o.state::<Button>().unwrap().generation.get() == id
            {
                release(&o, true)
            }
        });
    } else {
        release(o, true)
    }
}
fn bind_action(o: &Obj) {
    let connections = &o.state::<Button>().unwrap().action;
    connections.clear();
    let Some(a) = o.obj(b::ACTION) else { return };
    for (src, dest) in
        [(act::TEXT, b::TEXT), (act::ENABLED, i::ENABLED), (act::CHECKABLE, b::CHECKABLE), (act::CHECKED, b::CHECKED)]
    {
        o.set(dest, a.get(src));
        let weak = o.downgrade();
        connections.add(&a, SigId::changed(src), move |a, _| {
            if let Some(o) = weak.upgrade() {
                o.set(dest, a.get(src))
            }
        });
    }
    let weak = o.downgrade();
    connections.add(&a, act::TRIGGERED, move |_, _| {
        if let Some(o) = weak.upgrade() {
            emit_click(&o)
        }
    });
}
impl Native for Button {
    fn write_group(&self, o: &Obj, slot: Slot, value: &Value) -> bool {
        slot == b::ICON && crate::buttons::copy_icon(o, slot, value)
    }
    fn begin(&self, o: &Obj) {
        if o.is_class(&RADIO) || o.is_class(&TAB) {
            o.set(b::EXCLUSIVE, true)
        }
        if o.flag(b::EXCLUSIVE) || o.is_class(&CHECK) || o.is_class(&SWITCH) || o.is_class(&DELAY) {
            o.set(b::CHECKABLE, true)
        }
    }
    fn complete(&self, o: &Obj) {
        if o.is_class(&DELAY) {
            delaying::complete(o)
        }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if s == check::STATE && o.is_class(&CHECK) && !self.state_write.take() {
            self.state_write.set(true);
            let checked = v.number() == 2.;
            o.set_together(&[(s, v), (b::CHECKED, checked.into())]);
            return None;
        }
        if s == b::DOWN && !self.updating.take() {
            self.external_down.set(true)
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        match s {
            b::ACTION => bind_action(o),
            b::CHECKED => {
                let checked = o.flag(s);
                if o.is_class(&DELAY) {
                    delaying::checked(o, checked)
                }
                if let Some(g) = owner(o) {
                    reconcile(&g, Some(o))
                } else if checked
                    && o.flag(b::EXCLUSIVE)
                    && let Some(p) = item::parent_item(o)
                {
                    for other in item::children(&p) {
                        if other != *o
                            && other.is_class(&ABSTRACT)
                            && other.flag(b::EXCLUSIVE)
                            && owner(&other).is_none()
                        {
                            other.set(s, false)
                        }
                    }
                }
                if let Some(a) = o.obj(b::ACTION) {
                    a.set(act::CHECKED, checked)
                }
                if o.is_class(&CHECK) && (o.num(check::STATE) == 2.) != checked {
                    o.set(check::STATE, if checked { 2 } else { 0 })
                }
                if o.is_class(&SWITCH) {
                    o.set(switch::POSITION, i32::from(checked));
                    o.set(switch::VISUAL, i32::from(checked != o.flag(c::MIRRORED)))
                }
            }
            _ => {}
        }
        if s >= b::TEXT || s == i::ENABLED {
            item::update(o)
        }
    }
}
pub(crate) fn paint(o: &Obj, list: &mut DisplayList) {
    if !o.is_class(&ABSTRACT) {
        return;
    }
    if o.is_class(&DELEGATE) {
        return crate::skin::basic_row(o, list);
    }
    let r = item::local_rect(o);
    let checked = o.flag(b::CHECKED);
    let down = o.flag(b::DOWN);
    let indicator = o.is_class(&RADIO) || o.is_class(&CHECK) || o.is_class(&SWITCH);
    if crate::control::basic(o, c::BACKGROUND) || crate::control::basic(o, b::INDICATOR) {
        if indicator && let Some(part) = o.obj(b::INDICATOR).filter(|_| crate::control::basic(o, b::INDICATOR)) {
            let x = part.num(i::X) + (part.num(i::WIDTH) - 18.) / 2.;
            let radius = if o.is_class(&CHECK) { 2. } else { 9. };
            solid(list, Rect::new(x, (r.h - 18.) / 2., 18., 18.), radius, palette(o, "mid"));
            solid(list, Rect::new(x + 1., (r.h - 16.) / 2., 16., 16.), radius, palette(o, "base"));
            if checked {
                solid(list, Rect::new(x + 4., (r.h - 10.) / 2., 10., 10.), radius, palette(o, "highlight"))
            }
        } else if !indicator && (!o.is_class(&BUTTON) || !o.flag(button::FLAT) || down || checked) {
            solid(
                list,
                r,
                if o.is_class(&ROUND) { r.h / 2. } else { 2. },
                if down {
                    palette(o, "mid")
                } else if checked {
                    palette(o, "highlight")
                } else {
                    palette(o, "button")
                },
            )
        }
    }
    if crate::control::basic(o, c::CONTENT)
        && let Some(e) = host::text(o.engine())
        && o.flag(i::VISIBLE)
        && !o.string(b::TEXT).is_empty()
        && o.num(b::DISPLAY) != 0.
    {
        let layout = e.layout(&TextRequest::new(
            o.string(b::TEXT),
            o.get(c::FONT).as_font().map(|f| (*f).clone()).unwrap_or_default(),
        ));
        let size = layout.size();
        let origin = Point::new(
            if indicator { o.num(c::LEFT) + crate::parts::beside_label(o).0 } else { (r.w - size.w) / 2. },
            (r.h - size.h) / 2.,
        );
        list.cmds.push(Cmd::from(TextCmd {
            layout,
            origin,
            color: palette(o, if checked && !indicator { "highlightedText" } else { "buttonText" }),
            style: Default::default(),
            render: Default::default(),
            selection: None,
        }))
    }
}

#[derive(Default)]
struct IconFields {
    copying: Cell<bool>,
}
impl Native for IconFields {
    fn changed(&self, o: &Obj, _: Slot, _: &Value) {
        if !self.copying.get()
            && let Some(owner) = o.parent()
            && let Some(slot) = owner.ty().slot(dux_engine::Atom::new("icon"))
        {
            owner.announce(slot);
        }
    }
}

// QQuickIcon is a value. Keep the receiving group and its field observers alive.
pub(crate) fn copy_icon(o: &Obj, slot: Slot, value: &Value) -> bool {
    let Value::Object(src) = value else { return false };
    if !src.is_class(&ICON) {
        return false;
    }
    let dst = o.group(slot).unwrap();
    let fields = [icon::NAME, icon::SOURCE, icon::W, icon::H, icon::COLOR, icon::CACHE];
    let values = fields.map(|s| (s, src.get(s)));
    if values.iter().any(|(s, v)| !dst.get(*s).same(v)) {
        let state = dst.state::<IconFields>().unwrap();
        let nested = state.copying.replace(true);
        dst.set_together(&values);
        state.copying.set(nested);
        if !nested {
            o.announce(slot);
        }
    }
    true
}
