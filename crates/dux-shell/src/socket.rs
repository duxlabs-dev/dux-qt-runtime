// Ported from dux-qt-runtime (LGPL-3.0-only).
#[cfg(unix)]
mod line;

use super::*;
#[cfg(unix)]
use line::{Line, Told};
use link::{Event, Link, Stream};
use process::{STREAM, feed, stream};
use std::io::ErrorKind;

pub fn register(e: &Engine) {
    e.register("Quickshell.Io", &[], &[("Socket", &SOCKET), ("SocketServer", &SERVER)])
}

class! {
    SOCKET "Socket": STREAM, mod socket {
        qt: "Socket";
        state: |_| Rc::new(Socket::default());
        tells: true;
        props {
            CONNECTED "connected": Ty::Bool, flag::COMPUTED;
            PATH "path": Ty::String;
        }
        signals {
            ERROR "error"("error");
        }
        notify {
            "connectionStateChanged" => "connected";
        }
        methods {
            "write" => write;
            "flush" => |o, _| {
                state(o).send();
                #[cfg(unix)]
                if let Some(Wire::Loop(line)) = state(o).wire.borrow().as_ref() {
                    line.flush();
                }
                Ok(Value::Undefined)
            };
        }
    }
}
class! {
    pub SERVER "SocketServer": RELOADABLE, mod server {
        qt: "SocketServer";
        state: |_| Rc::new(Server::default());
        tells: true;
        props {
            ACTIVE "active": Ty::Bool, flag::COMPUTED;
            PATH "path": Ty::String;
            HANDLER "handler": Ty::Component;
        }
        notify {
            "activeStatusChanged" => "active";
        }
    }
}
const IO: &str = "quickshell.io.socket";
fn log(o: &Obj, message: String) {
    let mut e = Error::new(message);
    e.category = Some(IO);
    o.engine().warn(&e);
}
#[derive(Default)]
struct Socket {
    wire: RefCell<Option<Wire>>,
    /// Between the call and the end of a connection, whose events the later ones aren't confused with.
    is_open: Cell<bool>,
    number: Cell<u64>,
    is_connected: Cell<bool>,
    /// To connect as soon as there is a path, and no connection.
    is_wanted: Cell<bool>,
    is_closing: Cell<bool>,
    is_accepted: Cell<bool>,
    unsent: RefCell<Vec<u8>>,
    kept: RefCell<Vec<u8>>,
}
/// What waits for a connection: the platform's loop where it can, else a thread.
enum Wire {
    #[cfg(unix)]
    Loop(Rc<Line>),
    Thread(Link),
}
impl Wire {
    fn write(&self, data: &[u8]) {
        match self {
            #[cfg(unix)]
            Self::Loop(line) => line.write(data),
            Self::Thread(link) => link.write(data),
        }
    }
    /// Closes it when all is sent. Whether that is so now already.
    fn end(&self) -> bool {
        match self {
            #[cfg(unix)]
            Self::Loop(line) => line.end(),
            Self::Thread(link) => link.end(),
        }
    }
}

