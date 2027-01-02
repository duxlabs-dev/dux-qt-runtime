//! Pictures in the GPU's memory, here plain memory that the kernel makes a dmabuf of. Without leave to do that these
//! tests do nothing.

use std::os::fd::{AsFd, OwnedFd};

use rune_wayland::__bindings::all::*;
use rustix::pipe::{PipeFlags, pipe_with};

use super::peer::*;
use super::windows::{keys, short};
use crate::server::fence::tests::{NEXT, dmabuf};
use crate::server::shm::ARGB;
use crate::server::{Settings, limits};
use crate::window::{Gpu, GpuFrame, Input, Memory, WindowEvent, WindowOrder};

const SIDE: i32 = 64;
const SIZE: u64 = 64 * 64 * 4;
const LINEAR: u64 = 0;
const IMPLICIT: u64 = 0x00ff_ffff_ffff_ffff;

fn with_gpu() -> Settings {
    let formats = vec![(ARGB, LINEAR), (ARGB, 7), (ARGB, IMPLICIT), (u32::from_le_bytes(*b"NV12"), LINEAR)];
    Settings { gpu: Some(Gpu { node: "/dev/dri/renderD128".into(), device: 0xe280, formats }), ..settings() }
}

struct Plane<'a> {
    file: &'a OwnedFd,
    index: u32,
    offset: u32,
    stride: u32,
    modifier: u32,
}

fn plane(file: &OwnedFd) -> Plane<'_> {
    Plane { file, index: 0, offset: 0, stride: SIDE as u32 * 4, modifier: 0 }
}

fn buffer(peer: &mut Peer, dmabufs: u32, planes: &[Plane], size: (i32, i32), format: u32) -> u32 {
    let params = peer.make(dmabufs, zwp_linux_dmabuf_v1::REQ_CREATE_PARAMS_OPCODE, &[]);
    for plane in planes {
        let Plane { file, index, offset, stride, modifier } = *plane;
        let args = [F(file.as_fd()), U(index), U(offset), U(stride), U(0), U(modifier)];
        peer.send(params, zwp_linux_buffer_params_v1::REQ_ADD_OPCODE, &args);
    }
    let args = [I(size.0), I(size.1), U(format), U(0)];
    let buffer = peer.make(params, zwp_linux_buffer_params_v1::REQ_CREATE_IMMED_OPCODE, &args);
    peer.send(params, zwp_linux_buffer_params_v1::REQ_DESTROY_OPCODE, &[]);
    buffer
}

/// The GPU's work on the next buffer that is committed, which ends when this is dropped.
fn work() -> OwnedFd {
    let (fence, work) = pipe_with(PipeFlags::CLOEXEC).unwrap();
    NEXT.with_borrow_mut(|next| next.push_back(fence));
    work
}

fn frames(peer: &mut Peer) -> Vec<std::sync::Arc<GpuFrame>> {
    let frame = |event| match event {
        WindowEvent::Content { content, .. } => match content.frame?.memory {
            Memory::Gpu(frame) => Some(frame),
            Memory::Pixels { .. } => None,
        },
        _ => None,
    };
    peer.windows().into_iter().filter_map(frame).collect()
}

#[test]
fn a_worker_hears_of_formats_the_shell_can_show_and_without_a_gpu_of_none() {
    let peer = Peer::new(settings());
    assert!(!peer.heard.iter().any(|heard| heard.object == peer.registry && heard.text(1).contains("dmabuf")));

    let mut peer = Peer::new(with_gpu());
    let dmabufs = peer.bind("zwp_linux_dmabuf_v1", 4);
    let feedback = peer.make(dmabufs, zwp_linux_dmabuf_v1::REQ_GET_DEFAULT_FEEDBACK_OPCODE, &[]);
    peer.sync();
    let table = peer.take(feedback, zwp_linux_dmabuf_feedback_v1::EVT_FORMAT_TABLE_OPCODE)[0].word(0);
    assert_eq!(table, 32, "neither what isn't one plane of pixels nor what has no known layout");
    let mut entries = [0; 32];
    rustix::io::pread(&peer.files[0], &mut entries, 0).unwrap();
    assert_eq!((&entries[..4], entries[24]), (b"AR24".as_slice(), 7));
    assert!(rustix::io::pwrite(&peer.files[0], &[1], 0).is_err(), "a worker can change it");
}

