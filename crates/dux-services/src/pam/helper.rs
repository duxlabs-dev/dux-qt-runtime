//! The process that calls libpam, whose modules may block, crash and change the process they run in.
//!
//! Ported from src/services/pam/subprocess.cpp and src/services/pam/ipc.cpp of dux-qt-runtime (LGPL-3.0-only). The
//! C++ runtime forks for it, which is only sound without threads. This starts the program again.

use std::ffi::{CStr, CString};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;

use rustix::event::{PollFd, PollFlags, poll};
use rustix::process::{Signal, getpid, kill_process};
use rustix::stdio::{dup2_stdin, stdin};

use super::ffi;

/// More than PAM allows for a message or a response, and less than a socket has room for.
pub(super) const MAX_LENGTH: usize = 1 << 16;

/// How it ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Exit {
    Success = 0,
    StartFailed = 1,
    AuthFailed = 2,
    MaxTries = 3,
    PamError = 4,
}

/// What the helper sends.
#[derive(Debug, PartialEq)]
pub(super) enum Report {
    Exit(Exit),
    Request { message: String, is_error: bool, response_required: bool, response_visible: bool },
}

pub(super) fn write_text(writer: &mut impl Write, text: &[u8]) -> io::Result<()> {
    if text.len() > MAX_LENGTH {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "the text is too long"));
    }
    writer.write_all(&[&(text.len() as u32).to_ne_bytes(), text].concat())
}

pub(super) fn read_text(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    reader.read_exact(&mut length)?;
    let length = u32::from_ne_bytes(length) as usize;
    if length > MAX_LENGTH {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut text = vec![0; length];
    reader.read_exact(&mut text)?;
    Ok(text)
}

impl Report {
    pub fn read(reader: &mut impl Read) -> io::Result<Self> {
        let mut head = [0; 2];
        reader.read_exact(&mut head)?;
        let exits = [Exit::Success, Exit::StartFailed, Exit::AuthFailed, Exit::MaxTries, Exit::PamError];
        match head {
            [0, code] => exits.get(usize::from(code)).map(|exit| Self::Exit(*exit)),
            [1, flags] => Some(Self::Request {
                message: String::from_utf8_lossy(&read_text(reader)?).into_owned(),
                is_error: flags & 1 != 0,
                response_required: flags & 2 != 0,
                response_visible: flags & 4 != 0,
            }),
            _ => None,
        }
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    fn write(&self, writer: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Exit(exit) => writer.write_all(&[0, *exit as u8]),
            Self::Request { message, is_error, response_required, response_visible } => {
                let flags = u8::from(*is_error) | u8::from(*response_required) << 1 | u8::from(*response_visible) << 2;
                writer.write_all(&[1, flags])?;
                write_text(writer, message.as_bytes())
            }
        }
    }
}

/// Runs in the process that [`super::PamHelper`] starts, with a socket to the shell as standard input.
pub fn pam_helper_main() -> ! {
    std::process::exit(match run() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("quickshell.service.pam.subprocess: {error}");
            1
        }
    })
}

fn run() -> io::Result<()> {
    let mut socket = UnixStream::from(stdin().try_clone_to_owned()?);
    // So that programs that modules start don't get it.
    dup2_stdin(std::fs::File::open("/dev/null")?)?;
    die_with(socket.try_clone()?)?;

    let mut text = || Ok::<_, io::Error>(CString::new(read_text(&mut socket)?)?);
    let (log, directory, config, user) = (text()?, text()?, text()?, text()?);
    let log = |text: std::fmt::Arguments| {
        if !log.is_empty() {
            eprintln!("quickshell.service.pam.subprocess: {text}");
        }
    };
    log(format_args!("Starting pam session for user {user:?} with config {config:?} in dir {directory:?}"));

    let mut converse = |style, message: &CStr| {
        let response_required = matches!(style, ffi::PROMPT_ECHO_OFF | ffi::PROMPT_ECHO_ON);
        let request = Report::Request {
            message: message.to_string_lossy().chars().take(MAX_LENGTH / 4).collect(),
            is_error: style == ffi::ERROR_MSG,
            response_required,
            response_visible: style != ffi::PROMPT_ECHO_OFF,
        };
        log(format_args!("Relaying pam message: {request:?}"));
        let response = request
            .write(&mut socket)
            .and_then(|()| if response_required { read_text(&mut socket).map(Some) } else { Ok(None) });
        // Without the shell there is nobody to authenticate for.
        let response = response.unwrap_or_else(|_| std::process::exit(1));
        response.map(|mut text| {
            text.truncate(text.iter().position(|byte| *byte == 0).unwrap_or(text.len()));
            CString::new(text).unwrap_or_default()
        })
    };
    let exit = match ffi::authenticate(&directory, &config, &user, &mut converse) {
        Ok(()) => Exit::Success,
        Err(ffi::Failed::Unavailable(error)) => {
            eprintln!("quickshell.service.pam.subprocess: Unable to use libpam: {error}");
            Exit::StartFailed
        }
        Err(ffi::Failed::Start(ffi::Failure { code, message })) => {
            eprintln!(
                "quickshell.service.pam.subprocess: Unable to start pam conversation with error \"{message}\" (code \
                 {code})"
            );
            Exit::StartFailed
        }
        Err(ffi::Failed::Authenticate(ffi::Failure { code: ffi::AUTH_ERR, .. })) => Exit::AuthFailed,
        Err(ffi::Failed::Authenticate(ffi::Failure { code: ffi::MAXTRIES, .. })) => Exit::MaxTries,
        Err(ffi::Failed::Authenticate(ffi::Failure { code, message })) => {
            eprintln!("quickshell.service.pam.subprocess: Error while authenticating: \"{message}\" (code {code})");
            Exit::PamError
        }
    };
    log(format_args!("The result is {exit:?}."));
    Report::Exit(exit).write(&mut socket)
}

/// Ends this process with the shell, in a way that no module can prevent.
fn die_with(socket: UnixStream) -> io::Result<()> {
    std::thread::Builder::new().name("lifeline".into()).spawn(move || {
        let mut sockets = [PollFd::new(&socket, PollFlags::RDHUP)];
        while poll(&mut sockets, None).is_err() {}
        _ = kill_process(getpid(), Signal::KILL);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_arrive_as_they_were_sent() {
        let request = |is_error, response_required| Report::Request {
            message: "Password: ä".into(),
            is_error,
            response_required,
            response_visible: !response_required,
        };
        let reports = [request(true, false), request(false, true), Report::Exit(Exit::MaxTries)];
        let mut bytes = Vec::new();
        reports.iter().for_each(|report| report.write(&mut bytes).unwrap());
        let mut reader = &*bytes;
        for report in reports {
            assert_eq!(Report::read(&mut reader).unwrap(), report);
        }
        for broken in [&[0, 9][..], &[0, 5], &[2, 0], &[1, 0, 255, 255, 255, 255], &[1]] {
            assert!(Report::read(&mut &*broken).is_err());
        }
    }
}
