use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use dux_scene::*;
use wayland_protocols::ext::workspace::v1::server::ext_workspace_handle_v1::{State, WorkspaceCapabilities};
use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1::State as Is;
use wayland_server::{Resource, protocol::wl_surface::WlSurface};

use super::client::{Case, Step, Test, View, run, run_to_end};
use super::input::{LEFT, act, open, until};
use super::panels::{is, popup};
use super::server::{Options, Server};
use super::toplevels::{Kept, shown, step};

pub const CASES: &[Case] = &[
    ("tells_who_idles", tells_who_idles),
    ("keeps_the_screens_on", keeps_the_screens_on),
    ("takes_the_shortcuts", takes_the_shortcuts),
    ("knows_everyones_windows", knows_everyones_windows),
    ("knows_the_workspaces", knows_the_workspaces),
    ("a_lock_picture_precedes_the_next_wake", |name| lock_picture(name, true)),
    ("a_lock_on_a_sleeping_screen_lets_the_app_wake", |name| lock_picture(name, false)),
    ("locks_and_unlocks", locks_and_unlocks),
    ("a_confirmed_lock_takes_keys_before_paint", |name| a_confirmed_lock_takes_keys_before_paint(name, false)),
    ("a_transparent_lock_waits_for_paint", |name| a_confirmed_lock_takes_keys_before_paint(name, true)),
    ("a_lock_closes_the_menus", a_lock_closes_the_menus),
    ("a_lock_can_be_refused", a_lock_can_be_refused),
    ("a_lock_is_wanted_again", a_lock_is_wanted_again),
    ("a_lock_follows_another", a_lock_follows_another),
    ("a_lock_is_turned_with_its_screen", a_lock_is_turned_with_its_screen),
    ("a_lock_whose_first_picture_is_lost", a_lock_whose_first_picture_is_lost),
    ("a_cut_connection_ends_it", a_cut_connection_ends_it),
    ("being_thrown_out_ends_it", being_thrown_out_ends_it),
];

/// What a callback heard, in order.
pub struct Log<T>(pub Rc<RefCell<Vec<T>>>);

impl<T> Clone for Log<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: 'static> Log<T> {
    pub fn new() -> Self {
        Self(Rc::default())
    }

    pub fn sink(&self) -> Rc<dyn Fn(T)> {
        let log = self.0.clone();
        Rc::new(move |t| log.borrow_mut().push(t))
    }
}

/// What is dropped at the end of a case, or by it.
#[derive(Clone, Default)]
struct Held(Rc<RefCell<Vec<Hold>>>);

pub fn desktop(t: &Test) -> Rc<dyn Desktop> {
    t.platform.desktop().expect("a desktop")
}

pub fn once(what: &'static str, mut f: impl FnMut(&Test) + 'static) -> Step {
    step(what, move |t| {
        f(t);
        true
    })
}

pub fn there(what: &'static str, f: impl Fn(&mut Server) -> bool + 'static) -> Step {
    step(what, move |t| f(&mut t.server.get()))
}

/// Waits until the server's `log` is what is `wanted`, and empties it.
pub fn asked_of(what: &'static str, log: fn(&mut Server) -> &mut Vec<String>, wanted: &'static [&'static str]) -> Step {
    there(what, move |s| {
        let asked = log(s);
        assert!(asked.len() <= wanted.len(), "{asked:?}");
        let done = asked == wanted;
        if done {
            asked.clear();
        }
        done
    })
}

pub fn heard<T: PartialEq + std::fmt::Debug + 'static>(log: &Log<T>, what: &'static str, wanted: Vec<T>) -> Step {
    let log = log.clone();
    step(what, move |_| {
        let log = log.0.borrow();
        assert!(log.len() <= wanted.len(), "{log:?}");
        *log == wanted
    })
}