#[test]
fn a_buffer_that_is_not_what_the_worker_says_is_refused() {
    let Some(file) = dmabuf(SIZE) else { return };
    let (null, disk) = (std::fs::File::open("/dev/null").unwrap().into(), memory(SIZE as usize, 0));
    let whole = (SIDE, SIDE);
    let second = |plane| Plane { index: 1, ..plane };
    let cases: [(&str, Vec<Plane>, (i32, i32), u32); 12] = [
        ("format or flags", vec![plane(&file)], whole, u32::from_le_bytes(*b"NV12")),
        ("does not fit", vec![plane(&file)], (SIDE, SIDE + 1), ARGB),
        ("does not fit", vec![Plane { offset: 4, ..plane(&file) }], whole, ARGB),
        ("does not fit", vec![Plane { stride: SIDE as u32 * 4 - 1, ..plane(&file) }], whole, ARGB),
        ("does not fit", vec![Plane { stride: u32::MAX, offset: u32::MAX, ..plane(&file) }], whole, ARGB),
        ("does not fit", vec![plane(&null)], whole, ARGB),
        ("does not fit", vec![plane(&disk)], whole, ARGB),
        ("does not fit", vec![plane(&file), second(Plane { offset: SIZE as u32, ..plane(&file) })], whole, ARGB),
        ("does not fit", vec![plane(&file), second(plane(&null))], whole, ARGB),
        ("size out of range", vec![plane(&file)], (limits::BUFFER_AXIS + 1, 1), ARGB),
        ("a plane is missing", vec![second(plane(&file))], whole, ARGB),
        ("differ in modifier", vec![plane(&file), second(Plane { modifier: 7, ..plane(&file) })], whole, ARGB),
    ];
    for (why, planes, size, format) in cases {
        let mut peer = Peer::new(with_gpu());
        let dmabufs = peer.bind("zwp_linux_dmabuf_v1", 4);
        buffer(&mut peer, dmabufs, &planes, size, format);
        peer.assert_over(why);
    }

    let mut peer = Peer::new(with_gpu());
    let dmabufs = peer.bind("zwp_linux_dmabuf_v1", 4);
    buffer(&mut peer, dmabufs, &[plane(&file), second(plane(&file))], whole, ARGB);
    peer.sync();
    assert_eq!(peer.over, None, "what a driver compresses has a second plane");
    for _ in 0..=limits::BUFFER_FILES {
        buffer(&mut peer, dmabufs, &[plane(&file)], whole, ARGB);
        peer.sync();
    }
    assert_eq!(peer.over.as_deref(), Some("too many buffers"));
}

#[test]
fn a_picture_is_shown_once_it_is_drawn_and_the_buffer_returned_once_nobody_has_it() {
    let Some(file) = dmabuf(SIZE) else { return };
    let (mut peer, shell) = Peer::with_shell(with_gpu());
    let dmabufs = peer.bind("zwp_linux_dmabuf_v1", 4);
    let window = peer.window(&shell, "gpu");
    let buffers: Vec<_> = (0..6).map(|_| buffer(&mut peer, dmabufs, &[plane(&file)], (SIDE, SIDE), ARGB)).collect();
    peer.sync();
    peer.windows();
    let commit = |peer: &mut Peer, buffer| {
        peer.attach(window.surface, buffer);
        peer.commit(window.surface);
        peer.sync();
        assert_eq!(peer.over, None);
    };
    let released = |peer: &mut Peer| -> Vec<usize> {
        // The first can be over before the server has heard of what ended meanwhile.
        peer.sync();
        peer.sync();
        let mut is = |buffer: &u32| !peer.take(*buffer, wl_buffer::EVT_RELEASE_OPCODE).is_empty();
        buffers.iter().enumerate().filter(|(_, buffer)| is(buffer)).map(|(at, _)| at).collect::<Vec<_>>()
    };

    let first = work();
    commit(&mut peer, buffers[0]);
    assert!(peer.windows().is_empty(), "shown while the GPU draws it");
    drop(first);
    peer.until(|peer| !peer.events.is_empty());
    let shown = frames(&mut peer);
    assert_eq!(shown.len(), 1);

    // The second is never done. The third is, and later ones wait.
    let works: Vec<_> = (1..4).map(|at| (work(), commit(&mut peer, buffers[at])).0).collect();
    assert_eq!(released(&mut peer), [0; 0]);
    let [second, third, fourth] = works.try_into().unwrap();
    drop(third);
    peer.until(|peer| !peer.events.is_empty());
    let next = frames(&mut peer);
    assert_eq!(next.len(), 1);
    assert_eq!(released(&mut peer), [1], "only what nobody shows");
    std::thread::spawn(move || drop(shown)).join().unwrap();
    assert_eq!(released(&mut peer), [0]);

    // With too many of them those in between go back.
    let more: Vec<_> = [0, 1, 4, 5].map(|at| (work(), commit(&mut peer, buffers[at])).0).into();
    assert_eq!(released(&mut peer), [1, 4]);

    // Taken away while the GPU still draws: what it draws comes too late.
    commit(&mut peer, 0);
    let events = peer.windows();
    assert!(matches!(events.last(), Some(WindowEvent::Mapped { mapped: false, .. })), "{events:?}");
    drop((second, fourth, more));
    assert_eq!(released(&mut peer), [0, 3, 5]);
    drop(next);
    drop(events);
    assert_eq!(released(&mut peer), [2]);
    assert!(peer.windows().is_empty());
}

