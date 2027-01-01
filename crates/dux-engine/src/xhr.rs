//! `XMLHttpRequest`. Only request and response bytes cross the thread boundary. Callbacks always run on the engine thread.
mod queue;
use crate::{Engine, Error, Value};
use psychoscript::{FunctionSpec, HostCtx, Resolution, Val, compile_functions};
pub use queue::{Lane, Ticket, Transfer, Turn, Wake};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{Arc, mpsc},
};

#[derive(Default)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
#[derive(Default)]
pub struct Response {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Where it came from in the end, if elsewhere.
    pub url: Option<String>,
}
pub trait Transport: Send + Sync {
    /// Check host policy before sending. Qt leaves a refused request in OPENED.
    fn check(&self, _request: &Request) -> Result<(), String> {
        Ok(())
    }
    fn request(&self, request: Request) -> Result<Response, String>;
    fn host(&self, _request: &Request) -> String {
        String::new()
    }
    fn transfer(&self, request: Request, _transfer: &Transfer) -> Result<Response, String> {
        self.request(request)
    }
    /// The same for one that gives its thread back while it waits.
    fn turn(&self, request: Request, transfer: &Transfer) -> Turn {
        Turn::Over(self.transfer(request, transfer))
    }
    fn lane(&self) -> Lane {
        Lane::Requests
    }
}
/// Install with Engine::provide.
pub struct Network(pub Arc<dyn Transport>);
const UNSENT: u8 = 0;
const OPENED: u8 = 1;
const HEADERS_RECEIVED: u8 = 2;
const LOADING: u8 = 3;
const DONE: u8 = 4;

#[derive(Default)]
struct State {
    generation: u64,
    ready: u8,
    ticket: std::rc::Weak<Ticket>,
    request: Option<Request>,
    sync: bool,
    status: u16,
    reason: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    url: String,
}

/// What a call fails with: Qt's `DOMException` has a code beside its message.
struct Fault(u8, &'static str);
const INVALID: Fault = Fault(11, "Invalid state");
const ARGUMENTS: Fault = Fault(12, "Incorrect argument count");

fn event(e: &Engine, obj: &Value, name: &str) {
    if let Value::Js(r) = obj {
        let f = e.js().get(r, name);
        if e.js().is_function(&f) {
            e.run(&f, obj, &[]);
        }
    }
}
fn change(e: &Engine, state: &RefCell<State>, obj: &Value, ready: u8) {
    state.borrow_mut().ready = ready;
    event(e, obj, "onreadystatechange")
}
struct Pending {
    ticket: Rc<Ticket>,
    state: Rc<RefCell<State>>,
    generation: u64,
    obj: Value,
    rx: mpsc::Receiver<Result<Response, String>>,
}
#[derive(Default)]
struct Inbox(RefCell<Vec<Pending>>);

fn drain(e: &Engine) {
    let Some(inbox) = e.provided::<Inbox>() else { return };
    // A handler may start or abort another request.
    let pending = inbox.0.take();
    for p in pending {
        if p.ticket.cancelled() || p.generation != p.state.borrow().generation {
            continue;
        }
        match p.rx.try_recv() {
            Ok(result) => p.finish(e, result),
            Err(mpsc::TryRecvError::Disconnected) => p.finish(e, Err("Transport stopped".into())),
            Err(mpsc::TryRecvError::Empty) => inbox.0.borrow_mut().push(p),
        }
    }
}
impl Pending {
    fn finish(&self, e: &Engine, result: Result<Response, String>) {
        let live = || self.generation == self.state.borrow().generation;
        let change = |ready| change(e, &self.state, &self.obj, ready);
        let last = match result {
            Ok(response) => {
                {
                    let mut s = self.state.borrow_mut();
                    (s.status, s.reason) = (response.status, response.reason);
                    s.headers = joined(response.headers);
                }
                change(HEADERS_RECEIVED);
                if !live() {
                    return;
                }
                {
                    let mut s = self.state.borrow_mut();
                    s.body = response.body;
                    if let Some(url) = response.url {
                        s.url = url;
                    }
                }
                change(LOADING);
                "onload"
            }
            Err(_) => "onerror",
        };
        if live() {
            change(DONE);
        }
        for name in [last, "onloadend"] {
            if live() {
                event(e, &self.obj, name)
            }
        }
    }
}

/// Names in lower case, and what came more than once as one.
fn joined(headers: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (name, value) in headers {
        let name = name.to_ascii_lowercase();
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some((_, all)) => {
                all.push_str(", ");
                all.push_str(&value);
            }
            None => out.push((name, value)),
        }
    }
    out
}

