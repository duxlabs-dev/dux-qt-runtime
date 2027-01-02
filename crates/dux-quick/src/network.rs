//! XHR and Image share the host's HTTP connection pool. Both hooks run on workers.
use crate::image::{self, ImageProvider, ImageReply};
use dux_engine::{
    Engine,
    xhr::{Lane, Network, Request, Response, Transfer, Transport, Turn},
};
use dux_scene::Size;
use pool::{Line, Pool};
use reach::Reached;
use std::{
    io::Read as _,
    sync::{Arc, mpsc},
    time::Duration,
};
use ureq::ResponseExt as _;
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use url::Url;

mod pool;
mod reach;

/// What a WebSocket goes by too, as a proxy has few places for both.
#[cfg(unix)]
pub(crate) struct Shared(pub Arc<Pool>);

pub fn register(e: &Engine) {
    let pool = Arc::new(Pool::default());
    #[cfg(unix)]
    e.provided_or(|| Shared(pool.clone()));
    e.provided_or(|| Network(Arc::new(Client { pool: pool.clone(), stall: None, secure: false })));
    image::set_network_provider(e, Arc::new(Client { pool, stall: Some(TIMEOUT), secure: true }));
}

const TIMEOUT: Duration = Duration::from_secs(60);
const REDIRECTS: u32 = 10;
/// Of a picture, before it counts as one that is in memory.
const LITTLE: u64 = 1 << 16;

#[derive(Clone)]
struct Client {
    pool: Arc<Pool>,
    stall: Option<Duration>,
    /// Whether to refuse a redirect from https to http, which Qt does for images but not for XMLHttpRequest.
    secure: bool,
}

fn config() -> ureq::config::Config {
    let store = rustls_native_certs::load_native_certs();
    config_with(RootCerts::from(store.certs.iter().map(|der| Certificate::from_der(der.as_ref()).to_owned())))
}

fn config_with(roots: RootCerts) -> ureq::config::Config {
    let tls = TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls_rustcrypto::provider()))
        .root_certs(roots)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_resolve(Some(TIMEOUT))
        .timeout_connect(Some(TIMEOUT))
        .timeout_per_write(Some(TIMEOUT))
        // Half of what ureq takes, as a kept connection holds one, or two with TLS. It has to be longer than
        // the longest header accepted: a full one looks to ureq as if the server had closed the connection.
        .max_response_header_size(1 << 16)
        .input_buffer_size((1 << 16) + 1)
        .max_idle_connections(1)
        .max_idle_age(pool::KEEP)
        // Followed here, as ureq sends no body again.
        .max_redirects(0)
        .build()
}

fn redirected(from: &Url, to: &str, secure: bool) -> Result<Url, String> {
    let mut url = from.join(to).map_err(|e| e.to_string())?;
    url.set_fragment(None);
    match url.scheme() {
        "http" if secure && from.scheme() == "https" => Err("Insecure redirect".into()),
        "http" | "https" => Ok(url),
        _ => Err("Unsupported URL scheme".into()),
    }
}

/// Takes out what isn't for another server, and what is about a body that isn't sent again. Qt keeps all of it.
fn strip(headers: &mut Vec<(String, String)>, body: bool) {
    const BODY: [&str; 11] = [
        "content-encoding",
        "content-language",
        "content-location",
        "content-range",
        "content-type",
        "content-digest",
        "digest",
        "expect",
        "last-modified",
        "repr-digest",
        "trailer",
    ];
    headers.retain(|(name, _)| {
        let is = |other: &&str| name.eq_ignore_ascii_case(other);
        !is(&"authorization") && (body || !BODY.iter().any(is))
    });
}

fn file_policy(method: &str, allowed: impl Fn(&str) -> bool) -> Result<(), String> {
    let name = match method {
        "GET" => "QML_XHR_ALLOW_FILE_READ",
        "PUT" => "QML_XHR_ALLOW_FILE_WRITE",
        _ => return Err("XMLHttpRequest: Unsupported method used on a local file".into()),
    };
    if allowed(name) {
        return Ok(());
    }
    Err(format!(
        "XMLHttpRequest: Using {method} on a local file is disabled by default.\nSet {name} to 1 to enable this feature."
    ))
}

