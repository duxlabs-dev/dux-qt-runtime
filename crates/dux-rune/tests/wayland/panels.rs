use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_scene::*;
use wayland_protocols::xdg::shell::server::xdg_positioner::{Anchor, Gravity};

use super::captures::needs_shared_memory;
use super::client::{Case, Step, Test, View, run};
use super::input::{LEFT, act, open, until};
use super::server::{Options, Surface};
use super::shell::Panel;
use super::toplevels::{Kept, open_large, shown, step, wait};

pub const CASES: &[Case] = &[
    ("first_frame_commits_before_the_next_turn", first_frame_commits_before_the_next_turn),
    ("updates_after_a_swap_are_paced", updates_after_a_swap_are_paced),
    ("an_older_refresh_cannot_accelerate_a_local_frame", an_older_refresh_cannot_accelerate_a_local_frame),
    ("a_covered_window_waits_for_its_first_refresh", a_covered_window_waits_for_its_first_refresh),
    ("a_covered_layer_opens_on_one_buffer", a_covered_layer_opens_on_one_buffer),
    ("panels_open_at_an_edge", panels_open_at_an_edge),
    ("an_input_only_panel_receives_clicks", an_input_only_panel_receives_clicks),
    ("swap_after_a_pixel_precedes_hide", |name| swap_before_hide(name, false)),
    ("swap_after_rest_precedes_hide", |name| swap_before_hide(name, true)),
    ("pixel_to_picture_fractional", |name| pixel_to_picture(name, 150, (375, 50))),
    ("pixel_to_picture_double", |name| pixel_to_picture(name, 240, (600, 80))),
    ("empty_panel_without_viewporter", empty_panel_without_viewporter),
    ("a_dropped_first_picture_is_sent_again", a_dropped_first_picture_is_sent_again),
    ("panels_change_in_place", panels_change_in_place),
    ("layer_state_commits_once", layer_state_commits_once),
    ("exclusive_keyboard_precedes_the_first_picture", |name| keyboard_map(name, None)),
    ("a_masked_layer_takes_the_resting_pointer_on_map", |name| keyboard_map(name, Some(vec![[1, 2, 30, 40]]))),
    ("a_click_through_layer_stays_click_through_on_map", |name| keyboard_map(name, Some(vec![]))),
    ("on_demand_keyboard_waits_for_the_picture", on_demand_keyboard_waits_for_the_picture),
    ("first_picture_takes_focus", first_picture_takes_focus),
    ("escape_precedes_a_request_during_a_frame", |name| escape_precedes_a_request(name, false)),
    ("escape_precedes_a_request_while_typing", |name| escape_precedes_a_request(name, true)),
    ("keys_before_leave_stay_with_the_panel", keys_before_leave_stay_with_the_panel),
    ("keys_follow_a_panel_reopened_after_escape", keys_follow_a_panel_reopened_after_escape),
    ("keys_wait_until_a_reopened_panel_is_ready", keys_wait_until_a_reopened_panel_is_ready),
    ("keys_wait_for_a_close_that_was_put_off", keys_wait_for_a_close_that_was_put_off),
    ("keys_reach_a_panel_that_keeps_the_keyboard", keys_reach_a_panel_that_keeps_the_keyboard),
    ("a_panel_shows_on_the_screen_it_was_sent_to", a_panel_shows_on_the_screen_it_was_sent_to),
    ("a_covered_panel_changes_its_layer", a_covered_panel_changes_its_layer),
    ("a_growing_panel_never_stretches", a_growing_panel_never_stretches),
    ("popups_open_and_move", popups_open_and_move),
    ("popups_grab_and_are_dismissed", popups_grab_and_are_dismissed),
    ("a_menu_grabs_with_the_press_it_was_asked_for_with", a_menu_grabs_with_the_press_it_was_asked_for_with),
    ("a_press_on_another_window_closes_a_menu", a_press_on_another_window_closes_a_menu),
    ("a_press_on_what_a_menu_covers_is_for_the_menu", a_press_on_what_a_menu_covers_is_for_the_menu),
    ("a_press_before_a_menu_shows_is_for_the_menu", a_press_before_a_menu_shows_is_for_the_menu),
    ("the_mouse_is_over_what_a_popup_uncovers", the_mouse_is_over_what_a_popup_uncovers),
    ("popups_go_with_their_parent", popups_go_with_their_parent),
    ("popups_of_panels", popups_of_panels),
    ("windows_are_at_the_corner_of_their_output", windows_are_at_the_corner_of_their_output),
    ("blurs_what_is_behind", blurs_what_is_behind),
    ("regions_go_with_the_frame", regions_go_with_the_frame),
    ("only_changed_regions_go_out", only_changed_regions_go_out),
    ("a_frame_that_looks_the_same_takes_no_commit", a_frame_that_looks_the_same_takes_no_commit),
    ("unchanged_animation_step_needs_no_commit", unchanged_animation_step_needs_no_commit),
    ("comes_forward", comes_forward),
    ("activation_after_pointer_enter", activation_after_pointer_enter),
];

pub const ANCHOR: PopupAnchor =
    PopupAnchor { rect: Rect::new(20.0, 30.0, 50.0, 10.0), edges: 8 | 2, gravity: 8 | 4, adjustment: 3 };

pub fn bar() -> LayerSpec {
    LayerSpec {
        layer: 2,
        namespace: "bar".into(),
        anchors: 1 | 2 | 4,
        margins: Insets { left: 4.0, top: 5.0, right: 6.0, bottom: 0.0 },
        exclusive_zone: 40,
        keyboard: 0,
    }
}

pub fn panel(v: &Kept, spec: impl Fn() -> LayerSpec + 'static) -> Step {
    let v = v.clone();
    step("open a panel", move |t| {
        let role = WindowRole::Layer(spec());
        v.set(t.open(WindowSpec { role, size: Size::new(300.0, 40.0), transparent: true, ..Test::spec("") }))
    })
}

pub fn popup(v: &Kept, of: &Kept, grab: bool) -> Step {
    let (v, of) = (v.clone(), of.clone());
    step("open a popup", move |t| {
        let role = WindowRole::Popup { parent: of.get().window(), anchor: ANCHOR, grab, press: None };
        v.set(t.open(WindowSpec { role, size: Size::new(120.0, 80.0), ..Test::spec("") }))
    })
}

/// Waits until the compositor's side of a surface is so.
pub fn is(name: &'static str, what: &'static str, f: impl Fn(&Surface) -> bool + 'static) -> Step {
    step(what, move |t| t.server.get().named(name).is_some_and(&f))
}

fn first_frame_commits_before_the_next_turn(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            until(&v, "frame", |_, v| v.frames.get() > 0),
            act(&v, "already committed", |_, v| assert!(v.heard(&WindowEvent::Shown))),
        ],
    );
}

fn updates_after_a_swap_are_paced(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "one picture", |s| s.frames == 1),
            wait(Duration::from_millis(50)),
            act(&v, "update", |_, v| {
                let previous = Cell::new(None::<Instant>);
                v.each.replace(Some(Box::new(move |_| {
                    if let Some(at) = previous.replace(Some(Instant::now())) {
                        assert!(at.elapsed() >= Duration::from_millis(4));
                    }
                })));
                v.frames.set(0);
                v.window().request_frame();
            }),
            until(&v, "same picture", |_, v| v.frames.get() == 1),
            act(&v, "update after the swap", |_, v| v.window().request_frame()),
            until(&v, "another turn", |_, v| v.frames.get() == 2),
        ],
    );
}

