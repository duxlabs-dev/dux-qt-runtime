//! What Hyprland has of its own, on both sides.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use dux_scene::*;
use wayland_protocols_wlr::foreign_toplevel::v1::server::zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1;
use wayland_server::protocol::wl_shm;
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New};

use super::client::{Case, Step, run};
use super::desktops::{Log, asked_of, desktop, heard, once, there};
use super::input::{act, open};
use super::server::{Options, Server, global, requests};
use super::toplevels::{Kept, shown, step};
use export::{
    hyprland_toplevel_export_frame_v1::{self, HyprlandToplevelExportFrameV1},
    hyprland_toplevel_export_manager_v1::{self, HyprlandToplevelExportManagerV1},
};
use focus_grab::{
    hyprland_focus_grab_manager_v1::{self, HyprlandFocusGrabManagerV1},
    hyprland_focus_grab_v1::{self, HyprlandFocusGrabV1},
};
use mapping::{
    hyprland_toplevel_mapping_manager_v1::{self, HyprlandToplevelMappingManagerV1},
    hyprland_toplevel_window_mapping_handle_v1::{self, HyprlandToplevelWindowMappingHandleV1},
};

macro_rules! protocol {
    ($name:ident, $path:literal $(, $($import:ident)::+)?) => {
        #[allow(unsafe_code, missing_docs, unused_imports, clippy::all)]
        mod $name {
            use wayland_server;
            use wayland_server::protocol::*;
            $(use $($import)::+::*;)?
            pub mod __interfaces {
                use wayland_server::protocol::__interfaces::*;
                $(use $($import)::+::__interfaces::*;)?
                use wayland_server::backend as wayland_backend;
                wayland_scanner::generate_interfaces!($path);
            }
            use self::__interfaces::*;
            wayland_scanner::generate_server_code!($path);
        }
    };
}
protocol!(focus_grab, "protocols/hyprland-focus-grab-v1.xml");
protocol!(mapping, "protocols/hyprland-toplevel-mapping-v1.xml", wayland_protocols_wlr::foreign_toplevel::v1::server);
protocol!(export, "protocols/hyprland-toplevel-export-v1.xml", wayland_protocols_wlr::foreign_toplevel::v1::server);

pub const CASES: &[Case] = &[
    ("a_released_grab_cannot_activate_its_replacement", a_released_grab_cannot_activate_its_replacement),
    ("holds_the_focus", holds_the_focus),
    ("a_focus_grab_moves_between_surfaces", a_focus_grab_moves_between_surfaces),
    ("knows_hyprlands_numbers", knows_hyprlands_numbers),
    ("a_window_is_told_when_it_is_complete", a_window_is_told_when_it_is_complete),
    ("takes_pictures_of_hyprlands_windows", takes_pictures_of_hyprlands_windows),
];

#[derive(Default)]
pub struct Hyprland {
    grab: Option<HyprlandFocusGrabV1>,
    toplevel: Option<ZwlrForeignToplevelHandleV1>,
    asked: Vec<String>,
}

pub fn globals(h: &DisplayHandle) {
    h.create_global::<Server, HyprlandFocusGrabManagerV1, _>(1, ());
    h.create_global::<Server, HyprlandToplevelMappingManagerV1, _>(1, ());
    h.create_global::<Server, HyprlandToplevelExportManagerV1, _>(2, ());
}

global!(HyprlandFocusGrabManagerV1, HyprlandToplevelMappingManagerV1, HyprlandToplevelExportManagerV1);

