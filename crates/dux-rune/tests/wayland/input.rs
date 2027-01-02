use std::cell::{Cell, RefCell};
use std::io::Read;
use std::rc::Rc;
use std::time::Duration;

use dux_scene::*;
use wayland_protocols::wp::cursor_shape::v1::server::wp_cursor_shape_device_v1::Shape;
use wayland_protocols::wp::text_input::zv3::server::zwp_text_input_v3::ContentPurpose;
use wayland_protocols::xdg::shell::server::xdg_toplevel::State;
use wayland_server::Resource;
use wayland_server::protocol::wl_data_device_manager::DndAction;
use wayland_server::protocol::wl_pointer::{Axis, AxisSource};

use super::client::{Case, Step, Test, View, run};
use super::server::{Options, Server};
use super::toplevels::{Kept, shown, step, wait};

pub const CASES: &[Case] = &[
    ("the_pointer_reaches_the_content", the_pointer_reaches_the_content),
    ("cursor_changes_on_enter", cursor_changes_on_enter),
    ("a_hidden_window_releases_its_cursor", a_hidden_window_releases_its_cursor),
    ("wheels_and_touchpads_scroll", wheels_and_touchpads_scroll),
    ("the_title_bar_works", the_title_bar_works),
    ("keys_by_layout", keys_by_layout),
    ("held_keys_repeat", held_keys_repeat),
    ("focus_goes_with_the_keyboard", focus_goes_with_the_keyboard),
    ("focus_outlives_the_keyboard", focus_outlives_the_keyboard),
    ("modifiers_go_with_the_keyboard", modifiers_go_with_the_keyboard),
    ("a_key_follows_the_focus", a_key_follows_the_focus),
    ("a_press_comes_before_the_focus", a_press_comes_before_the_focus),
    ("focus_goes_with_a_keyboard_that_left", focus_goes_with_a_keyboard_that_left),
    ("fingers_touch_and_pinch", fingers_touch_and_pinch),
    ("devices_that_go_let_go_of_the_window", devices_that_go_let_go_of_the_window),
    ("a_seat_that_goes_lets_go_of_the_window", a_seat_that_goes_lets_go_of_the_window),
    ("input_methods_compose", input_methods_compose),
    ("copies_and_pastes", copies_and_pastes),
    ("pastes_without_waiting_for_the_other_program", pastes_without_waiting_for_the_other_program),
    ("takes_a_drop", takes_a_drop),
    ("starts_a_drag", starts_a_drag),
    ("a_finger_starts_a_drag", a_finger_starts_a_drag),
    ("drags_end_with_the_program_on_the_other_side", drags_end_with_the_program_on_the_other_side),
];

pub const LEFT: u32 = 0x110;
const RIGHT: u32 = 0x111;
pub fn open(v: &Kept, title: &'static str) -> Step {
    let v = v.clone();
    step("open", move |t| v.set(t.open(Test::spec(title))))
}

/// A step that is done once.
pub fn act(v: &Kept, what: &'static str, mut f: impl FnMut(&Test, &View) + 'static) -> Step {
    let v = v.clone();
    step(what, move |t| {
        f(t, &v.get());
        true
    })
}

pub fn until(v: &Kept, what: &'static str, f: impl Fn(&Test, &View) -> bool + 'static) -> Step {
    let v = v.clone();
    step(what, move |t| f(t, &v.get()))
}

/// Waits for as many inputs, and takes them.
pub fn hears(v: &Kept, what: &'static str, count: usize, f: impl Fn(&[InputEvent]) + 'static) -> Step {
    let v = v.clone();
    step(what, move |_| {
        let v = v.get();
        if v.inputs.borrow().len() < count {
            return false;
        }
        f(&v.inputs.take());
        true
    })
}

fn pos_of(e: &InputEvent) -> Point {
    match e {
        InputEvent::PointerMove { pos, .. }
        | InputEvent::PointerPress { pos, .. }
        | InputEvent::PointerRelease { pos, .. }
        | InputEvent::Wheel { pos, .. }
        | InputEvent::Touch { pos, .. }
        | InputEvent::Pinch { pos, .. } => *pos,
        other => panic!("no place in {other:?}"),
    }
}

fn the_pointer_reaches_the_content(name: &str) {
    let v = Kept::default();
    let cursors = |t: &Test| t.server.get().devices.cursors.iter().map(|c| c.1).collect::<Vec<_>>();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "point and click", |t, v| {
                v.window().set_cursor(CursorShape(4));
                let mut s = t.server.get();
                s.point("one", 10.0, 20.0);
                s.motion(5, 30.5, 40.25);
                s.button(6, LEFT, true);
                s.button(7, LEFT, false);
                s.button(8, 0x113, true);
                s.button(9, 0x113, false);
            }),
            hears(&v, "all of it arrives", 6, |e| {
                assert_eq!(pos_of(&e[0]), Point::new(10.0, 20.0));
                assert_eq!(pos_of(&e[1]), Point::new(30.5, 40.25));
                assert!(matches!(e[2], InputEvent::PointerPress { button: Button::LEFT, time_ms: 6, .. }), "{e:?}");
                assert!(matches!(e[3], InputEvent::PointerRelease { button: Button::LEFT, time_ms: 7, .. }), "{e:?}");
                assert!(matches!(e[4], InputEvent::PointerPress { button: Button::BACK, .. }), "{e:?}");
            }),
            until(&v, "the cursor was set on the way in", move |t, _| cursors(t) == [Some(Shape::Text)]),
            act(&v, "hide it, and change it", |_, v| {
                v.window().set_cursor(CursorShape(10));
                v.window().set_cursor(CursorShape(13));
            }),
            until(&v, "the cursor follows", move |t, _| cursors(t)[1..] == [None, Some(Shape::Pointer)]),
            act(&v, "leave with a button down", |t, _| {
                let mut s = t.server.get();
                s.button(20, LEFT, true);
                let (serial, wl) = (s.next(), s.wl("one"));
                s.devices.pointer.as_ref().unwrap().leave(serial, &wl);
            }),
            hears(&v, "the press is off first", 3, |e| {
                assert_eq!(e[1..], [InputEvent::PointerCancel, InputEvent::PointerLeave]);
            }),
        ],
    );
}