fn tells_who_idles(name: &str) {
    let (log, held) = (Log::new(), Held::default());
    let (sink, keep, end) = (log.sink(), held.clone(), held);
    run(
        name,
        Options::default(),
        vec![
            once("watch", move |t| {
                let d = desktop(t);
                for respect in [true, false] {
                    let hold = d.watch_idle(Duration::from_millis(1500), respect, sink.clone());
                    keep.0.borrow_mut().push(hold.expect("a watch"));
                }
            }),
            there("the compositor knows", |s| {
                s.desk.idlers.iter().map(|i| (i.ms, i.respects)).eq([(1500, true), (1500, false)])
            }),
            there("someone idles and is back", |s| {
                s.desk.idlers[1].wl.idled();
                s.desk.idlers[1].wl.resumed();
                true
            }),
            heard(&log, "both are heard", vec![true, false]),
            once("let go", move |_| end.0.borrow_mut().clear()),
            there("nobody watches", |s| s.desk.idlers.is_empty()),
        ],
    );
}

fn keeps_the_screens_on(name: &str) {
    let (v, held) = (Kept::default(), Held::default());
    let (keep, half, end) = (held.clone(), held.clone(), held);
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "two want it", move |t, v| {
                for _ in 0..2 {
                    let hold = desktop(t).inhibit_idle(&*v.window());
                    keep.0.borrow_mut().push(hold.expect("a hold"));
                }
            }),
            there("the compositor is asked once", |s| s.desk.awake == [s.wl("one")]),
            act(&v, "hide it", move |_, v| {
                half.0.borrow_mut().pop();
                v.window().hide();
            }),
            there("no more", |s| s.desk.awake.is_empty()),
            act(&v, "show it", |_, v| v.window().show()),
            there("again", |s| s.desk.awake.len() == 1),
            once("let go", move |_| end.0.borrow_mut().clear()),
            there("no more", |s| s.desk.awake.is_empty()),
        ],
    );
}

fn takes_the_shortcuts(name: &str) {
    let (v, log, held) = (Kept::default(), Log::new(), Held::default());
    let (sink, second, keep, more, end) = (log.sink(), log.sink(), held.clone(), held.clone(), held);
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "ask", move |t, v| {
                let hold = desktop(t).inhibit_shortcuts(&*v.window(), sink.clone());
                keep.0.borrow_mut().push(hold.expect("a hold"));
            }),
            there("granted", |s| s.desk.shortcuts.first().map(|i| i.0.active()).is_some()),
            heard(&log, "heard", vec![true]),
            act(&v, "a second wants them", move |t, v| {
                let hold = desktop(t).inhibit_shortcuts(&*v.window(), second.clone());
                more.0.borrow_mut().push(hold.expect("a hold"));
            }),
            heard(&log, "and hears at once", vec![true, true]),
            there("taken back", |s| s.desk.shortcuts.first().map(|i| i.0.inactive()).is_some()),
            heard(&log, "both hear", vec![true, true, false, false]),
            once("let go", move |_| end.0.borrow_mut().clear()),
            there("none is left", |s| s.desk.shortcuts.is_empty()),
        ],
    );
}

