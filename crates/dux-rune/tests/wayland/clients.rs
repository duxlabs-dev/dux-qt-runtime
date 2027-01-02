//! Windows that show what other processes drew.

use std::cell::RefCell;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dux_scene::*;
use rune_media_surface::native_surface::linux::{DRM_FORMAT_ABGR8888, DRM_FORMAT_ARGB8888, DRM_FORMAT_XRGB8888};

use super::captures::needs_shared_memory;
use super::client::{Case, Step, Test, View, run};
use super::desktops::{Log, heard, once};
use super::input::{act, hears, until};
use super::panels::{bar, is, panel};
use super::server::Options;
use super::toplevels::{Kept, shown, step, wait};

pub const CASES: &[Case] = &[
    ("shows_pixels_of_another_process", shows_pixels_of_another_process),
    ("shows_the_gpu_memory_of_another_process", shows_the_gpu_memory_of_another_process),
    ("shows_every_layout_it_offers", shows_every_layout_it_offers),
    ("gives_every_picture_back", gives_every_picture_back),
    ("shows_what_was_drawn_into_the_same_memory", shows_what_was_drawn_into_the_same_memory),
    ("refuses_what_it_cannot_draw", refuses_what_it_cannot_draw),
    ("tells_only_what_can_be_seen", tells_only_what_can_be_seen),
    ("tells_nothing_of_what_is_covered_in_the_window", tells_nothing_of_what_is_covered_in_the_window),
    ("goes_on_in_a_layer_that_stays_the_same", goes_on_in_a_layer_that_stays_the_same),
    ("draws_many_at_once_and_hands_all_back", draws_many_at_once_and_hands_all_back),
    ("has_the_files_of_a_buffer_once", has_the_files_of_a_buffer_once),
    ("keeps_a_picture_for_the_next_gpu", keeps_a_picture_for_the_next_gpu),
    ("a_commit_without_a_picture_costs_none", a_commit_without_a_picture_costs_none),
    ("a_small_process_has_no_gpu_while_nothing_moves", a_small_process_has_no_gpu_while_nothing_moves),
    ("a_video_goes_on_after_the_gpu_went", a_video_goes_on_after_the_gpu_went),
    ("a_layer_that_stays_the_same_keeps_the_gpu", a_layer_that_stays_the_same_keeps_the_gpu),
    ("tells_the_keyboard_as_it_was_for_each_key", tells_the_keyboard_as_it_was_for_each_key),
    ("tells_of_a_modifier_that_was_let_go_meanwhile", tells_of_a_modifier_that_was_let_go_meanwhile),
];

const SIZE: (u32, u32) = (16, 8);
const RED: [f64; 4] = [1.0, 0.0, 0.0, 1.0];
const BLUE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];
/// What lies between two bytes is rounded as the GPU likes.
const HALF: f64 = 128.0 / 255.0;

type Told = Log<ClientTold>;

/// Another process's surface, and the commits whose pictures it has back.
#[derive(Clone)]
struct Theirs {
    surface: Rc<RefCell<Option<Rc<dyn ClientSurface>>>>,
    told: Told,
    back: Arc<Mutex<Vec<u64>>>,
}

struct Lent(u64, Arc<Mutex<Vec<u64>>>);

impl Drop for Lent {
    fn drop(&mut self) {
        self.1.lock().unwrap().push(self.0);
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
        self.show(
            commit,
            commit,
            format,
            ClientMemory::Gpu { buffer, lease: Box::new(Lent(commit, self.back.clone())) },
        );
    }

    /// What is in the window at two places that are far apart.
    fn looks(&self, t: &Test) -> [[u8; 4]; 2] {
        self.looks_in(t, self.list(), 1.0)
    }

