//! The side of `qs ipc` and `qs kill`.
//!
//! Ported from src/ipc/ipc.cpp and src/io/ipccomm.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Duration;

use super::message::{
    Call, CallResponse, Command, Listen, ListenResponse, PropertyResponse, Query, QueryResponse, ReadProperty,
};
use super::transport::{Stream, connect};
use super::{IPC, message};
use crate::log;
use crate::log::{Level, Logger};
use crate::qt::datastream::{ReadError, Reader, Wire, encode};
use crate::qt::path::to_string;
use crate::qt::text::quote;

/// More than any answer takes.
const MAX_RESPONSE: usize = 64 * 1024 * 1024;
/// How long to wait for an instance that was told to exit.
const EXIT_TIMEOUT: Duration = Duration::from_secs(30);

/// The instance could not be reached, which the logger was told.
#[derive(Debug)]
pub struct ConnectError(pub io::Error);

/// A command could not be done, which the logger was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failed;

/// A connection to an instance. It takes one command.
pub struct Client {
    stream: Stream,
    logger: Logger,
    received: Vec<u8>,
}

/// The name of an error in QLocalSocket.
fn error_name(error: &io::Error) -> &'static str {
    match error.kind() {
        io::ErrorKind::NotFound => "QLocalSocket::ServerNotFoundError",
        io::ErrorKind::ConnectionRefused => "QLocalSocket::ConnectionRefusedError",
        io::ErrorKind::PermissionDenied => "QLocalSocket::SocketAccessError",
        io::ErrorKind::UnexpectedEof
        | io::ErrorKind::BrokenPipe
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionAborted => "QLocalSocket::PeerClosedError",
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "QLocalSocket::SocketTimeoutError",
        _ => "QLocalSocket::UnknownSocketError",
    }
}

impl Client {
    /// Connects to the socket of an instance, see [`crate::paths::RuntimeDir::ipc_path`].
    pub fn connect(path: &Path, logger: &Logger) -> Result<Self, ConnectError> {
        log!(logger, IPC, Debug, "Connecting to instance at {}", quote(&to_string(path)));
        match connect(path) {
            Ok(stream) => {
                log!(logger, IPC, Debug, "Connected.");
                Ok(Self { stream, logger: logger.clone(), received: Vec::new() })
            }
            Err(error) => {
                log!(logger, IPC, Critical, "Socket Error {}", error_name(&error));
                Err(ConnectError(error))
            }
        }
    }

    pub fn send(&mut self, command: &Command) -> io::Result<()> {
        self.stream.write_all(&encode(command))
    }

