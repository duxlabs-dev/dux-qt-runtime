use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_scene::*;
use wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode;
use wayland_protocols::xdg::shell::server::xdg_toplevel::State;

use super::captures::needs_shared_memory;
use super::client::{Case, Step, Test, View, run};
use super::input::{act, hears, open, until};
use super::server::Options;

pub const CASES: &[Case] = &[
    ("missing_configure_releases_background_work", missing_configure_releases_background_work),
    ("first_frame_precedes_background_work", first_frame_precedes_background_work),
    ("a_dialog_follows_its_parents_first_buffer", a_dialog_follows_its_parents_first_buffer),
    ("opens_and_resizes", opens_and_resizes),
    ("same_toplevel_size_only_needs_ack", same_toplevel_size_only_needs_ack),
    ("a_size_taken_back_is_committed", a_size_taken_back_is_committed),
    ("rests_when_nothing_changes", rests_when_nothing_changes),
    ("a_still_window_keeps_its_picture_after_cleanup", a_still_window_keeps_its_picture_after_cleanup),
    ("a_still_window_keeps_one_buffer", a_still_window_keeps_one_buffer),
    ("no_window_rests_while_another_opens", no_window_rests_while_another_opens),
    ("keeps_its_images_if_refused", keeps_its_images_if_refused),
    ("a_still_window_never_shows_what_a_lost_gpu_drew", a_still_window_never_shows_what_a_lost_gpu_drew),
    ("a_window_opens_without_a_gpu", a_window_opens_without_a_gpu),
    ("closing_waits_for_nobody", closing_waits_for_nobody),
    ("a_window_hides_one_that_was_just_drawn", a_window_hides_one_that_was_just_drawn),
    ("frames_follow_the_compositor", frames_follow_the_compositor),
    ("a_frame_that_looks_the_same_is_not_shown", a_frame_that_looks_the_same_is_not_shown),
    ("two_windows_share_surface_modes", two_windows_share_surface_modes),
    ("two_windows_keep_the_full_rate", two_windows_keep_the_full_rate),
    ("states_and_wishes", states_and_wishes),
    ("refused_state", refused_state),
    ("hides_and_shows_again", hides_and_shows_again),
    ("a_closed_window_waits_for_no_frame", a_closed_window_waits_for_no_frame),
    ("a_quick_reopen_keeps_the_canvas", a_quick_reopen_keeps_the_canvas),
    ("frames_itself_without_a_manager", frames_itself_without_a_manager),
    ("asks_for_a_frame_it_may_not_draw", asks_for_a_frame_it_may_not_draw),
    ("whole_scales_without_fractions", whole_scales_without_fractions),
    ("outputs_come_and_go", outputs_come_and_go),
    ("goes_on_after_the_gpu_was_lost", goes_on_after_the_gpu_was_lost),
    ("a_lost_gpu_repaints_every_window", a_lost_gpu_repaints_every_window),
    ("a_gpu_that_stays_away_repaints_every_window", a_gpu_that_stays_away_repaints_every_window),
];

/// The window of a case, between its steps.
#[derive(Clone, Default)]
pub struct Kept(Rc<RefCell<Option<Rc<View>>>>);

impl Kept {
    pub fn set(&self, v: Rc<View>) -> bool {
        *self.0.borrow_mut() = Some(v);
        true
    }

    pub fn get(&self) -> Rc<View> {
        self.0.borrow().clone().expect("a window")
    }
}

pub fn step(what: &'static str, f: impl FnMut(&Test) -> bool + 'static) -> Step {
    (what, Box::new(f))
}

pub fn wait(d: Duration) -> Step {
    let from = Cell::new(None);
    step("time passes", move |_| {
        let at = from.get().unwrap_or_else(Instant::now);
        from.set(Some(at));
        at.elapsed() >= d
    })
}

pub fn shown(v: &Kept) -> Step {
    let v = v.clone();
    // The compositor hears of the frame a little after we are told.
    step("the window shows", move |t| {
        v.get().heard(&WindowEvent::Shown) && t.server.get().window().is_some_and(|w| w.frames > 0)
    })
}

