//! `--daemonize`: the process that was started waits until the config runs in another one.
//!
//! Ported from src/launch/command.cpp and src/launch/main.cpp of dux-qt-runtime (LGPL-3.0-only). The C++ program
//! forks, which is only sound without threads. This one starts itself again, and passes a socket as standard input.

use std::fs::OpenOptions;
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::Command;

use rustix::process::{getppid, setsid};
use rustix::stdio::{dup2_stderr, dup2_stdin, dup2_stdout, stdin};

use crate::env::Env;

/// Holds the id of the process that waits. Programs the daemon starts inherit it, but have another parent.
const WAITING: &str = "__DUX_DAEMON_OF";

/// Leads back to the process that waits. It takes dropping without [`Daemon::ready`] as a success.
#[must_use]
pub struct Daemon(UnixStream);

pub(super) enum Side {
    /// This is the new process, which goes on.
    Daemon(Daemon),
    /// This is the old one, and the new one was ready or failed.
    Waited(i32),
}

/// Goes on in a new process without a terminal.
pub(super) fn daemonize(env: &mut Env) -> io::Result<Side> {
    let parent = getppid().map(|pid| pid.to_string());
    if parent.is_some() && env.get(WAITING) == parent.as_deref() {
        *env = env.without(WAITING);
        let socket = UnixStream::from(stdin().try_clone_to_owned()?);
        dup2_stdin(null()?)?;
        // Fails only for the leader of a process group, which a new process isn't.
        setsid()?;
        return Ok(Side::Daemon(Daemon(socket)));
    }

    let (mut waiting, socket) = UnixStream::pair()?;
    let mut arguments = std::env::args_os();
    // An executable that was replaced since still runs under this name.
    let program = std::env::current_exe().ok().filter(|p| p.exists()).unwrap_or_else(|| "/proc/self/exe".into());
    let mut command = Command::new(program);
    if let Some(name) = arguments.next() {
        command.arg0(name);
    }
    command.args(arguments).env(WAITING, std::process::id().to_string()).stdin(OwnedFd::from(socket)).spawn()?;
    // It holds the other end of the socket.
    drop(command);

    let mut code = [0; 4];
    Ok(Side::Waited(waiting.read_exact(&mut code).map_or(0, |()| i32::from_ne_bytes(code))))
}

fn null() -> io::Result<std::fs::File> {
    OpenOptions::new().read(true).write(true).open("/dev/null")
}

impl Daemon {
    /// Ends the wait with an exit code, and lets go of the terminal.
    pub fn ready(mut self, code: i32) -> io::Result<()> {
        let told = self.0.write_all(&code.to_ne_bytes());
        let null = null()?;
        dup2_stdout(&null)?;
        dup2_stderr(&null)?;
        told
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "gives up its output, so the test below runs it in a process of its own"]
    fn ready_when_nobody_waits() {
        let (waiting, socket) = UnixStream::pair().unwrap();
        drop(waiting);
        assert!(Daemon(socket).ready(0).is_err());
        writeln!(io::stdout(), "still heard").unwrap();
    }

    #[test]
    fn the_terminal_is_free_when_nobody_waits_any_more() {
        let arguments = ["cli::daemon::tests::ready_when_nobody_waits", "--exact", "--ignored"];
        let output = Command::new(std::env::current_exe().unwrap()).args(arguments).output().unwrap();
        let said = String::from_utf8(output.stdout).unwrap();
        assert!(output.status.success() && said.contains("running 1 test"), "{said}");
        assert!(!said.contains("still heard"), "{said}");
    }
}
