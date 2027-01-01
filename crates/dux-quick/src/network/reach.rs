//! Reaches other machines for the HTTP client: looks their names up and connects to them. Either can take a minute when
//! a machine or the name server is off, so neither keeps a thread of the requests: a turn that needs one ends with a
//! [`Need`], and the next one [finds](Reached) it met.
use dux_engine::xhr::Transfer;
use mio::{Events, Interest, Poll, Registry, Token, Waker};
use std::{
    cell::RefCell,
    collections::HashMap,
    io::{self, ErrorKind, Read as _, Write as _},
    net::{SocketAddr, TcpStream, ToSocketAddrs as _},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};
use ureq::{
    Error, Timeout,
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{
            Buffers, ConnectProxyConnector, ConnectionDetails, Connector, Either, LazyBuffers, NextTimeout,
            RustlsConnector, Transport,
        },
    },
};

/// What a request can't go on without.
pub enum Need {
    /// Until then.
    Name(String, Instant),
    Connection(SocketAddr, Attempt),
}
/// What a request asked for so far.
#[derive(Default)]
pub struct Reached {
    names: Vec<(String, Addresses)>,
    connection: Option<(SocketAddr, io::Result<TcpStream>)>,
    /// When to give up making a connection, however many turns that takes.
    end: Option<Instant>,
    pub need: Option<Need>,
    /// Whether the machine isn't known, or says nothing.
    pub failed: bool,
}
type Addresses = Result<Vec<SocketAddr>, (ErrorKind, String)>;
/// When this machine has no thread or file for it, which says nothing of the other.
const LACKING: ErrorKind = ErrorKind::OutOfMemory;
fn lacking(e: &io::Error) -> io::Error {
    io::Error::new(LACKING, e.to_string())
}
pub enum Found {
    Name(String, Addresses),
    Connection(SocketAddr, io::Result<TcpStream>),
}

impl Reached {
    pub fn add(&mut self, found: Found) {
        match found {
            Found::Name(name, addresses) => self.names.push((name, addresses)),
            Found::Connection(to, stream) => self.connection = Some((to, stream)),
        }
    }
}

thread_local! {
    /// Of the request that runs on this thread, as an agent hands nothing on to its resolver and connector.
    static REACHED: RefCell<Reached> = RefCell::default();
}
/// Runs a request that uses what was reached, and says there if it needs more.
pub fn with<T>(reached: &mut Reached, run: impl FnOnce() -> T) -> T {
    struct Back<'a>(&'a mut Reached);
    impl Drop for Back<'_> {
        fn drop(&mut self) {
            REACHED.with_borrow_mut(|now| std::mem::swap(now, self.0));
            if self.0.need.is_none() {
                // What comes next is to another server.
                (self.0.connection, self.0.end) = (None, None);
            }
        }
    }
    REACHED.with_borrow_mut(|now| std::mem::swap(now, reached));
    let _back = Back(reached);
    run()
}
fn failed() {
    REACHED.with_borrow_mut(|now| now.failed = true);
}
/// Ends this turn.
fn need(what: Need) -> Error {
    REACHED.with_borrow_mut(|now| now.need = Some(what));
    Error::Io(ErrorKind::WouldBlock.into())
}

