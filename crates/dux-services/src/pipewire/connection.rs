//! The socket of the PipeWire server.

use std::collections::VecDeque;
use std::io::{self, IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SocketAddrUnix, recvmsg};

use super::pod::Pod;
use crate::env::Env;
use crate::io::{Interest, Io, Watch, WeakMailbox};
use crate::paths::default_runtime_dir;
use crate::worker::{Connection, Peer, Retry, connect_now, connect_to, is_behind};

const HEAD: usize = 16;
/// Between losing a connection and making it again.
const SHORTEST_DELAY: Duration = Duration::from_millis(50);
const LONGEST_DELAY: Duration = Duration::from_secs(5);
/// The kernel doesn't pass more at once.
const MAX_FDS: usize = 253;

pub struct Message {
    pub object: u32,
    pub opcode: u32,
    pub body: Pod,
    /// What the message says besides what it is about.
    pub footer: Option<Pod>,
    pub fds: Vec<OwnedFd>,
}

/// Where the server may be.
pub struct Remote {
    names: Vec<String>,
    dirs: Vec<PathBuf>,
    /// Whether it is the usual one, which comes back when it went.
    is_default: bool,
}

impl Remote {
    pub fn new(env: &Env) -> Self {
        let runtime_dir = env.non_empty("PIPEWIRE_RUNTIME_DIR").or_else(|| env.non_empty("XDG_RUNTIME_DIR"));
        let runtime_dir = runtime_dir.map_or_else(default_runtime_dir, PathBuf::from);
        let remote = env.non_empty("PIPEWIRE_REMOTE");
        let names = match remote {
            Some(names) if names.trim_start().starts_with('[') => json_strings(names),
            name => vec![name.unwrap_or("pipewire-0").to_owned()],
        };
        Self { names, dirs: vec![runtime_dir, "/run/pipewire".into()], is_default: remote.is_none() }
    }

    fn connect(&self) -> io::Result<UnixStream> {
        let mut result = Err(io::ErrorKind::NotFound.into());
        for name in &self.names {
            if let Some(name) = name.strip_prefix('@') {
                let address = SocketAddrUnix::new_abstract_name(name.as_bytes()).map_err(io::Error::from);
                result = address.and_then(|address| connect_to(&address));
            } else {
                // An absolute one replaces the directory.
                for dir in &self.dirs {
                    result = connect_now(&dir.join(name));
                    if result.is_ok() || is_behind(&result) {
                        break;
                    }
                }
            }
            if result.is_ok() || is_behind(&result) {
                break;
            }
        }
        result
    }
}

/// All strings and bare words of SPA's kind of JSON, which needs no quotes, commas or colons.
pub fn json_strings(text: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        if next == '"' {
            let mut escaped = false;
            let end = rest[1..].find(|c| {
                let ends = c == '"' && !escaped;
                escaped = c == '\\' && !escaped;
                ends
            });
            let Some(end) = end else { break };
            strings.extend(serde_json::from_str::<String>(&rest[..end + 2]));
            rest = &rest[end + 2..];
        } else if next == '#' {
            rest = rest.find('\n').map_or("", |end| &rest[end..]);
        } else {
            let special = |c: char| c.is_whitespace() || "{}[],:=\"#".contains(c);
            let end = rest.find(special).unwrap_or(rest.len());
            if end > 0 {
                strings.push(rest[..end].to_owned());
            }
            rest = &rest[end.max(next.len_utf8())..];
        }
    }
    strings
}

/// The server, whichever of them is there.
pub struct Server {
    remote: Remote,
    io: Io,
    /// Of where the sockets would be, while there is no server.
    watches: Vec<Watch>,
    /// It is there, but has no time for this client yet.
    is_behind: bool,
    delay: Duration,
    data: Vec<u8>,
    start: usize,
    fds: VecDeque<OwnedFd>,
}

impl Server {
    pub fn new(remote: Remote, io: &Io) -> Self {
        let (watches, data) = (Vec::new(), Vec::new());
        let (is_behind, delay, fds) = (false, SHORTEST_DELAY, VecDeque::new());
        Self { remote, io: io.clone(), watches, is_behind, delay, data, start: 0, fds }
    }
}

impl Peer for Server {
    type Message = Message;

    fn connect(&mut self, again: &WeakMailbox<()>) -> io::Result<UnixStream> {
        (self.data, self.start, self.fds) = Default::default();
        let mut result = self.remote.connect();
        if result.is_err() && self.remote.is_default && self.watches.is_empty() {
            for (dir, name) in self.remote.dirs.iter().flat_map(|dir| self.remote.names.iter().map(move |n| (dir, n))) {
                let again = again.clone();
                let watch = self.io.watch(&dir.join(name), Interest::Entries, move || _ = again.send(()));
                self.watches.extend(watch);
            }
            // It may have come before it was watched for.
            result = self.remote.connect();
        }
        if result.is_ok() {
            self.watches.clear();
        }
        self.is_behind = is_behind(&result);
        result
    }

