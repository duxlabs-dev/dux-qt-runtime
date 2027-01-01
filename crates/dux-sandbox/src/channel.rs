//! What the shell and a worker say to each other, on a socket of their own. Neither trusts the other to keep to the
//! limits: the shell because the worker may be hostile, the worker because it costs nothing.
//!
//! A message is its length in four bytes, the lowest first, a byte that says what it is, and the rest: a JSON object, or
//! for what a program reads and writes the number of its call in eight bytes and the bytes as they are.

use std::collections::VecDeque;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::time::{Duration, Instant};

use rustix::io::{Errno, read, retry_on_intr};
use rustix::net::{SendFlags, send};
use serde_json::{Map, Value};

use crate::reactor::{Interest, Key, Scope, Watched};

pub const MAX_MESSAGE: usize = 4 << 20;
/// What may wait for the other side to take it.
pub const MAX_QUEUED: usize = 16 << 20;
/// What is read in one turn.
const CHUNK: usize = 64 << 10;

const JSON: u8 = 0;
const INPUT: u8 = 1;
const OUTPUT: u8 = 2;
const ERRORS: u8 = 3;

/// Which of a program's files bytes are for or from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Input,
    Output,
    Errors,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Json(Map<String, Value>),
    Bytes { call: u64, stream: Stream, bytes: Vec<u8> },
}

/// Why there is no more to come.
#[derive(Debug)]
pub enum Closed {
    /// The other side hung up.
    Gone,
    /// It broke the rules, in these words.
    Broken(&'static str),
}

/// What the other side may send in a second. Above it the channel is closed.
#[derive(Clone, Copy, Debug)]
pub struct Rate {
    pub bytes: usize,
    pub messages: u32,
}

pub struct Channel {
    file: Watched<OwnedFd>,
    received: Vec<u8>,
    /// Where in `received` the next message begins.
    from: usize,
    queue: VecDeque<u8>,
    rate: Option<Rate>,
    second: Option<Instant>,
    bytes: usize,
    messages: u32,
    reads: bool,
}

impl Channel {
    pub fn new(scope: &Scope, file: OwnedFd, rate: Option<Rate>) -> io::Result<Self> {
        rustix::io::ioctl_fionbio(&file, true)?;
        Ok(Self {
            file: scope.watch(file, Interest::READ)?,
            received: Vec::new(),
            from: 0,
            queue: VecDeque::new(),
            rate,
            second: None,
            bytes: 0,
            messages: 0,
            reads: true,
        })
    }

    pub fn key(&self) -> Key {
        self.file.key()
    }

    /// Bytes the other side has yet to take.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Whether [`Channel::take`] may have a message without reading. Ask the reactor for another turn then.
    pub fn has_more(&self) -> bool {
        matches!(head(&self.received[self.from..]), Ok(Some(length)) if self.received.len() - self.from >= 4 + length)
    }

    /// Leaves what the other side sends where it is, so that it has to wait.
    pub fn hold(&mut self, hold: bool) -> io::Result<()> {
        self.reads = !hold;
        self.interest()
    }

    fn interest(&mut self) -> io::Result<()> {
        let interest = Interest { read: self.reads, write: !self.queue.is_empty(), end: true };
        self.file.wait_for(interest)
    }

    /// The next message with the bytes it was sent as, if all of it is here. Reads once at most.
    pub fn take(&mut self) -> Result<Option<(Message, usize)>, Closed> {
        if !self.has_more() {
            self.receive()?;
        }
        let rest = &self.received[self.from..];
        let Some(length) = head(rest)? else { return Ok(None) };
        let Some(body) = rest.get(4..4 + length) else { return Ok(None) };
        let message = parse(body).ok_or(Closed::Broken("a message that is none"))?;
        self.from += 4 + length;
        if self.from == self.received.len() {
            self.received.clear();
            self.from = 0;
            // One large message isn't a reason to keep the room for ever.
            self.received.shrink_to(CHUNK);
        }
        self.messages += 1;
        if self.rate.is_some_and(|rate| self.messages > rate.messages) {
            return Err(Closed::Broken("too many messages"));
        }
        Ok(Some((message, 4 + length)))
    }

    fn receive(&mut self) -> Result<(), Closed> {
        if !self.reads {
            return Ok(());
        }
        self.received.drain(..self.from);
        self.from = 0;
        let before = self.received.len();
        self.received.resize(before + CHUNK, 0);
        let count = retry_on_intr(|| read(&*self.file, &mut self.received[before..]));
        self.received.truncate(before + count.unwrap_or(0));
        let count = match count {
            Ok(0) => return Err(Closed::Gone),
            Ok(count) => count,
            Err(Errno::AGAIN) => return Ok(()),
            Err(_) => return Err(Closed::Gone),
        };
        let now = Instant::now();
        if self.second.is_none_or(|second| now - second >= Duration::from_secs(1)) {
            (self.second, self.bytes, self.messages) = (Some(now), 0, 0);
        }
        self.bytes += count;
        if self.rate.is_some_and(|rate| self.bytes > rate.bytes) {
            return Err(Closed::Broken("too much at once"));
        }
        Ok(())
    }

    /// Sends what it can at once and the rest when the other side takes it. An error if too much waits already.
    pub fn send(&mut self, message: &Message) -> Result<(), Closed> {
        let bytes = encode(message).ok_or(Closed::Broken("a message that is too long"))?;
        self.queue.extend(bytes);
        self.flush()?;
        if self.queue.len() > MAX_QUEUED {
            return Err(Closed::Broken("it doesn't take what is sent to it"));
        }
        Ok(())
    }

