//! polkit's helper, which runs PAM as root and asks us what PAM asks.
//!
//! The parts of polkitagentsession.c of polkit (LGPL-2.0-or-later) that src/services/polkit/session.cpp of
//! dux-qt-runtime (LGPL-3.0-only) needs.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use rustix::process::{Pid, Signal, kill_process};

use crate::worker::{Connection, connect_now};

/// Where the helper is. The first that is there is used.
#[derive(Clone, Debug)]
pub struct HelperPaths {
    /// Of newer versions, which need no setuid program.
    pub socket: PathBuf,
    pub programs: Vec<PathBuf>,
}

impl Default for HelperPaths {
    fn default() -> Self {
        let programs = [
            "/usr/lib/polkit-1/polkit-agent-helper-1",
            "/usr/libexec/polkit-1/polkit-agent-helper-1",
            "/usr/libexec/polkit-agent-helper-1",
            // NixOS
            "/run/wrappers/bin/polkit-agent-helper-1",
        ];
        Self { socket: "/run/polkit/agent-helper.socket".into(), programs: programs.map(PathBuf::from).to_vec() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    Prompt { text: String, echo: bool },
    Error(String),
    Info(String),
    Finished { success: bool },
}

impl Line {
    fn parse(line: &[u8]) -> Option<Self> {
        let line = String::from_utf8_lossy(&unescape(line)).into_owned();
        let after = |prefix: &str| line.strip_prefix(prefix).map(str::to_owned);
        after("PAM_PROMPT_ECHO_OFF ")
            .map(|text| Self::Prompt { text, echo: false })
            .or_else(|| after("PAM_PROMPT_ECHO_ON ").map(|text| Self::Prompt { text, echo: true }))
            .or_else(|| after("PAM_ERROR_MSG ").map(Self::Error))
            .or_else(|| after("PAM_TEXT_INFO ").map(Self::Info))
            .or_else(|| after("SUCCESS").map(|_| Self::Finished { success: true }))
            .or_else(|| after("FAILURE").map(|_| Self::Finished { success: false }))
    }
}

/// What g_strcompress() makes of a line.
fn unescape(line: &[u8]) -> Vec<u8> {
    let mut text = Vec::with_capacity(line.len());
    let mut rest = line.iter().copied().peekable();
    while let Some(byte) = rest.next() {
        if byte != b'\\' {
            text.push(byte);
            continue;
        }
        let Some(escaped) = rest.next() else { break };
        text.push(match escaped {
            b'b' => 8,
            b'f' => 12,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'v' => 11,
            b'0'..=b'7' => {
                let mut number = escaped - b'0';
                for _ in 0..2 {
                    let Some(digit) = rest.next_if(|byte| (b'0'..=b'7').contains(byte)) else { break };
                    number = number.wrapping_mul(8).wrapping_add(digit - b'0');
                }
                number
            }
            other => other,
        });
    }
    text
}

/// A helper at work. Dropping it ends it.
pub(super) struct Helper {
    input: Option<Box<dyn Write + Send>>,
    child: Option<Child>,
    _socket: Option<Connection>,
}

impl Helper {
    /// Starts to authenticate a user. `heard` is called on another thread with what the helper says, until it says
    /// that it is finished or returns false.
    pub fn start(
        paths: &HelperPaths,
        user: &str,
        cookie: &str,
        heard: impl Fn(Line) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        let (mut helper, output, greeting): (_, Box<dyn Read + Send>, _) = match connect_now(&paths.socket) {
            Ok(stream) => {
                let input = Box::new(stream.try_clone()?);
                let socket = Some(Connection(stream.try_clone()?));
                let helper = Self { input: Some(input), child: None, _socket: socket };
                (helper, Box::new(stream), format!("{user}\n{cookie}\n"))
            }
            Err(_) => {
                let program =
                    paths.programs.iter().find(|program| program.exists()).ok_or_else(|| {
                        io::Error::new(io::ErrorKind::NotFound, "polkit-agent-helper-1 is not installed")
                    })?;
                let mut child = Command::new(program).arg(user).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
                let (input, output) = (child.stdin.take(), child.stdout.take());
                let input = input.map(|input| Box::new(input) as _);
                let helper = Self { input, child: Some(child), _socket: None };
                let output = output.ok_or(io::ErrorKind::BrokenPipe)?;
                (helper, Box::new(output), format!("{cookie}\n"))
            }
        };
        helper.write(&greeting)?;
        std::thread::Builder::new().name("polkit-helper".into()).spawn(move || {
            let mut output = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                let read = output.read_until(b'\n', &mut line);
                if line.last() == Some(&b'\n') {
                    line.pop();
                }
                // Its end, or anything we don't know, is a failure.
                let line = if matches!(read, Ok(1..)) { Line::parse(&line) } else { None };
                let line = line.unwrap_or(Line::Finished { success: false });
                let last = matches!(line, Line::Finished { .. });
                if !heard(line) || last {
                    return;
                }
            }
        })?;
        Ok(helper)
    }

    fn write(&mut self, text: &str) -> io::Result<()> {
        self.input.as_mut().map_or(Ok(()), |input| input.write_all(text.as_bytes()).and_then(|()| input.flush()))
    }

    pub fn respond(&mut self, response: &str) -> io::Result<()> {
        // The next line would answer a question that wasn't asked yet.
        self.write(&format!("{}\n", response.lines().next().unwrap_or_default()))
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.input = None;
        if let Some(mut child) = self.child.take() {
            if let Some(pid) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) {
                _ = kill_process(pid, Signal::TERM);
            }
            // PAM may take its time to end.
            _ = std::thread::Builder::new().name("polkit-reaper".into()).spawn(move || child.wait());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let prompt = |text: &str, echo| Some(Line::Prompt { text: text.into(), echo });
        assert_eq!(Line::parse(b"PAM_PROMPT_ECHO_OFF Password: "), prompt("Password: ", false));
        assert_eq!(Line::parse(b"PAM_PROMPT_ECHO_ON "), prompt("", true));
        assert_eq!(Line::parse(br"PAM_ERROR_MSG a\nb\\\303\251\12"), Some(Line::Error("a\nb\\é\n".into())));
        assert_eq!(Line::parse(b"PAM_TEXT_INFO x\\"), Some(Line::Info("x".into())));
        assert_eq!(Line::parse(b"SUCCESS"), Some(Line::Finished { success: true }));
        assert_eq!(Line::parse(b"FAILURE"), Some(Line::Finished { success: false }));
        assert_eq!(Line::parse(b"Segmentation fault"), None);
    }

    #[test]
    fn dropping_it_hangs_up() {
        let socket = std::env::temp_dir().join(format!("dux-polkit-{}", std::process::id()));
        let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let paths = HelperPaths { socket, programs: Vec::new() };
        let helper = Helper::start(&paths, "joe", "cookie", |_| true).unwrap();
        std::fs::remove_file(&paths.socket).unwrap();
        let mut peer = listener.accept().unwrap().0;
        peer.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        drop(helper);
        let mut said = String::new();
        peer.read_to_string(&mut said).unwrap();
        assert_eq!(said, "joe\ncookie\n");
    }
}