fn wheels_and_touchpads_scroll(name: &str) {
    let v = Kept::default();
    let parts = |e: &InputEvent| match e {
        InputEvent::Wheel { angle, pixels, phase, inverted, .. } => (*angle, *pixels, *phase, *inverted),
        other => panic!("not a wheel: {other:?}"),
    };
    let p = Point::new;
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "point", |t, _| {
                t.server.get().point("one", 10.0, 20.0);
            }),
            hears(&v, "the pointer is there", 1, |_| {}),
            act(&v, "a notch, a part of one across, and two fingers twice", |t, _| {
                let s = t.server.get();
                let w = s.devices.pointer.as_ref().unwrap();
                w.axis_source(AxisSource::Wheel);
                w.axis_value120(Axis::VerticalScroll, 120);
                w.axis(1, Axis::VerticalScroll, 15.0);
                w.frame();
                w.axis_source(AxisSource::Wheel);
                w.axis_value120(Axis::HorizontalScroll, -30);
                w.axis(2, Axis::HorizontalScroll, -3.75);
                w.frame();
                w.axis_source(AxisSource::Finger);
                w.axis(3, Axis::VerticalScroll, 5.0);
                w.axis(3, Axis::HorizontalScroll, -1.0);
                w.frame();
                w.axis_source(AxisSource::Finger);
                w.axis(4, Axis::VerticalScroll, 2.5);
                w.frame();
                w.axis_source(AxisSource::Finger);
                w.axis_stop(5, Axis::VerticalScroll);
                w.frame();
                for time in [6, 7, 8] {
                    w.axis_source(AxisSource::Finger);
                    w.axis(time, Axis::VerticalScroll, 0.3);
                    w.frame();
                }
            }),
            hears(&v, "each as Qt has it, in whole pixels that add up until the fingers lift", 13, move |e| {
                use ScrollPhase as S;
                assert_eq!(parts(&e[0]), (p(0.0, -120.0), Some(p(0.0, -15.0)), S::None, false));
                assert_eq!(parts(&e[1]), (p(30.0, 0.0), Some(p(4.0, 0.0)), S::None, false));
                assert!(e[2..4].iter().all(|e| parts(e).2 == S::Begin));
                assert_eq!(parts(&e[4]), (p(12.0, -60.0), Some(p(1.0, -5.0)), S::Update, false));
                assert_eq!(parts(&e[5]), (p(0.0, -30.0), Some(p(0.0, -3.0)), S::Update, false));
                assert!(e[6..8].iter().all(|e| parts(e).2 == S::End));
                assert!(e[8..10].iter().all(|e| parts(e).2 == S::Begin));
                let slow = e[10..13].iter().map(|e| (parts(e).0.y, parts(e).1.unwrap().y)).collect::<Vec<_>>();
                assert_eq!(slow, [(-4.0, 0.0), (-4.0, -1.0), (-4.0, 0.0)]);
            }),
        ],
    );
}

fn the_title_bar_works(name: &str) {
    let v = Kept::default();
    let grabs = |t: &Test| t.server.get().window().unwrap().grabs.clone();
    let wishes = |t: &Test| t.server.get().window().unwrap().wishes.clone();
    run(
        name,
        Options { decorations: false, ..Options::default() },
        vec![
            open(&v, "one"),
            shown(&v),
            // The frame takes 4 at the sides and 30 at the top of 308 by 234.
            act(&v, "from the bar to the content and back", |t, _| {
                let mut s = t.server.get();
                s.point("one", 100.0, 15.0);
                s.motion(1, 104.0, 40.0);
                s.motion(2, 100.0, 1.0);
            }),
            hears(&v, "the content hears of its own part only", 2, |e| {
                assert_eq!(pos_of(&e[0]), Point::new(100.0, 10.0));
                assert_eq!(e[1], InputEvent::PointerLeave);
            }),
            until(&v, "edges have cursors", |t, _| {
                t.server.get().devices.cursors.last().is_some_and(|c| c.1 == Some(Shape::NsResize))
            }),
            act(&v, "press an edge, the bar twice, and its menu", |t, _| {
                let mut s = t.server.get();
                s.button(3, LEFT, true);
                s.button(4, LEFT, false);
                s.motion(5, 100.0, 15.0);
                s.button(100, LEFT, true);
                s.button(110, LEFT, false);
                s.button(200, LEFT, true);
                s.button(210, LEFT, false);
                s.button(900, RIGHT, true);
                s.button(910, RIGHT, false);
            }),
            until(&v, "the compositor is asked", move |t, _| grabs(t).len() == 3),
            act(&v, "for the right things", move |t, v| {
                let asked = grabs(t).iter().map(|g| (g.0, g.2)).collect::<Vec<_>>();
                assert_eq!(asked, [("resize", 1), ("move", 0), ("menu", 0)]);
                assert_eq!(wishes(t), ["maximized"]);
                assert!(v.inputs.borrow().is_empty());
            }),
            act(&v, "press close, slip off, and press again", |t, v| {
                assert!(!v.heard(&WindowEvent::CloseRequested));
                let mut s = t.server.get();
                s.motion(1000, 290.0, 15.0);
                s.button(1001, LEFT, true);
                s.motion(1002, 250.0, 15.0);
                s.button(1003, LEFT, false);
                s.motion(1004, 215.0, 15.0);
                s.button(1005, LEFT, true);
                s.button(1006, LEFT, false);
            }),
            until(&v, "the window is minimized", move |t, _| wishes(t).last() == Some(&"minimized")),
            act(&v, "now close it", |t, v| {
                assert!(!v.heard(&WindowEvent::CloseRequested));
                let mut s = t.server.get();
                s.motion(1010, 290.0, 15.0);
                s.button(1011, LEFT, true);
                s.button(1012, LEFT, false);
            }),
            until(&v, "the window is asked to close", |_, v| v.heard(&WindowEvent::CloseRequested)),
        ],
    );
}

