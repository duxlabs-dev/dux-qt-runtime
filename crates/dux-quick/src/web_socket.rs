//! `QtWebSockets`: a thread for each connection, which sleeps until the peer or the document has something to say.
use crate::drag::texts;
use crate::worker::{self, Target};
use base64::Engine as _;
use dux_engine::{Engine, Native, Obj, Slot, Value, builtin::QT_OBJECT, class};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustls::pki_types::ServerName;
use std::cell::{Cell, RefCell};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::http::{HeaderValue, StatusCode};
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};
use url::Url;

const PROTOCOL: &str = "Sec-WebSocket-Protocol";
const PATIENCE: Duration = Duration::from_secs(30);

class! {
    pub SOCKET "QQmlWebSocket": QT_OBJECT, mod socket {
        state: |_| Rc::new(Socket::default());
        tells: true;
        props {
            URL "url": Ty::Url;
            PROTOCOLS "requestedSubprotocols": Ty::Array;
            STATUS "status": Ty::Enum("Status"), flag::READONLY => Def::Num(3.);
            ERROR "errorString": Ty::String, flag::READONLY => Def::Str("QQmlWebSocket is not ready.");
            ACTIVE "active": Ty::Bool;
            NEGOTIATED "negotiatedSubprotocol": Ty::String, flag::READONLY;
        }
        signals {
            TEXT "textMessageReceived"("message");
            BINARY "binaryMessageReceived"("message");
            PONG "pong"("elapsedTime", "payload");
            STATUS_CHANGED "statusChanged"("status");
            ACTIVE_CHANGED "activeChanged"("isActive");
            ERROR_CHANGED "errorStringChanged"("errorString");
        }
        methods {
            "sendTextMessage(QString)" => |o, a| {
                let text = a.first().map(Value::text).unwrap_or_default();
                Ok(say(o, text.len(), Say::Text(text.to_string())))
            };
            "sendBinaryMessage(QByteArray)" => |o, a| {
                let bytes = bytes(o, a.first());
                Ok(say(o, bytes.len(), Say::Binary(bytes)))
            };
            "ping(QByteArray)()" => |o, a| {
                let payload = bytes(o, a.first());
                if let Some(link) = &*state(o).link.borrow() {
                    link.say(Say::Ping(payload))
                }
                Ok(Value::Undefined)
            };
        }
        enums { "Status" { Connecting = 0, Open = 1, Closing = 2, Closed = 3, Error = 4 } }
    }
}
class! {
    pub SERVER "QQmlWebSocketServer": QT_OBJECT, mod server {
        state: |_| Rc::new(Server::default());
        tells: true;
        props {
            URL "url": Ty::Url, flag::READONLY | flag::COMPUTED;
            HOST "host": Ty::String => Def::Str("127.0.0.1");
            PORT "port": Ty::Int;
            NAME "name": Ty::String;
            PROTOCOLS "supportedSubprotocols": Ty::Array;
            ERROR "errorString": Ty::String, flag::READONLY;
            LISTEN "listen": Ty::Bool;
            ACCEPT "accept": Ty::Bool => Def::Bool(true);
        }
        signals {
            CONNECTED "clientConnected"("webSocket");
            URL_CHANGED "urlChanged"("url");
            HOST_CHANGED "hostChanged"("host");
            PORT_CHANGED "portChanged"("port");
            NAME_CHANGED "nameChanged"("name");
            PROTOCOLS_CHANGED "supportedSubprotocolsChanged"("supportedProtocols");
            ERROR_CHANGED "errorStringChanged"("errorString");
            LISTEN_CHANGED "listenChanged"("listen");
            ACCEPT_CHANGED "acceptChanged"("accept");
        }
    }
}

mod status {
    pub const CONNECTING: i32 = 0;
    pub const OPEN: i32 = 1;
    pub const CLOSING: i32 = 2;
    pub const CLOSED: i32 = 3;
    pub const ERROR: i32 = 4;
}

enum Say {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Close,
}

