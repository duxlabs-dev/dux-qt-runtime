//! Services that talk over sockets of their own, on the thread of [`Io`].

use std::io;
use std::net::Shutdown;
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use rustix::net::{AddressFamily, RecvFlags, SocketAddrUnix, SocketFlags, SocketType, recv, socket_with};

use crate::io::{Io, Mailbox, Source, WeakMailbox};
use crate::log;
use crate::log::{Category, Logger};

type Task<S> = Box<dyn FnOnce(&mut S) + Send>;

/// Leaves work for whoever has the state of a service. It doesn't keep the service.
pub(crate) struct Tasks<S>(WeakMailbox<Task<S>>);

impl<S> Clone for Tasks<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<S> Tasks<S> {
    /// False once the service has stopped.
    pub fn run(&self, task: impl FnOnce(&mut S) + Send + 'static) -> bool {
        self.0.send(Box::new(task))
    }
}

/// The owner's end of a service, which stops with it.
pub(crate) struct Worker<S> {
    tasks: Mailbox<Task<S>>,
    _io: Io,
}

impl<S> Worker<S> {
    pub fn tasks(&self) -> Tasks<S> {
        Tasks(self.tasks.downgrade())
    }

    pub fn run(&self, task: impl FnOnce(&mut S) + Send + 'static) {
        self.tasks.send(Box::new(task));
    }
}

/// Makes the state of a service on the thread and does what is sent to it there. `settle` runs after everything.
/// The logger is told why there is none.
pub(crate) fn start<S: 'static>(
    io: &Io,
    logger: &Logger,
    category: &Category,
    init: impl FnOnce(&Io, &Tasks<S>) -> S + Send + 'static,
    settle: impl Fn(&mut S) + Send + 'static,
) -> Option<Worker<S>> {
    start_as(io, logger, category, init, settle, |service| service)
}

/// A state that waits for something itself as well. Its `run` tells whether it still does.
pub(crate) trait Waits: Source {
    /// The owner is gone. The service only ends once there is nothing left to wait for. This may be called again until
    /// then.
    fn leave(&mut self);
}

/// The same for a state that also waits for something itself, and settles whatever it does.
pub(crate) fn start_waiting<S: Waits + 'static>(
    io: &Io,
    logger: &Logger,
    category: &Category,
    init: impl FnOnce(&Io, &Tasks<S>) -> S + Send + 'static,
) -> Option<Worker<S>> {
    start_as(io, logger, category, init, |_| {}, Waiting)
}

fn start_as<S: 'static, F: Fn(&mut S) + Send + 'static, T: Source + 'static>(
    io: &Io,
    logger: &Logger,
    category: &Category,
    init: impl FnOnce(&Io, &Tasks<S>) -> S + Send + 'static,
    settle: F,
    source: fn(Service<S, F>) -> T,
) -> Option<Worker<S>> {
    let own = io.clone();
    let started = io.mailbox(move |tasks, weak| {
        let mut state = init(&own, &Tasks(weak));
        settle(&mut state);
        source(Service { state, tasks, settle })
    });
    if let Err(error) = &started {
        log!(logger, category, Critical, "Could not start: {error}");
    }
    Some(Worker { tasks: started.ok()?, _io: io.clone() })
}

struct Service<S, F> {
    state: S,
    tasks: Receiver<Task<S>>,
    settle: F,
}

