//! Messages on the socket of one worker, as `libwayland` has them, and how much of them waits on either side.

use std::collections::VecDeque;
use std::io::{IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::rc::Rc;

use rune_wayland::__bindings::ArgType;
use rustix::io::{Errno, retry_on_intr};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, SendAncillaryBuffer, SendAncillaryMessage,
    SendFlags, recvmsg, sendmsg,
};

/// Of one message, and of what is read at a time.
pub const MESSAGE: usize = 4096;
/// Files read at a time, as many as `libwayland` sends with one call.
const FILES: usize = 28;
/// Files that wait for the request they are for.
const WAITING_FILES: usize = 32;
/// Events the worker has yet to read.
const UNREAD: usize = 1 << 20;
const HEADER: usize = 8;

/// Why the connection is over.
#[derive(Debug, PartialEq, Eq)]
pub enum Broken {
    Gone,
    Rule(&'static str),
}

/// A request, still in bytes.
#[derive(Debug)]
pub struct Request {
    pub object: u32,
    pub opcode: u16,
    body: Vec<u8>,
}

#[derive(Debug)]
pub enum Arg {
    Int(i32),
    Uint(u32),
    Fixed(i32),
    Text(Option<String>),
    /// 0 for none.
    Object(u32),
    New(u32),
    Array,
    File(OwnedFd),
}

/// What came from the worker.
#[derive(Default)]
pub struct Input {
    bytes: VecDeque<u8>,
    files: VecDeque<OwnedFd>,
}

impl Input {
    /// Reads once, without waiting. Only to be called when no whole request is left, so that what is kept stays small.
    pub fn receive(&mut self, socket: impl AsFd) -> Result<(), Broken> {
        let mut bytes = [0; MESSAGE];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(FILES))];
        let mut ancillary = RecvAncillaryBuffer::new(&mut space);
        let flags = RecvFlags::DONTWAIT | RecvFlags::CMSG_CLOEXEC;
        let got = retry_on_intr(|| recvmsg(&socket, &mut [IoSliceMut::new(&mut bytes)], &mut ancillary, flags));
        let got = match got {
            Ok(got) => got,
            Err(Errno::AGAIN) => return Ok(()),
            Err(_) => return Err(Broken::Gone),
        };
        for message in ancillary.drain() {
            if let RecvAncillaryMessage::ScmRights(files) = message {
                self.files.extend(files);
            }
        }
        if got.flags.contains(ReturnFlags::CTRUNC) || self.files.len() > WAITING_FILES {
            return Err(Broken::Rule("too many files with a message"));
        }
        if got.bytes == 0 {
            return Err(Broken::Gone);
        }
        self.bytes.extend(bytes.iter().take(got.bytes));
        Ok(())
    }

    fn word(&self, at: usize) -> Option<u32> {
        let byte = |n| self.bytes.get(at + n).copied();
        Some(u32::from_ne_bytes([byte(0)?, byte(1)?, byte(2)?, byte(3)?]))
    }

    /// The size of the next request, if its head is here.
    fn head(&self) -> Result<Option<usize>, Broken> {
        let Some(word) = self.word(4) else { return Ok(None) };
        let size = (word >> 16) as usize;
        if (HEADER..=MESSAGE).contains(&size) && size.is_multiple_of(4) {
            Ok(Some(size))
        } else {
            Err(Broken::Rule("a message with no size it can have"))
        }
    }

    /// Whether there is a request to take without reading, or a mistake to find.
    pub fn has_more(&self) -> bool {
        self.head().is_err() || matches!(self.head(), Ok(Some(size)) if self.bytes.len() >= size)
    }

    pub fn take(&mut self) -> Result<Option<Request>, Broken> {
        let Some(size) = self.head()?.filter(|size| self.bytes.len() >= *size) else { return Ok(None) };
        let (Some(object), Some(word)) = (self.word(0), self.word(4)) else { return Ok(None) };
        let body = self.bytes.drain(..size).skip(HEADER).collect();
        Ok(Some(Request { object, opcode: word as u16, body }))
    }

    /// The arguments of a request, and the files that are for it. `None` if they aren't what it has.
    pub fn arguments(&mut self, request: &Request, signature: &[ArgType]) -> Option<Vec<Arg>> {
        let mut body = request.body.as_slice();
        let mut args = Vec::with_capacity(signature.len());
        for kind in signature {
            args.push(match kind {
                ArgType::Int => Arg::Int(word(&mut body)? as i32),
                ArgType::Uint => Arg::Uint(word(&mut body)?),
                ArgType::Fixed => Arg::Fixed(word(&mut body)? as i32),
                ArgType::Object(nullable) => Arg::Object(word(&mut body).filter(|id| *nullable || *id != 0)?),
                ArgType::NewId => Arg::New(word(&mut body)?),
                ArgType::Str(nullable) => Arg::Text(text(&mut body).filter(|text| *nullable || text.is_some())?),
                // No request that is offered here has one, so nothing looks into it.
                ArgType::Array(_) => {
                    block(&mut body)?;
                    Arg::Array
                }
                ArgType::Fd => Arg::File(self.files.pop_front()?),
            });
        }
        body.is_empty().then_some(args)
    }
}

