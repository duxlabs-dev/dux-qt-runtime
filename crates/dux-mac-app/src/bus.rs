//! A message bus with the few services of a Linux desktop that the daemon asks for. macOS has none, and the daemon
//! needs no change this way: notifications, the colour scheme and opening links arrive here as D-Bus calls.
//!
//! Only this app's processes know the socket, in a folder of the user's own.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use rune_dbus::{EncodeBody, EncodedBody, Message, MessageFlags, MessageType};

const DBUS: &str = "org.freedesktop.DBus";

/// The name and text of an error.
pub type Failure = (&'static str, String);

/// What answers calls to the names on the bus.
pub trait Services: Send + Sync + 'static {
    fn owns(&self, name: &str) -> bool;
    fn call(&self, interface: &str, member: &str, message: &Message) -> Result<EncodedBody, Failure>;
}

pub fn body(value: &impl EncodeBody) -> Result<EncodedBody, Failure> {
    EncodedBody::encode(value).map_err(invalid)
}

pub fn invalid(e: rune_dbus::Error) -> Failure {
    ("org.freedesktop.DBus.Error.InvalidArgs", e.to_string())
}

pub fn unknown(member: &str) -> Failure {
    ("org.freedesktop.DBus.Error.UnknownMethod", format!("There is no {member} here."))
}

struct Client {
    stream: UnixStream,
    rules: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Bus {
    clients: Arc<Mutex<Vec<(u32, Client)>>>,
    serial: Arc<AtomicU32>,
}

impl Bus {
    /// Who connects before [`Bus::serve`] waits until then.
    pub fn bind(path: &Path) -> io::Result<UnixListener> {
        _ = std::fs::remove_file(path);
        UnixListener::bind(path)
    }

    /// Serves in the background from the return on.
    pub fn serve(&self, listener: UnixListener, services: Arc<dyn Services>) -> io::Result<()> {
        let bus = self.clone();
        thread::Builder::new().name("bus".into()).spawn(move || {
            for (number, stream) in (1..).zip(listener.incoming()) {
                let Ok(stream) = stream else {
                    // Without descriptors left the caller stays, and would be reported at once again.
                    thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let (bus, services) = (bus.clone(), services.clone());
                _ = thread::Builder::new().name("bus client".into()).spawn(move || {
                    _ = bus.talk(number, stream, &*services);
                    bus.clients().retain(|(n, _)| *n != number);
                });
            }
        })?;
        Ok(())
    }

    fn clients(&self) -> MutexGuard<'_, Vec<(u32, Client)>> {
        self.clients.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn serial(&self) -> u32 {
        self.serial.fetch_add(1, Ordering::Relaxed).wrapping_add(1).max(1)
    }

    /// To all who asked for signals of the interface.
    pub fn signal(&self, path: &str, interface: &str, member: &str, body: &impl EncodeBody) {
        let bytes = Message::signal(self.serial(), None, path, interface, member, body).and_then(|mut m| {
            m.header.sender = Some(":1.0".into());
            m.to_wire_bytes()
        });
        let Ok(bytes) = bytes else { return };
        let wanted = format!("interface='{interface}'");
        for (_, client) in self.clients().iter_mut() {
            if client.rules.iter().any(|rule| rule.contains(&wanted)) {
                _ = client.stream.write_all(&bytes);
            }
        }
    }

    fn talk(&self, number: u32, stream: UnixStream, services: &dyn Services) -> io::Result<()> {
        let mut reader = BufReader::new(stream.try_clone()?);
        greet(&mut reader, &stream)?;
        self.clients().push((number, Client { stream, rules: Vec::new() }));
        let name = format!(":1.{number}");
        while let Some(message) = read(&mut reader)? {
            if message.header.msg_type != MessageType::MethodCall {
                continue;
            }
            let header = &message.header;
            let destination = header.destination.as_deref().unwrap_or(DBUS);
            let member = header.member.as_deref().unwrap_or("");
            let answer = if destination == DBUS {
                self.own_call(number, &name, member, &message, services)
            } else if services.owns(destination) {
                services.call(header.interface.as_deref().unwrap_or(""), member, &message)
            } else {
                Err(("org.freedesktop.DBus.Error.ServiceUnknown", format!("There is no {destination} on macOS.")))
            };
            if header.flags.contains(MessageFlags::NO_REPLY_EXPECTED) {
                continue;
            }
            let (serial, to) = (self.serial(), Some(name.as_str()));
            let mut reply = match answer {
                Ok(body) => Message::method_return_encoded(serial, header.serial, to, body),
                Err((error, text)) => {
                    Message::error_reply(serial, header.serial, to, error, &text).map_err(io::Error::other)?
                }
            };
            reply.header.sender = Some(destination.to_owned());
            let bytes = reply.to_wire_bytes().map_err(io::Error::other)?;
            // Through the list, so that no signal gets in between.
            if let Some((_, client)) = self.clients().iter_mut().find(|(n, _)| *n == number) {
                client.stream.write_all(&bytes)?;
            }
        }
        Ok(())
    }

    fn own_call(
        &self,
        number: u32,
        name: &str,
        member: &str,
        message: &Message,
        services: &dyn Services,
    ) -> Result<EncodedBody, Failure> {
        let first = || message.decoder().read_str().map(str::to_owned).map_err(invalid);
        match member {
            "Hello" => body(&(name,)),
            "AddMatch" | "RemoveMatch" => {
                let rule = first()?;
                if let Some((_, client)) = self.clients().iter_mut().find(|(n, _)| *n == number) {
                    if member == "AddMatch" {
                        client.rules.push(rule);
                    } else if let Some(i) = client.rules.iter().position(|r| *r == rule) {
                        client.rules.remove(i);
                    }
                }
                Ok(EncodedBody::empty())
            }
            "NameHasOwner" => body(&(services.owns(&first()?),)),
            "GetNameOwner" => match first()? {
                name if services.owns(&name) => body(&(":1.0",)),
                name => Err(("org.freedesktop.DBus.Error.NameHasNoOwner", format!("Nobody has {name}."))),
            },
            "StartServiceByName" => {
                Err(("org.freedesktop.DBus.Error.ServiceUnknown", format!("There is no {} on macOS.", first()?)))
            }
            _ => Err(unknown(member)),
        }
    }
}

/// The server's side of the handshake. Who can open the socket is who may use it.
fn greet(reader: &mut impl BufRead, mut stream: &UnixStream) -> io::Result<()> {
    reader.read_exact(&mut [0])?;
    loop {
        let mut line = String::new();
        if reader.take(4096).read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let words: Vec<&str> = line.split_whitespace().collect();
        let answer = match *words {
            ["BEGIN"] => return Ok(()),
            ["AUTH", "EXTERNAL"] => "DATA",
            ["AUTH", "EXTERNAL", _] | ["DATA", ..] => "OK 64757800000000000000000000000000",
            ["AUTH", ..] => "REJECTED EXTERNAL",
            _ => "ERROR",
        };
        stream.write_all(format!("{answer}\r\n").as_bytes())?;
    }
}

pub fn read(reader: &mut impl Read) -> io::Result<Option<Message>> {
    let mut raw = vec![0; 16];
    match reader.read_exact(&mut raw) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    }
    let prefix = raw.first_chunk().expect("16 bytes");
    let (_, length) = Message::parse_frame_lengths(prefix).map_err(io::Error::other)?;
    raw.resize(length, 0);
    reader.read_exact(&mut raw[16..])?;
    Message::from_wire(&raw, Vec::new(), false).map(Some).map_err(io::Error::other)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    struct Echo;
    impl Services for Echo {
        fn owns(&self, name: &str) -> bool {
            name == "a.b"
        }
        fn call(&self, interface: &str, member: &str, message: &Message) -> Result<EncodedBody, Failure> {
            match member {
                "Echo" => body(&(format!("{interface} {}", message.decoder().read_str().map_err(invalid)?),)),
                _ => Err(unknown(member)),
            }
        }
    }

