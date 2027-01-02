//! How a worker without a network reaches the hosts it was given.
//!
//! The worker's HTTP stack talks to a proxy on its own loopback, which is [`ProxyRelay`]. For each connection that asks
//! the shell for a socket, with one byte. The shell's [`Proxy`] makes a pair, keeps one end and answers with the other. It
//! reads the CONNECT request off its own end, and only joins it to the host it names if that host is on the list.
//!
//! The shell never takes a socket from the worker: whoever has a copy of it can make it a blocking one, and the shell
//! would wait in a write for a worker that doesn't read.
//!
//! The worker never gets a socket that can reach anything but that loopback port, and the shell never sees what goes
//! through a connection it has joined: that is TLS between the worker and the far end.

use std::collections::VecDeque;
use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, ToSocketAddrs};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use rustix::io::{Errno, retry_on_intr};
use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage,
    SendFlags, SocketFlags, SocketType, accept_with, connect, recv, recvmsg, send, sendmsg, socket_with, socketpair,
    sockopt,
};

use crate::files::files_left;
use crate::reactor::{Interest, Key, Listener, Scope, Teller, Timer, Watched, What};
use crate::socket::{Socket, Unread};

const MAX_CONNECTIONS: usize = 32;
/// Of these the worker's end opens, and lets others wait. Fewer, as the shell can hear of the end of one only after it was
/// asked for the next.
const AT_ONCE: usize = 24;
/// The next ones wait until the minute is over.
const MAX_CONNECTIONS_PER_MINUTE: u32 = 600;
const MINUTE: Duration = Duration::from_secs(60);
const MAX_REQUEST: usize = 4096;
/// Read at once, and no more before the other side has taken it.
const CHUNK: usize = 64 << 10;
const SETUP_TIMEOUT: Duration = Duration::from_secs(15);
/// How long one address is waited for before the next is tried as well.
const ADDRESS_TIMEOUT: Duration = Duration::from_secs(3);
/// A joined connection that carries nothing for this long is closed.
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
/// Threads that look up names, for all workers of this process.
const MAX_HELPERS: usize = 32;
const HTTPS_PORT: u16 = 443;
/// The most of the IPv6 internet a home is usually given, as a prefix length.
const HOME_PREFIX: u8 = 56;

const BAD_GATEWAY: &str = "502 Bad Gateway";
const FORBIDDEN: &str = "403 Forbidden";

fn valid_host_name(host: &str) -> bool {
    let known = |letter: u8| matches!(letter, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.');
    // An address written out is not a name. Neither is a name of this machine or its network.
    let local = ["localhost", ".localhost", ".local", ".internal", ".lan", ".home.arpa"];
    host.len() <= 253
        && host.contains('.')
        && !host.starts_with(['.', '-'])
        && !host.ends_with('.')
        && host.bytes().all(known)
        && host.bytes().any(|letter| letter.is_ascii_lowercase())
        && !local.iter().any(|end| host.ends_with(end))
}

/// Whether the name is one of the hosts, `*.example.com` covering every name under it and `*` every name.
fn host_allowed(host: &str, hosts: &[String]) -> bool {
    let covers = |pattern: &String| {
        pattern == "*"
            || pattern == host
            || pattern.strip_prefix('*').is_some_and(|end| end.starts_with('.') && host.ends_with(end))
    };
    valid_host_name(host) && hosts.iter().any(covers)
}

/// The host and port a CONNECT request names. `None` for anything else.
fn parse_connect(request: &[u8]) -> Option<(String, u16)> {
    let (line, _) = str::from_utf8(request).ok()?.split_once("\r\n")?;
    let mut parts = line.split(' ');
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next()?);
    if method != "CONNECT" || !version.starts_with("HTTP/1.") || parts.next().is_some() {
        return None;
    }
    let (host, port) = target.rsplit_once(':').filter(|(host, _)| !host.is_empty())?;
    let port = Some(port).filter(|port| port.bytes().all(|digit| digit.is_ascii_digit()))?.parse().ok()?;
    (port > 0).then(|| (host.to_ascii_lowercase(), port))
}

fn in_range(address: IpAddr, base: IpAddr, bits: u8) -> bool {
    match (address, base) {
        (IpAddr::V4(address), IpAddr::V4(base)) => {
            (address.to_bits() ^ base.to_bits()).checked_shr(32 - u32::from(bits.min(32))).unwrap_or(0) == 0
        }
        (IpAddr::V6(address), IpAddr::V6(base)) => {
            (address.to_bits() ^ base.to_bits()).checked_shr(128 - u32::from(bits.min(128))).unwrap_or(0) == 0
        }
        _ => false,
    }
}

/// Whether an address is on the internet at large: not this machine, not its local networks.
fn is_public_address(address: IpAddr) -> bool {
    let v4 = [
        ([0, 0, 0, 0], 8),      // this network
        ([10, 0, 0, 0], 8),     // private
        ([100, 64, 0, 0], 10),  // carrier NAT
        ([127, 0, 0, 0], 8),    // loopback
        ([169, 254, 0, 0], 16), // link-local
        ([172, 16, 0, 0], 12),  // private
        ([192, 0, 0, 0], 24),   // protocol assignments
        ([192, 168, 0, 0], 16), // private
        ([198, 18, 0, 0], 15),  // benchmarking
        ([224, 0, 0, 0], 3),    // multicast and reserved
    ];
    let within = |start: [u16; 4], bits| {
        in_range(address, Ipv6Addr::new(start[0], start[1], start[2], start[3], 0, 0, 0, 0).into(), bits)
    };
    match address.to_canonical() {
        IpAddr::V4(address) => !v4.iter().any(|(base, bits)| in_range(address.into(), (*base).into(), *bits)),
        // Only the addresses handed out for the internet at large, 2000::/3. The rest is this machine, its local networks,
        // multicast, and the ranges that carry an IPv4 address that was not looked at: ::/96 and ::ffff:0:0:0/96. 2002::/16 and Teredo's 2001::/32 carry one as well; 2001:db8::/32 is for documents.
        IpAddr::V6(_) => {
            within([0x2000, 0, 0, 0], 3)
                && !within([0x2002, 0, 0, 0], 16)
                && !within([0x2001, 0, 0, 0], 32)
                && !within([0x2001, 0xdb8, 0, 0], 32)
        }
    }
}

/// The address that is reached there: a network without IPv4 has each IPv4 address in 64:ff9b::/96 for its gateway.
fn behind_gateway(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(v6) if in_range(address, Ipv6Addr::new(0x64, 0xff9b, 0, 0, 0, 0, 0, 0).into(), 96) => {
            Ipv4Addr::from_bits(v6.to_bits() as u32).into()
        }
        _ => address,
    }
}