fn an_older_refresh_cannot_accelerate_a_local_frame(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "one picture", |s| s.frames == 1),
            wait(Duration::from_millis(50)),
            step("hold a neighbour's callback", |t| {
                t.server.get().covered = Some("cover");
                t.open(Test::spec("cover"));
                true
            }),
            is("cover", "the neighbour has committed", |s| s.frames > 0),
            act(&v, "the refresh arrives during an unchanged frame", |t, v| {
                let server = t.server.clone();
                let previous = Cell::new(None::<Instant>);
                v.each.replace(Some(Box::new(move |w| {
                    if let Some(at) = previous.get() {
                        assert!(at.elapsed() >= Duration::from_millis(2));
                        return;
                    }
                    server.get().covered = None;
                    std::thread::sleep(Duration::from_millis(25));
                    previous.set(Some(Instant::now()));
                    w.request_frame();
                })));
                v.frames.set(0);
                v.window().request_frame();
            }),
            until(&v, "another turn", |_, v| v.frames.get() == 2),
        ],
    );
}

fn a_covered_window_waits_for_its_first_refresh(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            step("cover", |t| {
                t.server.get().covered = Some("curtain");
                t.open(Test::spec("cover")).busy.set(true);
                true
            }),
            panel(&v, || LayerSpec { namespace: "curtain".into(), layer: 3, ..bar() }),
            is("curtain", "first commit", |s| s.frames > 0),
            act(&v, "request the same picture", |_, v| v.window().request_frame()),
            step("the cover moves", |t| t.server.get().named("cover").is_some_and(|s| s.frames >= 12)),
            act(&v, "only the first frame", |t, v| {
                assert_eq!(v.frames.get(), 1);
                t.server.get().covered = None;
            }),
            until(&v, "first refresh", |_, v| v.frames.get() == 2),
        ],
    );
}

fn a_covered_layer_opens_on_one_buffer(name: &str) {
    needs_shared_memory();
    let (v, large) = (Kept::default(), Kept::default());
    let curtain = || LayerSpec {
        namespace: "curtain".into(),
        layer: 3,
        anchors: 15,
        margins: Insets::default(),
        exclusive_zone: -1,
        keyboard: 0,
    };
    let of_the_curtain = |t: &Test| {
        let s = t.server.get();
        let size = s.named("curtain").and_then(|c| c.buffer);
        s.gpu_buffers.iter().filter(|b| Some(**b) == size).count()
    };
    run(
        name,
        Options::default(),
        vec![
            open_large(&large),
            shown(&large),
            wait(Duration::from_millis(50)),
            step("cover", |t| {
                t.server.get().covered = Some("curtain");
                true
            }),
            panel(&v, curtain),
            is("curtain", "its picture without a frame callback", |s| s.frames == 1),
            act(&v, "in one buffer", move |t, v| {
                assert_eq!(of_the_curtain(t), 1);
                assert_eq!(v.frames.get(), 1);
                v.busy.set(true);
                v.window().request_frame();
            }),
            step("the driver's images are made ahead", move |t| of_the_curtain(t) > 1),
            wait(Duration::from_millis(50)),
            act(&v, "still as long as it is covered", |t, v| {
                assert_eq!(v.frames.get(), 1);
                assert_eq!(t.server.get().named("curtain").unwrap().frames, 1);
                t.server.get().covered = None;
            }),
            is("curtain", "it moves", |s| s.frames > 10),
        ],
    );
}

fn panels_open_at_an_edge(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "it shows", |s| s.frames > 0),
            is("bar", "as asked", |s| {
                let layer = s.layer.as_ref().unwrap();
                let wanted =
                    Panel { size: (0, 40), anchors: 1 | 4 | 8, margins: [5, 6, 0, 4], zone: 40, keyboard: 0, level: 2 };
                assert_eq!(layer.panel, wanted);
                assert!(layer.output.is_none());
                assert_eq!((s.viewport, s.buffer), ((1990, 40), Some((2985, 60))));
                true
            }),
            act(&v, "the window knows its size", |_, v| {
                assert_eq!(v.window().size(), Size::new(1990.0, 40.0));
                assert!(v.heard(&WindowEvent::Resized(Size::new(1990.0, 40.0))));
            }),
            act(&v, "the compositor closes it", |t, _| {
                t.server.get().named("bar").unwrap().layer.as_ref().unwrap().wl.closed()
            }),
            until(&v, "the window is asked to", |_, v| v.heard(&WindowEvent::CloseRequested)),
        ],
    );
}

fn an_input_only_panel_receives_clicks(name: &str) {
    let other = Kept::default();
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            act(&v, "accept input without drawing", |_, v| {
                v.input_only.set(true);
                v.window().set_input_region(Some(vec![Rect::new(1.0, 2.0, 30.0, 40.0)]));
            }),
            is("bar", "the compositor has a buffer", |s| s.frames > 0),
            act(&v, "click the panel", |t, v| {
                assert_eq!(v.frames.get(), 0);
                {
                    let s = t.server.get();
                    let w = s.named("bar").unwrap();
                    assert_eq!((w.commits, w.frames, w.frame_requests, w.buffer), (2, 1, 1, Some((1, 1))));
                    assert_eq!(w.input, Some(vec![[1, 2, 30, 40]]));
                    assert_eq!(s.buffers, [(1, 1)]);
                }
                let mut s = t.server.get();
                s.point("bar", 5.0, 5.0);
                s.button(1, LEFT, true);
                s.button(2, LEFT, false);
            }),
            until(&v, "the click arrives", |_, v| v.released()),
            is("bar", "no redraw for the click", |s| {
                assert_eq!((s.commits, s.frames, s.frame_requests), (2, 1, 1));
                true
            }),
            panel(&other, || LayerSpec { namespace: "second".into(), ..bar() }),
            act(&other, "different mask", |_, v| {
                v.input_only.set(true);
                v.window().set_input_region(Some(vec![Rect::new(90.0, 2.0, 20.0, 20.0)]));
            }),
            is("second", "also mapped", |s| s.buffer == Some((1, 1))),
            act(&v, "hide", |_, v| v.window().hide()),
            step("gone", |t| t.server.get().named("bar").is_none()),
            act(&other, "the remaining region still takes clicks", |t, _| {
                let mut s = t.server.get();
                assert_eq!(s.named("second").unwrap().input, Some(vec![[90, 2, 20, 20]]));
                s.point("second", 95.0, 5.0);
                s.button(3, LEFT, true);
                s.button(4, LEFT, false);
            }),
            until(&other, "the other click arrives", |_, v| v.released()),
            act(&v, "show the catcher again", |_, v| v.window().show()),
            is("bar", "mapped again", |s| s.buffer == Some((1, 1))),
            act(&v, "reuse the immutable clear pixel", |t, _| {
                assert_eq!(t.server.get().buffers, [(1, 1)]);
            }),
        ],
    );
}

fn a_dropped_first_picture_is_sent_again(name: &str) {
    let v = Kept::default();
    let before = Rc::new(Cell::new(0));
    let after = before.clone();
    let commits = |t: &Test| t.server.get().named("bar").map(|s| s.commits).unwrap();
    run(
        name,
        Options { drops_first: true, ..Options::default() },
        vec![
            panel(&v, bar),
            is("bar", "its picture is kept", |s| s.frames == 1 && !s.dropped),
            act(&v, "count", move |t, _| before.set(commits(t))),
            wait(Duration::from_millis(100)),
            act(&v, "once was enough", move |t, _| assert_eq!(commits(t), after.get())),
        ],
    );
}

