//! Windows that show what other processes drew.

use std::cell::RefCell;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use dux_scene::*;
use rune_media_surface::native_surface::linux::{DRM_FORMAT_ABGR8888, DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888};

use super::captures::needs_shared_memory;
use super::client::{Case, Step, Test, run};
use super::desktops::{Log, heard, once};
use super::input::{act, hears, until};
use super::server::Options;
use super::toplevels::{Kept, shown, step, wait};

pub const CASES: &[Case] = &[
    ("shows_pixels_of_another_process", shows_pixels_of_another_process),
    ("shows_the_gpu_memory_of_another_process", shows_the_gpu_memory_of_another_process),
    ("shows_every_layout_it_offers", shows_every_layout_it_offers),
    ("gives_every_picture_back", gives_every_picture_back),
    ("refuses_what_it_cannot_draw", refuses_what_it_cannot_draw),
    ("tells_only_what_can_be_seen", tells_only_what_can_be_seen),
    ("a_commit_without_a_picture_costs_none", a_commit_without_a_picture_costs_none),
    ("tells_the_keyboard_as_it_was_for_each_key", tells_the_keyboard_as_it_was_for_each_key),
];

const SIZE: (u32, u32) = (16, 8);
const RED: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

type Told = Log<ClientTold>;

/// Another process's surface, and how many of its pictures it has back.
#[derive(Clone)]
struct Theirs {
    surface: Rc<RefCell<Option<Rc<dyn ClientSurface>>>>,
    told: Told,
    back: Arc<AtomicUsize>,
}

struct Counted(Arc<AtomicUsize>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

impl Theirs {
    fn new() -> Self {
        Self { surface: Rc::default(), told: Log::new(), back: Arc::default() }
    }

    fn surface(&self) -> Rc<dyn ClientSurface> {
        self.surface.borrow().clone().expect("a surface")
    }

    fn list(&self) -> Rc<DisplayList> {
        let all = Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into());
        let image = ImageCmd {
            source: TextureSource::External(self.surface().texture()),
            src: all,
            dst: all,
            radii: [0.0; 4],
            sampling: Sampling::default(),
            tint: Color::WHITE,
        };
        Rc::new(DisplayList { cmds: vec![Cmd::from(image)] })
    }

    fn show(&self, commit: u64, serial: u64, format: u32, memory: ClientMemory) {
        self.surface().show(Some(ClientFrame { commit, serial, size: SIZE, format, memory }));
    }

    fn pixels(&self, commit: u64, format: u32, bytes: [u8; 4], damage: Option<Rect>) {
        let bytes: Arc<Vec<u8>> = Arc::new(bytes.repeat((SIZE.0 * SIZE.1) as usize));
        self.show(commit, commit, format, ClientMemory::Pixels { bytes, damage: damage.map(|d| [d].into()) });
    }

    fn memory(&self, commit: u64, (format, buffer): (u32, Arc<dyn ClientDmabuf>)) {
        self.show(commit, commit, format, ClientMemory::Gpu { buffer, lease: Box::new(Counted(self.back.clone())) });
    }

    /// What is in the window at two places that are far apart.
    fn looks(&self, t: &Test) -> [[u8; 4]; 2] {
        let size = Size::new(SIZE.0.into(), SIZE.1.into());
        let frame = Frame { list: self.list(), size, clear: Color::from_u8(0, 0, 0, 0) };
        let drawn = t.platform.render(&frame, 1.0).expect("a picture").rgba;
        [0, drawn.len() - 4].map(|at| drawn[at..at + 4].try_into().unwrap())
    }

    fn has_back(&self, n: usize) -> Step {
        let back = self.back.clone();
        step("pictures come back", move |_| {
            let now = back.load(Ordering::Relaxed);
            assert!(now <= n, "{now} came back, not {n}");
            now == n
        })
    }

    fn tells(&self, what: &'static str, commits: &[u64]) -> Step {
        heard(&self.told, what, commits.iter().map(|c| ClientTold::Presented(*c)).collect())
    }

    fn act(&self, what: &'static str, f: impl Fn(&Test, &Self) + 'static) -> Step {
        let me = self.clone();
        once(what, move |t| f(t, &me))
    }

    /// A window with the surface in it, before that has a picture.
    fn open(&self, v: &Kept, title: &'static str) -> Step {
        let (me, v) = (self.clone(), v.clone());
        once("open", move |t| {
            let buffers = t.platform.client_buffers().expect("pictures of others");
            me.surface.borrow_mut().get_or_insert_with(|| buffers.surface(me.told.sink()));
            let view = t.hidden(Test::spec(title));
            *view.list.borrow_mut() = me.list();
            view.window().show();
            v.set(view);
        })
    }
}

