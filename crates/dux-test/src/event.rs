//! `TestEvent`: input as from a mouse, a keyboard and fingers, sent to the window an item is in.

use dux_engine::builtin::QT_OBJECT;
use dux_engine::{Engine, Error, Obj, Value, class};
use dux_quick::scene::{self, Scene};
use dux_quick::{host, item, shortcut, window};
use dux_scene::{Button, InputEvent, KeyEvent, Modifiers, Point, ScrollPhase, TouchPhase};

use crate::URI;
use crate::result::{argument, session, wait};

type R = Result<Value, Error>;

const SHIFT: u32 = Modifiers::SHIFT.0;
const CONTROL: u32 = Modifiers::CONTROL.0;
const ALT: u32 = Modifiers::ALT.0;
const META: u32 = Modifiers::META.0;
/// The keys that stand for modifiers, in the order they go down.
pub const HELD: [(u32, u32); 4] =
    [(SHIFT, 0x0100_0020), (CONTROL, 0x0100_0021), (ALT, 0x0100_0023), (META, 0x0100_0022)];

class! {
    TEST_EVENT "TestEvent": QT_OBJECT, mod test_event {
        props { DEFAULT_MOUSE_DELAY "defaultMouseDelay": Ty::Int, flag::READONLY | flag::CONSTANT => Def::Num(-1.0); }
        methods {
            "mousePress" => |o, a| { button(o, "mousePress", a, true)?; pause(o, a, 5) };
            "mouseRelease" => |o, a| { release(o, "mouseRelease", a)?; pause(o, a, 5) };
            "mouseClick" => |o, a| {
                button(o, "mouseClick", a, true)?;
                release(o, "mouseClick", a)?;
                pause(o, a, 5)
            };
            "mouseDoubleClickSequence" => |o, a| {
                button(o, "mouseDoubleClickSequence", a, true)?;
                release(o, "mouseDoubleClickSequence", a)?;
                aim("mouseDoubleClickSequence", a, 1)?.0.expect_double_click(pressed(a, 3).0);
                button(o, "mouseDoubleClickSequence", a, true)?;
                release(o, "mouseDoubleClickSequence", a)?;
                pause(o, a, 5)
            };
            "mouseMove" => mouse_move;
            "mouseWheel" => wheel;
            "touch" => touch;
            "commitTouch" => commit_touch;
            "keyPress" => |o, a| { key(o, a, true)?; keyboard_pause(o, a) };
            "keyRelease" => |o, a| { key(o, a, false)?; keyboard_pause(o, a) };
            "strokes" => strokes;
        }
    }
}

class! {
    TEST_UTIL "TestUtil": QT_OBJECT, mod test_util {
        kind: Kind::Singleton;
        props { DRAG_THRESHOLD "dragThreshold": Ty::Int, flag::READONLY | flag::CONSTANT => Def::Num(10.0); }
    }
}

pub fn register(e: &Engine) {
    e.register(URI, &[], &[("TestEvent", &TEST_EVENT), ("TestUtil", &TEST_UTIL)]);
}

/// The window, and the place in it that arguments from the second on name: the middle without any.
fn aim(what: &str, a: &[Value], x: usize) -> Result<(Scene, Point), Error> {
    let target = argument(a, x - 1).as_object();
    let is_item = target.as_ref().is_some_and(item::is_item);
    let scene = target.as_ref().and_then(|t| if is_item { scene::of(t) } else { window::scene_of(t) });
    let Some((target, scene)) = target.zip(scene) else {
        return Err(Error::new(format!("TypeError: {what} requires an Item or Window type")));
    };
    let half = |side: &str| target.get_named(side).map_or(0.0, |v| v.number()) / 2.0;
    let place = |i: usize, side: &str| argument(a, i).as_number().unwrap_or_else(|| half(side));
    let at = Point::new(place(x, "width"), place(x + 1, "height"));
    let at = if is_item { item::to_scene(&target).map(at) } else { at };
    Ok((scene, Point::new(at.x.round(), at.y.round())))
}

fn modifiers(a: &[Value], i: usize) -> Modifiers {
    Modifiers(argument(a, i).as_number().unwrap_or(0.0) as u32)
}

fn pressed(a: &[Value], i: usize) -> Button {
    argument(a, i).as_number().map_or(Button::LEFT, |n| Button(n as u32))
}

/// Waits as long as the caller asked for after an event.
fn pause(o: &Obj, a: &[Value], i: usize) -> R {
    if let Some(ms) = argument(a, i).as_number().filter(|ms| *ms > 0.0) {
        wait(o, ms)?;
    }
    Ok(Value::Undefined)
}

/// The rest of the program hears of a key before the test goes on, in Qt too. A mouse doesn't do that.
fn keyboard_pause(o: &Obj, a: &[Value]) -> R {
    _ = wait(o, argument(a, 2).as_number().unwrap_or(0.0));
    Ok(Value::Undefined)
}

fn button(o: &Obj, what: &str, a: &[Value], down: bool) -> Result<(), Error> {
    let (scene, pos) = aim(what, a, 1)?;
    let (button, modifiers, time_ms) = (pressed(a, 3), modifiers(a, 4), session(o).clock());
    scene.input(&if down {
        InputEvent::PointerPress { pos, button, modifiers, time_ms }
    } else {
        InputEvent::PointerRelease { pos, button, modifiers, time_ms }
    });
    Ok(())
}

