//! Connections kept for the next request to the same server.
//! The connector and the resolver use ureq's `unversioned` API, which can change with a minor version of it.
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak, mpsc},
    time::{Duration, SystemTime},
};
use ureq::{
    Agent, Error, Timeout,
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{ResolvedSocketAddrs, Resolver},
        transport::{ConnectionDetails, Connector, NextTimeout, ShutdownHandle, Transport, time},
    },
};
use url::{Position, Url};

use super::reach::{self, Names};

/// How long an unused connection is kept, as in Qt.
pub const KEEP: Duration = Duration::from_secs(120);
/// The same for a request that can't be sent again if the server has given the connection up.
const KEEP_ONCE: Duration = Duration::from_secs(15);
/// Each has what it reads into. There are more requests than this at the same time only while many servers are slow.
const IDLE: usize = 24;
/// A proxy can have a limit for all there are. That of the sandbox takes this many, also of what else connects, and lets
/// others wait for the place of one.
const PLACES: usize = 24;
/// So unused ones above this many, with those in use, are only kept for a request that comes right after.
const AT_PROXY: usize = 16;
const SOON: Duration = Duration::from_secs(1);
/// Shorter than a WebSocket or a request waits to be connected, as the place at the proxy may be what it waits for.
const KEEP_AT_PROXY: Duration = Duration::from_secs(20);
/// The network isn't expected to change between requests closer to each other than this.
const SETTLED: Duration = Duration::from_secs(1);

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether sending it twice does what sending it once does.
pub fn repeatable(method: &str) -> bool {
    matches!(method, "GET" | "HEAD" | "OPTIONS" | "PUT" | "DELETE")
}

/// What ureq tells connections apart by.
fn origin(url: &Url) -> &str {
    &url[..Position::BeforePath]
}

#[derive(Default)]
pub struct Pool {
    pub(super) config: OnceLock<Config>,
    connector: Arc<reach::Connects>,
    idle: Mutex<Idle>,
    /// One is held by each line, also while it is used.
    lines: Arc<()>,
}

#[derive(Default)]
struct Idle {
    /// The one used last is at the end.
    lines: Vec<Line>,
    /// While a thread waits to close them. Dropping this ends its wait.
    watch: Option<mpsc::Sender<()>>,
    /// It looks again soon.
    hurries: bool,
}

/// An agent for one transfer at a time, so that `Agent::shutdown` disturbs no other, with at most one connection.
pub struct Line {
    pub agent: Agent,
    origin: String,
    seen: Arc<Mutex<Seen>>,
    /// Not an `Instant`, which stands still while a laptop sleeps.
    since: SystemTime,
    _counted: Arc<()>,
}

/// The newest connection of an agent.
#[derive(Default)]
struct Seen {
    /// How many there were.
    count: usize,
    socket: Option<Weak<dyn ShutdownHandle>>,
    /// Of each address of the server with a way to it, as ureq doesn't tell which of them answered.
    route: Vec<(SocketAddr, IpAddr)>,
}

impl Line {
    pub fn is_to(&self, url: &Url) -> bool {
        self.origin == origin(url)
    }

    /// Stays the same as long as no other connection is opened, and is 0 before the first.
    pub fn connections(&self) -> usize {
        lock(&self.seen).count
    }

    fn open(&self) -> bool {
        lock(&self.seen).socket.as_ref().is_some_and(|socket| socket.strong_count() != 0)
    }

    /// Longer than any limit if the clock was set back.
    fn unused(&self, now: SystemTime) -> Duration {
        now.duration_since(self.since).unwrap_or(Duration::MAX)
    }

    /// After a VPN or another network came up, nothing may arrive on an old connection, not even an error.
    fn same_route(&self) -> bool {
        lock(&self.seen).route.iter().all(|(to, from)| source(*to) == Some(*from))
    }
}

impl Pool {
    /// The time is read with the lock held, so that no line can have been put back after it.
    fn idle(&self) -> (MutexGuard<'_, Idle>, SystemTime) {
        let idle = lock(&self.idle);
        (idle, SystemTime::now())
    }