fn read(source: impl std::io::Read, transfer: &Transfer) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    read_to(&mut body, source, transfer)?;
    Ok(body)
}
fn read_to(body: &mut Vec<u8>, mut source: impl std::io::Read, transfer: &Transfer) -> Result<(), String> {
    let mut buf = [0; 16384];
    while !transfer.cancelled() {
        let n = source.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        if body.len() + n > 128 * 1024 * 1024 {
            return Err("response exceeds 128 MiB".into());
        }
        body.extend_from_slice(&buf[..n]);
    }
    Err("request cancelled".into())
}

fn file(url: &Url, req: &Request, transfer: &Transfer) -> Result<Response, String> {
    let path = crate::local_path(url).ok_or("Invalid file URL")?;
    if req.method == "PUT" {
        std::fs::write(path, &req.body).map_err(|e| e.to_string())?;
        return Ok(Response { status: 200, reason: "OK".into(), ..Default::default() });
    }
    let (f, _) = crate::open_regular(&path).map_err(|e| std::io::Error::from(e).to_string())?;
    let body = read(f, transfer)?;
    let headers = vec![("Content-Length".into(), body.len().to_string())];
    Ok(Response { status: 200, reason: "OK".into(), headers, body, url: None })
}

/// Whether the server had closed the connection, or did so before it answered.
fn lost(e: &ureq::Error) -> bool {
    use std::io::ErrorKind::*;
    matches!(e, ureq::Error::Io(e) if matches!(e.kind(), UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe))
}

/// Lets an abort of the transfer close the connection.
fn guard(line: &Line, transfer: &Transfer) -> Result<(), String> {
    let stop = line.agent.clone();
    transfer.interrupt_with(move || stop.shutdown())
}

impl Client {
    fn send(&self, line: &Line, url: &Url, req: &Request, reached: &mut Reached) -> Result<Answer, ureq::http::Error> {
        let mut builder = ureq::http::Request::builder().method(req.method.as_str()).uri(url.as_str());
        for (key, value) in &req.headers {
            builder = builder.header(key, value);
        }
        // Without a body no length of it either.
        if req.body.is_empty() && !matches!(req.method.as_str(), "POST" | "PUT" | "PATCH") {
            builder.body(()).map(|r| {
                // A long poll may stay silent. A large image may keep arriving
                // for minutes, but a stalled read must release its worker.
                let r = line.agent.configure_request(r).timeout_per_read(self.stall).build();
                reach::with(reached, || line.agent.run(r))
            })
        } else {
            builder.body(req.body.as_slice()).map(|r| reach::with(reached, || line.agent.run(r)))
        }
    }
}

type Answer = Result<ureq::http::Response<ureq::Body>, ureq::Error>;

impl Transport for Client {
    fn check(&self, req: &Request) -> Result<(), String> {
        if Url::parse(&req.url).is_ok_and(|url| url.scheme() == "file") {
            file_policy(&req.method, |name| std::env::var(name).as_deref() == Ok("1"))?;
        }
        Ok(())
    }

    fn host(&self, req: &Request) -> String {
        // With its port, as Qt counts connections.
        Url::parse(&req.url).map(|url| url.origin().ascii_serialization()).unwrap_or_default()
    }

    fn request(&self, req: Request) -> Result<Response, String> {
        self.transfer(req, &Transfer::default())
    }

    fn transfer(&self, req: Request, transfer: &Transfer) -> Result<Response, String> {
        let mut turn = self.turn(req, transfer);
        loop {
            match turn {
                Turn::Over(result) => return result,
                Turn::Unreachable(why) => return Err(why),
                Turn::Wait { until, then } => {
                    let (tx, rx) = mpsc::channel();
                    until(transfer, Box::new(move || _ = tx.send(())));
                    rx.recv().map_err(|_| "request cancelled")?;
                    turn = then(transfer);
                }
            }
        }
    }