fn missing_configure_releases_background_work(name: &str) {
    let since = Rc::new(Cell::new(Instant::now()));
    let start = since.clone();
    let v = Kept::default();
    let a = v.clone();
    run(
        name,
        Options::default(),
        vec![
            step("open without a configure", move |t| {
                t.server.get().hold_configure = true;
                start.set(Instant::now());
                t.incubation.set(1);
                a.set(t.open(Test::spec("held")))
            }),
            step("the first frame wait expires", move |t| {
                if t.incubation.get() > 0 {
                    return false;
                }
                assert!(since.get().elapsed() >= Duration::from_secs(1));
                assert_eq!(v.get().frames.get(), 0);
                true
            }),
        ],
    );
}

fn first_frame_precedes_background_work(name: &str) {
    let v = Kept::default();
    let a = v.clone();
    run(
        name,
        Options::default(),
        vec![
            step("queue work without a window", |t| {
                t.incubation.set(1);
                true
            }),
            step("the work can open a window", move |t| {
                if t.incubation.get() > 0 {
                    return false;
                }
                t.incubation.set(2);
                let view = t.open(Test::spec("first"));
                let pending = t.incubation.clone();
                let first = Cell::new(true);
                *view.each.borrow_mut() = Some(Box::new(move |_| {
                    if first.replace(false) {
                        assert_eq!(pending.get(), 2);
                    }
                }));
                a.set(view)
            }),
            step("background work resumes", |t| t.incubation.get() == 0),
            shown(&v),
        ],
    );
}

fn goes_on_after_the_gpu_was_lost(name: &str) {
    let v = Kept::default();
    let frames = Rc::new(Cell::new(0));
    let (before, start) = (frames.clone(), frames.clone());
    run(
        name,
        Options { seat: false, ..Options::default() },
        vec![
            open(&v, "first"),
            shown(&v),
            act(&v, "the GPU is lost", move |t, v| {
                before.set(t.server.get().window().unwrap().frames);
                t.platform.lose_gpu();
                v.window().request_frame();
            }),
            step("another draws the window", move |t| {
                let s = t.server.get();
                let shown = s.window().unwrap().frames > frames.get();
                shown && s.window().unwrap().buffer == Some((450, 300))
            }),
            act(&v, "it moves", |_, v| {
                v.busy.set(true);
                v.window().request_frame();
            }),
            step("and goes on", move |t| t.server.get().window().unwrap().frames > start.get() + 5),
        ],
    );
}

fn a_lost_gpu_repaints_every_window(name: &str) {
    repaints_every_window(name, |t| t.platform.lose_gpu());
}

fn a_gpu_that_stays_away_repaints_every_window(name: &str) {
    repaints_every_window(name, |t| t.platform.miss_gpu());
}

fn repaints_every_window(name: &str, lose: fn(&Test)) {
    let (a, b) = (Kept::default(), Kept::default());
    let before = Rc::new(Cell::new(0));
    let count = before.clone();
    run(
        name,
        Options { seat: false, ..Options::default() },
        vec![
            open(&a, "first"),
            shown(&a),
            open(&b, "second"),
            shown(&b),
            wait(Duration::from_millis(200)),
            act(&b, "the GPU is lost and only the second draws", move |t, b| {
                count.set(t.server.get().named("first").unwrap().frames);
                lose(t);
                b.window().request_frame();
            }),
            step("the first is drawn anew", move |t| t.server.get().named("first").unwrap().frames > before.get()),
        ],
    );
}

