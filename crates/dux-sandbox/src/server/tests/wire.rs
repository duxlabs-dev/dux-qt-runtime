//! What arrives in other ways than a library would send it.

use rune_wayland::__bindings::all::*;

use super::peer::*;
use crate::server::objects;
use crate::socket::tests::{at_once, send_with, slow_file};

const SYNC: u16 = wl_display::REQ_SYNC_OPCODE;

#[test]
fn messages_come_in_any_number_of_pieces() {
    let mut peer = Peer::new(settings());
    let (shm, pixels) = (peer.bind("wl_shm", 1), memory(4096, 1));
    for byte in message(1, SYNC, &[U(peer.next)]) {
        peer.raw(&[byte], &[]);
        peer.step();
    }
    peer.next += 1;
    // Two in one piece, and the file of the second with the first.
    let sync = message(1, SYNC, &[U(peer.next)]);
    let pool = message(shm, wl_shm::REQ_CREATE_POOL_OPCODE, &[U(peer.next + 1), I(4096)]);
    peer.raw(&[sync, pool].concat(), &[std::os::fd::AsFd::as_fd(&pixels)]);
    peer.next += 2;
    peer.sync();
    assert_eq!(peer.over, None);

    // Its file never came.
    peer.send(shm, wl_shm::REQ_CREATE_POOL_OPCODE, &[U(peer.next), I(4096)]);
    peer.assert_over("not the arguments");
}

#[test]
fn files_that_no_request_takes_pile_up_to_a_limit() {
    let mut peer = Peer::new(settings());
    let file = memory(1, 0);
    let file = std::os::fd::AsFd::as_fd(&file);
    for count in [28, 4] {
        peer.raw(&message(1, SYNC, &[U(peer.next)]), &vec![file; count]);
        peer.next += 1;
        peer.sync();
    }
    assert_eq!(peer.over, None);
    peer.raw(&message(1, SYNC, &[U(peer.next)]), &[file]);
    peer.assert_over("too many files");
}

#[test]
fn a_file_that_can_be_slow_to_close_ends_the_worker_and_holds_up_nobody() {
    let mut peer = Peer::new(settings());
    let (_other, file) = slow_file();
    send_with(peer.socket.as_ref().unwrap(), &message(1, SYNC, &[U(peer.next)]), file);
    at_once(|| peer.assert_over("neither memory nor a pipe"));
}

#[test]
fn what_is_no_message_ends_the_worker() {
    // A text of that length, of which only four bytes are there, and no end.
    let text = |length: u32| message(2, 0, &[U(1), U(length), U(u32::from_ne_bytes(*b"wl_s")), U(1), U(4)]);
    let sized = |size: u32| [1, size << 16, 3].iter().flat_map(|word: &u32| word.to_ne_bytes()).collect();
    let cases: [(Vec<u8>, &str); 16] = [
        (sized(4), "no size"),
        (sized(13), "no size"),
        (sized(4100), "no size"),
        (message(1, SYNC, &[]), "not the arguments"),
        (message(1, SYNC, &[U(4), U(0)]), "not the arguments"),
        (message(1, 2, &[U(4)]), "not a request"),
        (message(77, 0, &[]), "isn't there"),
        (message(objects::SERVER, 0, &[]), "isn't there"),
        (message(0, 0, &[]), "isn't there"),
        (text(u32::MAX - 3), "not the arguments"),
        (text(u32::MAX), "not the arguments"),
        (text(4), "not the arguments"),
        (message(2, 0, &[U(1), S("wl_compositor"), U(7), U(4)]), "not a version"),
        (message(2, 0, &[U(1), S("wl_compositor"), U(0), U(4)]), "not a version"),
        (message(2, 0, &[U(1), S("wl_shm"), U(1), U(4)]), "not something that is offered"),
        (message(2, 0, &[U(99), S("wl_output"), U(1), U(4)]), "not something that is offered"),
    ];
    for (bytes, why) in cases {
        let mut peer = Peer::new(settings());
        peer.raw(&bytes, &[]);
        peer.assert_over(why);
        peer.read();
        assert!(peer.heard.iter().any(|heard| heard.object == 1 && heard.opcode == 0), "no error for {why}");
    }
}

#[test]
fn a_number_is_free_again_once_its_object_is_gone_and_not_before() {
    let mut peer = Peer::new(settings());
    let compositor = peer.bind("wl_compositor", 6);
    let create = wl_compositor::REQ_CREATE_REGION_OPCODE;
    let regions: Vec<u32> = (0..50).map(|_| peer.make(compositor, create, &[])).collect();
    peer.sync();
    peer.take(1, wl_display::EVT_DELETE_ID_OPCODE);
    // Given back and taken again in another order, also before the worker heard that it may.
    for round in 0..3 {
        for step in 0..50 {
            peer.send(regions[(step * 7 + round) % 50], wl_region::REQ_DESTROY_OPCODE, &[]);
        }
        for step in 0..50 {
            peer.send(compositor, create, &[U(regions[step * 11 % 50])]);
        }
        peer.sync();
    }
    assert_eq!(peer.over, None);
    let deleted = peer.take(1, wl_display::EVT_DELETE_ID_OPCODE);
    assert_eq!(deleted.iter().filter(|heard| regions.contains(&heard.word(0))).count(), 150);

    let next = peer.next;
    for id in [0, 1, regions[3], next + 1, objects::SERVER, u32::MAX] {
        let mut peer = Peer::new(settings());
        let compositor = peer.bind("wl_compositor", 6);
        while peer.next < next {
            peer.make(compositor, create, &[]);
        }
        peer.send(compositor, create, &[U(id)]);
        peer.assert_over("not a number for a new object");
    }
}

#[test]
fn a_worker_that_floods_gets_short_turns_and_one_that_stops_reading_none() {
    let mut peer = Peer::new(settings());
    let many: Vec<u8> = (0..2000).flat_map(|_| message(1, SYNC, &[U(peer.next)])).collect();
    peer.raw(&many, &[]);
    peer.step();
    peer.read();
    let answers = peer.heard.iter().filter(|heard| heard.object == peer.next).count();
    assert!((1..=128).contains(&answers), "{answers} answers in one turn");

    let mut steps = 0;
    while peer.over.is_none() && steps < 100_000 {
        peer.raw(&many, &[]);
        peer.step();
        steps += 1;
    }
    assert_eq!(peer.over.as_deref(), Some("it doesn't read what it is sent"));
}

#[test]
fn a_held_worker_waits_and_one_that_hangs_up_is_gone_without_an_error() {
    let mut peer = Peer::new(settings());
    // More than it does in one turn, so that the rest waits in the server when it is held.
    let asked = 500;
    let syncs: Vec<u8> = (0..asked).flat_map(|at| message(1, SYNC, &[U(peer.next + at)])).collect();
    peer.next += asked;
    peer.raw(&syncs, &[]);
    let answers = |peer: &Peer| peer.heard.iter().filter(|heard| heard.object != 1).count();
    peer.heard.clear();
    peer.until(|peer| answers(peer) > 0);
    let before = answers(&peer);
    assert!(before < asked as usize);
    peer.server.as_mut().unwrap().hold(true).unwrap();
    // The turn it had asked for.
    peer.step();
    peer.read();
    assert_eq!(answers(&peer), before);
    peer.server.as_mut().unwrap().hold(false).unwrap();
    peer.until(|peer| answers(peer) == asked as usize);

    peer.server.as_mut().unwrap().hold(true).unwrap();
    peer.socket = None;
    peer.until(|_| false);
    assert_eq!(peer.over.as_deref(), Some(""));
}