fn shows_pixels_of_another_process(name: &str) {
    let (a, v) = (Theirs::new(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            a.act("nothing at first", |t, a| assert_eq!(a.looks(t), [[0; 4]; 2])),
            a.act("half red", |_, a| a.pixels(1, DRM_FORMAT_ARGB8888, [0, 0, 128, 128], None)),
            a.tells("it was shown", &[1]),
            a.act("it draws", |t, a| assert_eq!(a.looks(t), [[128, 0, 0, 128]; 2])),
            a.act("more of it changes while nobody draws", |_, a| {
                a.pixels(2, DRM_FORMAT_ARGB8888, [255, 0, 0, 255], Some(Rect::new(0.0, 0.0, 1.0, 1.0)));
                a.pixels(3, DRM_FORMAT_ARGB8888, [0, 255, 0, 255], Some(Rect::new(3.0, 3.0, 1.0, 1e9)));
            }),
            a.tells("only the last was shown", &[1, 3]),
            a.act("what didn't change wasn't read", |t, a| {
                assert_eq!(a.looks(t), [[0, 255, 0, 255], [128, 0, 0, 128]]);
            }),
            a.act("red and blue the other way around", |_, a| {
                a.pixels(4, DRM_FORMAT_ABGR8888, [255, 0, 0, 255], Some(Rect::new(0.0, 0.0, 1.0, 1.0)));
            }),
            a.tells("it was shown", &[1, 3, 4]),
            a.act("all of it is new", |t, a| assert_eq!(a.looks(t), [[255, 0, 0, 255]; 2])),
            a.act("without alpha", |_, a| a.pixels(5, DRM_FORMAT_XRGB8888, [9, 0, 0, 0], None)),
            a.tells("it was shown", &[1, 3, 4, 5]),
            a.act("it covers what is behind", |t, a| assert_eq!(a.looks(t), [[0, 0, 9, 255]; 2])),
            a.act("no more", |_, a| a.surface().show(None)),
            a.act("nothing again", |t, a| assert_eq!(a.looks(t), [[0; 4]; 2])),
        ],
    );
}

fn picture(t: &Test, opaque: bool, [r, g, b, a]: [f64; 4]) -> (u32, Arc<dyn ClientDmabuf>) {
    if t.platform.client_buffers().unwrap().gpu().is_none() {
        super::skip("there is no GPU, which others could draw with as well")
    }
    let format = if opaque { DRM_FORMAT_XRGB8888 } else { DRM_FORMAT_ARGB8888 };
    let clear = Color::rgba(r as f32, g as f32, b as f32, a as f32);
    let frame = Frame { list: Rc::default(), size: Size::new(SIZE.0.into(), SIZE.1.into()), clear };
    (format, t.platform.client_picture(&frame, format, None).expect("a layout").expect("memory to share"))
}