fn opens_and_resizes(name: &str) {
    let v = Kept::default();
    let (a, b, c) = (v.clone(), v.clone(), v.clone());
    let asked = Cell::new(0);
    run(
        name,
        Options { seat: false, ..Options::default() },
        vec![
            step("open", move |t| {
                let mut spec = Test::spec("first");
                (spec.min, spec.max) = (Size::new(100.0, 50.0), Size::new(900.0, f64::INFINITY));
                a.set(t.open(spec))
            }),
            shown(&v),
            step("its first frame is right", |t| {
                let s = t.server.get();
                let w = s.window().unwrap();
                assert_eq!((w.title.as_str(), w.app_id.as_str()), ("first", "dux.test"));
                // The scale of 1.5 is known from the output ahead of any event.
                assert_eq!((w.buffer, w.viewport, w.geometry), (Some((450, 300)), (300, 200), (300, 200)));
                assert_eq!((w.min, w.max), ((100, 50), (900, 0)));
                assert_eq!(w.decoration, Some(Mode::ServerSide));
                true
            }),
            step("many configures", move |t| {
                let mut s = t.server.get();
                asked.set((0..20).map(|i| s.configure("first", (400 + i, 301), &[State::Activated])).last().unwrap());
                true
            }),
            step("the last counts", move |t| {
                let view = b.get();
                let s = t.server.get();
                let w = s.window().unwrap();
                w.buffer == Some((629, 452)) && w.viewport == (419, 301) && view.window().size().w == 419.0
            }),
            step("in few frames", move |t| {
                let view = c.get();
                assert!(t.server.get().window().unwrap().frames < 10);
                assert!(view.heard(&WindowEvent::ActiveChanged(true)));
                view.window().set_size(Size::new(250.0, 120.0));
                true
            }),
            step("its own size", |t| t.server.get().window().unwrap().viewport == (250, 120)),
        ],
    );
}

fn rests_when_nothing_changes(name: &str) {
    let v = Kept::default();
    let seen = Rc::new(Cell::new(0));
    let before = seen.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "still"),
            shown(&v),
            wait(Duration::from_millis(60)),
            act(&v, "count", move |_, v| before.set(v.frames.get())),
            wait(Duration::from_millis(200)),
            act(&v, "no more were asked for", move |t, v| {
                assert_eq!(v.frames.get(), seen.get());
                assert!(t.server.get().window().unwrap().frames <= 2);
            }),
        ],
    );
}

/// Whether the window shows a buffer that the compositor made for us, and not one of the driver's.
fn is_ours(t: &Test) -> Option<bool> {
    use wayland_server::Resource;
    let s = t.server.get();
    Some(s.named("still")?.shown.as_ref()?.id().protocol_id() >= 0xff00_0000)
}

pub fn open_large(v: &Kept) -> Step {
    let v = v.clone();
    step("open a large one", move |t| {
        v.set(t.open(WindowSpec { size: Size::new(900.0, 700.0), ..Test::spec("still") }))
    })
}

fn repaint(v: &Kept, size: f64) -> Step {
    let v = v.clone();
    step("something changes", move |_| {
        v.get().window().set_size(Size::new(900.0, size));
        true
    })
}

fn a_still_window_keeps_its_picture_after_cleanup(name: &str) {
    needs_shared_memory();
    fn picture(revision: u64, color: Color) -> Rc<DisplayList> {
        let rect = Rect::new(0., 0., 32., 32.);
        let fill = RectCmd {
            rect,
            radii: [0.; 4],
            fill: Paint::Solid(color),
            border: 0.,
            border_color: Color::TRANSPARENT,
            antialias: false,
        };
        let texture = TextureDef {
            id: TextureId(1),
            list: Rc::new(DisplayList { cmds: vec![fill.into()] }),
            source_rect: rect,
            size: None,
            mipmap: false,
            samples: 0,
            revision,
        };
        let image = ImageCmd {
            source: TextureSource::Texture(texture.id),
            src: Rect::default(),
            dst: rect,
            radii: [0.; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        };
        Rc::new(DisplayList { cmds: vec![texture.into(), image.into()] })
    }
    let (v, other) = (Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            open_large(&v),
            act(&v, "draw a texture", |_, v| {
                v.list.replace(picture(1, Color::BLACK));
                v.window().request_frame();
            }),
            step("it rests", |t| is_ours(t) == Some(true)),
            open(&other, "other"),
            shown(&other),
            act(&v, "discard the texture and ask for the same frame", |t, v| {
                t.platform.rest();
                v.frames.set(0);
                v.list.replace(picture(1, Color::BLACK));
                v.window().request_frame();
            }),
            until(&v, "the update ran", |_, v| v.frames.get() > 0),
            wait(Duration::from_millis(150)),
            act(&v, "still showing the same buffer", |t, v| {
                assert_eq!(is_ours(t), Some(true));
                v.list.replace(picture(2, Color::WHITE));
                v.window().request_frame();
            }),
            step("the new revision wakes it", |t| is_ours(t) == Some(false)),
        ],
    );
}