fn a_panel_shows_on_the_screen_it_was_sent_to(name: &str) {
    let v = Kept::default();
    let on = |output: &'static str, what| {
        step(what, move |t| {
            let s = t.server.get();
            let at = s.named("bar").filter(|s| s.frames > 0).and_then(|s| s.layer.as_ref()?.output.clone());
            at.is_some_and(|o| s.outputs[output].1.contains(&o))
        })
    };
    let go = |output: &'static str| {
        act(&v, "send it to a screen", move |t, v| {
            let id = t.platform.screens().iter().find(|s| s.name == output).unwrap().id;
            v.window().hide();
            v.window().set_screen(Some(id));
            v.window().show();
            v.window().request_frame()
        })
    };
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "it shows", |s| s.frames > 0),
            act(&v, "another output appears", |t, _| t.server.get().plug("two")),
            step("it is known", |t| t.platform.screens().iter().any(|s| s.name == "two")),
            go("two"),
            on("two", "it shows there"),
            go("one"),
            on("one", "and back again"),
        ],
    );
}

fn panels_change_in_place(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "it shows", |s| s.frames > 0),
            act(&v, "move it to the left edge", |_, v| {
                let spec = LayerSpec { layer: 3, anchors: 2, keyboard: 2, exclusive_zone: -1, ..bar() };
                v.window().set_layer(&spec);
                v.window().set_size(Size::new(70.0, 500.0));
                assert_eq!(v.window().size().w, 1990.0, "the compositor hasn't answered");
            }),
            is("bar", "it is there", |s| s.viewport == (70, 500)),
            is("bar", "with all that changed", |s| {
                let p = &s.layer.as_ref().unwrap().panel;
                (p.anchors, p.keyboard, p.zone, p.level) == (4, 2, -1, 3)
            }),
            act(&v, "a size it has already", |_, v| {
                assert_eq!(v.window().size(), Size::new(70.0, 500.0));
                v.window().set_size(Size::new(70.0, 501.0));
                v.window().set_size(Size::new(70.0, 500.0));
                v.window().request_frame();
            }),
            wait(Duration::from_millis(100)),
            act(&v, "stays", |_, v| assert_eq!(v.window().size(), Size::new(70.0, 500.0))),
        ],
    );
}

/// Nothing is drawn while it is covered, so a change has to go out by itself.
fn a_covered_panel_changes_its_layer(name: &str) {
    let v = Kept::default();
    let to = |layer| LayerSpec { layer, ..bar() };
    let before = Rc::new(Cell::new(0));
    let after = before.clone();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "it shows", |s| s.frames > 0),
            act(&v, "to the background, where windows cover it", move |t, v| {
                v.window().set_layer(&to(0));
                t.server.get().visible = false;
            }),
            is("bar", "it is there", |s| s.layer.as_ref().unwrap().panel.level == 0),
            wait(Duration::from_millis(100)),
            act(&v, "and back", move |t, v| {
                before.set(t.server.get().named("bar").unwrap().commits);
                v.window().set_layer(&to(3));
            }),
            is("bar", "it is on top", move |s| s.layer.as_ref().unwrap().panel.level == 3 && s.commits > after.get()),
        ],
    );
}

/// The size follows an animation: no frame may be laid out for another size than it is shown at.
fn a_growing_panel_never_stretches(name: &str) {
    let v = Kept::default();
    let (seen, count) = (v.clone(), Rc::new(Cell::new(0)));
    let grown = count.clone();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, || LayerSpec { anchors: 1, margins: Insets::default(), ..bar() }),
            is("bar", "it shows", |s| s.frames > 0),
            act(&v, "let it grow with each frame", move |_, v| {
                let grown = grown.clone();
                *v.each.borrow_mut() = Some(Box::new(move |w| {
                    let n = grown.get();
                    // A late configure can give us another frame at the old size.
                    // Wait for the requested height before taking the next step.
                    if w.size().h != 40.0 + f64::from(n) {
                        return;
                    }
                    if n < 40 {
                        grown.set(n + 1);
                        w.set_size(Size::new(300.0, 41.0 + f64::from(n)));
                        w.request_frame();
                    }
                }));
                v.window().request_frame();
            }),
            is("bar", "it is grown", |s| s.viewport == (300, 80) && s.buffer == Some((450, 120))),
            act(&v, "each size had its frame", move |t, _| {
                assert_eq!(count.get(), 40);
                let s = t.server.get();
                let s = s.named("bar").unwrap();
                assert!(s.frames >= 40, "{} frames", s.frames);
                assert!(seen.get().frames.get() <= s.frames + 3);
            }),
        ],
    );
}

fn popups_open_and_move(name: &str) {
    let (v, p) = (Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            popup(&p, &v, false),
            is("popup0", "it shows once its parent does", |s| s.frames > 0),
            is("popup0", "as asked", |s| {
                let place = s.popup.as_ref().unwrap().place;
                assert_eq!((place.size, place.on, place.adjustment), ((120, 80), [20, 30, 50, 10], 3));
                assert_eq!((place.anchor, place.gravity), (Some(Anchor::BottomLeft), Some(Gravity::BottomRight)));
                assert!(s.grabs.is_empty());
                assert_eq!((s.viewport, s.geometry), ((120, 80), (120, 80)));
                true
            }),
            act(&p, "move and resize it", |_, p| {
                assert!(p.heard(&WindowEvent::Shown));
                let to = PopupAnchor { rect: Rect::new(60.0, 30.0, 50.0, 10.0), ..ANCHOR };
                p.window().reposition_popup(to, Size::new(120.0, 80.0));
                p.window().reposition_popup(to, Size::new(130.0, 90.0));
                assert_eq!(p.window().size().w, 120.0);
            }),
            is("popup0", "in one go", |s| {
                let popup = s.popup.as_ref().unwrap();
                s.viewport == (130, 90) && popup.moves == 1 && popup.place.on[0] == 60
            }),
            act(&p, "nothing new", |_, p| p.window().set_size(Size::new(130.0, 90.0))),
            wait(Duration::from_millis(60)),
            is("popup0", "asks for nothing", |s| s.popup.as_ref().unwrap().moves == 1),
        ],
    );
}

fn windows_are_at_the_corner_of_their_output(name: &str) {
    let (v, p) = (Kept::default(), Kept::default());
    let at = |v: &View, x, y| assert_eq!(v.window().position(), Some(Point::new(x, y)));
    let below = p.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            popup(&p, &v, false),
            shown(&p),
            act(&v, "another output appears", move |t, v| {
                at(v, 10.0, 20.0);
                at(&below.get(), 30.0, 50.0);
                t.server.get().plug("two");
            }),
            step("it is known", |t| t.platform.screens().iter().any(|s| s.geometry.x == 2010.0)),
            act(&v, "the window goes there", |t, _| {
                t.server.get().leave("one", "one");
                t.server.get().enter("one", "two");
            }),
            until(&v, "it hears so", |_, v| v.heard(&WindowEvent::Moved(Point::new(2010.0, 20.0)))),
            until(&p, "its popup too", |_, p| p.heard(&WindowEvent::Moved(Point::new(2030.0, 50.0)))),
            act(&v, "it asks for another place", |_, v| {
                v.events.borrow_mut().clear();
                v.window().set_position(Point::new(1.0, 2.0));
            }),
            until(&v, "it stays", |_, v| v.heard(&WindowEvent::Moved(Point::new(2010.0, 20.0)))),
        ],
    );
}