/// Every layout that other processes are offered is one they may use: also the tiled ones, and those that the driver
/// compresses with planes of its own.
fn shows_every_layout_it_offers(name: &str) {
    needs_shared_memory();
    let (a, v) = (Theirs::new(), Kept::default());
    let mut steps = vec![a.open(&v, "one"), shown(&v)];
    steps.push(a.act("each", |t, a| {
        let Some(gpu) = t.platform.client_buffers().unwrap().gpu() else {
            super::skip("there is no GPU, which others could draw with as well")
        };
        let size = (301, 203);
        // Different in every place, so that no tile can be another's.
        let cells = (0..size.0 / 7).flat_map(|x| (0..size.1 / 7).map(move |y| (x, y))).map(|(x, y)| {
            let rect = Rect::new(f64::from(x * 7), f64::from(y * 7), 7.0, 7.0);
            Cmd::from(RectCmd {
                rect,
                radii: [f64::from((x + y) % 4); 4],
                fill: Paint::Solid(Color::from_u8(x as u8 * 5, y as u8 * 8, (x * y) as u8, 255)),
                border: 1.0,
                border_color: Color::from_u8(y as u8 * 8, 255, x as u8 * 5, 255),
                antialias: true,
            })
        });
        let (all, clear) = (Size::new(size.0.into(), size.1.into()), Color::from_u8(9, 99, 199, 255));
        let theirs = Frame { list: Rc::new(DisplayList { cmds: cells.collect() }), size: all, clear };
        let wanted = t.platform.render(&theirs, 1.0).expect("a picture").rgba;
        let mut drawn = 0;
        for (commit, (format, modifier)) in (1..).zip(gpu.formats) {
            let Some(made) = t.platform.client_picture(&theirs, format, Some(modifier)) else { continue };
            let buffer = made.unwrap_or_else(|e| panic!("{format:#x} {modifier:#x}: {e}"));
            let planes = buffer.planes().len();
            let memory = ClientMemory::Gpu { buffer, lease: Box::new(Counted(a.back.clone())) };
            a.surface().show(Some(ClientFrame { commit, serial: commit, size, format, memory }));
            let whole = Rect::new(0.0, 0.0, all.w, all.h);
            let image = ImageCmd {
                source: TextureSource::External(a.surface().texture()),
                src: whole,
                dst: whole,
                radii: [0.0; 4],
                sampling: Sampling::default(),
                tint: Color::WHITE,
            };
            let ours = Frame { list: Rc::new(DisplayList { cmds: vec![Cmd::from(image)] }), ..theirs.clone() };
            let got = t.platform.render(&ours, 1.0).expect("a picture").rgba;
            let other = got.iter().zip(&*wanted).filter(|(a, b)| a != b).count();
            assert_eq!(other, 0, "{format:#x} {modifier:#x} with {planes} planes comes out differently");
            drawn += 1;
        }
        assert!(drawn > 0);
        assert!(!a.told.0.borrow().iter().any(|t| matches!(t, ClientTold::Refused(_))), "{:?}", a.told.0.borrow());
    }));
    run(name, Options::default(), steps);
}

fn shows_the_gpu_memory_of_another_process(name: &str) {
    needs_shared_memory();
    let (a, v) = (Theirs::new(), Kept::default());
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            a.act("half red", |t, a| a.memory(1, picture(t, false, [1.0, 0.0, 0.0, 0.5]))),
            a.tells("it was shown", &[1]),
            a.act("it draws", |t, a| assert_eq!(a.looks(t), [[128, 0, 0, 128]; 2])),
            // What it has in place of alpha says nothing.
            a.act("without alpha", |t, a| {
                a.memory(2, (DRM_FORMAT_XRGB8888, picture(t, false, [0.0, 0.0, 1.0, 0.5]).1));
            }),
            a.tells("it was shown", &[1, 2]),
            a.act("it covers what is behind", |t, a| assert_eq!(a.looks(t), [[0, 0, 128, 255]; 2])),
            a.act("the GPU is lost", |t, _| t.platform.lose_gpu()),
            wait(Duration::from_millis(300)),
            a.act("it is there again", |t, a| assert_eq!(a.looks(t), [[0, 0, 128, 255]; 2])),
            a.act("from memory", |_, a| a.pixels(3, DRM_FORMAT_ARGB8888, [0, 255, 0, 255], None)),
            a.tells("it was shown", &[1, 2, 3]),
            a.act("it draws", |t, a| assert_eq!(a.looks(t), [[0, 255, 0, 255]; 2])),
            a.has_back(2),
        ],
    );
}