/// Whether an address is of this machine or of a network it is on, given its own addresses with their prefix lengths.
/// With IPv6 the devices of a home have addresses of the internet's.
fn is_nearby_address(address: IpAddr, own: &[(IpAddr, u8)]) -> bool {
    let address = address.to_canonical();
    own.iter().any(|(mine, prefix)| {
        // An address given out one by one has a prefix of its own, and a home that is given several networks has them side
        // by side.
        let bits = match mine {
            IpAddr::V6(_) if *prefix == 0 => HOME_PREFIX,
            IpAddr::V6(_) => HOME_PREFIX.min(*prefix),
            IpAddr::V4(_) => *prefix,
        };
        address == *mine || (bits > 0 && in_range(address, *mine, bits))
    })
}

/// Asks the kernel, which answers at once.
fn own_addresses() -> io::Result<Vec<(IpAddr, u8)>> {
    const DONE: u16 = 3;
    const ERROR: u16 = 2;
    const GET_ADDRESS: u16 = 22;
    const NEW_ADDRESS: u16 = 20;
    const REQUEST_ALL: u16 = 0x301;
    const HEAD: usize = 16;
    // The one for interfaces and routes is the first of its kind, which needs no name.
    let route = socket_with(AddressFamily::NETLINK, SocketType::RAW, SocketFlags::CLOEXEC, None)?;
    // The length, what it is, a number and who sends it, and then eight bytes that ask for every kind.
    let mut request = [0; HEAD + 8];
    request[..4].copy_from_slice(&(HEAD as u32 + 8).to_ne_bytes());
    request[4..6].copy_from_slice(&GET_ADDRESS.to_ne_bytes());
    request[6..8].copy_from_slice(&REQUEST_ALL.to_ne_bytes());
    send(&route, &request, SendFlags::empty())?;
    let mut all = Vec::new();
    let mut bytes = vec![0; 64 << 10];
    loop {
        let count = retry_on_intr(|| recv(&route, &mut bytes[..], RecvFlags::empty()))?.0;
        let mut rest = bytes.get(..count).filter(|bytes| !bytes.is_empty()).ok_or(io::ErrorKind::UnexpectedEof)?;
        while let Some((message, after)) = netlink_piece(rest, |head| u32::from_ne_bytes(head) as usize, HEAD) {
            rest = after;
            match u16::from_ne_bytes([message[4], message[5]]) {
                DONE => return Ok(all),
                ERROR => return Err(io::ErrorKind::Other.into()),
                NEW_ADDRESS => all.extend(addresses_of(&message[HEAD..])),
                _ => {}
            }
        }
    }
}

/// Splits off the first piece, which begins with its length. They begin at multiples of four bytes.
fn netlink_piece(bytes: &[u8], length: impl Fn([u8; 4]) -> usize, head: usize) -> Option<(&[u8], &[u8])> {
    let length = length(*bytes.first_chunk()?);
    let piece = bytes.get(..length).filter(|piece| piece.len() >= head)?;
    Some((piece, bytes.get(length.next_multiple_of(4)..).unwrap_or_default()))
}

/// What a message of the kernel says an interface has: its own address, and that of the other end if there is only one.
fn addresses_of(message: &[u8]) -> Vec<(IpAddr, u8)> {
    const ADDRESS: u16 = 1;
    const LOCAL: u16 = 2;
    let Some(([_, prefix, ..], mut rest)) = message.split_first_chunk::<8>() else { return Vec::new() };
    let mut all = Vec::new();
    while let Some((part, after)) = netlink_piece(rest, |head| u16::from_ne_bytes([head[0], head[1]]).into(), 4) {
        rest = after;
        let (kind, value) = (u16::from_ne_bytes([part[2], part[3]]), &part[4..]);
        let v4 = <[u8; 4]>::try_from(value).map(IpAddr::from);
        let address = v4.or_else(|_| <[u8; 16]>::try_from(value).map(IpAddr::from));
        if let Ok(address) = address
            && matches!(kind, ADDRESS | LOCAL)
        {
            all.push((address, *prefix));
        }
    }
    all
}

fn is_outside(address: IpAddr, own: &[(IpAddr, u8)]) -> bool {
    let address = behind_gateway(address);
    is_public_address(address) && !is_nearby_address(address, own)
}

type Found = Result<VecDeque<SocketAddr>, &'static str>;

/// Where a host is, all of it on the internet at large, or how to answer.
fn look_up(host: &str) -> Found {
    let found: VecDeque<_> = (host, HTTPS_PORT).to_socket_addrs().map_err(|_| BAD_GATEWAY)?.collect();
    let own = own_addresses().map_err(|_| BAD_GATEWAY)?;
    if found.is_empty() {
        return Err(BAD_GATEWAY);
    }
    // Every address has to be a public one: a name that also points inside is not trusted to be reached at its outside
    // address.
    let all_public = found.iter().all(|at| is_outside(at.ip(), &own));
    if all_public { Ok(in_turns(found)) } else { Err(FORBIDDEN) }
}

/// IPv4 and IPv6 by turns, so that one of them not working here doesn't use up the time.
fn in_turns(mut addresses: VecDeque<SocketAddr>) -> VecDeque<SocketAddr> {
    let first = addresses.front().is_some_and(SocketAddr::is_ipv4);
    let mut counts = [0; 2];
    addresses.make_contiguous().sort_by_cached_key(|address| {
        let is_other = address.is_ipv4() != first;
        let count = &mut counts[usize::from(is_other)];
        *count += 1;
        (*count, is_other)
    });
    addresses
}

/// Names that wait to be looked up, and those that were. The system has no way to do that without waiting, so there is a
/// thread for it, for as long as there are any. Each worker has its own, so that one with names that take long holds up
/// only itself. What is being looked up can't be called off, also not by the end of the worker, so there are only so many
/// threads for all of them.
struct Lookups {
    /// By the number of the connection, of which each has one at most.
    names: VecDeque<(u64, String)>,
    found: Vec<(u64, Found)>,
    runs: bool,
    look_up: fn(&str) -> Found,
    helpers: &'static AtomicUsize,
}

impl Lookups {
    fn new() -> Self {
        static HELPERS: AtomicUsize = AtomicUsize::new(0);
        Self { names: VecDeque::new(), found: Vec::new(), runs: false, look_up, helpers: &HELPERS }
    }
}