    fn looks_in(&self, t: &Test, list: Rc<DisplayList>, scale: f64) -> [[u8; 4]; 2] {
        let size = Size::new(SIZE.0.into(), SIZE.1.into());
        let frame = Frame { list, size, clear: Color::from_u8(0, 0, 0, 0) };
        let drawn = t.platform.render(&frame, scale).expect("a picture").rgba;
        [0, drawn.len() - 4].map(|at| drawn[at..at + 4].try_into().unwrap())
    }

    /// The pictures of these commits, in order, and no others.
    fn has_back(&self, commits: &[u64]) -> Step {
        let (back, commits) = (self.back.clone(), commits.to_vec());
        step("pictures come back", move |_| {
            let mut now = back.lock().unwrap().clone();
            now.sort_unstable();
            assert!(now.iter().all(|c| commits.contains(c)), "{now:?} came back, not {commits:?}");
            now == commits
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
            a.act("without alpha", |_, a| a.pixels(5, DRM_FORMAT_XRGB8888, [9, 0, 0, 255], None)),
            a.tells("it was shown", &[1, 3, 4, 5]),
            a.act("it covers what is behind", |t, a| assert_eq!(a.looks(t), [[0, 0, 9, 255]; 2])),
            a.act("the lower right of it", |_, a| {
                // Only the last of each row is green.
                let row = [[0, 0, 9, 255]; 15].into_iter().chain([[0, 9, 0, 255]]).flatten().collect::<Vec<u8>>();
                let damage = Some([Rect::new(4.0, 4.0, 12.0, 4.0)].into());
                let memory = ClientMemory::Pixels { bytes: Arc::new(row.repeat(SIZE.1 as usize)), damage };
                a.show(6, 6, DRM_FORMAT_XRGB8888, memory);
            }),
            a.tells("it was shown", &[1, 3, 4, 5, 6]),
            a.act("only that is new", |t, a| assert_eq!(a.looks(t), [[0, 0, 9, 255], [0, 9, 0, 255]])),
            a.act("no more", |_, a| a.surface().show(None)),
            a.act("nothing again", |t, a| assert_eq!(a.looks(t), [[0; 4]; 2])),
        ],
    );
}

fn picture(t: &Test, [r, g, b, a]: [f64; 4]) -> (u32, Arc<dyn ClientDmabuf>) {
    if t.platform.client_buffers().unwrap().gpu().is_none() {
        super::skip("there is no GPU, which others could draw with as well")
    }
    let format = DRM_FORMAT_ARGB8888;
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
            let memory = ClientMemory::Gpu { buffer, lease: Box::new(Lent(commit, a.back.clone())) };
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
            a.act("half red", |t, a| a.memory(1, picture(t, [1.0, 0.0, 0.0, HALF]))),
            a.tells("it was shown", &[1]),
            a.act("it draws", |t, a| assert_eq!(a.looks(t), [[128, 0, 0, 128]; 2])),
            // What it has in place of alpha says nothing.
            a.act("without alpha", |t, a| {
                a.memory(2, (DRM_FORMAT_XRGB8888, picture(t, [0.0, 0.0, 1.0, HALF]).1));
            }),
            a.tells("it was shown", &[1, 2]),
            a.act("it covers what is behind", |t, a| assert_eq!(a.looks(t), [[0, 0, 128, 255]; 2])),
            a.act("the GPU is lost", |t, _| t.platform.lose_gpu()),
            wait(Duration::from_millis(300)),
            a.act("it is there again", |t, a| assert_eq!(a.looks(t), [[0, 0, 128, 255]; 2])),
            a.act("from memory", |_, a| a.pixels(3, DRM_FORMAT_ARGB8888, [0, 255, 0, 255], None)),
            a.tells("it was shown", &[1, 2, 3]),
            a.act("it draws", |t, a| assert_eq!(a.looks(t), [[0, 255, 0, 255]; 2])),
            a.has_back(&[1, 2]),
        ],
    );
}

