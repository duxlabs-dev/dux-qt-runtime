//! Client and server over a real socket.

use std::io::{self, Write};
use std::sync::mpsc;
use std::time::Duration;

use dux_services::io::Io;
use dux_services::ipc::{
    Client, Event, IpcRegistry, IpcValue, Server, WireFunction, WireProperty, WireSignal, WireTarget,
};
use dux_services::log::Logger;

mod common;
use common::{SharedOutput, TempDir, logger};

#[derive(Default)]
struct Registry {
    calls: Vec<String>,
}

impl IpcRegistry for Registry {
    fn targets(&self) -> Vec<WireTarget> {
        let pair = |name: &str, t: &str| (name.to_owned(), t.to_owned());
        let function = |name: &str, return_type: &str, arguments: Vec<_>| WireFunction {
            name: name.into(),
            return_type: return_type.into(),
            arguments,
        };
        vec![WireTarget {
            name: "demo".into(),
            functions: vec![
                function("add", "int", vec![pair("a", "int"), pair("b", "int")]),
                function("reset", "void", vec![]),
            ],
            properties: vec![WireProperty { name: "ratio".into(), type_name: "real".into() }],
            signals: vec![
                WireSignal { name: "changed".into(), argument: "value".into(), argument_type: "string".into() },
                WireSignal { name: "fired".into(), ..Default::default() },
            ],
        }]
    }

    fn call(&mut self, target: &str, function: &str, arguments: Vec<IpcValue>) -> IpcValue {
        self.calls.push(format!("{target}.{function}{arguments:?}"));
        match arguments[..] {
            [IpcValue::Int(a), IpcValue::Int(b)] => IpcValue::Int(a + b),
            _ => IpcValue::Void,
        }
    }

    fn read_property(&mut self, _: &str, _: &str) -> IpcValue {
        IpcValue::Real(0.5)
    }
}

struct Peer {
    dir: TempDir,
    server: Server,
    woken: mpsc::Receiver<()>,
    registry: Registry,
    output: SharedOutput,
    logger: Logger,
}

impl Peer {
    fn new() -> Self {
        let dir = TempDir::new();
        let (wake, woken) = mpsc::channel();
        let waker = std::sync::Arc::new(move || _ = wake.send(()));
        let server = Server::start(&dir.path().join("ipc.sock"), &Io::default(), &Logger::default(), waker).unwrap();
        let (logger, output) = logger();
        Self { dir, server, woken, registry: Registry::default(), output, logger }
    }

    /// Waits for a request and answers it.
    #[track_caller]
    fn answer(&mut self) {
        self.woken.recv_timeout(Duration::from_secs(10)).unwrap();
        for event in self.server.drain() {
            let Event::Request(request) = event else { panic!("unexpected exit") };
            request.answer(Some(&mut self.registry));
        }
    }

    /// Runs a client, answering `requests` of its requests, and returns what it printed.
    fn client(
        &mut self,
        requests: usize,
        run: impl FnOnce(&mut Client, &mut Vec<u8>) -> bool + Send + 'static,
    ) -> (bool, String) {
        let path = self.dir.path().join("ipc.sock");
        let logger = self.logger.clone();
        let client = std::thread::spawn(move || {
            let mut out = Vec::new();
            let worked = run(&mut Client::connect(&path, &logger).unwrap(), &mut out);
            (worked, String::from_utf8(out).unwrap())
        });
        for _ in 0..requests {
            self.answer();
        }
        let (worked, out) = client.join().unwrap();
        (worked, out + &self.output.take())
    }
}

#[test]
fn calls_functions() {
    let mut peer = Peer::new();
    let mut call = |function: &'static str, arguments: &[&str]| {
        let arguments: Vec<String> = arguments.iter().map(|a| a.to_string()).collect();
        peer.client(1, move |c, out| c.call_function("demo", function, &arguments, out).is_ok())
    };
    assert_eq!(call("add", &["2", "3"]), (true, "5\n".into()));
    assert_eq!(call("reset", &[]), (true, String::new()));
    assert_eq!(call("nope", &[]), (false, "Function not found.\n".into()));
    let definition = "Function definition: function add(a: int, b: int): int\n";
    let few = "Too few arguments provided (2 required but 1 were provided.)\n";
    assert_eq!(call("add", &["2"]), (false, format!("{few}{definition}")));
    let unreadable = "Unable to parse argument 2 as \"int\". Provided argument: \"x\"\n";
    assert_eq!(call("add", &["2", "x"]), (false, format!("{unreadable}{definition}")));
    assert_eq!(peer.registry.calls, ["demo.add[Int(2), Int(3)]", "demo.reset[]"]);
}