#[derive(Debug)]
pub struct Names;
impl Resolver for Names {
    fn resolve(&self, uri: &Uri, config: &Config, limit: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let (Some(scheme), Some(authority)) = (uri.scheme(), uri.authority()) else { return Err(Error::HostNotFound) };
        let name = DefaultResolver::host_and_port(scheme, authority).ok_or(Error::HostNotFound)?;
        let mut all = self.empty();
        if let Ok(address) = name.parse::<SocketAddr>() {
            all.push(address);
            return Ok(all);
        }
        let known = REACHED.with_borrow(|now| now.names.iter().find(|(n, _)| *n == name).map(|(_, to)| to.clone()));
        let addresses = if let Some(known) = known {
            known
        } else {
            let found = look_up_quickly(&name);
            let found = found.ok_or_else(|| need(Need::Name(name.clone(), Instant::now() + time(limit))))?;
            // Another turn has to go on with the same addresses, in the same order.
            REACHED.with_borrow_mut(|now| now.names.push((name, found.clone())));
            found
        };
        let addresses = addresses.map_err(|(kind, why)| {
            if kind != LACKING {
                failed();
            }
            match kind {
                ErrorKind::TimedOut => Error::Timeout(Timeout::Resolve),
                _ => io::Error::new(kind, why).into(),
            }
        })?;
        for address in config.ip_family().keep_wanted(addresses.into_iter()).take(16) {
            all.push(address);
        }
        if all.is_empty() { Err(Error::HostNotFound) } else { Ok(all) }
    }
}

fn time(limit: NextTimeout) -> Duration {
    if limit.after.is_not_happening() { super::TIMEOUT } else { *limit.after }
}

/// Shared, for the root certificates and TLS sessions it holds.
#[derive(Debug, Default)]
pub struct Connects {
    proxy: ConnectProxyConnector,
    tls: RustlsConnector,
}
impl Connects {
    fn all(&self, details: &ConnectionDetails) -> Result<Option<Box<dyn Transport>>, Error> {
        let through = self.proxy.connect(details, None::<()>)?;
        let made = Sockets.connect(details, through)?;
        Ok(self.tls.connect(details, made)?.map(Transport::boxed))
    }
}
impl Connector for Connects {
    type Out = Box<dyn Transport>;
    /// All turns that a connection takes share one limit, with its proxy and TLS, as ureq begins anew each time.
    fn connect(&self, details: &ConnectionDetails, _: Option<()>) -> Result<Option<Self::Out>, Error> {
        let now = Instant::now();
        let Some(end) = REACHED.with_borrow(|reached| reached.end) else {
            REACHED.with_borrow_mut(|reached| reached.end = Some(now + time(details.timeout)));
            return self.all(details);
        };
        let after = time(details.timeout).min(end.saturating_duration_since(now)).into();
        self.all(&ConnectionDetails {
            uri: details.uri,
            addrs: details.addrs.clone(),
            config: details.config,
            request_level: details.request_level,
            resolver: details.resolver,
            now: details.now,
            timeout: NextTimeout { after, ..details.timeout },
            current_time: details.current_time.clone(),
            run_connector: details.run_connector.clone(),
            register_shutdown: details.register_shutdown.clone(),
        })
    }
}

#[derive(Debug)]
struct Sockets;
impl<In: Transport> Connector<In> for Sockets {
    type Out = Either<In, Socket>;
    fn connect(&self, details: &ConnectionDetails, chained: Option<In>) -> Result<Option<Self::Out>, Error> {
        if let Some(made) = chained {
            return Ok(Some(Either::A(made)));
        }
        let first = *details.addrs.first().ok_or_else(|| io::Error::from(ErrorKind::ConnectionRefused))?;
        let made = REACHED.with_borrow_mut(|now| now.connection.take()).filter(|(to, _)| *to == first);
        let stream = if let Some((_, stream)) = made {
            stream
        } else {
            let mut attempt = Attempt::new(details.addrs.to_vec(), time(details.timeout));
            // One to this machine is there at once.
            attempt.look(None).ok_or_else(|| need(Need::Connection(first, attempt)))?
        };
        let stream = Arc::new(stream.map_err(|e| match e.kind() {
            ErrorKind::TimedOut => {
                failed();
                Error::Timeout(Timeout::Connect)
            }
            // A machine of this network that is off.
            ErrorKind::HostUnreachable => {
                failed();
                e.into()
            }
            _ => e.into(),
        })?);
        stream.set_nodelay(details.config.no_delay())?;
        let handle = Arc::downgrade(&stream);
        (details.register_shutdown)(handle)?;
        let buffers = LazyBuffers::new(details.config.input_buffer_size(), details.config.output_buffer_size());
        Ok(Some(Either::B(Socket { stream, buffers, read: None, write: None })))
    }
}

