//! Text that the user copies in a window of the worker, or pastes into one.

use std::collections::VecDeque;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune_wayland::__bindings::all::{wl_data_device, wl_data_device_manager, wl_data_offer, wl_data_source};
use rustix::fs::{Mode, OFlags, fcntl_setfl, open};
use rustix::io::{Errno, read, write};
use rustix::pipe::{PipeFlags, fcntl_getpipe_size, pipe_with};

use super::objects::{Entry, Object};
use super::{Call, Deadline, Done, Fault, Server, ServerEvent, fresh};
use crate::reactor::{self, Interest, Watched};
use crate::window::Key;

/// Bytes of text a worker can put on the user's clipboard.
const COPY: usize = 64 << 10;
/// A longer text isn't offered at all, as half of one isn't what the user pasted.
const PASTE: usize = 1 << 20;
/// Bytes of all pasted text the shell holds for a worker at a time, as it can still ask for it or is reading it.
const HELD: usize = 4 * PASTE;
/// For a worker to write what it copied, or read what was pasted.
const PIPE: Duration = Duration::from_secs(2);
/// Copies that come faster aren't lost: the last of them is read when it is time again.
const BETWEEN_COPIES: Duration = Duration::from_millis(500);
/// How long the worker can ask for what the user pasted. Long enough for one that is busy.
const PASTED: Duration = Duration::from_secs(2);
/// For this long after a copy the shell may not have put it on the user's clipboard yet, and a paste is of the worker's
/// own, unless the user copied something else since.
const OWN_COPY: Duration = Duration::from_secs(2);
const WRITERS: usize = 4;
/// The better first.
const TYPES: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

/// Something the worker copied.
pub struct Source {
    id: u32,
    /// Of the types above.
    text: Option<&'static str>,
}

#[derive(Default)]
pub struct Clipboard {
    /// What the worker copied last, and when.
    source: Option<(Key, Instant)>,
    /// The user's clipboard did since then.
    pub(super) has_changed: bool,
    /// The text the shell was given last, to put it there, and when.
    pub(super) given: Option<(String, Instant)>,
    read_at: Option<Instant>,
    /// It is read once that is long enough ago.
    queued: bool,
    reader: Option<(Watched<OwnedFd>, Vec<u8>)>,
    /// What the user pasted just now, the oldest first. A worker that is behind is offered the next before it asks for one.
    pasted: VecDeque<Pasted>,
    /// The number of the last of them.
    paste: u32,
    /// The worker was told of one as what is on the clipboard.
    offered: bool,
    writers: Vec<Writer>,
}

struct Pasted {
    /// Of its offers.
    number: u32,
    text: Arc<str>,
    until: Instant,
}

impl Clipboard {
    fn held(&self) -> usize {
        let pasted = self.pasted.iter().map(|pasted| &pasted.text);
        let written = self.writers.iter().map(|writer| &writer.text);
        let others = written.filter(|text| !pasted.clone().any(|pasted| Arc::ptr_eq(pasted, text)));
        pasted.clone().chain(others).map(|text| text.len()).sum()
    }
}

struct Writer {
    pipe: Watched<OwnedFd>,
    text: Arc<str>,
    written: usize,
    until: Instant,
}

/// Writes what there is room for. Whether it is done, also because nobody reads any more.
fn write_some(pipe: &OwnedFd, text: &str, written: &mut usize) -> bool {
    while let Some(rest) = text.as_bytes().get(*written..).filter(|rest| !rest.is_empty()) {
        match write(pipe, rest) {
            Ok(count) if count > 0 => *written += count,
            Err(Errno::INTR) => {}
            Err(Errno::AGAIN) => return false,
            _ => return true,
        }
    }
    true
}

/// The pipe a worker sent, opened again: it could make its own one that waits at any time. `None` if it isn't one.
fn reopen(file: &OwnedFd) -> Option<OwnedFd> {
    // Only a pipe has a size for this, and no other file is asked anything: one on a disk far away could take its time.
    fcntl_getpipe_size(file).ok()?;
    let path = format!("/proc/self/fd/{}", file.as_raw_fd());
    open(path, OFlags::WRONLY | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).ok()
}