#[test]
fn describes_itself() {
    let mut peer = Peer::new();
    let mut query =
        |target: &'static str, name: &'static str| peer.client(1, move |c, _| c.query_metadata(target, name).is_ok());
    let all = "target demo\n  function add(a: int, b: int): int\n  function reset(): void\n  \
               property ratio: real\n  signal changed(value: string)\n  signal fired()\n";
    assert_eq!(query("", ""), (true, all.into()));
    assert_eq!(query("demo", ""), (true, all.into()));
    assert_eq!(query("demo", "ratio"), (true, "property ratio: real\n".into()));
    assert_eq!(query("demo", "nope"), (false, "Function not found.\n".into()));
    assert_eq!(query("nope", ""), (false, "Target not found.\n".into()));
}

#[test]
fn reads_properties() {
    let mut peer = Peer::new();
    let mut read = |name: &'static str| peer.client(1, move |c, out| c.get_property("demo", name, out).is_ok());
    assert_eq!(read("ratio"), (true, "0.5\n".into()));
    assert_eq!(read("nope"), (false, "Property not found.\n".into()));
}

struct Unwritable(io::ErrorKind);

impl Write for Unwritable {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(self.0.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn output_that_cannot_be_written_is_told() {
    let mut peer = Peer::new();
    let mut read = |error| peer.client(1, move |c, _| c.get_property("demo", "ratio", &mut Unwritable(error)).is_ok());
    let (worked, said) = read(io::ErrorKind::StorageFull);
    assert!(!worked && said.contains("Failed to write output: "), "{said}");
    assert_eq!(read(io::ErrorKind::BrokenPipe), (false, String::new()));
}

#[test]
fn forwards_signals() {
    let mut peer = Peer::new();
    let path = peer.dir.path().join("ipc.sock");
    let client = std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut client = Client::connect(&path, &Logger::default()).unwrap();
        client.listen_to_signal("demo", "changed", true, &mut out).unwrap();
        String::from_utf8(out).unwrap()
    });
    peer.answer();
    let start = std::time::Instant::now();
    // The connection's thread starts to listen after the answer, at a time nobody is told.
    while !client.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(10), "no signal came");
        peer.server.signal("demo", "other", &IpcValue::String("wrong".into()));
        peer.server.signal("demo", "changed", &IpcValue::String("a value".into()));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(client.join().unwrap(), "a value\n");
}

/// Stops reading after the first value until it is told to go on.
struct Stuck {
    lines: usize,
    first: mpsc::Sender<()>,
    go_on: mpsc::Receiver<()>,
}