fn gives_every_picture_back(name: &str) {
    needs_shared_memory();
    let (a, v) = (Theirs::new(), Kept::default());
    let (drawn, other) = (Rc::new(RefCell::new(None)), Theirs::new());
    let (first, again, window) = (drawn.clone(), drawn, v.clone());
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            a.act("a picture", move |t, a| {
                let p = picture(t, RED);
                a.memory(1, p.clone());
                first.replace(Some(p));
            }),
            a.tells("it was shown", &[1]),
            a.act("another", |t, a| a.memory(2, picture(t, BLUE))),
            a.has_back(&[1]),
            a.tells("it was shown", &[1, 2]),
            a.act("the first again", move |_, a| a.memory(3, again.borrow().clone().unwrap())),
            a.has_back(&[1, 2]),
            a.tells("it was shown", &[1, 2, 3]),
            act(&v, "nobody looks", |_, v| v.window().hide()),
            a.act("two that are never drawn", |t, a| {
                a.memory(4, picture(t, BLUE));
                a.memory(5, picture(t, RED));
            }),
            // Nor is what was shown last needed again.
            a.has_back(&[1, 2, 3, 4]),
            a.act("nothing any more", |_, a| a.surface().show(None)),
            a.has_back(&[1, 2, 3, 4, 5]),
            step("no thread waits for the GPU any more", |_| {
                let names = std::fs::read_dir("/proc/self/task").unwrap().flatten();
                let names = names.filter_map(|t| std::fs::read_to_string(t.path().join("comm")).ok());
                !names.into_iter().any(|n| n.starts_with("rune-video") || n.starts_with("gpu-done"))
            }),
            act(&v, "look again", |_, v| v.window().show()),
            a.act("one more", |t, a| a.memory(6, picture(t, BLUE))),
            a.tells("it was shown", &[1, 2, 3, 6]),
            a.act("nobody looks by the time the next would be drawn", move |t, a| {
                a.memory(7, picture(t, RED));
                window.get().window().hide();
            }),
            a.has_back(&[1, 2, 3, 4, 5, 6]),
            act(&v, "look again", |_, v| v.window().show()),
            a.tells("it was shown", &[1, 2, 3, 6, 7]),
            a.act("it draws", |t, a| assert_eq!(a.looks(t), [[255, 0, 0, 255]; 2])),
            // While another process still shows something.
            other.act("another process", move |t, o| {
                let buffers = t.platform.client_buffers().unwrap();
                o.surface.replace(Some(buffers.surface(o.told.sink())));
                o.memory(1, picture(t, RED));
                _ = o.looks(t);
            }),
            a.act("nothing any more", |_, a| a.surface().show(None)),
            a.has_back(&[1, 2, 3, 4, 5, 6, 7]),
            a.act("one more", |t, a| a.memory(8, picture(t, BLUE))),
            a.tells("it was shown", &[1, 2, 3, 6, 7, 8]),
            a.act("the GPU is lost", |t, _| t.platform.lose_gpu()),
            wait(Duration::from_millis(300)),
            a.act("the process ends", |_, a| _ = a.surface.take()),
            a.has_back(&[1, 2, 3, 4, 5, 6, 7, 8]),
            other.has_back(&[]),
            other.act("the other as well", |_, o| _ = o.surface.take()),
            other.has_back(&[1]),
        ],
    );
}