    fn turn(&self, mut req: Request, transfer: &Transfer) -> Turn {
        let mut url = match Url::parse(&req.url) {
            Ok(url) => url,
            Err(e) => return Turn::Over(Err(e.to_string())),
        };
        match url.scheme() {
            "file" => return Turn::Over(self.check(&req).and_then(|()| file(&url, &req, transfer))),
            "http" | "https" => (),
            _ => return Turn::Over(Err("Unsupported URL scheme".into())),
        }
        url.set_fragment(None);
        // What Qt says of itself. Some servers refuse others.
        for (key, value) in [("User-Agent", "Mozilla/5.0"), ("Accept-Language", "en,*")] {
            if !req.headers.iter().any(|(name, _)| name.eq_ignore_ascii_case(key)) {
                req.headers.push((key.into(), value.into()));
            }
        }
        let reached = Reached::default();
        Exchange { client: self.clone(), url, req, redirects: 0, line: None, reached }.go(transfer)
    }

    fn lane(&self) -> Lane {
        if self.secure { Lane::Pictures } else { Lane::Requests }
    }
}

/// A request with what it has so far.
struct Exchange {
    client: Client,
    url: Url,
    req: Request,
    redirects: u32,
    /// Between turns.
    line: Option<Line>,
    reached: Reached,
}

impl Exchange {
    /// To the end, or to a server that has to be reached first. Nothing was sent to it by then.
    fn go(mut self, transfer: &Transfer) -> Turn {
        let result = self.run(transfer);
        let Some(need) = self.reached.need.take() else {
            // After a redirect it says nothing of the host that others wait for.
            return match result {
                Err(why) if self.reached.failed && self.redirects == 0 => Turn::Unreachable(why),
                result => Turn::Over(result),
            };
        };
        let (tx, rx) = mpsc::channel();
        Turn::Wait {
            until: Box::new(move |transfer, wake| {
                let done = move |found| {
                    _ = tx.send(found);
                    wake();
                };
                need.meet(transfer, Box::new(done));
            }),
            then: Box::new(move |transfer| {
                if let Ok(found) = rx.try_recv() {
                    self.reached.add(found);
                }
                self.go(transfer)
            }),
        }
    }

    fn run(&mut self, transfer: &Transfer) -> Result<Response, String> {
        let Self { client, url, req, redirects, line: held, reached } = self;
        let mut line = held.take().unwrap_or_else(|| client.pool.take(url, &req.method, config));
        guard(&line, transfer)?;
        let answer = loop {
            let before = line.connections();
            let mut answer = client.send(&line, url, req, reached).map_err(|e| e.to_string())?;
            // A server may close a kept connection at any time, also while the request is on its way.
            let kept = before != 0 && before == line.connections();
            if kept && pool::repeatable(&req.method) && answer.as_ref().is_err_and(lost) {
                line = client.pool.fresh(url, config);
                guard(&line, transfer)?;
                answer = client.send(&line, url, req, reached).map_err(|e| e.to_string())?;
            }
            if reached.need.is_some() {
                *held = Some(line);
                return Err("not there yet".into());
            }
            let mut answer = answer.map_err(|e| match e {
                // Windows has other words for it than Qt.
                ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    "io: Connection refused".into()
                }
                e => e.to_string(),
            })?;
            let status = answer.status().as_u16();
            let to = answer.headers().get("location").and_then(|to| std::str::from_utf8(to.as_bytes()).ok());
            let (301 | 302 | 303 | 307 | 308, Some(to)) = (status, to.filter(|to| !to.is_empty())) else {
                break answer;
            };
            if *redirects == REDIRECTS {
                return Err("too many redirects".into());
            }
            *redirects += 1;
            let again = matches!(status, 307 | 308) || matches!(req.method.as_str(), "GET" | "HEAD");
            // Qt also sends a body on to http, where others can read it.
            *url = redirected(url, to, client.secure || again && !req.body.is_empty())?;
            strip(&mut req.headers, again);
            if !again {
                req.method = "GET".into();
                req.body.clear();
            }
            // The connection is kept only if nothing is left to read.
            _ = std::io::copy(&mut answer.body_mut().as_reader().take(1 << 16), &mut std::io::sink());
            drop(answer);
            if !line.is_to(url) {
                if !transfer.detach() {
                    return Err("request cancelled".into());
                }
                client.pool.put(line);
                line = client.pool.take(url, &req.method, config);
                guard(&line, transfer)?;
            }
        };
        let end = answer.get_uri().to_string();
        let (parts, mut body) = answer.into_parts();
        let headers = parts
            .headers
            .iter()
            .map(|(k, v)| (k.to_string(), String::from_utf8_lossy(v.as_bytes()).into_owned()))
            .collect();
        let data = if client.lane() == Lane::Pictures {
            // One that stops after a little must not keep the others from arriving.
            let mut reader = body.as_reader();
            let mut data = read(reader.by_ref().take(LITTLE), transfer)?;
            if data.len() as u64 == LITTLE {
                transfer.receive()?;
                read_to(&mut data, reader, transfer)?;
            }
            data
        } else {
            read(body.as_reader(), transfer)?
        };
        drop(body);
        if transfer.detach() {
            client.pool.put(line);
        }
        Ok(Response {
            status: parts.status.as_u16(),
            reason: parts.status.canonical_reason().unwrap_or_default().into(),
            headers,
            body: data,
            url: Some(end),
        })
    }
}