fn key_of(e: &InputEvent) -> (bool, u32, &str, u32) {
    match e {
        InputEvent::Key(k) => (k.pressed, k.key, &k.text, k.modifiers.0),
        other => panic!("not a key: {other:?}"),
    }
}

fn keys_by_layout(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "type in two layouts", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.key(1, 30, true);
                s.key(2, 30, false);
                s.key(3, 42, true);
                s.hold(1, 0);
                s.key(4, 30, true);
                s.key(5, 30, false);
                s.key(6, 15, true);
                s.key(7, 15, false);
                s.key(8, 42, false);
                s.hold(0, 1);
                s.key(9, 46, true);
                s.key(10, 46, false);
                s.hold(4, 1);
                s.key(11, 46, true);
                s.key(12, 46, false);
                s.hold(0, 0);
                s.key(13, 96, true);
                s.key(14, 96, false);
            }),
            hears(&v, "Qt's numbers and texts", 14, |e| {
                assert_eq!(key_of(&e[0]), (true, 0x41, "a", 0));
                assert_eq!(key_of(&e[1]), (false, 0x41, "a", 0));
                assert_eq!(key_of(&e[2]), (true, 0x0100_0020, "", Modifiers::SHIFT.0));
                assert_eq!(key_of(&e[3]), (true, 0x41, "A", Modifiers::SHIFT.0));
                assert_eq!(key_of(&e[5]), (true, 0x0100_0002, "", Modifiers::SHIFT.0));
                assert_eq!(key_of(&e[7]), (false, 0x0100_0020, "", 0));
                assert_eq!(key_of(&e[8]), (true, 0x421, "с", 0));
                // Ctrl+C is where C is on the layout that has one.
                assert_eq!(key_of(&e[10]), (true, 0x43, "\u{3}", Modifiers::CONTROL.0));
                assert_eq!(key_of(&e[12]), (true, 0x0100_0005, "\r", Modifiers::KEYPAD.0));
                assert!(matches!(&e[0], InputEvent::Key(k) if k.scan_code == 38 && k.time_ms == 1));
            }),
        ],
    );
}

fn held_keys_repeat(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "hold a key", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.key(1, 42, true);
                s.key(1, 30, true);
            }),
            hears(&v, "it comes again and again", 8, |e| {
                let keys: Vec<_> = e[1..8]
                    .iter()
                    .map(|e| match e {
                        InputEvent::Key(k) => (k.pressed, k.repeat),
                        other => panic!("not a key: {other:?}"),
                    })
                    .collect();
                let (up, down) = ((false, true), (true, true));
                assert_eq!(keys, [(true, false), up, down, up, down, up, down]);
            }),
            act(&v, "let go", |t, _| t.server.get().key(1, 30, false)),
            until(&v, "the release arrived", |_, v| {
                let mut inputs = v.inputs.borrow_mut();
                let release = inputs.iter().position(
                    |event| matches!(event, InputEvent::Key(k) if k.scan_code == 38 && !k.pressed && !k.repeat),
                );
                let Some(i) = release else { return false };
                inputs.drain(..=i);
                true
            }),
            wait(Duration::from_millis(200)),
            act(&v, "it stopped", |_, v| assert!(v.inputs.borrow().is_empty())),
        ],
    );
}

fn focus_goes_with_the_keyboard(name: &str) {
    let (a, b) = (Kept::default(), Kept::default());
    let (one, two) = (a.clone(), b.clone());
    let state = |s| move |t: &Test, _: &View| t.apps.borrow().contains(&AppEvent::ApplicationStateChanged(s));
    run(
        name,
        Options::default(),
        vec![
            open(&a, "one"),
            open(&b, "two"),
            shown(&b),
            act(&a, "focus the first", |t, _| t.server.get().focus("one")),
            until(&a, "it is active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            until(&a, "and so is the program", state(ApplicationState::Active)),
            act(&a, "go on to the second", |t, _| {
                t.apps.borrow_mut().clear();
                let mut s = t.server.get();
                s.unfocus("one");
                s.focus("two");
            }),
            until(&b, "it is active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            step("the program was so all along", move |t| {
                assert!(one.get().heard(&WindowEvent::ActiveChanged(false)));
                assert!(!two.get().heard(&WindowEvent::ActiveChanged(false)));
                assert!(!t.apps.borrow().iter().any(|e| matches!(e, AppEvent::ApplicationStateChanged(_))));
                t.server.get().unfocus("two");
                true
            }),
            until(&b, "until nothing has the focus", state(ApplicationState::Inactive)),
        ],
    );
}