/// As ureq has it, whose own can't be made of a connection that is there.
struct Socket {
    /// Shared with [`ureq::Agent::shutdown`].
    stream: Arc<TcpStream>,
    buffers: LazyBuffers,
    /// The limits that are set.
    read: Option<Duration>,
    write: Option<Duration>,
}
impl std::fmt::Debug for Socket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.stream.fmt(f)
    }
}
impl Socket {
    fn limit(
        &self,
        limit: NextTimeout,
        set: Option<Duration>,
        apply: impl FnOnce(&TcpStream, Option<Duration>) -> io::Result<()>,
    ) -> Result<Option<Duration>, Error> {
        if limit.after.is_zero() {
            return Err(Error::Timeout(limit.reason));
        }
        let wanted = limit.not_zero().map(|limit| *limit);
        if wanted == set {
            return Ok(set);
        }
        match apply(&self.stream, wanted) {
            Ok(()) => Ok(wanted),
            // macOS refuses it once the other side has closed, though an answer may still be there to read.
            Err(e) if cfg!(target_vendor = "apple") && e.kind() == ErrorKind::InvalidInput => Ok(set),
            Err(e) => Err(e.into()),
        }
    }
}
/// Says which limit was passed.
fn passed(limit: NextTimeout, e: io::Error) -> Error {
    match e.kind() {
        ErrorKind::WouldBlock | ErrorKind::TimedOut => Error::Timeout(limit.reason),
        _ => e.into(),
    }
}
impl Transport for Socket {
    fn buffers(&mut self) -> &mut dyn Buffers {
        &mut self.buffers
    }
    fn transmit_output(&mut self, amount: usize, timeout: NextTimeout) -> Result<(), Error> {
        let limit = timeout.for_write();
        self.write = self.limit(limit, self.write, TcpStream::set_write_timeout)?;
        (&*self.stream).write_all(&self.buffers.output()[..amount]).map_err(|e| passed(limit, e))
    }
    fn await_input(&mut self, timeout: NextTimeout) -> Result<bool, Error> {
        let (limit, start) = (timeout.for_read(), Instant::now());
        let mut left = limit;
        let amount = loop {
            self.read = self.limit(left, self.read, TcpStream::set_read_timeout)?;
            match (&*self.stream).read(self.buffers.input_append_buf()) {
                // By a signal, which gives it no more time.
                Err(e) if e.kind() == ErrorKind::Interrupted => {
                    if !limit.after.is_not_happening() {
                        left.after = limit.after.saturating_sub(start.elapsed()).into();
                    }
                }
                result => break result.map_err(|e| passed(limit, e))?,
            }
        };
        self.buffers.input_appended(amount);
        Ok(amount > 0)
    }
    fn is_open(&mut self) -> bool {
        // Nothing may be there to read, not even its end.
        let quiet = || {
            self.stream.set_nonblocking(true)?;
            let quiet = (&*self.stream).read(&mut [0]).is_err_and(|e| e.kind() == ErrorKind::WouldBlock);
            self.stream.set_nonblocking(false)?;
            Ok::<_, io::Error>(quiet)
        };
        quiet().unwrap_or(false)
    }
}