fn shows_what_was_drawn_into_the_same_memory(name: &str) {
    needs_shared_memory();
    let (a, v) = (Theirs::new(), Kept::default());
    let kept = Rc::new(RefCell::new(None));
    let first = kept.clone();
    let steps = vec![
        a.open(&v, "one"),
        shown(&v),
        a.act("a picture", move |t, a| {
            let p = picture(t, RED);
            a.memory(1, p.clone());
            first.replace(Some(p));
        }),
        a.tells("it was shown", &[1]),
        a.act("the next in the same memory", move |_, a| a.memory(2, kept.take().unwrap())),
        a.tells("it was shown", &[1, 2]),
        a.has_back(&[1]),
        a.act("it draws", |t, a| assert_eq!(a.looks(t), [[255, 0, 0, 255]; 2])),
        a.act("nothing any more", |_, a| a.surface().show(None)),
        a.has_back(&[1, 2]),
    ];
    run(name, Options::default(), steps);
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
            assert_eq!(a.back.lock().unwrap().len(), n);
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
        a.act("red", |t, a| a.memory(1, picture(t, RED))),
        a.tells("it was shown", &[1]),
        a.act("a layout nobody has", move |_, a| a.memory(2, fake(0x77))),
        refused(1),
        a.act("no memory of the GPU", move |_, a| a.memory(3, fake(0))),
        refused(2),
        a.act("an unknown format", |t, a| a.memory(4, (0x3231_564e, picture(t, BLUE).1))),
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

fn all_of_it(source: TextureSource) -> Cmd {
    let all = Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into());
    let (radii, sampling, tint) = ([0.0; 4], Sampling::default(), Color::WHITE);
    Cmd::from(ImageCmd { source, src: all, dst: all, radii, sampling, tint })
}

/// A texture with the surface in it.
fn layer(a: &Theirs, revision: u64) -> Cmd {
    Cmd::from(TextureDef {
        id: TextureId(7),
        list: a.list(),
        source_rect: Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into()),
        size: None,
        mipmap: false,
        samples: 0,
        revision,
    })
}

fn has(what: &'static str, v: &Kept, a: &Theirs, list: impl Fn(&Theirs) -> Vec<Cmd> + 'static) -> Step {
    let a = a.clone();
    act(v, what, move |_, v| {
        v.list.replace(Rc::new(DisplayList { cmds: list(&a) }));
        v.window().request_frame();
    })
}

fn tells_nothing_of_what_is_covered_in_the_window(name: &str) {
    let (a, v) = (Theirs::new(), Kept::default());
    let over = |x: f64, w: f64| {
        let rect = Rect::new(x, 0.0, w, 50.0);
        let (fill, border_color) = (Paint::Solid(Color::BLACK), Color::BLACK);
        Cmd::from(RectCmd { rect, radii: [0.0; 4], fill, border: 0.0, border_color, antialias: false })
    };
    let green = |a: &Theirs, n| a.pixels(n, DRM_FORMAT_ARGB8888, [0, n as u8, 0, 255], None);
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            has("two things cover it", &v, &a, move |a| {
                vec![all_of_it(TextureSource::External(a.surface().texture())), over(0.0, 9.0), over(9.0, 9.0)]
            }),
            wait(Duration::from_millis(100)),
            a.act("a picture", move |_, a| green(a, 1)),
            wait(Duration::from_millis(200)),
            a.tells("nobody saw it", &[]),
            has("a part is left open", &v, &a, move |a| {
                vec![all_of_it(TextureSource::External(a.surface().texture())), over(0.0, 9.0), over(10.0, 9.0)]
            }),
            a.tells("it was shown", &[1]),
            has("it is in a texture that nothing draws", &v, &a, |a| vec![layer(a, 1)]),
            wait(Duration::from_millis(100)),
            a.act("another", move |_, a| green(a, 2)),
            wait(Duration::from_millis(200)),
            a.tells("nobody saw that", &[1]),
            has("the texture is drawn", &v, &a, |a| vec![layer(a, 1), all_of_it(TextureSource::Texture(TextureId(7)))]),
            a.tells("it was shown", &[1, 2]),
        ],
    );
}

