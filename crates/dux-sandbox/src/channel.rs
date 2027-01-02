//! What the shell and a worker say to each other, on a socket of their own. Neither trusts the other to keep to the
//! limits: the shell because the worker may be hostile, the worker because it costs nothing.
//!
//! A message is its length in four bytes, the lowest first, a byte that says what it is, and the rest: a JSON object, or
//! for what a program reads and writes the number of its call in eight bytes and the bytes as they are.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::time::{Duration, Instant};

use rustix::io::{Errno, FdFlags, fcntl_setfd, read, retry_on_intr};
use rustix::net::{SendFlags, send};
use serde_json::{Map, Value};

use crate::reactor::{Interest, Key, Scope, Watched};
use crate::socket::{Socket, Unread};

pub const MAX_MESSAGE: usize = 4 << 20;
/// What may wait for the other side to take it.
pub const MAX_QUEUED: usize = 16 << 20;
/// What is read in one turn.
const CHUNK: usize = 32 << 10;
/// What is sent in one.
const FLUSH: usize = 256 << 10;
/// Values in one message. Each takes far more memory here than the two bytes it can be sent as.
const MAX_VALUES: usize = 128 << 10;
const VALUE: usize = 64;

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
    /// In all of them.
    pub values: usize,
}

pub struct Channel {
    scope: Scope,
    file: Watched<Socket>,
    received: Vec<u8>,
    /// Where in `received` the next message begins.
    from: usize,
    queue: VecDeque<u8>,
    rate: Option<Rate>,
    second: Option<Instant>,
    bytes: usize,
    messages: u32,
    values: usize,
    reads: bool,
    /// The other side takes nothing any more. What it said before is still to be read.
    is_deaf: bool,
}

impl Channel {
    pub fn new(scope: &Scope, file: OwnedFd, rate: Option<Rate>) -> io::Result<Self> {
        let file = Socket::from(file);
        rustix::io::ioctl_fionbio(&file, true)?;
        fcntl_setfd(&file, FdFlags::CLOEXEC)?;
        Ok(Self {
            scope: scope.clone(),
            file: scope.watch(file, Interest::READ)?,
            received: Vec::new(),
            from: 0,
            queue: VecDeque::new(),
            rate,
            second: None,
            bytes: 0,
            messages: 0,
            values: 0,
            reads: true,
            is_deaf: false,
        })
    }

    pub fn key(&self) -> Key {
        self.file.key()
    }

    /// Bytes the other side has yet to take.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Whether [`Channel::take`] has something to say without reading.
    fn has_more(&self) -> bool {
        let rest = &self.received[self.from..];
        head(rest).map_or(true, |length| length.is_some_and(|length| rest.len() >= 4 + length))
    }

    /// Nothing else would tell of what is here already.
    fn ask_for_turn(&self) {
        if self.reads && self.has_more() {
            self.scope.again(self.file.key());
        }
    }

    /// Leaves what the other side sends where it is, so that it has to wait.
    pub fn hold(&mut self, hold: bool) -> io::Result<()> {
        self.reads = !hold;
        self.ask_for_turn();
        self.interest()
    }

    fn interest(&mut self) -> io::Result<()> {
        // While it is held it can't be looked at, and its end would be told again and again.
        let write = !self.queue.is_empty();
        let interest = Interest { read: self.reads, write, end: self.reads || write };
        self.file.wait_for(interest)
    }

    /// The next message with about the bytes it takes here, if all of it is here and the channel isn't held. Reads once at
    /// most, and asks for another turn if there is more. To be called whenever something happened to its key.
    pub fn take(&mut self) -> Result<Option<(Message, usize)>, Closed> {
        if !self.reads {
            return Ok(None);
        }
        if !self.has_more() {
            self.receive()?;
        }
        let rest = &self.received[self.from..];
        let Some(length) = head(rest)? else { return Ok(None) };
        let Some(body) = rest.get(4..4 + length) else { return Ok(None) };
        self.messages += 1;
        if self.rate.is_some_and(|rate| self.messages > rate.messages) {
            return Err(Closed::Broken("too many messages"));
        }
        let values = if body.first() == Some(&JSON) { values(body) } else { 0 };
        if values > MAX_VALUES {
            return Err(Closed::Broken("a message of too many values"));
        }
        self.values += values;
        if self.rate.is_some_and(|rate| self.values > rate.values) {
            return Err(Closed::Broken("too many values at once"));
        }
        let message = parse(body).ok_or(Closed::Broken("a message that is none"))?;
        self.from += 4 + length;
        let large = self.received.capacity() > 2 * CHUNK && self.received.len() - self.from < CHUNK;
        if large || self.from == self.received.len() {
            self.compact();
        }
        self.ask_for_turn();
        Ok(Some((message, length + values * VALUE)))
    }