/// Connects to the first of some addresses that answers.
pub struct Attempt {
    left: std::vec::IntoIter<SocketAddr>,
    stream: Option<mio::net::TcpStream>,
    /// When to give up this address, and all.
    until: Instant,
    end: Instant,
    /// Of the last one that this machine has a way to.
    error: Option<io::Error>,
    watched: bool,
}
impl Attempt {
    fn new(all: Vec<SocketAddr>, limit: Duration) -> Self {
        let now = Instant::now();
        Self { left: all.into_iter(), stream: None, until: now, end: now + limit, error: None, watched: false }
    }
    fn fail(&mut self, e: io::Error) {
        let no_way =
            matches!(e.kind(), ErrorKind::NetworkUnreachable | ErrorKind::NetworkDown | ErrorKind::AddrNotAvailable);
        if self.error.is_none() || !no_way {
            self.error = Some(e);
        }
    }
    /// The connection if there is one, or why there is none. Nothing if it still takes time, and then `watch` tells
    /// when to look again.
    fn look(&mut self, watch: Option<(&Registry, Token)>) -> Option<io::Result<TcpStream>> {
        loop {
            if let Some(stream) = &mut self.stream {
                let state = match stream.take_error() {
                    Ok(None) => stream.peer_addr().map(drop),
                    Ok(Some(e)) | Err(e) => Err(e),
                };
                match state {
                    Ok(()) => {
                        if self.watched
                            && let Some((registry, _)) = watch
                        {
                            _ = registry.deregister(stream);
                        }
                        return self.stream.take().map(blocking);
                    }
                    Err(e) if connecting(&e) && Instant::now() < self.until => {
                        if let Some((registry, token)) = watch {
                            // One that was made just now is still told, and one that was told is told again.
                            let told = if self.watched {
                                registry.reregister(stream, token, Interest::WRITABLE)
                            } else {
                                registry.register(stream, token, Interest::WRITABLE)
                            };
                            if let Err(e) = told {
                                return Some(Err(e));
                            }
                            self.watched = true;
                        }
                        return None;
                    }
                    Err(e) if connecting(&e) => self.fail(ErrorKind::TimedOut.into()),
                    Err(e) => self.fail(e),
                }
            }
            (self.stream, self.watched) = (None, false);
            let now = Instant::now();
            let Some(address) = self.left.next() else {
                return Some(Err(self.error.take().unwrap_or(ErrorKind::ConnectionRefused.into())));
            };
            if now >= self.end {
                return Some(Err(ErrorKind::TimedOut.into()));
            }
            // Half of the time that is left, so that there is some for the others.
            let time = self.end - now;
            self.until = now + if self.left.len() == 0 { time } else { time / 2 };
            match mio::net::TcpStream::connect(address) {
                Ok(stream) => self.stream = Some(stream),
                Err(e) => self.fail(e),
            }
        }
    }
}
/// Whether that is why it has no other side yet.
fn connecting(e: &io::Error) -> bool {
    #[cfg(unix)]
    if rustix::io::Errno::from_io_error(e) == Some(rustix::io::Errno::INPROGRESS) {
        return true;
    }
    e.kind() == ErrorKind::NotConnected
}
fn blocking(stream: mio::net::TcpStream) -> io::Result<TcpStream> {
    #[cfg(unix)]
    let stream = TcpStream::from(std::os::fd::OwnedFd::from(stream));
    #[cfg(windows)]
    let stream = TcpStream::from(std::os::windows::io::OwnedSocket::from(stream));
    stream.set_nonblocking(false)?;
    Ok(stream)
}

type Done = Box<dyn FnOnce(Found) + Send>;
/// A panic in it must not end the thread, which others rely on.
fn answer(done: Done, found: Found) {
    _ = catch_unwind(AssertUnwindSafe(|| done(found)));
}
impl Need {
    /// Drops `done` when the transfer is given up.
    pub fn meet(self, transfer: &Transfer, done: Done) {
        let id = new_id();
        let stop = move || {
            drop(stop_looking(id));
            tell(Message::Stop(id));
        };
        // First, as another turn may have begun once it is met.
        if transfer.interrupt_with(stop).is_err() {
            return;
        }
        match self {
            Need::Name(name, until) => {
                look_up(name, id, Some(until), done);
                tell(Message::Name(id));
            }
            Need::Connection(to, attempt) => tell(Message::Connect(id, to, attempt, done)),
        }
        if transfer.cancelled() {
            stop();
        }
    }
}

fn new_id() -> usize {
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    NEXT.fetch_add(1, Relaxed)
}