fn goes_on_in_a_layer_that_stays_the_same(name: &str) {
    let (a, v) = (Theirs::new(), Kept::default());
    let green = |a: &Theirs, n| a.pixels(n, DRM_FORMAT_ARGB8888, [0, n as u8, 0, 255], None);
    let drawn = |a: &Theirs, revision| vec![layer(a, revision), all_of_it(TextureSource::Texture(TextureId(7)))];
    let looks = move |t: &Test, a: &Theirs, revision, scale, n| {
        let list = Rc::new(DisplayList { cmds: drawn(a, revision) });
        assert_eq!(a.looks_in(t, list, scale), [[0, n, 0, 255]; 2]);
    };
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            has("a layer", &v, &a, move |a| drawn(a, 1)),
            a.act("a picture", move |_, a| green(a, 1)),
            a.tells("it was shown", &[1]),
            a.act("another", move |_, a| green(a, 2)),
            a.tells("it was shown", &[1, 2]),
            a.act("it draws", move |t, a| looks(t, a, 1, 1.0, 2)),
            a.act("another that only a screen of another scale has", move |t, a| {
                green(a, 3);
                looks(t, a, 1, 2.0, 3);
                looks(t, a, 1 | TextureDef::FROZEN, 1.0, 3);
            }),
            a.tells("it was shown", &[1, 2, 3]),
            has("the layer is to stay as it is", &v, &a, move |a| drawn(a, 1 | TextureDef::FROZEN)),
            wait(Duration::from_millis(100)),
            a.act("one more", move |_, a| green(a, 4)),
            wait(Duration::from_millis(200)),
            a.tells("nobody saw it", &[1, 2, 3]),
            a.act("it stays", move |t, a| looks(t, a, 1 | TextureDef::FROZEN, 1.0, 3)),
            has("it goes on", &v, &a, move |a| drawn(a, 1)),
            a.tells("it was shown", &[1, 2, 3, 4]),
        ],
    );
}

/// Rune once forgot to hand back the first of more than 64.
fn draws_many_at_once_and_hands_all_back(name: &str) {
    needs_shared_memory();
    let (a, v) = (Theirs::new(), Kept::default());
    let steps = vec![
        a.open(&v, "one"),
        shown(&v),
        a.act("many at once", |t, a| {
            let buffers = t.platform.client_buffers().unwrap();
            let one = picture(t, RED);
            let all: Vec<_> = (0..65).map(|_| buffers.surface(a.told.sink())).collect();
            for surface in &all {
                let memory = ClientMemory::Gpu { buffer: one.1.clone(), lease: Box::new(Lent(1, a.back.clone())) };
                surface.show(Some(ClientFrame { commit: 1, serial: 1, size: SIZE, format: one.0, memory }));
            }
            let draw = |of: &[Rc<dyn ClientSurface>]| {
                let cmds = of.iter().map(|s| all_of_it(TextureSource::External(s.texture()))).collect();
                let size = Size::new(SIZE.0.into(), SIZE.1.into());
                t.platform.render(&Frame { list: Rc::new(DisplayList { cmds }), size, clear: Color::BLACK }, 1.0)
            };
            draw(&all).expect("all can be drawn");
        }),
        a.has_back(&[1; 65]),
    ];
    run(name, Options::default(), steps);
}

/// How many files of ours are this memory.
fn files_of(memory: &dyn ClientDmabuf) -> usize {
    use std::os::unix::fs::MetadataExt;
    let of = rustix::fs::fstat(memory.planes()[0].0).unwrap();
    let all = std::fs::read_dir("/proc/self/fd").unwrap().flatten();
    all.filter_map(|f| std::fs::metadata(f.path()).ok())
        .filter(|m| (m.dev(), m.ino()) == (of.st_dev, of.st_ino))
        .count()
}