    fn compact(&mut self) {
        self.received.drain(..self.from);
        self.from = 0;
        // One large message isn't a reason to keep the room for ever.
        if self.received.capacity() > 2 * CHUNK && self.received.len() < CHUNK {
            self.received.shrink_to(CHUNK);
        }
    }

    fn receive(&mut self) -> Result<(), Closed> {
        self.compact();
        let mut chunk = [0; CHUNK];
        let count = match self.file.read(&mut chunk) {
            Ok(count) => count,
            Err(Unread::NotYet) => return Ok(()),
            Err(Unread::Gone) => return Err(Closed::Gone),
            Err(Unread::Files) => return Err(Closed::Broken("files with a message")),
        };
        self.received.extend_from_slice(&chunk[..count]);
        let now = Instant::now();
        if self.second.is_none_or(|second| now - second >= Duration::from_secs(1)) {
            (self.second, self.bytes, self.messages, self.values) = (Some(now), 0, 0, 0);
        }
        self.bytes += count;
        if self.rate.is_some_and(|rate| self.bytes > rate.bytes) {
            return Err(Closed::Broken("too much at once"));
        }
        Ok(())
    }

    /// Sends what it can at once and the rest when the other side takes it. An error if too much waits already. False for
    /// a message that is too long or has too many values, which changes nothing.
    pub fn send(&mut self, message: &Message) -> Result<bool, Closed> {
        let Some(bytes) = encode(message) else { return Ok(false) };
        if self.is_deaf {
            return Ok(true);
        }
        if self.queue.len() + bytes.len() > MAX_QUEUED {
            return Err(Closed::Broken("it doesn't take what is sent to it"));
        }
        self.queue.extend(bytes);
        self.flush().map(|_| true)
    }

