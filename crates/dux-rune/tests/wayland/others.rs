//! What windows have to do with other programs: links, file dialogs, the bell.

use std::cell::{Cell, RefCell};
use std::io::{Read, Write};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::rc::Rc;

use dux_scene::*;
use wayland_protocols::xdg::{
    foreign::zv2::server::{
        zxdg_exported_v2::{self, ZxdgExportedV2},
        zxdg_exporter_v2::{self, ZxdgExporterV2},
    },
    system_bell::v1::server::xdg_system_bell_v1::{self, XdgSystemBellV1},
};
use wayland_server::{Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New};

use super::client::{Case, run};
use super::desktops::Log;
use super::input::{LEFT, act, open, until};
use super::server::{Options, Server, global};
use super::toplevels::{Kept, shown, step};

pub const CASES: &[Case] = &[
    ("gives_tokens_away", gives_tokens_away),
    ("opens_links", opens_links),
    ("a_dialog_belongs_to_a_window", a_dialog_belongs_to_a_window),
    ("a_dialog_belongs_to_the_window_it_was_given", a_dialog_belongs_to_the_window_it_was_given),
    ("rings_the_bell", rings_the_bell),
    ("the_loop_waits_for_other_descriptors", the_loop_waits_for_other_descriptors),
    ("one_readiness_after_a_long_turn", one_readiness_after_a_long_turn),
    ("read_before_timers_after_a_long_frame", read_before_timers_after_a_long_frame),
];

/// Stands in for the system's, first in the path.
pub const OPENER: &str = "#!/bin/sh\nprintf '%s %s' \"$1\" \"$XDG_ACTIVATION_TOKEN\" > \"$XDG_RUNTIME_DIR/part\"\n\
                          mv \"$XDG_RUNTIME_DIR/part\" \"$XDG_RUNTIME_DIR/opened\"\n";

#[derive(Default)]
pub struct Others {
    pub exported: Vec<String>,
    pub taken_back: u32,
    pub rung: Vec<String>,
}

pub fn globals(h: &DisplayHandle) {
    h.create_global::<Server, ZxdgExporterV2, _>(1, ());
    h.create_global::<Server, XdgSystemBellV1, _>(1, ());
}

global!(ZxdgExporterV2, XdgSystemBellV1);

impl Dispatch<ZxdgExporterV2, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ZxdgExporterV2,
        r: zxdg_exporter_v2::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let zxdg_exporter_v2::Request::ExportToplevel { id, surface } = r else { return };
        let exported = init.init(id, ());
        if s.surface(&surface).top.is_none() {
            s.errors.insert("exported what isn't a toplevel".into());
        }
        let title = s.surface(&surface).title.clone();
        exported.handle(format!("handle of {title}"));
        s.others.exported.push(title);
    }
}

impl Dispatch<ZxdgExportedV2, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &ZxdgExportedV2,
        r: zxdg_exported_v2::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let zxdg_exported_v2::Request::Destroy = r {
            s.others.taken_back += 1;
        }
    }
}

impl Dispatch<XdgSystemBellV1, ()> for Server {
    fn request(
        s: &mut Self,
        _: &Client,
        _: &XdgSystemBellV1,
        r: xdg_system_bell_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let xdg_system_bell_v1::Request::Ring { surface } = r {
            let title = surface.map(|w| s.surface(&w).title.clone()).unwrap_or_default();
            s.others.rung.push(title);
        }
    }
}

fn gives_tokens_away(name: &str) {
    let (v, log) = (Kept::default(), Log::new());
    let (sink, got) = (log.sink(), log);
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
            act(&v, "ask", move |t, _| {
                let sink = sink.clone();
                t.platform.activation_token(Box::new(move |token| sink(token)));
            }),
            step("a token by the press", move |t| {
                let wanted = format!("by {}", t.server.get().serial_of_press());
                *got.0.borrow() == [Some(wanted)]
            }),
        ],
    );
}

fn opens_links(name: &str) {
    let opened = std::path::PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").expect("a directory")).join("opened");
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
            act(&v, "a link", |t, _| assert!(t.platform.open_url("https://a.b/c d"))),
            step("opens", move |t| {
                let Ok(text) = std::fs::read_to_string(&opened) else { return false };
                let wanted = format!("https://a.b/c%20d by {}", t.server.get().serial_of_press());
                assert!(text.starts_with(&wanted), "{text}");
                true
            }),
        ],
    );
}

fn a_dialog_belongs_to_a_window(name: &str) {
    let (v, log) = (Kept::default(), Log::new());
    let (sink, got) = (log.sink(), log);
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "keys go to it", |t, _| t.server.get().focus("one")),
            until(&v, "it is active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            act(&v, "ask", move |t, _| {
                let sink = sink.clone();
                let spec = FileDialog {
                    title: "Pick".into(),
                    kind: FileDialogKind::Open,
                    folder: None,
                    name: String::new(),
                    filters: Vec::new(),
                    ..Default::default()
                };
                t.platform.file_dialog(spec, Box::new(move |files| sink(files)));
            }),
            // There is no portal here, and that is told once the window was exported.
            step("no files", move |_| *got.0.borrow() == [None]),
            step("for that window", |t| {
                let s = &t.server.get().others;
                s.exported == ["one"] && s.taken_back == 1
            }),
        ],
    );
}