fn a_still_window_keeps_one_buffer(name: &str) {
    needs_shared_memory();
    let v = Kept::default();
    let size = |h| {
        step("of its size", move |t| {
            let s = t.server.get();
            let w = s.window().unwrap();
            assert_eq!((w.buffer, w.viewport), (Some((1350, h * 3 / 2)), (900, h)));
            true
        })
    };
    let count = Rc::new(Cell::new(0));
    let (seen, before) = (v.clone(), count.clone());
    let (busy, many, calm) = (v.clone(), v.clone(), v.clone());
    let (other, old) = (Kept::default(), Rc::new(RefCell::new(None)));
    let lost = old.clone();
    run(
        name,
        Options::default(),
        vec![
            open_large(&v),
            shown(&v),
            step("with the driver's", |t| is_ours(t) == Some(false)),
            step("it rests", |t| is_ours(t) == Some(true)),
            size(700),
            step("count", move |_| {
                before.set(seen.get().frames.get());
                true
            }),
            repaint(&v, 600.0),
            step("it wakes", |t| is_ours(t) == Some(false) && t.server.get().window().unwrap().viewport.1 == 600),
            size(600),
            step("without asking for frames, and moves", move |_| {
                let v = busy.get();
                assert!(v.frames.get() <= count.get() + 2);
                v.busy.set(true);
                v.window().request_frame();
                true
            }),
            step("many frames", move |_| many.get().frames.get() > 20),
            step("with the driver's again", move |t| {
                calm.get().busy.set(false);
                is_ours(t) == Some(false)
            }),
            step("it rests again", |t| is_ours(t) == Some(true)),
            step("the GPU is lost, which another window finds out", move |t| {
                let s = t.server.get();
                old.replace(s.window().unwrap().shown.clone());
                drop(s);
                t.platform.lose_gpu();
                other.set(t.open(Test::spec("small")))
            }),
            step("the still one shows a buffer of the new GPU", move |t| {
                let s = t.server.get();
                let shown = &s.named("still").unwrap().shown;
                shown.is_some() && *shown != *lost.borrow()
            }),
            step("and rests on another", |t| is_ours(t) == Some(true)),
        ],
    );
}

fn a_still_window_never_shows_what_a_lost_gpu_drew(name: &str) {
    needs_shared_memory();
    let v = Kept::default();
    let drawn = Rc::new(Cell::new(0));
    let before = drawn.clone();
    run(
        name,
        Options::default(),
        vec![
            step("hold the answers", |t| {
                t.server.get().shots.held = Some(Vec::new());
                true
            }),
            open_large(&v),
            shown(&v),
            step("it wants to rest", |t| t.server.get().shots.held.as_ref().is_some_and(|h| !h.is_empty())),
            step("the GPU is lost before the answer", move |t| {
                t.platform.lose_gpu();
                let mut s = t.server.get();
                before.set(s.window().unwrap().frames);
                let held = s.shots.held.take().unwrap();
                held.iter().for_each(|(params, buffer)| params.created(buffer));
                true
            }),
            step("it is drawn anew first", move |t| {
                let frames = t.server.get().window().unwrap().frames;
                let again = frames > drawn.get();
                assert!(!again || is_ours(t) == Some(false));
                again
            }),
            step("and rests then", |t| is_ours(t) == Some(true)),
        ],
    );
}

fn a_window_opens_without_a_gpu(name: &str) {
    let v = Kept::default();
    let a = v.clone();
    run(
        name,
        Options::default(),
        vec![
            step("open it while there is none", move |t| {
                t.platform.miss_gpu();
                a.set(t.open(Test::spec("first")))
            }),
            shown(&v),
        ],
    );
}

fn no_window_rests_while_another_opens(name: &str) {
    needs_shared_memory();
    let (v, small) = (Kept::default(), Kept::default());
    let opened = Rc::new(Cell::new(None::<Instant>));
    let since = opened.clone();
    run(
        name,
        Options::default(),
        vec![
            open_large(&v),
            shown(&v),
            wait(Duration::from_millis(400)),
            step("another opens", move |t| {
                opened.set(Some(Instant::now()));
                small.set(t.open(Test::spec("small")))
            }),
            step("it rests a second later", move |t| {
                let rests = is_ours(t) == Some(true);
                assert!(!rests || since.get().unwrap().elapsed() >= Duration::from_secs(1));
                rests
            }),
        ],
    );
}