fn knows_everyones_windows(name: &str) {
    let (v, managed, listed, held) = (Kept::default(), Log::new(), Log::new(), Held::default());
    let (sinks, keep) = ((managed.sink(), listed.sink()), held.clone());
    let (late, again) = (Log::new(), held);
    let (sink, caught_up) = (late.sink(), late.clone());
    let ids = Rc::new(RefCell::new((0, 0)));
    let (known, asked) = (ids.clone(), ids);
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            once("watch", move |t| {
                let d = desktop(t);
                let mut keep = keep.0.borrow_mut();
                keep.push(d.watch_toplevels(ToplevelList::Managed, sinks.0.clone()).expect("a manager"));
                keep.push(d.watch_toplevels(ToplevelList::Listed, sinks.1.clone()).expect("a list"));
            }),
            there("bound", |s| s.desk.manager.is_some() && s.desk.list.is_some()),
            there("two windows, one of the other", |s| {
                let (a, b, c) = (s.managed("a"), s.managed("b"), s.listed());
                a.title("A".into());
                a.app_id("app.a".into());
                s.outputs["one"].1.iter().for_each(|o| a.output_enter(o));
                a.state([Is::Activated, Is::Maximized].iter().flat_map(|s| (*s as u32).to_ne_bytes()).collect());
                a.done();
                b.title("B".into());
                b.parent(Some(&a));
                b.done();
                a.closed();
                c.identifier("xyz".into());
                c.title("C".into());
                c.done();
                c.closed();
                true
            }),
            step("all is heard", move |t| {
                let (m, l) = (managed.0.borrow(), listed.0.borrow());
                if m.len() < 4 || l.len() < 2 {
                    return false;
                }
                let ToplevelEvent::Changed(a) = &m[0] else { panic!("{m:?}") };
                assert_eq!((a.title.as_str(), a.app_id.as_str()), ("A", "app.a"));
                assert_eq!(a.screens, [t.platform.screens()[0].id]);
                assert!(a.activated && a.maximized && !a.minimized && !a.fullscreen);
                let ToplevelEvent::Changed(b) = &m[1] else { panic!("{m:?}") };
                assert_eq!((b.title.as_str(), b.parent), ("B", Some(a.id)));
                let orphan = Toplevel { parent: None, ..b.clone() };
                assert_eq!(m[2..], [ToplevelEvent::Changed(orphan), ToplevelEvent::Closed(a.id)]);
                assert!(matches!(&l[0], ToplevelEvent::Changed(c) if c.identifier == "xyz" && c.title == "C"));
                *known.borrow_mut() = (a.id, b.id);
                true
            }),
            once("another watch", move |t| {
                let hold = desktop(t).watch_toplevels(ToplevelList::Managed, sink.clone());
                again.0.borrow_mut().push(hold.expect("a manager"));
                assert!(late.0.borrow().is_empty(), "not from inside the call");
            }),
            step(
                "hears of what there is",
                move |_| matches!(&caught_up.0.borrow()[..], [ToplevelEvent::Changed(b)] if b.title == "B"),
            ),
            act(&v, "ask", move |t, v| {
                let (d, (a, b)) = (desktop(t), *asked.borrow());
                let (w, screen) = (v.window(), t.platform.screens()[0].id);
                d.ask_toplevel(a, ToplevelRequest::Close);
                for r in [
                    ToplevelRequest::Activate,
                    ToplevelRequest::Maximize(true),
                    ToplevelRequest::Minimize(false),
                    ToplevelRequest::Fullscreen(true, Some(screen)),
                    ToplevelRequest::Rectangle(&*w, Some(Rect::new(1.0, 2.0, 3.0, 4.0))),
                ] {
                    d.ask_toplevel(b, r);
                }
            }),
            there("the compositor is asked", |s| {
                let wanted = ["a: forget", "b: activate", "b: maximize", "b: unminimize", "b: fullscreen true"];
                s.desk.asked.len() == 6 && s.desk.asked[..5] == wanted && s.desk.asked[5] == "b: at 1 2 3 4"
            }),
        ],
    );
}

