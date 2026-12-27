//! `link.rs` for Windows, where local sockets are named pipes.

use std::io::{Error, ErrorKind, Result};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dux_services::service::lock;
use dux_services::windows::{Event as Signal, Pipe, Transfer, wait};

pub type Stream = Pipe;

/// Once this much waits for the reader, the other side waits as well.
const MOST_UNREAD: usize = 1 << 20;
const PIECE: usize = 64 << 10;
/// `ERROR_PIPE_BUSY`: the server is there, but for a moment has no pipe that waits for a client.
const BUSY: i32 = 231;

pub enum Event {
    /// There is something to [`Link::take`]. Not said again before that.
    Data,
    /// The other side is gone, or this one after [`Link::end`].
    Closed,
}

pub struct Link(Arc<Shared>);

struct Shared {
    io: Mutex<Io>,
    /// Gets the thread to look at `io`.
    wake: Signal,
}

#[derive(Default)]
struct Io {
    unread: Vec<u8>,
    said: bool,
    unsent: Vec<u8>,
    /// The thread has something that it is sending.
    sends: bool,
    /// Closes once all is sent, or at once.
    ends: bool,
    drops: bool,
}

impl Link {
    pub fn new(stream: Pipe, tell: impl Fn(Event) + Send + 'static) -> Result<Self> {
        let shared = Arc::new(Shared { io: Mutex::default(), wake: Signal::once()? });
        let to = shared.clone();
        thread::Builder::new().name("socket".into()).stack_size(128 << 10).spawn(move || {
            // Whatever went wrong, it is over.
            _ = attend(&stream, &to, &tell);
            drop(stream);
            tell(Event::Closed);
        })?;
        Ok(Self(shared))
    }

    pub fn write(&self, data: &[u8]) {
        lock(&self.0.io).unsent.extend_from_slice(data);
        self.0.wake.set();
    }

    /// Closes it when all is sent. Whether that is so now already.
    pub fn end(&self) -> bool {
        let mut io = lock(&self.0.io);
        io.ends = true;
        let is_done = io.unsent.is_empty() && !io.sends;
        drop(io);
        self.0.wake.set();
        is_done
    }

    pub fn take(&self) -> Vec<u8> {
        let mut io = lock(&self.0.io);
        io.said = false;
        let taken = std::mem::take(&mut io.unread);
        drop(io);
        if taken.len() >= MOST_UNREAD {
            self.0.wake.set();
        }
        taken
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        lock(&self.0.io).drops = true;
        self.0.wake.set();
    }
}

fn attend(stream: &Pipe, shared: &Shared, tell: &impl Fn(Event)) -> Result<()> {
    let (mut reads, mut writes) = (Transfer::new(stream)?, Transfer::new(stream)?);
    loop {
        let wants = {
            let mut io = lock(&shared.io);
            if !writes.is_busy() && !io.unsent.is_empty() {
                // What the other side sent before it left is still to be read.
                _ = writes.write(std::mem::take(&mut io.unsent));
            }
            io.sends = writes.is_busy();
            if io.drops || io.ends && !io.sends {
                return Ok(());
            }
            io.unread.len() < MOST_UNREAD
        };
        if wants && !reads.is_busy() {
            reads.read(PIECE)?;
        }
        let mut events = vec![&shared.wake];
        events.extend([&reads, &writes].into_iter().filter(|t| t.is_busy()).map(Transfer::done));
        wait(&events)?;
        if writes.is_busy() {
            // Refused or not, it is over then.
            _ = writes.finish();
        }
        if !reads.is_busy() {
            continue;
        }
        match reads.finish() {
            Ok(data) if !data.is_empty() => {
                let mut io = lock(&shared.io);
                io.unread.extend_from_slice(data);
                let is_new = !std::mem::replace(&mut io.said, true);
                drop(io);
                if is_new {
                    tell(Event::Data);
                }
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
}

/// The name Qt gives a pipe.
fn place(path: &str) -> String {
    if path.starts_with(r"\\.\pipe\") { path.into() } else { format!(r"\\.\pipe\{path}") }
}

/// `None` when it would have to wait for the server.
pub fn connect(path: &str) -> Result<Option<Pipe>> {
    match Pipe::connect(&place(path)) {
        Ok(pipe) => Ok(Some(pipe)),
        Err(e) if e.raw_os_error() == Some(BUSY) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Waits for a server that is behind with those that called before.
pub fn connect_late(path: &str) -> Result<Pipe> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if let Some(pipe) = connect(path)? {
            return Ok(pipe);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err(Error::from(ErrorKind::TimedOut))
}

/// Ends its thread when it goes.
pub struct Listener(Arc<Signal>);

impl Listener {
    pub fn new(path: &str, tell: impl Fn(Pipe) + Send + 'static) -> Result<Self> {
        let name = place(path);
        let mut next = Pipe::serve(&name)?;
        let stop = Arc::new(Signal::once()?);
        let stopped = stop.clone();
        thread::Builder::new().name("socket server".into()).stack_size(128 << 10).spawn(move || {
            loop {
                let accepted = Transfer::new(&next).and_then(|mut client| {
                    client.accept()?;
                    if wait(&[&stopped, client.done()])? == 0 {
                        return Ok(false);
                    }
                    client.finish().map(|_| true)
                });
                match accepted {
                    Ok(false) => return,
                    Ok(true) => {}
                    // Such as a client that left at once.
                    Err(_) => thread::sleep(Duration::from_millis(10)),
                }
                // The next client must find one before this one is told of.
                let new = loop {
                    match Pipe::serve(&name) {
                        Ok(pipe) => break pipe,
                        Err(_) => thread::sleep(Duration::from_millis(100)),
                    }
                };
                let client = std::mem::replace(&mut next, new);
                if accepted.is_ok() {
                    tell(client)
                }
            }
        })?;
        Ok(Self(stop))
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.0.set()
    }
}
