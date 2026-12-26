//! Reaching a bus: its address, the handshake, and splitting what it sends into messages.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune_dbus::{Address, Error, Message, MessageFlags};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::{BusKind, DAEMON, DAEMON_PATH, SYSTEM_ADDRESS};
use crate::env::Env;
use crate::paths::default_runtime_dir;

pub(super) const HELLO_SERIAL: u32 = 1;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);

fn addresses(kind: BusKind, env: &Env) -> Result<Address, Error> {
    let raw = match kind {
        BusKind::Session => match env.non_empty("DBUS_SESSION_BUS_ADDRESS") {
            Some(address) => address.to_owned(),
            None => {
                let dir = env.non_empty("XDG_RUNTIME_DIR").map_or_else(default_runtime_dir, PathBuf::from);
                format!("unix:path={}/bus", escape(&dir.to_string_lossy()))
            }
        },
        BusKind::System => env.non_empty("DBUS_SYSTEM_BUS_ADDRESS").unwrap_or(SYSTEM_ADDRESS).to_owned(),
    };
    Address::parse(&raw)
}

/// Escapes a path for an address.
fn escape(path: &str) -> String {
    use std::fmt::Write;
    path.bytes().fold(String::new(), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || b"-_/.\\*".contains(&byte) {
            out.push(byte.into());
        } else {
            _ = write!(out, "%{byte:02x}");
        }
        out
    })
}

/// Connects and says hello.
pub(super) fn connect(kind: BusKind, env: &Env) -> Result<UnixStream, Error> {
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let mut stream = addresses(kind, env)?.connect_until(None)?;
    stream.set_nonblocking(true)?;

    let uid = rustix::process::geteuid().as_raw().to_string();
    let uid: String = uid.bytes().map(|byte| format!("{byte:02x}")).collect();
    write_all(&mut stream, format!("\0AUTH EXTERNAL {uid}\r\n").as_bytes(), deadline)?;
    let answer = read_line(&mut stream, deadline)?;
    if !answer.starts_with("OK ") {
        return Err(Error::Protocol(format!("the bus refused to authenticate: {answer}")));
    }
    write_all(&mut stream, b"BEGIN\r\n", deadline)?;

    let hello =
        Message::method_call(HELLO_SERIAL, Some(DAEMON), DAEMON_PATH, Some(DAEMON), "Hello", MessageFlags::NONE, &())?;
    write_all(&mut stream, &hello.to_wire_bytes()?, deadline)?;
    // The bus says nothing else before it. Read no further than the reply: what follows is the loop's.
    let mut prefix = [0; 16];
    read_exact(&mut stream, &mut prefix, deadline)?;
    let (_, total) = Message::parse_frame_lengths(&prefix)?;
    let mut frame = prefix.to_vec();
    frame.resize(total, 0);
    read_exact(&mut stream, &mut frame[16..], deadline)?;
    let reply = Message::from_wire(&frame, Vec::new(), false)?;
    if reply.header.error_name.is_some() {
        return Err(reply.into_method_error());
    }
    Ok(stream)
}

fn wait(stream: &UnixStream, flags: PollFlags, deadline: Instant) -> Result<(), Error> {
    let left = deadline.saturating_duration_since(Instant::now());
    match poll(&mut [PollFd::new(stream, flags)], Timespec::try_from(left).ok().as_ref()) {
        Ok(0) => Err(Error::TimedOut),
        Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(error) => Err(Error::Io(error.into())),
    }
}

fn write_all(stream: &mut UnixStream, mut data: &[u8], deadline: Instant) -> Result<(), Error> {
    while !data.is_empty() {
        match stream.write(data) {
            Ok(written) => data = &data[written..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => wait(stream, PollFlags::OUT, deadline)?,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn read_exact(stream: &mut UnixStream, mut data: &mut [u8], deadline: Instant) -> Result<(), Error> {
    while !data.is_empty() {
        match stream.read(data) {
            Ok(0) => return Err(Error::Io(io::ErrorKind::UnexpectedEof.into())),
            Ok(read) => data = &mut data[read..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => wait(stream, PollFlags::IN, deadline)?,
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn read_line(stream: &mut UnixStream, deadline: Instant) -> Result<String, Error> {
    let mut line = Vec::new();
    while !line.ends_with(b"\r\n") {
        if line.len() > 4096 {
            return Err(Error::Protocol("the bus sent an endless line".into()));
        }
        let mut byte = [0];
        read_exact(stream, &mut byte, deadline)?;
        line.push(byte[0]);
    }
    line.truncate(line.len() - 2);
    Ok(String::from_utf8_lossy(&line).into_owned())
}

/// Bytes on their way to being messages.
#[derive(Default)]
pub(super) struct Frames {
    data: Vec<u8>,
    start: usize,
}

impl Frames {
    /// Reads what is there. True if the other side is gone.
    pub fn fill(&mut self, stream: &mut UnixStream) -> io::Result<bool> {
        self.data.drain(..self.start);
        self.start = 0;
        let mut chunk = [0; 1 << 14];
        // One that never stops sending must not keep commands waiting.
        for _ in 0..64 {
            match stream.read(&mut chunk) {
                Ok(0) => return Ok(true),
                Ok(read) => self.data.extend_from_slice(&chunk[..read]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(false),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(false)
    }

    pub fn next(&mut self) -> Result<Option<Message>, Error> {
        loop {
            if self.start == self.data.len() {
                // It may have held a picture, and the next message can be hours away.
                *self = Self::default();
            }
            let rest = &self.data[self.start..];
            let Some(prefix) = rest.first_chunk::<16>() else { return Ok(None) };
            let (_, total) = Message::parse_frame_lengths(prefix)?;
            let Some(frame) = rest.get(..total) else { return Ok(None) };
            let message = Message::from_wire(frame, Vec::new(), false);
            self.start += total;
            // The bus checks what it passes on, so one we can't read is of a kind we don't know.
            if let Ok(message) = message {
                return Ok(Some(message));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_from_the_environment() {
        let env = Env::default().with("XDG_RUNTIME_DIR", "/tmp/a b,c");
        let address = addresses(BusKind::Session, &env).unwrap();
        assert_eq!(format!("{:?}", address.entries()), r#"[UnixPath("/tmp/a b,c/bus")]"#);
        let env = env.with("DBUS_SESSION_BUS_ADDRESS", "unix:abstract=x;unix:path=/y");
        assert_eq!(addresses(BusKind::Session, &env).unwrap().entries().len(), 2);
        assert_eq!(addresses(BusKind::System, &env).unwrap().entries().len(), 2);
    }

    #[test]
    fn frames_come_in_pieces() {
        let bytes = Message::method_call(7, None, "/a", None, "B", MessageFlags::NONE, &("text",))
            .and_then(|m| m.to_wire_bytes())
            .unwrap();
        let (mut ours, mut theirs) = UnixStream::pair().unwrap();
        theirs.set_nonblocking(true).unwrap();
        let mut frames = Frames::default();
        for byte in bytes.iter().chain(&bytes) {
            assert!(frames.next().unwrap().is_none());
            ours.write_all(&[*byte]).unwrap();
            assert!(!frames.fill(&mut theirs).unwrap());
            if frames.data.len() - frames.start == bytes.len() {
                assert_eq!(frames.next().unwrap().unwrap().decode_body::<String>().unwrap(), "text");
            }
        }
        drop(ours);
        assert!(frames.fill(&mut theirs).unwrap());
    }
}