/// sway takes the focus back before the last keyboard goes, and Qt's window is inactive until one is there again.
fn focus_goes_with_a_keyboard_that_left(name: &str) {
    let v = Kept::default();
    let told = |on: bool, times: usize| {
        move |_: &Test, v: &View| {
            v.events.borrow().iter().filter(|e| **e == WindowEvent::ActiveChanged(on)).count() == times
        }
    };
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "the compositor activates it", |t, _| {
                t.server.get().configure("one", (0, 0), &[State::Activated]);
            }),
            act(&v, "type into it", |t, _| t.server.get().focus("one")),
            until(&v, "it is active", told(true, 1)),
            act(&v, "unplug the keyboard", |t, _| {
                let mut s = t.server.get();
                s.unfocus("one");
                s.plug_keyboard(false);
            }),
            until(&v, "it isn't active any more", told(false, 1)),
            act(&v, "a new size changes nothing", |t, _| {
                t.server.get().configure("one", (500, 400), &[State::Activated]);
            }),
            until(&v, "it has the size", |_, v| v.events.borrow().iter().any(|e| matches!(e, WindowEvent::Resized(_)))),
            act(&v, "plug it in again", move |t, v| {
                assert!(told(true, 1)(t, v));
                t.server.get().plug_keyboard(true);
            }),
            until(&v, "the program took it", |t, _| t.server.get().devices.keyboard.is_some()),
            act(&v, "type again", |t, _| t.server.get().focus("one")),
            until(&v, "it is active again", told(true, 2)),
        ],
    );
}

fn focus_outlives_the_keyboard(name: &str) {
    let v = Kept::default();
    let lost = |v: &View| v.heard(&WindowEvent::ActiveChanged(false));
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "type into it", |t, _| t.server.get().focus("one")),
            until(&v, "it is active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            act(&v, "unplug the keyboard", |t, _| t.server.get().plug_keyboard(false)),
            wait(Duration::from_millis(50)),
            act(&v, "plug it in again", move |t, v| {
                assert!(!lost(v));
                t.server.get().plug_keyboard(true);
            }),
            until(&v, "the program took it", |t, _| t.server.get().devices.keyboard.is_some()),
            wait(Duration::from_millis(50)),
            act(&v, "type and leave", move |t, v| {
                assert!(!lost(v));
                let mut s = t.server.get();
                s.focus("one");
                s.unfocus("one");
            }),
            until(&v, "now it isn't active", move |_, v| lost(v)),
        ],
    );
}

fn modifiers_go_with_the_keyboard(name: &str) {
    let v = Kept::default();
    let pressed_with = |v: &View| {
        v.inputs.borrow().iter().find_map(|e| match e {
            InputEvent::PointerPress { modifiers, .. } => Some(*modifiers),
            _ => None,
        })
    };
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "unplug the keyboard with Control down, and click", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.hold(4, 0);
                s.plug_keyboard(false);
                s.point("one", 10.0, 20.0);
                s.button(5, LEFT, true);
            }),
            until(&v, "the click arrives", move |_, v| pressed_with(v).is_some()),
            act(&v, "without Control", move |_, v| assert_eq!(pressed_with(v), Some(Modifiers::NONE))),
        ],
    );
}

fn a_key_follows_the_focus(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "enter and type together", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.key(1, 30, true);
                s.key(2, 30, false);
            }),
            hears(&v, "the first letter arrived", 2, |e| assert_eq!(key_of(&e[0]).2, "a")),
            act(&v, "already active", |_, v| assert_eq!(v.pressed_active.get(), Some(true))),
        ],
    );
}

/// A compositor moves the keyboard to a window that is clicked and then hands on the press.
fn a_press_comes_before_the_focus(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "click it", |t, _| {
                let mut s = t.server.get();
                s.point("one", 10.0, 10.0);
                s.focus("one");
                s.button(1, LEFT, true);
                s.button(2, LEFT, false);
            }),
            until(&v, "it is active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            act(&v, "the press came first", |_, v| assert_eq!(v.pressed_active.get(), Some(false))),
        ],
    );
}

