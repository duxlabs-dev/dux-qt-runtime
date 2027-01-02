//! Copying and pasting with a worker that doesn't play along.

use std::cell::Cell;
use std::os::fd::{AsFd, OwnedFd};
use std::time::{Duration, Instant};

use rune_wayland::__bindings::all::*;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::{OFlags, fcntl_setfl};
use rustix::io::{Errno, read, write};
use rustix::pipe::{PipeFlags, pipe_with};

use super::peer::*;
use crate::server::ServerEvent;
use crate::window::{Input, WindowOrder};

struct Clicked {
    peer: Peer,
    transfers: u32,
    device: u32,
    surface: crate::window::Key,
    /// Of a button that was pressed.
    serial: u32,
}

/// A worker with a window in which the user has clicked.
fn clicked() -> Clicked {
    let (mut peer, shell) = Peer::with_shell(settings());
    let (seat, transfers) = (peer.bind("wl_seat", 9), peer.bind("wl_data_device_manager", 3));
    let pointer = peer.make(seat, wl_seat::REQ_GET_POINTER_OPCODE, &[]);
    let device = peer.make(transfers, wl_data_device_manager::REQ_GET_DATA_DEVICE_OPCODE, &[U(seat)]);
    let window = peer.window(&shell, "window");
    peer.draw(&shell, window.surface, 8, 8);
    let surface = *peer.server.as_ref().unwrap().surfaces.keys().next().unwrap();
    let button = Input::Button { button: 0x110, pressed: true, press: 1 };
    for input in [Input::PointerEnter(1.0, 1.0), button, Input::KeyboardEnter] {
        peer.order(WindowOrder::Input { surface, input });
    }
    peer.sync();
    let serial = peer.take(pointer, wl_pointer::EVT_BUTTON_OPCODE)[0].word(0);
    Clicked { peer, transfers, device, surface, serial }
}

impl Clicked {
    /// Copies and returns the number of the source.
    fn copy(&mut self, serial: u32) -> u32 {
        let source = self.peer.make(self.transfers, wl_data_device_manager::REQ_CREATE_DATA_SOURCE_OPCODE, &[]);
        for name in ["image/png", "text/plain"] {
            self.peer.send(source, wl_data_source::REQ_OFFER_OPCODE, &[S(name)]);
        }
        self.peer.send(self.device, wl_data_device::REQ_SET_SELECTION_OPCODE, &[U(source), U(serial)]);
        self.peer.sync();
        source
    }

    fn paste(&mut self, text: &str) {
        self.press_to_paste(text);
        self.peer.sync();
    }

    /// Without giving the worker the time to do anything about it.
    fn press_to_paste(&mut self, text: &str) {
        for pressed in [true, false] {
            let pastes = Some(text.into());
            let input = Input::Key { key: 47, pressed, press: 2, pastes };
            self.peer.order(WindowOrder::Input { surface: self.surface, input });
        }
    }

    /// What the worker was told is on the clipboard, each time. 0 for nothing.
    fn offers(&mut self) -> Vec<u32> {
        let told = self.peer.take(self.device, wl_data_device::EVT_SELECTION_OPCODE);
        told.iter().map(|told| told.word(0)).collect()
    }

    /// The text of an offer that fits into a pipe.
    fn text(&mut self, offer: u32) -> String {
        let mut text = [0; 64];
        let count = read(self.receive(offer), &mut text).unwrap();
        String::from_utf8(text[..count].into()).unwrap()
    }

    fn receive(&mut self, offer: u32) -> OwnedFd {
        let (ours, theirs) = pipe_with(PipeFlags::CLOEXEC).unwrap();
        fcntl_setfl(&ours, OFlags::NONBLOCK).unwrap();
        self.peer.send(offer, wl_data_offer::REQ_RECEIVE_OPCODE, &[S("text/plain"), F(theirs.as_fd())]);
        drop(theirs);
        self.peer.sync();
        ours
    }
}

fn has_hung_up(pipe: &OwnedFd) -> bool {
    hangs_up_within(pipe, 0)
}

/// A program that another test starts has the files of all tests for a moment.
fn hangs_up_within(pipe: &OwnedFd, seconds: i64) -> bool {
    let mut files = [PollFd::new(pipe, PollFlags::empty())];
    poll(&mut files, Some(&Timespec { tv_sec: seconds, tv_nsec: 0 })).unwrap() == 1
}