/// Most names are known to this machine, and the answer is there before another thread could go on with the request.
/// Nobody waits like this for a name that takes longer.
const QUICK: Duration = Duration::from_millis(1);
fn look_up_quickly(name: &str) -> Option<Addresses> {
    let (id, (tx, rx)) = (new_id(), mpsc::channel());
    let left = {
        let lookups = lookups();
        match lookups.all.iter().find(|l| l.name == name) {
            Some(same) => QUICK.checked_sub(same.since.elapsed())?,
            None if lookups.all.len() < lookups.most() => QUICK,
            // It would only wait for a thread.
            None => return None,
        }
    };
    look_up(name.to_owned(), id, None, Box::new(move |found| _ = tx.send(found)));
    let found = rx.recv_timeout(left);
    if found.is_err() {
        // It goes on, and is there to be joined.
        drop(stop_looking(id));
    }
    match found.ok().or_else(|| rx.try_recv().ok())? {
        Found::Name(_, addresses) => Some(addresses),
        Found::Connection(..) => None,
    }
}

/// One that is looked up, or will be, for all who wait for it.
struct Lookup {
    name: String,
    since: Instant,
    begun: bool,
    /// Some only until then.
    waiting: Vec<(usize, Option<Instant>, Done)>,
}
struct Lookups {
    all: Vec<Lookup>,
    threads: usize,
}
/// At once, as in Qt, besides those that are given up. The system can't be told to stop, and may never answer.
const LOOKUPS: usize = 20;
/// With those.
const MOST: usize = 64;
fn lookups() -> MutexGuard<'static, Lookups> {
    static ALL: Mutex<Lookups> = Mutex::new(Lookups { all: Vec::new(), threads: 0 });
    ALL.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Lookups {
    /// How many threads there may be.
    fn most(&self) -> usize {
        MOST.min(LOOKUPS + self.all.iter().filter(|l| l.begun && l.waiting.is_empty()).count())
    }
    /// Starts the threads that are missing. It fails if there is none at all.
    fn staff(&mut self) -> io::Result<()> {
        let begun = self.all.iter().filter(|l| l.begun).count();
        // The others are about to take one.
        let missing = (self.all.len() - begun).saturating_sub(self.threads - begun);
        for _ in self.threads..self.most().min(self.threads + missing) {
            match std::thread::Builder::new().name("qml-lookup".into()).spawn(look_up_all) {
                Ok(_) => self.threads += 1,
                Err(e) if self.threads == 0 => return Err(e),
                Err(_) => break,
            }
        }
        Ok(())
    }
}