/// The next click is far enough away not to be the second of a double one.
fn release(o: &Obj, what: &str, a: &[Value]) -> Result<(), Error> {
    button(o, what, a, false)?;
    let limit = host::platform(o.engine()).map_or(400, |p| p.double_click_ms());
    session(o).skip_double_click(u64::from(limit) + 100);
    Ok(())
}

fn mouse_move(o: &Obj, a: &[Value]) -> R {
    let (scene, pos) = aim("mouseMove", a, 1)?;
    scene.input(&InputEvent::PointerMove { pos, modifiers: modifiers(a, 5), time_ms: session(o).clock() });
    pause(o, a, 3)
}

fn wheel(o: &Obj, a: &[Value]) -> R {
    let (scene, pos) = aim("mouseWheel", a, 1)?;
    scene.input(&InputEvent::Wheel {
        pos,
        angle: Point::new(argument(a, 5).as_number().unwrap_or(0.0), argument(a, 6).as_number().unwrap_or(0.0)),
        pixels: None,
        inverted: false,
        phase: ScrollPhase::None,
        modifiers: modifiers(a, 4),
        time_ms: session(o).clock(),
    });
    pause(o, a, 7)
}

fn touch(o: &Obj, a: &[Value]) -> R {
    let session = session(o);
    let id = argument(a, 1).number() as u64;
    let mut next = session.next_fingers.borrow_mut();
    let phase = match &*argument(a, 0).text() {
        "press" => TouchPhase::Begin,
        "release" => TouchPhase::End,
        "move" => TouchPhase::Update,
        _ => {
            if let Some((_, at)) = session.fingers.borrow().get(&id) {
                next.insert(id, (TouchPhase::Update, *at));
            }
            return Ok(Value::Undefined);
        }
    };
    let (_, at) = aim("touchEvent", a, 3)?;
    next.insert(id, (phase, at));
    Ok(Value::Undefined)
}

fn commit_touch(o: &Obj, a: &[Value]) -> R {
    let session = session(o);
    let next = session.next_fingers.take();
    let (scene, _) = aim("touchEvent", a, 1)?;
    let time_ms = session.clock();
    let rests = |id: &u64, pos: &Point| session.fingers.borrow().get(id).is_some_and(|(_, at)| at == pos);
    for (id, (phase, pos)) in next.iter().filter(|(id, (p, at))| *p != TouchPhase::Update || !rests(id, at)) {
        scene.input(&InputEvent::Touch { id: *id, phase: *phase, pos: *pos, pressure: 1.0, time_ms });
    }
    scene.input(&InputEvent::TouchFrame);
    let mut fingers = session.fingers.borrow_mut();
    fingers.extend(next);
    fingers.retain(|_, (phase, _)| *phase != TouchPhase::End);
    Ok(Value::Undefined)
}

/// A key as its number or as the text it types, with that text.
fn typed(v: &Value) -> Result<(u32, String), Error> {
    let Some(text) = v.as_str() else {
        let key = v.number() as u32;
        let text = match key {
            0x0100_0000 => "\u{1b}".into(),
            0x0100_0001 => "\t".into(),
            0x0100_0002 => "\u{b}".into(),
            0x0100_0003 => "\u{8}".into(),
            0x0100_0004 | 0x0100_0005 => "\r".into(),
            _ => char::from_u32(key).map(|c| c.to_lowercase().collect()).unwrap_or_default(),
        };
        return Ok((key, text));
    };
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        (Some('\t'), None) => Ok((0x0100_0001, "\t".into())),
        (Some('\r' | '\n'), None) => Ok((0x0100_0004, "\r".into())),
        (Some(c), None) => Ok((c.to_ascii_uppercase() as u32, c.into())),
        _ => Err(Error::new(format!("A key is one character or a Qt.Key, not \"{text}\""))),
    }
}

fn key(o: &Obj, a: &[Value], down: bool) -> Result<(), Error> {
    let Some(scene) = scene::with_keyboard(o.engine()) else {
        return Err(Error::new("No window has the keyboard"));
    };
    let ((key, text), wanted, time_ms) = (typed(&argument(a, 0))?, modifiers(a, 1).0, session(o).clock());
    let send = |pressed, key, text: String, held| {
        scene.input(&InputEvent::Key(KeyEvent {
            pressed,
            key,
            text,
            modifiers: Modifiers(held),
            repeat: false,
            scan_code: 0,
            plain: 0,
            time_ms,
        }));
    };
    // A modifier's own key counts as held, both ways.
    let own = HELD.iter().find(|(_, k)| *k == key).map_or(0, |(m, _)| *m);
    let around: Vec<(u32, u32)> = HELD.into_iter().filter(|(m, _)| wanted & m != 0).collect();
    if !down {
        send(false, key, text, wanted | own);
        let mut held = wanted;
        for (modifier, key) in around.iter().rev() {
            held &= !modifier;
            send(false, *key, String::new(), held);
        }
        return Ok(());
    }
    let mut held = 0;
    for (modifier, key) in &around {
        held |= modifier;
        send(true, *key, String::new(), held);
    }
    send(true, key, text, wanted | own);
    Ok(())
}

/// The keys of a sequence, each with its modifiers.
fn strokes(o: &Obj, a: &[Value]) -> R {
    let js = o.engine().js();
    let all = shortcut::strokes(&argument(a, 0), o.engine());
    let pairs: Vec<Value> = all.iter().map(|(k, m)| js.array(&[f64::from(*k).into(), f64::from(*m).into()])).collect();
    Ok(js.array(&pairs))
}