    /// A kept connection to the server of `url`, or an agent that will open one.
    pub fn take(&self, url: &Url, method: &str, config: fn() -> Config) -> Line {
        let limit = if repeatable(method) { KEEP } else { KEEP_ONCE };
        loop {
            let (mut idle, now) = self.idle();
            let Some(i) = idle.lines.iter().rposition(|line| line.is_to(url) && line.unused(now) < limit) else {
                break;
            };
            let line = idle.lines.remove(i);
            drop(idle);
            if line.unused(now) < SETTLED || line.same_route() {
                return line;
            }
        }
        self.fresh(url, config)
    }

    pub fn fresh(&self, url: &Url, config: fn() -> Config) -> Line {
        let seen = Arc::<Mutex<Seen>>::default();
        let opener = Opener { connector: self.connector.clone(), seen: seen.clone() };
        let config = self.config.get_or_init(config).clone();
        if config.proxy().is_some() {
            self.make_room(1);
        }
        let agent = Agent::with_parts(config, opener, Later);
        Line { agent, origin: origin(url).into(), seen, since: SystemTime::now(), _counted: self.lines.clone() }
    }

    fn has_proxy(&self) -> bool {
        self.config.get().is_some_and(|config| config.proxy().is_some())
    }

    fn count(&self) -> usize {
        Arc::strong_count(&self.lines) - 1
    }

    /// For so many more at the proxy, if unused ones have the places.
    fn make_room(&self, more: usize) {
        let mut idle = self.idle().0;
        let over = (self.count() + more).saturating_sub(PLACES).min(idle.lines.len());
        let oldest = idle.lines.drain(..over).collect::<Vec<_>>();
        drop(idle);
        drop(oldest);
    }

    /// For a connection through the proxy that is no request's. It has a place there as long as this is held.
    #[cfg(any(unix, test))]
    pub fn place(&self) -> Arc<()> {
        self.make_room(1);
        self.lines.clone()
    }

    /// Keeps the connection, if the server left it open.
    pub fn put(self: &Arc<Self>, mut line: Line) {
        if !line.open() {
            return;
        }
        let has_proxy = self.has_proxy();
        let (mut idle, now) = self.idle();
        line.since = now;
        idle.lines.push(line);
        let oldest = (idle.lines.len() > IDLE).then(|| idle.lines.remove(0));
        let hurries = has_proxy && self.count() > AT_PROXY && !idle.hurries;
        idle.hurries |= hurries;
        match &idle.watch {
            Some(watch) if hurries => _ = watch.send(()),
            Some(_) => {}
            // Without a thread the next one put back tries again.
            None => _ = self.watch(&mut idle),
        }
        drop(idle);
        drop(oldest);
        if has_proxy {
            self.make_room(0)
        }
    }

    /// Closes unused connections on a thread, until none is left or the pool is gone.
    fn watch(self: &Arc<Self>, idle: &mut Idle) -> std::io::Result<()> {
        let pool = Arc::downgrade(self);
        let (sender, gone) = mpsc::channel();
        std::thread::Builder::new().name("http-idle".into()).spawn(move || {
            while let Some(next) = pool.upgrade().and_then(|pool| pool.close_unused()) {
                if gone.recv_timeout(next) == Err(mpsc::RecvTimeoutError::Disconnected) {
                    break;
                }
            }
        })?;
        idle.watch = Some(sender);
        Ok(())
    }

    /// Returns when to look again, if any connection is left.
    fn close_unused(&self) -> Option<Duration> {
        let (keep, most) = if self.has_proxy() { (KEEP_AT_PROXY, AT_PROXY) } else { (KEEP, usize::MAX) };
        let (mut idle, now) = self.idle();
        // The oldest come first.
        let limit = |over: &mut usize| if std::mem::replace(over, over.saturating_sub(1)) > 0 { SOON } else { keep };
        let mut over = self.count().saturating_sub(most);
        let old = idle.lines.extract_if(.., |line| line.unused(now) >= limit(&mut over)).collect::<Vec<_>>();
        let mut over = (self.count() - old.len()).saturating_sub(most);
        idle.hurries = over > 0;
        let next = idle.lines.iter().map(|line| limit(&mut over).saturating_sub(line.unused(now))).min();
        if next.is_none() {
            idle.watch = None;
        }
        drop(idle);
        drop(old);
        next
    }
}