fn state(o: &Obj) -> &Socket {
    o.state().unwrap()
}
fn write(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    let s = state(o);
    if s.is_open.get() {
        s.unsent.borrow_mut().extend_from_slice(arg(a, 0).text().as_bytes());
        s.send();
    }
    Ok(Value::Undefined)
}
impl Native for Socket {
    fn read(&self, _: &Obj, _: Slot) -> Value {
        self.is_connected.get().into()
    }
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        match slot {
            socket::CONNECTED => {
                self.is_wanted.set(v.truthy());
                if v.truthy() {
                    self.connect(o)
                } else {
                    self.disconnect(o)
                }
                None
            }
            socket::PATH if self.is_connected.get() && !self.is_closing.get() => None,
            _ => Some(v),
        }
    }
    fn announced(&self, o: &Obj, slot: Slot) {
        match slot {
            socket::PATH if self.is_wanted.get() => self.connect(o),
            stream::PARSER => self.parse(o, &[]),
            _ => {}
        }
    }
    fn leaving(&self, _: &Obj) {
        self.is_open.set(false);
        self.wire.take();
    }
}
impl Socket {
    fn parse(&self, o: &Obj, data: &[u8]) {
        if let Some(p) = o.obj(stream::PARSER)
            && !(data.is_empty() && self.kept.borrow().is_empty())
        {
            feed(&p, &self.kept, data);
        }
    }
    fn send(&self) {
        // What is written before there is a connection waits for it.
        if let Some(wire) = self.wire.borrow().as_ref() {
            let unsent = self.unsent.take();
            if !unsent.is_empty() {
                wire.write(&unsent);
            }
        }
    }
    fn connect(&self, o: &Obj) {
        let path = o.string(socket::PATH);
        if self.is_open.get() || path.is_empty() {
            return;
        }
        let number = self.open();
        match link::connect(&path) {
            Ok(Some(stream)) => self.connected(o, stream),
            Err(e) => self.failed(o, &e),
            // The server is behind with those that called before.
            Ok(None) => {
                let to = events::target(o);
                let path = path.to_string();
                std::thread::spawn(move || {
                    let result = link::connect_late(&path);
                    to.post(move |o| {
                        let s = state(o);
                        if s.number.get() == number && s.is_open.get() {
                            match result {
                                Ok(stream) => s.connected(o, stream),
                                Err(e) => s.failed(o, &e),
                            }
                        }
                    });
                });
            }
        }
    }
    fn open(&self) -> u64 {
        self.is_open.set(true);
        self.number.update(|n| n + 1);
        self.number.get()
    }
    fn connected(&self, o: &Obj, stream: Stream) {
        match self.attend(o, stream) {
            Ok(wire) => _ = self.wire.replace(Some(wire)),
            Err(e) => return self.failed(o, &e),
        }
        let closes = self.is_closing.replace(false) && !self.is_wanted.get();
        self.kept.take();
        self.is_connected.set(true);
        self.is_wanted.set(false);
        self.send();
        o.announce(socket::CONNECTED);
        if closes {
            self.disconnect(o);
        }
    }
    fn attend(&self, o: &Obj, stream: Stream) -> std::io::Result<Wire> {
        let number = self.number.get();
        let is_on = move |o: &Obj| state(o).number.get() == number && state(o).is_open.get();
        #[cfg(unix)]
        if let Some(watched) = config(o).platform.as_ref().and_then(|p| p.watched()) {
            let owner = o.downgrade();
            let line = Rc::new(Line::new(stream, move |told| {
                let Some(o) = owner.upgrade().filter(is_on) else { return };
                match told {
                    Told::Piece(data) => state(&o).parse(&o, data),
                    Told::Closed => state(&o).closed(&o),
                }
            })?);
            watched.add(&line);
            return Ok(Wire::Loop(line));
        }
        let to = events::target(o);
        let tell = move |event| {
            to.post(move |o| {
                if !is_on(o) {
                    return;
                }
                let s = state(o);
                let data = match s.wire.borrow().as_ref() {
                    Some(Wire::Thread(link)) => link.take(),
                    _ => Vec::new(),
                };
                if !data.is_empty() {
                    s.parse(o, &data);
                }
                if matches!(event, Event::Closed) && s.is_open.get() {
                    s.closed(o);
                }
            })
        };
        Ok(Wire::Thread(Link::new(stream, tell)?))
    }
    fn closed(&self, o: &Obj) {
        if !self.is_closing.get() {
            report(o, 1);
        }
        self.disconnected(o);
    }
    fn failed(&self, o: &Obj, e: &std::io::Error) {
        report(
            o,
            match e.kind() {
                ErrorKind::ConnectionRefused | ErrorKind::InvalidInput => 0,
                ErrorKind::NotFound => 2,
                ErrorKind::PermissionDenied => 3,
                ErrorKind::TimedOut => 5,
                _ => -1,
            },
        );
        self.is_open.set(false);
        self.is_closing.set(false);
        self.unsent.take();
    }
    fn disconnect(&self, o: &Obj) {
        if !self.is_open.get() || self.is_closing.replace(true) {
            return;
        }
        let is_waiting = !self.unsent.borrow().is_empty();
        self.send();
        let is_done = self.wire.borrow().as_ref().is_none_or(Wire::end);
        // What was only just written is sent first, in Qt with the next turn of the loop.
        if is_done && !is_waiting {
            self.disconnected(o);
        }
    }
    fn disconnected(&self, o: &Obj) {
        self.is_open.set(false);
        self.is_closing.set(false);
        self.wire.take();
        self.unsent.take();
        self.kept.take();
        if self.is_connected.replace(false) {
            o.announce(socket::CONNECTED);
        }
        if self.is_wanted.get() {
            self.connect(o);
        } else if self.is_accepted.get() {
            o.destroy_later();
        }
    }
}
fn report(o: &Obj, code: i32) {
    let name = match code {
        0 => "ConnectionRefusedError",
        1 => "PeerClosedError",
        2 => "ServerNotFoundError",
        3 => "SocketAccessError",
        5 => "SocketTimeoutError",
        _ => "UnknownSocketError",
    };
    log(o, format!("Socket error for {o} QLocalSocket::{name}"));
    o.emit(socket::ERROR, &[code.into()]);
}