#[test]
fn a_worker_copies_only_when_the_user_did_something_and_only_so_much() {
    let mut clicked = clicked();
    let refused = clicked.copy(clicked.serial + 1000);
    assert_eq!(clicked.peer.take(refused, wl_data_source::EVT_CANCELLED_OPCODE).len(), 1);
    assert_eq!(clicked.peer.files.len(), 0);

    clicked.copy(clicked.serial);
    write(clicked.peer.files.pop().unwrap(), b"copied").unwrap();
    let is_copied = |peer: &Peer| peer.events.iter().any(|event| matches!(event, ServerEvent::Copied(_)));
    clicked.peer.until(is_copied);
    assert!(clicked.peer.events.iter().any(|event| matches!(event, ServerEvent::Copied(text) if text == "copied")));
    clicked.peer.events.clear();

    // Right after another, it is read only once it is time again. This one never ends.
    let since = Instant::now();
    clicked.copy(clicked.serial);
    clicked.peer.until(|peer| !peer.files.is_empty());
    assert!(since.elapsed() > Duration::from_millis(300));
    let pipe = clicked.peer.files.pop().unwrap();
    fcntl_setfl(&pipe, OFlags::NONBLOCK).unwrap();
    clicked.peer.until(|_| write(&pipe, &[b'x'; 4096]) == Err(Errno::PIPE));
    // And this one never begins.
    clicked.copy(clicked.serial);
    clicked.peer.until(|peer| !peer.files.is_empty());
    let pipe = clicked.peer.files.pop().unwrap();
    clicked.peer.until(|_| has_hung_up(&pipe));
    assert!(!is_copied(&clicked.peer));
    assert_eq!(clicked.peer.over, None);
}

#[test]
fn what_the_worker_copied_is_not_pasted_once_the_user_copied_something_else() {
    let mut clicked = clicked();
    clicked.copy(clicked.serial);
    drop(clicked.peer.files.pop());
    let since = Instant::now();
    let source = clicked.copy(clicked.serial);
    // It is asked for the text a moment later, and takes its time.
    clicked.peer.until(|peer| !peer.files.is_empty());
    let pipe = clicked.peer.files.pop().unwrap();
    std::thread::sleep(Duration::from_millis(2100).saturating_sub(since.elapsed()));
    assert!(!has_hung_up(&pipe));
    // That isn't text.
    clicked.paste("");
    assert_eq!(clicked.peer.take(source, wl_data_source::EVT_CANCELLED_OPCODE).len(), 1);
    assert!(hangs_up_within(&pipe, 1));
}

#[test]
fn right_after_a_copy_of_the_worker_only_what_was_copied_since_is_pasted_instead() {
    let mut clicked = clicked();
    let copy = |clicked: &mut Clicked, text: &str| {
        clicked.copy(clicked.serial);
        clicked.peer.until(|peer| !peer.files.is_empty());
        write(clicked.peer.files.pop().unwrap(), text.as_bytes()).unwrap();
        let is_it = |event: &ServerEvent| matches!(event, ServerEvent::Copied(copied) if copied == text);
        clicked.peer.until(|peer| peer.events.iter().any(is_it));
    };
    let changes = |clicked: &mut Clicked| clicked.peer.server.as_mut().unwrap().clipboard_changed().unwrap();
    // The shell hasn't put it there yet, and then it has.
    copy(&mut clicked, "first");
    clicked.paste("before");
    changes(&mut clicked);
    clicked.paste("first");
    // And hasn't yet with the next, which it isn't even given.
    clicked.copy(clicked.serial);
    changes(&mut clicked);
    clicked.paste("first");
    assert!(clicked.offers().is_empty());
    changes(&mut clicked);
    clicked.paste("elsewhere");
    let offer = clicked.offers()[0];
    assert_eq!(clicked.text(offer), "elsewhere");
    // That is before the next copy of the worker.
    copy(&mut clicked, "third");
    clicked.peer.heard.clear();
    clicked.paste("elsewhere");
    assert!(clicked.offers().is_empty());
    // What it copied long ago can be what the user has copied elsewhere now.
    let given = &mut clicked.peer.server.as_mut().unwrap().clipboard.given;
    given.as_mut().unwrap().1 -= Duration::from_secs(60);
    changes(&mut clicked);
    clicked.paste("third");
    let offer = clicked.offers()[0];
    assert_eq!(clicked.text(offer), "third");
}

#[test]
fn what_the_worker_no_longer_copies_is_not_read() {
    let mut clicked = clicked();
    let source = clicked.copy(clicked.serial);
    let pipe = clicked.peer.files.pop().unwrap();
    write(&pipe, b"half of ").unwrap();
    clicked.peer.send(source, wl_data_source::REQ_DESTROY_OPCODE, &[]);
    clicked.peer.sync();
    assert!(hangs_up_within(&pipe, 1));
    drop(pipe);
    clicked.peer.sync();
    assert!(!clicked.peer.events.iter().any(|event| matches!(event, ServerEvent::Copied(_))));
}