fn fingers_touch_and_pinch(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "two fingers", |t, _| {
                let mut s = t.server.get();
                let (serial, wl) = (s.next(), s.wl("one"));
                let touch = s.devices.touch.as_ref().unwrap();
                touch.down(serial, 1, &wl, 0, 10.0, 11.0);
                touch.down(serial, 1, &wl, 1, 20.0, 21.0);
                touch.frame();
                touch.motion(2, 1, 22.0, 23.0);
                touch.up(serial, 3, 0);
                touch.frame();
                touch.cancel();
            }),
            hears(&v, "are told apart", 8, |e| {
                let got: Vec<_> = e
                    .iter()
                    .map(|e| match e {
                        InputEvent::Touch { id, phase, pos, .. } => Some((*id, *phase, pos.x)),
                        InputEvent::TouchFrame => None,
                        other => panic!("not a touch: {other:?}"),
                    })
                    .collect();
                use TouchPhase as T;
                let want = [
                    Some((0, T::Begin, 10.0)),
                    Some((1, T::Begin, 20.0)),
                    None,
                    Some((1, T::Update, 22.0)),
                    Some((0, T::End, 10.0)),
                    None,
                    Some((1, T::Cancel, 22.0)),
                    None,
                ];
                assert_eq!(got, want);
            }),
            act(&v, "a pinch on the touchpad", |t, _| {
                let mut s = t.server.get();
                s.point("one", 50.0, 60.0);
                let (serial, wl) = (s.next(), s.wl("one"));
                let pinch = s.devices.pinch.as_ref().unwrap();
                pinch.begin(serial, 1, &wl, 2);
                pinch.update(2, 0.0, 0.0, 1.5, 10.0);
                pinch.update(3, 0.0, 0.0, 2.0, 5.0);
                pinch.end(serial, 4, 0);
            }),
            hears(&v, "adds up", 5, |e| {
                let got = |i: usize| match &e[i] {
                    InputEvent::Pinch { phase, scale, rotation, .. } => (*phase, *scale, *rotation),
                    other => panic!("not a pinch: {other:?}"),
                };
                assert_eq!(got(1), (TouchPhase::Begin, 1.0, 0.0));
                assert_eq!(got(2), (TouchPhase::Update, 1.5, 10.0));
                assert_eq!(got(3), (TouchPhase::Update, 2.0, 15.0));
                assert_eq!(got(4), (TouchPhase::End, 2.0, 15.0));
            }),
        ],
    );
}

fn devices_that_go_let_go_of_the_window(name: &str) {
    lets_go(name, Server::unplug_all_but_the_keyboard);
}

fn a_seat_that_goes_lets_go_of_the_window(name: &str) {
    lets_go(name, Server::unplug_the_seat);
}

/// The protocol promises no leave and no cancel for a device that is taken away.
fn lets_go(name: &str, unplug: fn(&mut Server)) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "hold a button and put a finger down", |t, _| {
                let mut s = t.server.get();
                s.point("one", 50.0, 60.0);
                s.button(1, LEFT, true);
                let (serial, wl) = (s.next(), s.wl("one"));
                let touch = s.devices.touch.as_ref().unwrap();
                touch.down(serial, 2, &wl, 0, 10.0, 11.0);
                touch.frame();
            }),
            hears(&v, "both arrive", 4, |e| {
                assert!(matches!(e[1], InputEvent::PointerPress { .. }), "{e:?}");
                assert!(matches!(e[2], InputEvent::Touch { phase: TouchPhase::Begin, .. }), "{e:?}");
            }),
            act(&v, "unplug them", move |t, _| unplug(&mut t.server.get())),
            hears(&v, "both are over", 4, |e| {
                assert!(matches!(e[..2], [InputEvent::PointerCancel, InputEvent::PointerLeave]), "{e:?}");
                assert!(matches!(e[2], InputEvent::Touch { id: 0, phase: TouchPhase::Cancel, .. }), "{e:?}");
                assert!(matches!(e[3], InputEvent::TouchFrame), "{e:?}");
            }),
        ],
    );
}

fn editing(text: &str, cursor: usize) -> ImeState {
    ImeState {
        caret: Rect::new(5.0, 6.0, 1.0, 14.0),
        hints: 0x20_0000,
        text: text.into(),
        cursor,
        anchor: cursor,
        composing: false,
    }
}

fn input_methods_compose(name: &str) {
    let v = Kept::default();
    let ime = |e: &InputEvent| match e {
        InputEvent::Ime(e) => e.clone(),
        other => panic!("not from an input method: {other:?}"),
    };
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "edit text", |t, v| {
                v.window().set_ime(Some(editing("mail", 4)));
                let mut s = t.server.get();
                s.focus("one");
                s.devices.input.as_ref().unwrap().enter(&s.wl("one"));
            }),
            until(&v, "the compositor knows the field", |t, _| t.server.get().devices.text.commits == 1),
            act(&v, "and all about it", |t, v| {
                {
                    let s = t.server.get();
                    let x = &s.devices.text;
                    assert!(x.on);
                    assert_eq!(x.around, ("mail".into(), 4, 4));
                    assert_eq!((x.purpose, x.caret), (Some(ContentPurpose::Email), [5, 6, 1, 14]));
                    let i = s.devices.input.as_ref().unwrap();
                    i.preedit_string(Some("にほ".into()), 6, 6);
                    i.done(1);
                    i.delete_surrounding_text(2, 0);
                    i.commit_string(Some("日本".into()));
                    i.done(1);
                }
                v.window().set_ime(Some(editing("mail", 4)));
            }),
            hears(&v, "it composes, deletes and commits", 4, move |e| {
                assert_eq!(ime(&e[0]), ImeEvent::Preedit { text: "にほ".into(), caret: Some(6) });
                assert_eq!(ime(&e[1]), ImeEvent::Preedit { text: String::new(), caret: None });
                assert_eq!(ime(&e[2]), ImeEvent::Delete { before: 2, after: 0 });
                assert_eq!(ime(&e[3]), ImeEvent::CommitWithCursor("日本".into()));
            }),
            act(&v, "a dead key and a letter", |t, _| {
                let mut s = t.server.get();
                s.key(1, 40, true);
                s.key(2, 40, false);
                s.key(3, 30, true);
                s.key(4, 30, false);
            }),
            until(&v, "something was typed", |_, v| !v.inputs.borrow().is_empty()),
            act(&v, "both are one", move |_, v| {
                assert_eq!(ime(&v.inputs.borrow()[0]), ImeEvent::Commit("á".into()));
                assert_eq!(v.inputs.borrow().len(), 1);
                v.window().set_ime(None);
            }),
            until(&v, "it is off again", |t, _| !t.server.get().devices.text.on),
        ],
    );
}