/// The end of a connection's thread that its object holds. The thread ends without it.
struct Link {
    tx: Option<Sender<Say>>,
    wake: UnixStream,
}
impl Link {
    fn new() -> io::Result<(Self, Receiver<Say>, UnixStream)> {
        let (tx, rx) = mpsc::channel();
        let (reader, wake) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        reader.set_nonblocking(true)?;
        Ok((Self { tx: Some(tx), wake }, rx, reader))
    }
    fn say(&self, what: Say) {
        if let Some(tx) = &self.tx {
            _ = tx.send(what);
            self.nudge()
        }
    }
    /// One that is full has a wake waiting already.
    fn nudge(&self) {
        _ = (&self.wake).write(&[1]);
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        self.tx = None;
        self.nudge()
    }
}

enum Stream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}
impl Stream {
    fn tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(s) => s,
            Self::Tls(s) => &s.sock,
        }
    }
}
impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}
impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}

#[derive(Default)]
struct Socket {
    link: RefCell<Option<Link>>,
    /// Which connection the object is about: what an older one still says is not for it.
    turn: Cell<u64>,
}
fn state(o: &Obj) -> &Socket {
    o.state().expect("a web socket")
}
fn bytes(o: &Obj, v: Option<&Value>) -> Vec<u8> {
    match v {
        Some(Value::Js(js)) => o.engine().js().bytes(js).unwrap_or_default(),
        Some(v) if !v.is_nullish() => v.text().as_bytes().to_vec(),
        _ => Vec::new(),
    }
}
fn say(o: &Obj, size: usize, what: Say) -> Value {
    if o.num(socket::STATUS) as i32 != status::OPEN {
        o.set(socket::ERROR, Value::str("Messages can only be sent when the socket is open."));
        o.set(socket::STATUS, status::ERROR);
        return 0.into();
    }
    if let Some(link) = &*state(o).link.borrow() {
        link.say(what)
    }
    Value::Number(size as f64)
}

impl Native for Socket {
    fn complete(&self, o: &Obj) {
        if o.flag(socket::ACTIVE) {
            self.open(o)
        }
    }
    fn announced(&self, o: &Obj, s: Slot) {
        match s {
            socket::STATUS => o.emit(socket::STATUS_CHANGED, &[o.get(s)]),
            socket::ACTIVE => o.emit(socket::ACTIVE_CHANGED, &[o.get(s)]),
            socket::ERROR => o.emit(socket::ERROR_CHANGED, &[o.get(s)]),
            _ => (),
        }
        if !o.is_complete() {
            return;
        }
        match s {
            socket::ACTIVE if !o.flag(s) => match o.num(socket::STATUS) as i32 {
                status::OPEN => self.say_goodbye(o),
                status::CONNECTING => {
                    self.hang_up();
                    o.set(socket::STATUS, status::CLOSED)
                }
                _ => _ = self.link.take(),
            },
            socket::ACTIVE | socket::URL if o.flag(socket::ACTIVE) => self.open(o),
            _ => (),
        }
    }
    fn leaving(&self, _: &Obj) {
        self.link.take();
    }
}
impl Socket {
    /// The state stays until the peer agreed. A connection that is still being made goes on.
    fn say_goodbye(&self, o: &Obj) {
        if o.num(socket::STATUS) as i32 == status::OPEN
            && let Some(link) = &*self.link.borrow()
        {
            link.say(Say::Close)
        }
    }
    /// Nothing more is heard of the connection there was.
    fn hang_up(&self) -> u64 {
        self.link.take();
        self.turn.set(self.turn.get() + 1);
        self.turn.get()
    }
    fn open(&self, o: &Obj) {
        let text = o.string(socket::URL);
        if text.is_empty() {
            return self.say_goodbye(o);
        }
        let url = match Url::parse(&text) {
            Ok(url) if matches!(url.scheme(), "ws" | "wss") => url,
            Ok(url) => {
                let turn = self.hang_up();
                o.set(socket::ERROR, Value::str(format!("Unsupported WebSocket scheme: {}", url.scheme())));
                if self.turn.get() == turn {
                    o.set(socket::STATUS, status::ERROR);
                    o.set(socket::NEGOTIATED, Value::str(""));
                }
                return;
            }
            Err(_) => {
                self.say_goodbye(o);
                return o.set(socket::ERROR, Value::str("Invalid URL."));
            }
        };
        let turn = self.hang_up();
        let (link, rx, wake) = match Link::new() {
            Ok(all) => all,
            Err(e) => return fail(o, &e.to_string()),
        };
        self.link.replace(Some(link));
        o.set(socket::ERROR, Value::str(""));
        o.set(socket::STATUS, status::CONNECTING);
        o.set(socket::NEGOTIATED, Value::str(""));
        let protocols = texts(&o.get(socket::PROTOCOLS)).join(", ");
        let target = Mine { target: worker::target(o), turn };
        let pool = o.engine().provided::<crate::network::Shared>().map(|shared| shared.0.clone());
        let started = spawn(move || {
            let proxy = proxy(&url);
            // Requests that are over can have all the places there.
            let _place = proxy.as_ref().and(pool).map(|pool| pool.place());
            match connect(&url, &protocols, proxy.as_ref()) {
                Ok((ws, protocol)) => {
                    target.post(move |o| {
                        o.set(socket::STATUS, status::OPEN);
                        o.set(socket::NEGOTIATED, Value::str(protocol));
                    });
                    talk(ws, &rx, &wake, &target)
                }
                Err(message) => target.post(move |o| fail(o, &message)),
            }
        });
        if let Err(e) = started
            && self.turn.get() == turn
        {
            self.link.take();
            fail(o, &e.to_string())
        }
    }
}
fn fail(o: &Obj, message: &str) {
    o.set(socket::STATUS, status::CLOSED);
    o.set(socket::ERROR, Value::str(message));
    o.set(socket::STATUS, status::ERROR);
}
fn spawn(f: impl FnOnce() + Send + 'static) -> io::Result<JoinHandle<()>> {
    #[cfg(test)]
    if NO_THREADS.get() {
        return Err(ErrorKind::WouldBlock.into());
    }
    thread::Builder::new().name("web-socket".into()).spawn(f)
}