fn popups_grab_and_are_dismissed(name: &str) {
    let (v, p, q) = (Kept::default(), Kept::default(), Kept::default());
    let below = v.clone();
    let typed: Rc<Cell<u32>> = Rc::default();
    let last = typed.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "press for a menu, with Shift", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.point("one", 5.0, 5.0);
                s.key(1, SHIFT, true);
                s.button(1, LEFT, true);
                s.key(1, SHIFT, false);
            }),
            until(&v, "the press arrives", |_, v| v.pressed()),
            popup(&p, &v, true),
            is("popup0", "it shows", |s| s.frames > 0),
            act(&p, "with the press's grab", |t, _| {
                let s = t.server.get();
                assert_eq!(s.named("popup0").unwrap().grabs, [("popup", s.serial_of_press(), 0)]);
            }),
            until(&p, "it has the focus, and so does its parent", move |_, p| {
                p.heard(&WindowEvent::ActiveChanged(true)) && !below.get().heard(&WindowEvent::ActiveChanged(false))
            }),
            act(&p, "type", move |t, _| typed.set(p_key(t))),
            until(&p, "the menu hears it", |_, p| p.inputs.borrow().iter().any(|e| matches!(e, InputEvent::Key(..)))),
            popup(&q, &p, true),
            is("popup1", "a menu of it shows, with the grab of the key that is up again", move |s| {
                s.frames > 0 && s.grabs == [("popup", last.get(), 0)]
            }),
            act(&q, "a press elsewhere", |t, _| {
                t.server.get().named("popup1").unwrap().popup.as_ref().unwrap().wl.popup_done()
            }),
            until(&q, "asks it to close", |_, q| q.heard(&WindowEvent::CloseRequested)),
            act(&p, "closing the lower one first", |_, p| p.window().hide()),
            until(&q, "takes the upper along", |_, q| q.heard(&WindowEvent::Hidden)),
            until(&p, "both are gone", |t, p| {
                p.heard(&WindowEvent::Hidden) && t.server.get().surfaces.values().all(|s| s.popup.is_none())
            }),
        ],
    );
}

fn closed(name: &'static str) -> Step {
    step("it is gone", move |t| t.server.get().named(name).is_none())
}

/// Opens one for what was the last press when `noted` was set.
fn popup_for(v: &Kept, of: &Kept, noted: &Rc<Cell<Option<u64>>>) -> Step {
    let (v, of, noted) = (v.clone(), of.clone(), noted.clone());
    step("open a popup for a press", move |t| {
        let press = noted.get();
        assert!(press.is_some());
        let role = WindowRole::Popup { parent: of.get().window(), anchor: ANCHOR, grab: true, press };
        v.set(t.open(WindowSpec { role, size: Size::new(120.0, 80.0), ..Test::spec("") }))
    })
}

fn a_menu_grabs_with_the_press_it_was_asked_for_with(name: &str) {
    let (v, p, q, r) = (Kept::default(), Kept::default(), Kept::default(), Kept::default());
    let noted: Rc<Cell<Option<u64>>> = Rc::default();
    let (first, second, again) = (noted.clone(), noted.clone(), noted.clone());
    let typed: Rc<Cell<u32>> = Rc::default();
    let release = typed.clone();
    let held: Rc<Cell<u32>> = Rc::default();
    let down = held.clone();
    let keys = |v: &View| v.inputs.borrow().iter().filter(|e| matches!(e, InputEvent::Key(..))).count();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "click for a menu", |t, _| {
                assert_eq!(t.platform.last_press(), None);
                let mut s = t.server.get();
                s.focus("one");
                s.point("one", 5.0, 5.0);
                s.button(1, LEFT, true);
                s.button(2, LEFT, false);
            }),
            until(&v, "the click arrives", |_, v| v.released()),
            act(&v, "note it", move |t, _| first.set(t.platform.last_press())),
            popup_for(&p, &v, &noted),
            is("popup0", "it shows", |s| s.frames > 0),
            act(&p, "with the grab of the press, not of the release", |t, _| {
                let s = t.server.get();
                assert_eq!(s.named("popup0").unwrap().grabs, [("popup", s.serial_of_press(), 0)]);
            }),
            popup_for(&q, &v, &noted),
            is("popup1", "another beside it shows, without a second grab", |s| {
                assert!(s.grabs.is_empty());
                s.frames > 0
            }),
            act(&p, "close both", |_, p| p.window().hide()),
            act(&q, "close both", |_, q| q.window().hide()),
            closed("popup0"),
            act(&v, "press a key with Shift", move |t, v| {
                v.inputs.take();
                typed.set(type_keys(t, &[(SHIFT, true), (P, true), (P, false), (SHIFT, false)]));
            }),
            until(&v, "it arrives", move |_, v| keys(v) == 4),
            popup_for(&r, &v, &noted),
            is("popup0", "one for the click before shows, without a grab", |s| {
                assert!(s.grabs.is_empty());
                s.frames > 0
            }),
            act(&r, "close it", move |t, r| {
                r.window().hide();
                assert_ne!(t.platform.last_press(), second.get());
                again.set(t.platform.last_press());
            }),
            closed("popup0"),
            act(&r, "show it again for the key", move |_, r| {
                r.window().set_popup_grab(true, noted.get());
                r.window().show()
            }),
            is("popup0", "it grabs with the last release, as the key is up again", move |s| {
                s.frames > 0 && s.grabs == [("popup", release.get(), 0)]
            }),
            act(&r, "close it", |_, r| r.window().hide()),
            closed("popup0"),
            act(&r, "show it for nothing", |_, r| {
                r.window().set_popup_grab(false, None);
                r.window().show()
            }),
            is("popup0", "it doesn't grab", |s| {
                assert!(s.grabs.is_empty());
                s.frames > 0
            }),
            act(&r, "close it", |_, r| r.window().hide()),
            closed("popup0"),
            act(&v, "hold the key, without Shift by now", move |t, v| {
                v.inputs.take();
                type_keys(t, &[(SHIFT, true)]);
                held.set(type_keys(t, &[(P, true)]));
                type_keys(t, &[(SHIFT, false)]);
            }),
            until(&v, "it arrives", move |_, v| keys(v) == 3),
            act(&r, "show it for that", |t, r| {
                r.window().set_popup_grab(true, t.platform.last_press());
                r.window().show()
            }),
            is("popup0", "it grabs with the press", move |s| s.frames > 0 && s.grabs == [("popup", down.get(), 0)]),
        ],
    );
}

fn a_press_on_another_window_closes_a_menu(name: &str) {
    let (v, w, p, q) = (Kept::default(), Kept::default(), Kept::default(), Kept::default());
    let pressed = |v: &View| {
        let press = |e: &InputEvent| matches!(e, InputEvent::PointerPress { .. } | InputEvent::Touch { .. });
        v.inputs.borrow().iter().filter(|e| press(e)).count()
    };
    let (menu, other, second) = (p.clone(), w.clone(), w.clone());
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            open(&w, "two"),
            shown(&w),
            act(&v, "press for a menu", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.point("one", 5.0, 5.0);
                s.button(1, LEFT, true);
                s.button(2, LEFT, false);
            }),
            until(&v, "the press arrives", move |_, v| pressed(v) == 1),
            popup(&p, &v, true),
            is("popup0", "it shows", |s| s.frames > 0),
            act(&v, "press beside it, in its own window", |t, _| {
                let mut s = t.server.get();
                s.button(3, LEFT, true);
                s.button(4, LEFT, false);
            }),
            until(&v, "is for the window to act on", move |_, v| {
                pressed(v) == 2 && !menu.get().heard(&WindowEvent::CloseRequested)
            }),
            act(&w, "press in the other window", |t, _| {
                let mut s = t.server.get();
                s.point("two", 5.0, 5.0);
                s.button(5, LEFT, true);
                s.button(6, LEFT, false);
            }),
            until(&p, "closes the menu", |_, p| p.heard(&WindowEvent::CloseRequested)),
            wait(Duration::from_millis(60)),
            until(&p, "and does nothing else", move |_, _| pressed(&other.get()) == 0),
            act(&p, "hide it", |_, p| p.window().hide()),
            until(&p, "it is gone", |t, _| t.server.get().surfaces.values().all(|s| s.popup.is_none())),
            popup(&q, &v, true),
            is("popup0", "another shows", |s| s.frames > 0),
            act(&w, "a finger in the other window", |t, _| {
                let mut s = t.server.get();
                let (serial, wl) = (s.next(), s.wl("two"));
                let touch = s.devices.touch.as_ref().unwrap();
                touch.down(serial, 7, &wl, 0, 10.0, 11.0);
                touch.frame();
                touch.motion(8, 0, 12.0, 13.0);
                touch.up(serial, 9, 0);
                touch.frame();
            }),
            until(&q, "closes it as well", |_, q| q.heard(&WindowEvent::CloseRequested)),
            wait(Duration::from_millis(60)),
            until(&q, "and does nothing else", move |_, _| pressed(&second.get()) == 0),
        ],
    );
}