fn read(fd: std::os::fd::OwnedFd) -> String {
    let mut text = String::new();
    std::fs::File::from(fd).read_to_string(&mut text).expect("text");
    text
}

fn copies_and_pastes(name: &str) {
    let v = Kept::default();
    let reader = Rc::new(RefCell::new(None));
    let read_it = reader.clone();
    let news = Rc::new(Cell::new(None));
    let at_key = news.clone();
    let changed = |t: &Test| t.apps.borrow().contains(&AppEvent::ClipboardChanged);
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "press a key, which copying needs", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.key(1, 30, true);
                s.key(2, 30, false);
            }),
            hears(&v, "the key", 2, |_| {}),
            act(&v, "copy", |t, _| {
                let c = t.platform.clipboard(ClipboardKind::Clipboard);
                c.set(vec![("text/plain".into(), b"mine".to_vec()), ("text/html".into(), b"<b>".to_vec())]);
                assert_eq!((c.text(), c.formats().len()), ("mine".into(), 2));
                t.platform.clipboard(ClipboardKind::Selection).set_text("marked");
            }),
            until(&v, "the compositor has it", |t, _| {
                let s = t.server.get();
                s.devices.selection.is_some() && s.devices.primary_selection.is_some()
            }),
            act(&v, "another program pastes", move |t, _| {
                let (a, b) = {
                    let s = t.server.get();
                    let source = s.devices.selection.as_ref().unwrap().0.id().protocol_id();
                    assert!(s.devices.mimes[&source].iter().any(|m| m == "text/plain;charset=utf-8"));
                    (s.paste("text/plain"), s.paste("text/html"))
                };
                // The answer comes from the loop that this step runs in.
                *reader.borrow_mut() = Some(std::thread::spawn(move || (read(a), read(b))));
            }),
            until(&v, "it has read all", move |_, _| {
                if read_it.borrow().as_ref().is_some_and(|r| !r.is_finished()) {
                    return false;
                }
                let got = read_it.take().unwrap().join().unwrap();
                assert_eq!(got, ("mine".into(), "<b>".into()));
                true
            }),
            act(&v, "another program copies, and a key follows at once", move |t, v| {
                t.apps.borrow_mut().clear();
                let c = t.platform.clipboard(ClipboardKind::Clipboard);
                assert!(!c.is_news());
                let news = at_key.clone();
                v.on_press.replace(Some(Box::new(move |_| news.set(Some((c.is_news(), c.text()))))));
                let mut s = t.server.get();
                s.devices.selection.as_ref().unwrap().0.cancelled();
                let offer = s.offer(&["TEXT", "text/plain;charset=utf-8", "image/png"]);
                s.devices.data.as_ref().unwrap().selection(Some(&offer));
                s.key(3, 30, true);
                s.key(4, 30, false);
            }),
            hears(&v, "the key, which knows of it", 2, move |_| {
                assert_eq!(news.take(), Some((true, "the text/plain;charset=utf-8".into())));
            }),
            until(&v, "we hear of it", move |t, _| changed(t)),
            act(&v, "paste", |t, _| {
                let c = t.platform.clipboard(ClipboardKind::Clipboard);
                assert!(!c.is_news());
                assert_eq!(c.formats(), ["TEXT", "text/plain", "image/png"]);
                assert_eq!(c.text(), "the text/plain;charset=utf-8");
                assert_eq!(c.data("image/png").unwrap(), b"the image/png");
                assert!(c.data("text/html").is_none());
                assert_eq!(t.platform.clipboard(ClipboardKind::Selection).text(), "marked");
            }),
        ],
    );
}

fn pastes_without_waiting_for_the_other_program(name: &str) {
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};
    let v = Kept::default();
    let (to, got) = std::sync::mpsc::channel();
    let changed = |t: &Test| t.apps.borrow().contains(&AppEvent::ClipboardChanged);
    let long = Duration::from_secs(60);
    // A step that was done is gone with all it has.
    let held = Rc::new(RefCell::new(Vec::new()));
    let keeps = held.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "another program copies", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                let offer = s.offer(&["text/plain", "stalls"]);
                s.devices.data.as_ref().unwrap().selection(Some(&offer));
            }),
            until(&v, "we hear of it", move |t, _| changed(t)),
            act(&v, "paste", move |t, _| {
                let begun = Instant::now();
                let holds = [
                    ("text/plain", 14, long),
                    ("text/plain", 13, long),
                    ("stalls", 14, Duration::from_millis(50)),
                    ("image/png", 14, long),
                ]
                .map(|(mime, most, within)| {
                    let (to, wake) = (to.clone(), t.platform.waker());
                    let c = t.platform.clipboard(ClipboardKind::Clipboard);
                    let done = move |data| {
                        _ = to.send((mime, most, data));
                        wake();
                    };
                    c.read(mime, most, within, Box::new(done))
                });
                assert!(begun.elapsed() < long);
                held.borrow_mut().extend(holds);
                // Nobody wants this one any more, so it ends without a word.
                let (to, off) = std::sync::mpsc::channel();
                let c = t.platform.clipboard(ClipboardKind::Clipboard);
                drop(c.read("stalls", 99, long, Box::new(move |data| _ = to.send(data))));
                assert_eq!(off.recv_timeout(long / 6), Err(RecvTimeoutError::Disconnected));
            }),
            {
                let all = RefCell::new(Vec::new());
                until(&v, "all is read", move |_, _| {
                    all.borrow_mut().extend(got.try_iter());
                    if all.borrow().len() < keeps.borrow().len() {
                        return false;
                    }
                    let mut all = all.take();
                    all.sort();
                    assert_eq!(
                        all,
                        [
                            ("image/png", 14, None),
                            ("stalls", 14, None),
                            ("text/plain", 13, None),
                            ("text/plain", 14, Some(b"the text/plain".to_vec())),
                        ]
                    );
                    true
                })
            },
        ],
    );
}