impl State {
    /// The body as text, in the encoding its type names.
    fn text(&self) -> String {
        let kind = self.headers.iter().find(|(n, _)| n == "content-type").map_or("", |(_, v)| v);
        let kind = kind.to_ascii_lowercase();
        let named = kind.split_once("charset=").map_or("", |(_, name)| name.split(';').next().unwrap_or_default());
        decode(&self.body, &named.trim().trim_matches('"').replace('-', ""))
    }
}

/// The byte order marks. That of UTF-32 begins with that of UTF-16.
const MARKS: [(&[u8], &str); 5] = [
    (b"\xff\xfe\0\0", "utf32le"),
    (b"\0\0\xfe\xff", "utf32be"),
    (b"\xff\xfe", "utf16le"),
    (b"\xfe\xff", "utf16be"),
    (b"\xef\xbb\xbf", "utf8"),
];

/// `charset` in lower case and without hyphens. What isn't known is taken for UTF-8.
fn decode(body: &[u8], charset: &str) -> String {
    let marked = |family| MARKS.iter().find(|(mark, name)| name.starts_with(family) && body.starts_with(mark));
    let name = match charset {
        "iso88591" | "latin1" => return body.iter().map(|b| char::from(*b)).collect(),
        "utf16le" | "utf16be" | "utf32le" | "utf32be" => charset,
        "utf16" => marked("utf16").map_or("utf16le", |(_, name)| name),
        "utf32" => marked("utf32").map_or("utf32le", |(_, name)| name),
        "" => marked("").map_or("utf8", |(_, name)| name),
        _ => "utf8",
    };
    let body = marked(name).map_or(body, |(mark, _)| &body[mark.len()..]);
    match name {
        "utf16le" => utf16(body, u16::from_le_bytes),
        "utf16be" => utf16(body, u16::from_be_bytes),
        "utf32le" => utf32(body, u32::from_le_bytes),
        "utf32be" => utf32(body, u32::from_be_bytes),
        _ => String::from_utf8_lossy(body).into_owned(),
    }
}

fn utf16(body: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units: Vec<_> = body.as_chunks().0.iter().map(|b| unit(*b)).collect();
    String::from_utf16_lossy(&units)
}

fn utf32(body: &[u8], unit: fn([u8; 4]) -> u32) -> String {
    let units = body.as_chunks().0.iter();
    units.map(|b| char::from_u32(unit(*b)).unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}

/// `text/plain` for a body without a type, and UTF-8 for a type without an encoding, as Qt sends them.
fn typed(req: &mut Request) {
    if !matches!(req.method.as_str(), "POST" | "PUT") {
        return;
    }
    match req.headers.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case("content-type")) {
        Some((_, kind)) if kind.to_ascii_lowercase().contains("charset=") => {}
        Some((_, kind)) => kind.push_str(";charset=UTF-8"),
        None => req.headers.push(("Content-Type".into(), "text/plain;charset=UTF-8".into())),
    }
}

/// What a property has. The response as an object is up to the caller.
fn read(state: &RefCell<State>, name: &str) -> Result<Value, Fault> {
    let s = state.borrow();
    let known = s.ready >= HEADERS_RECEIVED;
    Ok(match name {
        "readyState" => i32::from(s.ready).into(),
        "status" if known => i32::from(s.status).into(),
        "statusText" if known => Value::str(&*s.reason),
        "status" | "statusText" => return Err(INVALID),
        "responseText" => Value::str(s.text()),
        "responseURL" => Value::str(if s.ready >= LOADING { &*s.url } else { "" }),
        // No document is made of XML.
        _ => Value::Null,
    })
}

fn response<'a>(e: &Engine, ctx: &mut HostCtx<'a>, state: &RefCell<State>, kind: &str) -> Result<Val<'a>, Val<'a>> {
    let done = state.borrow().ready == DONE;
    if kind == "arraybuffer" {
        let buffer = ctx.with_reentry(|| e.js().array_buffer(&state.borrow().body));
        return Ok(e.js().to_js(ctx, &buffer));
    }
    let text = ctx.string(&state.borrow().text());
    if kind != "json" || !done {
        return Ok(text);
    }
    let json = ctx.get_global("JSON")?;
    let parse = ctx.get(json, "parse")?;
    ctx.call(parse, Val::undefined(), &[text])
}