fn has_the_files_of_a_buffer_once(name: &str) {
    needs_shared_memory();
    let (a, b, v) = (Theirs::new(), Theirs::new(), Kept::default());
    let (other, kept) = (b.clone(), Rc::new(RefCell::new(None)));
    let (first, then) = (kept.clone(), kept.clone());
    // Of the same memory, to see what is left.
    struct Same(OwnedFd);
    impl ClientDmabuf for Same {
        fn modifier(&self) -> u64 {
            0
        }
        fn planes(&self) -> Vec<(BorrowedFd<'_>, u32, u32)> {
            vec![(self.0.as_fd(), 0, 0)]
        }
    }
    let steps = vec![
        a.open(&v, "one"),
        b.open(&v, "two"),
        a.act("two surfaces have one picture", move |t, a| {
            let p = picture(t, RED);
            let before = files_of(&*p.1);
            a.memory(1, p.clone());
            _ = a.looks(t);
            let once = files_of(&*p.1);
            assert!(once > before);
            other.memory(1, p.clone());
            assert_eq!(other.looks(t), [[255, 0, 0, 255]; 2]);
            assert_eq!(files_of(&*p.1), once);
            let left = Same(p.1.planes()[0].0.try_clone_to_owned().unwrap());
            first.replace(Some((Some(p), left)));
        }),
        a.act("others take its place", |t, a| a.memory(2, picture(t, BLUE))),
        b.act("others take its place", |t, b| b.memory(2, picture(t, BLUE))),
        a.act("its owner lets go of it", move |t, a| {
            _ = (a.looks(t), then.borrow_mut().as_mut().unwrap().0.take());
        }),
        step("nobody has its memory", move |_| files_of(&kept.borrow().as_ref().unwrap().1) == 1),
    ];
    run(name, Options::default(), steps);
}

