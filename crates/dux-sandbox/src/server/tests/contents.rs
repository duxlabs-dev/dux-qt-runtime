//! What a worker draws, and what that may cost the shell.

use std::os::fd::AsFd;

use rune_wayland::__bindings::all::*;

use super::peer::*;
use super::windows::keys;
use crate::server::limits;
use crate::window::{Area, Content, Input, Memory, WindowEvent, WindowOrder};

fn contents(events: Vec<WindowEvent>) -> Vec<Content> {
    let content = |event| if let WindowEvent::Content { content, .. } = event { Some(content) } else { None };
    events.into_iter().filter_map(content).collect()
}

fn pixels(content: &Content) -> (&[u8], Option<&[Area]>) {
    match &content.frame.as_ref().unwrap().memory {
        Memory::Pixels { bytes, damage } => (&bytes.bytes, damage.as_deref()),
        Memory::Gpu(_) => panic!("not pixels"),
    }
}

#[test]
fn a_picture_changes_where_the_worker_says_and_a_frame_the_shell_holds_never() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let window = peer.window(&shell, "one");
    let file = memory(64 * 64 * 4, 1);
    let buffer = peer.buffer(&shell, 64, 64, &file);
    peer.attach(window.surface, buffer);
    peer.commit(window.surface);
    peer.sync();
    assert_eq!(peer.take(buffer, wl_buffer::EVT_RELEASE_OPCODE).len(), 1);
    let first = contents(peer.windows()).pop().unwrap();
    assert_eq!(first.size, (64, 64));
    assert!(first.wants_presented);
    assert_eq!(pixels(&first).1, None);

    let mut drawn = vec![1; 64 * 64 * 4];
    let mut shown = vec![(first, drawn.clone())];
    for round in 2..8u8 {
        for row in 3..5 {
            let at = (row * 64 + usize::from(round)) * 4;
            drawn[at..at + 8].fill(round);
        }
        rustix::io::pwrite(&file, &drawn, 0).unwrap();
        peer.attach(window.surface, buffer);
        peer.damage(window.surface, i32::from(round), 3, 2, 2);
        peer.commit(window.surface);
        peer.sync();
        let content = contents(peer.windows()).pop().unwrap();
        let area = Area { x: round.into(), y: 3, width: 2, height: 2 };
        assert_eq!(pixels(&content).1, Some([area].as_slice()));
        shown.push((content, drawn.clone()));
        // The shell holds two at a time.
        if shown.len() > 2 {
            shown.remove(0);
        }
        assert!(shown.iter().all(|(content, drawn)| pixels(content).0 == drawn), "round {round}");
    }
    let held = peer.server.as_ref().unwrap().memory.count();
    assert!(held <= 3 * 64 * 64 * 4, "{held} bytes for two frames");
    drop(shown);
    peer.until(|peer| peer.server.as_ref().unwrap().memory.count() <= 64 * 64 * 4);
}

#[test]
fn frames_are_answered_once_they_were_shown() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let window = peer.window(&shell, "one");
    peer.windows();
    let mut frames = vec![];
    for _ in 0..3 {
        frames.push(peer.make(window.surface, wl_surface::REQ_FRAME_OPCODE, &[]));
        peer.draw(&shell, window.surface, 8, 8);
    }
    let commits: Vec<_> = contents(peer.windows()).iter().map(|content| content.commit).collect();
    let surface = *peer.server.as_ref().unwrap().surfaces.keys().next().unwrap();
    let done = |peer: &mut Peer| {
        peer.sync();
        frames.iter().filter(|frame| !peer.take(**frame, wl_callback::EVT_DONE_OPCODE).is_empty()).count()
    };
    assert_eq!(done(&mut peer), 0);
    peer.presented(surface, commits[1]);
    assert_eq!(done(&mut peer), 2);
    peer.presented(surface, commits[2]);
    assert_eq!(done(&mut peer), 1);
}

#[test]
fn a_surface_that_nobody_sees_can_be_drawn_for_as_long_as_it_likes() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let window = peer.window(&shell, "hidden");
    let mut frames = vec![];
    for at in 0..limits::FRAME_CALLBACKS as i32 * 2 {
        frames.push(peer.make(window.surface, wl_surface::REQ_FRAME_OPCODE, &[]));
        peer.draw(&shell, window.surface, 8 + at, 8);
    }
    peer.sync();
    assert_eq!(peer.over, None);
    let (old, new) = frames.split_at(limits::FRAME_CALLBACKS);
    let mut done = |frame: &u32| !peer.take(*frame, wl_callback::EVT_DONE_OPCODE).is_empty();
    assert!(old.iter().all(&mut done));
    assert!(!new.iter().any(&mut done), "they wait for it to show");
}