impl ImageProvider for Client {
    fn transport(self: Arc<Self>) -> Option<Arc<dyn Transport>> {
        Some(self)
    }
    fn request(&self, _: &str, _: Size, _: f64, _: ImageReply) {
        unreachable!("images use the transport")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dux_engine::{Value, xhr::Ticket};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::mpsc,
    };

    #[test]
    fn progress_and_long_polls_have_no_total_deadline() {
        let limits = config().timeouts();
        assert_eq!(limits.global, None);
        assert!(limits.connect.is_some());
    }

    #[test]
    fn only_a_stalled_image_times_out() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        let pool = Arc::new(Pool::default());
        let server = std::thread::spawn(move || {
            for delay in [80, 550, 550] {
                let (mut socket, _) = server.accept().unwrap();
                for line in BufReader::new(&socket).lines() {
                    if line.unwrap().is_empty() {
                        break;
                    }
                }
                write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 6\r\n\r\n").unwrap();
                for _ in 0..6 {
                    std::thread::sleep(Duration::from_millis(delay));
                    if socket.write_all(b"x").is_err() {
                        break;
                    }
                    if delay > 100 {
                        _ = socket.write_all(b"xxxxx");
                        break;
                    }
                }
            }
        });
        let fetch = |stall| {
            let client = Client { pool: pool.clone(), stall, secure: true };
            Transport::request(&client, Request { method: "GET".into(), url: url.clone(), ..Default::default() })
        };
        let limit = Some(Duration::from_millis(350));
        assert_eq!(fetch(limit).unwrap().body, b"xxxxxx");
        assert!(fetch(limit).is_err());
        assert_eq!(fetch(None).unwrap().body, b"xxxxxx");
        server.join().unwrap();
    }

    #[test]
    fn redirects() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let answers = ["307 Again\r\nLocation: /same", "302 Found\r\nLocation: /other", "200 OK"];
            answers.map(|answer| {
                let (mut socket, _) = server.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let lines = reader.by_ref().lines().map(|line| line.unwrap().to_lowercase());
                let head = lines.take_while(|line| !line.is_empty()).collect::<Vec<_>>();
                let length = head.iter().find_map(|line| line.strip_prefix("content-length: "));
                let mut body = vec![0; length.map_or(0, |length| length.parse().unwrap())];
                reader.read_exact(&mut body).unwrap();
                write!(socket, "HTTP/1.1 {answer}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
                let has = |name: &str| head.iter().any(|line| line.starts_with(name));
                let request = head[0].trim_end_matches(" http/1.1").to_owned();
                (request, String::from_utf8(body).unwrap(), has("authorization:"), has("content-type:"))
            })
        });
        let client = Client { pool: Arc::default(), stall: None, secure: false };
        let headers = [("Authorization", "secret"), ("Content-Type", "text/plain")];
        let request = Request {
            method: "POST".into(),
            url: format!("{base}/first"),
            headers: headers.map(|(name, value)| (name.into(), value.into())).into(),
            body: b"abc".into(),
        };
        let answer = client.transfer(request, &Transfer::default());
        assert_eq!(answer.unwrap().url, Some(format!("{base}/other")));
        let seen = |request: &str, body: &str, secret, typed| (request.to_owned(), body.to_owned(), secret, typed);
        assert_eq!(
            served.join().unwrap(),
            [
                seen("post /first", "abc", true, true),
                seen("post /same", "abc", false, true),
                seen("get /other", "", false, false)
            ]
        );

        let [http, https] = ["http://a/", "https://a/"].map(|url| Url::parse(url).unwrap());
        assert!(redirected(&https, "http://b/", true).is_err());
        assert!(redirected(&https, "http://b/", false).is_ok());
        assert!(redirected(&http, "https://b/", true).is_ok());
        assert!(redirected(&http, "file:///b", false).is_err());
    }

    #[test]
    fn file_access() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let url = Url::parse(&format!("file://{}", path.display())).unwrap();
        assert!(file_policy("GET", |_| false).is_err());
        assert!(file_policy("GET", |name| name.ends_with("READ")).is_ok());
        assert!(file_policy("PUT", |name| name.ends_with("READ")).is_err());
        assert!(file_policy("POST", |_| true).is_err());
        assert!(file_policy("HEAD", |_| true).is_err());
        let read = file(&url, &Request::default(), &Transfer::default());
        assert_eq!(read.unwrap().body, std::fs::read(path).unwrap());
        // Windows refuses its devices in other ways, and Wine shows this one as an ordinary file.
        #[cfg(unix)]
        assert!(file(&Url::parse("file:///dev/null").unwrap(), &Request::default(), &Transfer::default()).is_err());
    }

    #[test]
    fn worker_replies() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let thread = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut socket, _) = server.accept().unwrap();
                let mut reader = BufReader::new(&socket);
                let mut lines = reader.by_ref().lines().map(Result::unwrap);
                let first = lines.next().unwrap();
                let headers = lines.take_while(|line| !line.is_empty()).collect::<Vec<_>>();
                let (code, body) = if first.starts_with("POST /data ") {
                    assert!(headers.iter().any(|h| h.eq_ignore_ascii_case("test: hello")));
                    let mut buf = [0; 3];
                    reader.read_exact(&mut buf).unwrap();
                    assert_eq!(&buf, b"abc");
                    ("404 Not Found", "missing")
                } else {
                    assert!(first.starts_with("GET /icon.svg "));
                    (
                        "200 OK",
                        r#"<svg xmlns="http://www.w3.org/2000/svg" width="7" height="9"><rect width="7" height="9"/></svg>"#,
                    )
                };
                write!(
                    socket,
                    "HTTP/1.1 {code}\r\nConnection: close\r\nTest: reply\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let o = crate::fixture::create(
            r#"import QtQuick
Image {
    property string result
    function load(base) {
        let x = new XMLHttpRequest()
        x.open("POST", base + "/data")
        x.setRequestHeader("Test", "hello")
        x.onload = function() { result = x.status + x.responseText + x.getResponseHeader("TEST") }
        x.onerror = function() { result = x.statusText }
        x.send("abc")
        source = base + "/icon.svg"
    }
}"#,
        );
        let e = o.engine();
        let (tx, rx) = mpsc::channel();
        e.set_waker(Arc::new(move || {
            let _ = tx.send(std::thread::current().name().unwrap_or("").to_string());
        }));
        e.invoke(&o, "load", &[Value::str(base)]).unwrap().unwrap();
        let mut threads = Vec::new();
        for _ in 0..2 {
            threads.push(rx.recv_timeout(Duration::from_secs(5)).unwrap());
            e.poll();
        }
        threads.sort();
        assert_eq!(threads, ["qml-request", "quick-worker"]);
        assert_eq!(o.get_named("result").unwrap().to_string(), "404missingreply");
        assert_eq!(o.get_named("implicitWidth").unwrap().number(), 7.);
        thread.join().unwrap();
        e.shut_down();
    }

    #[test]
    fn xhr_and_images_have_six_connections_each_and_cancel_queued_work() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let o = crate::fixture::create(
            r#"import QtQuick
Image {
    property var requests: []
    function load(base) {
        for(let i=0;i<7;++i) {
            let x=new XMLHttpRequest()
            x.open("GET",base+"/"+i)
            x.send()
            requests.push(x)
        }
        source=base+"/image"
    }
    function stop() { requests[6].abort(); source="" }
}"#,
        );
        let e = o.engine();
        e.invoke(&o, "load", &[Value::str(base)]).unwrap().unwrap();
        let mut sockets = Vec::new();
        let mut paths = Vec::new();
        let start = std::time::Instant::now();
        while sockets.len() < 7 {
            assert!(start.elapsed() < Duration::from_secs(5));
            if let Ok((s, _)) = server.accept() {
                s.set_nonblocking(false).unwrap();
                let mut lines = BufReader::new(&s).lines().map(Result::unwrap);
                paths.push(lines.next().unwrap().split(' ').nth(1).unwrap().to_owned());
                lines.take_while(|line| !line.is_empty()).for_each(drop);
                sockets.push(s)
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        paths.sort();
        assert_eq!(paths, ["/0", "/1", "/2", "/3", "/4", "/5", "/image"]);
        std::thread::sleep(Duration::from_millis(100));
        assert!(server.accept().is_err(), "seventh connection of the requests");
        e.invoke(&o, "stop", &[]).unwrap().unwrap();
        for mut s in sockets {
            // The picture's is closed.
            _ = s.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
        }
        std::thread::sleep(Duration::from_millis(150));
        assert!(server.accept().is_err(), "cancelled request reached the server");
        e.shut_down();
    }

    #[test]
    fn a_small_picture_waits_for_no_large_one() {
        // Each says how long its answer is, and sends as much of it as counts as little.
        let serve = |length: usize| {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", server.local_addr().unwrap());
            std::thread::spawn(move || {
                let mut sockets = Vec::new();
                for mut socket in server.incoming().map_while(Result::ok) {
                    BufReader::new(&socket).lines().map_while(Result::ok).take_while(|l| !l.is_empty()).for_each(drop);
                    write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n").unwrap();
                    socket.write_all(&vec![0; length.min(LITTLE as usize)]).unwrap();
                    sockets.push(socket);
                }
            });
            url
        };
        let client = Arc::new(Client { pool: Arc::default(), stall: Some(TIMEOUT), secure: true });
        let ask = |url: &str| {
            let (answer, answers) = mpsc::channel();
            let ticket = Ticket::new(None);
            let req = Request { method: "GET".into(), url: url.into(), ..Default::default() };
            ticket.start(client.clone(), req, false, move |r| _ = answer.send(r.map(|r| r.body.len())));
            (ticket, answers)
        };
        let large = [(); 2].map(|()| serve(1 << 20));
        let small = serve(1000);
        let stalled: Vec<_> = (0..12).map(|i| ask(&large[i % 2])).collect();
        for _ in 0..50 {
            assert_eq!(ask(&small).1.recv_timeout(Duration::from_secs(20)), Ok(Ok(1000)));
        }
        drop(stalled);
    }

    #[test]
    fn destroying_owner_stops_only_images_and_shutdown_stops_xhr() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let o = crate::fixture::create(
            r#"import QtQuick
Image {
    function start(base) {
        let x=new XMLHttpRequest()
        x.open("GET",base+"/request")
        x.send()
        source=base+"/image"
    }
}"#,
        );
        let e = o.engine();
        e.invoke(&o, "start", &[Value::str(format!("http://{}", server.local_addr().unwrap()))]).unwrap().unwrap();
        let sockets = (0..2)
            .map(|_| {
                let (s, _) = server.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut reader = BufReader::new(s);
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                while !reader.fill_buf().unwrap().is_empty() {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line == "\r\n" {
                        break;
                    }
                }
                (first, reader)
            })
            .collect::<Vec<_>>();
        o.destroy();
        let mut xhr = None;
        for (line, mut s) in sockets {
            if line.contains("/image") {
                assert_eq!(s.read(&mut [0]).unwrap(), 0);
            } else {
                s.get_ref().set_read_timeout(Some(Duration::from_millis(100))).unwrap();
                assert!(
                    matches!(s.read(&mut [0]),Err(e) if matches!(e.kind(),std::io::ErrorKind::WouldBlock|std::io::ErrorKind::TimedOut))
                );
                xhr = Some(s);
            }
        }
        e.shut_down();
        let mut xhr = xhr.unwrap();
        xhr.get_ref().set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        assert_eq!(xhr.read(&mut [0]).unwrap(), 0);
    }
}