impl<S, F: Fn(&mut S)> Source for Service<S, F> {
    fn run(&mut self, _ready: bool) -> bool {
        loop {
            match self.tasks.try_recv() {
                Ok(task) => {
                    task(&mut self.state);
                    (self.settle)(&mut self.state);
                }
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }
}

struct Waiting<S, F>(Service<S, F>);

impl<S: Waits, F: Fn(&mut S)> Source for Waiting<S, F> {
    fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.0.state.descriptor()
    }

    fn writes(&self) -> bool {
        self.0.state.writes()
    }

    fn due(&self) -> Option<Instant> {
        self.0.state.due()
    }

    fn run(&mut self, ready: bool) -> bool {
        let is_owned = self.0.run(false);
        if !is_owned {
            self.0.state.leave();
        }
        self.0.state.run(ready) || is_owned
    }
}

/// The writing end of a socket that a [`Follower`] reads from, which is told when it is dropped.
pub(crate) struct Connection(pub UnixStream);

impl Drop for Connection {
    fn drop(&mut self) {
        _ = self.0.shutdown(Shutdown::Both);
    }
}

/// Ends the follower when dropped.
#[must_use]
pub(crate) struct Following {
    _stop: Mailbox<()>,
}

/// Connects to a program, unless it is behind with those that came before: that is a `WouldBlock`, as waiting for it
/// would hold up every other service.
pub(crate) fn connect_now(path: &Path) -> io::Result<UnixStream> {
    connect_to(&SocketAddrUnix::new(path)?)
}

pub(crate) fn connect_to(address: &SocketAddrUnix) -> io::Result<UnixStream> {
    let flags = SocketFlags::CLOEXEC | SocketFlags::NONBLOCK;
    let socket = UnixStream::from(socket_with(AddressFamily::UNIX, SocketType::STREAM, flags, None)?);
    rustix::net::connect(&socket, address)?;
    socket.set_nonblocking(false)?;
    Ok(socket)
}

pub(crate) fn is_behind<T>(connected: &io::Result<T>) -> bool {
    connected.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
}

/// How to reach something, and what it says.
pub(crate) trait Peer: Send + 'static {
    type Message: Send + 'static;

    /// `again` has it tried again.
    fn connect(&mut self, again: &WeakMailbox<()>) -> io::Result<UnixStream>;

    /// Reads what is there without waiting for more. True once the other side is gone.
    fn read(&mut self, socket: &UnixStream) -> io::Result<bool>;

    /// The next whole message.
    fn next(&mut self) -> io::Result<Option<Self::Message>>;

    /// When to connect again after a connection that lasted this long, or after none.
    fn retry(&mut self, lasted: Option<Duration>) -> Retry;
}

pub(crate) enum Retry {
    After(Duration),
    /// When it is told to.
    Later,
    Never,
}

/// Keeps a connection and hands what comes from it to a service. `opened` is given the writing end, and `closed` is
/// told why there is none, and whether there was one. `open` is one that the service has already.
pub(crate) fn follow<S: 'static, P: Peer>(
    io: &Io,
    tasks: &Tasks<S>,
    peer: P,
    open: Option<UnixStream>,
    opened: fn(&mut S, Connection),
    received: impl Fn(&mut S, P::Message) + Copy + Send + 'static,
    closed: fn(&mut S, &io::Error, bool),
) -> io::Result<Following> {
    let tasks = tasks.clone();
    let stop = io.mailbox(move |stop, again| {
        let now = Instant::now();
        let due = open.is_none().then_some(now);
        Follower { tasks, peer, stop, again, socket: open.map(|open| (open, now)), due, opened, received, closed }
    })?;
    Ok(Following { _stop: stop })
}

struct Follower<S, P, R> {
    tasks: Tasks<S>,
    peer: P,
    stop: Receiver<()>,
    again: WeakMailbox<()>,
    socket: Option<(UnixStream, Instant)>,
    due: Option<Instant>,
    opened: fn(&mut S, Connection),
    received: R,
    closed: fn(&mut S, &io::Error, bool),
}