fn knows_the_workspaces(name: &str) {
    let log = Log::<Workspaces>::new();
    let (sink, held, seen) = (log.sink(), Held::default(), log.clone());
    let keep = held.clone();
    run(
        name,
        Options::default(),
        vec![
            once("watch", move |t| {
                let sink = sink.clone();
                let hold = desktop(t).watch_workspaces(Rc::new(move |w| sink(w.clone())));
                keep.0.borrow_mut().push(hold.expect("a manager"));
            }),
            there("bound", |s| s.desk.spaces.is_some()),
            there("two of a screen", |s| {
                let (g, a, b) = (s.group(), s.workspace("a"), s.workspace("b"));
                s.outputs["one"].1.iter().for_each(|o| g.output_enter(o));
                for (w, name) in [(&a, "A"), (&b, "B")] {
                    w.name(name.into());
                    w.capabilities(WorkspaceCapabilities::Activate);
                    g.workspace_enter(w);
                }
                a.id("a".into());
                a.state(State::Active);
                a.coordinates([1_u32, 2].iter().flat_map(|c| c.to_ne_bytes()).collect());
                let m = s.desk.spaces.clone().unwrap();
                m.done();
                b.removed();
                m.done();
                true
            }),
            step("both states are heard", move |t| {
                let log = seen.0.borrow();
                if log.len() < 2 {
                    return false;
                }
                let screens = vec![t.platform.screens()[0].id];
                let group = WorkspaceGroup { id: log[0].groups[0].id, screens };
                assert_eq!(log[0].groups[..], *std::slice::from_ref(&group));
                let [a, b] = &log[0].workspaces[..] else { panic!("{log:?}") };
                assert_eq!((a.name.as_str(), a.name_id.as_str(), &a.coordinates[..]), ("A", "a", &[1, 2][..]));
                assert_eq!((a.group, a.active, a.can_activate, a.can_remove), (Some(group.id), true, true, false));
                assert_eq!((b.name.as_str(), b.active), ("B", false));
                assert_eq!(log[1].workspaces[..], *std::slice::from_ref(a));
                desktop(t).ask_workspace(a.id, WorkspaceRequest::Activate);
                desktop(t).ask_workspace(a.id, WorkspaceRequest::Assign(group.id));
                true
            }),
            there("asked and committed", |s| {
                s.desk.asked == ["b: forget", "a: activate", "commit", "a: assign", "commit"]
            }),
            once("let go", move |_| held.0.borrow_mut().clear()),
        ],
    );
}

fn lock_window(v: &Kept) -> Step {
    let v = v.clone();
    step("open its window", move |t| {
        let role = WindowRole::Lock { screen: t.platform.screens()[0].id };
        v.set(t.open(WindowSpec { role, ..Test::spec("") }))
    })
}

type Lock = Rc<RefCell<Option<Rc<dyn SessionLock>>>>;

fn ask_lock(lock: &Lock, log: &Log<LockEvent>) -> Step {
    let (lock, sink) = (lock.clone(), log.sink());
    once("lock", move |t| {
        *lock.borrow_mut() = Some(desktop(t).lock(sink.clone()).expect("a lock"));
        assert!(desktop(t).lock(sink.clone()).is_err(), "it is taken");
    })
}

fn confirm() -> Step {
    there("locked", |s| s.desk.lock.as_ref().map(|l| l.locked()).is_some())
}

fn unlock(lock: &Lock, what: &'static str) -> Step {
    let lock = lock.clone();
    once(what, move |_| lock.borrow_mut().take().unwrap().unlock())
}

fn locks_and_unlocks(name: &str) {
    let (v, log, lock) = (Kept::default(), Log::new(), Lock::default());
    let end = lock.clone();
    run(
        name,
        Options::default(),
        vec![
            ask_lock(&lock, &log),
            lock_window(&v),
            there("it covers the screen", |s| {
                s.named("lock").is_some_and(|w| w.frames > 0 && w.viewport == (2000, 1000))
            }),
            confirm(),
            heard(&log, "heard", vec![LockEvent::Locked]),
            act(&v, "unlock", move |_, v| {
                assert_eq!(v.window().size(), Size::new(2000.0, 1000.0));
                end.borrow_mut().take().unwrap().unlock();
                v.window().close();
            }),
            there("all is gone", |s| s.surfaces.is_empty() && std::mem::take(&mut s.desk.unlocked)),
            ask_lock(&lock, &Log::new()),
            unlock(&lock, "unlock before the answer"),
            there("nothing may be asked yet", |s| {
                assert!(!s.desk.unlocked);
                s.desk.lock.as_ref().map(|l| l.locked()).is_some()
            }),
            there("then it ends", |s| s.desk.unlocked),
        ],
    );
}