#[cfg(test)]
mod bursts {
    use crate::{fixture, worker};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    const WAIT: Duration = Duration::from_secs(20);

    // Keep each HTTP/1.1 connection open for subsequent requests. Start
    // replying only after the sender has gone away on the engine thread.
    fn serve(stream: TcpStream) -> (usize, usize) {
        // macOS hands on the listener's mode.
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut reader = BufReader::new(stream);
        let (mut gets, mut posts) = (0, 0);
        loop {
            let mut first = String::new();
            if reader.read_line(&mut first).unwrap() == 0 {
                return (gets, posts);
            }
            let mut length = 0;
            loop {
                let mut header = String::new();
                assert_ne!(reader.read_line(&mut header).unwrap(), 0);
                if header == "\r\n" {
                    break;
                }
                if let Some(n) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse::<usize>().unwrap();
                }
            }
            if first.starts_with("POST /closed ") {
                assert_eq!(length, 200000);
                let mut bytes = vec![0; length];
                reader.read_exact(&mut bytes).unwrap();
                assert!(bytes.iter().all(|&b| b == b'y'));
                posts += 1;
            } else {
                assert!(first.starts_with("GET /"));
                gets += 1;
            }
            reader.get_mut().write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
        }
    }

    #[test]
    fn four_hundred_gets_and_a_post_from_a_closed_sender() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let source = include_str!("../../../tests/network/requests.qml").replace("BASE", &base);
        let o = fixture::create(source);
        o.engine().poll();
        let mut workers = vec![];
        let start = Instant::now();
        while !o.get_named("done").unwrap().truthy() {
            assert!(start.elapsed() < WAIT);
            if let Ok((socket, _)) = server.accept() {
                assert!(workers.len() < 6, "connections were not reused");
                workers.push(thread::spawn(move || serve(socket)));
            }
            o.engine().poll();
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(o.get_named("ok").unwrap().number(), 400.);
        assert!(o.get_named("saved").unwrap().truthy());
        drop(o);
        let mut totals = (0, 0);
        for worker in workers {
            let (gets, posts) = worker.join().unwrap();
            totals.0 += gets;
            totals.1 += posts;
        }
        assert_eq!(totals, (400, 1));
    }

    #[test]
    fn a_list_of_images_never_decodes_on_the_ui_thread() {
        // Hold the three workers. Any fallback to the calling thread would
        // deliver a reply at the first poll, before the gates open.
        let mut gates = Vec::new();
        for _ in 0..3 {
            let (open, gate) = mpsc::channel::<()>();
            gates.push(open);
            worker::submit(move || {
                let _ = gate.recv_timeout(WAIT);
            });
        }
        let o = fixture::create(include_str!("../../../tests/network/images.qml"));
        o.engine().poll();
        assert_eq!(o.get_named("ready").unwrap().number(), 0.);
        drop(gates);
        let start = Instant::now();
        while !o.get_named("done").unwrap().truthy() {
            assert!(start.elapsed() < WAIT);
            o.engine().poll();
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(o.get_named("ready").unwrap().number(), 1500.);
    }
}