fn drop_of(e: &InputEvent) -> DropEvent {
    match e {
        InputEvent::Drop(d) => d.clone(),
        other => panic!("not a drag: {other:?}"),
    }
}

fn takes_a_drop(name: &str) {
    let v = Kept::default();
    let both = DndAction::Copy | DndAction::Move;
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "drag something over it", move |t, _| {
                let mut s = t.server.get();
                let offer = s.offer(&["text/uri-list", "text/plain"]);
                offer.source_actions(both);
                let (serial, wl) = (s.next(), s.wl("one"));
                let d = s.devices.data.as_ref().unwrap();
                d.enter(serial, &wl, 10.0, 20.0, Some(&offer));
                d.motion(2, 30.0, 40.0);
                offer.action(DndAction::Move);
            }),
            hears(&v, "the window hears what", 2, |e| {
                let formats = vec!["text/uri-list".to_string(), "text/plain".to_string()];
                assert_eq!(drop_of(&e[0]), DropEvent::Enter { pos: Point::new(10.0, 20.0), formats, actions: 3 });
                assert_eq!(drop_of(&e[1]), DropEvent::Move { pos: Point::new(30.0, 40.0), actions: 3 });
            }),
            until(&v, "it takes it", move |t, _| {
                let s = t.server.get();
                s.devices.accepted == Some(Some("text/uri-list".into()))
                    && s.devices.actions == Some((both, DndAction::Copy))
            }),
            act(&v, "drop it", |t, _| t.server.get().devices.data.as_ref().unwrap().drop()),
            hears(&v, "with all of its data", 1, |e| {
                let data = ["text/uri-list", "text/plain"].map(|m| (m.to_string(), format!("the {m}").into_bytes()));
                let want = DropEvent::Drop { pos: Point::new(30.0, 40.0), data: data.into(), action: 2 };
                assert_eq!(drop_of(&e[0]), want);
            }),
            until(&v, "the source is told", |t, _| t.server.get().devices.finished),
        ],
    );
}

fn drags_end_with_the_program_on_the_other_side(name: &str) {
    let v = Kept::default();
    let over = |t: &Test, mimes: &[&str]| {
        let mut s = t.server.get();
        let offer = s.offer(mimes);
        offer.source_actions(DndAction::Copy);
        let (serial, wl) = (s.next(), s.wl("one"));
        s.devices.data.as_ref().unwrap().enter(serial, &wl, 10.0, 20.0, Some(&offer));
        offer.action(DndAction::Copy);
    };
    let spec = || DragSpec {
        data: vec![("text/plain".into(), b"dragged".to_vec())],
        image: None,
        hot_spot: Point::default(),
        actions: 1,
    };
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "drag something over it", move |t, _| over(t, &["text/plain"])),
            hears(&v, "the window hears of it", 1, |e| assert!(matches!(drop_of(&e[0]), DropEvent::Enter { .. }))),
            act(&v, "its source dies", |t, _| t.server.get().devices.data.as_ref().unwrap().leave()),
            hears(&v, "and that it left", 1, |e| assert_eq!(drop_of(&e[0]), DropEvent::Leave)),
            act(&v, "drag from one that will hang", move |t, _| over(t, &["stalls", "text/plain"])),
            hears(&v, "the window hears of that", 1, |_| {}),
            until(&v, "it takes it", |t, _| t.server.get().devices.accepted == Some(Some("stalls".into()))),
            act(&v, "drop it", |t, _| t.server.get().devices.data.as_ref().unwrap().drop()),
            hears(&v, "it gets what came whole", 1, |e| {
                let data = vec![("text/plain".to_string(), b"the text/plain".to_vec())];
                assert_eq!(drop_of(&e[0]), DropEvent::Drop { pos: Point::new(10.0, 20.0), data, action: 1 });
            }),
            act(&v, "press", |t, _| {
                let mut s = t.server.get();
                s.point("one", 10.0, 20.0);
                s.button(1, LEFT, true);
            }),
            hears(&v, "the press", 2, |_| {}),
            act(&v, "drag out of it", move |_, v| v.window().start_drag(spec())),
            until(&v, "the compositor takes over", |t, _| t.server.get().devices.drag.is_some()),
            act(&v, "the target dies", |t, _| {
                t.server.get().devices.drag.as_ref().unwrap().source.as_ref().unwrap().cancelled();
            }),
            until(&v, "nothing came of it", |_, v| v.heard(&WindowEvent::DragFinished(0))),
        ],
    );
}