/// The compositor has the mouse on the window until it moves, or knew nothing of the menu when it sent the press.
fn a_press_on_what_a_menu_covers_is_for_the_menu(name: &str) {
    let (v, p) = (Kept::default(), Kept::default());
    let clicks = |v: &View| {
        let click = |e: &InputEvent| match e {
            InputEvent::PointerPress { pos, .. } | InputEvent::PointerRelease { pos, .. } => Some((pos.x, pos.y)),
            _ => None,
        };
        v.inputs.borrow().iter().filter_map(click).collect::<Vec<_>>()
    };
    let below = v.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "click for a menu", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.point("one", 25.0, 46.0);
                s.button(1, LEFT, true);
                s.button(2, LEFT, false);
            }),
            until(&v, "the click arrives", move |_, v| clicks(v).len() == 2),
            popup(&p, &v, true),
            is("popup0", "it shows", |s| s.frames > 0),
            act(&p, "click again, without a move", |t, _| {
                let mut s = t.server.get();
                s.button(3, LEFT, true);
                s.motion(4, 26.0, 47.0);
                s.button(5, LEFT, false);
            }),
            until(&p, "the menu gets it", move |_, p| clicks(p) == [(5.0, 16.0), (6.0, 17.0)]),
            act(&p, "move off the menu", move |t, _| {
                assert_eq!(clicks(&below.get()).len(), 2);
                t.server.get().motion(6, 5.0, 5.0);
            }),
            until(&p, "it hears so", |_, p| p.inputs.borrow().last() == Some(&InputEvent::PointerLeave)),
            act(&v, "and click", |t, _| {
                let mut s = t.server.get();
                s.button(7, LEFT, true);
                s.button(8, LEFT, false);
            }),
            until(&v, "the window gets that", move |_, v| clicks(v)[2..] == [(5.0, 5.0), (5.0, 5.0)]),
        ],
    );
}

fn a_press_before_a_menu_shows_is_for_the_menu(name: &str) {
    let (v, p) = (Kept::default(), Kept::default());
    let (below, menu) = (v.clone(), p.clone());
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "click for a menu", |t, _| {
                let mut s = t.server.get();
                s.point("one", 25.0, 46.0);
                s.button(1, LEFT, true);
                s.button(2, LEFT, false);
            }),
            until(&v, "the click arrives", |_, v| v.released()),
            act(&v, "open it and press at once", move |t, v| {
                v.inputs.take();
                let role = WindowRole::Popup { parent: v.window(), anchor: ANCHOR, grab: true, press: None };
                menu.set(t.open(WindowSpec { role, size: Size::new(120.0, 80.0), ..Test::spec("") }));
                t.server.get().button(3, LEFT, true);
            }),
            is("popup0", "it shows", |s| s.frames > 0),
            act(&p, "release", |t, _| {
                t.server.get().button(4, LEFT, false);
            }),
            until(&p, "the menu gets both", |_, p| p.pressed() && p.released()),
            act(&p, "the window gets neither", move |_, _| assert!(!below.get().released())),
        ],
    );
}

fn the_mouse_is_over_what_a_popup_uncovers(name: &str) {
    let (v, p, q) = (Kept::default(), Kept::default(), Kept::default());
    let moved_to = |x, y| {
        move |_: &Test, v: &View| {
            let last = v.inputs.borrow().last().cloned();
            matches!(last, Some(InputEvent::PointerMove { pos, .. }) if pos == Point::new(x, y))
        }
    };
    let upper = q.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "press for a menu", |t, _| {
                let mut s = t.server.get();
                s.point("one", 5.0, 5.0);
                s.button(1, LEFT, true);
                s.button(2, LEFT, false);
            }),
            until(&v, "the click arrives", |_, v| v.released()),
            popup(&p, &v, true),
            is("popup0", "it shows", |s| s.frames > 0),
            popup(&q, &p, true),
            is("popup1", "one of it shows", |s| s.frames > 0),
            act(&q, "point at it", |t, _| {
                t.server.get().point("popup1", 5.0, 6.0);
            }),
            until(&q, "it hears so", moved_to(5.0, 6.0)),
            act(&q, "it goes", |_, q| q.window().hide()),
            until(&p, "the mouse is over the lower one", moved_to(25.0, 36.0)),
            act(&q, "again", |_, q| q.window().show()),
            is("popup1", "it shows again", |s| s.frames > 0),
            act(&q, "point at it", |t, _| {
                t.server.get().point("popup1", 5.0, 6.0);
            }),
            until(&q, "it hears so", moved_to(5.0, 6.0)),
            act(&p, "both go", |_, p| p.window().hide()),
            until(&v, "the mouse is over the window", moved_to(45.0, 66.0)),
            act(&v, "both are gone", move |_, _| assert!(upper.get().heard(&WindowEvent::Hidden))),
        ],
    );
}

const SHIFT: u32 = 42;
const P: u32 = 30;

/// Returns the last serial.
fn type_keys(t: &Test, keys: &[(u32, bool)]) -> u32 {
    let mut s = t.server.get();
    keys.iter().for_each(|(key, down)| s.key(10, *key, *down));
    s.serial
}

/// Returns the serial of its release.
fn p_key(t: &Test) -> u32 {
    type_keys(t, &[(P, true), (P, false)])
}

fn popups_go_with_their_parent(name: &str) {
    let (v, p) = (Kept::default(), Kept::default());
    let (first, again) = (p.clone(), p.clone());
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            popup(&p, &v, false),
            is("popup0", "it shows", |s| s.frames > 0),
            act(&v, "hide the window", |_, v| v.window().hide()),
            until(&v, "both hide", move |t, v| {
                v.heard(&WindowEvent::Hidden)
                    && first.get().heard(&WindowEvent::Hidden)
                    && t.server.get().surfaces.is_empty()
            }),
            act(&v, "show the popup first", move |_, v| {
                again.get().window().show();
                v.window().show();
            }),
            is("popup0", "it waits, and shows", |s| s.frames > 0),
            act(&v, "close the window", |_, v| v.window().close()),
            until(&v, "nothing is left", |t, _| t.server.get().surfaces.is_empty()),
        ],
    );
}

fn popups_of_panels(name: &str) {
    let (v, p) = (Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            popup(&p, &v, false),
            is("popup0", "it shows", |s| s.frames > 0),
            act(&p, "on the panel", |t, _| {
                let s = t.server.get();
                let place = s.named("popup0").unwrap().popup.as_ref().unwrap();
                assert_eq!(place.parent, s.named("bar").unwrap().wl);
                assert_eq!(place.place.on, [20, 30, 50, 10]);
            }),
        ],
    );
}

fn blurs_what_is_behind(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            act(&v, "blur a part", |_, v| v.window().set_blur_region(Some(vec![Rect::new(1.0, 2.0, 30.0, 40.0)]))),
            is("bar", "it is blurred", |s| s.frames > 0 && s.blur.as_deref() == Some(&[[1, 2, 30, 40]])),
            act(&v, "no more", |_, v| v.window().set_blur_region(None)),
            is("bar", "it is clear", |s| s.blur.is_none()),
        ],
    );
}