fn look_up(name: String, id: usize, until: Option<Instant>, done: Done) {
    let mut lookups = lookups();
    if let Some(same) = lookups.all.iter_mut().find(|l| l.name == name) {
        same.waiting.push((id, until, done));
        return;
    }
    lookups.all.push(Lookup { name, since: Instant::now(), begun: false, waiting: vec![(id, until, done)] });
    if let Err(e) = lookups.staff() {
        let failed = std::mem::take(&mut lookups.all);
        drop(lookups);
        failed.into_iter().for_each(|l| l.tell(&Err((LACKING, e.to_string()))));
    }
}
impl Lookup {
    fn tell(self, addresses: &Addresses) {
        for (_, _, done) in self.waiting {
            answer(done, Found::Name(self.name.clone(), addresses.clone()));
        }
    }
}
fn look_up_all() {
    loop {
        let name = {
            let mut lookups = lookups();
            let Some(next) = lookups.all.iter_mut().find(|l| !l.begun) else {
                lookups.threads -= 1;
                return;
            };
            next.begun = true;
            next.name.clone()
        };
        let found = name.to_socket_addrs().map(Vec::from_iter).map_err(|e| (e.kind(), e.to_string()));
        let over = {
            let mut lookups = lookups();
            let at = lookups.all.iter().position(|l| l.name == name);
            at.map(|at| lookups.all.remove(at))
        };
        if let Some(over) = over {
            let watched = over.waiting.iter().any(|(_, until, _)| until.is_some());
            over.tell(&found);
            if watched {
                // It may have nothing left to watch.
                tell(Message::Stop(0));
            }
        }
    }
}
/// Gives back who waited, to be told or dropped without the lock, as either may start another request.
fn stop_looking(id: usize) -> Option<(String, Done)> {
    let mut lookups = lookups();
    let find = |l: &Lookup| l.waiting.iter().position(|(other, ..)| *other == id);
    let (at, of) = lookups.all.iter().enumerate().find_map(|(at, l)| Some((at, find(l)?)))?;
    let lookup = &mut lookups.all[at];
    let (name, (.., done)) = (lookup.name.clone(), lookup.waiting.remove(of));
    if lookup.waiting.is_empty() {
        if !lookup.begun {
            lookups.all.remove(at);
        }
        _ = lookups.staff();
    }
    Some((name, done))
}
/// Tells those why whose time is `over`, and returns the earliest of the others.
fn stop_late(over: impl Fn(Instant) -> bool, why: &(ErrorKind, String)) -> Option<Instant> {
    let mut lookups = lookups();
    let mut late = Vec::new();
    for lookup in &mut lookups.all {
        let gone = lookup.waiting.extract_if(.., |(_, until, _)| until.is_some_and(&over));
        late.extend(gone.map(|(.., done)| (lookup.name.clone(), done)));
    }
    if !late.is_empty() {
        lookups.all.retain(|l| l.begun || !l.waiting.is_empty());
        _ = lookups.staff();
    }
    let next = lookups.all.iter().flat_map(|l| &l.waiting).filter_map(|(_, until, _)| *until).min();
    drop(lookups);
    for (name, done) in late {
        answer(done, Found::Name(name, Err(why.clone())));
    }
    next
}

enum Message {
    Connect(usize, SocketAddr, Attempt, Done),
    /// Is looked up, and has a limit.
    Name(usize),
    Stop(usize),
}
/// The thread that watches all connections until they are made, and the limits of lookups. There is none without any.
struct Watcher {
    messages: mpsc::Sender<Message>,
    waker: Waker,
}
static WATCHER: Mutex<Option<Watcher>> = Mutex::new(None);

fn tell(message: Message) {
    let mut watcher = WATCHER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut message = message;
    if let Some(w) = &*watcher {
        match w.messages.send(message) {
            Ok(()) => {
                _ = w.waker.wake();
                return;
            }
            // It takes itself out before it ends, but not in a panic.
            Err(mpsc::SendError(back)) => message = back,
        }
    }
    *watcher = None;
    if let Message::Stop(_) = message {
        return;
    }
    let e = match begin() {
        Ok(new) => {
            _ = new.messages.send(message);
            _ = new.waker.wake();
            *watcher = Some(new);
            return;
        }
        Err(e) => lacking(&e),
    };
    drop(watcher);
    match message {
        Message::Connect(_, to, _, done) => answer(done, Found::Connection(to, Err(e))),
        Message::Name(id) => {
            if let Some((name, done)) = stop_looking(id) {
                answer(done, Found::Name(name, Err((LACKING, e.to_string()))));
            }
        }
        Message::Stop(_) => {}
    }
}

const WAKE: Token = Token(0);
fn begin() -> io::Result<Watcher> {
    let poll = Poll::new()?;
    let waker = Waker::new(poll.registry(), WAKE)?;
    let (messages, news) = mpsc::channel();
    std::thread::Builder::new().name("qml-connect".into()).spawn(move || watch(poll, &news))?;
    Ok(Watcher { messages, waker })
}