fn keeps_its_images_if_refused(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            step("refuse", |t| {
                t.server.get().shots.refuses = true;
                true
            }),
            open_large(&v),
            shown(&v),
            wait(Duration::from_millis(1300)),
            repaint(&v, 600.0),
            step("it draws on", |t| {
                assert_eq!(is_ours(t), Some(false));
                t.server.get().window().unwrap().viewport.1 == 600
            }),
        ],
    );
}

fn keeps_pace(v: &View) {
    let times = v.times.borrow();
    let gaps: Vec<_> = times.windows(2).skip(5).map(|w| w[1].saturating_duration_since(w[0])).collect();
    assert!(gaps.iter().all(|g| *g >= Duration::from_millis(4)), "{gaps:?}");
}

fn frames_follow_the_compositor(name: &str) {
    let v = Kept::default();
    let (a, b) = (v.clone(), v.clone());
    let seen = Rc::new(Cell::new(0));
    let (before, paused) = (seen.clone(), seen.clone());
    run(
        name,
        Options::default(),
        vec![
            step("open", move |t| {
                let view = t.open(Test::spec("busy"));
                view.busy.set(true);
                a.set(view)
            }),
            step("some frames", move |_| b.get().frames.get() >= 30),
            act(&v, "each has a refresh of its own", |_, v| keeps_pace(v)),
            step("nobody looks", |t| {
                t.server.get().visible = false;
                true
            }),
            wait(Duration::from_millis(60)),
            step("count", move |t| {
                before.set(t.server.get().window().unwrap().frames);
                true
            }),
            wait(Duration::from_millis(150)),
            step("so nothing is drawn", move |t| {
                assert_eq!(t.server.get().window().unwrap().frames, seen.get());
                t.server.get().visible = true;
                true
            }),
            step("and then again", move |t| t.server.get().window().unwrap().frames > paused.get() + 10),
        ],
    );
}

fn a_frame_that_looks_the_same_is_not_shown(name: &str) {
    let v = Kept::default();
    let (a, b) = (v.clone(), v.clone());
    run(
        name,
        Options::default(),
        vec![
            step("open", move |t| {
                let view = t.open(Test::spec("same"));
                view.same.set(true);
                view.busy.set(true);
                a.set(view)
            }),
            step("frames are asked for as the screen refreshes", move |_| b.get().frames.get() >= 30),
            act(&v, "without another buffer", |t, v| {
                keeps_pace(v);
                assert!(t.server.get().window().unwrap().frames <= 3);
            }),
        ],
    );
}

/// Both are drawn in the same turn, and the picture of the other has to arrive.
fn a_window_hides_one_that_was_just_drawn(name: &str) {
    let (a, b) = (Kept::default(), Kept::default());
    let (first, second) = (a.clone(), b.clone());
    run(
        name,
        Options { eager: true, ..Options::default() },
        vec![
            open(&a, "first"),
            shown(&a),
            open(&b, "second"),
            shown(&b),
            act(&b, "both move, and the second hides and shows the first", move |_, v| {
                let other = first.get();
                let frames = Cell::new(0);
                *v.each.borrow_mut() = Some(Box::new(move |_| {
                    frames.set(frames.get() + 1);
                    match frames.get() % 20 {
                        10 => other.window().hide(),
                        0 => other.window().show(),
                        _ => {}
                    }
                }));
                for v in [&*first.get(), v] {
                    v.busy.set(true);
                    v.window().request_frame();
                }
            }),
            step("five times", move |_| second.get().frames.get() > 100),
        ],
    );
}

fn two_windows_keep_the_full_rate(name: &str) {
    let start = Rc::new(Cell::new([0; 3]));
    let seen = start.clone();
    let count = |t: &Test| {
        let s = t.server.get();
        let frames = |title| s.named(title).map_or(0, |w| w.frames);
        [s.refreshes, frames("one"), frames("two")]
    };
    run(
        name,
        Options { eager: true, ..Options::default() },
        vec![
            step("open", move |t| {
                for title in ["one", "two"] {
                    t.open(Test::spec(title)).busy.set(true);
                }
                true
            }),
            step("both move", move |t| {
                start.set(count(t));
                start.get()[1..].iter().all(|n| *n > 5)
            }),
            step("each at every refresh", move |t| {
                let [refreshes, one, two] = std::array::from_fn(|i| count(t)[i] - seen.get()[i]);
                if refreshes < 40 {
                    return false;
                }
                assert!(one * 5 > refreshes * 4 && two * 5 > refreshes * 4, "{one} and {two} of {refreshes}");
                assert!(one <= refreshes + 2 && two <= refreshes + 2, "{one} and {two} of {refreshes}");
                true
            }),
        ],
    );
}