fn invoke(e: &Engine, state: &Rc<RefCell<State>>, obj: &Value, name: &str, a: &[Value]) -> Result<Value, Fault> {
    let arg = |i: usize| a.get(i).map(Value::to_string).unwrap_or_default();
    match name {
        "open" => {
            if !(2..=5).contains(&a.len()) {
                return Err(ARGUMENTS);
            }
            let method = arg(0).to_ascii_uppercase();
            let methods = ["GET", "PUT", "HEAD", "POST", "DELETE", "OPTIONS", "PROPFIND", "PATCH"];
            if !methods.contains(&&*method) {
                return Err(Fault(12, "Unsupported HTTP method type"));
            }
            let url = crate::link::resolve_url(&e.js().caller_url().unwrap_or_default(), &arg(1));
            let generation = state.borrow().generation + 1;
            if let Some(old) = state.borrow().ticket.upgrade() {
                old.cancel();
            }
            *state.borrow_mut() = State {
                generation,
                request: Some(Request { method, url: url.clone(), ..Default::default() }),
                sync: a.get(2).is_some_and(|v| !v.truthy()),
                url,
                ..Default::default()
            };
            change(e, state, obj, OPENED);
        }
        "setRequestHeader" => {
            if a.len() != 2 {
                return Err(ARGUMENTS);
            }
            let mut s = state.borrow_mut();
            let req = s.request.as_mut().ok_or(INVALID)?;
            let (k, v) = (arg(0), arg(1));
            if k.contains(['\n', '\r', ':']) || v.contains(['\n', '\r']) {
                return Err(Fault(12, "Invalid HTTP header"));
            }
            // Those that are the client's to say.
            let own = ["cookie", "host", "content-length", "connection", "accept-encoding", "transfer-encoding"];
            if own.iter().any(|name| k.eq_ignore_ascii_case(name)) {
                return Ok(Value::Undefined);
            }
            if let Some((_, value)) = req.headers.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&k)) {
                value.push(',');
                value.push_str(&v)
            } else {
                req.headers.push((k, v))
            }
        }
        "getAllResponseHeaders" | "getResponseHeader" => {
            let s = state.borrow();
            if s.ready < HEADERS_RECEIVED {
                return Err(INVALID);
            }
            if name == "getAllResponseHeaders" {
                let shown = s.headers.iter().filter(|(k, _)| k != "set-cookie" && k != "set-cookie2");
                return Ok(Value::str(shown.map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\r\n")));
            }
            let wanted = arg(0);
            let found = s.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(&wanted));
            return Ok(Value::str(found.map_or("", |(_, v)| v)));
        }
        "abort" => {
            let (generation, sending) = {
                let s = state.borrow();
                (s.generation + 1, s.request.is_none() && (OPENED..DONE).contains(&s.ready))
            };
            if let Some(old) = state.borrow().ticket.upgrade() {
                old.cancel();
            }
            *state.borrow_mut() = State { generation, ..Default::default() };
            if sending {
                change(e, state, obj, DONE);
                event(e, obj, "onabort");
                if state.borrow().generation == generation {
                    event(e, obj, "onloadend")
                }
            }
            if state.borrow().generation == generation {
                state.borrow_mut().ready = UNSENT;
            }
        }
        // It says how to read a response, which is UTF-8 in all that need it.
        "overrideMimeType" => {}
        "send" => {
            let network = e.provided::<Network>().map(|n| n.0.clone());
            let check = {
                let s = state.borrow();
                let req = s.request.as_ref().ok_or(INVALID)?;
                network.as_ref().map_or(Ok(()), |n| n.check(req))
            };
            if let Err(message) = check {
                state.borrow_mut().request = None;
                e.warn(&Error::new(message));
                return Ok(Value::Undefined);
            }
            let (mut req, generation, sync) = {
                let mut s = state.borrow_mut();
                let req = s.request.take().ok_or(INVALID)?;
                (req, s.generation, s.sync)
            };
            typed(&mut req);
            if !matches!(req.method.as_str(), "HEAD" | "GET" | "DELETE") && a.first().is_some_and(|v| !v.is_nullish()) {
                req.body = arg(0).into_bytes()
            }
            let wake = e.waker();
            let (tx, rx) = mpsc::channel();
            // The engine owns XHR through delivery. A dialog can send a
            // save request and close before the transport even starts.
            let ticket = Rc::new(Ticket::new(None));
            state.borrow_mut().ticket = Rc::downgrade(&ticket);
            let done = move |result| {
                if tx.send(result).is_ok() && !sync {
                    wake()
                }
            };
            if let Some(n) = network {
                ticket.start(n, req, sync, done)
            } else {
                done(Err("No network transport installed".into()))
            }
            let pending = Pending { ticket, state: state.clone(), generation, obj: obj.clone(), rx };
            if sync {
                pending.finish(e, pending.rx.recv().unwrap_or_else(|_| Err("Transport stopped".into())))
            } else {
                e.on_poll(drain);
                e.provided_or(Inbox::default).0.borrow_mut().push(pending);
            }
        }
        _ => return Err(INVALID),
    }
    Ok(Value::Undefined)
}