fn lock_picture(name: &str, visible: bool) {
    let (v, log, lock) = (Kept::default(), Log::new(), Lock::default());
    run(
        name,
        Options::default(),
        vec![
            ask_lock(&lock, &log),
            confirm(),
            heard(&log, "heard", vec![LockEvent::Locked]),
            once("screen power", move |t| t.server.get().visible = visible),
            lock_window(&v),
            until(&v, "first scene", |_, v| v.frames.get() > 0),
            act(&v, "a posted callback can release the sleep inhibitor", move |t, v| {
                assert!(v.heard(&WindowEvent::Shown));
                assert_eq!(t.server.get().named("lock").unwrap().presentations > 0, visible);
            }),
            unlock(&lock, "unlock"),
        ],
    );
}

fn a_confirmed_lock_takes_keys_before_paint(name: &str, transparent: bool) {
    let (v, log, lock) = (Kept::default(), Log::new(), Lock::default());
    let opened = v.clone();
    run(
        name,
        Options::default(),
        vec![
            ask_lock(&lock, &log),
            confirm(),
            heard(&log, "heard", vec![LockEvent::Locked]),
            step("open before the scene is ready", move |t| {
                let role = WindowRole::Lock { screen: t.platform.screens()[0].id };
                let view = t.open(WindowSpec { role, transparent, ..Test::spec("") });
                view.input_only.set(true);
                opened.set(view)
            }),
            is("lock", "mapped at the configured size", |s| {
                s.buffer == Some((1, 1)) && s.viewport == (2000, 1000) && s.sizes.get(&s.acked) == Some(&s.viewport)
            }),
            act(&v, "make the scene ready", |t, v| {
                let server = t.server.get();
                let s = server.named("lock").unwrap();
                assert_eq!((s.frames, s.frame_requests), (1, 0));
                assert!(!v.heard(&WindowEvent::Shown));
                v.input_only.set(false);
                v.window().request_frame();
            }),
            until(&v, "shown", |_, v| v.heard(&WindowEvent::Shown)),
            is("lock", "the picture takes the pointer", |s| s.frames == 2 && s.input.is_none()),
            unlock(&lock, "unlock"),
        ],
    );
}

fn a_lock_closes_the_menus(name: &str) {
    let (v, tip, menu, sub) = (Kept::default(), Kept::default(), Kept::default(), Kept::default());
    let (upper, lower) = (sub.clone(), tip.clone());
    let asked = |v: &View| v.heard(&WindowEvent::CloseRequested);
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "press for a menu", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.point("one", 5.0, 5.0);
                s.button(1, LEFT, true);
            }),
            until(&v, "the press arrives", |_, v| v.pressed()),
            popup(&tip, &v, false),
            is("popup0", "a tooltip shows", |s| s.frames > 0),
            popup(&menu, &v, true),
            is("popup1", "a menu shows", |s| s.frames > 0),
            popup(&sub, &menu, true),
            is("popup2", "a menu of it shows", |s| s.frames > 0),
            ask_lock(&Lock::default(), &Log::new()),
            until(&menu, "the menus are asked to close", move |_, v| asked(v) && asked(&upper.get())),
            until(&v, "the tooltip isn't", move |_, _| !asked(&lower.get())),
        ],
    );
}

fn a_lock_can_be_refused(name: &str) {
    let (log, lock) = (Log::new(), Lock::default());
    run(
        name,
        Options::default(),
        vec![
            ask_lock(&lock, &log),
            there("refused", |s| s.desk.lock.as_ref().map(|l| l.finished()).is_some()),
            heard(&log, "heard", vec![LockEvent::Finished]),
            unlock(&lock, "let go"),
            there("destroyed, not unlocked", |s| s.desk.lock.is_none() && !s.desk.unlocked),
            ask_lock(&lock, &Log::new()),
        ],
    );
}