/// Posts to the object for as long as it is about this connection.
struct Mine {
    target: Target,
    turn: u64,
}
impl Mine {
    fn post(&self, f: impl FnOnce(&Obj) + Send + 'static) {
        let turn = self.turn;
        self.target.post(move |o| {
            if state(o).turn.get() == turn {
                f(o)
            }
        });
    }
}

/// In Qt's words where it has some of its own.
fn told(e: &io::Error) -> String {
    match e.kind() {
        ErrorKind::ConnectionRefused => "Connection refused".into(),
        ErrorKind::ConnectionReset
        | ErrorKind::UnexpectedEof
        | ErrorKind::BrokenPipe
        | ErrorKind::ConnectionAborted => "The remote host closed the connection".into(),
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "Connection timed out".into(),
        ErrorKind::HostUnreachable => "Host unreachable".into(),
        ErrorKind::NetworkUnreachable => "Network unreachable".into(),
        ErrorKind::AddrInUse => "The bound address is already in use".into(),
        ErrorKind::PermissionDenied => "The address is protected".into(),
        ErrorKind::AddrNotAvailable => "The address is not available".into(),
        _ => e.to_string(),
    }
}

fn tls() -> Result<Arc<rustls::ClientConfig>, String> {
    static CONFIG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
            let config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
                .with_safe_default_protocol_versions()
                .map_err(|e| e.to_string())?;
            Ok(Arc::new(config.with_root_certificates(roots).with_no_client_auth()))
        })
        .clone()
}

/// What `ALL_PROXY` says all connections go through, as those of a sandbox without a network. Servers on this machine are
/// reached without it.
fn proxy(url: &Url) -> Option<ureq::Proxy> {
    ["ALL_PROXY", "all_proxy"].iter().find_map(std::env::var_os)?;
    let is_here = match url.host()? {
        url::Host::Domain(name) => name == "localhost",
        url::Host::Ipv4(address) => address.is_loopback(),
        url::Host::Ipv6(address) => address.is_loopback(),
    };
    let proxy = ureq::Proxy::try_from_env().filter(|proxy| proxy.protocol() == ureq::ProxyProtocol::Http)?;
    (!is_here && !proxy.is_no_proxy(&url.as_str().parse().ok()?)).then_some(proxy)
}