fn regions_go_with_the_frame(name: &str) {
    let v = Kept::default();
    let slide = |v: &View, to: i32| {
        for x in 1..=to {
            v.window().set_input_region(Some(vec![Rect::new(f64::from(x), 0.0, 30.0, 40.0)]));
        }
    };
    let before = Rc::new(Cell::new((0, 0)));
    let (noted, told, again, still) = (before.clone(), before.clone(), before.clone(), before);
    let note = |t: &Test| t.server.get().named("bar").map(|s| (s.commits, s.frames)).unwrap();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "it shows", |s| s.frames > 0),
            wait(Duration::from_millis(100)),
            act(&v, "slide with nothing to draw", move |t, v| {
                noted.set(note(t));
                slide(v, 20);
            }),
            is("bar", "the last place counts", |s| s.input == Some(vec![[20, 0, 30, 40]])),
            act(&v, "it took one commit", move |t, v| {
                assert_eq!(note(t), (told.get().0 + 1, told.get().1));
                told.set(note(t));
                v.window().set_input_region(Some(vec![Rect::new(20.0, 0.0, 30.0, 40.0)]));
            }),
            wait(Duration::from_millis(50)),
            act(&v, "none for the same place, then slide with a frame", move |t, v| {
                assert_eq!(note(t), again.get());
                v.window().set_input_region(None);
                slide(v, 9);
                v.window().request_frame();
            }),
            is("bar", "that brings it", |s| s.input == Some(vec![[9, 0, 30, 40]])),
            act(&v, "in one commit too", move |t, _| assert_eq!(note(t).0, still.get().0 + 1)),
        ],
    );
}

fn a_frame_that_looks_the_same_takes_no_commit(name: &str) {
    let v = Kept::default();
    let before = Rc::new(Cell::new(0));
    let after = before.clone();
    let commits = |t: &Test| t.server.get().named("bar").map(|s| s.commits).unwrap();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "it shows", |s| s.frames > 0),
            wait(Duration::from_millis(100)),
            act(&v, "ask for a frame", move |t, v| {
                before.set(commits(t));
                v.window().request_frame();
            }),
            wait(Duration::from_millis(50)),
            act(&v, "nothing went out", move |t, _| assert_eq!(commits(t), after.get())),
        ],
    );
}

fn activation_after_pointer_enter(name: &str) {
    let v = Kept::default();
    let entered = Rc::new(Cell::new(0));
    let expected = entered.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "pointer arrives", move |t, _| entered.set(t.server.get().point("one", 5.0, 5.0))),
            until(&v, "pointer moved", |_, v| {
                v.inputs.borrow().iter().any(|e| matches!(e, InputEvent::PointerMove { .. }))
            }),
            act(&v, "activate", |_, v| v.window().activate()),
            until(&v, "by the enter serial", move |t, _| {
                let s = t.server.get();
                let tokens = &s.named("one").unwrap().tokens;
                if tokens.is_empty() {
                    return false;
                }
                assert_eq!(tokens, &[format!("by {}", expected.get())]);
                true
            }),
        ],
    );
}

fn comes_forward(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "a press", |t, _| {
                let mut s = t.server.get();
                s.point("one", 5.0, 5.0);
                s.button(1, LEFT, true);
            }),
            until(&v, "arrives", |_, v| v.pressed()),
            act(&v, "and activates", |_, v| v.window().activate()),
            until(&v, "by its serial", |t, _| {
                let s = t.server.get();
                s.named("one").unwrap().tokens == [format!("by {}", s.serial_of_press())]
            }),
        ],
    );
}

fn layer_state_commits_once(name: &str) {
    let v = Kept::default();
    let count = Rc::new(Cell::new((0, 0)));
    let before = count.clone();
    let sent = count.clone();
    let serial = Rc::new(Cell::new(0));
    let ack = serial.clone();
    let latest = ack.clone();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "shown", |s| s.frames > 0),
            act(&v, "change three properties", move |t, v| {
                let b = t.server.get();
                let s = b.named("bar").unwrap();
                before.set((s.commits, s.frames));
                v.window().set_layer(&LayerSpec { anchors: 15, margins: Insets::default(), ..bar() });
                v.window().set_layer(&LayerSpec { keyboard: 1, ..bar() });
                v.window().set_layer(&LayerSpec { keyboard: 1, exclusive_zone: 18, ..bar() });
                v.window().set_layer(&LayerSpec { keyboard: 1, exclusive_zone: 18, layer: 3, ..bar() });
            }),
            is("bar", "one commit carries them", move |s| {
                let p = &s.layer.as_ref().unwrap().panel;
                if p.level != 3 || s.commits == sent.get().0 {
                    return false;
                }
                assert_eq!((p.keyboard, p.zone), (1, 18));
                assert_eq!(s.layer.as_ref().unwrap().setters, 7);
                assert_eq!((s.commits, s.frames), (sent.get().0 + 1, sent.get().1));
                true
            }),
            act(&v, "repeat its configure", move |t, _| {
                let mut b = t.server.get();
                let n = b.next();
                serial.set(n);
                b.named("bar").unwrap().layer.as_ref().unwrap().wl.configure(n, 1990, 40);
            }),
            wait(Duration::from_millis(50)),
            act(&v, "supersede the unchanged size", move |t, _| {
                let mut b = t.server.get();
                assert_ne!(b.named("bar").unwrap().acked, ack.get());
                let n = b.next();
                ack.set(n);
                b.named("bar").unwrap().layer.as_ref().unwrap().wl.configure(n, 1990, 40);
            }),
            wait(Duration::from_millis(50)),
            is("bar", "no empty commit", move |s| {
                assert_eq!((s.commits, s.frames), (count.get().0 + 1, count.get().1));
                true
            }),
            act(&v, "change keyboard", |_, v| {
                v.window().set_layer(&LayerSpec { keyboard: 0, exclusive_zone: 18, layer: 3, ..bar() });
            }),
            is("bar", "latest ack precedes state commit", move |s| {
                s.layer.as_ref().unwrap().panel.keyboard == 0 && s.ack_at_commit == latest.get()
            }),
        ],
    );
}

fn only_changed_regions_go_out(name: &str) {
    let v = Kept::default();
    let commits = Rc::new(Cell::new(0));
    let before = commits.clone();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "shown", |s| s.frames > 0),
            act(&v, "transparent and taking all input by default", move |t, v| {
                let b = t.server.get();
                let s = b.named("bar").unwrap();
                assert_eq!((s.input_requests, s.opaque_requests), (0, 0));
                before.set(s.commits);
                v.window().set_input_region(Some(vec![Rect::new(1.1, 2.1, 4.0, 5.0)]));
            }),
            is("bar", "outward rounding", |s| s.input == Some(vec![[1, 2, 5, 6]])),
            act(&v, "still the same pixels", |_, v| {
                v.window().set_input_region(Some(vec![Rect::new(1.2, 2.2, 4.0, 5.0)]))
            }),
            wait(Duration::from_millis(50)),
            act(&v, "opaque only", |_, v| v.window().set_opaque_region(Some(vec![Rect::new(0.0, 0.0, 3.0, 4.0)]))),
            is("bar", "one request each", move |s| {
                if s.opaque_requests == 0 || s.commits < commits.get() + 2 {
                    return false;
                }
                assert_eq!((s.input_requests, s.opaque_requests, s.commits), (1, 1, commits.get() + 2));
                true
            }),
            act(&v, "an empty input region", |_, v| v.window().set_input_region(Some(vec![]))),
            is("bar", "empty", |s| s.input == Some(vec![])),
            act(&v, "back to the default", |_, v| v.window().set_input_region(None)),
            is("bar", "all input", |s| s.input.is_none() && s.input_requests == 3 && s.opaque_requests == 1),
        ],
    );
}