fn watch(mut poll: Poll, news: &mpsc::Receiver<Message>) {
    let mut all: HashMap<usize, (SocketAddr, Attempt, Done)> = HashMap::new();
    let mut events = Events::with_capacity(64);
    let mut changed = Vec::new();
    let error = loop {
        for message in news.try_iter() {
            match message {
                Message::Connect(id, to, attempt, done) => {
                    all.insert(id, (to, attempt, done));
                    changed.push(id);
                }
                Message::Name(_) => {}
                Message::Stop(id) => drop(all.remove(&id)),
            }
        }
        let now = Instant::now();
        changed.extend(all.iter().filter(|(_, (_, attempt, _))| attempt.until <= now).map(|(id, _)| *id));
        for id in changed.drain(..) {
            let Some((_, attempt, _)) = all.get_mut(&id) else { continue };
            if let Some(over) = attempt.look(Some((poll.registry(), Token(id))))
                && let Some((to, _, done)) = all.remove(&id)
            {
                answer(done, Found::Connection(to, over));
            }
        }
        let name = stop_late(|until| until <= now, &(ErrorKind::TimedOut, String::new()));
        if all.is_empty() && name.is_none() {
            let mut watcher = WATCHER.lock().unwrap_or_else(PoisonError::into_inner);
            match news.try_recv() {
                Ok(Message::Connect(id, to, attempt, done)) => {
                    all.insert(id, (to, attempt, done));
                    changed.push(id);
                }
                Ok(_) => {}
                Err(_) => {
                    *watcher = None;
                    return;
                }
            }
            continue;
        }
        let first = all.values().map(|(_, attempt, _)| attempt.until).chain(name).min();
        let wait = first.map(|until| until.saturating_duration_since(Instant::now()));
        match poll.poll(&mut events, wait) {
            // By a signal, which does no harm.
            Err(e) if e.kind() != ErrorKind::Interrupted => break lacking(&e),
            _ => changed.extend(events.iter().map(|event| event.token().0).filter(|id| *id != WAKE.0)),
        }
    };
    // It would only fail again. The next connection has another.
    *WATCHER.lock().unwrap_or_else(PoisonError::into_inner) = None;
    let more = news.try_iter().filter_map(|message| match message {
        Message::Connect(_, to, attempt, done) => Some((to, attempt, done)),
        _ => None,
    });
    for (to, _, done) in all.into_values().chain(more) {
        answer(done, Found::Connection(to, Err(io::Error::new(error.kind(), error.to_string()))));
    }
    stop_late(|_| true, &(error.kind(), error.to_string()));
}