fn connect(url: &Url, protocols: &str, proxy: Option<&ureq::Proxy>) -> Result<(WebSocket<Stream>, String), String> {
    let host = url.host_str().ok_or("Host not found")?;
    // An IPv6 address has brackets in a URL and nowhere else.
    let without_brackets = |host: &str| host.trim_start_matches('[').trim_end_matches(']').to_owned();
    let bare = without_brackets(host);
    let port = url.port_or_known_default().unwrap_or(80);
    let mut last = "Host not found".to_owned();
    let mut found = None;
    let (name, number) = proxy.map_or((bare.clone(), port), |proxy| (without_brackets(proxy.host()), proxy.port()));
    for at in (&*name, number).to_socket_addrs().map_err(|_| last.clone())? {
        match TcpStream::connect_timeout(&at, PATIENCE) {
            Ok(s) => {
                found = Some(s);
                break;
            }
            Err(e) => last = told(&e),
        }
    }
    let tcp = found.ok_or(last)?;
    for set in [TcpStream::set_read_timeout, TcpStream::set_write_timeout] {
        set(&tcp, Some(PATIENCE)).map_err(|e| told(&e))?;
    }
    _ = tcp.set_nodelay(true);
    if let Some(proxy) = proxy {
        pass_through(&tcp, proxy, &format!("{host}:{port}"))?;
    }
    let stream = if url.scheme() == "wss" {
        let name = ServerName::try_from(bare).map_err(|e| e.to_string())?;
        let connection = rustls::ClientConnection::new(tls()?, name).map_err(|e| e.to_string())?;
        Stream::Tls(Box::new(rustls::StreamOwned::new(connection, tcp)))
    } else {
        Stream::Plain(tcp)
    };
    shake(stream, url, protocols)
}

/// Has a proxy join the connection to the server, which it is from then on.
fn pass_through(mut tcp: &TcpStream, proxy: &ureq::Proxy, server: &str) -> Result<(), String> {
    let mut request = format!("CONNECT {server} HTTP/1.1\r\nHost: {server}\r\n");
    if let Some(user) = proxy.username() {
        let both = format!("{user}:{}", proxy.password().unwrap_or_default());
        let both = base64::engine::general_purpose::STANDARD.encode(both);
        request += &format!("Proxy-Authorization: Basic {both}\r\n");
    }
    request += "\r\n";
    tcp.write_all(request.as_bytes()).map_err(|e| told(&e))?;
    let head = read_head(&mut tcp)?;
    let line = head.lines().next().unwrap_or_default();
    match line.split(' ').nth(1) {
        Some(code) if code.len() == 3 && code.starts_with('2') => Ok(()),
        _ => Err(format!("The proxy refused the connection: {line}")),
    }
}

/// Byte by byte: what comes after the head is the conversation's.
fn read_head(stream: &mut impl Read) -> Result<String, String> {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).map_err(|e| told(&e))?;
        head.push(byte[0]);
        if head.len() > 64 * 1024 {
            return Err("The answer of the server is too long".into());
        }
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