    fn receive<T: Wire>(&mut self) -> io::Result<T> {
        let mut buffer = [0; 4096];
        loop {
            let mut reader = Reader::new(&self.received);
            match reader.get() {
                Ok(message) => {
                    let length = reader.position();
                    self.received.drain(..length);
                    return Ok(message);
                }
                Err(ReadError::Invalid) => return Err(io::ErrorKind::InvalidData.into()),
                Err(ReadError::Incomplete) if self.received.len() > MAX_RESPONSE => {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                Err(ReadError::Incomplete) => {}
            }
            match self.stream.read(&mut buffer)? {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                length => self.received.extend_from_slice(&buffer[..length]),
            }
        }
    }

    /// Sends a command and waits for what the instance says.
    fn ask<T: Wire>(&mut self, command: &Command) -> Result<T, Failed> {
        // If this fails the instance hung up, which reading reports.
        _ = self.send(command);
        self.wait_response()
    }

    fn wait_response<T: Wire>(&mut self) -> Result<T, Failed> {
        self.receive().map_err(|error| {
            if error.kind() == io::ErrorKind::InvalidData {
                log!(self.logger, IPC, Critical, "Received invalid IPC response");
            } else {
                log!(self.logger, IPC, Critical, "Socket Error {}", error_name(&error));
                log!(self.logger, IPC, Critical, "Error occurred while waiting for response.");
            }
            Failed
        })
    }

    fn fail<T>(&self, message: &str) -> Result<T, Failed> {
        self.logger.bare(Level::Critical, message);
        Err(Failed)
    }

    /// Tells the instance to exit, and waits until it did.
    pub fn kill(mut self) {
        _ = self.send(&Command::Kill);
        self.stream.wait_closed(Some(EXIT_TIMEOUT));
    }

    /// Prints what the instance, a target or a member of a target offers.
    pub fn query_metadata(&mut self, target: &str, name: &str) -> Result<(), Failed> {
        let query = Query { target: target.to_owned(), name: name.to_owned() };
        let lines = match self.ask(&Command::Query(query))? {
            QueryResponse::Targets(targets) => targets.iter().map(ToString::to_string).collect(),
            QueryResponse::Target(target) => vec![target.to_string()],
            QueryResponse::Function(function) => vec![function.to_string()],
            QueryResponse::Property(property) => vec![property.to_string()],
            QueryResponse::TargetNotFound => return self.fail("Target not found."),
            QueryResponse::EntryNotFound => return self.fail("Function not found."),
            QueryResponse::NotReady => return self.fail(NOT_READY),
        };
        lines.into_iter().for_each(|line| self.logger.bare(Level::Info, line));
        Ok(())
    }

    /// Calls a function and prints what it returns.
    pub fn call_function(
        &mut self,
        target: &str,
        function: &str,
        arguments: &[String],
        out: &mut dyn Write,
    ) -> Result<(), Failed> {
        if target.is_empty() {
            return self.fail("Target required to send message.");
        } else if function.is_empty() {
            return self.fail("Function required to send message.");
        }
        let call = Call { target: target.to_owned(), function: function.to_owned(), arguments: arguments.to_vec() };
        match self.ask(&Command::Call(call))? {
            CallResponse::Completed(result) => {
                if !result.is_void {
                    self.print(out, &result.return_value)?;
                }
                Ok(())
            }
            CallResponse::ArgParseFailed(error) => {
                self.logger.bare(Level::Critical, explain(&error, arguments));
                self.fail(&format!("Function definition: {}", error.definition))
            }
            CallResponse::TargetNotFound => self.fail("Target not found."),
            CallResponse::EntryNotFound => self.fail("Function not found."),
            CallResponse::NotReady => self.fail(NOT_READY),
        }
    }

    /// Prints the value of a property.
    pub fn get_property(&mut self, target: &str, property: &str, out: &mut dyn Write) -> Result<(), Failed> {
        if target.is_empty() {
            return self.fail("Target required to send message.");
        } else if property.is_empty() {
            return self.fail("Property required to send message.");
        }
        let read = ReadProperty { target: target.to_owned(), property: property.to_owned() };
        match self.ask(&Command::ReadProperty(read))? {
            PropertyResponse::Value(value) => self.print(out, &value),
            PropertyResponse::TargetNotFound => self.fail("Target not found."),
            PropertyResponse::EntryNotFound => self.fail("Property not found."),
            PropertyResponse::NotReady => self.fail(NOT_READY),
        }
    }

    /// Prints the argument of a signal every time it is emitted, or the first time only.
    pub fn listen_to_signal(
        &mut self,
        target: &str,
        signal: &str,
        once: bool,
        out: &mut dyn Write,
    ) -> Result<(), Failed> {
        if target.is_empty() {
            return self.fail("Target required to listen for signals.");
        } else if signal.is_empty() {
            return self.fail("Signal required to listen.");
        }
        let listen = Listen { target: target.to_owned(), signal: signal.to_owned() };
        let mut response = self.ask(&Command::Listen(listen))?;
        loop {
            match response {
                ListenResponse::Signal(value) => self.print(out, &value)?,
                ListenResponse::TargetNotFound => return self.fail("Target not found."),
                ListenResponse::EntryNotFound => return self.fail("Signal not found."),
                ListenResponse::NotReady => return self.fail(NOT_READY),
            }
            if once {
                return Ok(());
            }
            response = self.wait_response()?;
        }
    }

    fn print(&self, out: &mut dyn Write, line: &str) -> Result<(), Failed> {
        writeln!(out, "{line}").and_then(|()| out.flush()).map_err(|error| {
            // Whoever read it has seen enough.
            if error.kind() != io::ErrorKind::BrokenPipe {
                log!(self.logger, IPC, Critical, "Failed to write output: {error}");
            }
            Failed
        })
    }
}

const NOT_READY: &str = "Not ready to accept queries yet.";

fn explain(error: &message::ArgParseFailed, provided: &[String]) -> String {
    let wanted = &error.definition.arguments;
    let index = usize::from(error.param_index);
    match (wanted.get(index), provided.get(index)) {
        (Some((_, type_name)), Some(argument)) if !error.is_count_mismatch => format!(
            "Unable to parse argument {} as {}. Provided argument: {}",
            index + 1,
            quote(type_name),
            quote(argument)
        ),
        _ => format!(
            "Too {} arguments provided ({} required but {} were provided.)",
            if wanted.len() < provided.len() { "many" } else { "few" },
            wanted.len(),
            provided.len()
        ),
    }
}