/// The address of ours that packets to `to` leave from. Sends nothing.
fn source(to: SocketAddr) -> Option<IpAddr> {
    let any = if to.is_ipv4() { IpAddr::V4(Ipv4Addr::UNSPECIFIED) } else { IpAddr::V6(Ipv6Addr::UNSPECIFIED) };
    let socket = UdpSocket::bind((any, 0)).ok()?;
    socket.connect(to).ok()?;
    Some(socket.local_addr().ok()?.ip())
}

/// Stands for the addresses of a name that isn't looked up yet.
const LATER: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);

/// ureq asks for the addresses before it looks whether it has a connection. Only `Opener` needs them.
#[derive(Debug)]
struct Later;

impl Resolver for Later {
    fn resolve(&self, _: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        let mut addrs = self.empty();
        addrs.push(LATER);
        Ok(addrs)
    }
}

struct Opener {
    /// Shared, for the root certificates and TLS sessions it holds.
    connector: Arc<reach::Connects>,
    seen: Arc<Mutex<Seen>>,
}

impl std::fmt::Debug for Opener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Opener")
    }
}

impl Connector for Opener {
    type Out = Box<dyn Transport>;

    fn connect(&self, details: &ConnectionDetails, chained: Option<()>) -> Result<Option<Self::Out>, Error> {
        // A proxy looks the name up itself, and has its own address already.
        let addrs = if details.addrs.first() == Some(&LATER) {
            let after = details.config.timeouts().resolve.map_or(time::Duration::NotHappening, Into::into);
            let timeout = NextTimeout { after, reason: Timeout::Resolve, ..Default::default() };
            Names.resolve(details.uri, details.config, timeout)?
        } else {
            details.addrs.clone()
        };
        lock(&self.seen).route = addrs.iter().filter_map(|to| Some((*to, source(*to)?))).collect();
        let (seen, register) = (self.seen.clone(), details.register_shutdown.clone());
        let details = ConnectionDetails {
            uri: details.uri,
            addrs,
            config: details.config,
            // All have the same TLS settings. For those of a request ureq would parse the roots at each connection.
            request_level: false,
            resolver: &Names,
            now: (details.current_time)(),
            timeout: details.timeout,
            current_time: details.current_time.clone(),
            run_connector: details.run_connector.clone(),
            register_shutdown: Arc::new(move |socket| {
                let mut seen = lock(&seen);
                // Not at each call, as one that has to wait comes again.
                seen.count += 1;
                seen.socket = Some(socket.clone());
                drop(seen);
                register(socket)
            }),
        };
        self.connector.connect(&details, chained)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{Client, config, config_with};
    use dux_engine::xhr::{Request, Response, Ticket, Transport};
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        time::Instant,
    };
    use ureq::tls::{Certificate, RootCerts};

    /// For 127.0.0.1, signed by itself and valid for a hundred years.
    const CERTIFICATE: &[u8] = include_bytes!("../../../../tests/network/localhost.pem");

    type Requests = Arc<Mutex<Vec<(usize, String)>>>;

    /// Notes the number of the connection each request came on, with its method and path.
    fn serve() -> (String, Requests) {
        serve_with(None)
    }