fn gives_every_picture_back(name: &str) {
    needs_shared_memory();
    let (a, v) = (Theirs::new(), Kept::default());
    let (drawn, other) = (Rc::new(RefCell::new(None)), Theirs::new());
    let (first, again) = (drawn.clone(), drawn);
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            a.act("a picture", move |t, a| {
                let p = picture(t, false, RED);
                a.memory(1, p.clone());
                first.replace(Some(p));
            }),
            a.tells("it was shown", &[1]),
            a.act("another", |t, a| a.memory(2, picture(t, false, BLUE))),
            a.has_back(1),
            a.tells("it was shown", &[1, 2]),
            a.act("the first again", move |_, a| a.memory(3, again.borrow().clone().unwrap())),
            a.has_back(2),
            a.tells("it was shown", &[1, 2, 3]),
            act(&v, "nobody looks", |_, v| v.window().hide()),
            a.act("two that are never drawn", |t, a| {
                a.memory(4, picture(t, false, BLUE));
                a.memory(5, picture(t, false, RED));
            }),
            a.has_back(3),
            a.act("nothing any more", |_, a| a.surface().show(None)),
            a.has_back(5),
            act(&v, "look again", |_, v| v.window().show()),
            a.act("one more", |t, a| a.memory(6, picture(t, false, BLUE))),
            a.tells("it was shown", &[1, 2, 3, 6]),
            // While another process still shows something.
            other.act("another process", move |t, o| {
                let buffers = t.platform.client_buffers().unwrap();
                o.surface.replace(Some(buffers.surface(o.told.sink())));
                o.memory(1, picture(t, false, RED));
                _ = o.looks(t);
            }),
            a.act("nothing any more", |_, a| a.surface().show(None)),
            a.has_back(6),
            a.act("one more", |t, a| a.memory(7, picture(t, false, BLUE))),
            a.tells("it was shown", &[1, 2, 3, 6, 7]),
            a.act("the GPU is lost", |t, _| t.platform.lose_gpu()),
            wait(Duration::from_millis(300)),
            a.act("the process ends", |_, a| _ = a.surface.take()),
            a.has_back(7),
            other.has_back(0),
            other.act("the other as well", |_, o| _ = o.surface.take()),
            other.has_back(1),
        ],
    );
}

/// What a hostile process sends: an ordinary file with the layout of a buffer.
struct Fake(OwnedFd, u64);

impl ClientDmabuf for Fake {
    fn modifier(&self) -> u64 {
        self.1
    }

    fn planes(&self) -> Vec<(BorrowedFd<'_>, u32, u32)> {
        vec![(self.0.as_fd(), 0, SIZE.0 * 4)]
    }
}

fn refuses_what_it_cannot_draw(name: &str) {
    needs_shared_memory();
    let (a, v) = (Theirs::new(), Kept::default());
    let refused = |n: usize| {
        let (told, a) = (a.told.clone(), a.clone());
        step("refused", move |t| {
            let told = told.0.borrow();
            assert!(told[1..].iter().all(|t| matches!(t, ClientTold::Refused(_))), "{told:?}");
            if told.len() < n + 1 {
                return false;
            }
            assert_eq!(a.looks(t), [[255, 0, 0, 255]; 2], "the one before doesn't stay");
            assert_eq!(a.back.load(Ordering::Relaxed), n);
            true
        })
    };
    let fake = |modifier| {
        let file = rustix::fs::memfd_create("fake", rustix::fs::MemfdFlags::CLOEXEC).unwrap();
        rustix::fs::ftruncate(&file, 1 << 20).unwrap();
        (DRM_FORMAT_ARGB8888, Arc::new(Fake(file, modifier)) as Arc<dyn ClientDmabuf>)
    };
    let steps = vec![
        a.open(&v, "one"),
        shown(&v),
        a.act("red", |t, a| a.memory(1, picture(t, false, RED))),
        a.tells("it was shown", &[1]),
        a.act("a layout nobody has", move |_, a| a.memory(2, fake(0x77))),
        refused(1),
        a.act("no memory of the GPU", move |_, a| a.memory(3, fake(0))),
        refused(2),
        a.act("an unknown format", |t, a| a.memory(4, (0x3231_564e, picture(t, false, BLUE).1))),
        refused(3),
    ];
    run(name, Options::default(), steps);
}

fn tells_only_what_can_be_seen(name: &str) {
    let (a, v) = (Theirs::new(), Kept::default());
    let green = |a: &Theirs, n| a.pixels(n, DRM_FORMAT_ARGB8888, [0, n as u8, 0, 255], None);
    let (told, more) = (a.told.clone(), a.clone());
    let sent = std::cell::Cell::new(3);
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            act(&v, "hide it", |_, v| v.window().hide()),
            a.act("a picture", move |_, a| green(a, 1)),
            wait(Duration::from_millis(200)),
            a.tells("nobody saw it", &[]),
            act(&v, "show it", |_, v| v.window().show()),
            a.tells("it was shown", &[1]),
            act(&v, "scroll it out of the window", |_, v| {
                v.list.take();
                v.window().request_frame();
            }),
            wait(Duration::from_millis(200)),
            a.act("another", move |_, a| green(a, 2)),
            wait(Duration::from_millis(200)),
            a.tells("nobody saw that", &[1]),
            a.open(&v, "covered"),
            a.tells("another window has it", &[1, 2]),
            a.act("something covers that", |t, _| t.server.get().covered = Some("covered")),
            // As a process draws that goes by what it is told.
            step("the compositor asks for no more", move |_| {
                let last = told.0.borrow().last().cloned();
                if last == Some(ClientTold::Presented(sent.get() - 1)) {
                    green(&more, sent.get());
                    sent.set(sent.get() + 1);
                }
                assert!(sent.get() < 8, "it goes on behind another window");
                true
            }),
            wait(Duration::from_millis(300)),
            a.act("few more", |_, a| assert!(a.told.0.borrow().len() <= 4)),
        ],
    );
}