#[test]
fn what_is_pasted_can_be_read_for_a_while_and_the_shell_waits_for_no_reader() {
    let mut clicked = clicked();
    let text = "x".repeat(500_000);
    clicked.paste(&text);
    let offer = clicked.peer.take(clicked.device, wl_data_device::EVT_SELECTION_OPCODE)[0].word(0);
    let first = clicked.receive(offer);
    let mut got = 0;
    while !has_hung_up(&first) || got < text.len() {
        match read(&first, &mut [0; 65536]) {
            Ok(count) => got += count,
            Err(_) => clicked.peer.step(),
        }
    }
    assert_eq!(got, text.len());

    // Four that nobody reads, and one too many.
    let pipes: Vec<_> = (0..5).map(|_| clicked.receive(offer)).collect();
    assert!(hangs_up_within(&pipes[4], 1) && !pipes[..4].iter().any(has_hung_up));
    clicked.peer.until(|_| pipes.iter().all(has_hung_up));
    assert_eq!(clicked.peer.take(clicked.device, wl_data_device::EVT_SELECTION_OPCODE)[0].word(0), 0);
    let late = clicked.receive(offer);
    assert!(hangs_up_within(&late, 1));
    assert_eq!(read(&late, &mut [0; 8]).unwrap(), 0);

    // Too long to be pasted, and a file that isn't a pipe.
    clicked.paste(&"x".repeat((1 << 20) + 1));
    assert!(clicked.peer.take(clicked.device, wl_data_device::EVT_SELECTION_OPCODE).is_empty());
    clicked.paste("short");
    let offer = clicked.peer.take(clicked.device, wl_data_device::EVT_SELECTION_OPCODE)[0].word(0);
    let file = memory(4, 7);
    clicked.peer.send(offer, wl_data_offer::REQ_RECEIVE_OPCODE, &[S("text/plain"), F(file.as_fd())]);
    clicked.peer.sync();
    let mut left = [0; 4];
    rustix::io::pread(&file, &mut left, 0).unwrap();
    assert_eq!((left, clicked.peer.over.take()), ([7; 4], None));
}

#[test]
fn a_worker_that_is_behind_gets_each_of_the_pastes_up_to_a_limit() {
    let mut clicked = clicked();
    for text in ["first", "second"] {
        clicked.press_to_paste(text);
    }
    clicked.peer.sync();
    let offers = clicked.offers();
    assert_eq!(offers.len(), 2);
    for (offer, text) in offers.iter().zip(["first", "second"]) {
        assert_eq!(clicked.text(*offer), text);
    }
    for offer in offers {
        clicked.peer.send(offer, wl_data_offer::REQ_DESTROY_OPCODE, &[]);
    }
    clicked.peer.sync();
    assert_eq!(clicked.offers(), [0]);

    // Each of its two devices is offered the same text, which goes with the last of both.
    let (seat, transfers) = (clicked.peer.bind("wl_seat", 9), clicked.transfers);
    let other = clicked.peer.make(transfers, wl_data_device_manager::REQ_GET_DATA_DEVICE_OPCODE, &[U(seat)]);
    clicked.peer.sync();
    clicked.paste("for both");
    let first = clicked.offers()[0];
    let second = clicked.peer.take(other, wl_data_device::EVT_SELECTION_OPCODE)[0].word(0);
    clicked.peer.send(first, wl_data_offer::REQ_DESTROY_OPCODE, &[]);
    assert_eq!(clicked.text(second), "for both");
    clicked.peer.send(second, wl_data_offer::REQ_DESTROY_OPCODE, &[]);
    clicked.peer.send(other, wl_data_device::REQ_RELEASE_OPCODE, &[]);
    clicked.peer.sync();
    assert_eq!(clicked.offers(), [0]);

    for _ in 0..5 {
        clicked.press_to_paste(&"x".repeat(1 << 20));
    }
    clicked.peer.sync();
    let offers = clicked.offers();
    assert_eq!(offers.iter().map(|offer| *offer == 0).collect::<Vec<_>>(), [false, false, false, false, true]);
    // The first is still there, and with it gone there is room again.
    let (pipe, count) = (clicked.receive(offers[0]), Cell::new(0));
    clicked.peer.until(|_| {
        loop {
            match read(&pipe, &mut [0; 65536]) {
                Ok(0) => return true,
                Ok(more) => count.set(count.get() + more),
                Err(_) => return false,
            }
        }
    });
    assert_eq!(count.get(), 1 << 20);
    clicked.peer.send(offers[0], wl_data_offer::REQ_DESTROY_OPCODE, &[]);
    clicked.peer.sync();
    clicked.paste("short");
    let offer = clicked.offers()[0];
    assert_eq!(clicked.text(offer), "short");
    clicked.peer.until(|peer| {
        let device = clicked.device;
        peer.heard.iter().any(|heard| (heard.object, heard.opcode) == (device, wl_data_device::EVT_SELECTION_OPCODE))
    });
    assert_eq!(clicked.offers(), [0]);
    let late = clicked.receive(offer);
    assert!(hangs_up_within(&late, 1));
    assert_eq!(read(&late, &mut [0; 8]).unwrap(), 0);
}