fn a_dialog_belongs_to_the_window_it_was_given(name: &str) {
    let (a, b) = (Kept::default(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            open(&a, "one"),
            open(&b, "two"),
            shown(&a),
            shown(&b),
            act(&a, "keys go to the first", |t, _| t.server.get().focus("one")),
            until(&a, "it is active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            act(&b, "ask for the second", |t, v| {
                let ask = |parent| {
                    let spec = FileDialog { title: "Pick".into(), parent, ..Default::default() };
                    t.platform.file_dialog(spec, Box::new(|_| {}));
                };
                ask(Some(v.window()));
                v.window().hide();
                ask(Some(v.window()));
            }),
            step("the first has the other", |t| t.server.get().others.exported == ["two", "one"]),
        ],
    );
}

fn rings_the_bell(name: &str) {
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "one"),
            shown(&v),
            act(&v, "before it is active", |t, _| t.platform.beep()),
            step("rings", |t| t.server.get().others.rung == [""]),
            act(&v, "keys go to it", |t, _| t.server.get().focus("one")),
            until(&v, "it is active", |_, v| v.heard(&WindowEvent::ActiveChanged(true))),
            act(&v, "again", |t, _| t.platform.beep()),
            step("rings for it", |t| t.server.get().others.rung == ["", "one"]),
        ],
    );
}

/// Echoes what it reads, once it was let.
struct Echo {
    stream: UnixStream,
    unsent: RefCell<Vec<u8>>,
    calls: Cell<u32>,
}

impl dux_scene::Source for Echo {
    fn descriptor(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }

    fn writes(&self) -> bool {
        !self.unsent.borrow().is_empty()
    }

    fn ready(&self) {
        self.calls.update(|n| n + 1);
        let mut unsent = self.unsent.borrow_mut();
        if !unsent.is_empty() {
            (&self.stream).write_all(&unsent).unwrap();
            return unsent.clear();
        }
        let mut read = [0; 8];
        let n = (&self.stream).read(&mut read).unwrap();
        unsent.extend(&read[..n]);
    }
}

fn the_loop_waits_for_other_descriptors(name: &str) {
    let (mut peer, stream) = UnixStream::pair().unwrap();
    peer.set_nonblocking(true).unwrap();
    let echo = Rc::new(Echo { stream, unsent: RefCell::default(), calls: Cell::default() });
    let (mut kept, watched) = (Some(echo.clone()), Rc::downgrade(&echo));
    drop(echo);
    let calls = move || watched.upgrade().map(|e| e.calls.get());
    let (told, over) = (calls.clone(), calls);
    let mut turns = 0;
    run(
        name,
        Options::default(),
        vec![
            (
                "a quiet one isn't called",
                Box::new(move |t| {
                    if turns == 0 {
                        t.platform.watched().unwrap().add(kept.as_ref().unwrap());
                    }
                    turns += 1;
                    if turns == 5 {
                        assert_eq!(told(), Some(0));
                        peer.write_all(b"hello").unwrap();
                    }
                    let mut read = [0; 8];
                    if turns < 5 || !peer.read(&mut read).is_ok_and(|n| read[..n] == *b"hello") {
                        return false;
                    }
                    assert_eq!(told(), Some(2));
                    // More for it, which nobody may hear.
                    peer.write_all(b"late").unwrap();
                    kept = None;
                    true
                }),
            ),
            (
                "one that was let go is gone",
                Box::new(move |t| over().is_none() && t.platform.watched().unwrap().sources().is_empty()),
            ),
        ],
    );
}

fn one_readiness_after_a_long_turn(name: &str) {
    struct Bell(UnixStream, Rc<dux_rune::RunePlatform>);
    impl dux_scene::Source for Bell {
        fn descriptor(&self) -> BorrowedFd<'_> {
            self.0.as_fd()
        }
        fn ready(&self) {
            _ = (&self.0).read(&mut [0]);
            self.1.beep();
        }
    }
    let (mut peer, stream) = UnixStream::pair().unwrap();
    stream.set_nonblocking(true).unwrap();
    let mut socket = Some(stream);
    let mut kept = None;
    run(
        name,
        Options::default(),
        vec![(
            "one byte while the app is busy",
            Box::new(move |t| {
                if let Some(stream) = socket.take() {
                    let bell = Rc::new(Bell(stream, t.platform.clone()));
                    t.platform.watched().unwrap().add(&bell);
                    kept = Some(bell);
                    std::thread::sleep(std::time::Duration::from_millis(12));
                    peer.write_all(b"!").unwrap();
                    return false;
                }
                assert!(kept.is_some());
                let rung = t.server.get().others.rung.clone();
                if rung.is_empty() {
                    return false;
                }
                assert_eq!(rung, [""]);
                true
            }),
        )],
    );
}

fn read_before_timers_after_a_long_frame(name: &str) {
    let v = Kept::default();
    let (peer, stream) = UnixStream::pair().unwrap();
    stream.set_nonblocking(true).unwrap();
    let echo = Rc::new(Echo { stream, unsent: RefCell::default(), calls: Cell::default() });
    let watch = echo.clone();
    let sent = Rc::new(Cell::new(false));
    let wrote = sent.clone();
    run(
        name,
        Options::default(),
        vec![
            open(&v, "first"),
            shown(&v),
            act(&v, "another answer arrives during a frame", move |t, v| {
                t.platform.watched().unwrap().add(&watch);
                let peer = peer.try_clone().unwrap();
                let sent = sent.clone();
                *v.each.borrow_mut() = Some(Box::new(move |_| {
                    (&peer).write_all(b"!").unwrap();
                    sent.set(true);
                    std::thread::sleep(std::time::Duration::from_millis(12));
                }));
                v.window().request_frame();
            }),
            until(&v, "the first wake after drawing", move |_, _| wrote.get()),
            act(&v, "the answer precedes the expired timer", move |_, _| {
                assert_eq!(echo.calls.get(), 1);
            }),
        ],
    );
}