fn refused_state(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "refused"),
            shown(&v),
            act(&v, "ask", |_, v| v.window().set_state(WindowState::Maximized)),
            step("it is asked for", |t| t.server.get().window().unwrap().wishes == ["maximized"]),
            step("refuse", |t| {
                t.server.get().configure("refused", (0, 0), &[State::Activated]);
                true
            }),
            until(&v, "it is told", |_, v| v.heard(&WindowEvent::StateChanged(WindowState::Normal))),
        ],
    );
}

fn states_and_wishes(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "states"),
            shown(&v),
            act(&v, "ask", |_, v| v.window().set_state(WindowState::Maximized)),
            step("it is asked for", |t| t.server.get().window().unwrap().wishes == ["maximized"]),
            step("grant", |t| {
                t.server.get().configure("states", (2000, 1000), &[State::Maximized, State::Activated]);
                true
            }),
            until(&v, "it is told", |_, v| v.heard(&WindowEvent::StateChanged(WindowState::Maximized))),
            act(&v, "back", |t, v| {
                let w = v.window();
                w.set_state(WindowState::Normal);
                w.set_title("renamed");
                t.server.get().configure("states", (0, 0), &[]);
            }),
            until(&v, "to the size it had", |t, v| {
                let s = t.server.get();
                let w = s.window().unwrap();
                v.window().size() == Size::new(300.0, 200.0) && w.viewport == (300, 200) && w.title == "renamed"
            }),
            step("asked to close", |t| {
                t.server.get().window().unwrap().top.as_ref().unwrap().close();
                true
            }),
            until(&v, "it may", |_, v| v.heard(&WindowEvent::CloseRequested)),
        ],
    );
}

fn a_quick_reopen_keeps_the_canvas(name: &str) {
    let v = Kept::default();
    let surface = Rc::new(RefCell::new(None));
    let before = surface.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "dialog"),
            shown(&v),
            act(&v, "focus", |t, _| t.server.get().focus("dialog")),
            until(&v, "active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            act(&v, "set both regions", |_, v| {
                v.window().set_opaque_region(Some(vec![Rect::new(1.0, 2.0, 20.0, 10.0)]));
                v.window().set_input_region(Some(vec![Rect::new(1.0, 2.0, 30.0, 40.0)]));
                v.window().request_frame();
            }),
            until(&v, "both regions", |t, _| t.server.get().window().is_some_and(|s| s.input.is_some() && s.opaque)),
            act(&v, "hide", move |t, v| {
                *before.borrow_mut() = t.server.get().window().unwrap().wl.clone();
                v.events.borrow_mut().clear();
                v.window().hide();
            }),
            step("no role", |t| t.server.get().window().is_none()),
            wait(Duration::from_millis(50)),
            act(&v, "open again", |_, v| {
                v.window().set_title("again");
                v.window().set_input_region(None);
                v.window().set_opaque_region(None);
                v.window().show();
            }),
            shown(&v),
            step("another buffer", |t| t.server.get().window().is_some_and(|s| s.shown.is_some())),
            act(&v, "same surface, new role and picture", move |t, _| {
                let s = t.server.get();
                let w = s.window().unwrap();
                assert_eq!(w.title, "again");
                assert_eq!(w.wl, *surface.borrow());
                assert_eq!(w.input, None);
                assert!(!w.opaque);
                assert!(w.frames >= 2);
            }),
            act(&v, "type before and after the new focus", |t, _| {
                let mut s = t.server.get();
                s.key(1, 30, true);
                s.key(2, 30, false);
                s.focus("again");
                s.key(3, 46, true);
                s.key(4, 46, false);
            }),
            hears(&v, "only the second key", 2, |e| {
                assert_eq!(e.len(), 2);
                assert!(matches!(&e[0], InputEvent::Key(k) if k.text == "c"));
            }),
        ],
    );
}