fn unchanged_animation_step_needs_no_commit(name: &str) {
    let v = Kept::default();
    let before = Rc::new(Cell::new((0, 0)));
    let count = before.clone();
    let (drawn, asked) = (Rc::new(RefCell::new(Vec::new())), RefCell::new(Vec::new()));
    let steps = drawn.clone();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, bar),
            is("bar", "one picture", |s| s.frames == 1),
            act(&v, "an animation nobody sees", move |t, v| {
                let s = t.server.get();
                let bar = s.named("bar").unwrap();
                before.set((bar.commits, v.frames.get()));
                let drawn = drawn.clone();
                *v.each.borrow_mut() = Some(Box::new(move |w| {
                    drawn.borrow_mut().push(Instant::now());
                    w.request_frame();
                }));
                v.window().request_frame();
            }),
            until(&v, "twenty steps", move |t, v| {
                let (commits, frames) = count.get();
                if v.frames.get() < frames + 20 {
                    return false;
                }
                let s = t.server.get();
                let bar = s.named("bar").unwrap();
                assert_eq!((bar.commits, bar.frames), (commits, 1));
                true
            }),
            // Its steps are far apart by now, and what else asks for a frame must not wait for one.
            until(&v, "a frame at once", move |_, v| {
                let (steps, mut asked) = (steps.borrow(), asked.borrow_mut());
                if steps.len() >= 20 + 3 * asked.len() && asked.len() < 8 {
                    asked.push((steps.len(), Instant::now()));
                    v.window().request_frame();
                }
                let waits = asked.iter().filter_map(|(n, at)| Some(steps.get(*n)?.duration_since(*at)));
                let waits = waits.collect::<Vec<_>>();
                if waits.len() == 8 {
                    assert!(waits.iter().any(|w| *w < Duration::from_millis(5)), "{waits:?}");
                }
                waits.len() == 8
            }),
        ],
    );
}

fn keyboard_map(name: &str, mask: Option<Vec<[i32; 4]>>) {
    let initial = mask.clone();
    let v = Kept::default();
    let opening = v.clone();
    run(
        name,
        Options::default(),
        vec![
            step("request the keyboard after show", move |t| {
                let role = WindowRole::Layer(bar());
                let view = t.open(WindowSpec { role, transparent: true, ..Test::spec("") });
                let expected = initial.clone();
                view.window().set_input_region(expected.as_ref().map(|boxes| {
                    boxes.iter().map(|&[x, y, w, h]| Rect::new(x as _, y as _, w as _, h as _)).collect()
                }));
                view.window().set_layer(&LayerSpec { keyboard: 1, ..bar() });
                let server = t.server.clone();
                let weak = Rc::downgrade(&view);
                view.each.replace(Some(Box::new(move |_| {
                    let view = weak.upgrade().unwrap();
                    if view.frames.get() != 1 {
                        return;
                    }
                    assert!(!view.heard(&WindowEvent::Shown));
                    let state = server.get();
                    let s = state.named("bar").unwrap();
                    assert_eq!(s.layer.as_ref().unwrap().panel.keyboard, 1);
                    assert_eq!((s.commits, s.frames, s.buffer), (2, 1, Some((1, 1))));
                    assert_eq!(s.input, expected);
                })));
                opening.set(view)
            }),
            until(&v, "shown", |_, v| v.heard(&WindowEvent::Shown)),
            is("bar", "the picture accepts the pointer", move |s| {
                if s.frames < 2 {
                    return false;
                }
                assert_eq!((s.commits, s.frames), (3, 2));
                assert_eq!(s.input, mask);
                assert_eq!(s.input_requests, if mask.is_some() { 1 } else { 0 });
                assert_ne!(s.buffer, Some((1, 1)));
                true
            }),
        ],
    );
}

fn on_demand_keyboard_waits_for_the_picture(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, || LayerSpec { keyboard: 2, ..bar() }),
            until(&v, "shown", |_, v| v.heard(&WindowEvent::Shown)),
            is("bar", "one buffer", |s| {
                if s.frames == 0 {
                    return false;
                }
                assert_eq!((s.commits, s.frames), (2, 1));
                assert_eq!(s.layer.as_ref().unwrap().panel.keyboard, 2);
                true
            }),
        ],
    );
}

fn escape_precedes_a_request(name: &str, typing: bool) {
    let v = Kept::default();
    let sent = Rc::new(Cell::new(false));
    let wrote = sent.clone();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, || LayerSpec { keyboard: 1, ..bar() }),
            is("bar", "mapped", |s| s.frames > 0),
            act(&v, "take focus", |t, _| t.server.get().focus("bar")),
            until(&v, "active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            act(&v, "ask just after Escape", move |t, v| {
                let (server, asked, wake) = (t.server.clone(), t.asked.clone(), t.platform.waker());
                let sent = sent.clone();
                let escape = move |_: &dyn Window| {
                    if sent.replace(true) {
                        return;
                    }
                    let mut server = server.get();
                    server.key(1, 1, true);
                    server.key(2, 1, false);
                    server.handle.flush_clients().unwrap();
                    asked.set(true);
                    wake();
                };
                if typing {
                    v.on_press.replace(Some(Box::new(escape)));
                    p_key(t);
                    return;
                }
                v.each.replace(Some(Box::new(escape)));
                v.window().request_frame();
            }),
            until(&v, "the next wake", move |_, _| wrote.get()),
            act(&v, "Escape came first", |_, v| {
                assert!(matches!(v.inputs.borrow().last(), Some(InputEvent::Key(k)) if k.key == ESCAPE && !k.pressed));
            }),
        ],
    );
}

const ESCAPE: u32 = 0x0100_0000;

/// Closes the panel with the first key and sends the rest at once.
fn type_through_escape(t: &Test, v: &View, keys: &[u32]) {
    v.on_press.replace(Some(Box::new(|w| w.set_layer(&bar()))));
    let mut server = t.server.get();
    server.focus("bar");
    for key in [1].iter().chain(keys) {
        server.key(1, *key, true);
        server.key(2, *key, false);
    }
}

fn typed(v: &View) -> String {
    let keys = v.inputs.borrow();
    let pressed = keys.iter().filter_map(|k| match k {
        InputEvent::Key(k) if k.pressed && k.key != ESCAPE => Some(k.text.as_str()),
        _ => None,
    });
    pressed.collect()
}

/// Lets the loop turn without anything else to do.
fn turns(count: u32) -> Step {
    let from = Cell::new(None);
    step("some turns", move |t| {
        let first = from.get().unwrap_or(t.wakes.get());
        from.set(Some(first));
        t.wakes.get() >= first + count
    })
}

fn keys_before_leave_stay_with_the_panel(name: &str) {
    let (a, b) = (Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            panel(&a, || LayerSpec { keyboard: 1, ..bar() }),
            is("bar", "mapped", |s| s.frames > 0),
            open(&b, "other"),
            is("other", "mapped", |s| s.frames > 0),
            act(&a, "leave between letters", |t, v| {
                type_through_escape(t, v, &[46]);
                let mut server = t.server.get();
                server.unfocus("bar");
                server.focus("other");
                server.key(3, 30, true);
                server.key(4, 30, false);
            }),
            until(&b, "the second letter arrives", |_, v| typed(v) == "a"),
            until(&a, "the panel kept the first", |_, v| typed(v) == "c"),
        ],
    );
}

fn keys_follow_a_panel_reopened_after_escape(name: &str) {
    let v = Kept::default();
    let presses: Rc<RefCell<BTreeSet<Option<u64>>>> = Rc::default();
    let noted = presses.clone();
    let exclusive = || LayerSpec { keyboard: 1, ..bar() };
    run(
        name,
        Options::default(),
        vec![
            panel(&v, exclusive),
            is("bar", "mapped", |s| s.frames > 0),
            act(&v, "type through Escape", move |t, v| {
                let (platform, noted) = (t.platform.clone(), noted.clone());
                v.on_key.replace(Some(Box::new(move || {
                    noted.borrow_mut().insert(platform.last_press());
                })));
                type_through_escape(t, v, &[46, 30]);
            }),
            until(&v, "Escape closed the panel", |_, v| !v.inputs.borrow().is_empty()),
            turns(3),
            act(&v, "reopen before the keyboard leaves", move |t, v| {
                assert_eq!(typed(v), "", "the field is about to be cleared");
                v.window().set_layer(&exclusive());
                let mut server = t.server.get();
                server.key(3, 46, true);
                server.key(4, 46, false);
            }),
            until(&v, "letters reach the reopened panel in order", |_, v| typed(v) == "cac"),
            act(&v, "each was told with its own press", move |_, _| assert_eq!(presses.borrow().len(), 4)),
        ],
    );
}