#[test]
fn a_popup_goes_with_a_window_that_was_never_drawn() {
    let Some(file) = dmabuf(SIZE) else { return };
    let (mut peer, shell) = Peer::with_shell(with_gpu());
    let dmabufs = peer.bind("zwp_linux_dmabuf_v1", 4);
    let owner = peer.window(&shell, "gpu");
    let picture = buffer(&mut peer, dmabufs, &[plane(&file)], (SIDE, SIDE), ARGB);
    let _never_done = work();
    peer.attach(owner.surface, picture);
    peer.commit(owner.surface);
    let positioner = peer.positioner(&shell, 60, 40);
    let popup = peer.popup(&shell, owner.window, positioner);
    peer.configured(popup);
    peer.draw(&shell, popup.surface, 60, 40);
    peer.attach(owner.surface, 0);
    peer.commit(owner.surface);
    peer.sync();
    assert_eq!(peer.take(popup.role, xdg_popup::EVT_POPUP_DONE_OPCODE).len(), 1);
}

#[test]
fn a_press_is_not_for_what_a_popup_shows_after_it_was_taken_off() {
    let Some(file) = dmabuf(SIZE) else { return };
    let (mut peer, shell) = Peer::with_shell(with_gpu());
    let dmabufs = peer.bind("zwp_linux_dmabuf_v1", 4);
    let seat = peer.bind("wl_seat", 9);
    let pointer = peer.make(seat, wl_seat::REQ_GET_POINTER_OPCODE, &[]);
    let owner = peer.window(&shell, "gpu");
    peer.draw(&shell, owner.surface, 100, 100);
    let (_, surface) = keys(&peer.windows());
    peer.order(WindowOrder::Input { surface, input: Input::PointerEnter(1.0, 1.0) });
    peer.order(WindowOrder::Input { surface, input: Input::Button { button: 0x110, pressed: true, press: 77 } });
    peer.sync();
    let serial = peer.take(pointer, wl_pointer::EVT_BUTTON_OPCODE).pop().unwrap().word(0);
    let positioner = peer.positioner(&shell, 60, 40);
    let popup = peer.popup(&shell, owner.window, positioner);
    peer.send(popup.role, xdg_popup::REQ_GRAB_OPCODE, &[U(seat), U(serial)]);
    peer.configured(popup);
    let picture = buffer(&mut peer, dmabufs, &[plane(&file)], (SIDE, SIDE), ARGB);
    peer.sync();
    let _never_done = work();
    peer.attach(popup.surface, picture);
    peer.commit(popup.surface);
    peer.attach(popup.surface, 0);
    peer.configured(popup);
    peer.draw(&shell, popup.surface, 60, 40);
    assert_eq!(short(&peer.windows()), ["popup", "content 60x40", "mapped true"]);
}

#[test]
fn a_picture_from_memory_after_one_that_was_never_drawn_is_new_all_over() {
    let Some(file) = dmabuf(SIZE) else { return };
    let (mut peer, shell) = Peer::with_shell(with_gpu());
    let dmabufs = peer.bind("zwp_linux_dmabuf_v1", 4);
    let window = peer.window(&shell, "both");
    peer.draw(&shell, window.surface, SIDE, SIDE);
    let gpu = buffer(&mut peer, dmabufs, &[plane(&file)], (SIDE, SIDE), ARGB);
    peer.sync();
    let _never = work();
    peer.attach(window.surface, gpu);
    peer.commit(window.surface);
    let shared = memory(SIZE as usize, 0x77);
    let shared = peer.buffer(&shell, SIDE, SIDE, &shared);
    peer.attach(window.surface, shared);
    peer.damage(window.surface, 0, 0, 1, 1);
    peer.commit(window.surface);
    peer.sync();
    let Some(WindowEvent::Content { content, .. }) = peer.windows().pop() else { panic!("nothing shown") };
    let Memory::Pixels { bytes, damage } = content.frame.unwrap().memory else { panic!("not the newest") };
    assert!(damage.is_none() && bytes.bytes.iter().all(|byte| *byte == 0x77));
}