fn a_commit_without_a_picture_costs_none(name: &str) {
    let (a, v) = (Theirs::new(), Kept::default());
    let frames = Rc::new(std::cell::Cell::new(0));
    let before = frames.clone();
    let commits = |t: &Test| t.server.get().window().map_or((0, 0), |w| (w.frames, w.commits));
    let still = Rc::new(std::cell::Cell::new((0, 0)));
    let then = still.clone();
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            a.act("a picture", |_, a| a.pixels(1, DRM_FORMAT_ARGB8888, [0, 0, 255, 255], None)),
            a.tells("it was shown", &[1]),
            until(&v, "the compositor has it", |t, _| t.server.get().window().is_some_and(|w| w.frames > 1)),
            a.act("the same", move |t, a| {
                before.set(commits(t).0);
                for commit in 2..4 {
                    // Only the number counts, so nobody looks at these.
                    let memory = ClientMemory::Pixels { bytes: Arc::new(vec![7; 9]), damage: None };
                    a.show(commit, 1, DRM_FORMAT_ARGB8888, memory);
                }
            }),
            a.tells("it was shown", &[1, 3]),
            wait(Duration::from_millis(100)),
            a.act("without a picture", move |t, a| {
                assert_eq!(commits(t).0, frames.get());
                assert_eq!(a.looks(t), [[255, 0, 0, 255]; 2]);
                then.set(commits(t));
            }),
            wait(Duration::from_millis(500)),
            a.act("nothing goes on", move |t, _| assert_eq!(commits(t), still.get())),
        ],
    );
}

fn tells_the_keyboard_as_it_was_for_each_key(name: &str) {
    let v = Kept::default();
    let seen: Rc<RefCell<Vec<Option<[u32; 4]>>>> = Rc::default();
    let masks = |t: &Test| t.platform.keyboard().map(|k| k.modifiers);
    let changes = |t: &Test| t.apps.borrow().iter().filter(|e| matches!(e, AppEvent::KeyboardChanged)).count();
    let all = seen.clone();
    let before = Rc::new(std::cell::Cell::new(0));
    let then = before.clone();
    run(
        name,
        Options::default(),
        vec![
            super::input::open(&v, "one"),
            shown(&v),
            act(&v, "a keyboard", move |t, v| {
                let k = t.platform.keyboard().expect("a keyboard");
                assert!(k.keymap.starts_with(b"xkb_keymap") && k.keymap.ends_with(b"};"));
                assert_eq!(k.repeat, (50, 100));
                let (platform, seen) = (t.platform.clone(), seen.clone());
                v.on_key.replace(Some(Box::new(move || {
                    seen.borrow_mut().push(platform.keyboard().map(|k| k.modifiers));
                })));
            }),
            act(&v, "keys and modifiers at once", |t, _| {
                let mut s = t.server.get();
                s.focus("one");
                s.key(1, 42, true);
                s.hold(1, 0);
                s.key(2, 30, true);
                s.key(3, 30, false);
                s.hold(0, 1);
                s.key(4, 46, true);
                s.key(5, 46, false);
            }),
            hears(&v, "the keys", 5, move |_| {
                let wanted = [[0; 4], [1, 0, 0, 0], [1, 0, 0, 0], [0, 0, 0, 1], [0, 0, 0, 1]];
                assert_eq!(*all.borrow(), wanted.map(Some));
            }),
            act(&v, "a modifier alone", move |t, _| {
                then.set(changes(t));
                t.server.get().hold(4, 1);
            }),
            until(&v, "it is told", move |t, _| changes(t) == before.get() + 1 && masks(t) == Some([4, 0, 0, 1])),
            act(&v, "unplug it", |t, _| t.server.get().plug_keyboard(false)),
            until(&v, "there is none", |t, _| t.platform.keyboard().is_none()),
        ],
    );
}