    pub struct Peer(pub BufReader<UnixStream>);
    impl Peer {
        pub fn new(path: &Path) -> Self {
            let mut stream = UnixStream::connect(path).unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut say = |text: &str| {
                stream.write_all(text.as_bytes()).unwrap();
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                line
            };
            assert_eq!(say("\0AUTH\r\n"), "REJECTED EXTERNAL\r\n");
            assert_eq!(say("AUTH EXTERNAL\r\n"), "DATA\r\n");
            assert!(say("DATA\r\n").starts_with("OK "));
            assert_eq!(say("NEGOTIATE_UNIX_FD\r\n"), "ERROR\r\n");
            stream.write_all(b"BEGIN\r\n").unwrap();
            Self(reader)
        }
        pub fn call(&mut self, to: &str, member: &str, text: &str) -> Message {
            let flags = MessageFlags::NONE;
            let call = Message::method_call(7, Some(to), "/a", Some("i.f"), member, flags, &(text,)).unwrap();
            self.0.get_mut().write_all(&call.to_wire_bytes().unwrap()).unwrap();
            read(&mut self.0).unwrap().unwrap()
        }
    }

    fn text(message: &Message) -> String {
        message.decoder().read_str().unwrap().to_owned()
    }

    #[test]
    fn calls_errors_and_signals() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bus");
        let bus = Bus::default();
        bus.serve(Bus::bind(&path).unwrap(), Arc::new(Echo)).unwrap();
        let (mut one, mut two) = (Peer::new(&path), Peer::new(&path));
        assert!(text(&one.call(DBUS, "Hello", "")).starts_with(":1."));
        let reply = one.call("a.b", "Echo", "hé");
        assert_eq!((text(&reply), reply.header.reply_serial), ("i.f hé".into(), Some(7)));

        let error = |reply: Message| reply.header.error_name.clone().unwrap().rsplit_once('.').unwrap().1.to_owned();
        assert_eq!(error(one.call("a.b", "No", "")), "UnknownMethod");
        assert_eq!(error(one.call("org.freedesktop.secrets", "Echo", "")), "ServiceUnknown");
        assert_eq!(error(one.call(DBUS, "GetNameOwner", "org.freedesktop.secrets")), "NameHasNoOwner");

        // Only who asked gets the signal: for the other, the next message is the answer to its call.
        assert_eq!(one.call(DBUS, "AddMatch", "type='signal',interface='i.f'").header.error_name, None);
        two.call("a.b", "Echo", "");
        bus.signal("/a", "i.f", "Changed", &("now",));
        let signal = read(&mut one.0).unwrap().unwrap();
        assert_eq!((signal.header.member.as_deref(), text(&signal)), (Some("Changed"), "now".into()));
        assert_eq!(text(&two.call("a.b", "Echo", "x")), "i.f x");
    }
}