    /// For when the file can be written. True once nothing is left.
    pub fn flush(&mut self) -> Result<bool, Closed> {
        while !self.queue.is_empty() {
            match retry_on_intr(|| send(&*self.file, self.queue.as_slices().0, SendFlags::NOSIGNAL)) {
                Ok(count) => drop(self.queue.drain(..count)),
                Err(Errno::AGAIN) => break,
                Err(_) => return Err(Closed::Gone),
            }
        }
        if self.queue.is_empty() {
            self.queue.shrink_to(CHUNK);
        }
        self.interest().map_err(|_| Closed::Gone)?;
        Ok(self.queue.is_empty())
    }
}

/// The length of the message that begins here.
fn head(bytes: &[u8]) -> Result<Option<usize>, Closed> {
    let Some(length) = bytes.first_chunk() else { return Ok(None) };
    match u32::from_le_bytes(*length) as usize {
        length @ 1..=MAX_MESSAGE => Ok(Some(length)),
        _ => Err(Closed::Broken("a message with no length it can have")),
    }
}

fn parse(body: &[u8]) -> Option<Message> {
    let (kind, rest) = body.split_first()?;
    if *kind == JSON {
        return serde_json::from_slice(rest).ok().map(Message::Json);
    }
    let stream = match *kind {
        INPUT => Stream::Input,
        OUTPUT => Stream::Output,
        ERRORS => Stream::Errors,
        _ => return None,
    };
    let (call, bytes) = rest.split_first_chunk()?;
    Some(Message::Bytes { call: u64::from_le_bytes(*call), stream, bytes: bytes.to_vec() })
}

fn encode(message: &Message) -> Option<Vec<u8>> {
    let mut all = vec![0; 4];
    match message {
        Message::Json(object) => {
            all.push(JSON);
            serde_json::to_writer(&mut all, object).ok()?;
        }
        Message::Bytes { call, stream, bytes } => {
            all.push(match stream {
                Stream::Input => INPUT,
                Stream::Output => OUTPUT,
                Stream::Errors => ERRORS,
            });
            all.extend(call.to_le_bytes());
            all.extend(bytes);
        }
    }
    let length = all.len() - 4;
    all[..4].copy_from_slice(&u32::try_from(length).ok().filter(|_| length <= MAX_MESSAGE)?.to_le_bytes());
    Some(all)
}

/// For a worker that has no reactor yet. Waits for the whole message.
pub fn read_blocking(file: impl AsFd) -> Option<Message> {
    let mut length = [0; 4];
    read_all(&file, &mut length)?;
    let mut body = vec![0; head(&length).ok()??];
    read_all(&file, &mut body)?;
    parse(&body)
}

fn read_all(file: impl AsFd, mut bytes: &mut [u8]) -> Option<()> {
    while !bytes.is_empty() {
        let count = retry_on_intr(|| read(&file, &mut *bytes)).ok().filter(|count| *count > 0)?;
        bytes = &mut bytes[count..];
    }
    Some(())
}

pub fn write_blocking(file: impl AsFd, message: &Message) -> Option<()> {
    let all = encode(message)?;
    let mut bytes = all.as_slice();
    while !bytes.is_empty() {
        bytes = &bytes[retry_on_intr(|| send(&file, bytes, SendFlags::NOSIGNAL)).ok()?..];
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};

    use super::*;
    use crate::reactor::{Owner, Reactor};

    fn pair(rate: Option<Rate>) -> (Reactor, Channel, OwnedFd) {
        let reactor = Reactor::new().unwrap();
        let (ours, theirs) = socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None).unwrap();
        let channel = Channel::new(&reactor.scope(Owner { worker: 1, part: 0 }), ours, rate).unwrap();
        (reactor, channel, theirs)
    }

    fn message(name: &str) -> Message {
        Message::Json(Map::from_iter([("name".into(), name.into())]))
    }

    #[test]
    fn messages_arrive_whole_however_they_are_cut() {
        let (_reactor, mut channel, peer) = pair(None);
        let bytes = Message::Bytes { call: 9, stream: Stream::Errors, bytes: vec![0, 255, 10] };
        let all = [encode(&message("one")).unwrap(), encode(&bytes).unwrap()].concat();
        let mut got = Vec::new();
        for byte in all {
            rustix::io::write(&peer, &[byte]).unwrap();
            got.extend(channel.take().unwrap().map(|(message, _)| message));
        }
        assert_eq!(got, [message("one"), bytes]);
    }

    #[test]
    fn a_length_no_message_has_closes_the_channel() {
        for length in [0, MAX_MESSAGE as u32 + 1, u32::MAX] {
            let (_reactor, mut channel, peer) = pair(None);
            rustix::io::write(&peer, &length.to_le_bytes()).unwrap();
            assert!(matches!(channel.take(), Err(Closed::Broken(_))), "{length}");
        }
    }

    #[test]
    fn a_worker_that_sends_too_many_messages_is_cut_off() {
        let (_reactor, mut channel, peer) = pair(Some(Rate { bytes: 1 << 20, messages: 20 }));
        for _ in 0..40 {
            write_blocking(&peer, &message("again")).unwrap();
        }
        let taken = (0..40).take_while(|_| matches!(channel.take(), Ok(Some(_)))).count();
        assert_eq!(taken, 20);
    }

    #[test]
    fn a_worker_that_takes_nothing_does_not_fill_the_shell() {
        let (_reactor, mut channel, _peer) = pair(None);
        let large = message(&"x".repeat(1 << 20));
        let sent = (0..100).take_while(|_| channel.send(&large).is_ok()).count();
        assert!((15..20).contains(&sent), "{sent}");
    }
}