#[test]
fn a_large_round_window_takes_input_where_it_is_round() {
    let (mut peer, shell) = Peer::with_shell(settings());
    let window = peer.window(&shell, "round");
    let region = peer.make(shell.compositor, wl_compositor::REQ_CREATE_REGION_OPCODE, &[]);
    let radius = 540;
    for y in 0..radius * 2 {
        let from_middle = f64::from(y - radius) + 0.5;
        let half = (f64::from(radius).powi(2) - from_middle.powi(2)).sqrt().round() as i32;
        peer.send(region, wl_region::REQ_ADD_OPCODE, &[I(radius - half), I(y), I(half * 2), I(1)]);
        if y % 100 == 0 {
            peer.sync();
        }
    }
    peer.send(window.surface, wl_surface::REQ_SET_INPUT_REGION_OPCODE, &[U(region)]);
    peer.draw(&shell, window.surface, 8, 8);
    assert_eq!(peer.over, None);
    let input = contents(peer.windows()).last().unwrap().input.clone().unwrap();
    let rows: i32 = input.iter().map(|area| area.height).sum();
    assert_eq!(rows, radius * 2);
    assert!(input.len() > 256, "{}", input.len());
}

#[test]
fn a_buffer_outside_of_its_memory_is_refused() {
    use wl_shm::Error;
    let cases = [
        (4, 32, 32, 128, 0, u32::from(Error::InvalidStride)),
        (0, 32, 32, 127, 0, u32::from(Error::InvalidStride)),
        (-4, 32, 32, 128, 0, u32::from(Error::InvalidStride)),
        (0, i32::MAX, i32::MAX, i32::MAX, 0, u32::from(Error::InvalidStride)),
        (0, 0, 1, 4, 0, u32::from(Error::InvalidStride)),
        (0, 32, 32, 128, 7, u32::from(Error::InvalidFormat)),
    ];
    for (offset, width, height, stride, format, code) in cases {
        let (mut peer, shell) = Peer::with_shell(settings());
        let pool = peer.pool(&shell, 4096, &memory(4096, 0));
        let args = [I(offset), I(width), I(height), I(stride), U(format)];
        peer.make(pool, wl_shm_pool::REQ_CREATE_BUFFER_OPCODE, &args);
        peer.assert_over("wl_shm_pool");
        let error = peer.take(1, wl_display::EVT_ERROR_OPCODE).pop().unwrap();
        assert_eq!((error.word(0), error.word(1)), (pool, code));
    }

    // Reading from it could make the shell wait.
    let (mut peer, shell) = Peer::with_shell(settings());
    let zero = std::fs::File::open("/dev/zero").unwrap();
    peer.make(shell.shm, wl_shm::REQ_CREATE_POOL_OPCODE, &[F(zero.as_fd()), I(4096)]);
    peer.assert_over("not a pool the shell can read");

    // The file is shorter than the worker said.
    let (mut peer, shell) = Peer::with_shell(settings());
    let window = peer.window(&shell, "short");
    let buffer = peer.buffer(&shell, 64, 64, &memory(4096, 0));
    peer.attach(window.surface, buffer);
    peer.commit(window.surface);
    peer.assert_over("not all there");
}