fn hides_and_shows_again(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "shy"),
            shown(&v),
            act(&v, "hide", |_, v| v.window().hide()),
            until(&v, "it is gone", |t, v| v.heard(&WindowEvent::Hidden) && t.server.get().surfaces.is_empty()),
            act(&v, "show", |_, v| {
                v.events.borrow_mut().clear();
                v.window().set_input_region(Some(vec![Rect::new(5.0, 6.0, 70.5, 8.0)]));
                v.window().show();
            }),
            shown(&v),
            act(&v, "with what was set meanwhile", |t, v| {
                assert_eq!(t.server.get().window().unwrap().input, Some(vec![[5, 6, 71, 8]]));
                v.window().close();
            }),
            until(&v, "closed", |t, v| v.heard(&WindowEvent::Closed) && t.server.get().surfaces.is_empty()),
        ],
    );
}

/// libwayland gives the number of an object to the next one only when the program has let go of it too.
fn a_closed_window_waits_for_no_frame(name: &str) {
    let v = Kept::default();
    let (shy, hidden) = (v.clone(), Cell::new(false));
    run(
        name,
        Options::default(),
        vec![
            step("open", move |t| {
                t.server.get().covered = Some("shy");
                v.set(t.open(Test::spec("shy")))
            }),
            step("the number of a dropped callback is used again", move |t| {
                let s = t.server.get();
                let (drawn, gone) = (s.named("shy").is_some_and(|w| w.frames > 0), s.surfaces.is_empty());
                let again = s.given_again;
                drop(s);
                match hidden.get() {
                    false if drawn => shy.get().window().hide(),
                    true if gone => shy.get().window().show(),
                    _ => return again,
                }
                hidden.set(!hidden.get());
                again
            }),
        ],
    );
}

fn frames_itself_without_a_manager(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options { decorations: false, ..Options::default() },
        vec![
            open(&v, "framed"),
            shown(&v),
            step("a title bar and edges come on top", |t| {
                assert_eq!(t.server.get().window().unwrap().viewport, (308, 234));
                t.server.get().configure("framed", (500, 400), &[State::Maximized]);
                true
            }),
            until(&v, "no edges when maximized", |t, v| {
                t.server.get().window().unwrap().viewport == (500, 400) && v.window().size() == Size::new(500.0, 370.0)
            }),
        ],
    );
}

fn asks_for_a_frame_it_may_not_draw(name: &str) {
    let v = Kept::default();
    let a = v.clone();
    run(
        name,
        Options::default(),
        vec![
            step("open", move |t| a.set(t.open(WindowSpec { own_frame: false, ..Test::spec("bare") }))),
            shown(&v),
            step("the compositor may draw one", |t| {
                assert_eq!(t.server.get().window().unwrap().decoration, Some(Mode::ServerSide));
                t.server.get().refuse_frames("bare");
                t.server.get().configure("bare", (500, 400), &[]);
                true
            }),
            step("and nobody does when it won't", |t| {
                let s = t.server.get();
                let w = s.window().unwrap();
                w.viewport == (500, 400) && w.geometry == (500, 400)
            }),
        ],
    );
}

fn whole_scales_without_fractions(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options { fractional: false, ..Options::default() },
        vec![
            open(&v, "whole"),
            shown(&v),
            step("enter", |t| {
                t.server.get().enter("whole", "one");
                true
            }),
            until(&v, "twice the pixels", |t, v| {
                let id = t.platform.screens()[0].id;
                t.server.get().window().unwrap().buffer == Some((600, 400))
                    && v.heard(&WindowEvent::ScreenChanged(Some(id)))
            }),
        ],
    );
}