fn a_lock_is_wanted_again(name: &str) {
    let (log, lock) = (Log::new(), Lock::default());
    let (first, second, third, fourth) = (Kept::default(), Kept::default(), Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            ask_lock(&lock, &Log::new()),
            lock_window(&first),
            there("covered", |s| s.named("lock").is_some_and(|w| w.frames > 0)),
            unlock(&lock, "unlock before the answer"),
            act(&first, "its window goes", |_, v| v.window().close()),
            ask_lock(&lock, &log),
            lock_window(&second),
            until(&second, "the next takes its place", |_, v| v.heard(&WindowEvent::Shown)),
            act(&second, "at its size", |_, v| assert_eq!(v.window().size(), Size::new(2000.0, 1000.0))),
            confirm(),
            heard(&log, "the second hears of it", vec![LockEvent::Locked]),
            there("it stays", |s| s.desk.lock.is_some() && !s.desk.unlocked),
            act(&second, "its window goes too", |_, v| v.window().close()),
            lock_window(&third),
            until(&third, "another one, as after a reload", |_, v| v.heard(&WindowEvent::Shown)),
            lock_window(&fourth),
            until(&fourth, "one ahead of the end of the last", |_, v| v.heard(&WindowEvent::Shown)),
            act(&third, "which goes now", |_, v| v.window().close()),
            unlock(&lock, "unlock"),
            act(&fourth, "close", |_, v| v.window().close()),
            there("all is gone", |s| s.surfaces.is_empty() && s.desk.unlocked),
        ],
    );
}

fn a_lock_follows_another(name: &str) {
    let (lock, log) = (Lock::default(), Log::new());
    let (first, second, third) = (Kept::default(), Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            ask_lock(&lock, &log),
            lock_window(&first),
            confirm(),
            heard(&log, "locked", vec![LockEvent::Locked]),
            unlock(&lock, "unlock"),
            ask_lock(&lock, &log),
            lock_window(&second),
            until(&second, "the window of the next lock", |_, v| v.heard(&WindowEvent::Shown)),
            there("has a surface of that lock", |s| s.desk.covered.is_some()),
            confirm(),
            act(&first, "that of the last goes", |_, v| v.window().close()),
            there("with its surface", |s| s.surfaces.len() == 1),
            act(&second, "a reload", |_, v| v.window().close()),
            lock_window(&third),
            until(&third, "it is covered again", |_, v| v.heard(&WindowEvent::Shown)),
            unlock(&lock, "unlock again"),
            act(&third, "close", |_, v| v.window().close()),
            there("all is gone", |s| s.surfaces.is_empty() && s.desk.unlocked),
        ],
    );
}

fn a_lock_is_turned_with_its_screen(name: &str) {
    let (v, lock, off) = (Kept::default(), Lock::default(), Cell::new(0));
    let turn = |size: (i32, i32), gpu: fn(&Test)| {
        once("turn the screen", move |t| {
            gpu(t);
            let mut s = t.server.get();
            let lock = s.named("lock").and_then(|w| w.wl.clone()).expect("a surface");
            s.size_lock(&lock, size);
        })
    };
    let covers = |size: (i32, i32)| {
        there("it covers the screen", move |s| {
            s.named("lock").is_some_and(|w| w.viewport == size && w.sizes.get(&w.acked) == Some(&size))
        })
    };
    run(
        name,
        Options::default(),
        vec![
            ask_lock(&lock, &Log::new()),
            lock_window(&v),
            covers((2000, 1000)),
            confirm(),
            act(&v, "always draw", |_, v| {
                v.busy.set(true);
                v.window().request_frame();
            }),
            turn((1000, 2000), |_| ()),
            covers((1000, 2000)),
            turn((2000, 1000), |t| t.platform.lose_gpu()),
            turn((1500, 750), |_| ()),
            covers((1500, 750)),
            turn((750, 1500), |t| t.platform.miss_gpu()),
            covers((750, 1500)),
            turn((750, 1500), |_| ()),
            covers((750, 1500)),
            turn((0, 0), |_| ()),
            there("it goes on with its last size", move |s| {
                let frames = s.named("lock").unwrap().frames;
                if off.get() == 0 {
                    off.set(frames);
                }
                frames > off.get() + 3
            }),
            turn((2000, 1000), |_| ()),
            covers((2000, 1000)),
            unlock(&lock, "unlock"),
            act(&v, "close", |_, v| v.window().close()),
            there("all is gone", |s| s.surfaces.is_empty() && s.desk.unlocked),
        ],
    );
}