    /// For when the file can be written. True once nothing is left.
    pub fn flush(&mut self) -> Result<bool, Closed> {
        let mut left = FLUSH;
        while left > 0 && !self.queue.is_empty() {
            let next = self.queue.as_slices().0;
            match retry_on_intr(|| send(&*self.file, &next[..next.len().min(left)], SendFlags::NOSIGNAL)) {
                Ok(count) => {
                    left -= count;
                    self.queue.drain(..count);
                }
                Err(Errno::AGAIN) => break,
                Err(_) => {
                    self.is_deaf = true;
                    self.queue.clear();
                }
            }
        }
        if self.queue.capacity() > 2 * CHUNK && self.queue.len() < CHUNK {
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

/// At most how many values a JSON text has, counted without making any.
fn values(text: &[u8]) -> usize {
    let (mut count, mut inside, mut escaped) = (1, false, false);
    for byte in text {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = inside,
            b'"' => inside = !inside,
            b',' | b'[' | b'{' if !inside => count += 1,
            _ => {}
        }
    }
    count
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

/// Takes no more than a message may be.
struct Bounded(Vec<u8>);

impl io::Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.0.len() + bytes.len() > 4 + MAX_MESSAGE {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn encode(message: &Message) -> Option<Vec<u8>> {
    let mut all = Bounded(vec![0; 4]);
    match message {
        Message::Json(object) => {
            all.write_all(&[JSON]).ok()?;
            serde_json::to_writer(&mut all, object).ok()?;
            // The other side would hang up.
            if values(&all.0[5..]) > MAX_VALUES {
                return None;
            }
        }
        Message::Bytes { call, stream, bytes } => {
            let kind = match stream {
                Stream::Input => INPUT,
                Stream::Output => OUTPUT,
                Stream::Errors => ERRORS,
            };
            all.write_all(&[kind]).ok()?;
            all.write_all(&call.to_le_bytes()).ok()?;
            all.write_all(bytes).ok()?;
        }
    }
    let Bounded(mut all) = all;
    let length = u32::try_from(all.len() - 4).ok()?;
    all[..4].copy_from_slice(&length.to_le_bytes());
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
    use crate::socket::tests::{at_once, send_with, slow_file};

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
    fn a_message_with_files_closes_the_channel() {
        let (_reactor, mut channel, peer) = pair(None);
        let (_other, file) = slow_file();
        send_with(&peer, &encode(&message("one")).unwrap(), file);
        assert!(matches!(at_once(|| channel.take()), Err(Closed::Broken(_))));
    }

    #[test]
    fn a_held_channel_gives_what_it_has_once_it_is_let_go() {
        let (mut reactor, mut channel, peer) = pair(None);
        for name in ["one", "two"] {
            write_blocking(&peer, &message(name)).unwrap();
        }
        assert_eq!(channel.take().unwrap().unwrap().0, message("one"));
        channel.hold(true).unwrap();
        assert!(channel.take().unwrap().is_none());
        channel.hold(false).unwrap();
        // The socket is empty by now, so only the channel can ask for the turn.
        assert_eq!(reactor.wait().unwrap().key, channel.key());
        assert_eq!(channel.take().unwrap().unwrap().0, message("two"));
    }

    #[test]
    fn what_the_other_side_would_hang_up_at_is_not_sent() {
        let (_reactor, mut channel, _peer) = pair(None);
        let list = |count: usize| Message::Json(Map::from_iter([("a".into(), vec![0; count].into())]));
        assert!(channel.send(&list(MAX_VALUES / 2)).unwrap());
        assert!(!channel.send(&list(MAX_VALUES)).unwrap());
    }

    #[test]
    fn a_small_message_can_not_become_a_large_one_here() {
        let (_reactor, mut channel, peer) = pair(None);
        let text = format!("\0{{\"a\":[{}0]}}", "0,".repeat(1 << 20));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                rustix::io::write(&peer, &(text.len() as u32).to_le_bytes()).unwrap();
                let mut rest = text.as_bytes();
                while let Ok(count @ 1..) = send(&peer, rest, SendFlags::NOSIGNAL) {
                    rest = &rest[count..];
                }
            });
            let end = loop {
                match channel.take() {
                    Ok(None) => std::thread::yield_now(),
                    other => break other.map(|_| ()),
                }
            };
            assert!(matches!(end, Err(Closed::Broken("a message of too many values"))), "{end:?}");
        });
    }

    #[test]
    fn a_worker_that_sends_too_many_messages_is_cut_off() {
        let (_reactor, mut channel, peer) = pair(Some(Rate { bytes: 1 << 20, messages: 20, values: 1000 }));
        for _ in 0..40 {
            write_blocking(&peer, &message("again")).unwrap();
        }
        let taken = (0..40).take_while(|_| matches!(channel.take(), Ok(Some(_)))).count();
        assert_eq!(taken, 20);
    }

    #[test]
    fn a_worker_that_sends_too_many_values_is_cut_off() {
        let (_reactor, mut channel, peer) = pair(Some(Rate { bytes: 1 << 20, messages: 100, values: 1000 }));
        let list = Message::Json(Map::from_iter([("a".into(), Value::from(vec![0; 300]))]));
        for _ in 0..5 {
            write_blocking(&peer, &list).unwrap();
        }
        assert_eq!((0..5).take_while(|_| matches!(channel.take(), Ok(Some(_)))).count(), 3);
    }

    #[test]
    fn what_the_other_side_said_before_it_hung_up_is_read_after_something_is_sent_to_it() {
        let (_reactor, mut channel, peer) = pair(None);
        for name in ["one", "two"] {
            write_blocking(&peer, &message(name)).unwrap();
        }
        drop(peer);
        for name in ["one", "two"] {
            assert!(channel.send(&message("answer")).unwrap());
            assert_eq!(channel.take().unwrap().unwrap().0, message(name));
        }
        assert_eq!(channel.queued(), 0);
        assert!(matches!(channel.take(), Err(Closed::Gone)));
    }

    #[test]
    fn a_worker_that_takes_nothing_does_not_fill_the_shell() {
        let (_reactor, mut channel, _peer) = pair(None);
        let large = message(&"x".repeat(1 << 20));
        let sent = (0..100).take_while(|_| channel.send(&large).is_ok()).count();
        assert!((15..20).contains(&sent), "{sent}");
    }
}