pub(crate) fn register(e: &Engine) {
    // Local host functions are callable but not constructable. Keep the JS constructor on the JS heap.
    const FACTORY: &str = r#"init => {
        function XMLHttpRequest() {
            init(this, (name, get) => Object.defineProperty(this, name, { get, enumerable: true }));
            this.responseType = "";
        }
        ["UNSENT", "OPENED", "HEADERS_RECEIVED", "LOADING", "DONE"].forEach((name, value) => {
            for (const on of [XMLHttpRequest, XMLHttpRequest.prototype])
                Object.defineProperty(on, name, { value, enumerable: true });
        });
        return XMLHttpRequest;
    }"#;
    let spec = FunctionSpec::expression("", 0..FACTORY.len());
    let code =
        compile_functions("request.js", FACTORY, &[spec], |_, _| Resolution::Global).expect("constructor expression");
    let weak = e.downgrade();
    e.js().with(|ctx| {
        let init = ctx
            .local_fn("init", move |ctx, args| {
                let (obj, define) = (args.get(0), args.get(1));
                let state = Rc::new(RefCell::new(State::default()));
                for name in [
                    "open",
                    "setRequestHeader",
                    "getResponseHeader",
                    "getAllResponseHeaders",
                    "send",
                    "abort",
                    "overrideMimeType",
                ] {
                    let state = state.clone();
                    let weak = weak.clone();
                    let f = ctx.local_fn(name, move |ctx, args| {
                        let Some(e) = weak.upgrade() else { return Ok(Val::undefined()) };
                        let js = e.js();
                        let obj = js.from_js(ctx, args.this());
                        let a: Vec<_> = (0..args.len()).map(|i| js.from_js(ctx, args.get(i))).collect();
                        match ctx.with_reentry(|| invoke(&e, &state, &obj, name, &a)) {
                            Ok(v) => Ok(js.to_js(ctx, &v)),
                            Err(fault) => Err(fault.thrown(ctx)),
                        }
                    })?;
                    ctx.set(obj, name, f)?;
                }
                for name in
                    ["readyState", "status", "statusText", "responseText", "responseXML", "response", "responseURL"]
                {
                    let (state, weak) = (state.clone(), weak.clone());
                    let get = ctx.local_fn(name, move |ctx, args| {
                        let Some(e) = weak.upgrade() else { return Ok(Val::undefined()) };
                        if name == "response" {
                            let kind = ctx.get(args.this(), "responseType")?;
                            let kind = e.js().from_js(ctx, kind).to_string();
                            return response(&e, ctx, &state, &kind);
                        }
                        read(&state, name).map(|v| e.js().to_js(ctx, &v)).map_err(|fault| fault.thrown(ctx))
                    })?;
                    let name = ctx.string(name);
                    ctx.call(define, Val::undefined(), &[name, get])?;
                }
                Ok(Val::undefined())
            })
            .expect("request initializer");
        let set = ctx.load_functions(&code, u32::MAX - 1).expect("constructor unit");
        let make = ctx.call_function(&set, 0, 0, Val::undefined(), &[]).expect("constructor factory");
        let ctor = ctx.call(make, Val::undefined(), &[init]).expect("constructor");
        ctx.set_global("XMLHttpRequest", ctor).expect("global constructor");
    })
}