/// Qt takes a server that chooses none of the protocols, which tungstenite's own handshake refuses.
fn shake(mut stream: Stream, url: &Url, protocols: &str) -> Result<(WebSocket<Stream>, String), String> {
    let key = tungstenite::handshake::client::generate_key();
    let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
    let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let mut request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
    );
    if !url.username().is_empty() {
        let user = percent_encoding::percent_decode_str(url.username()).decode_utf8_lossy();
        let word = percent_encoding::percent_decode_str(url.password().unwrap_or_default()).decode_utf8_lossy();
        let both = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{word}"));
        request += &format!("Authorization: Basic {both}\r\n");
    }
    if !protocols.is_empty() && !protocols.contains(['\r', '\n']) {
        request += &format!("{PROTOCOL}: {protocols}\r\n");
    }
    request += "\r\n";
    let io = |e: io::Error| told(&e);
    stream.write_all(request.as_bytes()).map_err(io)?;
    stream.flush().map_err(io)?;
    let head = read_head(&mut stream)?;
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or_default().splitn(3, ' ').skip(1);
    let (code, reason) = (first.next().unwrap_or_default(), first.next().unwrap_or_default());
    if code != "101" {
        return Err(format!("QWebSocketPrivate::processHandshake: Unhandled http status code: {code} ({reason})."));
    }
    let header = |name: &str| {
        let mut all = lines.clone().filter_map(|l| l.split_once(':'));
        all.find(|(n, _)| n.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
    };
    if header("Sec-WebSocket-Accept") != Some(&tungstenite::handshake::derive_accept_key(key.as_bytes())) {
        return Err("QWebSocketPrivate::processHandshake: The accept key of the server is wrong.".into());
    }
    let protocol = header(PROTOCOL).unwrap_or_default().to_owned();
    Ok((WebSocket::from_raw_socket(stream, Role::Client, None), protocol))
}

