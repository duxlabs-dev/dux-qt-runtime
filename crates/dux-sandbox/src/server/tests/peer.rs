//! The worker's end, and the host around the server.

use std::io::{IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::time::{Duration, Instant};

use rune_wayland::__bindings::all::*;
use rustix::fs::{MemfdFlags, ftruncate, memfd_create};
use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage,
    SendFlags, SocketFlags, SocketType, recvmsg, sendmsg, socketpair,
};

use crate::reactor::{Happened, Owner, Reactor, Timer};
use crate::server::{Disconnected, Server, ServerEvent, Settings};
use crate::window::{WindowEvent, WindowOrder};

pub enum A<'a> {
    I(i32),
    U(u32),
    S(&'a str),
    F(BorrowedFd<'a>),
}
pub use A::*;

/// An event the worker was sent.
#[derive(Clone, Debug)]
pub struct Heard {
    pub object: u32,
    pub opcode: u16,
    pub body: Vec<u8>,
}

impl Heard {
    pub fn word(&self, at: usize) -> u32 {
        u32::from_ne_bytes(self.body[at * 4..at * 4 + 4].try_into().unwrap())
    }

    /// The text whose length is at this word.
    pub fn text(&self, at: usize) -> String {
        let length = self.word(at) as usize;
        String::from_utf8(self.body[at * 4 + 4..at * 4 + 3 + length].to_vec()).unwrap()
    }
}

pub struct Peer {
    pub socket: Option<OwnedFd>,
    pub reactor: Reactor,
    pub server: Option<Server>,
    /// What the host was told and nothing has looked at yet.
    pub events: Vec<ServerEvent>,
    pub heard: Vec<Heard>,
    pub files: Vec<OwnedFd>,
    bytes: Vec<u8>,
    /// Why it was disconnected.
    pub over: Option<String>,
    /// The next number for an object.
    pub next: u32,
    pub registry: u32,
    watchdog: Timer,
}

pub fn settings() -> Settings {
    Settings { gpu: None, layer_surfaces: false, screens: vec![], keyboard: None, scale: 1.0, windows_hidden: false }
}

pub fn message(object: u32, opcode: u16, args: &[A]) -> Vec<u8> {
    let mut words = vec![object, 0];
    for arg in args {
        match arg {
            I(value) => words.push(*value as u32),
            U(value) => words.push(*value),
            S(text) => {
                words.push(text.len() as u32 + 1);
                let mut bytes = text.as_bytes().to_vec();
                bytes.resize(text.len() / 4 * 4 + 4, 0);
                words.extend(bytes.as_chunks().0.iter().map(|word| u32::from_ne_bytes(*word)));
            }
            F(_) => {}
        }
    }
    words[1] = ((words.len() * 4) as u32) << 16 | u32::from(opcode);
    words.iter().flat_map(|word| word.to_ne_bytes()).collect()
}

/// Memory to share, all of it `fill`.
pub fn memory(size: usize, fill: u8) -> OwnedFd {
    let file = memfd_create("test", MemfdFlags::CLOEXEC).unwrap();
    ftruncate(&file, size as u64).unwrap();
    assert_eq!(rustix::io::pwrite(&file, &vec![fill; size], 0).unwrap(), size);
    file
}

impl Peer {
    pub fn new(settings: Settings) -> Self {
        let reactor = Reactor::new().unwrap();
        let (ours, theirs) = socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None).unwrap();
        let mut watchdog = reactor.scope(Owner { worker: 0, part: 0 }).timer();
        watchdog.set(Some(Instant::now() + Duration::from_secs(20)));
        let server = Server::new(reactor.scope(Owner { worker: 1, part: 0 }), ours, settings).unwrap();
        let mut peer = Self {
            socket: Some(theirs),
            reactor,
            server: Some(server),
            events: vec![],
            heard: vec![],
            files: vec![],
            bytes: vec![],
            over: None,
            next: 2,
            registry: 0,
            watchdog,
        };
        peer.registry = peer.make(1, wl_display::REQ_GET_REGISTRY_OPCODE, &[]);
        peer.sync();
        peer
    }

    pub fn raw(&self, bytes: &[u8], files: &[BorrowedFd]) {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(28))];
        let mut ancillary = SendAncillaryBuffer::new(&mut space);
        if !files.is_empty() {
            assert!(ancillary.push(SendAncillaryMessage::ScmRights(files)));
        }
        let socket = self.socket.as_ref().unwrap();
        // The server may have hung up already.
        let _ = sendmsg(socket, &[IoSlice::new(bytes)], &mut ancillary, SendFlags::NOSIGNAL | SendFlags::DONTWAIT);
    }

    pub fn send(&self, object: u32, opcode: u16, args: &[A]) {
        let files = args.iter().filter_map(|arg| if let F(file) = arg { Some(*file) } else { None });
        self.raw(&message(object, opcode, args), &files.collect::<Vec<_>>());
    }

    /// A request whose first argument is a new object.
    pub fn make(&mut self, object: u32, opcode: u16, args: &[A]) -> u32 {
        let id = self.next;
        self.next += 1;
        let copies = args.iter().map(|arg| match arg {
            I(value) => I(*value),
            U(value) => U(*value),
            S(text) => S(text),
            F(file) => F(*file),
        });
        self.send(object, opcode, &[U(id)].into_iter().chain(copies).collect::<Vec<_>>());
        id
    }

    pub fn bind(&mut self, interface: &str, version: u32) -> u32 {
        let global = self.heard.iter().find(|heard| heard.object == self.registry && heard.text(1) == interface);
        let name = global.unwrap_or_else(|| panic!("no {interface}")).word(0);
        let id = self.next;
        self.next += 1;
        self.send(self.registry, wl_registry::REQ_BIND_OPCODE, &[U(name), S(interface), U(version), U(id)]);
        id
    }

    /// Lets one thing happen in the host.
    pub fn step(&mut self) {
        let Happened { key, what, .. } = self.reactor.wait().unwrap();
        assert_ne!(key, self.watchdog.key(), "nothing happens any more; heard {:?}", self.heard.last());
        let Some(server) = &mut self.server else { return };
        let done = server.happened(key, what, &mut self.events);
        self.check(done);
    }

    fn check(&mut self, done: Result<(), Disconnected>) {
        if let Err(Disconnected(why)) = done {
            self.over = Some(why);
            self.server = None;
        }
    }

    pub fn order(&mut self, order: WindowOrder) {
        let mut events = vec![];
        let done = self.server.as_mut().unwrap().order(order, &mut events);
        self.events.append(&mut events);
        self.check(done);
    }

    pub fn presented(&mut self, surface: crate::window::Key, commit: u64) {
        let done = self.server.as_mut().unwrap().presented(surface, commit);
        self.check(done);
    }

    /// Until the host has done all that was asked for so far, or disconnected the worker.
    pub fn sync(&mut self) {
        let callback = self.make(1, wl_display::REQ_SYNC_OPCODE, &[]);
        self.until(|peer| peer.heard.iter().any(|heard| heard.object == callback));
        self.heard.retain(|heard| heard.object != callback);
    }

    pub fn until(&mut self, done: impl Fn(&Self) -> bool) {
        loop {
            self.read();
            if self.over.is_some() || done(self) {
                return;
            }
            self.step();
        }
    }

    pub fn read(&mut self) {
        let Some(socket) = &self.socket else { return };
        loop {
            let mut bytes = [0; 65536];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(28))];
            let mut ancillary = RecvAncillaryBuffer::new(&mut space);
            let flags = RecvFlags::DONTWAIT | RecvFlags::CMSG_CLOEXEC;
            let Ok(got) = recvmsg(socket.as_fd(), &mut [IoSliceMut::new(&mut bytes)], &mut ancillary, flags) else {
                break;
            };
            for message in ancillary.drain() {
                if let RecvAncillaryMessage::ScmRights(files) = message {
                    self.files.extend(files);
                }
            }
            if got.bytes == 0 {
                break;
            }
            self.bytes.extend(&bytes[..got.bytes]);
        }
        while let Some((head, _)) = self.bytes.split_first_chunk::<8>() {
            let word = u32::from_ne_bytes(head[4..].try_into().unwrap());
            let size = (word >> 16) as usize;
            if self.bytes.len() < size {
                break;
            }
            let whole: Vec<u8> = self.bytes.drain(..size).collect();
            let object = u32::from_ne_bytes(whole[..4].try_into().unwrap());
            self.heard.push(Heard { object, opcode: word as u16, body: whole[8..].to_vec() });
        }
    }

    /// The events of this kind an object was sent since this was last asked.
    pub fn take(&mut self, object: u32, opcode: u16) -> Vec<Heard> {
        self.heard.extract_if(.., |heard| heard.object == object && heard.opcode == opcode).collect()
    }

    pub fn windows(&mut self) -> Vec<WindowEvent> {
        let events = self.events.drain(..);
        events.filter_map(|event| if let ServerEvent::Window(event) = event { Some(event) } else { None }).collect()
    }

    /// That it was disconnected for this.
    #[track_caller]
    pub fn assert_over(&mut self, why: &str) {
        self.sync();
        let over = self.over.as_deref().unwrap_or("still there");
        assert!(over.contains(why), "{over}");
    }
}