fn keys_wait_until_a_reopened_panel_is_ready(name: &str) {
    let v = Kept::default();
    let exclusive = || LayerSpec { keyboard: 1, ..bar() };
    run(
        name,
        Options::default(),
        vec![
            panel(&v, exclusive),
            is("bar", "mapped", |s| s.frames > 0),
            act(&v, "type through Escape", |t, v| type_through_escape(t, v, &[46])),
            until(&v, "Escape closed the panel", |_, v| !v.inputs.borrow().is_empty()),
            act(&v, "reopen with work put off", move |t, v| {
                v.window().set_layer(&exclusive());
                t.unsettled.set(true);
            }),
            turns(3),
            act(&v, "finish opening", |t, v| {
                assert_eq!(typed(v), "", "the field is about to be cleared");
                t.unsettled.set(false);
            }),
            until(&v, "the letter comes after", |_, v| typed(v) == "c"),
        ],
    );
}

fn keys_wait_for_a_close_that_was_put_off(name: &str) {
    let v = Kept::default();
    let exclusive = || LayerSpec { keyboard: 1, ..bar() };
    run(
        name,
        Options::default(),
        vec![
            panel(&v, exclusive),
            is("bar", "mapped", |s| s.frames > 0),
            act(&v, "type through Escape", |t, v| {
                type_through_escape(t, v, &[46]);
                v.on_press.take();
                t.unsettled.set(true);
            }),
            until(&v, "Escape arrived", |_, v| !v.inputs.borrow().is_empty()),
            turns(3),
            act(&v, "close and reopen", move |t, v| {
                assert_eq!(typed(v), "", "the panel is about to close");
                v.window().set_layer(&bar());
                v.window().set_layer(&exclusive());
                t.unsettled.set(false);
            }),
            until(&v, "the letter comes after", |_, v| typed(v) == "c"),
        ],
    );
}

fn keys_reach_a_panel_that_keeps_the_keyboard(name: &str) {
    let v = Kept::default();
    let from = Rc::new(Cell::new(None));
    let since = from.clone();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, || LayerSpec { keyboard: 1, ..bar() }),
            is("bar", "mapped", |s| s.frames > 0),
            act(&v, "type through Escape", move |t, v| {
                type_through_escape(t, v, &[46]);
                from.set(Some(Instant::now()));
            }),
            until(&v, "the letter comes without a leave", |_, v| typed(v) == "c"),
            act(&v, "soon", move |_, _| assert!(since.get().unwrap().elapsed() < Duration::from_secs(5))),
        ],
    );
}

fn first_picture_takes_focus(name: &str) {
    let v = Kept::default();
    let spec = || LayerSpec { anchors: 15, margins: Insets::default(), exclusive_zone: 0, ..bar() };
    run(
        name,
        Options::default(),
        vec![
            step("open and take focus", move |t| {
                let role = WindowRole::Layer(spec());
                let view = t.hidden(WindowSpec { role, ..Test::spec("") });
                view.window().set_input_region(Some(vec![]));
                view.window().show();
                view.window().set_input_region(Some(vec![Rect::new(1.0, 2.0, 30.0, 40.0)]));
                view.window().set_layer(&LayerSpec { keyboard: 1, ..spec() });
                v.set(view)
            }),
            is("bar", "only anchor and focus", |s| {
                if s.frames == 0 {
                    return false;
                }
                let l = s.layer.as_ref().unwrap();
                assert_eq!((s.input_requests, s.input.as_deref()), (1, Some([[1, 2, 30, 40]].as_slice())));
                assert_eq!((l.panel.keyboard, l.setters, s.commits, s.frames), (1, 2, 2, 1));
                true
            }),
        ],
    );
}

fn swap_before_hide(name: &str, rest: bool) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            panel(&v, || LayerSpec { anchors: 1, ..bar() }),
            act(&v, "before a listener connects", move |_, v| v.transparent.set(!rest)),
            until(&v, "mapped", |_, v| v.heard(&WindowEvent::Shown)),
            act(&v, "clear a full canvas", move |_, v| {
                if rest {
                    v.transparent.set(true);
                    v.window().request_frame();
                }
            }),
            is("bar", "mapped on one pixel", |s| s.buffer == Some((1, 1))),
            act(&v, "a listener needs the next picture", |_, v| {
                v.transparent.set(false);
                v.frames.set(0);
                v.window().request_frame();
            }),
            until(&v, "frame", |_, v| v.frames.get() > 0),
            act(&v, "hide on the turn after the swap", |_, v| v.window().hide()),
            step("withdrawn", move |t| {
                let s = t.server.get();
                if s.named("bar").is_some() {
                    return false;
                }
                assert_eq!(s.retired_frames, if rest { 4 } else { 2 });
                true
            }),
        ],
    );
}

fn pixel_to_picture(name: &str, preferred_scale: u32, pixels: (i32, i32)) {
    let v = Kept::default();
    run(
        name,
        Options { preferred_scale, ..Options::default() },
        vec![
            panel(&v, || LayerSpec { anchors: 1, ..bar() }),
            act(&v, "transparent display list", |_, v| v.transparent.set(true)),
            until(&v, "shown", |_, v| v.heard(&WindowEvent::Shown)),
            is("bar", "only a pixel", |s| {
                if s.frames == 0 {
                    return false;
                }
                assert_eq!(
                    (s.commits, s.frames, s.frame_requests, s.buffer, s.viewport),
                    (2, 1, 1, Some((1, 1)), (300, 40))
                );
                true
            }),
            act(&v, "draw", |_, v| {
                v.transparent.set(false);
                v.window().request_frame();
            }),
            is("bar", "the next buffer is the picture", move |s| {
                if s.frames < 2 {
                    return false;
                }
                assert_eq!(
                    (s.commits, s.frames, s.frame_requests, s.buffer, s.viewport),
                    (3, 2, 2, Some(pixels), (300, 40))
                );
                true
            }),
            act(&v, "clear", |_, v| {
                v.transparent.set(true);
                v.window().request_frame();
            }),
            is("bar", "rest on one pixel", |s| {
                if s.frames < 4 {
                    return false;
                }
                assert_eq!((s.commits, s.frames, s.frame_requests, s.buffer), (5, 4, 3, Some((1, 1))));
                true
            }),
            act(&v, "draw again", |_, v| {
                v.transparent.set(false);
                v.window().request_frame();
            }),
            is("bar", "new canvas", move |s| {
                if s.frames < 5 {
                    return false;
                }
                assert_eq!((s.commits, s.frames, s.frame_requests, s.buffer), (6, 5, 4, Some(pixels)));
                true
            }),
        ],
    );
}

fn empty_panel_without_viewporter(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options { no_viewport: true, ..Options::default() },
        vec![
            panel(&v, || LayerSpec { anchors: 1, ..bar() }),
            act(&v, "no content", |_, v| v.input_only.set(true)),
            is("bar", "ordinary buffer", |s| {
                if s.frames == 0 {
                    return false;
                }
                assert_eq!((s.commits, s.frames, s.frame_requests), (2, 1, 1));
                assert_ne!(s.buffer, Some((1, 1)));
                true
            }),
        ],
    );
}