impl Fault {
    fn thrown<'a>(&self, ctx: &mut HostCtx<'a>) -> Val<'a> {
        let error = ctx.error(self.1);
        let _ = ctx.set(error, "code", Val::num(self.0.into()));
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    struct Files;
    impl crate::Source for Files {
        fn unit(&self, url: &str) -> Result<Arc<dux_qml::unit::Unit>, Vec<Error>> {
            let source = r#"import QtQml
QtObject {
    property string result
    property string states: ""
    Component.onCompleted: {
        let x = new XMLHttpRequest()
        x.onreadystatechange = function() { states += x.readyState }
        x.open("GET", "https://example.invalid/data")
        x.responseType = "json"
        x.onload = function() { result = x.response.name + x.getResponseHeader("TEST") }
        x.send()
    }
}"#;
            Ok(Arc::new(dux_qml::compile(url, source).unwrap()))
        }
    }
    struct TestTransport(std::thread::ThreadId);
    impl Transport for TestTransport {
        fn request(&self, r: Request) -> Result<Response, String> {
            assert_ne!(self.0, std::thread::current().id());
            assert_eq!(r.method, "GET");
            assert_eq!(r.url, "https://example.invalid/data");
            Ok(Response {
                status: 200,
                reason: "OK".into(),
                headers: vec![("Test".into(), "!".into())],
                body: br#"{"name":"reply"}"#.to_vec(),
                url: None,
            })
        }
    }
    #[test]
    fn sends_and_receives() {
        let e = Engine::new(Files);
        e.provide(Rc::new(Network(Arc::new(TestTransport(std::thread::current().id())))));
        let o = e.create("file:///request.qml").unwrap();
        let start = Instant::now();
        while o.get_named("result").unwrap().to_string().is_empty() && start.elapsed() < Duration::from_secs(2) {
            e.poll();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(o.get_named("states").unwrap().to_string(), "1234");
        assert_eq!(o.get_named("result").unwrap().to_string(), "reply!");
        e.shut_down();
    }
    #[test]
    fn body_in_the_encoding_of_its_type() {
        let text = |kind: &str, body: &[u8]| {
            let headers = vec![("content-type".into(), kind.into())];
            State { headers, body: body.to_vec(), ..State::default() }.text()
        };
        for (charset, body) in [
            ("utf-16le", &b"h\0i\0"[..]),
            ("UTF-16LE", b"\xff\xfeh\0i\0"),
            ("\"utf16le\"", b"h\0i\0"),
            ("utf-16be", b"\0h\0i"),
            ("utf-16", b"h\0i\0"),
            ("utf-16", b"\xff\xfeh\0i\0"),
            ("utf-16", b"\xfe\xff\0h\0i"),
            ("utf-32le", b"h\0\0\0i\0\0\0"),
            ("utf-32be", b"\0\0\0h\0\0\0i"),
            ("utf-32", b"h\0\0\0i\0\0\0"),
            ("utf-32", b"\0\0\xfe\xff\0\0\0h\0\0\0i"),
            ("utf-8", b"\xef\xbb\xbfhi"),
        ] {
            assert_eq!(text(&format!("text/plain; charset={charset}"), body), "hi", "{charset} {body:?}");
        }
        for body in [&b"hi"[..], b"\xef\xbb\xbfhi", b"\xff\xfeh\0i\0", b"\xfe\xff\0h\0i", b"\xff\xfe\0\0h\0\0\0i\0\0\0"]
        {
            assert_eq!(text("text/plain", body), "hi", "{body:?}");
        }
        assert_eq!(text("text/plain; charset=utf-16le", b"h\0i"), "h");
        assert_eq!(text("text/plain; charset=utf-32le", b"h\0\0\0\0\0\x11\0"), "h\u{fffd}");
        assert_eq!(text("text/plain; charset=iso-8859-1", b"h\xe4"), "h\u{e4}");
        assert_eq!(text("text/plain; charset=us-ascii", b"h\xe4"), "h\u{fffd}");
    }
    #[test]
    fn a_panic_in_the_transport_is_an_answer() {
        struct Panics;
        impl Transport for Panics {
            fn request(&self, _: Request) -> Result<Response, String> {
                panic!("as the test wants")
            }
        }
        let (answer, answered) = std::sync::mpsc::channel();
        let ticket = queue::Ticket::new(None);
        ticket.start(Arc::new(Panics), Request::default(), false, move |r| answer.send(r.err()).unwrap());
        let error = answered.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(error.as_deref(), Some("The transport panicked"));
    }
}
