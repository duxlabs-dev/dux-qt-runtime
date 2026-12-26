//! `Keys` and `KeyNavigation`, and the way of a key: shortcuts first, then the item with the focus and
//! those around it until one accepts it.

use std::cell::Cell;
use std::rc::Rc;

use dux_engine::{Engine, Error, Native, Obj, SigId, Slot, Value, class};
use dux_scene::{KeyEvent, Modifiers};

use crate::focus;
use crate::item::{is_item, item as i, parent_item};
use crate::key_sequence;
use crate::scene::{Scene, input};
use crate::shortcut;

pub(crate) const KEY_ESCAPE: u32 = 0x0100_0000;
pub(crate) const KEY_TAB: u32 = 0x0100_0001;
pub(crate) const KEY_BACKTAB: u32 = 0x0100_0002;
pub(crate) const KEY_BACKSPACE: u32 = 0x0100_0003;
pub(crate) const KEY_RETURN: u32 = 0x0100_0004;
pub(crate) const KEY_ENTER: u32 = 0x0100_0005;
pub const KEY_LEFT: u32 = 0x0100_0012;
pub const KEY_UP: u32 = 0x0100_0013;
pub const KEY_RIGHT: u32 = 0x0100_0014;
pub const KEY_DOWN: u32 = 0x0100_0015;
pub(crate) const KEY_F2: u32 = 0x0100_0031;
const CTRL_OR_ALT: u32 = Modifiers::CONTROL.0 | Modifiers::ALT.0;

const NAVIGATION: [(u32, Slot, Slot); 6] = [
    (KEY_LEFT, navigation::LEFT, navigation::RIGHT),
    (KEY_RIGHT, navigation::RIGHT, navigation::LEFT),
    (KEY_UP, navigation::UP, navigation::DOWN),
    (KEY_DOWN, navigation::DOWN, navigation::UP),
    (KEY_TAB, navigation::TAB, navigation::BACKTAB),
    (KEY_BACKTAB, navigation::BACKTAB, navigation::TAB),
];

const AFTER_ITEM: f64 = 1.0;

class! {
    pub KEYS "Keys": dux_engine::builtin::QT_OBJECT, mod keys {
        kind: Kind::Abstract("Keys is only available via attached properties");
        state: |_| Rc::new(KeysState::default());
        attached: KEYS;
        defer_handlers: true;
        props {
            ENABLED "enabled": Ty::Bool, flag::FINAL => Def::Bool(true);
            FORWARD_TO "forwardTo": Ty::List("Item"), flag::FINAL;
            PRIORITY "priority": Ty::Enum("Priority"), flag::FINAL;
        }
        signals {
            PRESSED "pressed"("event");
            RELEASED "released"("event");
            SHORTCUT_OVERRIDE "shortcutOverride"("event");
            DIGIT_0 "digit0Pressed"("event");
            DIGIT_1 "digit1Pressed"("event");
            DIGIT_2 "digit2Pressed"("event");
            DIGIT_3 "digit3Pressed"("event");
            DIGIT_4 "digit4Pressed"("event");
            DIGIT_5 "digit5Pressed"("event");
            DIGIT_6 "digit6Pressed"("event");
            DIGIT_7 "digit7Pressed"("event");
            DIGIT_8 "digit8Pressed"("event");
            DIGIT_9 "digit9Pressed"("event");
            LEFT "leftPressed"("event");
            RIGHT "rightPressed"("event");
            UP "upPressed"("event");
            DOWN "downPressed"("event");
            TAB "tabPressed"("event");
            BACKTAB "backtabPressed"("event");
            ASTERISK "asteriskPressed"("event");
            NUMBER_SIGN "numberSignPressed"("event");
            ESCAPE "escapePressed"("event");
            RETURN "returnPressed"("event");
            ENTER "enterPressed"("event");
            DELETE "deletePressed"("event");
            SPACE "spacePressed"("event");
            BACK "backPressed"("event");
            CANCEL "cancelPressed"("event");
            SELECT "selectPressed"("event");
            YES "yesPressed"("event");
            NO "noPressed"("event");
            CONTEXT_1 "context1Pressed"("event");
            CONTEXT_2 "context2Pressed"("event");
            CONTEXT_3 "context3Pressed"("event");
            CONTEXT_4 "context4Pressed"("event");
            CALL "callPressed"("event");
            HANGUP "hangupPressed"("event");
            FLIP "flipPressed"("event");
            MENU "menuPressed"("event");
            VOLUME_UP "volumeUpPressed"("event");
            VOLUME_DOWN "volumeDownPressed"("event");
        }
        enums { "Priority" { BeforeItem = 0, AfterItem = 1 } }
    }
}