    fn serve_with(tls: Option<Arc<rustls::ServerConfig>>) -> (String, Requests) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let scheme = if tls.is_some() { "https" } else { "http" };
        let base = format!("{scheme}://{}", server.local_addr().unwrap());
        let requests = Requests::default();
        let seen = requests.clone();
        std::thread::spawn(move || {
            for (number, socket) in server.incoming().enumerate() {
                let (seen, tls, socket) = (seen.clone(), tls.clone(), socket.unwrap());
                std::thread::spawn(move || match tls {
                    Some(tls) => {
                        let session = rustls::ServerConnection::new(tls).unwrap();
                        answer(rustls::StreamOwned::new(session, socket), number, &seen)
                    }
                    None => answer(socket, number, &seen),
                });
            }
        });
        (base, requests)
    }

    /// Noted when the client closes a connection that waits for the answer to `/silent`.
    const CLOSED: &str = "closed";

    /// `/to/URL` redirects, `/last` is the last request answered on its connection, `/silent` gets no answer,
    /// `/long` one with a header of 70 KiB.
    fn answer(socket: impl Read + Write, number: usize, seen: &Mutex<Vec<(usize, String)>>) {
        let mut reader = BufReader::new(socket);
        let mut last = false;
        loop {
            let head = reader.by_ref().lines().map_while(Result::ok).take_while(|line| !line.is_empty());
            let head = head.collect::<Vec<_>>();
            let Some(first) = head.first().and_then(|line| line.strip_suffix(" HTTP/1.1")) else {
                return;
            };
            let length =
                head.iter().find_map(|line| line.to_lowercase().strip_prefix("content-length: ")?.parse().ok());
            reader.read_exact(&mut vec![0; length.unwrap_or(0)]).unwrap();
            lock(seen).push((number, first.into()));
            if last {
                return;
            }
            let is = |path| first.ends_with(path) && !first.contains("/to/");
            last = is("/last");
            if is("/silent") {
                assert!(!matches!(reader.read(&mut [0]), Ok(1..)));
                lock(seen).push((number, CLOSED.into()));
                return;
            }
            if is("/long") {
                // The client may hang up before the end.
                _ = write!(
                    reader.get_mut(),
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nX: {}\r\n\r\n",
                    "x".repeat(70 << 10)
                );
                continue;
            }
            if first.starts_with("CONNECT ") {
                write!(reader.get_mut(), "HTTP/1.1 200 OK\r\n\r\n").unwrap();
                continue;
            }
            let to = first.split_once("/to/").map(|(_, to)| format!("302 Found\r\nLocation: {to}"));
            let status = to.unwrap_or("200 OK".into());
            write!(reader.get_mut(), "HTTP/1.1 {status}\r\nContent-Length: 2\r\n\r\nok").unwrap();
        }
    }

    fn client() -> Client {
        Client { pool: Arc::default(), stall: None, secure: false }
    }

    fn ask(client: &Client, method: &str, url: String) -> Result<Response, String> {
        let body = if method == "GET" { vec![] } else { b"abc".to_vec() };
        client.request(Request { method: method.into(), url, body, ..Default::default() })
    }

    fn numbers(requests: &Requests) -> Vec<usize> {
        lock(requests).iter().map(|(number, _)| *number).collect()
    }

    fn kept(client: &Client) -> usize {
        lock(&client.pool.idle).lines.len()
    }

    #[test]
    fn servers_in_turn_keep_a_connection_each() {
        let client = client();
        let servers = [serve(), serve(), serve()];
        for _ in 0..5 {
            for (base, _) in &servers {
                assert_eq!(ask(&client, "GET", format!("{base}/")).unwrap().body, b"ok");
            }
        }
        for (_, requests) in &servers {
            assert_eq!(numbers(requests), [0; 5]);
        }
    }

    #[test]
    fn redirects_to_another_server_keep_both_connections() {
        let client = client();
        let [(from, first), (to, second)] = [serve(), serve()];
        for _ in 0..4 {
            assert_eq!(ask(&client, "GET", format!("{from}/to/{to}/end")).unwrap().url, Some(format!("{to}/end")));
        }
        assert_eq!((numbers(&first), numbers(&second)), (vec![0; 4], vec![0; 4]));
    }

    #[test]
    fn only_a_repeatable_request_is_sent_again() {
        for (method, times) in [("GET", 2), ("PUT", 2), ("DELETE", 2), ("POST", 1), ("PATCH", 1)] {
            let client = client();
            let (base, requests) = serve();
            ask(&client, "GET", format!("{base}/last")).unwrap();
            let answer = ask(&client, method, format!("{base}/x"));
            assert_eq!(answer.is_ok(), times == 2, "{method}");
            let mut expected = vec![(0, "GET /last".into()), (0, format!("{method} /x")), (1, format!("{method} /x"))];
            expected.truncate(1 + times);
            assert_eq!(*lock(&requests), expected);
        }
        // Not when the connection is new.
        let client = client();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        let accepted = std::thread::spawn(move || {
            drop(server.accept().unwrap());
            server.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            server.accept().is_ok()
        });
        assert!(ask(&client, "GET", url).is_err());
        assert!(!accepted.join().unwrap());
    }

    #[test]
    fn a_kept_connection_needs_no_lookup() {
        let uri = "http://nobody.invalid/".parse().unwrap();
        assert_eq!(Later.resolve(&uri, &config(), NextTimeout::default()).unwrap()[..], [LATER]);
        let client = client();
        let (base, requests) = serve();
        let url = base.replace("127.0.0.1", "localhost");
        for _ in 0..3 {
            ask(&client, "GET", url.clone()).unwrap();
        }
        assert_eq!(lock(&client.pool.idle).lines[0].connections(), 1);
        assert_eq!(numbers(&requests), [0; 3]);
        assert!(ask(&client, "GET", "http://nobody.invalid/".into()).is_err());
    }

    #[test]
    fn a_proxy_looks_the_name_up() {
        let client = client();
        let (base, requests) = serve();
        let proxy = ureq::Proxy::new(&base).unwrap();
        client.pool.config.set(Agent::config_builder().proxy(Some(proxy)).build()).ok().unwrap();
        for _ in 0..2 {
            assert_eq!(ask(&client, "GET", "http://nobody.invalid/x".into()).unwrap().body, b"ok");
        }
        let expected = [(0, "CONNECT nobody.invalid:80"), (0, "GET /x"), (0, "GET /x")];
        assert_eq!(*lock(&requests), expected.map(|(number, line)| (number, line.to_owned())));
    }

    #[test]
    fn unused_connections_leave_room_at_a_proxy() {
        let client = client();
        let (base, requests) = serve();
        let proxy = ureq::Proxy::new(&base).unwrap();
        client.pool.config.set(Agent::config_builder().proxy(Some(proxy)).build()).ok().unwrap();
        let connected = || numbers(&requests).into_iter().max().map_or(0, |last| last + 1);
        let take = |host: usize| {
            let url = Url::parse(&format!("http://{host}.invalid")).unwrap();
            client.pool.take(&url, "GET", config)
        };
        let fetch = |host: usize| _ = ask(&client, "GET", format!("http://{host}.invalid/x")).unwrap();
        let age = |by| lock(&client.pool.idle).lines.iter_mut().for_each(|line| line.since -= by);
        // While many are in use, each is used again.
        let mut used = (100..).take(PLACES - 1).map(take).collect::<Vec<_>>();
        (0..5).for_each(|_| fetch(0));
        assert_eq!((connected(), kept(&client)), (1, 1));
        // A request to another server needs the place.
        used.push(take(200));
        assert_eq!(kept(&client), 0);
        fetch(0);
        assert_eq!(kept(&client), 0, "the others wait for its place");
        // So does what is no request's.
        used.pop();
        fetch(0);
        assert_eq!(kept(&client), 1);
        let place = client.pool.place();
        assert_eq!(kept(&client), 0);
        // Once nothing asks any more, there is room for what else connects.
        drop(place);
        used.clear();
        (0..PLACES).for_each(fetch);
        assert!(client.pool.close_unused().unwrap() <= SOON);
        age(SOON);
        assert!(client.pool.close_unused().unwrap() > SOON);
        assert_eq!(kept(&client), AT_PROXY);
        age(KEEP_AT_PROXY);
        assert_eq!(client.pool.close_unused(), None);
    }

    #[test]
    fn a_connection_is_used_only_while_it_can_be_trusted() {
        let (base, _) = serve();
        let url = Url::parse(&base).unwrap();
        let reused = |method: &str, change: fn(&mut Line)| {
            let client = client();
            ask(&client, "GET", base.clone()).unwrap();
            change(&mut lock(&client.pool.idle).lines[0]);
            client.pool.take(&url, method, config).connections() == 1
        };
        fn age(line: &mut Line, seconds: u64) {
            line.since -= Duration::from_secs(seconds);
        }
        assert!(reused("GET", |line| age(line, 110)));
        assert!(!reused("GET", |line| age(line, 121)));
        assert!(reused("POST", |line| age(line, 10)));
        assert!(!reused("POST", |line| age(line, 16)));
        assert!(!reused("GET", |line| line.since += Duration::from_secs(60)), "the clock was set back");
        const ELSEWHERE: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1));
        fn move_away(line: &mut Line) {
            lock(&line.seen).route[0].1 = ELSEWHERE;
        }
        assert!(reused("GET", move_away));
        assert!(!reused("GET", |line| {
            age(line, 2);
            move_away(line)
        }));
    }

    #[test]
    fn unused_connections_are_few_and_close() {
        let client = client();
        // Not one of the environment.
        client.pool.config.set(Agent::config_builder().proxy(None).build()).ok().unwrap();
        let servers = (0..IDLE + 2).map(|_| serve().0).collect::<Vec<_>>();
        for base in &servers {
            ask(&client, "GET", base.clone()).unwrap();
        }
        assert_eq!(kept(&client), IDLE);
        assert_eq!(lock(&client.pool.idle).lines[0].origin, servers[2]);
        let age = |lines: std::ops::Range<usize>, seconds| {
            for line in &mut lock(&client.pool.idle).lines[lines] {
                line.since -= Duration::from_secs(seconds);
            }
        };
        age(0..1, 90);
        assert!(client.pool.close_unused().unwrap() <= Duration::from_secs(30));
        assert_eq!(kept(&client), IDLE);
        age(0..1, 31);
        client.pool.close_unused().unwrap();
        assert_eq!(kept(&client), IDLE - 1);
        assert!(lock(&client.pool.idle).watch.is_some());
        age(0..IDLE - 1, 120);
        assert_eq!(client.pool.close_unused(), None);
        assert_eq!(kept(&client), 0);
        assert!(lock(&client.pool.idle).watch.is_none());
    }

    #[test]
    fn an_answer_with_too_long_a_header_is_no_lost_connection() {
        let client = client();
        let (base, requests) = serve();
        ask(&client, "GET", format!("{base}/")).unwrap();
        let error = ask(&client, "PUT", format!("{base}/long")).err().unwrap();
        assert!(error.contains("header is too big"), "{error}");
        assert_eq!(*lock(&requests), [(0, "GET /".to_owned()), (0, "PUT /long".to_owned())]);
    }

    fn soon(done: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while !done() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        done()
    }

    /// Asks for `url`, aborts it when `server` has got a request for `/silent`, and waits for its connection to close.
    fn abort(client: Arc<Client>, url: String, server: &Requests) {
        let ticket = Ticket::new(None);
        let request = Request { method: "GET".into(), url, ..Default::default() };
        ticket.start(client, request, false, |_| ());
        let count = |what: &str| lock(server).iter().filter(|(_, line)| line.ends_with(what)).count();
        assert!(soon(|| count("/silent") == 1));
        ticket.cancel();
        assert!(soon(|| count(CLOSED) == 1), "the server still waits");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(count("/silent"), 1, "sent again");
    }

    #[test]
    fn an_abort_reaches_the_server_redirected_to() {
        let [(from, _), (to, second)] = [serve(), serve()];
        abort(Arc::new(client()), format!("{from}/to/{to}/silent"), &second);
    }

    #[test]
    fn an_aborted_request_is_not_sent_again() {
        let client = Arc::new(client());
        let (base, requests) = serve();
        ask(&client, "GET", format!("{base}/")).unwrap();
        abort(client, format!("{base}/silent"), &requests);
        assert_eq!(numbers(&requests), [0; 3]);
    }

    fn secure_client() -> (Client, Arc<rustls::ServerConfig>) {
        let certificate = CertificateDer::from_pem_slice(CERTIFICATE).unwrap();
        let key = PrivateKeyDer::from_pem_slice(CERTIFICATE).unwrap();
        let client = client();
        let root = Certificate::from_der(&certificate).to_owned();
        client.pool.config.set(config_with(RootCerts::from([root].into_iter()))).ok().unwrap();
        let server = rustls::ServerConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![certificate], key)
            .unwrap();
        (client, Arc::new(server))
    }

    #[test]
    fn a_lost_secure_connection_is_opened_again() {
        for (method, times) in [("GET", 2), ("PUT", 2), ("POST", 1)] {
            let (client, tls) = secure_client();
            let (base, requests) = serve_with(Some(tls));
            ask(&client, "GET", format!("{base}/last")).unwrap();
            assert_eq!(ask(&client, method, format!("{base}/")).is_ok(), times == 2, "{method}");
            assert_eq!(numbers(&requests), [0, 0, 1][..=times], "{method}");
        }
    }

    #[test]
    fn a_connection_the_server_closes_is_not_kept() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.local_addr().unwrap());
        std::thread::spawn(move || {
            let mut reader = BufReader::new(server.accept().unwrap().0);
            while reader.read_line(&mut String::new()).unwrap() > 2 {}
            reader.get_mut().write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 0\r\n\r\n").unwrap();
        });
        let client = client();
        ask(&client, "GET", url).unwrap();
        assert_eq!(kept(&client), 0);
    }
}