fn a_lock_whose_first_picture_is_lost(name: &str) {
    let (other, v, lock) = (Kept::default(), Kept::default(), Lock::default());
    let (opened, beside) = (v.clone(), other.clone());
    run(
        name,
        Options::default(),
        vec![
            open(&other, "first"),
            shown(&other),
            // Its frame callback must precede the lock configure on the wire.
            // Otherwise it may still be paced when asked to lose the GPU.
            there("the first window was presented", |s| s.named("first").is_some_and(|w| w.presentations > 0)),
            ask_lock(&lock, &Log::new()),
            step("open its window", move |t| {
                let role = WindowRole::Lock { screen: t.platform.screens()[0].id };
                let view = t.open(WindowSpec { role, ..Test::spec("") });
                view.busy.set(true);
                // The first waits for a canvas. After the second the other window has its turn, and the lock is shown.
                let (beside, frames, platform) = (beside.get(), Cell::new(0), t.platform.clone());
                *beside.each.borrow_mut() = Some(Box::new(move |_| platform.miss_gpu()));
                *view.each.borrow_mut() = Some(Box::new(move |_| {
                    frames.set(frames.get() + 1);
                    if frames.get() == 2 {
                        beside.window().request_frame();
                    }
                }));
                opened.set(view)
            }),
            until(&v, "its first picture is lost", |_, v| v.frames.get() == 2),
            act(&other, "the compositor asks again", |t, v| {
                *v.each.borrow_mut() = None;
                let mut s = t.server.get();
                assert_eq!(s.named("lock").unwrap().frames, 0);
                let lock = s.named("lock").and_then(|w| w.wl.clone()).expect("a surface");
                s.size_lock(&lock, (2000, 1000));
            }),
            there("it covers the screen", |s| s.named("lock").is_some_and(|w| w.frames > 0)),
            unlock(&lock, "unlock"),
        ],
    );
}

fn ends_locked(name: &str, how: fn(&mut Server, &WlSurface)) {
    let (v, log, lock) = (Kept::default(), Log::new(), Lock::default());
    let steps = vec![
        ask_lock(&lock, &log),
        lock_window(&v),
        confirm(),
        heard(&log, "heard", vec![LockEvent::Locked]),
        act(&v, "always draw", |_, v| {
            v.busy.set(true);
            v.window().request_frame();
        }),
        there("lose the compositor", move |s| {
            let Some(wl) = s.named("lock").filter(|w| w.frames > 2).and_then(|w| w.wl.clone()) else { return false };
            how(s, &wl);
            true
        }),
        there("end", |_| false),
    ];
    let (code, test) = run_to_end(name, Options::default(), steps);
    assert_eq!(code, -1);
    assert!(!test.server.get().desk.unlocked, "the session stays locked");
}

fn a_cut_connection_ends_it(name: &str) {
    ends_locked(name, |s, wl| s.cut(wl));
}

fn being_thrown_out_ends_it(name: &str) {
    ends_locked(name, |_, wl| wl.post_error(0u32, "as told"));
}