#[derive(Default)]
struct Server {
    listener: RefCell<Option<link::Listener>>,
    is_wanted: Cell<bool>,
    is_live: Cell<bool>,
}
/// The config with `o` is in use, instead of the one with `old`, which gives up its path.
pub fn reload(o: &Obj, old: Option<&Obj>) {
    if let Some(old) = old
        && let Some(s) = old.state::<Server>()
    {
        s.stop(old);
    }
    if let Some(s) = o.state::<Server>() {
        s.is_live.set(true);
        s.start(o);
    }
}
impl Native for Server {
    fn read(&self, _: &Obj, _: Slot) -> Value {
        self.listener.borrow().is_some().into()
    }
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        if slot != server::ACTIVE {
            return Some(v);
        }
        self.is_wanted.set(v.truthy());
        if v.truthy() {
            self.start(o)
        } else {
            self.stop(o)
        }
        None
    }
    fn complete(&self, o: &Obj) {
        reload::enrol(o);
    }
    fn announced(&self, o: &Obj, slot: Slot) {
        if slot == server::PATH {
            self.start(o)
        }
    }
    fn leaving(&self, _: &Obj) {
        self.listener.take();
    }
}
impl Server {
    fn start(&self, o: &Obj) {
        let path = o.string(server::PATH);
        if self.listener.borrow().is_some()
            || !(self.is_live.get() && self.is_wanted.get())
            || path.is_empty()
            || o.obj(server::HANDLER).is_none()
        {
            return;
        }
        if std::fs::remove_file(&*path).is_ok() {
            log(o, format!("Deleted existing file at {:?} to create socket", &*path));
        }
        let to = events::target(o);
        match link::Listener::new(&path, move |stream| to.post(move |o| accept(o, stream))) {
            Ok(listener) => _ = self.listener.replace(Some(listener)),
            Err(_) => {
                log(o, format!("Could not start socket server at {:?}", &*path));
                o.announce(server::ACTIVE);
            }
        }
        self.is_wanted.set(false);
        o.announce(server::ACTIVE);
    }
    fn stop(&self, o: &Obj) {
        if self.listener.take().is_some() {
            for s in o.owned_children() {
                if s.is_class(&SOCKET) {
                    s.destroy_later();
                }
            }
            o.announce(server::ACTIVE);
        }
    }
}
fn accept(o: &Obj, stream: Stream) {
    let is_active = o.state::<Server>().is_some_and(|s| s.listener.borrow().is_some());
    let Some(handler) = o.obj(server::HANDLER).filter(|_| is_active) else { return };
    let made = dux_engine::builtin::recipe(&handler)
        .and_then(|r| dux_engine::Making::start(o.engine(), &r, Some(o), None, None)?.finish());
    let warn = |what: &str| o.engine().warn(&Error::new(what));
    match made {
        Ok(child) if child.is_class(&SOCKET) => {
            let s = state(&child);
            if s.is_connected.get() {
                warn("SocketServer.handler created a socket with an existing connection. Dropping new connection.");
                return;
            }
            s.is_accepted.set(true);
            s.open();
            s.connected(&child, stream);
        }
        made => {
            match made {
                Ok(child) => child.destroy_later(),
                Err(e) => o.engine().warn(&e),
            }
            warn("SocketServer.handler does not create a Socket. Dropping connection.");
        }
    }
}