class! {
    pub KEY_NAVIGATION "KeyNavigation": dux_engine::builtin::QT_OBJECT, mod navigation {
        kind: Kind::Abstract("KeyNavigation is only available via attached properties");
        state: |_| Rc::new(Navigation::default());
        attached: KEY_NAVIGATION;
        props {
            LEFT "left": Ty::Object("Item"), flag::FINAL;
            RIGHT "right": Ty::Object("Item"), flag::FINAL;
            UP "up": Ty::Object("Item"), flag::FINAL;
            DOWN "down": Ty::Object("Item"), flag::FINAL;
            TAB "tab": Ty::Object("Item"), flag::FINAL;
            BACKTAB "backtab": Ty::Object("Item"), flag::FINAL;
            PRIORITY "priority": Ty::Enum("Priority"), flag::FINAL => Def::Num(1.0);
        }
        enums { "Priority" { BeforeItem = 0, AfterItem = 1 } }
    }
}

class! {
    pub KEY_EVENT "KeyEvent": dux_engine::builtin::QT_OBJECT, mod key_event {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Happened::default());
        props {
            KEY "key": Ty::Int, flag::READONLY | flag::CONSTANT | flag::FINAL;
            TEXT "text": Ty::String, flag::READONLY | flag::CONSTANT | flag::FINAL;
            MODIFIERS "modifiers": Ty::Int, flag::READONLY | flag::CONSTANT | flag::FINAL;
            IS_AUTO_REPEAT "isAutoRepeat": Ty::Bool, flag::READONLY | flag::CONSTANT | flag::FINAL;
            COUNT "count": Ty::Int, flag::READONLY | flag::CONSTANT | flag::FINAL => Def::Num(1.0);
            NATIVE_SCAN_CODE "nativeScanCode": Ty::Int, flag::READONLY | flag::CONSTANT | flag::FINAL;
            ACCEPTED "accepted": Ty::Bool, flag::FINAL;
        }
        methods { "matches" => matches_standard; }
    }
}

/// The event a `KeyEvent` was made from.
#[derive(Default)]
struct Happened(std::cell::OnceCell<KeyEvent>);

impl Native for Happened {}

#[derive(Default)]
struct KeysState {
    /// An event is on its way through this one: items that forward to each other don't go in circles.
    busy: Cell<bool>,
}

impl Native for KeysState {
    dux_engine::renew!();

    fn complete(&self, o: &Obj) {
        if let Some(to) = o.parent().filter(|p| !is_item(p)) {
            o.engine().warn(&Error::new(format!("Could not attach Keys property to:  {to}  is not an Item")));
        }
    }
}

fn matches_standard(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    let number = a.first().map_or(0.0, Value::number) as usize;
    let e = o.state::<Happened>().and_then(|h| h.0.get());
    Ok(Value::Bool(e.is_some_and(|e| key_sequence::is_standard(e, number, o.engine()))))
}

fn event(o: &Obj, e: &KeyEvent) -> Obj {
    let ev = Obj::of(o.engine(), &KEY_EVENT);
    ev.set_quiet(key_event::KEY, f64::from(e.key));
    ev.set_quiet(key_event::TEXT, Value::str(&e.text));
    ev.set_quiet(key_event::MODIFIERS, f64::from(e.modifiers.0));
    ev.set_quiet(key_event::IS_AUTO_REPEAT, e.repeat);
    ev.set_quiet(key_event::NATIVE_SCAN_CODE, f64::from(e.scan_code));
    if let Some(h) = ev.state::<Happened>() {
        let _ = h.0.set(e.clone());
    }
    ev
}