    fn read(&mut self, socket: &UnixStream) -> io::Result<bool> {
        // One that never stops sending must not keep others waiting.
        for _ in 0..64 {
            let mut buffer = [0; 16 * 1024];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_FDS))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let mut into = [IoSliceMut::new(&mut buffer)];
            let flags = RecvFlags::CMSG_CLOEXEC | RecvFlags::DONTWAIT;
            let count = match recvmsg(socket, &mut into, &mut control, flags) {
                Err(rustix::io::Errno::INTR) => continue,
                Err(rustix::io::Errno::AGAIN) => break,
                result => result?.bytes,
            };
            for message in control.drain() {
                if let RecvAncillaryMessage::ScmRights(fds) = message {
                    self.fds.extend(fds);
                }
            }
            if count == 0 {
                return Ok(true);
            }
            self.data.extend(&buffer[..count]);
        }
        Ok(false)
    }

    fn next(&mut self) -> io::Result<Option<Message>> {
        let data = &self.data[self.start..];
        let word = |at: usize| data.get(at..at + 4)?.try_into().ok().map(u32::from_ne_bytes);
        if let (Some(object), Some(kind), Some(fds)) = (word(0), word(4), word(12))
            && let end = HEAD + (kind & 0xff_ffff) as usize
            && let Some(body) = data.get(HEAD..end)
        {
            let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid message.");
            let fds = fds as usize;
            if fds > self.fds.len() {
                return Err(invalid());
            }
            let (body, rest) = Pod::decode(body).ok_or_else(invalid)?;
            let footer = Pod::decode(rest).map(|(footer, _)| footer);
            self.start += end;
            return Ok(Some(Message {
                object,
                opcode: kind >> 24,
                body,
                footer,
                fds: self.fds.drain(..fds).collect(),
            }));
        }
        // Nothing is kept until the next message, which can be hours away.
        self.data = self.data.split_off(self.start);
        self.start = 0;
        Ok(None)
    }

    fn retry(&mut self, lasted: Option<Duration>) -> Retry {
        if !self.remote.is_default && !self.is_behind {
            return Retry::Never;
        }
        // One that refuses this client right away isn't asked all the time.
        self.delay = match lasted {
            Some(lasted) if lasted > Duration::from_secs(1) => SHORTEST_DELAY,
            _ => (self.delay * 2).min(LONGEST_DELAY),
        };
        if lasted.is_some() {
            return Retry::After(self.delay);
        }
        // Its socket is there a moment before it listens. After that, what counts is that a new one comes.
        if self.delay < LONGEST_DELAY || self.watches.is_empty() || self.is_behind {
            Retry::After(self.delay)
        } else {
            self.delay = SHORTEST_DELAY;
            Retry::Later
        }
    }
}

pub fn send(connection: &Connection, object: u32, opcode: u32, seq: u32, body: &[Pod]) -> io::Result<()> {
    let mut message = vec![0; HEAD];
    for pod in body {
        pod.encode(&mut message);
    }
    let size = u32::try_from(message.len() - HEAD).ok().filter(|size| *size < 1 << 24);
    let size = size.ok_or(io::ErrorKind::InvalidInput)?;
    message[0..4].copy_from_slice(&object.to_ne_bytes());
    message[4..8].copy_from_slice(&(opcode << 24 | size).to_ne_bytes());
    message[8..12].copy_from_slice(&seq.to_ne_bytes());
    (&connection.0).write_all(&message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_without_the_usual_marks() {
        for text in [r#"{"name":"a b"}"#, r#" { "name" = "a b" } # "c""#, r#"{ name: "a b" }"#, "{name \"a\\u0020b\"}"]
        {
            assert_eq!(json_strings(text), ["name", "a b"], "{text}");
        }
        assert_eq!(json_strings("[ pipewire-0-manager, pipewire-0 ]"), ["pipewire-0-manager", "pipewire-0"]);
        assert_eq!(json_strings(r#"{"name":"\"q\""}"#), ["name", "\"q\""]);
        assert!(json_strings("{ \"open").is_empty());
        assert_eq!(json_strings("é ü"), ["é", "ü"]);
    }

    #[test]
    fn short_connections_keep_a_bounded_retry_delay() {
        let env = Env::default();
        let mut server = Server::new(Remote::new(&env), env.io());
        for _ in 0..100 {
            assert!(matches!(server.retry(Some(Duration::ZERO)), Retry::After(d) if d <= LONGEST_DELAY));
        }
        assert!(matches!(server.retry(Some(Duration::from_secs(2))), Retry::After(SHORTEST_DELAY)));
    }

    #[test]
    fn finds_the_server() {
        let env = Env::default().with("XDG_RUNTIME_DIR", "/a").with("PIPEWIRE_RUNTIME_DIR", "/b");
        let remote = Remote::new(&env);
        assert_eq!((remote.names, &remote.dirs[0], remote.is_default), (vec!["pipewire-0".into()], &"/b".into(), true));
        let remote = Remote::new(&Env::default().with("PIPEWIRE_REMOTE", "[ x, y ]"));
        assert_eq!((remote.names, remote.is_default), (vec!["x".into(), "y".into()], false));
    }
}