requests! {
    HyprlandFocusGrabManagerV1, (), hyprland_focus_grab_manager_v1::Request, |s, _o, r, _d, init| {
        if let hyprland_focus_grab_manager_v1::Request::CreateGrab { grab } = r {
            s.hyprland.grab = Some(init.init(grab, ()));
        }
    };
    HyprlandFocusGrabV1, (), hyprland_focus_grab_v1::Request, |s, _o, r, _d, _init| {
        use hyprland_focus_grab_v1::Request as R;
        let asked = match r {
            R::AddSurface { surface } => format!("add {}", s.surface(&surface).title),
            R::RemoveSurface { surface } => format!("remove {}", s.surface(&surface).title),
            R::Commit => "commit".into(),
            R::Destroy => "end".into(),
        };
        s.hyprland.asked.push(asked);
    };
    HyprlandToplevelMappingManagerV1, (), hyprland_toplevel_mapping_manager_v1::Request, |_s, _o, r, _d, init| {
        use hyprland_toplevel_mapping_manager_v1::Request as R;
        if let R::GetWindowForToplevelWlr { handle, .. } = r {
            init.init(handle, ()).window_address(1, 2);
        }
    };
    HyprlandToplevelWindowMappingHandleV1, (), hyprland_toplevel_window_mapping_handle_v1::Request,
        |_s, _o, _r, _d, _init| {};
    HyprlandToplevelExportManagerV1, (), hyprland_toplevel_export_manager_v1::Request, |s, _o, r, _d, init| {
        use hyprland_toplevel_export_manager_v1::Request as R;
        if let R::CaptureToplevelWithWlrToplevelHandle { frame, overlay_cursor, .. } = r {
            s.hyprland.asked.push(format!("frame {overlay_cursor}"));
            let frame = init.init(frame, ());
            frame.buffer(wl_shm::Format::Xrgb8888, 4, 2, 16);
            frame.buffer_done();
        }
    };
    HyprlandToplevelExportFrameV1, (), hyprland_toplevel_export_frame_v1::Request, |s, o, r, _d, _init| {
        if let hyprland_toplevel_export_frame_v1::Request::Copy { buffer, ignore_damage } = r {
            s.hyprland.asked.push(format!("copy {ignore_damage}"));
            s.shots.into = Some(buffer);
            s.paint([0, 0, 255, 0]);
            o.ready(0, 0, 0);
        }
    };
}

fn asked(wanted: &'static [&'static str]) -> Step {
    asked_of("Hyprland is asked", |s| &mut s.hyprland.asked, wanted)
}

fn like_hyprland() -> Options {
    Options { hyprland: true, ..Options::default() }
}

fn a_released_grab_cannot_activate_its_replacement(name: &str) {
    let (a, log) = (Kept::default(), Log::new());
    let sink = log.sink();
    let keep = Rc::new(RefCell::new(None));
    let held = keep.clone();
    run(
        name,
        like_hyprland(),
        vec![
            open(&a, "one"),
            shown(&a),
            act(&a, "replace the grab before returning to the loop", move |t, v| {
                let g = desktop(t).grab_focus(sink.clone()).unwrap();
                g.over(&[v.window()]);
                drop(g);
                let next = desktop(t).grab_focus(sink.clone()).unwrap();
                next.over(&[]);
                held.replace(Some(next));
            }),
            asked(&["add one", "commit", "end"]),
            heard(&log, "the replacement has no surfaces", vec![]),
        ],
    );
}

fn holds_the_focus(name: &str) {
    let (a, b, log) = (Kept::default(), Kept::default(), Log::new());
    let grab = Rc::new(RefCell::new(None::<Rc<dyn FocusGrab>>));
    let over = |what, windows: Vec<&Kept>| {
        let (grab, windows) = (grab.clone(), windows.into_iter().cloned().collect::<Vec<_>>());
        once(what, move |_| {
            let windows: Vec<_> = windows.iter().map(|w| w.get().window()).collect();
            grab.borrow().as_ref().expect("a grab").over(&windows);
        })
    };
    let (sink, begun, ended) = (log.sink(), grab.clone(), grab.clone());
    run(
        name,
        like_hyprland(),
        vec![
            open(&a, "one"),
            shown(&a),
            open(&b, "two"),
            shown(&b),
            once("begin", move |t| {
                begun.replace(desktop(t).grab_focus(sink.clone()));
            }),
            over("one", vec![&a]),
            once("the grab reaches the compositor while the app is busy", |t| {
                let start = Instant::now();
                while t.server.get().hyprland.asked.is_empty() {
                    assert!(start.elapsed() < Duration::from_secs(2), "the grab is still queued");
                    std::thread::sleep(Duration::from_millis(1));
                }
            }),
            asked(&["add one", "commit"]),
            heard(&log, "it holds", vec![true]),
            over("both", vec![&a, &b]),
            asked(&["add two", "commit"]),
            over("the other", vec![&b]),
            asked(&["remove one", "commit"]),
            act(&b, "close it", |_, v| v.window().close()),
            // The compositor knows by itself that its surface went.
            asked(&["commit"]),
            there("a click elsewhere", |s| {
                s.hyprland.grab.as_ref().unwrap().cleared();
                true
            }),
            heard(&log, "it is over", vec![true, false]),
            once("enough", move |_| drop(ended.take())),
            asked(&["end"]),
        ],
    );
}