/// Carries what either side says until one of them has enough.
fn talk(mut ws: WebSocket<Stream>, rx: &Receiver<Say>, wake: &UnixStream, target: &Mine) {
    let result = converse(&mut ws, rx, wake, target);
    target.post(move |o| {
        let closing = o.num(socket::STATUS) as i32 == status::CLOSING;
        if let (Err(e), false) = (&result, closing) {
            return fail(o, e);
        }
        o.set(socket::STATUS, status::CLOSING);
        o.set(socket::NEGOTIATED, Value::str(""));
        o.set(socket::STATUS, status::CLOSED);
    });
}
fn converse(
    ws: &mut WebSocket<Stream>,
    rx: &Receiver<Say>,
    mut wake: &UnixStream,
    target: &Mine,
) -> Result<(), String> {
    use tungstenite::Error;
    ws.get_ref().tcp().set_nonblocking(true).map_err(|e| told(&e))?;
    let (mut last_ping, mut leaving) = (Instant::now(), None::<Instant>);
    loop {
        let mut unsent = false;
        let mut sent = |r: Result<(), Error>| match r {
            Ok(()) | Err(Error::ConnectionClosed | Error::AlreadyClosed) => Ok(()),
            Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                unsent = true;
                Ok(())
            }
            Err(Error::Io(e)) => Err(told(&e)),
            Err(e) => Err(e.to_string()),
        };
        while leaving.is_none() {
            let message = match rx.try_recv() {
                Ok(Say::Text(text)) => Message::text(text),
                Ok(Say::Binary(data)) => Message::binary(data),
                Ok(Say::Ping(data)) => {
                    last_ping = Instant::now();
                    Message::Ping(data.into())
                }
                Err(TryRecvError::Empty) => break,
                Ok(Say::Close) | Err(TryRecvError::Disconnected) => {
                    leaving = Some(Instant::now());
                    sent(ws.close(None))?;
                    break;
                }
            };
            sent(ws.write(message))?;
        }
        sent(ws.flush())?;
        loop {
            match ws.read() {
                Ok(Message::Text(text)) => {
                    target.post(move |o| o.emit(socket::TEXT, &[Value::str(text.as_str())]));
                }
                Ok(Message::Binary(data)) => target.post(move |o| {
                    let data = o.engine().js().array_buffer(&data);
                    o.emit(socket::BINARY, &[data])
                }),
                Ok(Message::Pong(data)) => {
                    let elapsed = last_ping.elapsed().as_millis() as f64;
                    target.post(move |o| {
                        let data = o.engine().js().array_buffer(&data);
                        o.emit(socket::PONG, &[elapsed.into(), data])
                    })
                }
                Ok(Message::Close(_)) => leaving = leaving.or_else(|| Some(Instant::now())),
                // Answered by the next flush.
                Ok(_) => unsent = true,
                Err(Error::Io(e)) if e.kind() == ErrorKind::WouldBlock => break,
                Err(Error::ConnectionClosed | Error::AlreadyClosed) => return Ok(()),
                Err(_) if leaving.is_some() => return Ok(()),
                Err(Error::Io(e)) => return Err(told(&e)),
                Err(Error::Protocol(tungstenite::error::ProtocolError::ResetWithoutClosingHandshake)) => {
                    return Err("The remote host closed the connection".into());
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        // A peer that says nothing to a goodbye isn't waited for.
        let patience = leaving.map(|since| Duration::from_secs(3).saturating_sub(since.elapsed()));
        if patience.is_some_and(|left| left.is_zero()) {
            return Ok(());
        }
        let wanted = if unsent { PollFlags::IN | PollFlags::OUT } else { PollFlags::IN };
        wait(&[(ws.get_ref().tcp().as_fd(), wanted), (wake.as_fd(), PollFlags::IN)], patience)?;
        while matches!(wake.read(&mut [0; 256]), Ok(n) if n > 0) {}
    }
}
fn wait(what: &[(BorrowedFd<'_>, PollFlags)], limit: Option<Duration>) -> Result<(), String> {
    let mut fds: Vec<_> = what.iter().map(|(fd, wanted)| PollFd::from_borrowed_fd(*fd, *wanted)).collect();
    let limit = limit.map(|d| Timespec { tv_sec: d.as_secs() as i64, tv_nsec: d.subsec_nanos().into() });
    match poll(&mut fds, limit.as_ref()) {
        Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[derive(Default)]
struct Server {
    link: RefCell<Option<Link>>,
    accepts: Arc<AtomicBool>,
    thread: RefCell<Option<JoinHandle<()>>>,
}
fn url(o: &Obj) -> String {
    format!("ws://{}:{}", o.string(server::HOST), o.num(server::PORT))
}
fn tell_url(o: &Obj) {
    o.announce(server::URL);
    o.emit(server::URL_CHANGED, &[o.get(server::URL)]);
}
impl Native for Server {
    fn read(&self, o: &Obj, s: Slot) -> Value {
        if s == server::URL { Value::Url(url(o).into()) } else { Value::Undefined }
    }
    fn complete(&self, o: &Obj) {
        self.accepts.store(o.flag(server::ACCEPT), Ordering::Relaxed);
        self.listen(o)
    }
    fn announced(&self, o: &Obj, s: Slot) {
        let signal = match s {
            server::URL => server::URL_CHANGED,
            server::HOST => server::HOST_CHANGED,
            server::PORT => server::PORT_CHANGED,
            server::NAME => server::NAME_CHANGED,
            server::PROTOCOLS => server::PROTOCOLS_CHANGED,
            server::ERROR => server::ERROR_CHANGED,
            server::LISTEN => server::LISTEN_CHANGED,
            server::ACCEPT => server::ACCEPT_CHANGED,
            _ => return,
        };
        o.emit(signal, &[o.get(s)]);
        if matches!(s, server::HOST | server::PORT) {
            tell_url(o)
        }
        if o.is_complete() && matches!(s, server::LISTEN | server::HOST | server::PORT) {
            self.listen(o)
        }
        if s == server::ACCEPT {
            self.accepts.store(o.flag(s), Ordering::Relaxed);
            if let Some(link) = &*self.link.borrow() {
                link.nudge()
            }
        }
    }
    fn leaving(&self, _: &Obj) {
        self.stop();
    }
}
impl Server {
    /// Its port is free afterwards.
    fn stop(&self) {
        self.link.take();
        if let Some(thread) = self.thread.take() {
            _ = thread.join();
        }
    }
    fn listen(&self, o: &Obj) {
        self.stop();
        if !o.flag(server::LISTEN) {
            return;
        }
        let bound = TcpListener::bind((&*o.string(server::HOST), o.num(server::PORT) as u16)).and_then(|listener| {
            listener.set_nonblocking(true)?;
            Ok((listener.local_addr()?.port(), listener, Link::new()?))
        });
        let (port, listener, (link, rx, wake)) = match bound {
            Ok(all) => all,
            Err(e) => return o.set(server::ERROR, Value::str(told(&e))),
        };
        self.link.replace(Some(link));
        o.set(server::ERROR, Value::str(""));
        if o.num(server::PORT) == 0. {
            // Not a wish for another one.
            o.set_quiet(server::PORT, f64::from(port));
            o.emit(server::PORT_CHANGED, &[f64::from(port).into()]);
            o.announce(server::PORT);
            tell_url(o);
        }
        let (base, accepts) = (url(o), self.accepts.clone());
        let protocols: Arc<[String]> = texts(&o.get(server::PROTOCOLS)).into();
        let target = Arc::new(worker::target(o));
        let thread = spawn(move || {
            loop {
                let open = accepts.load(Ordering::Relaxed);
                let mut what = vec![(wake.as_fd(), PollFlags::IN)];
                if open {
                    what.push((listener.as_fd(), PollFlags::IN))
                }
                if wait(&what, None).is_err() {
                    return;
                }
                while matches!((&wake).read(&mut [0; 256]), Ok(n) if n > 0) {}
                if matches!(rx.try_recv(), Err(TryRecvError::Disconnected)) {
                    return;
                }
                if !open {
                    continue;
                }
                match listener.accept() {
                    Ok((tcp, _)) => {
                        let (base, protocols, target) = (base.clone(), protocols.clone(), target.clone());
                        _ = spawn(move || serve(tcp, &base, &protocols, &target));
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::ConnectionAborted) => {}
                    // Out of descriptors, for one: the next one may do.
                    Err(_) => _ = wait(&[(wake.as_fd(), PollFlags::IN)], Some(Duration::from_millis(100))),
                }
            }
        });
        match thread {
            Ok(thread) => _ = self.thread.replace(Some(thread)),
            Err(e) => {
                self.link.take();
                o.set(server::ERROR, Value::str(e.to_string()))
            }
        }
    }
}

/// One that connected to a server.
struct Client {
    url: String,
    wanted: Vec<String>,
    protocol: String,
}
/// What the thread of a connection has of its object.
type Ends = (Mine, Receiver<Say>, UnixStream);

fn serve(tcp: TcpStream, base: &str, known: &[String], server: &Target) {
    let ready = tcp.set_nonblocking(false).and_then(|()| tcp.set_read_timeout(Some(PATIENCE)));
    if ready.and_then(|()| tcp.set_write_timeout(Some(PATIENCE))).is_err() {
        return;
    }
    _ = tcp.set_nodelay(true);
    let mut ends = None;
    #[allow(clippy::result_large_err)]
    let look = |request: &Request, mut answer: Response| {
        let asked = request.headers().get_all(PROTOCOL).iter().filter_map(|v| v.to_str().ok());
        let wanted: Vec<_> = asked.flat_map(|v| v.split(',')).map(|v| v.trim().to_owned()).collect();
        let protocol = wanted.iter().find(|name| known.contains(name)).cloned().unwrap_or_default();
        if let (false, Ok(value)) = (protocol.is_empty(), HeaderValue::from_str(&protocol)) {
            answer.headers_mut().insert(PROTOCOL, value);
        }
        let client = Client { url: format!("{base}{}", request.uri()), wanted, protocol };
        let (tx, rx) = mpsc::channel();
        server.post(move |o| {
            if let Some(ends) = client.meet(o) {
                _ = tx.send(ends)
            }
        });
        // The document hears of the client before the client hears that it is connected.
        ends = rx.recv().ok();
        if ends.is_some() {
            return Ok(answer);
        }
        let mut gone = ErrorResponse::new(None);
        *gone.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
        Err(gone)
    };
    let ws = tungstenite::accept_hdr(Stream::Plain(tcp), look).map_err(drop);
    let Some((client, rx, wake)) = ends else { return };
    match ws {
        Ok(ws) => talk(ws, &rx, &wake, &client),
        Err(_) => client.post(|o| fail(o, &told(&ErrorKind::ConnectionReset.into()))),
    }
}
impl Client {
    fn meet(self, server: &Obj) -> Option<Ends> {
        let (link, rx, wake) = Link::new().ok()?;
        let o = Obj::of(server.engine(), &SOCKET);
        o.set_parent(Some(server));
        o.set_quiet(socket::URL, Value::Url(self.url.into()));
        o.set_quiet(socket::PROTOCOLS, Value::Array(Rc::new(self.wanted.into_iter().map(Value::str).collect())));
        o.set_quiet(socket::NEGOTIATED, Value::str(self.protocol));
        o.set_quiet(socket::STATUS, status::OPEN);
        o.set_quiet(socket::ERROR, Value::str(""));
        o.set_quiet(socket::ACTIVE, true);
        state(&o).link.replace(Some(link));
        let client = Mine { target: worker::target(&o), turn: 0 };
        // What it says waits until somebody could listen.
        server.emit(server::CONNECTED, &[Value::Object(o)]);
        Some((client, rx, wake))
    }
}

pub fn register(e: &Engine) {
    e.register("QtWebSockets", &[], &[("WebSocket", &SOCKET), ("WebSocketServer", &SERVER)])
}

#[test]
fn inactive_while_connecting_is_closed() {
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let o = crate::fixture::create(format!(
        "import QtWebSockets\nWebSocket {{ active: true; url: 'ws://{}' }}",
        silent.local_addr().unwrap()
    ));
    let status = || o.num(socket::STATUS) as i32;
    assert_eq!(status(), status::CONNECTING);
    o.set(socket::ACTIVE, false);
    assert_eq!(status(), status::CLOSED);
    o.set(socket::ACTIVE, true);
    assert_eq!(status(), status::CONNECTING);
}

#[cfg(test)]
thread_local!(static NO_THREADS: Cell<bool> = const { Cell::new(false) });

#[test]
fn without_a_thread_there_is_an_error() {
    let o = crate::fixture::create("import QtWebSockets\nWebSocket { url: 'ws://127.0.0.1:9' }");
    let s = crate::fixture::create("import QtWebSockets\nWebSocketServer {}");
    NO_THREADS.set(true);
    o.set(socket::ACTIVE, true);
    assert_eq!(o.num(socket::STATUS) as i32, status::ERROR);
    assert!(!o.string(socket::ERROR).is_empty());
    s.set(server::LISTEN, true);
    assert!(!s.string(server::ERROR).is_empty());
}

#[test]
fn a_proxy_carries_the_conversation_or_says_why_not() {
    carry(TcpListener::bind("127.0.0.1:0").unwrap());
    match TcpListener::bind("[::1]:0") {
        Ok(listener) => carry(listener),
        Err(error) => eprintln!("left out, without IPv6: {error}"),
    }
}

#[cfg(test)]
fn carry(listener: TcpListener) {
    let proxy = ureq::Proxy::new(&format!("http://me:word@{}", listener.local_addr().unwrap())).unwrap();
    let serving = thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        let asked = read_head(&mut stream).unwrap();
        stream.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").unwrap();
        tungstenite::accept(stream).unwrap().send(Message::text("through")).unwrap();
        let mut stream = listener.accept().unwrap().0;
        read_head(&mut stream).unwrap();
        stream.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").unwrap();
        asked
    });
    // Only the proxy knows where that is.
    let url = Url::parse("ws://listed.invalid/talk").unwrap();
    let (mut ws, _) = connect(&url, "", Some(&proxy)).unwrap();
    assert_eq!(ws.read().unwrap(), Message::text("through"));
    let refused = connect(&url, "", Some(&proxy)).err().unwrap();
    assert!(refused.contains("403 Forbidden"), "{refused}");
    let asked = serving.join().unwrap();
    assert!(asked.starts_with("CONNECT listed.invalid:80 HTTP/1.1\r\n"), "{asked}");
    assert!(asked.contains("Proxy-Authorization: Basic bWU6d29yZA==\r\n"), "{asked}");
}
