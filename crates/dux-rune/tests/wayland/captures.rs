use std::cell::RefCell;
use std::rc::Rc;

use dux_scene::*;
use rune_core::task::block_on;
use rune_media_surface::native_surface::linux::{DRM_FORMAT_ARGB8888, import_formats_for_device};
use wayland_protocols::ext::image_copy_capture::v1::server::ext_image_copy_capture_frame_v1::FailureReason;
use wayland_server::protocol::{wl_output::Transform, wl_shm::Format};

use super::client::{Case, Step, Test, run};
use super::desktops::{Log, asked_of, desktop, heard, once, there};
use super::server::{Options, Server};
use super::shots::is_shared;
use super::toplevels::step;

pub const CASES: &[Case] = &[
    ("takes_a_picture_of_a_screen", takes_a_picture_of_a_screen),
    ("a_picture_changes_its_size", a_picture_changes_its_size),
    ("takes_a_picture_of_a_window", takes_a_picture_of_a_window),
    ("takes_a_picture_the_older_way", takes_a_picture_the_older_way),
    ("pictures_go_through_the_gpu", pictures_go_through_the_gpu),
    ("a_capture_ends_before_its_buffer_is_made", a_capture_ends_before_its_buffer_is_made),
    ("copies_what_the_gpu_cannot_share", copies_what_the_gpu_cannot_share),
    ("takes_pictures_of_three_bytes", takes_pictures_of_three_bytes),
];

type Lens = Rc<RefCell<Option<Rc<dyn Capture>>>>;

fn begin(lens: &Lens, log: &Log<CaptureEvent>, pointer: bool) -> Step {
    let (lens, sink) = (lens.clone(), log.sink());
    once("capture", move |t| {
        let screen = CaptureSource::Screen(t.platform.screens()[0].id);
        let c = desktop(t).capture(screen, pointer, sink.clone()).expect("a capture");
        c.next();
        lens.replace(Some(c));
    })
}

fn next(lens: &Lens) -> Step {
    let lens = lens.clone();
    once("another", move |_| lens.borrow().as_ref().unwrap().next())
}

fn frame(size: (u32, u32), quarters: u8, mirrored: bool) -> CaptureEvent {
    CaptureEvent::Frame { size, turn: Turn { quarters, mirrored } }
}

/// What the capture's texture draws as.
fn colour(t: &Test, lens: &Lens) -> [u8; 4] {
    let area = Rect::new(0.0, 0.0, 4.0, 4.0);
    let image = ImageCmd {
        source: TextureSource::External(lens.borrow().as_ref().unwrap().texture()),
        src: Rect::new(0.0, 0.0, 4.0, 2.0),
        dst: area,
        radii: [0.0; 4],
        sampling: Sampling::default(),
        tint: Color::WHITE,
    };
    let list = Rc::new(DisplayList { cmds: vec![Cmd::from(image)] });
    let shown = t.platform.render(&Frame { list, size: Size::new(4.0, 4.0), clear: Color::from_u8(0, 0, 0, 0) }, 1.0);
    shown.expect("a picture").rgba[..4].try_into().unwrap()
}

fn draws(lens: &Lens, wanted: [u8; 4]) -> Step {
    let lens = lens.clone();
    once("it draws", move |t| assert_eq!(colour(t, &lens), wanted))
}

fn asked(wanted: &'static [&'static str]) -> Step {
    asked_of("the compositor is asked", |s| &mut s.shots.asked, wanted)
}

fn takes_a_picture_of_a_screen(name: &str) {
    let (lens, log) = (Lens::default(), Log::new());
    let (a, b) = (frame((4, 2), 0, false), frame((4, 2), 1, true));
    let gone = lens.clone();
    run(
        name,
        Options::default(),
        vec![
            begin(&lens, &log, true),
            asked(&["screen true"]),
            there("an offer", |s| {
                s.wants((4, 2), false);
                true
            }),
            asked(&["damage 0,0 4x2", "capture"]),
            // One is on its way.
            next(&lens),
            there("half red", |s| {
                s.paint([0, 0, 128, 128]);
                let f = s.shots.frame.as_ref().unwrap();
                f.damage(0, 0, 4, 2);
                f.ready();
                true
            }),
            heard(&log, "a frame", vec![a]),
            draws(&lens, [128, 0, 0, 128]),
            next(&lens),
            // Shared memory was read, so the one buffer is as it was.
            asked(&["capture"]),
            once("the GPU is lost", |t| t.platform.lose_gpu()),
            there("blue", |s| {
                s.paint([255, 0, 0, 255]);
                let f = s.shots.frame.as_ref().unwrap();
                f.transform(Transform::Flipped90);
                f.damage(1, 0, 1, 1);
                f.ready();
                true
            }),
            heard(&log, "another frame", vec![a, b]),
            draws(&lens, [0, 0, 255, 255]),
            once("enough", move |_| drop(gone.take())),
            asked(&["end"]),
        ],
    );
}