impl Server {
    pub(super) fn transfers(&mut self, call: &mut Call) -> Done {
        match call.opcode {
            wl_data_device_manager::REQ_CREATE_DATA_SOURCE_OPCODE => {
                let (key, id) = (Key(fresh()), call.uint()?);
                self.create(id, Object::Source(key), call.version)?;
                self.sources.insert(key, Source { id, text: None });
            }
            wl_data_device_manager::REQ_GET_DATA_DEVICE_OPCODE => {
                self.create(call.uint()?, Object::Clipboard, call.version)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn source(&mut self, key: Key, call: &mut Call) -> Done {
        match call.opcode {
            wl_data_source::REQ_OFFER_OPCODE => {
                let name = call.text()?;
                if let Some(source) = self.sources.get_mut(&key)
                    && let Some(text) = TYPES.into_iter().find(|text| *text == name)
                    && source.text != Some(TYPES[0])
                {
                    source.text = Some(text);
                }
            }
            wl_data_source::REQ_DESTROY_OPCODE => {
                self.sources.remove(&key);
                if self.clipboard.source.take_if(|(source, _)| *source == key).is_some() {
                    self.stop_reading();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn cancel(&mut self, source: Key) {
        if let Some(source) = self.sources.get(&source) {
            self.out.event(source.id, wl_data_source::EVT_CANCELLED_OPCODE).done();
        }
    }

    pub(super) fn clipboard(&mut self, call: &mut Call) -> Done {
        let source = |source| if let Some(Object::Source(key)) = source { Some(key) } else { None };
        match call.opcode {
            wl_data_device::REQ_START_DRAG_OPCODE => {
                // There is none. Without this the worker would wait for it to end.
                if let Some(source) = source(call.object(&self.objects)?) {
                    self.cancel(source);
                }
            }
            wl_data_device::REQ_SET_SELECTION_OPCODE => {
                let (source, serial) = (source(call.object(&self.objects)?), call.uint()?);
                if source.is_some() && source == self.clipboard.source.map(|(source, _)| source) {
                    return Ok(());
                }
                // Only in answer to a click or a key: the user's clipboard isn't a worker's to change at a time of its
                // choosing.
                if !self.seat.had_input(serial) {
                    source.into_iter().for_each(|source| self.cancel(source));
                    return Ok(());
                }
                self.withdraw();
                self.copied(source);
            }
            _ => {}
        }
        Ok(())
    }

    fn copied(&mut self, source: Option<Key>) {
        // What was copied before is no longer wanted, also if only half of it has arrived.
        self.stop_reading();
        if let Some((before, _)) = self.clipboard.source.take() {
            self.cancel(before);
        }
        self.clipboard.source = source.map(|source| (source, Instant::now()));
        self.clipboard.has_changed = false;
        if source.is_none() || self.clipboard.queued {
            return;
        }
        let since = self.clipboard.read_at.map_or(BETWEEN_COPIES, |at| at.elapsed());
        match BETWEEN_COPIES.checked_sub(since).filter(|left| !left.is_zero()) {
            Some(left) => {
                self.clipboard.queued = true;
                self.set_deadline(Deadline::Copy, Some(left));
            }
            None => self.read_copy(),
        }
    }

    /// Asks for what the worker copied.
    pub(super) fn read_copy(&mut self) {
        self.clipboard.queued = false;
        let source = self.clipboard.source.and_then(|(source, _)| self.sources.get(&source));
        let Some((id, text)) = source.and_then(|source| Some((source.id, source.text?))) else { return };
        // Only the shell's end doesn't wait: a worker may not expect that of its own.
        let Ok((ours, theirs)) = pipe_with(PipeFlags::CLOEXEC) else { return };
        if fcntl_setfl(&ours, OFlags::NONBLOCK).is_err() {
            return;
        }
        let Ok(ours) = self.scope.watch(ours, Interest::READ) else { return };
        self.clipboard.reader = Some((ours, Vec::new()));
        self.clipboard.read_at = Some(Instant::now());
        self.set_deadline(Deadline::Reading, Some(PIPE));
        self.out.event(id, wl_data_source::EVT_SEND_OPCODE).text(text).file(theirs.into()).done();
    }

    /// Something happened to one of the pipes.
    pub(super) fn piped(&mut self, key: reactor::Key) {
        if let Some((pipe, text)) = self.clipboard.reader.as_mut().filter(|(pipe, _)| pipe.key() == key) {
            let mut chunk = [0; 4096];
            let whole = loop {
                match read(&**pipe, &mut chunk) {
                    Ok(0) => break true,
                    Ok(count) => text.extend(chunk.iter().take(count)),
                    Err(Errno::INTR) => {}
                    Err(Errno::AGAIN) => return,
                    Err(_) => break false,
                }
                if text.len() > COPY {
                    break false;
                }
            };
            let text = std::mem::take(text);
            self.stop_reading();
            if whole && !text.is_empty() {
                let text = String::from_utf8_lossy(&text).into_owned();
                self.clipboard.given = Some((text.clone(), Instant::now()));
                self.events.push(ServerEvent::Copied(text));
            }
        } else {
            self.clipboard.writers.retain_mut(|writer| {
                writer.pipe.key() != key || !write_some(&writer.pipe, &writer.text, &mut writer.written)
            });
        }
    }

    pub(super) fn stop_reading(&mut self) {
        self.clipboard.reader = None;
        self.set_deadline(Deadline::Reading, None);
    }

    /// Those that took too long.
    pub(super) fn stop_writing(&mut self) {
        let now = Instant::now();
        let writers = &mut self.clipboard.writers;
        writers.retain(|writer| writer.until > now);
        let next = writers.iter().map(|writer| writer.until).min();
        self.set_deadline(Deadline::Writing, next.map(|until| until - now));
    }

    /// Offers what the user pastes, before the key that the worker answers by asking for it.
    pub(super) fn paste(&mut self, text: Arc<str>) -> Done {
        let devices = self.objects.all(Object::Clipboard);
        // It changes for the worker's own text as well, which can be the one before the last.
        let given = self.clipboard.given.as_ref().filter(|(_, at)| at.elapsed() < OWN_COPY);
        let is_own = !self.clipboard.has_changed || given.is_some_and(|(given, _)| *text == **given);
        let own = is_own && self.clipboard.source.is_some_and(|(_, at)| at.elapsed() < OWN_COPY);
        if devices.is_empty() || own {
            return Ok(());
        }
        // Or without a text it would paste what it copied, or the one before, again.
        if let Some((source, _)) = self.clipboard.source.take() {
            self.cancel(source);
            self.stop_reading();
        }
        if text.is_empty() || text.len() > PASTE || self.clipboard.held() + text.len() > HELD {
            self.offer_nothing();
            return Ok(());
        }
        let number = self.clipboard.paste.wrapping_add(1);
        self.clipboard.paste = number;
        self.clipboard.pasted.push_back(Pasted { number, text, until: Instant::now() + PASTED });
        self.clipboard.offered = true;
        for (device, version) in devices {
            if self.objects.is_full() {
                return Err(Fault::Limit("too many protocol objects"));
            }
            let offer = self.objects.add(Entry { object: Object::Offer(number), version });
            self.out.event(device, wl_data_device::EVT_DATA_OFFER_OPCODE).uint(offer).done();
            for name in TYPES {
                self.out.event(offer, wl_data_offer::EVT_OFFER_OPCODE).text(name).done();
            }
            self.out.event(device, wl_data_device::EVT_SELECTION_OPCODE).uint(offer).done();
        }
        self.forget_old_pastes();
        Ok(())
    }

    /// The worker had its time to ask for them.
    pub(super) fn forget_old_pastes(&mut self) {
        let now = Instant::now();
        let pasted = &mut self.clipboard.pasted;
        pasted.retain(|pasted| pasted.until > now);
        let next = pasted.front().map(|pasted| pasted.until - now);
        self.set_deadline(Deadline::Pasted, next);
        if next.is_none() {
            self.offer_nothing();
        }
    }

    /// The worker can't have what the user pasted any more.
    fn withdraw(&mut self) {
        self.clipboard.pasted.clear();
        self.forget_old_pastes();
    }

    fn offer_nothing(&mut self) {
        if !std::mem::take(&mut self.clipboard.offered) {
            return;
        }
        for (device, _) in self.objects.all(Object::Clipboard) {
            self.out.event(device, wl_data_device::EVT_SELECTION_OPCODE).uint(0).done();
        }
    }

    pub(super) fn data_offer(&mut self, paste: u32, call: &mut Call) -> Done {
        if call.opcode == wl_data_offer::REQ_DESTROY_OPCODE && self.objects.made(Object::Offer(paste)) <= 1 {
            // Nothing is left to ask for it with.
            self.clipboard.pasted.retain(|pasted| pasted.number != paste);
            self.forget_old_pastes();
        }
        if call.opcode != wl_data_offer::REQ_RECEIVE_OPCODE {
            return Ok(());
        }
        let (name, file) = (call.text()?, call.file()?);
        let pasted = self.clipboard.pasted.iter().find(|pasted| pasted.number == paste);
        let Some(text) = pasted.map(|pasted| pasted.text.clone()).filter(|_| TYPES.contains(&name.as_str())) else {
            return Ok(());
        };
        if self.clipboard.writers.len() >= WRITERS {
            return Ok(());
        }
        let Some(pipe) = reopen(&file) else { return Ok(()) };
        let mut written = 0;
        if !write_some(&pipe, &text, &mut written)
            && let Ok(pipe) = self.scope.watch(pipe, Interest::WRITE)
        {
            self.clipboard.writers.push(Writer { pipe, text, written, until: Instant::now() + PIPE });
            self.stop_writing();
        }
        Ok(())
    }
}