/// They need a listener without a queue, which other systems give no way to.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::super::{Client, pool::Pool};
    use super::*;
    use dux_engine::xhr::{Request, Ticket, Transport};
    use rustix::net::{AddressFamily, SocketType, bind, listen, socket};
    use std::{io::BufRead as _, net::TcpListener, os::fd::OwnedFd};

    const LONG: Duration = Duration::from_secs(20);

    type Notes = Arc<Mutex<Vec<(usize, String)>>>;
    /// Notes what comes on which connection: that it was made, and each request with its body. One for `/to/URL` is
    /// sent on.
    fn serve(server: TcpListener) -> Notes {
        let notes = Notes::default();
        let all = notes.clone();
        std::thread::spawn(move || {
            for (number, socket) in server.incoming().map_while(Result::ok).enumerate() {
                let all = all.clone();
                let note = move |what: &str| all.lock().unwrap().push((number, what.to_owned()));
                note("made");
                std::thread::spawn(move || talk(socket, note));
            }
        });
        notes
    }
    fn talk(socket: impl io::Read + io::Write, note: impl Fn(&str)) {
        let mut reader = io::BufReader::new(socket);
        loop {
            let lines = reader.by_ref().lines().map_while(Result::ok).take_while(|line| !line.is_empty());
            let head = lines.collect::<Vec<_>>();
            let Some(first) = head.first().and_then(|line| line.strip_suffix(" HTTP/1.1")) else { return };
            let length = head.iter().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok());
            let mut body = vec![0; length.unwrap_or(0)];
            reader.read_exact(&mut body).unwrap();
            note(format!("{first} {}", String::from_utf8(body).unwrap()).trim());
            let to = first.split_once("/to/").map(|(_, to)| format!("307 Again\r\nLocation: {to}"));
            let status = to.unwrap_or("200 OK".into());
            write!(reader.get_mut(), "HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").unwrap();
        }
    }
    fn once(request: &str) -> [(usize, String); 2] {
        [(0, "made".into()), (0, request.into())]
    }

    type Answers = mpsc::Receiver<Result<u16, String>>;
    fn ask(client: &Client, method: &str, url: String) -> (Ticket, Answers) {
        let (answer, answers) = mpsc::channel();
        let ticket = Ticket::new(None);
        let body = if method == "POST" { b"abc".into() } else { vec![] };
        let req = Request { method: method.into(), url, body, ..Default::default() };
        let network: Arc<dyn Transport> = Arc::new(client.clone());
        ticket.start(network, req, false, move |result| _ = answer.send(result.map(|r| r.status)));
        (ticket, answers)
    }
    type Builder = ureq::config::ConfigBuilder<ureq::typestate::AgentScope>;
    fn client(set: impl FnOnce(Builder) -> Builder) -> Client {
        let config = set(ureq::Agent::config_builder().max_redirects(0)).build();
        let pool = Pool::default();
        pool.config.set(config).unwrap();
        Client { pool: Arc::new(pool), stall: None, secure: false }
    }

    /// Says nothing to anybody who connects, as a machine that is off.
    fn dead(address: &str) -> (u16, OwnedFd, Vec<TcpStream>) {
        let address: SocketAddr = address.parse().unwrap();
        let family = if address.is_ipv4() { AddressFamily::INET } else { AddressFamily::INET6 };
        let listener = socket(family, SocketType::STREAM, None).unwrap();
        bind(&listener, &address).unwrap();
        listen(&listener, 0).unwrap();
        let address = SocketAddr::try_from(rustix::net::getsockname(&listener).unwrap()).unwrap();
        // Its queue is full after these, and the system drops the rest.
        let connect = || TcpStream::connect_timeout(&address, Duration::from_millis(200));
        let full = std::iter::from_fn(|| connect().ok()).take(10).collect::<Vec<_>>();
        assert!(full.len() < 10);
        (address.port(), listener, full)
    }

    #[test]
    fn hosts_keep_nobody_waiting_and_can_be_given_up() {
        let (port, ..) = &dead("0.0.0.0:0");
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let good = format!("http://{}/", server.local_addr().unwrap());
        serve(server);
        let client = client(|c| c);
        let get = |url| ask(&client, "GET", url);
        let asked: Vec<_> = (0..300).map(|i| get(format!("http://127.0.1.{}:{port}/", 1 + i / 6))).collect();
        for _ in 0..20 {
            assert_eq!(get(good.clone()).1.recv_timeout(LONG), Ok(Ok(200)));
        }
        for (ticket, answers) in asked {
            ticket.cancel();
            assert_eq!(answers.recv_timeout(LONG), Err(mpsc::RecvTimeoutError::Disconnected));
        }
    }

    #[test]
    fn another_address_of_the_host_is_used_and_all_is_sent_once() {
        // The first address of localhost, if the system has IPv6.
        let addresses = || {
            let first = TcpListener::bind("[::1]:0").is_ok().then(|| dead("[::1]:0"));
            let port = first.as_ref().map_or(0, |d| d.0);
            Some((first, TcpListener::bind(("127.0.0.1", port)).ok()?))
        };
        // Another test may have the port of the second.
        let (_first, second) = (0..9).find_map(|_| addresses()).unwrap();
        let port = second.local_addr().unwrap().port();
        let there = serve(second);
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/to/http://localhost:{port}/end", server.local_addr().unwrap());
        let here = serve(server);
        let client = client(|c| c.timeout_connect(Some(Duration::from_secs(1))));
        assert_eq!(ask(&client, "POST", url).1.recv_timeout(LONG), Ok(Ok(200)));
        assert_eq!(*here.lock().unwrap(), once(&format!("POST /to/http://localhost:{port}/end abc")));
        assert_eq!(*there.lock().unwrap(), once("POST /end abc"));
    }
}