fn a_picture_changes_its_size(name: &str) {
    let (lens, log) = (Lens::default(), Log::new());
    run(
        name,
        Options::default(),
        vec![
            begin(&lens, &log, false),
            asked(&["screen false"]),
            there("an offer", |s| {
                s.wants((4, 2), false);
                true
            }),
            asked(&["damage 0,0 4x2", "capture"]),
            there("too late", |s| {
                s.shots.frame.as_ref().unwrap().failed(FailureReason::BufferConstraints);
                s.wants((6, 3), false);
                true
            }),
            asked(&["damage 0,0 6x3", "capture"]),
            there("again", |s| {
                s.wants((8, 4), false);
                s.shots.frame.as_ref().unwrap().failed(FailureReason::BufferConstraints);
                true
            }),
            asked(&["damage 0,0 8x4", "capture"]),
            there("the end", |s| {
                s.shots.frame.as_ref().unwrap().failed(FailureReason::Stopped);
                s.session().stopped();
                true
            }),
            heard(&log, "the end", vec![CaptureEvent::Stopped]),
        ],
    );
}

fn takes_a_picture_of_a_window(name: &str) {
    let (lens, log, tops) = (Lens::default(), Log::new(), Log::new());
    let (sink, watch, of, kept) = (log.sink(), tops.sink(), tops, lens.clone());
    let held = Rc::new(RefCell::default());
    let keep = held.clone();
    run(
        name,
        Options::default(),
        vec![
            once("watch", move |t| {
                assert!(desktop(t).can_capture(ToplevelList::Listed));
                assert!(!desktop(t).can_capture(ToplevelList::Managed));
                keep.replace(desktop(t).watch_toplevels(ToplevelList::Listed, watch.clone()));
            }),
            there("bound", |s| s.desk.list.is_some()),
            there("a window", |s| {
                s.listed().done();
                true
            }),
            step("it is listed", move |t| {
                let Some(ToplevelEvent::Changed(top)) = of.0.borrow().first().cloned() else { return false };
                let d = desktop(t);
                assert!(d.capture(CaptureSource::Toplevel(top.id + 100), false, sink.clone()).is_none());
                kept.replace(d.capture(CaptureSource::Toplevel(top.id), false, sink.clone()));
                true
            }),
            asked(&["window false"]),
            once("enough", move |_| drop((lens.take(), held.take()))),
            asked(&["end"]),
        ],
    );
}

fn takes_a_picture_the_older_way(name: &str) {
    let (lens, log) = (Lens::default(), Log::new());
    let upside_down = frame((4, 2), 2, true);
    let (stop, last) = (lens.clone(), log.clone());
    run(
        name,
        Options { sessions: false, ..Options::default() },
        vec![
            once("no windows", |t| assert!(!desktop(t).can_capture(ToplevelList::Listed))),
            begin(&lens, &log, true),
            asked(&["frame 1", "copy"]),
            heard(&log, "a frame", vec![upside_down]),
            // Its alpha says nothing.
            draws(&lens, [255, 0, 0, 255]),
            next(&lens),
            asked(&["frame 1", "copy what changed"]),
            heard(&log, "another", vec![upside_down, upside_down]),
            there("the screen goes", |s| {
                s.unplug("one");
                true
            }),
            heard(&last, "the end", vec![upside_down, upside_down, CaptureEvent::Stopped]),
            once("let go", move |_| drop(stop.take())),
        ],
    );
}

/// What the driver can do, asked without the code under test.
pub struct Driver {
    /// The layouts of ARGB8888 it takes from others.
    pub modifiers: Vec<u64>,
    pub shows_windows: bool,
}

impl Driver {
    pub fn ask() -> Option<Self> {
        use rune_gpu as gpu;
        let instance = gpu::Instance::new(gpu::InstanceDescriptor::new_without_display_handle());
        let picked = gpu::pick::pick(&instance, None, true).ok()?;
        let required_features = picked.adapter.features() & gpu::Features::VULKAN_EXTERNAL_MEMORY_DMA_BUF;
        let wanted = gpu::DeviceDescriptor { required_features, ..Default::default() };
        let (device, _) = block_on(picked.adapter.request_device(&wanted)).ok()?;
        let shares = !required_features.is_empty() && device.has_image_drm_format_modifier();
        let formats = if shares { import_formats_for_device(&device) } else { Vec::new() };
        let modifiers = formats.into_iter().filter(|f| f.0 == DRM_FORMAT_ARGB8888).map(|f| f.1).collect();
        let software = picked.adapter.get_info().device_type == gpu::DeviceType::Cpu;
        Some(Self { modifiers, shows_windows: shares || software })
    }
}

