//! A compositor that hangs, that keeps what it should give back, or that has closed what the program still uses.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use dux_scene::*;

use super::client::{Case, Step, Test, run};
use super::input::{act, open, until};
use super::panels::{ANCHOR, bar, is, panel, popup};
use super::server::Options;
use super::toplevels::{Kept, shown, step, wait};

pub const CASES: &[Case] = &[
    ("a_ready_canvas_precedes_a_long_wake", a_ready_canvas_precedes_a_long_wake),
    ("a_stalled_canvas_lets_the_app_wake", a_stalled_canvas_lets_the_app_wake),
    ("the_program_goes_on_while_the_compositor_hangs", the_program_goes_on_while_the_compositor_hangs),
    ("a_window_closed_in_a_hang_goes_after_it", a_window_closed_in_a_hang_goes_after_it),
    ("a_compositor_that_keeps_the_images_is_waited_for", a_compositor_that_keeps_the_images_is_waited_for),
    ("a_parent_withdrawn_before_mapping_cancels_children", a_parent_withdrawn_before_mapping_cancels_children),
    ("a_popup_waits_for_its_panel_to_be_one", a_popup_waits_for_its_panel_to_be_one),
];

fn sleeps(on: bool) -> Step {
    step("the compositor hangs, or is back", move |t| {
        t.server.get().sleep(on);
        true
    })
}

fn stall_canvas(second: &Kept) -> Step {
    let second = second.clone();
    step("stop the compositor after configure", move |t| {
        let v = t.open(Test::spec("second"));
        let server = t.server.clone();
        *v.each.borrow_mut() = Some(Box::new(move |_| server.get().sleep(true)));
        second.set(v)
    })
}

fn a_ready_canvas_precedes_a_long_wake(name: &str) {
    let (first, second) = (Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            open(&first, "first"),
            shown(&first),
            stall_canvas(&second),
            until(&second, "canvas requested", |_, v| v.frames.get() > 0),
            act(&second, "let the worker finish during this wake", |t, v| {
                v.each.take();
                assert!(!v.heard(&WindowEvent::Shown));
                t.server.get().sleep(false);
                std::thread::sleep(Duration::from_millis(200));
            }),
            next_wake(),
            act(&second, "the picture is out before another long call", |_, v| {
                assert!(v.heard(&WindowEvent::Shown));
                std::thread::sleep(Duration::from_millis(20));
            }),
            shown(&second),
        ],
    );
}

fn next_wake() -> Step {
    let mut again = false;
    step("another wake", move |_| std::mem::replace(&mut again, true))
}

fn a_stalled_canvas_lets_the_app_wake(name: &str) {
    let (first, second) = (Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            open(&first, "first"),
            shown(&first),
            stall_canvas(&second),
            until(&second, "canvas requested", |_, v| v.frames.get() > 0),
            act(&second, "the app can still queue work", |t, v| {
                v.each.take();
                t.incubation.set(1);
            }),
            step("it runs during the hang", |t| t.incubation.get() == 0),
            act(&second, "still waiting for the worker", |t, v| {
                assert!(!v.heard(&WindowEvent::Shown));
                t.server.get().sleep(false);
            }),
            shown(&second),
        ],
    );
}

fn the_program_goes_on_while_the_compositor_hangs(name: &str) {
    let (v, menu, other, sheet) = (Kept::default(), Kept::default(), Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            open(&v, "first"),
            shown(&v),
            sleeps(true),
            wait(Duration::from_millis(50)),
            popup(&menu, &v, false),
            open(&other, "second"),
            panel(&sheet, bar),
            act(&v, "grow", |_, v| v.window().set_size(Size::new(400.0, 300.0))),
            // Each step is a turn of the loop.
            wait(Duration::from_millis(200)),
            act(&v, "nothing came", |t, _| assert!(t.server.get().named("second").is_none())),
            sleeps(false),
            is("first", "it has grown", |s| s.geometry == (400, 300)),
            is("popup0", "the popup shows", |s| s.frames > 0),
            is("second", "the other window too", |s| s.frames > 0),
            is("bar", "and the panel", |s| s.frames > 0),
        ],
    );
}

fn a_window_closed_in_a_hang_goes_after_it(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "first"),
            shown(&v),
            sleeps(true),
            wait(Duration::from_millis(50)),
            act(&v, "grow, which takes other images", |_, v| v.window().set_size(Size::new(400.0, 300.0))),
            wait(Duration::from_millis(50)),
            act(&v, "close", |_, v| v.window().close()),
            until(&v, "it is closed", |_, v| v.heard(&WindowEvent::Closed)),
            sleeps(false),
            step("the compositor lets go of it", |t| t.server.get().named("first").is_none()),
        ],
    );
}

fn a_compositor_that_keeps_the_images_is_waited_for(name: &str) {
    let v = Kept::default();
    let (seen, before) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (note, noted) = (seen.clone(), before.clone());
    let frames = |t: &Test| t.server.get().named("first").map(|s| s.frames).unwrap();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "first"),
            shown(&v),
            act(&v, "move", |t, v| {
                t.server.get().keep(true);
                v.busy.set(true);
                v.window().request_frame();
            }),
            wait(Duration::from_millis(300)),
            act(&v, "count", move |t, _| note.set(frames(t))),
            wait(Duration::from_millis(100)),
            act(&v, "it has no more images, and still turns", move |t, _| {
                assert_eq!(frames(t), seen.get());
                before.set(seen.get());
                t.server.get().keep(false);
            }),
            step("it moves again", move |t| frames(t) > noted.get() + 10),
        ],
    );
}

fn a_popup_waits_for_its_panel_to_be_one(name: &str) {
    let (v, p) = (Kept::default(), Kept::default());
    let opened = p.clone();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "it shows", |s| s.frames > 0),
            act(&v, "the compositor closes it, and a popup opens meanwhile", move |t, v| {
                t.server.get().close_panel("bar");
                let role = WindowRole::Popup { parent: v.window(), anchor: ANCHOR, grab: false, press: None };
                opened.set(t.open(WindowSpec { role, ..Test::spec("") }));
            }),
            until(&v, "the panel is asked to close", |_, v| v.heard(&WindowEvent::CloseRequested)),
            wait(Duration::from_millis(100)),
            act(&p, "the popup never came", |t, _| assert_eq!(t.server.get().named("popup0").unwrap().commits, 0)),
        ],
    );
}

fn a_parent_withdrawn_before_mapping_cancels_children(name: &str) {
    let mut pending = None;
    run(
        name,
        Options::default(),
        vec![step("withdraw before the first buffer", move |t| {
            let first = pending.is_none();
            let (parent, dialog, popup) = pending.get_or_insert_with(|| {
                let top = t.open(Test::spec("parent"));
                let role = WindowRole::Toplevel { parent: Some(top.window()) };
                let dialog = t.open(WindowSpec { role, ..Test::spec("dialog") });
                let role = WindowRole::Popup { parent: top.window(), anchor: ANCHOR, grab: false, press: None };
                let popup = t.open(WindowSpec { role, ..Test::spec("") });
                let handle = top.window.borrow_mut().take().unwrap();
                handle.hide();
                (Rc::downgrade(&handle), dialog, popup)
            });
            if first {
                return false;
            }
            for child in [dialog, popup] {
                assert!(child.heard(&WindowEvent::Hidden));
                assert!(!child.heard(&WindowEvent::Shown));
            }
            if let Some(window) = parent.upgrade() {
                window.close();
                return false;
            }
            true
        })],
    );
}
