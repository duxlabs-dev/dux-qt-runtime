//! The side of a running instance.

use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::message::{Answer, Command, IpcRegistry, Listen, ListenResponse, answer};
use super::transport::{Listener, Stop, Stream};
use super::{IPC, IpcValue};
use crate::io::Io;
use crate::log;
use crate::log::{DEFAULT, Logger};
use crate::qt::datastream::{ReadError, decode, encode};
use crate::qt::path::to_string;
use crate::qt::text::quote;
use crate::service::{EventSender, Waker, channel};

/// More than any command takes. A peer that sends more is not one of ours.
const MAX_COMMAND: usize = 16 * 1024 * 1024;

/// How many signals wait for a client that doesn't read them, before it is hung up on.
const MAX_SIGNALS: usize = 1024;

pub enum Event {
    /// Answer it with [`Request::answer`] on the thread that runs the config.
    Request(Request),
    /// `qs kill`. The client learns that it worked when the connection closes, so keep the value until the end.
    Exit(Exit),
}

/// Keeps the connection of a client that waits for the instance to exit.
#[must_use]
pub struct Exit(#[allow(dead_code)] Arc<Sender<Answer>>);

/// A command waiting for its answer. The client is told nothing if it is dropped.
pub struct Request {
    command: Command,
    reply: Arc<Sender<Answer>>,
}

impl Request {
    pub fn command(&self) -> &Command {
        &self.command
    }

    /// Does what was asked. Without a registry, the client is told that no config is loaded.
    pub fn answer(self, registry: Option<&mut dyn IpcRegistry>) {
        // The client may be gone already.
        _ = self.reply.send(answer(self.command, registry));
    }
}

struct Waiting {
    listen: Listen,
    signals: SyncSender<String>,
    client: Weak<()>,
}

#[derive(Clone, Default)]
struct Listeners(Arc<Mutex<Vec<Waiting>>>);

impl Listeners {
    /// Those whose client is still there.
    fn lock(&self) -> MutexGuard<'_, Vec<Waiting>> {
        let mut waiting = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|w| w.client.strong_count() > 0);
        waiting
    }
}

// A command can be blocked in a read, a write or waiting for the engine.
// Neither a retained Request nor a silent peer should keep a worker alive.
struct Peer {
    interrupt: Box<dyn Fn() + Send + Sync>,
    answer: Weak<Sender<Answer>>,
}
type Clients = Arc<Mutex<Option<Vec<Weak<Peer>>>>>;

impl Drop for Server {
    fn drop(&mut self) {
        let peers = self.clients.lock().unwrap_or_else(PoisonError::into_inner).take().unwrap_or_default();
        for peer in peers.into_iter().filter_map(|p| p.upgrade()) {
            (peer.interrupt)();
            if let Some(reply) = peer.answer.upgrade() {
                _ = reply.send(Answer::Exit);
            }
        }
        self.listeners.lock().clear();
    }
}

/// Listens on a socket until dropped.
pub struct Server {
    events: Receiver<Event>,
    listeners: Listeners,
    clients: Clients,
    _stop: Stop,
}

impl Server {
    /// Listens at the path of the instance's socket, see [`crate::paths::RuntimeDir::ipc_path`].
    pub fn start(path: &Path, io: &Io, logger: &Logger, waker: Waker) -> io::Result<Self> {
        let name = quote(&to_string(path));
        let listener = Listener::bind(path).inspect_err(|error| {
            log!(logger, IPC, Critical, "Failed to start IPC server on path {name}: {error}");
        })?;
        log!(logger, IPC, Info, "Started IPC server on path {name}");

        let (sender, events) = channel(waker);
        let listeners = Listeners::default();
        let connection = Connection { events: sender, listeners: listeners.clone(), logger: logger.clone() };
        let clients: Clients = Arc::new(Mutex::new(Some(Vec::new())));
        let active = clients.clone();
        let stop = listener.listen(io, move |stream| match stream {
            Ok(stream) => {
                let interrupt = match stream.interrupt() {
                    Ok(stop) => stop,
                    Err(error) => {
                        log!(connection.logger, IPC, Critical, "Cannot track IPC connection: {error}");
                        return;
                    }
                };
                let (reply, answers) = mpsc::channel();
                let reply = Arc::new(reply);
                let peer = Arc::new(Peer { interrupt, answer: Arc::downgrade(&reply) });
                {
                    let mut guard = active.lock().unwrap_or_else(PoisonError::into_inner);
                    let Some(peers) = guard.as_mut() else { return };
                    peers.retain(|p| p.strong_count() > 0);
                    peers.push(Arc::downgrade(&peer));
                }
                let client = connection.clone();
                let thread = std::thread::Builder::new().name("qs-ipc-client".into());
                if let Err(error) = thread.spawn(move || {
                    let _peer = peer;
                    client.run(stream, reply, answers)
                }) {
                    log!(connection.logger, IPC, Critical, "Failed to serve an IPC client: {error}");
                }
            }
            Err(error) => log!(connection.logger, IPC, Critical, "Failed to accept an IPC connection: {error}"),
        })?;
        Ok(Self { events, listeners, clients, _stop: stop })
    }