impl<S: 'static, P: Peer, R: Fn(&mut S, P::Message) + Copy + Send + 'static> Source for Follower<S, P, R> {
    fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        self.socket.as_ref().map(|(socket, _)| socket.as_fd())
    }

    fn due(&self) -> Option<Instant> {
        self.due
    }

    fn run(&mut self, ready: bool) -> bool {
        let mut told = false;
        loop {
            match self.stop.try_recv() {
                Ok(()) => told = true,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
        if self.socket.is_some() {
            return !ready || self.receive();
        }
        let due = self.due.is_some_and(|due| due <= Instant::now());
        !(told || due) || self.connect()
    }
}

impl<S: 'static, P: Peer, R: Fn(&mut S, P::Message) + Copy + Send + 'static> Follower<S, P, R> {
    fn connect(&mut self) -> bool {
        self.due = None;
        let connected = self.peer.connect(&self.again).and_then(|stream| Ok((stream.try_clone()?, stream)));
        match connected {
            Ok((reader, stream)) => {
                self.socket = Some((reader, Instant::now()));
                let opened = self.opened;
                self.tasks.run(move |state| opened(state, Connection(stream)))
            }
            Err(error) => self.ended(error, None),
        }
    }

    fn receive(&mut self) -> bool {
        let Some((socket, since)) = &self.socket else { return true };
        let since = *since;
        let received = self.received;
        let mut result = self.peer.read(socket);
        loop {
            match self.peer.next() {
                Ok(Some(message)) => {
                    if !self.tasks.run(move |state| received(state, message)) {
                        return false;
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    result = Err(error);
                    break;
                }
            }
        }
        match result {
            Ok(false) => true,
            Ok(true) => self.ended(io::ErrorKind::UnexpectedEof.into(), Some(since.elapsed())),
            Err(error) => self.ended(error, Some(since.elapsed())),
        }
    }

    fn ended(&mut self, error: io::Error, lasted: Option<Duration>) -> bool {
        self.socket = None;
        let closed = self.closed;
        if !self.tasks.run(move |state| closed(state, &error, lasted.is_some())) {
            return false;
        }
        match self.peer.retry(lasted) {
            Retry::After(delay) => self.due = Some(Instant::now() + delay),
            Retry::Later => {}
            Retry::Never => return false,
        }
        true
    }
}

/// Finds the first message in what was received, and how long it is.
type Parse<M> = fn(&[u8]) -> io::Result<Option<(usize, M)>>;

const SHORTEST_DELAY: Duration = Duration::from_millis(100);

/// A socket at a path. It is connected to again, but only if somebody listened there at the first attempt.
pub(crate) struct Stream<M> {
    path: PathBuf,
    parse: Parse<M>,
    data: Vec<u8>,
    start: usize,
    /// Nothing until somebody listened.
    delay: Option<Duration>,
}

impl<M> Stream<M> {
    pub fn new(path: PathBuf, parse: Parse<M>) -> Self {
        Self { path, parse, data: Vec::new(), start: 0, delay: None }
    }
}

impl<M: Send + 'static> Peer for Stream<M> {
    type Message = M;

    fn connect(&mut self, _again: &WeakMailbox<()>) -> io::Result<UnixStream> {
        (self.data, self.start) = Default::default();
        let connected = connect_now(&self.path);
        if is_behind(&connected) {
            self.delay.get_or_insert(SHORTEST_DELAY);
        }
        connected
    }

    fn read(&mut self, socket: &UnixStream) -> io::Result<bool> {
        let mut chunk = [0; 1 << 14];
        // One that never stops sending must not keep others waiting.
        for _ in 0..64 {
            match recv(socket, &mut chunk, RecvFlags::DONTWAIT) {
                Ok((_, 0)) => return Ok(true),
                Ok((_, count)) => self.data.extend_from_slice(&chunk[..count]),
                Err(rustix::io::Errno::INTR) => {}
                Err(rustix::io::Errno::AGAIN) => break,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(false)
    }

    fn next(&mut self) -> io::Result<Option<M>> {
        if let Some((length, message)) = (self.parse)(&self.data[self.start..])? {
            self.start += length;
            return Ok(Some(message));
        }
        // Nothing is kept until the next message, which can be hours away.
        self.data = self.data.split_off(self.start);
        self.start = 0;
        Ok(None)
    }

    fn retry(&mut self, lasted: Option<Duration>) -> Retry {
        self.delay = match (self.delay, lasted) {
            (_, Some(_)) => Some(SHORTEST_DELAY),
            (Some(delay), None) => Some((delay * 2).min(Duration::from_secs(5))),
            (None, None) => None,
        };
        self.delay.map_or(Retry::Never, Retry::After)
    }
}

/// Parses text that ends with its line, which it is given without the end.
pub(crate) fn line(data: &[u8]) -> io::Result<Option<(usize, String)>> {
    let end = data.iter().position(|byte| *byte == b'\n');
    Ok(end.map(|end| (end + 1, String::from_utf8_lossy(&data[..end]).into_owned())))
}