fn word(body: &mut &[u8]) -> Option<u32> {
    let (word, rest) = body.split_first_chunk()?;
    *body = rest;
    Some(u32::from_ne_bytes(*word))
}

fn block<'a>(body: &mut &'a [u8]) -> Option<&'a [u8]> {
    let length = word(body)? as usize;
    let (block, rest) = body.split_at_checked(length.checked_next_multiple_of(4)?)?;
    *body = rest;
    block.get(..length)
}

fn text(body: &mut &[u8]) -> Option<Option<String>> {
    let Some((end, text)) = block(body)?.split_last() else { return Some(None) };
    let text = std::str::from_utf8(text).ok()?;
    (*end == 0 && !text.contains('\0')).then(|| Some(text.to_owned()))
}

/// What the worker has yet to read.
#[derive(Default)]
pub struct Output {
    bytes: VecDeque<u8>,
    /// Each with the number of bytes that go out before the message it is in.
    files: VecDeque<(usize, Rc<OwnedFd>)>,
}

impl Output {
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    pub fn event(&mut self, object: u32, opcode: u16) -> Event<'_> {
        let start = self.bytes.len();
        let event = Event { output: self, start };
        event.uint(object).uint(opcode.into())
    }

    /// Sends what the worker has room for.
    pub fn flush(&mut self, socket: impl AsFd) -> Result<(), Broken> {
        while !self.bytes.is_empty() {
            let file = self.files.front().filter(|(before, _)| *before == 0).map(|(_, file)| file.clone());
            // A file goes with the first byte of its message, and no other message may take it along.
            let next = self.files.get(usize::from(file.is_some())).map_or(usize::MAX, |(before, _)| *before);
            let bytes = self.bytes.as_slices().0;
            let bytes = bytes.get(..next).unwrap_or(bytes);

            let files = file.as_ref().map(|file| [file.as_fd()]);
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut ancillary = SendAncillaryBuffer::new(&mut space);
            if let Some(files) = &files {
                ancillary.push(SendAncillaryMessage::ScmRights(files));
            }
            let flags = SendFlags::DONTWAIT | SendFlags::NOSIGNAL;
            let sent = match retry_on_intr(|| sendmsg(&socket, &[IoSlice::new(bytes)], &mut ancillary, flags)) {
                Ok(sent) => sent,
                Err(Errno::AGAIN) => break,
                Err(_) => return Err(Broken::Gone),
            };
            if file.is_some() && sent > 0 {
                self.files.pop_front();
            }
            self.bytes.drain(..sent);
            for (before, _) in &mut self.files {
                *before = before.saturating_sub(sent);
            }
        }
        if self.bytes.len() > UNREAD {
            return Err(Broken::Rule("it doesn't read what it is sent"));
        }
        if self.bytes.is_empty() {
            self.bytes.shrink_to(MESSAGE);
        }
        Ok(())
    }
}

/// An event being written. It is whole once this is dropped.
#[must_use = "an event is sent with all of its arguments"]
pub struct Event<'a> {
    output: &'a mut Output,
    start: usize,
}

impl Event<'_> {
    pub fn uint(self, value: u32) -> Self {
        self.output.bytes.extend(value.to_ne_bytes());
        self
    }

    pub fn int(self, value: i32) -> Self {
        self.uint(value as u32)
    }

    pub fn fixed(self, value: f64) -> Self {
        // Too much for the format is cut off, and no number is 0.
        self.int((value * 256.0).round() as i32)
    }

    pub fn array(self, bytes: &[u8]) -> Self {
        let event = self.uint(bytes.len() as u32);
        event.output.bytes.extend(bytes);
        event.fill()
    }

    /// Cut off where a message would get too long.
    pub fn text(self, text: &str) -> Self {
        let text = text.split('\0').next().unwrap_or_default();
        let text = &text[..text.floor_char_boundary(MESSAGE / 4)];
        let event = self.uint(text.len() as u32 + 1);
        event.output.bytes.extend(text.bytes().chain([0]));
        event.fill()
    }

    fn fill(self) -> Self {
        let length = self.output.bytes.len() - self.start;
        self.output.bytes.extend(std::iter::repeat_n(0, length.next_multiple_of(4) - length));
        self
    }

    pub fn file(self, file: Rc<OwnedFd>) -> Self {
        self.output.files.push_back((self.start, file));
        self
    }

    pub fn done(self) {}
}

impl Drop for Event<'_> {
    fn drop(&mut self) {
        let size = self.output.bytes.len() - self.start;
        debug_assert!(size <= MESSAGE);
        // The opcode is in the low half of the second word already.
        let half = if cfg!(target_endian = "little") { 6 } else { 4 };
        for (at, byte) in (self.start + half..).zip((size as u16).to_ne_bytes()) {
            if let Some(place) = self.output.bytes.get_mut(at) {
                *place = byte;
            }
        }
    }
}