#[test]
fn a_worker_over_a_limit_is_disconnected() {
    let busy = "committing faster than frames can be shown";
    let cases: [(&str, &dyn Fn(&mut Peer, &Shell)); 12] = [
        ("buffer size out of range", &|peer, shell| {
            let file = memory(4, 0);
            peer.buffer(shell, limits::BUFFER_AXIS + 1, 4, &file);
        }),
        ("surface contents over the memory limit", &|peer, shell| {
            // None of it is ever written, so it costs only the shell something.
            let file = memory(1, 0);
            rustix::fs::ftruncate(&file, 64 << 20).unwrap();
            for at in 0..=limits::SESSION_BYTES / (64 << 20) {
                let window = peer.window(shell, "large");
                let buffer = peer.buffer(shell, 4096, 4096, &file);
                peer.attach(window.surface, buffer);
                peer.commit(window.surface);
                peer.sync();
                if let Some(server) = peer.server.as_mut().filter(|_| at > 0) {
                    // Slow enough that the copying isn't what ends this.
                    server.commits = 0;
                }
            }
        }),
        ("too many surfaces", &|peer, shell| {
            (0..=limits::SURFACES).for_each(|_| _ = peer.surface(shell));
        }),
        ("too many protocol objects", &|peer, _| {
            // Pointers have no limit of their own.
            let seat = peer.bind("wl_seat", 9);
            for _ in 0..limits::OBJECTS / 100 + 1 {
                (0..100).for_each(|_| _ = peer.make(seat, wl_seat::REQ_GET_POINTER_OPCODE, &[]));
                peer.sync();
            }
        }),
        ("not a number for a new object", &|peer, _| {
            // Each is over at once, but never given again.
            for _ in 0..limits::NUMBERS / 100 + 1 {
                (0..100).for_each(|_| _ = peer.make(1, wl_display::REQ_SYNC_OPCODE, &[]));
                peer.sync();
            }
        }),
        ("too many frame callbacks", &|peer, shell| {
            let surface = peer.surface(shell);
            (0..=limits::FRAME_CALLBACKS).for_each(|_| _ = peer.make(surface, wl_surface::REQ_FRAME_OPCODE, &[]));
        }),
        ("region too complex", &|peer, shell| {
            let region = peer.make(shell.compositor, wl_compositor::REQ_CREATE_REGION_OPCODE, &[]);
            for at in 0..=limits::REGION_RECTS as i32 {
                peer.send(region, wl_region::REQ_ADD_OPCODE, &[I(at * 2), I(at * 2), I(1), I(1)]);
                if at % 100 == 0 {
                    peer.sync();
                }
            }
        }),
        ("too many buffers", &|peer, shell| {
            let file = memory(256, 0);
            for _ in 0..=limits::BUFFER_FILES {
                peer.buffer(shell, 8, 8, &file);
                peer.sync();
            }
        }),
        (busy, &|peer, shell| {
            // Few bytes, but each row is read on its own.
            let window = peer.window(shell, "tall");
            let pool = peer.pool(shell, 64 * 8192, &memory(64 * 8192, 0));
            let args = [I(0), I(1), I(8192), I(64), U(0)];
            let buffer = peer.make(pool, wl_shm_pool::REQ_CREATE_BUFFER_OPCODE, &args);
            for _ in 0..100 {
                peer.attach(window.surface, buffer);
                peer.damage(window.surface, 0, 0, 1, 8192);
                peer.commit(window.surface);
                peer.sync();
            }
        }),
        (busy, &|peer, shell| {
            let surface = peer.surface(shell);
            for _ in 0..30 {
                (0..100).for_each(|_| peer.commit(surface));
                peer.sync();
            }
        }),
        (busy, &|peer, shell| {
            let owner = peer.window(shell, "owner");
            peer.draw(shell, owner.surface, 8, 8);
            let positioner = peer.positioner(shell, 8, 8);
            let popup = peer.popup(shell, owner.window, positioner);
            peer.configured(popup);
            peer.draw(shell, popup.surface, 8, 8);
            for _ in 0..30 {
                for token in 0..100 {
                    peer.send(popup.role, xdg_popup::REQ_REPOSITION_OPCODE, &[U(positioner), U(token)]);
                }
                peer.sync();
            }
        }),
        (busy, &|peer, shell| {
            let (seat, cursors) = (peer.bind("wl_seat", 9), peer.bind("wp_cursor_shape_manager_v1", 1));
            let pointer = peer.make(seat, wl_seat::REQ_GET_POINTER_OPCODE, &[]);
            let cursor = peer.make(cursors, wp_cursor_shape_manager_v1::REQ_GET_POINTER_OPCODE, &[U(pointer)]);
            let window = peer.window(shell, "one");
            peer.draw(shell, window.surface, 8, 8);
            let (_, surface) = keys(&peer.windows());
            peer.order(WindowOrder::Input { surface, input: Input::PointerEnter(1.0, 1.0) });
            peer.sync();
            let serial = peer.take(pointer, wl_pointer::EVT_ENTER_OPCODE)[0].word(0);
            for _ in 0..30 {
                for shape in [3, 4].repeat(50) {
                    peer.send(cursor, wp_cursor_shape_device_v1::REQ_SET_SHAPE_OPCODE, &[U(serial), U(shape)]);
                }
                peer.sync();
            }
        }),
    ];
    for (why, attack) in cases {
        let (mut peer, shell) = Peer::with_shell(settings());
        attack(&mut peer, &shell);
        peer.assert_over(why);
    }
}