fn outputs_come_and_go(name: &str) {
    run(
        name,
        Options::default(),
        vec![
            step("one is there from the start", |t| {
                let all = t.platform.screens();
                assert_eq!(all.len(), 1);
                let s = &all[0];
                assert_eq!((s.name.as_str(), s.model.as_str(), s.scale, s.refresh_hz), ("one", "T1", 2.0, 100.0));
                assert_eq!(s.geometry, Rect::new(10.0, 20.0, 2000.0, 1000.0));
                t.server.get().plug("two");
                true
            }),
            step("another", |t| t.platform.screens().iter().any(|s| s.name == "two")),
            step("is told", |t| t.apps.take().contains(&AppEvent::ScreensChanged)),
            step("unplugged", |t| {
                t.server.get().unplug("one");
                true
            }),
            step("gone", |t| t.platform.screens().len() == 1 && t.apps.take().contains(&AppEvent::ScreensChanged)),
        ],
    );
}

fn closing_waits_for_nobody(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "close it while the compositor hangs", |t, v| {
                let hung = t.server.get();
                v.window().close();
                drop(hung);
            }),
            step("it is gone", |t| t.server.get().surfaces.is_empty()),
        ],
    );
}

fn two_windows_share_surface_modes(name: &str) {
    run(
        name,
        Options::default(),
        vec![
            step("open both before either lookup returns", |t| {
                t.open(Test::spec("first"));
                t.open(Test::spec("second"));
                true
            }),
            step("one picture each", |t| {
                let s = t.server.get();
                let frames = ["first", "second"].map(|title| s.named(title).map_or(0, |w| w.frames));
                if frames.contains(&0) {
                    return false;
                }
                assert_eq!(frames, [1, 1]);
                // The count depends on the driver. This is Mesa 25.2.8's lavapipe with one lookup for both windows.
                if std::env::var_os("DUX_TEST_LAVAPIPE_25_2").is_some() {
                    assert_eq!(s.shm_binds, 8);
                }
                true
            }),
        ],
    );
}

fn same_toplevel_size_only_needs_ack(name: &str) {
    let v = Kept::default();
    let before = Rc::new(Cell::new((0, 0, 0)));
    let sent = before.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "same"),
            shown(&v),
            step("repeat the size", move |t| {
                let mut s = t.server.get();
                let w = s.window().unwrap();
                let (acks, commits, size) = (w.xdg_acks, w.commits, w.geometry);
                let serial = s.configure("same", size, &[]);
                sent.set((serial, acks, commits));
                true
            }),
            step("the ack arrives", {
                let before = before.clone();
                move |t| t.server.get().window().unwrap().acked == before.get().0
            }),
            step("send a barrier", |t| {
                t.platform.beep();
                true
            }),
            step("no empty commit before the barrier", move |t| {
                let s = t.server.get();
                if s.others.rung.is_empty() {
                    return false;
                }
                let w = s.window().unwrap();
                let (_, acks, commits) = before.get();
                let counts = (w.xdg_acks - acks, w.commits - commits);
                drop(s);
                assert_eq!(counts, (1, 0));
                true
            }),
        ],
    );
}

/// The compositor may hold other windows back until it sees a commit after the size it asked for in between.
fn a_size_taken_back_is_committed(name: &str) {
    let v = Kept::default();
    let before = Rc::new(Cell::new((0, 0)));
    let sent = before.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "back"),
            shown(&v),
            step("another size and the old one at once", move |t| {
                let mut s = t.server.get();
                let w = s.window().unwrap();
                let (commits, size) = (w.commits, w.geometry);
                s.configure("back", (size.0 + 40, size.1), &[]);
                sent.set((s.configure("back", size, &[]), commits));
                true
            }),
            step("one commit follows", move |t| {
                let s = t.server.get();
                let w = s.window().unwrap();
                w.acked == before.get().0 && w.commits > before.get().1
            }),
        ],
    );
}

fn a_dialog_follows_its_parents_first_buffer(name: &str) {
    let (parent, dialog) = (Kept::default(), Kept::default());
    let (p, d) = (parent.clone(), dialog.clone());
    run(
        name,
        Options::default(),
        vec![
            step("open both in one turn", move |t| {
                p.set(t.open(Test::spec("parent")));
                let role = WindowRole::Toplevel { parent: Some(p.get().window()) };
                d.set(t.open(WindowSpec { role, ..Test::spec("dialog") }))
            }),
            step("the dialog maps with a parent", move |t| {
                let server = t.server.get();
                let Some(child) = server.named("dialog").filter(|s| s.frames > 0) else { return false };
                assert!(child.wishes.contains(&"parent"));
                true
            }),
        ],
    );
}