fn keeps_a_picture_for_the_next_gpu(name: &str) {
    let (a, v) = (Theirs::new(), Kept::default());
    let red = |a: &Theirs, n| a.pixels(n, DRM_FORMAT_ARGB8888, [0, 0, n as u8, 255], None);
    run(
        name,
        Options::default(),
        vec![
            a.open(&v, "one"),
            shown(&v),
            a.act("there is no GPU for a while", move |t, a| {
                t.platform.miss_gpu();
                red(a, 1);
            }),
            a.tells("it was shown once there was", &[1]),
            a.act("it draws", |t, a| assert_eq!(a.looks(t), [[1, 0, 0, 255]; 2])),
            a.act("that is lost", |t, _| t.platform.lose_gpu()),
            wait(Duration::from_millis(300)),
            a.act("it is there again", |t, a| assert_eq!(a.looks(t), [[1, 0, 0, 255]; 2])),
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

/// What a driver has for each that draws is more than the windows of a plugin take.
/// A picture of a video that is as bright as `y`, 16 to 235.
fn grey(memory: &dyn VideoMemory, y: u8) -> Box<dyn std::any::Any> {
    let (luma, colour) = ([y; 256], [128; 128]);
    let plane = |bytes| PlanarPlane { bytes, stride: 16 };
    let picture = Planar {
        size: (16, 16),
        format: PlanarFormat::Nv12,
        planes: [plane(&luma[..]), plane(&colour[..]), PlanarPlane::default()],
        matrix: YuvMatrix::Bt709,
        full_range: false,
        hdr: None,
    };
    memory.fill(&picture).expect("a picture")
}

fn video_list(video: &dyn VideoSurface) -> Rc<DisplayList> {
    let all = Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into());
    let image = ImageCmd {
        source: TextureSource::External(video.texture()),
        src: all,
        dst: all,
        radii: [0.0; 4],
        sampling: Sampling::default(),
        tint: Color::WHITE,
    };
    Rc::new(DisplayList { cmds: vec![Cmd::from(image)] })
}

/// How bright the corner of what this draws is.
fn brightness(t: &Test, list: Rc<DisplayList>, scale: f64) -> u8 {
    let size = Size::new(SIZE.0.into(), SIZE.1.into());
    t.platform.render(&Frame { list, size, clear: Color::BLACK }, scale).expect("a picture").rgba[0]
}

fn color(v: &View, r: f32) {
    let rect = Rect::new(0.0, 0.0, 400.0, 300.0);
    let (fill, border_color) = (Paint::Solid(Color::rgba(r, 0.0, 0.0, 1.0)), Color::BLACK);
    let cmd = RectCmd { rect, radii: [0.0; 4], fill, border: 0.0, border_color, antialias: false };
    v.list.replace(Rc::new(DisplayList { cmds: vec![Cmd::from(cmd)] }));
    v.window().request_frame();
}

/// The next frame is the first that it draws like that.
fn stays_small(t: &Test, v: &View) {
    let Some(gpu) = t.platform.client_buffers().and_then(|b| b.gpu()) else {
        super::skip("there is no GPU, which others could draw with as well")
    };
    dux_rune::stay_small(Some(gpu.device));
    color(v, 1.0);
}

/// Its decoder keeps what it writes to, and isn't started again for the next GPU.
fn a_video_goes_on_after_the_gpu_went(name: &str) {
    needs_shared_memory();
    let v = Kept::default();
    run(
        name,
        Options::default(),
        vec![
            super::input::open(&v, "one"),
            shown(&v),
            act(&v, "it is to stay small", stays_small),
            until(&v, "the GPU goes", |t, _| t.platform.let_gpu_go()),
            act(&v, "a video is shown with each GPU", |t, _| {
                let video = t.platform.video_surface().unwrap();
                let memory = video.memory().unwrap();
                for _ in 0..2 {
                    let before = grey(&*memory, 235);
                    assert!(t.platform.let_gpu_go(), "it is stopped");
                    let between = grey(&*memory, 126);
                    let shows = |picture| {
                        assert!(video.show(picture));
                        brightness(t, video_list(&*video), 1.0)
                    };
                    assert!(shows(before) >= 254);
                    assert!(shows(between).abs_diff(128) <= 2);
                    assert!(shows(grey(&*memory, 16)) <= 1);
                    video.clear();
                }
            }),
        ],
    );
}

/// What it shows went on, or away, so that it couldn't be drawn again.
fn a_layer_that_stays_the_same_keeps_the_gpu(name: &str) {
    needs_shared_memory();
    let v = Kept::default();
    let video: Rc<RefCell<Option<Rc<dyn VideoSurface>>>> = Rc::default();
    let (shows, goes) = (video.clone(), video);
    let layer = |video: &dyn VideoSurface, revision| {
        let layer = TextureDef {
            id: TextureId(7),
            list: video_list(video),
            source_rect: Rect::new(0.0, 0.0, SIZE.0.into(), SIZE.1.into()),
            size: None,
            mipmap: false,
            samples: 0,
            revision,
        };
        Rc::new(DisplayList { cmds: vec![Cmd::from(layer), all_of_it(TextureSource::Texture(TextureId(7)))] })
    };
    run(
        name,
        Options::default(),
        vec![
            super::input::open(&v, "one"),
            shown(&v),
            act(&v, "it is to stay small", stays_small),
            act(&v, "a layer that stays the same", move |t, v| {
                let video = t.platform.video_surface().unwrap();
                assert!(video.show(grey(&*video.memory().unwrap(), 235)));
                v.list.replace(layer(&*video, 1 | TextureDef::FROZEN));
                v.window().request_frame();
                shows.replace(Some(video));
            }),
            wait(Duration::from_millis(200)),
            act(&v, "the video stops", move |_, _| goes.take().unwrap().clear()),
            // A window that is still does without the GPU after a second.
            wait(Duration::from_millis(1500)),
            act(&v, "its picture is kept", |t, v| {
                assert!(!t.platform.let_gpu_go());
                // As another window that goes on has it do.
                for _ in 0..300 {
                    brightness(t, Rc::default(), 1.0);
                }
                t.platform.rest();
                // Also on a screen of another scale.
                for scale in [1.0, 2.0, 1.0] {
                    assert!(brightness(t, v.list.borrow().clone(), scale) >= 254, "{scale}");
                }
                assert!(!t.platform.let_gpu_go());
                v.list.take();
                v.window().request_frame();
            }),
            until(&v, "the GPU goes with it", |t, _| t.platform.let_gpu_go()),
        ],
    );
}

fn a_small_process_has_no_gpu_while_nothing_moves(name: &str) {
    needs_shared_memory();
    let v = Kept::default();
    let frames = |t: &Test| t.server.get().window().map_or(0, |w| w.frames);
    let before = Rc::new(std::cell::Cell::new(0));
    let (then, shown_before) = (before.clone(), before.clone());
    run(
        name,
        Options::default(),
        vec![
            super::input::open(&v, "one"),
            shown(&v),
            act(&v, "it is to stay small", stays_small),
            until(&v, "the GPU goes", |t, _| t.platform.let_gpu_go()),
            wait(Duration::from_millis(100)),
            act(&v, "count", move |t, _| then.set(frames(t))),
            wait(Duration::from_millis(200)),
            act(&v, "none is open", |_, _| {
                let files = std::fs::read_dir("/proc/self/fd").unwrap().flatten();
                let files = files.filter_map(|f| std::fs::read_link(f.path()).ok());
                // NVIDIA's driver has its files open for as long as it is loaded, whichever card draws.
                let is_nvidias = |f: &Path| {
                    let card = Path::new("/sys/class/drm").join(f.file_name().unwrap());
                    std::fs::read_link(card.join("device/driver")).is_ok_and(|d| d.ends_with("nvidia"))
                };
                let gpus: Vec<_> = files.filter(|f| f.starts_with("/dev/dri") && !is_nvidias(f)).collect();
                assert!(gpus.is_empty(), "{gpus:?}");
            }),
            act(&v, "a paused video keeps it", |t, _| {
                let video = t.platform.video_surface().unwrap();
                assert!(video.show(grey(&*video.memory().unwrap(), 90)));
                assert!(!t.platform.let_gpu_go(), "its picture is nowhere else");
                video.clear();
                assert!(t.platform.let_gpu_go());
            }),
            act(&v, "something changes", move |t, v| {
                assert_eq!(frames(t), before.get(), "it was drawn for nothing");
                color(v, 0.5);
            }),
            until(&v, "it is shown", move |t, _| frames(t) > shown_before.get()),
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

fn tells_of_a_modifier_that_was_let_go_meanwhile(name: &str) {
    let v = Kept::default();
    let spec = || LayerSpec { keyboard: 1, ..bar() };
    let told: Rc<RefCell<Vec<Option<[u32; 4]>>>> = Rc::default();
    let (noted, all) = (told.clone(), told);
    run(
        name,
        Options::default(),
        vec![
            panel(&v, spec),
            is("bar", "mapped", |s| s.frames > 0),
            act(&v, "close it with a key and go on with Shift", move |t, v| {
                let (platform, noted) = (t.platform.clone(), noted.clone());
                let note = move || noted.borrow_mut().push(platform.keyboard().map(|k| k.modifiers));
                v.on_key.replace(Some(Box::new(note)));
                v.on_press.replace(Some(Box::new(move |w| w.set_layer(&bar()))));
                let mut s = t.server.get();
                s.focus("bar");
                s.key(1, 1, true);
                s.key(2, 1, false);
                s.hold(1, 0);
                s.key(3, 30, true);
                s.key(4, 30, false);
                s.hold(0, 0);
            }),
            until(&v, "it was closed", |_, v| !v.inputs.borrow().is_empty()),
            act(&v, "open it again", move |t, v| {
                t.apps.borrow_mut().clear();
                v.window().set_layer(&spec());
            }),
            until(&v, "the letter comes with Shift", move |_, _| all.borrow().last() == Some(&Some([1, 0, 0, 0]))),
            until(&v, "and that Shift is up again", |t, _| {
                let told = t.apps.borrow().iter().any(|e| matches!(e, AppEvent::KeyboardChanged));
                told && t.platform.keyboard().is_some_and(|k| k.modifiers == [0; 4])
            }),
        ],
    );
}