fn named(key: u32) -> Option<SigId> {
    use keys::*;
    Some(match key {
        48 => DIGIT_0,
        49 => DIGIT_1,
        50 => DIGIT_2,
        51 => DIGIT_3,
        52 => DIGIT_4,
        53 => DIGIT_5,
        54 => DIGIT_6,
        55 => DIGIT_7,
        56 => DIGIT_8,
        57 => DIGIT_9,
        KEY_LEFT => LEFT,
        KEY_RIGHT => RIGHT,
        KEY_UP => UP,
        KEY_DOWN => DOWN,
        KEY_TAB => TAB,
        KEY_BACKTAB => BACKTAB,
        42 => ASTERISK,
        35 => NUMBER_SIGN,
        KEY_ESCAPE => ESCAPE,
        KEY_RETURN => RETURN,
        KEY_ENTER => ENTER,
        0x0100_0007 => DELETE,
        32 => SPACE,
        0x0100_0061 => BACK,
        0x0102_0001 => CANCEL,
        0x0101_0000 => SELECT,
        0x0101_0001 => YES,
        0x0101_0002 => NO,
        0x0110_0000 => CONTEXT_1,
        0x0110_0001 => CONTEXT_2,
        0x0110_0002 => CONTEXT_3,
        0x0110_0003 => CONTEXT_4,
        0x0110_0004 => CALL,
        0x0110_0005 => HANGUP,
        0x0110_0006 => FLIP,
        0x0100_0055 => MENU,
        0x0100_0072 => VOLUME_UP,
        0x0100_0070 => VOLUME_DOWN,
        _ => return None,
    })
}

/// What gets the keys: nothing here while a popup has them.
fn key_item(s: &Scene) -> Option<Obj> {
    s.focus_item().filter(|_| !s.grabbed())
}

pub(crate) fn deliver(s: &Scene, e: &KeyEvent) -> bool {
    if e.pressed && !overrides(s, e) && shortcut::deliver(&s.shortcut_window(), e) {
        return true;
    }
    let mut at = key_item(s);
    while let Some(o) = at {
        if offer(&o, e) {
            return true;
        }
        at = parent_item(&o);
    }
    false
}

/// The window lost the keyboard: a chord that was begun is over.
pub(crate) fn let_go(s: &Scene) {
    shortcut::forget(s.engine());
}

/// Whether an item wants the key for itself, though a shortcut has it.
fn overrides(s: &Scene, e: &KeyEvent) -> bool {
    let mut at = key_item(s);
    while let Some(o) = at {
        if let Some(k) =
            o.attached_if(&KEYS).filter(|k| k.flag(keys::ENABLED) && k.is_listened(keys::SHORTCUT_OVERRIDE))
            && emit(&k, keys::SHORTCUT_OVERRIDE, e, false)
        {
            return true;
        }
        if input(&o).is_some_and(|i| i.overrides_shortcut(&o, e)) {
            return true;
        }
        at = parent_item(&o);
    }
    false
}

fn emit(k: &Obj, signal: SigId, e: &KeyEvent, accepted: bool) -> bool {
    let ev = event(k, e);
    ev.set_quiet(key_event::ACCEPTED, accepted);
    k.emit(signal, &[Value::Object(ev.clone())]);
    ev.flag(key_event::ACCEPTED)
}

/// Gives a key to one item: to its attached handlers and to itself.
fn offer(o: &Obj, e: &KeyEvent) -> bool {
    if attached(o, e, false) || input(o).is_some_and(|i| i.key(o, e)) || attached(o, e, true) {
        return true;
    }
    if !e.pressed || o.is_destroyed() || e.modifiers.0 & CTRL_OR_ALT != 0 {
        return false;
    }
    let stops = o.flag(i::ACTIVE_FOCUS_ON_TAB) || crate::scene::of(o).is_some_and(|s| s.content() == o);
    match e.key {
        KEY_BACKTAB => stops && focus::step(o, false),
        KEY_TAB => stops && focus::step(o, !e.modifiers.contains(Modifiers::SHIFT)),
        _ => false,
    }
}