/// One of the threads there may be.
struct Helper(&'static AtomicUsize);

impl Helper {
    fn new(helpers: &'static AtomicUsize) -> Option<Self> {
        let more = |count| (count < MAX_HELPERS).then_some(count + 1);
        helpers.try_update(Relaxed, Relaxed, more).ok().map(|_| Self(helpers))
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

fn add_lookup(lookups: &Arc<Mutex<Lookups>>, teller: Teller, number: u64, host: String) -> io::Result<()> {
    let mut list = lookups.lock().unwrap_or_else(PoisonError::into_inner);
    if !list.runs {
        let helper = Helper::new(list.helpers).ok_or(io::ErrorKind::WouldBlock)?;
        let (lookups, look_up) = (lookups.clone(), list.look_up);
        let run = move || {
            let _helper = helper;
            loop {
                let next = {
                    let mut list = lookups.lock().unwrap_or_else(PoisonError::into_inner);
                    let next = list.names.pop_front();
                    list.runs = next.is_some();
                    next
                };
                let Some((number, host)) = next else { return };
                let found = look_up(&host);
                lookups.lock().unwrap_or_else(PoisonError::into_inner).found.push((number, found));
                teller.tell();
            }
        };
        thread::Builder::new().name("sandbox names".into()).stack_size(512 << 10).spawn(run)?;
        list.runs = true;
    }
    list.names.push_back((number, host));
    Ok(())
}

/// One of two sockets that are joined.
struct Side {
    file: Watched<Socket>,
    /// For it to take.
    waiting: VecDeque<u8>,
    /// It takes nothing more.
    broken: bool,
}

impl Side {
    fn new(file: Watched<Socket>) -> Self {
        Self { file, waiting: VecDeque::new(), broken: false }
    }

    fn take(&mut self) {
        while !self.waiting.is_empty() {
            match retry_on_intr(|| send(&*self.file, self.waiting.as_slices().0, SendFlags::NOSIGNAL)) {
                Ok(count) => drop(self.waiting.drain(..count)),
                Err(Errno::AGAIN) => return,
                Err(_) => {
                    self.broken = true;
                    self.waiting.clear();
                }
            }
        }
        self.waiting = VecDeque::new();
    }
}

/// Carries what comes from either of two sockets to the other. Nothing is read, also not the end, before the other side has
/// taken what came before it. So once one has closed, the other gets all of it and is closed in turn.
struct Joint([Side; 2]);

impl Joint {
    fn has(&self, key: Key) -> bool {
        self.0.iter().any(|side| side.file.key() == key)
    }

    /// An error once it is over.
    fn happened(&mut self, key: Key, what: What) -> Result<(), Unread> {
        let [one, two] = &mut self.0;
        let (this, other) = if one.file.key() == key { (one, two) } else { (two, one) };
        let What::Ready { readable, writable, gone } = what else { return Ok(()) };
        if writable || gone {
            this.take();
        }
        if (readable || gone) && other.waiting.is_empty() {
            let mut bytes = vec![0; CHUNK];
            match this.file.read(&mut bytes) {
                Ok(_) if other.broken => {}
                Ok(count) => {
                    bytes.truncate(count);
                    other.waiting = bytes.into();
                    other.take();
                }
                Err(Unread::NotYet) if !gone => {}
                Err(error) => return Err(error),
            }
        }
        if self.update() { Ok(()) } else { Err(Unread::Gone) }
    }

    /// Whether it goes on.
    fn update(&mut self) -> bool {
        let [one, two] = &mut self.0;
        let reads = [two.waiting.is_empty(), one.waiting.is_empty()];
        self.0.iter_mut().zip(reads).all(|(side, read)| {
            let write = !side.waiting.is_empty();
            side.file.wait_for(Interest { read, write, end: read || write }).is_ok()
        })
    }
}

/// The shell's end.
pub struct Proxy {
    scope: Scope,
    requests: Option<Watched<Socket>>,
    hosts: Vec<String>,
    connections: Vec<Connection>,
    lookups: Arc<Mutex<Lookups>>,
    looked_up: Listener,
    last: u64,
    minute: Option<Instant>,
    /// Until the worker is listened to again.
    pause: Timer,
    /// In this minute.
    opened: u32,
    messages: u32,
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.lookups.lock().unwrap_or_else(PoisonError::into_inner).names.clear();
    }
}

/// One connection of a worker, from its CONNECT request to the end.
struct Connection {
    number: u64,
    state: State,
    /// When it has taken too long to get somewhere, or carried nothing for too long.
    deadline: Timer,
    /// When it has to be joined.
    setup_ends: Instant,
    /// The worker sent files over it.
    has_files: bool,
}

enum State {
    Asking {
        worker: Watched<Socket>,
        request: Vec<u8>,
    },
    LookingUp {
        worker: Watched<Socket>,
    },
    /// The first of these that answers is the one.
    Connecting {
        worker: Watched<Socket>,
        remotes: Vec<Watched<Socket>>,
        others: VecDeque<SocketAddr>,
    },
    Joined(Joint),
    Over,
}

impl Proxy {
    pub fn new(scope: Scope, requests: OwnedFd, hosts: Vec<String>) -> io::Result<Self> {
        let requests = Socket::from(requests);
        rustix::io::ioctl_fionbio(&requests, true)?;
        let (requests, looked_up) = (Some(scope.watch(requests, Interest::READ)?), scope.listen());
        let pause = scope.timer();
        let hosts = hosts.iter().map(|host| host.to_ascii_lowercase()).collect();
        Ok(Self {
            scope,
            requests,
            hosts,
            connections: Vec::new(),
            lookups: Arc::new(Mutex::new(Lookups::new())),
            looked_up,
            last: 0,
            minute: None,
            pause,
            opened: 0,
            messages: 0,
        })
    }

    pub fn happened(&mut self, key: Key, what: What) {
        if self.requests.as_ref().is_some_and(|requests| requests.key() == key) {
            return self.read_request();
        }
        if self.pause.key() == key {
            return self.listen(Interest::READ);
        }
        if self.looked_up.key() == key {
            self.looked_up.heard();
            let found = std::mem::take(&mut self.lookups.lock().unwrap_or_else(PoisonError::into_inner).found);
            for (number, found) in found {
                if let Some(at) = self.connections.iter().position(|connection| connection.number == number) {
                    self.connections[at].looked_up(&self.scope, found);
                    self.settle(at);
                }
            }
            return;
        }
        let Some(at) = self.connections.iter().position(|connection| connection.has(key)) else { return };
        let connection = &mut self.connections[at];
        if let Some(host) = connection.happened(&self.scope, &self.hosts, key, what)
            && add_lookup(&self.lookups, self.looked_up.teller(), connection.number, host).is_err()
        {
            connection.refuse(BAD_GATEWAY);
        }
        self.settle(at);
    }

    fn settle(&mut self, at: usize) {
        if self.connections[at].has_files {
            return self.end();
        }
        if matches!(self.connections[at].state, State::Over) {
            let number = self.connections.swap_remove(at).number;
            // Only what is being looked up now can't be called off.
            self.lookups.lock().unwrap_or_else(PoisonError::into_inner).names.retain(|(of, _)| *of != number);
        }
    }

    /// For a worker that does what none does by mistake.
    fn end(&mut self) {
        self.requests = None;
        self.connections.clear();
        self.lookups.lock().unwrap_or_else(PoisonError::into_inner).names.clear();
    }

    fn listen(&mut self, interest: Interest) {
        if let Some(requests) = &mut self.requests
            && requests.wait_for(interest).is_err()
        {
            self.requests = None;
        }
    }

    fn read_request(&mut self) {
        let Some(requests) = &self.requests else { return };
        match requests.read(&mut [0]) {
            Ok(_) => {}
            Err(Unread::NotYet) => return,
            Err(Unread::Gone) => return self.requests = None,
            Err(Unread::Files) => return self.end(),
        }
        let now = Instant::now();
        if self.minute.is_none_or(|start| now - start >= MINUTE) {
            (self.minute, self.opened, self.messages) = (Some(now), 0, 0);
        }
        // Each byte is one wakeup of the shell. A worker that sends far more of them than it may open connections is not
        // opening connections.
        self.messages += 1;
        if self.messages > MAX_CONNECTIONS_PER_MINUTE * 4 {
            return self.requests = None;
        }
        // No more connections than a plugin has use for. One over that is answered with no socket.
        let allowed = self.connections.len() < MAX_CONNECTIONS && files_left();
        let made = if allowed { self.connection() } else { Err(io::ErrorKind::QuotaExceeded.into()) };
        let (connection, theirs) = made.map_or((None, None), |(connection, theirs)| (Some(connection), Some(theirs)));
        if !answer(&**requests, theirs.as_ref()) {
            return self.requests = None;
        }
        if let Some(connection) = connection {
            self.last = connection.number;
            self.opened += 1;
            self.connections.push(connection);
            if self.opened == MAX_CONNECTIONS_PER_MINUTE {
                self.listen(Interest::NONE);
                self.pause.set(self.minute.map(|start| start + MINUTE));
            }
        }
    }

    /// A new one, and the worker's end of it.
    fn connection(&self) -> io::Result<(Connection, OwnedFd)> {
        let (ours, theirs) = socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None)?;
        // Of this end only.
        rustix::io::ioctl_fionbio(&ours, true)?;
        let worker = self.scope.watch(ours.into(), Interest::READ)?;
        let mut deadline = self.scope.timer();
        let setup_ends = Instant::now() + SETUP_TIMEOUT;
        deadline.set(Some(setup_ends));
        let state = State::Asking { worker, request: Vec::new() };
        Ok((Connection { number: self.last + 1, state, deadline, setup_ends, has_files: false }, theirs))
    }
}

/// Answers a request for a connection, or says that there is none. False if the worker doesn't take it.
fn answer(requests: impl AsFd, socket: Option<&OwnedFd>) -> bool {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut with = SendAncillaryBuffer::new(&mut space);
    let socket = socket.map(|socket| [socket.as_fd()]);
    if let Some(socket) = &socket {
        with.push(SendAncillaryMessage::ScmRights(socket));
    }
    let flags = SendFlags::DONTWAIT | SendFlags::NOSIGNAL;
    retry_on_intr(|| sendmsg(&requests, &[IoSlice::new(&[0])], &mut with, flags)) == Ok(1)
}

impl Connection {
    fn has(&self, key: Key) -> bool {
        self.deadline.key() == key
            || match &self.state {
                State::Asking { worker, .. } | State::LookingUp { worker } => worker.key() == key,
                State::Connecting { worker, remotes, .. } => {
                    worker.key() == key || remotes.iter().any(|remote| remote.key() == key)
                }
                State::Joined(joint) => joint.has(key),
                State::Over => false,
            }
    }

    /// Ends it with an answer, if it wasn't joined yet.
    fn refuse(&mut self, status: &str) {
        let state = std::mem::replace(&mut self.state, State::Over);
        if let State::Asking { worker, .. } | State::LookingUp { worker } | State::Connecting { worker, .. } = state {
            let text = format!("HTTP/1.1 {status}\r\nConnection: close\r\n\r\n");
            // It is the first that is sent, and there is room for it.
            let _ = send(&*worker, text.as_bytes(), SendFlags::NOSIGNAL);
        }
    }

    /// With the host that is to be looked up, if it comes to that.
    fn happened(&mut self, scope: &Scope, hosts: &[String], key: Key, what: What) -> Option<String> {
        let is_late = key == self.deadline.key();
        match std::mem::replace(&mut self.state, State::Over) {
            State::Connecting { worker, remotes, others } if is_late && Instant::now() < self.setup_ends => {
                self.connect(scope, worker, remotes, others)
            }
            state if is_late => {
                self.state = state;
                self.refuse(BAD_GATEWAY);
            }
            State::Asking { worker, request } => return self.read_request(worker, request, hosts),
            State::Connecting { worker, mut remotes, others } => {
                // Otherwise the worker has closed its end.
                if let Some(at) = remotes.iter().position(|remote| remote.key() == key) {
                    let remote = remotes.swap_remove(at);
                    // Said once, with the first that happens to it.
                    match sockopt::socket_error(&*remote) {
                        Ok(Ok(())) => self.join(worker, remote),
                        _ => self.connect(scope, worker, remotes, others),
                    }
                }
            }
            State::Joined(mut joint) => match joint.happened(key, what) {
                Ok(()) => {
                    self.state = State::Joined(joint);
                    self.deadline.set(Some(Instant::now() + IDLE_TIMEOUT));
                }
                Err(error) => self.has_files = error == Unread::Files,
            },
            // Only waited for until the worker has closed its end.
            _ => {}
        }
        None
    }

    fn read_request(&mut self, mut worker: Watched<Socket>, mut request: Vec<u8>, hosts: &[String]) -> Option<String> {
        let mut bytes = [0; MAX_REQUEST];
        let room = MAX_REQUEST - request.len();
        match worker.read(&mut bytes[..room]) {
            Ok(count) => request.extend(&bytes[..count]),
            Err(Unread::NotYet) => {}
            Err(error) => {
                self.has_files = error == Unread::Files;
                return None;
            }
        }
        let end = request.windows(4).position(|part| part == b"\r\n\r\n");
        let (connect, is_all, is_full) =
            (parse_connect(&request), end == request.len().checked_sub(4), request.len() >= MAX_REQUEST);
        // What else arrives before the answer waits in the socket.
        let interest = if end.is_some() { Interest::END } else { Interest::READ };
        if worker.wait_for(interest).is_err() {
            return None;
        }
        self.state = State::Asking { worker, request };
        let refused = match connect {
            _ if end.is_none() && is_full => "431 Request Header Fields Too Large",
            _ if end.is_none() => return None,
            None => "405 Method Not Allowed",
            // A client that speaks before it is told to would have that lost here.
            _ if !is_all => "400 Bad Request",
            Some((host, HTTPS_PORT)) if host_allowed(&host, hosts) => {
                if let State::Asking { worker, .. } = std::mem::replace(&mut self.state, State::Over) {
                    self.state = State::LookingUp { worker };
                }
                return Some(host);
            }
            _ => FORBIDDEN,
        };
        self.refuse(refused);
        None
    }

    fn looked_up(&mut self, scope: &Scope, found: Result<VecDeque<SocketAddr>, &'static str>) {
        match (std::mem::replace(&mut self.state, State::Over), found) {
            // The addresses that were checked, not the name looked up a second time.
            (State::LookingUp { worker }, Ok(addresses)) => self.connect(scope, worker, Vec::new(), addresses),
            (state, Err(status)) => {
                self.state = state;
                self.refuse(status);
            }
            _ => {}
        }
    }

    /// Tries the next of these addresses, besides those that haven't answered yet. They were checked.
    fn connect(
        &mut self,
        scope: &Scope,
        worker: Watched<Socket>,
        mut remotes: Vec<Watched<Socket>>,
        mut others: VecDeque<SocketAddr>,
    ) {
        while (remotes.is_empty() || files_left())
            && let Some(address) = others.pop_front()
        {
            if let Ok(remote) = begin(scope, address) {
                remotes.push(remote);
                break;
            }
        }
        if remotes.is_empty() {
            self.state = State::LookingUp { worker };
            return self.refuse(BAD_GATEWAY);
        }
        let next = Instant::now() + ADDRESS_TIMEOUT;
        self.deadline.set(Some(if others.is_empty() { self.setup_ends } else { next.min(self.setup_ends) }));
        self.state = State::Connecting { worker, remotes, others };
    }

    fn join(&mut self, worker: Watched<Socket>, remote: Watched<Socket>) {
        let _ = sockopt::set_tcp_nodelay(&*remote, true);
        let mut joint = Joint([Side::new(worker), Side::new(remote)]);
        joint.0[0].waiting.extend(b"HTTP/1.1 200 Connection established\r\n\r\n");
        joint.0[0].take();
        if joint.update() {
            self.state = State::Joined(joint);
            self.deadline.set(Some(Instant::now() + IDLE_TIMEOUT));
        }
    }
}

/// Connects without waiting for it. It can be written to once it is, or has failed.
fn begin(scope: &Scope, address: SocketAddr) -> io::Result<Watched<Socket>> {
    let family = if address.is_ipv4() { AddressFamily::INET } else { AddressFamily::INET6 };
    let remote = socket_with(family, SocketType::STREAM, SocketFlags::CLOEXEC | SocketFlags::NONBLOCK, None)?;
    match connect(&remote, &address) {
        Ok(()) | Err(Errno::INPROGRESS) => scope.watch(remote.into(), Interest::WRITE),
        Err(error) => Err(error.into()),
    }
}

/// The worker's end: a listener on its own loopback, and a pipe for each connection between that and the shell.
pub struct ProxyRelay {
    scope: Scope,
    listener: Option<Watched<TcpListener>>,
    requests: Option<Watched<Socket>>,
    /// Given up to take a connection, and close it, when there are too many files open.
    spare: Option<OwnedFd>,
    /// The ones that wait for the shell's answer, in the order it was asked.
    waiting: VecDeque<OwnedFd>,
    joined: Vec<Joint>,
}

impl ProxyRelay {
    pub fn new(scope: Scope, listener: TcpListener, requests: OwnedFd) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        rustix::io::ioctl_fionbio(&requests, true)?;
        let spare = Some(requests.try_clone()?);
        let listener = Some(scope.watch(listener, Interest::READ)?);
        let requests = Some(scope.watch(Socket::from(requests), Interest::READ)?);
        Ok(Self { scope, listener, requests, spare, waiting: VecDeque::new(), joined: Vec::new() })
    }

    pub fn happened(&mut self, key: Key, what: What) {
        if self.listener.as_ref().is_some_and(|listener| listener.key() == key) {
            self.accept();
        } else if self.requests.as_ref().is_some_and(|requests| requests.key() == key) {
            self.read_answer();
        } else if let Some(at) = self.joined.iter().position(|joint| joint.has(key))
            && self.joined[at].happened(key, what).is_err()
        {
            self.joined.swap_remove(at);
        }
        // A client that isn't taken waits, as one of a busy server does.
        let is_full = self.waiting.len() + self.joined.len() >= AT_ONCE;
        if let Some(listener) = &mut self.listener
            && listener.wait_for(if is_full { Interest::NONE } else { Interest::READ }).is_err()
        {
            self.listener = None;
        }
    }

    fn accept(&mut self) {
        let Some(listener) = &self.listener else { return };
        let accept = || retry_on_intr(|| accept_with(&**listener, SocketFlags::CLOEXEC | SocketFlags::NONBLOCK));
        match accept() {
            Ok(client) => {
                // Without an answer to come, it is closed.
                let Some(requests) = &self.requests else { return };
                if send(&**requests, &[0], SendFlags::NOSIGNAL) == Ok(1) {
                    self.waiting.push_back(client);
                }
            }
            Err(Errno::MFILE | Errno::NFILE) if self.spare.take().is_some() => {
                drop(accept());
                self.spare = self.requests.as_ref().and_then(|requests| requests.as_fd().try_clone_to_owned().ok());
            }
            Err(Errno::MFILE | Errno::NFILE | Errno::NOMEM | Errno::NOBUFS) => self.listener = None,
            Err(_) => {}
        }
    }

    fn read_answer(&mut self) {
        let Some(requests) = &self.requests else { return };
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut with = RecvAncillaryBuffer::new(&mut space);
        let got = retry_on_intr(|| {
            recvmsg(
                &**requests,
                &mut [IoSliceMut::new(&mut [0])],
                &mut with,
                RecvFlags::DONTWAIT | RecvFlags::CMSG_CLOEXEC,
            )
        });
        match got {
            Ok(got) if got.bytes > 0 => {}
            Err(Errno::AGAIN) => return,
            _ => {
                // The shell answers no more.
                self.requests = None;
                self.waiting.clear();
                return;
            }
        }
        let socket = with.drain().find_map(|message| match message {
            RecvAncillaryMessage::ScmRights(mut files) => files.next(),
            _ => None,
        });
        // One without the other is closed.
        if let (Some(client), Some(shell)) = (self.waiting.pop_front(), socket) {
            let _ = sockopt::set_tcp_nodelay(&client, true);
            let _ = rustix::io::ioctl_fionbio(&shell, true);
            let watch = |file: OwnedFd| self.scope.watch(file.into(), Interest::READ).map(Side::new);
            if let (Ok(client), Ok(shell)) = (watch(client), watch(shell)) {
                self.joined.push(Joint([client, shell]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::os::unix::net::UnixStream;

    use super::*;
    use crate::reactor::{Owner, Reactor};
    use crate::socket::tests::{at_once, send_with, slow_file};

    fn names(hosts: &[&str]) -> Vec<String> {
        hosts.iter().map(|&host| host.to_owned()).collect()
    }

    fn address(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn only_listed_hosts_are_reached() {
        let listed = names(&["api.example.com", "*.cdn.example.com"]);
        for host in ["api.example.com", "a.cdn.example.com", "a.b.cdn.example.com"] {
            assert!(host_allowed(host, &listed), "{host}");
        }
        // Not the parent, not look-alikes.
        for host in ["cdn.example.com", "evilcdn.example.com", "example.com", "api.example.com.evil.net", ""] {
            assert!(!host_allowed(host, &listed), "{host}");
        }
        // Any name, but no address and no local name.
        let every = names(&["*"]);
        assert!(host_allowed("anything.example.net", &every));
        for host in [
            "127.0.0.1",
            "192.168.1.1",
            "localhost",
            "a.localhost",
            "printer.local",
            "router.lan",
            "nodots",
            "[::1]",
            "exa mple.com",
            "example.com.",
            "example.com\0",
            "ex\u{e4}mple.com",
        ] {
            assert!(!host_allowed(host, &every), "{host}");
        }
    }

    #[test]
    fn nothing_but_connect_is_taken() {
        let parsed = parse_connect(b"CONNECT Api.Example.com:443 HTTP/1.1\r\nHost: x\r\n\r\n");
        assert_eq!(parsed, Some(("api.example.com".into(), 443)));
        assert_eq!(parse_connect(b"CONNECT example.com:8443 HTTP/1.0\r\n\r\n"), Some(("example.com".into(), 8443)));
        // Anything else would have the shell make the request itself.
        for request in [
            "GET http://example.com/ HTTP/1.1\r\n\r\n",
            "CONNECT example.com HTTP/1.1\r\n\r\n",
            "CONNECT :443 HTTP/1.1\r\n\r\n",
            "CONNECT example.com:0 HTTP/1.1\r\n\r\n",
            "CONNECT example.com:+443 HTTP/1.1\r\n\r\n",
            "CONNECT example.com:70000 HTTP/1.1\r\n\r\n",
            "CONNECT example.com:443 SPDY/3\r\n\r\n",
            "CONNECT example.com:443 HTTP/1.1",
            "CONNECT  example.com:443 HTTP/1.1\r\n\r\n",
        ] {
            assert_eq!(parse_connect(request.as_bytes()), None, "{request}");
        }
    }

    #[test]
    fn nothing_of_this_machine_or_its_networks_is_reached() {
        for text in [
            "93.184.216.34",
            "8.8.8.8",
            "::ffff:8.8.8.8",
            "2606:2800:220:1:248:1893:25c8:1946",
            // Next to the private ranges, not in them.
            "172.32.0.1",
            "100.128.0.1",
        ] {
            assert!(is_public_address(address(text)), "{text}");
        }
        for text in [
            "127.0.0.1",
            "127.8.9.1",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fc00::1",
            "fd12:3456::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.1.1",
            "::127.0.0.1",
            "::ffff:0:127.0.0.1",
            "100::1",
            "4000::1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
            "fec0::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "2001:db8::1",
        ] {
            assert!(!is_public_address(address(text)), "{text}");
        }
        // With IPv6 a printer at home has an address on the internet.
        let own = [
            (address("2a02:8108:1:2200::10"), 64),
            // From DHCP, which says nothing of the network.
            (address("2a02:8108:7:100::5"), 128),
            (address("203.0.113.20"), 28),
        ];
        for text in [
            "2a02:8108:1:2200::10",
            "2a02:8108:1:2200::99",
            // Another network of the same home.
            "2a02:8108:1:22ff::1",
            "2a02:8108:7:100::1",
            "203.0.113.17",
            "::ffff:203.0.113.17",
        ] {
            assert!(is_nearby_address(address(text), &own), "{text}");
        }
        for text in ["2a02:8108:1:2300::1", "2606:2800:220:1::1", "203.0.113.40"] {
            assert!(!is_nearby_address(address(text), &own), "{text}");
        }
        // Where a network has no IPv4, its gateway stands for each address of that.
        assert!(is_outside(address("64:ff9b::93.184.215.14"), &own));
        for text in ["64:ff9b::127.0.0.1", "64:ff9b::192.168.1.1", "64:ff9b::203.0.113.17", "64:ff9b:1::1.1.1.1"] {
            assert!(!is_outside(address(text), &own), "{text}");
        }
        assert!(own_addresses().unwrap().contains(&(address("127.0.0.1"), 8)));
    }

    /// The shell's proxy, and the worker's end of it if that is there too.
    struct Setting {
        reactor: Reactor,
        proxy: Proxy,
        relay: Option<ProxyRelay>,
        requests: OwnedFd,
    }

    fn setting(hosts: &[&str]) -> Setting {
        let reactor = Reactor::new().unwrap();
        let (ours, requests) = socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None).unwrap();
        let proxy = Proxy::new(reactor.scope(Owner { worker: 1, part: 0 }), ours, names(hosts)).unwrap();
        Setting { reactor, proxy, relay: None, requests }
    }

    impl Setting {
        /// Looks after both ends while a worker, or a server, does something and waits for it.
        fn during<T: Send>(&mut self, act: impl FnOnce() -> T + Send) -> T {
            let done = self.reactor.scope(Owner { worker: 2, part: 9 }).listen();
            let teller = done.teller();
            let mut limit = self.reactor.scope(Owner { worker: 2, part: 9 }).timer();
            limit.set(Some(Instant::now() + Duration::from_secs(20)));
            thread::scope(|scope| {
                let acting = scope.spawn(move || {
                    let result = act();
                    teller.tell();
                    result
                });
                loop {
                    let happened = self.reactor.wait().unwrap();
                    assert!(happened.key != limit.key(), "it takes too long");
                    if happened.key == done.key() {
                        return acting.join().unwrap();
                    }
                    match &mut self.relay {
                        Some(relay) if happened.owner.part == 1 => relay.happened(happened.key, happened.what),
                        _ => self.proxy.happened(happened.key, happened.what),
                    }
                }
            })
        }

        /// As if the last connection had named a host with these.
        fn found(&mut self, addresses: VecDeque<SocketAddr>) {
            let connection = self.proxy.connections.last_mut().unwrap();
            let State::Asking { worker, .. } = std::mem::replace(&mut connection.state, State::Over) else { panic!() };
            connection.state = State::LookingUp { worker };
            connection.looked_up(&self.proxy.scope, Ok(addresses));
        }

        /// What the shell answers a request with.
        fn ask(&mut self) -> Option<UnixStream> {
            let requests = self.requests.try_clone().unwrap();
            self.during(move || {
                send(&requests, &[0], SendFlags::empty()).unwrap();
                answer_of(&requests)
            })
        }
    }

    fn answer_of(requests: &OwnedFd) -> Option<UnixStream> {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut with = RecvAncillaryBuffer::new(&mut space);
        let got = recvmsg(requests, &mut [IoSliceMut::new(&mut [0])], &mut with, RecvFlags::CMSG_CLOEXEC).unwrap();
        assert_eq!(got.bytes, 1);
        let RecvAncillaryMessage::ScmRights(mut files) = with.drain().next()? else { return None };
        files.next().map(UnixStream::from)
    }

    /// An address that refuses, for as long as the socket is kept.
    fn nobody() -> (OwnedFd, SocketAddr) {
        let socket = rustix::net::socket(AddressFamily::INET, SocketType::STREAM, None).unwrap();
        rustix::net::bind(&socket, &SocketAddr::from(([127, 0, 0, 1], 0))).unwrap();
        let at = rustix::net::getsockname(&socket).unwrap().try_into().unwrap();
        (socket, at)
    }

    /// Everything up to the end of the connection.
    fn read_all(mut from: impl Read) -> Vec<u8> {
        let mut all = Vec::new();
        // What the other side hadn't read makes the end an error.
        let _ = from.read_to_end(&mut all);
        all
    }

    #[test]
    fn a_worker_that_sends_files_is_cut_off() {
        // With the request for a connection, or over one.
        for over_one in [false, true] {
            let mut setting = setting(&["example.com"]);
            let sockets = [setting.ask().unwrap(), setting.ask().unwrap()];
            let (_other, file) = slow_file();
            let to = if over_one { sockets[0].as_fd() } else { setting.requests.as_fd() };
            send_with(to, b"x", file);
            at_once(|| setting.during(|| sockets.iter().for_each(|socket| assert!(read_all(socket).is_empty()))));
            assert!(setting.proxy.requests.is_none());
        }
    }

    #[test]
    fn a_worker_cannot_make_the_sockets_of_the_shell_wait() {
        let mut setting = setting(&["example.com"]);
        let socket = setting.ask().unwrap();
        socket.set_nonblocking(false).unwrap();
        let State::Asking { worker, .. } = &setting.proxy.connections[0].state else { panic!() };
        assert!(rustix::fs::fcntl_getfl(&**worker).unwrap().contains(rustix::fs::OFlags::NONBLOCK));
    }

    #[test]
    fn what_is_not_allowed_is_refused_with_a_reason() {
        let connect = "CONNECT listed.invalid:443 HTTP/1.1\r\n";
        for (request, status) in [
            ("GET / HTTP/1.1\r\n\r\n".to_owned(), "405"),
            ("CONNECT other.invalid:443 HTTP/1.1\r\n\r\n".to_owned(), "403"),
            ("CONNECT listed.invalid:8443 HTTP/1.1\r\n\r\n".to_owned(), "403"),
            (format!("{connect}\r\nhello"), "400"),
            (format!("{connect}X: {}", "x".repeat(4096)), "431"),
            // No such name.
            (format!("{connect}\r\n"), "502"),
        ] {
            let mut setting = setting(&["listed.invalid"]);
            let mut socket = setting.ask().unwrap();
            let answer = setting.during(|| {
                socket.write_all(request.as_bytes()).unwrap();
                read_all(&socket)
            });
            assert!(answer.starts_with(format!("HTTP/1.1 {status} ").as_bytes()), "{request}: {answer:?}");
            assert!(setting.proxy.connections.is_empty());
        }
    }

    #[test]
    fn a_worker_has_only_so_many_connections() {
        let mut setting = setting(&["example.com"]);
        let mut open: Vec<_> = (0..MAX_CONNECTIONS + 6).map(|_| setting.ask()).collect();
        assert!(open.iter().enumerate().all(|(at, socket)| socket.is_some() == (at < MAX_CONNECTIONS)));
        open.truncate(MAX_CONNECTIONS - 1);
        while setting.proxy.connections.len() == MAX_CONNECTIONS {
            let happened = setting.reactor.wait().unwrap();
            setting.proxy.happened(happened.key, happened.what);
        }
        assert!(setting.ask().is_some());

        // One that reads none of the answers is cut off.
        let requests = setting.requests.try_clone().unwrap();
        setting.during(move || while send(&requests, &[0; 100], SendFlags::NOSIGNAL).is_ok() {});
        assert!(setting.proxy.requests.is_none());

        // So is one that reads them and asks far more often than it gets any.
        let mut setting = self::setting(&["example.com"]);
        let asked = MAX_CONNECTIONS_PER_MINUTE * 4;
        let open: Vec<_> = (0..asked).filter_map(|_| setting.ask()).collect();
        assert_eq!(open.len(), MAX_CONNECTIONS);
        send(&setting.requests, &[0], SendFlags::empty()).unwrap();
        let requests = setting.requests.try_clone().unwrap();
        assert_eq!(setting.during(move || recv(&requests, &mut [0; 1][..], RecvFlags::empty()).unwrap().0), 0);
    }

    #[test]
    fn a_busy_worker_waits_for_the_next_minute() {
        let mut setting = setting(&["example.com"]);
        while setting.proxy.opened < MAX_CONNECTIONS_PER_MINUTE {
            setting.ask();
        }
        let requests = setting.requests.try_clone().unwrap();
        send(&requests, &[0], SendFlags::empty()).unwrap();
        setting.during(|| thread::sleep(Duration::from_millis(100)));
        assert_eq!(recv(&requests, &mut [0; 1][..], RecvFlags::DONTWAIT), Err(Errno::AGAIN));
        setting.proxy.minute = Some(Instant::now() - MINUTE);
        setting.proxy.pause.set(Some(Instant::now()));
        assert!(setting.during(move || answer_of(&requests)).is_some());
    }

    #[test]
    fn names_that_take_long_are_not_gathered_by_workers_that_come_and_go() {
        static HELPERS: AtomicUsize = AtomicUsize::new(0);
        static ASKED: AtomicUsize = AtomicUsize::new(0);
        static ANSWERS: Mutex<()> = Mutex::new(());
        fn wait_for(count: &AtomicUsize, number: usize) {
            let end = Instant::now() + Duration::from_secs(20);
            while count.load(Relaxed) != number {
                assert!(Instant::now() < end, "{} instead of {number}", count.load(Relaxed));
                thread::sleep(Duration::from_millis(1));
            }
        }
        let worker = || {
            let mut setting = setting(&["example.com"]);
            let mut lookups = setting.proxy.lookups.lock().unwrap();
            lookups.helpers = &HELPERS;
            lookups.look_up = |_| {
                ASKED.fetch_add(1, Relaxed);
                let _answer = ANSWERS.lock().unwrap();
                Err(FORBIDDEN)
            };
            drop(lookups);
            let open = [(); 3].map(|()| {
                let mut socket = setting.ask().unwrap();
                socket.write_all(b"CONNECT example.com:443 HTTP/1.1\r\n\r\n").unwrap();
                socket
            });
            while setting.proxy.connections.iter().any(|one| matches!(one.state, State::Asking { .. })) {
                let happened = setting.reactor.wait().unwrap();
                setting.proxy.happened(happened.key, happened.what);
            }
            (setting, open)
        };

        let no_answers = ANSWERS.lock().unwrap();
        for number in 1..=MAX_HELPERS {
            let worker = worker();
            wait_for(&ASKED, number);
            drop(worker);
        }
        let (_, open) = worker();
        assert!(read_all(&open[0]).starts_with(b"HTTP/1.1 502 "));
        drop(no_answers);
        wait_for(&HELPERS, 0);
        // What the workers that are gone had asked besides isn't looked up any more.
        assert_eq!(ASKED.load(Relaxed), MAX_HELPERS);
        let (mut setting, open) = worker();
        assert!(setting.during(move || read_all(&open[2])).starts_with(b"HTTP/1.1 403 "));
    }

    #[test]
    fn a_client_in_the_sandbox_gets_the_answers_of_the_shell() {
        let mut setting = setting(&["example.com"]);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let scope = setting.reactor.scope(Owner { worker: 1, part: 1 });
        setting.relay = Some(ProxyRelay::new(scope, listener, setting.requests.try_clone().unwrap()).unwrap());
        setting.during(|| {
            let mut clients = [(); 4].map(|()| TcpStream::connect(at).unwrap());
            for client in &mut clients {
                client.write_all(b"CONNECT other.example.org:443 HTTP/1.1\r\n\r\n").unwrap();
            }
            for client in clients {
                assert!(read_all(client).starts_with(b"HTTP/1.1 403 "));
            }
        });
        assert!(setting.relay.as_ref().unwrap().joined.is_empty());
        // One too many waits until another is gone.
        let mut others: Vec<_> = (0..AT_ONCE).map(|_| TcpStream::connect(at).unwrap()).collect();
        let mut client = TcpStream::connect(at).unwrap();
        client.write_all(b"CONNECT other.example.org:443 HTTP/1.1\r\n\r\n").unwrap();
        while setting.relay.as_ref().unwrap().joined.len() < AT_ONCE {
            setting.during(|| ());
        }
        setting.during(|| {
            client.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
            assert_eq!(client.read(&mut [0]).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        });
        let relay = setting.relay.as_ref().unwrap();
        assert_eq!((relay.joined.len(), relay.waiting.len()), (AT_ONCE, 0));
        setting.during(|| {
            others.pop();
            client.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            assert!(read_all(client).starts_with(b"HTTP/1.1 403 "));
        });
        // Without the shell they end, and don't wait.
        let (mut shell, kept) = UnixStream::pair().unwrap();
        setting.relay = None;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap();
        let scope = setting.reactor.scope(Owner { worker: 1, part: 1 });
        setting.relay = Some(ProxyRelay::new(scope, listener, kept.into()).unwrap());
        let answer = setting.during(move || {
            let client = TcpStream::connect(at).unwrap();
            shell.read_exact(&mut [0]).unwrap();
            drop(shell);
            read_all(client)
        });
        assert!(answer.is_empty());
    }

    /// A server may close as soon as it has sent its answer, long before a slow worker has read it.
    #[test]
    fn all_that_was_sent_arrives_after_the_far_end_has_closed() {
        let mut setting = setting(&[]);
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let (sent, asked) = (vec![b'x'; 3 << 20], vec![b'y'; 2 << 20]);
        // The first has nobody at it, so the next is tried.
        let (_kept, nobody) = nobody();
        let addresses = VecDeque::from([nobody, server.local_addr().unwrap()]);
        let mut socket = setting.ask().unwrap();
        setting.found(addresses);
        let answer = setting.during(|| {
            thread::scope(|scope| {
                scope.spawn(|| {
                    let (mut client, _) = server.accept().unwrap();
                    let mut got = vec![0; asked.len()];
                    client.read_exact(&mut got).unwrap();
                    assert!(got == asked);
                    client.write_all(&sent).unwrap();
                });
                let mut head = [0; 39];
                socket.read_exact(&mut head).unwrap();
                assert!(head.starts_with(b"HTTP/1.1 200 ") && head.ends_with(b"\r\n\r\n"));
                socket.write_all(&asked).unwrap();
                thread::sleep(Duration::from_millis(300));
                read_all(&socket)
            })
        });
        assert!(answer == sent, "{} bytes", answer.len());
        assert!(setting.proxy.connections.is_empty());

        let socket = setting.ask().unwrap();
        setting.found(VecDeque::from([nobody]));
        assert!(setting.during(|| read_all(&socket)).starts_with(b"HTTP/1.1 502 "));
    }

    /// Somebody who doesn't answer, like a network that drops what is sent to it, for as long as what waits isn't taken.
    fn silent() -> (TcpListener, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        rustix::net::listen(&listener, 0).unwrap();
        let waiting = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        (listener, waiting)
    }

    #[test]
    fn an_address_that_does_not_answer_leaves_time_for_the_others() {
        let mut setting = setting(&[]);
        let (silent, _waiting) = silent();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = |listener: &TcpListener| listener.local_addr().unwrap();
        let answer = |setting: &mut Setting, socket: &mut UnixStream| {
            socket.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
            setting.during(|| {
                let mut head = [0; 12];
                socket.read_exact(&mut head).map(|()| String::from_utf8_lossy(&head).into_owned()).unwrap_or_default()
            })
        };
        let mut socket = setting.ask().unwrap();
        setting.found([at(&silent), at(&server)].into());
        assert_eq!(answer(&mut setting, &mut socket), "HTTP/1.1 200");

        // One that is only slow is still waited for once the others have failed.
        setting.proxy.connections.clear();
        let (_kept, nobody) = nobody();
        let mut socket = setting.ask().unwrap();
        setting.found([at(&silent), nobody].into());
        let late = setting.proxy.connections[0].deadline.key();
        setting.proxy.happened(late, What::Due);
        silent.accept().unwrap();
        assert_eq!(answer(&mut setting, &mut socket), "HTTP/1.1 200");
    }

    #[test]
    fn a_worker_hears_of_a_host_that_does_not_answer() {
        let mut setting = setting(&[]);
        let (silent, _waiting) = silent();
        let socket = setting.ask().unwrap();
        setting.found([silent.local_addr().unwrap()].into());
        let connection = &mut setting.proxy.connections[0];
        connection.setup_ends = Instant::now();
        let late = connection.deadline.key();
        setting.proxy.happened(late, What::Due);
        assert!(setting.proxy.connections.is_empty());
        assert!(read_all(&socket).starts_with(b"HTTP/1.1 502 "));
    }

    #[test]
    fn both_kinds_of_addresses_are_tried_by_turns() {
        let at = |text: &str| text.parse::<SocketAddr>().unwrap();
        let [a, b] = ["[2001:db8::1]:443", "[2001:db8::2]:443"].map(at);
        let [c, d] = ["192.0.2.1:443", "192.0.2.2:443"].map(at);
        for found in [[a, b, c, d], [a, c, d, b]] {
            assert_eq!(in_turns(found.into()), [a, c, b, d]);
        }
        assert_eq!(in_turns([c, a, b, d].into()), [c, a, d, b]);
    }

    #[test]
    fn a_host_on_the_internet_is_reached() {
        if std::env::var_os("DUX_TEST_INTERNET").is_none() {
            return;
        }
        let mut setting = setting(&["example.com"]);
        let mut socket = setting.ask().unwrap();
        let answer = setting.during(|| {
            socket.write_all(b"CONNECT example.com:443 HTTP/1.1\r\n\r\n").unwrap();
            let mut head = [0; 12];
            socket.read_exact(&mut head).unwrap();
            head
        });
        assert_eq!(&answer, b"HTTP/1.1 200");
    }
}