pub fn needs_shared_memory() {
    if !Driver::ask().is_some_and(|d| d.modifiers.contains(&0)) {
        super::skip("the GPU's driver doesn't share linear memory");
    }
}

/// What it shows can't be told: only a compositor's own GPU could write it.
fn pictures_go_through_the_gpu(name: &str) {
    needs_shared_memory();
    let (lens, log) = (Lens::default(), Log::new());
    let mut steps = vec![
        begin(&lens, &log, false),
        asked(&["screen false"]),
        there("an offer", |s| {
            s.wants((64, 32), true);
            true
        }),
    ];
    let buffers = Rc::new(RefCell::new(Vec::new()));
    for n in 1..=6 {
        let (seen, shown) = (buffers.clone(), lens.clone());
        steps.push(there("it is taken", move |s| {
            let Some(b) = s.shots.into.take() else { return false };
            assert!(!is_shared(&b), "copied, though the driver shares its memory");
            if !seen.borrow().contains(&b) {
                seen.borrow_mut().push(b);
            }
            let f = s.shots.frame.as_ref().unwrap();
            f.damage(0, 0, 64, 32);
            f.ready();
            true
        }));
        steps.push(heard(&log, "a frame", vec![frame((64, 32), 0, false); n]));
        steps.push(once("it draws", move |t| _ = colour(t, &shown)));
        steps.push(next(&lens));
    }
    steps.push(once("they are used again", move |_| assert!(buffers.borrow().len() <= 3)));
    run(name, Options::default(), steps);
}

fn a_capture_ends_before_its_buffer_is_made(name: &str) {
    needs_shared_memory();
    let (lens, log) = (Lens::default(), Log::new());
    let gone = lens.clone();
    let offer = |s: &mut Server| {
        s.wants((64, 32), true);
        true
    };
    run(
        name,
        Options::default(),
        vec![
            there("hold the answers", |s| {
                s.shots.held = Some(Vec::new());
                true
            }),
            begin(&lens, &log, false),
            asked(&["screen false"]),
            there("an offer", offer),
            there("a buffer is asked for", |s| s.shots.held.as_ref().is_some_and(|h| !h.is_empty())),
            once("enough", move |_| drop(gone.take())),
            asked(&["end"]),
            there("the buffer comes all the same", |s| {
                let held = s.shots.held.take().unwrap();
                held.iter().for_each(|(params, buffer)| params.created(buffer));
                true
            }),
            begin(&lens, &log, false),
            asked(&["screen false"]),
            there("another offer", offer),
            there("another is taken", |s| {
                let Some(b) = s.shots.into.take() else { return false };
                assert!(!is_shared(&b), "copied, though the driver shares its memory");
                s.shots.frame.as_ref().unwrap().ready();
                true
            }),
            heard(&log, "a frame", vec![frame((64, 32), 0, false)]),
        ],
    );
}

fn copies_what_the_gpu_cannot_share(name: &str) {
    let (lens, log) = (Lens::default(), Log::new());
    run(
        name,
        Options::default(),
        vec![
            there("refuse", |s| {
                s.shots.refuses = true;
                true
            }),
            begin(&lens, &log, false),
            asked(&["screen false"]),
            there("an offer", |s| {
                s.wants((4, 2), true);
                true
            }),
            asked(&["damage 0,0 4x2", "capture"]),
            there("green", |s| {
                s.paint([0, 255, 0, 255]);
                s.shots.frame.as_ref().unwrap().ready();
                true
            }),
            heard(&log, "a frame", vec![frame((4, 2), 0, false)]),
            draws(&lens, [0, 255, 0, 255]),
        ],
    );
}

/// As sway has them on NVIDIA's GPU.
fn takes_pictures_of_three_bytes(name: &str) {
    let (lens, log) = (Lens::default(), Log::new());
    run(
        name,
        Options::default(),
        vec![
            begin(&lens, &log, false),
            asked(&["screen false"]),
            there("an offer", |s| {
                s.session().buffer_size(5, 2);
                s.session().shm_format(Format::Bgr888);
                s.session().done();
                true
            }),
            asked(&["damage 0,0 5x2", "capture"]),
            there("a colour", |s| {
                s.paint([200, 20, 10, 0]);
                s.shots.frame.as_ref().unwrap().ready();
                true
            }),
            heard(&log, "a frame", vec![frame((5, 2), 0, false)]),
            draws(&lens, [200, 20, 10, 255]),
        ],
    );
}