fn a_focus_grab_moves_between_surfaces(name: &str) {
    let (a, b, log) = (Kept::default(), Kept::default(), Log::new());
    let grab = Rc::new(RefCell::new(None::<Rc<dyn FocusGrab>>));
    let (sink, begun, moved) = (log.sink(), grab.clone(), grab.clone());
    run(
        name,
        like_hyprland(),
        vec![
            open(&a, "one"),
            shown(&a),
            open(&b, "two"),
            shown(&b),
            act(&a, "hold one", move |t, v| {
                let g = desktop(t).grab_focus(sink.clone()).unwrap();
                g.over(&[v.window()]);
                begun.replace(Some(g));
            }),
            asked(&["add one", "commit"]),
            heard(&log, "it holds", vec![true]),
            act(&a, "close one", |_, v| v.window().close()),
            act(&b, "move to two", move |t, v| {
                let held = moved.borrow();
                let g = held.as_ref().unwrap();
                g.over(&[]);
                t.server.get().hyprland.grab.as_ref().unwrap().cleared();
                g.over(&[v.window()]);
            }),
            there("two is held", |s| s.hyprland.asked.iter().any(|r| r == "add two")),
            heard(&log, "the old cancellation left two alone", vec![true]),
            there("a click elsewhere", |s| {
                s.hyprland.grab.as_ref().unwrap().cleared();
                true
            }),
            heard(&log, "it is over", vec![true, false]),
        ],
    );
}

/// Has the compositor tell of a window, and hears of it.
fn a_window(log: &Log<ToplevelEvent>, held: &Rc<RefCell<Option<Hold>>>) -> Vec<Step> {
    let (sink, held) = (log.sink(), held.clone());
    vec![
        once("watch", move |t| {
            held.replace(desktop(t).watch_toplevels(ToplevelList::Managed, sink.clone()));
        }),
        there("bound", |s| s.desk.manager.is_some()),
        there("a window", |s| {
            let a = s.managed("a");
            a.title("A".into());
            a.done();
            s.hyprland.toplevel = Some(a);
            true
        }),
    ]
}

fn knows_hyprlands_numbers(name: &str) {
    let (log, held) = (Log::new(), Rc::default());
    let mut steps = a_window(&log, &held);
    steps.push(step("its number", move |_| {
        let heard = log.0.borrow();
        let [ToplevelEvent::Changed(first), ToplevelEvent::Changed(then)] = &heard[..] else { return false };
        assert_eq!((first.title.as_str(), first.address), ("A", None));
        assert_eq!(*then, Toplevel { address: Some(0x1_0000_0002), ..first.clone() });
        true
    }));
    run(name, like_hyprland(), steps);
}

fn a_window_is_told_when_it_is_complete(name: &str) {
    let (log, held) = (Log::new(), Rc::default());
    let mut steps = a_window(&log, &held);
    steps.push(there("one of its own, which outlives it", |s| {
        let (a, b) = (s.hyprland.toplevel.take().unwrap(), s.managed("b"));
        b.parent(Some(&a));
        a.closed();
        b.title("B".into());
        b.done();
        true
    }));
    steps.push(step("is heard of with its title, then its number", move |_| {
        let heard = log.0.borrow();
        let others = heard.iter().filter_map(|e| match e {
            ToplevelEvent::Changed(t) if t.title != "A" => Some((t.title.as_str(), t.address)),
            _ => None,
        });
        let others: Vec<_> = others.collect();
        assert!(others.first().is_none_or(|b| *b == ("B", None)), "{others:?}");
        others.get(1).is_some_and(|b| *b == ("B", Some(0x1_0000_0002)))
    }));
    run(name, like_hyprland(), steps);
}

fn takes_pictures_of_hyprlands_windows(name: &str) {
    let (windows, held, log) = (Log::new(), Rc::default(), Log::new());
    let mut steps = a_window(&windows, &held);
    let lens = Rc::new(RefCell::new(None::<Rc<dyn Capture>>));
    let (begun, again, sink) = (lens.clone(), lens.clone(), log.sink());
    let frame = CaptureEvent::Frame { size: (4, 2), turn: Turn::default() };
    steps.extend([
        step("capture", move |t| {
            let Some(ToplevelEvent::Changed(a)) = windows.0.borrow().first().cloned() else { return false };
            let d = desktop(t);
            assert!(d.can_capture(ToplevelList::Managed));
            let lens = d.capture(CaptureSource::Toplevel(a.id), true, sink.clone()).expect("a capture");
            lens.next();
            begun.replace(Some(lens));
            true
        }),
        asked(&["frame 1", "copy 1"]),
        heard(&log, "a picture", vec![frame]),
        once("another", move |_| again.borrow().as_ref().unwrap().next()),
        asked(&["frame 1", "copy 0"]),
        heard(&log, "two pictures", vec![frame, frame]),
        there("it closes", |s| {
            s.hyprland.toplevel.take().unwrap().closed();
            true
        }),
        heard(&log, "no more", vec![frame, frame, CaptureEvent::Stopped]),
    ]);
    run(name, like_hyprland(), steps);
}