    pub fn drain(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.try_iter()
    }

    /// Tells listening clients about a signal of a target. Without an argument, pass [`IpcValue::Void`].
    pub fn signal(&self, target: &str, signal: &str, value: &IpcValue) {
        let text = match value {
            IpcValue::Void => "void".to_owned(),
            value => value.to_string(),
        };
        self.listeners.lock().retain(|w| {
            w.listen.target != target
                || w.listen.signal != signal
                || !matches!(w.signals.try_send(text.clone()), Err(TrySendError::Full(_)))
        });
    }
}

#[derive(Clone)]
struct Connection {
    events: EventSender<Event>,
    listeners: Listeners,
    logger: Logger,
}

impl Connection {
    fn run(self, mut stream: Stream, reply: Arc<Sender<Answer>>, answers: Receiver<Answer>) {
        log!(self.logger, IPC, Info, "New IPC connection");
        if let Err(error) = self.serve(&mut stream, reply, answers) {
            log!(self.logger, IPC, Info, "IPC connection failed: {error}");
        }
        stream.finish();
        log!(self.logger, IPC, Info, "IPC connection disconnected");
    }

    fn serve(&self, stream: &mut Stream, reply: Arc<Sender<Answer>>, answers: Receiver<Answer>) -> io::Result<()> {
        let Some(command) = self.read_command(stream)? else { return Ok(()) };
        let event = if command == Command::Kill {
            log!(self.logger, DEFAULT, Info, "Exiting due to IPC request.");
            Event::Exit(Exit(reply))
        } else {
            Event::Request(Request { command, reply })
        };
        if !self.events.send(event) {
            return Ok(());
        }
        match answers.recv() {
            Ok(Answer::Reply(message)) => stream.write_all(&message),
            Ok(Answer::Listen(listen)) => self.send_signals(stream, listen),
            Ok(Answer::Exit) | Err(_) => Ok(()),
        }
    }

    fn read_command(&self, stream: &mut Stream) -> io::Result<Option<Command>> {
        let mut data = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let length = stream.read(&mut buffer)?;
            if length == 0 {
                return Ok(None);
            }
            data.extend_from_slice(&buffer[..length]);
            match decode(&data) {
                Ok(command) => return Ok(Some(command)),
                Err(ReadError::Incomplete) if data.len() <= MAX_COMMAND => {}
                Err(_) => {
                    log!(self.logger, IPC, Critical, "Received invalid IPC command");
                    return Ok(None);
                }
            }
        }
    }

    fn send_signals(&self, stream: &mut Stream, listen: Listen) -> io::Result<()> {
        let (signals, values) = mpsc::sync_channel(MAX_SIGNALS);
        let client = Arc::new(());
        let (listeners, gone) = (self.listeners.clone(), Arc::downgrade(&client));
        // The list has the only sender, so leaving it ends the loop below.
        self.listeners.lock().push(Waiting { listen, signals, client: gone.clone() });
        stream.on_closed(move || listeners.lock().retain(|w| !w.client.ptr_eq(&gone)))?;
        for value in values {
            stream.write_all(&encode(&ListenResponse::Signal(value)))?;
        }
        Ok(())
    }
}