fn attached(o: &Obj, e: &KeyEvent, after: bool) -> bool {
    let is = |a: &Obj, slot| (a.num(slot) == AFTER_ITEM) == after;
    if let Some(n) = o.attached_if(&KEY_NAVIGATION).filter(|n| is(n, navigation::PRIORITY))
        && navigate(&n, e)
    {
        return true;
    }
    o.attached_if(&KEYS).filter(|k| is(k, keys::PRIORITY)).is_some_and(|k| handle(&k, e))
}

fn handle(k: &Obj, e: &KeyEvent) -> bool {
    let Some(state) = k.state::<KeysState>().filter(|s| k.flag(keys::ENABLED) && !s.busy.get()) else { return false };
    state.busy.set(true);
    let used = forward(k, e) || tell(k, e);
    state.busy.set(false);
    used
}

fn forward(k: &Obj, e: &KeyEvent) -> bool {
    let Value::List(to) = k.get(keys::FORWARD_TO) else { return false };
    to.to_vec().iter().any(|o| !o.is_destroyed() && o.flag(i::VISIBLE) && offer(o, e))
}

fn tell(k: &Obj, e: &KeyEvent) -> bool {
    if !e.pressed {
        return k.is_listened(keys::RELEASED) && emit(k, keys::RELEASED, e, false);
    }
    if named(e.key).is_some_and(|s| k.is_listened(s) && emit(k, s, e, true)) {
        return true;
    }
    k.is_listened(keys::PRESSED) && emit(k, keys::PRESSED, e, false)
}

#[derive(Default)]
struct Navigation {
    /// Bits by slot of what was set, not derived from the way back.
    set: Cell<u32>,
    deriving: Cell<bool>,
}

fn bit(slot: Slot) -> u32 {
    1 << (slot - navigation::LEFT)
}

impl Native for Navigation {
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if self.deriving.get() {
            return;
        }
        let Some((_, _, back)) = NAVIGATION.iter().find(|(_, s, _)| *s == slot) else { return };
        self.set.set(self.set.get() | bit(slot));
        let (Some(me), Some(other)) = (o.parent(), o.obj(slot)) else { return };
        let there = other.attached(&KEY_NAVIGATION);
        let Some(state) = there.state::<Self>().filter(|s| s.set.get() & bit(*back) == 0) else { return };
        state.deriving.set(true);
        there.set(*back, Value::Object(me));
        state.deriving.set(false);
    }
}

fn navigate(n: &Obj, e: &KeyEvent) -> bool {
    let Some(&(_, slot, _)) = NAVIGATION.iter().find(|(k, ..)| *k == e.key) else { return false };
    let mirrored = n.parent().is_some_and(|o| crate::attached::mirrored(&o));
    let slot = match slot {
        navigation::LEFT if mirrored => navigation::RIGHT,
        navigation::RIGHT if mirrored => navigation::LEFT,
        slot => slot,
    };
    let Some(first) = n.obj(slot) else { return false };
    if !e.pressed {
        return true;
    }
    let reason = match slot {
        navigation::RIGHT | navigation::DOWN | navigation::TAB => focus::TAB,
        _ => focus::BACKTAB,
    };
    // On past the ones that can't have the focus, in the same direction.
    let mut seen = Vec::new();
    let mut at = Some(first);
    while let Some(o) = at.filter(|o| !seen.contains(o)) {
        if o.flag(i::VISIBLE) && o.flag(i::ENABLED) {
            focus::force(&o, reason);
            break;
        }
        at = o.attached_if(&KEY_NAVIGATION).and_then(|n| n.obj(slot));
        seen.push(o);
    }
    true
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Keys", &KEYS), ("KeyNavigation", &KEY_NAVIGATION), ("KeyEvent", &KEY_EVENT)]);
}

#[test]
fn connections_can_target_keys_on_another_item() {
    let o = crate::fixture::create(
        "import QtQuick\nItem {
        Item { id: field }
        Connections {
            id: listener
            target: field.Keys
            function onPressed(event) {}
        }
        property bool ok: listener.target.enabled
    }",
    );
    assert!(o.get_named("ok").unwrap().truthy());
}
