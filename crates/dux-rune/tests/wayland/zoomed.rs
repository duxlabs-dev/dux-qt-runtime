//! With `QT_SCALE_FACTOR=1.5`, on an output of 2000 by 1000 whose own scale is 1.5.

use dux_scene::*;
use wayland_protocols::xdg::shell::server::xdg_toplevel::State;

use super::client::{Case, Test, run};
use super::input::{act, open, until};
use super::panels::{ANCHOR, bar, is, panel, popup};
use super::server::Options;
use super::shell::Panel;
use super::toplevels::{Kept, shown, step};

/// How the names of its cases start.
pub const PREFIX: &str = "zoomed_";

pub const CASES: &[Case] =
    &[("zoomed_windows", zoomed_windows), ("zoomed_panels", zoomed_panels), ("zoomed_popups", zoomed_popups)];

fn zoomed_windows(name: &str) {
    let v = Kept::default();
    let opened = v.clone();
    run(
        name,
        Options::default(),
        vec![
            step("open", move |t| {
                let mut spec = Test::spec("one");
                (spec.size, spec.min) = (Size::new(301.0, 200.0), Size::new(101.0, 50.0));
                opened.set(t.open(spec))
            }),
            shown(&v),
            is("one", "it is half as large again", |s| {
                assert_eq!((s.viewport, s.geometry, s.min), ((452, 300), (452, 300), (152, 75)));
                assert_eq!(s.buffer, Some((678, 450)));
                true
            }),
            act(&v, "it knows nothing of that", |t, v| {
                assert_eq!((v.window().size(), v.window().scale()), (Size::new(301.0, 200.0), 2.25));
                v.window().set_input_region(Some(vec![Rect::new(10.0, 10.0, 21.0, 20.0)]));
                let mut s = t.server.get();
                s.point("one", 30.0, 45.0);
                s.configure("one", (1000, 700), &[State::Maximized]);
            }),
            until(&v, "its pointer is where it looks", |_, v| {
                v.inputs.borrow().iter().any(|e| match e {
                    InputEvent::PointerMove { pos, .. } => *pos == Point::new(20.0, 30.0),
                    _ => false,
                })
            }),
            // 667 units would be 1001 of the compositor's, which isn't what a maximized window has to be.
            is("one", "its size is exactly the one it was given", |s| s.viewport == (1000, 700)),
            act(&v, "to the unit", |_, v| assert_eq!(v.window().size(), Size::new(667.0, 467.0))),
            is("one", "and so is where it takes input", |s| s.input == Some(vec![[15, 15, 32, 30]])),
        ],
    );
}

fn zoomed_panels(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, || LayerSpec { margins: Insets { left: 5.0, top: 7.0, right: 6.0, bottom: 0.0 }, ..bar() }),
            is("bar", "it shows", |s| s.frames > 0),
            is("bar", "with margins that are cut off", |s| {
                let wanted = Panel {
                    size: (0, 60),
                    anchors: 1 | 4 | 8,
                    margins: [10, 9, 0, 7],
                    zone: 60,
                    keyboard: 0,
                    level: 2,
                };
                assert_eq!(s.layer.as_ref().unwrap().panel, wanted);
                assert_eq!(s.viewport, (1984, 60));
                true
            }),
            act(&v, "the window knows its size", |_, v| assert_eq!(v.window().size(), Size::new(1323.0, 40.0))),
        ],
    );
}

fn zoomed_popups(name: &str) {
    let (v, p) = (Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            popup(&p, &v, false),
            is("popup0", "it shows", |s| s.frames > 0),
            is("popup0", "beside what it is for", |s| {
                let place = s.popup.as_ref().unwrap().place;
                assert_eq!((place.size, place.on), ((180, 120), [30, 45, 75, 15]));
                true
            }),
            act(&p, "resize it", |_, p| p.window().reposition_popup(ANCHOR, Size::new(121.0, 81.0))),
            is("popup0", "it grows", |s| s.viewport == (182, 122)),
            act(&p, "to what it asked for", |_, p| assert_eq!(p.window().size(), Size::new(121.0, 81.0))),
        ],
    );
}