fn a_finger_starts_a_drag(name: &str) {
    let v = Kept::default();
    let touches = |v: &View| {
        let phase = |e: &InputEvent| if let InputEvent::Touch { phase, .. } = e { Some(*phase) } else { None };
        v.inputs.borrow().iter().filter_map(phase).collect::<Vec<_>>()
    };
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "put a finger down", |t, _| {
                let mut s = t.server.get();
                let (serial, wl) = (s.next(), s.wl("one"));
                let touch = s.devices.touch.as_ref().unwrap();
                touch.down(serial, 7, &wl, 0, 10.0, 11.0);
                touch.frame();
            }),
            until(&v, "it arrives", move |_, v| touches(v) == [TouchPhase::Begin]),
            act(&v, "and drag", |_, v| {
                let data = vec![("text/plain".into(), b"dragged".to_vec())];
                v.window().start_drag(DragSpec { data, image: None, hot_spot: Point::default(), actions: 3 })
            }),
            until(&v, "the compositor takes over", |t, _| t.server.get().devices.drag.is_some()),
            act(&v, "it is dropped elsewhere", |t, _| {
                let s = t.server.get();
                let source = s.devices.drag.as_ref().unwrap().source.clone().unwrap();
                source.action(DndAction::Copy);
                source.dnd_drop_performed();
                source.dnd_finished();
            }),
            until(&v, "and copied", |_, v| v.heard(&WindowEvent::DragFinished(1))),
            act(&v, "the finger went with it", move |_, v| {
                assert_eq!(touches(v), [TouchPhase::Begin, TouchPhase::Cancel]);
            }),
        ],
    );
}

fn starts_a_drag(name: &str) {
    let v = Kept::default();
    let spec = || DragSpec {
        data: vec![("text/plain".into(), b"dragged".to_vec())],
        image: Some(Rc::new(Pixels { width: 6, height: 3, rgba: vec![255; 72].into() })),
        hot_spot: Point::new(2.0, 1.0),
        actions: 3,
    };
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "drag with no button down", move |_, v| v.window().start_drag(spec())),
            until(&v, "nothing comes of it", |_, v| v.heard(&WindowEvent::DragFinished(0))),
            act(&v, "press", |t, _| {
                let mut s = t.server.get();
                s.point("one", 10.0, 20.0);
                s.button(1, LEFT, true);
            }),
            hears(&v, "the press", 2, |_| {}),
            act(&v, "and drag", move |_, v| v.window().start_drag(spec())),
            until(&v, "the compositor takes over", |t, _| {
                let s = t.server.get();
                let Some(d) = &s.devices.drag else { return false };
                assert_eq!(d.serial, s.serial_of_press());
                let icon = &s.surfaces[&d.icon.as_ref().expect("a picture").id().protocol_id()];
                assert!(d.source.is_some());
                icon.buffer == Some((6, 3)) && icon.viewport == (4, 2)
            }),
            act(&v, "it is dropped elsewhere", |t, _| {
                let mut s = t.server.get();
                let (serial, wl) = (s.next(), s.wl("one"));
                s.devices.pointer.as_ref().unwrap().leave(serial, &wl);
                let source = s.devices.drag.as_ref().unwrap().source.clone().unwrap();
                source.action(DndAction::Move);
                source.dnd_drop_performed();
                source.dnd_finished();
            }),
            until(&v, "and moved", |_, v| v.heard(&WindowEvent::DragFinished(2))),
            // The button's release belongs to the drag.
            hears(&v, "only the pointer left", 1, |e| assert_eq!(e, [InputEvent::PointerLeave])),
        ],
    );
}

fn cursor_changes_on_enter(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "the first move chooses the cursor", |t, v| {
                v.cursor_on_move.set(Some(CursorShape(13)));
                t.server.get().point("one", 10.0, 20.0);
            }),
            until(&v, "the compositor got a shape", |t, _| !t.server.get().devices.cursors.is_empty()),
            act(&v, "change it again", |_, v| v.window().set_cursor(CursorShape(4))),
            until(&v, "each shape once", |t, _| {
                let s = t.server.get();
                let shapes = s.devices.cursors.iter().map(|c| c.1).collect::<Vec<_>>();
                if shapes.last() != Some(&Some(Shape::Text)) {
                    return false;
                }
                assert_eq!(shapes, [Some(Shape::Pointer), Some(Shape::Text)]);
                true
            }),
        ],
    );
}

fn a_hidden_window_releases_its_cursor(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "rest over a link", |t, v| {
                v.cursor_on_move.set(Some(CursorShape(13)));
                t.server.get().point("one", 10.0, 20.0);
            }),
            until(&v, "hand", |t, _| !t.server.get().devices.cursors.is_empty()),
            act(&v, "hide without another pointer event", |_, v| v.window().hide()),
            until(&v, "the surface is gone", |t, _| {
                let s = t.server.get();
                if s.named("one").is_some() {
                    return false;
                }
                let shapes = s.devices.cursors.iter().map(|c| c.1).collect::<Vec<_>>();
                assert_eq!(shapes, [Some(Shape::Pointer), Some(Shape::Default)]);
                true
            }),
        ],
    );
}
