//! Sockets that the platform's loop waits for, with no thread between.
#![cfg(unix)]
mod fake;

use dux_engine::{Obj, Value};
use dux_scene::Watched;
use fake::Fake;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::io::Read;
use std::os::unix::net::{UnixListener, UnixStream};
use std::rc::Rc;
use std::time::{Duration, Instant};

struct Config {
    platform: Rc<Fake>,
    root: Obj,
}

impl Config {
    fn new(body: &str) -> Self {
        let platform = Fake::new(None, None);
        let root = fake::shell(&platform, Default::default(), &format!("import Quickshell.Io\n{body}"));
        Self { platform, root }
    }

    fn turn(&self) {
        let waited = |watched: &Watched| {
            for source in watched.sources() {
                let wanted = if source.writes() { PollFlags::IN | PollFlags::OUT } else { PollFlags::IN };
                let mut fds = [PollFd::from_borrowed_fd(source.descriptor(), wanted)];
                if poll(&mut fds, Some(&Timespec { tv_sec: 0, tv_nsec: 0 })).unwrap() > 0 {
                    source.ready();
                }
            }
        };
        waited(&self.platform.watched);
        self.root.engine().poll();
    }

    fn until(&self, what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(5), "{what}");
            self.turn();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn text(&self, name: &str) -> String {
        self.root.get_named(name).unwrap().text().to_string()
    }

    fn call(&self, name: &str, args: &[Value]) {
        self.root.engine().invoke(&self.root, name, args).unwrap().unwrap();
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        self.root.destroy();
        self.root.engine().shut_down();
    }
}

/// A client whose other end is ours.
fn client(rest: &str) -> (Config, UnixStream) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("socket");
    let listener = UnixListener::bind(&path).unwrap();
    let config = Config::new(&format!(
        r#"ShellRoot {{
    property string log: ""
    function send(text) {{ client.write(text) }}
    function flush() {{ client.flush() }}
    function end() {{ client.connected = false }}
    Socket {{
        id: client
        path: "{}"
        onConnectionStateChanged: log += connected ? "open " : "closed "
        parser: SplitParser {{ onRead: s => log += s + " " }}
        {rest}
    }}
    // It connects at once. While the document is made no handler would hear of it.
    Component.onCompleted: client.connected = true
}}"#,
        path.display()
    ));
    let peer = listener.accept().unwrap().0;
    peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    (config, peer)
}

#[test]
fn both_ends_talk_through_the_loop() {
    let dir = tempfile::tempdir().unwrap();
    let c = Config::new(
        &r#"ShellRoot {
    property string answer: ""
    SocketServer {
        path: "PATH"
        active: true
        onActiveStatusChanged: if (active) client.connected = true
        handler: Socket { id: peer; parser: SplitParser { onRead: s => peer.write(s + "!\n") } }
    }
    Socket {
        id: client
        path: "PATH"
        onConnectionStateChanged: if (connected) write("one\n")
        parser: SplitParser { onRead: s => {
            answer += s
            if (s === "one!") { client.write("tw"); client.write("o\nthree\n") }
        } }
    }
}"#
        .replace("PATH", dir.path().join("socket").to_str().unwrap()),
    );
    c.until("the answers", || c.text("answer") == "one!two!three!");
    assert_eq!(c.platform.watched.sources().len(), 2);
}

#[test]
fn flushing_a_short_message_needs_no_writable_poll() {
    let (c, mut peer) = client("");
    c.until("the connection", || c.text("log") == "open ");
    c.call("send", &["ping".into()]);
    assert!(c.platform.watched.sources()[0].writes());
    c.call("flush", &[]);
    assert!(!c.platform.watched.sources()[0].writes());
    peer.set_nonblocking(true).unwrap();
    let mut bytes = [0; 4];
    peer.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes, b"ping");
}

#[test]
fn what_a_full_socket_leaves_goes_out_later() {
    let (c, mut peer) = client("");
    // Written before the loop knows of the connection, and after.
    c.call("send", &["first".into()]);
    c.until("the connection", || c.text("log") == "open ");
    let text = "x".repeat(3 << 20);
    c.call("send", &[Value::str(&text)]);
    c.call("send", &["last".into()]);
    c.call("flush", &[]);
    assert!(c.platform.watched.sources()[0].writes());
    let reader = std::thread::spawn(move || {
        let mut got = vec![0; text.len() + 9];
        peer.read_exact(&mut got).unwrap();
        (got, peer)
    });
    c.until("all of it", || reader.is_finished());
    let (got, _peer) = reader.join().unwrap();
    assert!(got.starts_with(b"firstx") && got.ends_with(b"xlast"));
    assert!(!c.platform.watched.sources()[0].writes());
}

#[test]
fn a_socket_sends_what_it_took_before_it_closes() {
    let (c, mut peer) = client("");
    c.until("the connection", || c.text("log") == "open ");
    c.call("send", &[Value::str("y".repeat(3 << 20))]);
    c.call("end", &[]);
    assert_eq!(c.text("log"), "open ");
    let reader = std::thread::spawn(move || {
        let mut got = Vec::new();
        peer.read_to_end(&mut got).unwrap();
        got.len()
    });
    c.until("the end", || c.text("log") == "open closed ");
    assert!(c.platform.watched.sources().is_empty());
    assert_eq!(reader.join().unwrap(), 3 << 20);
}

#[cfg(target_os = "linux")]
#[test]
fn a_socket_let_go_before_the_server_took_it_closes_once_all_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("socket");
    let listener = UnixListener::bind(&path).unwrap();
    rustix::net::listen(&listener, 0).unwrap();
    let _first = UnixStream::connect(&path).unwrap();
    let c = Config::new(
        &r#"ShellRoot {
    property string log: ""
    function go() { client.connected = true; client.write("ping"); client.connected = false }
    Socket { id: client; path: "PATH"; onConnectionStateChanged: log += connected ? "open " : "closed " }
}"#
        .replace("PATH", path.to_str().unwrap()),
    );
    c.call("go", &[]);
    listener.accept().unwrap();
    let mut peer = listener.accept().unwrap().0;
    c.until("the end", || c.text("log") == "open closed ");
    let mut got = String::new();
    peer.read_to_string(&mut got).unwrap();
    assert_eq!(got, "ping");
}

#[test]
fn the_end_of_the_peer_ends_the_socket() {
    use std::io::Write;
    let (c, mut peer) = client(r#"onError: e => log += "error " + e + " ""#);
    c.until("the connection", || c.text("log") == "open ");
    peer.write_all(b"bye\nrest").unwrap();
    drop(peer);
    c.until("the end", || c.text("log").ends_with("closed "));
    assert_eq!(c.text("log"), "open bye error 1 closed ");
    assert!(c.platform.watched.sources().is_empty());
}

#[test]
fn nobody_there_is_an_error() {
    let c = Config::new(
        r#"ShellRoot {
    property string log: ""
    Socket { id: client; path: "/nowhere/socket"; onError: e => log += e }
    Component.onCompleted: client.connected = true
}"#,
    );
    c.until("the error", || c.text("log") == "2");
}