impl Write for Stuck {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.lines == 0 && data.contains(&b'\n') {
            self.first.send(()).unwrap();
            self.go_on.recv().unwrap();
        }
        self.lines += data.iter().filter(|b| **b == b'\n').count();
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn hangs_up_on_a_listener_that_stopped_reading() {
    let mut peer = Peer::new();
    let path = peer.dir.path().join("ipc.sock");
    let ((first, stuck), (go_on, told)) = (mpsc::channel(), mpsc::channel());
    let client = std::thread::spawn(move || {
        let mut out = Stuck { lines: 0, first, go_on: told };
        let mut client = Client::connect(&path, &Logger::default()).unwrap();
        // Until the instance hangs up.
        _ = client.listen_to_signal("demo", "changed", false, &mut out);
        out.lines
    });
    peer.answer();
    let value = IpcValue::String("x".repeat(1000));
    let start = std::time::Instant::now();
    while stuck.try_recv().is_err() {
        assert!(start.elapsed() < Duration::from_secs(10), "no signal came");
        peer.server.signal("demo", "changed", &value);
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..20_000 {
        peer.server.signal("demo", "changed", &value);
    }
    go_on.send(()).unwrap();
    assert!((1..20_000).contains(&client.join().unwrap()));
}

#[test]
fn killing_waits_for_the_exit() {
    let peer = Peer::new();
    let path = peer.dir.path().join("ipc.sock");
    let client = std::thread::spawn(move || Client::connect(&path, &Logger::default()).unwrap().kill());
    peer.woken.recv_timeout(Duration::from_secs(10)).unwrap();
    let Some(Event::Exit(exit)) = peer.server.drain().next() else { panic!("no exit") };
    std::thread::sleep(Duration::from_millis(50));
    assert!(!client.is_finished());
    drop(exit);
    client.join().unwrap();
}

#[test]
fn an_owner_without_an_answer_hangs_up() {
    let peer = Peer::new();
    let path = peer.dir.path().join("ipc.sock");
    let client =
        std::thread::spawn(move || Client::connect(&path, &Logger::default()).unwrap().query_metadata("", "").is_ok());
    peer.woken.recv_timeout(Duration::from_secs(10)).unwrap();
    drop(peer.server.drain().next());
    assert!(!client.join().unwrap());
}

#[cfg(unix)]
#[test]
fn noise_is_dropped() {
    use std::io::{Read, Write};
    let mut peer = Peer::new();
    for noise in [&[9, 9, 9][..], &[3, 0xff, 0xff, 0xff, 0xf0], &[3, 0, 0]] {
        let mut stream = std::os::unix::net::UnixStream::connect(peer.dir.path().join("ipc.sock")).unwrap();
        stream.write_all(noise).unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        assert_eq!(stream.read_to_end(&mut Vec::new()).unwrap(), 0);
    }
    // A command in pieces still counts.
    let mut stream = std::os::unix::net::UnixStream::connect(peer.dir.path().join("ipc.sock")).unwrap();
    for byte in [2, 0, 0, 0, 0, 0, 0, 0, 0] {
        stream.write_all(&[byte]).unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    peer.answer();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    assert_eq!(answer[..5], [4, 0, 0, 0, 1]);
}

#[cfg(unix)]
#[test]
fn a_dropped_server_removes_its_socket() {
    let peer = Peer::new();
    let path = peer.dir.path().join("ipc.sock");
    drop(peer.server);
    for _ in 0..1000 {
        if !path.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the socket is still there");
}

#[cfg(unix)]
#[test]
fn a_dropped_server_leaves_a_replacement_socket() {
    let peer = Peer::new();
    let path = peer.dir.path().join("ipc.sock");
    std::fs::remove_file(&path).unwrap();
    let _next = std::os::unix::net::UnixListener::bind(&path).unwrap();
    drop(peer.server);
    assert!(path.exists());
}

#[cfg(unix)]
#[test]
fn server_shutdown_closes_clients_even_mid_command() {
    use std::io::Read;
    let peer = Peer::new();
    let path = peer.dir.path().join("ipc.sock");
    let mut partial = std::os::unix::net::UnixStream::connect(&path).unwrap();
    partial.write_all(&[2, 0]).unwrap();
    partial.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    // Seeing a second command proves the first connection has been accepted.
    let mut pending = std::os::unix::net::UnixStream::connect(&path).unwrap();
    pending.write_all(&[2, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    pending.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    peer.woken.recv_timeout(Duration::from_secs(5)).unwrap();
    let _request = peer.server.drain().next().unwrap();
    drop(peer.server);
    for stream in [&mut partial, &mut pending] {
        match stream.read(&mut [0]) {
            Ok(0) => (),
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => (),
            other => panic!("client still live: {other:?}"),
        }
    }
}

#[test]
fn server_shutdown_ends_idle_listeners() {
    let mut peer = Peer::new();
    let path = peer.dir.path().join("ipc.sock");
    let ((first, stuck), (go_on, told)) = (mpsc::channel(), mpsc::channel());
    let (done, ended) = mpsc::channel();
    std::thread::spawn(move || {
        let mut out = Stuck { lines: 0, first, go_on: told };
        let mut client = Client::connect(&path, &Logger::default()).unwrap();
        _ = client.listen_to_signal("demo", "changed", false, &mut out);
        _ = done.send(());
    });
    peer.answer();
    let start = std::time::Instant::now();
    while stuck.try_recv().is_err() {
        assert!(start.elapsed() < Duration::from_secs(5));
        peer.server.signal("demo", "changed", &IpcValue::Void);
        std::thread::sleep(Duration::from_millis(5));
    }
    go_on.send(()).unwrap();
    drop(peer.server);
    ended.recv_timeout(Duration::from_secs(2)).unwrap();
}

#[test]
#[cfg(unix)]
fn idle_clients_do_not_displace_a_new_query() {
    let mut peer = Peer::new();
    let _idle: Vec<_> =
        (0..64).map(|_| std::os::unix::net::UnixStream::connect(peer.dir.path().join("ipc.sock")).unwrap()).collect();
    assert!(peer.client(1, |c, _| c.query_metadata("demo", "ratio").is_ok()).0);
}
