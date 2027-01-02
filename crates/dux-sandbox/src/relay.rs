//! The worker's end of the programs that a script in the sandbox starts and the shell runs.
//!
//! The first directory on the sandbox's PATH has a file for each of `Sandbox.hostPrograms`, which is the worker's own
//! small program under that name (`program/stand_in.rs`). It leaves what it was started with in a directory here, says so
//! on a named pipe, and passes on its input, output and exit code over two more, and the signals it gets over the first.
//! What it asks for goes to the shell as the same request a `Process` of the plugin makes, so the shell decides about it
//! the same way.
//!
//! A SIGSTOP is only passed on if the plugin sent it with `Process.signal()`: the program doesn't see it, and nothing
//! tells the worker of one that a script sent.

use std::collections::VecDeque;
use std::io::{self, Read};
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;
use std::time::{Duration, Instant};

use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, mkdirat, mknodat, openat, unlinkat};
use rustix::io::{Errno, read, retry_on_intr, write};
use rustix::process::Signal;

use crate::channel::Stream;
use crate::process::{InputState, Streams};
use crate::program::{
    FRAME_EXIT, FRAME_HEAD, FRAME_INPUT, FRAME_INPUT_CLOSED, FRAME_INPUT_END, FRAME_INPUT_WANTED, FRAME_MAX,
    FRAME_STDERR, FRAME_STDOUT, FRAME_TAKEN, RELAY_CALL_LENGTH, RELAY_CALL_PREFIX, RELAY_DIR, RELAY_PIPE,
    RELAY_SIGNAL_LENGTH, frame_head, frame_size,
};
use crate::reactor::{Interest, Key, Scope, Timer, Watched, What};
use crate::worker::{ProcessOrder, ProcessReport, ProcessRequest, next_call};

/// The programs of a worker's scripts that may wait for the shell at once.
const MAX_CALLS: usize = 64;
/// A command line longer than this the shell would not take either.
const MAX_REQUEST: usize = 256 << 10;
const MAX_CALLERS: usize = 16;
/// Output waits here while the program that asked doesn't read it, and from the first of these on with the shell's
/// program.
const PAUSE_UNSENT: usize = 1 << 20;
const MAX_UNSENT: usize = 8 << 20;
/// Input for the shell in one window of this length. About a third of what it takes, which leaves the rest to the
/// plugin's own messages.
const INPUT_WINDOW: Duration = Duration::from_millis(100);
const WINDOW_BYTES: usize = 400 << 10;
const WINDOW_MESSAGES: u32 = 100;
const MAX_ERROR: usize = 1024;

/// What the relay has for the shell.
#[derive(Debug)]
pub enum RelayEvent {
    /// A script started a program. `call` is one of [`next_call`](crate::worker::next_call).
    Start {
        call: u64,
        request: ProcessRequest,
    },
    Order {
        call: u64,
        order: ProcessOrder,
    },
}

pub struct Relay {
    scope: Scope,
    /// The directory the calls are in.
    folder: OwnedFd,
    pipe: Watched<OwnedFd>,
    line: Vec<u8>,
    calls: Vec<Call>,
    window: Window,
}

/// Counts input that goes to the shell, which closes the connection of a worker that sends too much at once.
pub struct Window {
    /// Runs while what was sent since it started counts.
    end: Timer,
    runs: bool,
    bytes: usize,
    messages: u32,
}

impl Window {
    pub fn new(scope: &Scope) -> Self {
        Self { end: scope.timer(), runs: false, bytes: 0, messages: 0 }
    }

    /// Its timer went off.
    pub fn ended(&mut self) {
        self.runs = false;
    }

    pub fn count(&mut self, bytes: usize) {
        if !self.runs {
            (self.runs, self.bytes, self.messages) = (true, 0, 0);
            self.end.set(Some(Instant::now() + INPUT_WINDOW));
        }
        self.bytes += bytes;
        self.messages += 1;
    }

    pub fn takes_input(&self) -> bool {
        !self.runs || (self.bytes < WINDOW_BYTES && self.messages < WINDOW_MESSAGES)
    }
}

/// One such program, from when it asks until it is over on either side.
struct Call {
    /// Of its directory.
    name: Vec<u8>,
    /// Of the program that asked, in the sandbox.
    pid: u32,
    /// Its number. `None` once the shell is done with it.
    call: Option<u64>,
    input: Watched<OwnedFd>,
    /// Tells also that the program that asked is gone.
    output: Watched<OwnedFd>,
    received: Vec<u8>,
    unsent: VecDeque<u8>,
    started: bool,
    input_wanted: bool,
    paused: bool,
}

/// It is over on the side of the program that asked.
struct Gone;

impl Relay {
    /// Before the worker starts anything that could look for it.
    pub fn new(scope: Scope) -> io::Result<Self> {
        Self::in_folder(scope, Path::new(RELAY_DIR))
    }

    fn in_folder(scope: Scope, folder: &Path) -> io::Result<Self> {
        let there = |made| if made == Err(Errno::EXIST) { Ok(()) } else { made };
        there(mkdirat(CWD, folder, Mode::RWXU))?;
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let folder = openat(CWD, folder, flags, Mode::empty())?;
        there(mknodat(&folder, RELAY_PIPE, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0))?;
        // Open for writing as well, so that it doesn't end with the first program that is done.
        let pipe = open_file(&folder, RELAY_PIPE, OFlags::RDWR, FileType::Fifo)?;
        let pipe = scope.watch(pipe, Interest::READ)?;
        let window = Window::new(&scope);
        Ok(Self { scope, folder, pipe, line: Vec::new(), calls: Vec::new(), window })
    }

    pub fn happened(&mut self, key: Key, what: What, events: &mut Vec<RelayEvent>) {
        if key == self.pipe.key() {
            self.read_requests(events);
        } else if key == self.window.end.key() {
            self.window.ended();
        } else if let Some(at) = self.calls.iter().position(|call| call.input.key() == key || call.output.key() == key)
        {
            let call = &mut self.calls[at];
            let result = match what {
                _ if key == call.input.key() => call.read_input(&mut self.window, events),
                What::Ready { gone: true, .. } => Err(Gone),
                _ => call.write_output(events),
            };
            self.settle(at, result, events);
        }
        self.update_inputs(events);
    }

    /// What the shell said of a call, which may have to wait from here on. False if it isn't one of a script's.
    pub fn report(&mut self, call: u64, report: &ProcessReport, events: &mut Vec<RelayEvent>) -> bool {
        let Some(at) = self.calls.iter().position(|known| known.call == Some(call)) else { return false };
        let result = self.calls[at].report(report, events);
        self.settle(at, result, events);
        self.update_inputs(events);
        true
    }

    /// The worker stopped a process of the sandbox with a SIGSTOP, which may be one that asked for another.
    pub fn stopped(&mut self, pid: u32, events: &mut Vec<RelayEvent>) {
        for call in self.calls.iter().filter(|call| call.pid == pid) {
            call.order(ProcessOrder::Signal(Signal::STOP.as_raw()), events);
        }
    }

    fn settle(&mut self, at: usize, result: Result<(), Gone>, events: &mut Vec<RelayEvent>) {
        if result.is_err() {
            self.calls.swap_remove(at).order(ProcessOrder::Forget, events);
        }
    }

    fn update_inputs(&mut self, events: &mut Vec<RelayEvent>) {
        let takes_input = self.window.takes_input();
        for at in (0..self.calls.len()).rev() {
            let result = self.calls[at].wait_for_input(takes_input);
            self.settle(at, result, events);
        }
    }

    fn read_requests(&mut self, events: &mut Vec<RelayEvent>) {
        let mut bytes = [0; 4096];
        let Ok(count) = retry_on_intr(|| read(&*self.pipe, &mut bytes)) else { return };
        for byte in &bytes[..count] {
            if *byte != b'\n' {
                // One more than the longest line there is tells that it is none.
                if self.line.len() <= RELAY_SIGNAL_LENGTH {
                    self.line.push(*byte);
                }
                continue;
            }
            let line = std::mem::take(&mut self.line);
            match line.split_at_checked(RELAY_CALL_LENGTH) {
                Some((name, [])) => self.open(name, events),
                Some((name, &[tens @ b'0'..=b'9', ones @ b'0'..=b'9'])) => {
                    if let Some(call) = self.calls.iter().find(|call| call.name == name) {
                        call.order(ProcessOrder::Signal(i32::from(tens - b'0') * 10 + i32::from(ones - b'0')), events);
                    }
                }
                _ => {}
            }
        }
    }

    fn open(&mut self, name: &[u8], events: &mut Vec<RelayEvent>) {
        if !name.starts_with(RELAY_CALL_PREFIX.as_bytes()) || name.contains(&b'/') {
            return;
        }
        let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let Ok(folder) = openat(&self.folder, name, flags, Mode::empty()) else { return };
        let request = open_file(&folder, "request", OFlags::RDONLY, FileType::RegularFile);
        let input = open_file(&folder, "in", OFlags::RDONLY, FileType::Fifo);
        // Fails for a program that is gone already.
        let output = open_file(&folder, "out", OFlags::WRONLY, FileType::Fifo);
        for file in ["request", "in", "out"] {
            let _ = unlinkat(&folder, file, AtFlags::empty());
        }
        drop(folder);
        let _ = unlinkat(&self.folder, name, AtFlags::REMOVEDIR);

        let Ok(output) = output else { return };
        let refuse = |error: &str| {
            let text = format!("{error}\n");
            let mut answer = frame_head(FRAME_STDERR, text.len()).to_vec();
            answer.extend(text.as_bytes());
            answer.extend(frame_head(FRAME_EXIT, 1));
            answer.push(126);
            // The pipe is new, and has room for this.
            let _ = write(&output, &answer);
        };
        let mut text = Vec::new();
        if let Ok(request) = request {
            let _ = std::fs::File::from(request).take(MAX_REQUEST as u64 + 1).read_to_end(&mut text);
        }
        if text.len() > MAX_REQUEST {
            return refuse("the command line is too long");
        }
        let Some((pid, request)) = parse_request(&text) else { return refuse("no command to run") };
        if self.calls.len() >= MAX_CALLS {
            return refuse("too many programs at once");
        }
        let Ok(input) = input else { return refuse("its input cannot be opened") };
        // Neither is one on a disk, and so both can be waited for.
        let (Ok(input), Ok(output)) =
            (self.scope.watch(input, Interest::NONE), self.scope.watch(output, Interest::END))
        else {
            return;
        };
        let number = next_call();
        let mut call = Call {
            name: name.to_vec(),
            pid,
            call: Some(number),
            input,
            output,
            received: Vec::new(),
            unsent: VecDeque::new(),
            started: false,
            input_wanted: true,
            paused: false,
        };
        if call.send(FRAME_TAKEN, &[], events).is_ok() {
            self.calls.push(call);
            events.push(RelayEvent::Start { call: number, request });
        }
    }
}

/// A file of a call, if it is the kind it should be. Never waits for the other end of a pipe.
fn open_file(folder: impl AsFd, name: &str, flags: OFlags, kind: FileType) -> io::Result<OwnedFd> {
    let flags = flags | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = openat(folder, name, flags, Mode::empty())?;
    let is_right = FileType::from_raw_mode(rustix::fs::fstat(&file)?.st_mode) == kind;
    is_right.then_some(file).ok_or_else(|| io::ErrorKind::InvalidInput.into())
}

/// The process that asked and what for.
fn parse_request(text: &[u8]) -> Option<(u32, ProcessRequest)> {
    let text = String::from_utf8_lossy(text.strip_suffix(b"\0")?);
    let mut fields = text.split('\0');
    let (callers, here, pid) = (fields.next()?, fields.next()?, fields.next()?);
    let mut command: Vec<_> = fields.map(str::to_owned).collect();
    // By its name, whatever the script called it by: the file it started is only a stand-in.
    let first = command.first_mut()?;
    *first = first.rsplit('/').next()?.to_owned();
    let request = ProcessRequest {
        command,
        working_directory: here.to_owned(),
        streams: Streams { input: true, output: true, errors: true },
        callers: callers.split('\n').filter(|file| !file.is_empty()).take(MAX_CALLERS).map(str::to_owned).collect(),
        ..ProcessRequest::default()
    };
    Some((pid.parse().unwrap_or(0), request))
}

impl Call {
    fn order(&self, order: ProcessOrder, events: &mut Vec<RelayEvent>) {
        if let Some(call) = self.call {
            events.push(RelayEvent::Order { call, order });
        }
    }

    fn report(&mut self, report: &ProcessReport, events: &mut Vec<RelayEvent>) -> Result<(), Gone> {
        match report {
            // The shell keeps what comes before that, and may ask the user first.
            ProcessReport::Started { .. } => {
                self.started = true;
                if self.input_wanted {
                    self.send(FRAME_INPUT_WANTED, &[], events)?;
                }
            }
            ProcessReport::Input(state) => {
                self.input_wanted = *state == InputState::Wanted;
                if *state == InputState::Closed {
                    self.send(FRAME_INPUT_CLOSED, &[], events)?;
                }
            }
            ProcessReport::Output { stream, bytes } => {
                let kind = if *stream == Stream::Errors { FRAME_STDERR } else { FRAME_STDOUT };
                for piece in bytes.chunks(FRAME_MAX) {
                    self.send(kind, piece, events)?;
                }
            }
            ProcessReport::Finished(result) => {
                self.call = None;
                let code = match result {
                    // Of one that a signal ended, the exit code is the signal.
                    Ok(finished) if finished.crashed => 128 + (finished.exit_code & 0x7f),
                    Ok(finished) => finished.exit_code,
                    Err(error) => {
                        let text: String = error.chars().take(MAX_ERROR).chain(['\n']).collect();
                        self.send(FRAME_STDERR, text.as_bytes(), events)?;
                        126
                    }
                };
                self.send(FRAME_EXIT, &[code as u8], events)?;
            }
        }
        Ok(())
    }

    fn wait_for_input(&mut self, takes_input: bool) -> Result<(), Gone> {
        let reads = self.call.is_some() && self.started && self.input_wanted && takes_input;
        self.input.wait_for(if reads { Interest::READ } else { Interest::NONE }).map_err(|_| Gone)
    }

    fn send(&mut self, kind: u8, bytes: &[u8], events: &mut Vec<RelayEvent>) -> Result<(), Gone> {
        self.unsent.extend(frame_head(kind, bytes.len()));
        self.unsent.extend(bytes);
        if self.unsent.len() > MAX_UNSENT {
            return Err(Gone);
        }
        self.output.wait_for(Interest::WRITE).map_err(|_| Gone)?;
        if !self.paused && self.call.is_some() && self.unsent.len() >= PAUSE_UNSENT {
            self.paused = true;
            self.order(ProcessOrder::Pause(true), events);
        }
        Ok(())
    }

    /// Gone also once all is said of one that is over.
    fn write_output(&mut self, events: &mut Vec<RelayEvent>) -> Result<(), Gone> {
        if self.unsent.is_empty() {
            return Ok(());
        }
        match retry_on_intr(|| write(&*self.output, self.unsent.as_slices().0)) {
            Ok(count) => drop(self.unsent.drain(..count)),
            Err(Errno::AGAIN) => return Ok(()),
            Err(_) => return Err(Gone),
        }
        if self.paused && self.unsent.len() < PAUSE_UNSENT / 2 {
            self.paused = false;
            self.order(ProcessOrder::Pause(false), events);
        }
        if self.unsent.is_empty() {
            self.unsent.shrink_to(FRAME_MAX);
            self.output.wait_for(Interest::END).map_err(|_| Gone)?;
            if self.call.is_none() {
                return Err(Gone);
            }
        }
        Ok(())
    }

    fn read_input(&mut self, window: &mut Window, events: &mut Vec<RelayEvent>) -> Result<(), Gone> {
        let mut bytes = vec![0; FRAME_MAX];
        match retry_on_intr(|| read(&*self.input, &mut bytes[..])) {
            // The program that asked is gone: killed, or its output is no longer wanted.
            Ok(0) => return Err(Gone),
            Ok(count) => self.received.extend(&bytes[..count]),
            Err(Errno::AGAIN) => return Ok(()),
            Err(_) => return Err(Gone),
        }
        let (mut text, mut ended, mut rest) = (Vec::new(), false, self.received.as_slice());
        while let Some((head, after)) = rest.split_first_chunk::<FRAME_HEAD>() {
            let size = frame_size(*head);
            if size > FRAME_MAX {
                return Err(Gone);
            }
            let Some((data, after)) = after.split_at_checked(size) else { break };
            match head[0] {
                FRAME_INPUT => text.extend(data),
                FRAME_INPUT_END => ended = true,
                _ => {}
            }
            rest = after;
        }
        self.received = rest.to_vec();
        if !text.is_empty() {
            window.count(text.len());
            self.order(ProcessOrder::Write(text), events);
        }
        if ended {
            self.order(ProcessOrder::EndInput, events);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::io::Write;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use super::*;
    use crate::host::SpawnOptions;
    use crate::process::{ProcessEvent, Processes};
    use crate::program::{HOST_PROGRAMS_DIR, HOST_PROGRAMS_OWN, HOST_PROGRAMS_RUN, WORKER_PROGRAM, bytes};
    use crate::reactor::{Owner, Reactor};

    /// Scripts in a sandbox, and a shell that runs `cat`, `sh` and `printenv RELAY` for them.
    struct Setting {
        reactor: Reactor,
        folder: PathBuf,
        relay: Relay,
        /// What the shell runs, and the sandbox itself.
        shell: Processes,
        sandbox: Processes,
        asked: Vec<ProcessRequest>,
        output: [String; 2],
        pids: Vec<u32>,
        code: Option<i32>,
    }

    impl Drop for Setting {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    impl Setting {
        fn new(name: &str) -> Option<Self> {
            let folder = std::env::temp_dir().join(format!("dux-sandbox-{name}-{}", std::process::id()));
            for part in ["links/.only/printenv/RELAY", "calls"] {
                std::fs::create_dir_all(folder.join(part)).unwrap();
            }
            for (name, text) in [("program", bytes()), ("in-place", format!("#!{HOST_PROGRAMS_RUN}\n").as_bytes())] {
                // Written here, a program that another test starts meanwhile could have it open: then it can't be run.
                let mut writing = std::process::Command::new("sh");
                writing.args(["-c", "cat > \"$0\" && chmod +x \"$0\""]).arg(folder.join(name));
                let mut writing = writing.stdin(std::process::Stdio::piped()).spawn().unwrap();
                writing.stdin.take().unwrap().write_all(text).unwrap();
                assert!(writing.wait().unwrap().success());
            }
            for name in ["cat", "sh", "printenv", ".run"] {
                symlink(WORKER_PROGRAM, folder.join("links").join(name)).unwrap();
            }
            std::fs::write(folder.join("secret"), "host secret").unwrap();
            let reactor = Reactor::new().unwrap();
            let [relay, shell, sandbox] = [0, 1, 2].map(|part| reactor.scope(Owner { worker: 1, part }));
            let relay = Relay::in_folder(relay, &folder.join("calls")).unwrap();
            let (shell, sandbox) = (Processes::new(shell), Processes::new(sandbox));
            let (asked, output, pids) = Default::default();
            let mut new = Self { reactor, folder, relay, shell, sandbox, asked, output, pids, code: None };
            let works = new.script("echo up") == "up\n";
            if !works {
                eprintln!("left out, as there can be no sandbox here: {}", new.output[1]);
            }
            works.then_some(new)
        }

        fn host(&self, name: &str) -> String {
            self.folder.join(name).to_str().unwrap().to_owned()
        }

        fn start(&mut self, script: &str) {
            let real = |name: &str| Path::new("/usr/bin").join(name).canonicalize().unwrap().display().to_string();
            let (cat, own) = (real("cat"), format!("{HOST_PROGRAMS_OWN}{}", real("cat")));
            let path = format!("{HOST_PROGRAMS_DIR}:/usr/bin:/bin");
            let (program, links, calls) = (self.host("program"), self.host("links"), self.host("calls"));
            let place = self.host("in-place");
            let command = [
                &["bwrap", "--unshare-user", "--unshare-pid", "--die-with-parent", "--ro-bind", "/usr", "/usr"][..],
                &["--symlink", "usr/bin", "/bin", "--symlink", "usr/lib", "/lib", "--ro-bind-try", "/lib64", "/lib64"],
                &["--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--ro-bind", &program, WORKER_PROGRAM],
                &["--tmpfs", HOST_PROGRAMS_DIR, "--ro-bind", &links, "/links", "--ro-bind", &cat, &own],
                &["--ro-bind", &place, &cat, "--bind", &calls, RELAY_DIR, "--clearenv", "--setenv", "PATH", &path],
                &["--setenv", "DUX_SANDBOX_CALLERS", "Main.qml\nOther.qml", "--", "bash", "-c"],
                &["/usr/bin/cp -a /links/. /dux-programs/ && cd /tmp && eval \"$1\"", "bash", script],
            ];
            let command = command.concat().into_iter().map(str::to_owned).collect();
            let streams = Streams { input: false, output: true, errors: true };
            (self.output, self.code) = Default::default();
            self.sandbox.spawn(0, SpawnOptions { command, ..SpawnOptions::default() }, streams).unwrap();
        }

        /// What a script prints.
        fn script(&mut self, script: &str) -> String {
            self.start(script);
            self.until(|setting| setting.code.is_some());
            self.output[0].clone()
        }

        fn until(&mut self, done: impl Fn(&Self) -> bool) {
            let mut limit = self.reactor.scope(Owner { worker: 0, part: 0 }).timer();
            let end = Instant::now() + Duration::from_secs(30);
            limit.set(Some(end));
            while !done(self) {
                let happened = self.reactor.wait().unwrap();
                assert!(Instant::now() < end, "it takes too long: {:?}", self.output);
                let (mut asked, mut told) = (Vec::new(), Vec::new());
                match happened.owner.part {
                    0 => self.relay.happened(happened.key, happened.what, &mut asked),
                    1 => self.shell.happened(happened.key, happened.what, &mut told),
                    _ => {
                        let mut events = Vec::new();
                        self.sandbox.happened(happened.key, happened.what, &mut events);
                        events.into_iter().for_each(|event| self.note(event));
                    }
                }
                self.carry(asked, told);
            }
        }

        fn note(&mut self, event: ProcessEvent) {
            match event {
                ProcessEvent::Output { stream, bytes, .. } => {
                    self.output[usize::from(stream == Stream::Errors)] += &String::from_utf8_lossy(&bytes);
                }
                ProcessEvent::Finished { result, .. } => self.code = Some(result.unwrap().exit_code),
                _ => {}
            }
        }

        /// What the two ends of the channel do.
        fn carry(&mut self, mut asked: Vec<RelayEvent>, mut told: Vec<ProcessEvent>) {
            while !asked.is_empty() || !told.is_empty() {
                for event in std::mem::take(&mut asked) {
                    match event {
                        RelayEvent::Start { call, request } => {
                            self.asked.push(request.clone());
                            let result = self.run(call, request);
                            if let Err(error) = result {
                                self.relay.report(call, &ProcessReport::Finished(Err(error)), &mut asked);
                            }
                        }
                        RelayEvent::Order { call, order } => match order {
                            ProcessOrder::Write(bytes) => self.shell.write(call, &bytes, &mut told),
                            ProcessOrder::EndInput => self.shell.end_input(call),
                            ProcessOrder::Pause(paused) => self.shell.pause(call, paused),
                            ProcessOrder::Signal(signal) => self.shell.signal(call, signal),
                            ProcessOrder::Forget => self.shell.stop(call),
                        },
                    }
                }
                for event in std::mem::take(&mut told) {
                    let (call, report) = match event {
                        ProcessEvent::Started { call, pid } => {
                            self.pids.push(pid);
                            (call, ProcessReport::Started { pid })
                        }
                        ProcessEvent::Output { call, stream, bytes } => (call, ProcessReport::Output { stream, bytes }),
                        ProcessEvent::Input { call, state } => (call, ProcessReport::Input(state)),
                        ProcessEvent::Finished { call, result } => (call, ProcessReport::Finished(result)),
                        ProcessEvent::TrackedEnded { .. } => continue,
                    };
                    self.relay.report(call, &report, &mut asked);
                }
            }
        }

        fn run(&mut self, call: u64, request: ProcessRequest) -> Result<(), String> {
            let second = request.command.get(1).cloned().unwrap_or_default();
            if second == "refused" {
                return Err("not handled".into());
            }
            let environment = BTreeMap::from([("RELAY".to_owned(), Some("the shell's".to_owned()))]);
            let command = request.command;
            let options = SpawnOptions { command, environment, input: second != "-", ..SpawnOptions::default() };
            self.shell.spawn(call, options, request.streams)
        }
    }

    fn is_alive(pid: u32) -> bool {
        Path::new(&format!("/proc/{pid}")).exists()
    }

    #[test]
    fn a_script_gets_the_programs_of_the_shell_by_their_names() {
        let Some(mut setting) = Setting::new("names") else { return };
        let secret = setting.host("secret");
        assert_eq!(setting.script(&format!("x=$(cat {secret}); echo \"<$x>\"")), "<host secret>\n");
        let asked = &setting.asked[0];
        assert_eq!((&*asked.command[0], &*asked.working_directory), ("cat", "/tmp"));
        assert_eq!(asked.callers, ["Main.qml", "Other.qml"]);
        assert_eq!(setting.script("printf 'a b' | cat | tr a-z A-Z"), "A B");
        assert_eq!(setting.script("sh -c 'echo out; echo err >&2; exit 7' 2>/dev/null; echo $?"), "out\n7\n");
        // Its own files stay its own: what it names is what the shell has there.
        let own = format!("{}/own.txt", setting.folder.display());
        let script = format!("mkdir -p {}; echo mine > {own}; cat {own} 2>&1", setting.folder.display());
        let own = setting.script(&script).to_lowercase();
        assert!(own.contains("no such file"), "{own}");
        // Without the script's environment, its terminal session or an input.
        let bare = format!("env -i PATH=\"$PATH\" setsid -w cat {secret} <&-");
        assert_eq!(setting.script(&bare), "host secret");
        assert_eq!(setting.script("sh -c 'echo out; exit 6' <&- >&- 2>&-; echo $?"), "6\n");
        // `cat -` gets no input here, so what is left stays with the script.
        assert_eq!(setting.script("printf '1\n2\n' | while read x; do cat -; echo $x; done"), "1\n2\n");
        assert_eq!(setting.script("cat refused; echo $?"), "126\n");
        assert_eq!(setting.output[1], "not handled\n");
        assert_eq!(std::fs::read_dir(setting.folder.join("calls")).unwrap().count(), 1, "calls are left");
    }

    #[test]
    fn a_script_reaches_them_by_their_paths_and_the_rest_is_its_own() {
        let Some(mut setting) = Setting::new("paths") else { return };
        let secret = setting.host("secret");
        assert_eq!(setting.script(&format!("/usr/bin/cat {secret}; /bin/cat {secret}")), "host secrethost secret");
        // Of a program that is named with a first argument, the rest is the sandbox's own.
        assert_eq!(setting.script("printenv RELAY; OWN=1 printenv OWN"), "the shell's\n1\n");
        // Under another name the same file is still the sandbox's program.
        assert!(setting.asked.iter().all(|asked| !asked.command[0].contains('/')));
        let own = setting.folder.display().to_string();
        let other = format!("mkdir -p {own}; cd {own}; echo mine > own; rm /dux-programs/cat; /usr/bin/cat own");
        assert_eq!(setting.script(&other), "mine\n");
        assert_eq!(
            setting.script("ln -s /dux-qt-worker /dux-programs/none; mkdir -p /dux-programs/.only/none; none; echo $?"),
            "127\n"
        );
    }

    #[test]
    fn a_hostile_call_holds_up_nothing() {
        let Some(mut setting) = Setting::new("hostile") else { return };
        let secret = setting.host("secret");
        let call = format!(
            "cd {RELAY_DIR}; mkdir call.abcdef call.links1 call.nofile; mkfifo call.abcdef/request call.abcdef/in \
             call.abcdef/out; ln -s /dev/zero call.links1/request; mkfifo call.links1/in call.links1/out; \
             for name in call.abcdef call.links1 call.nofile call.missing call.../../x ..........  $(seq 1 9 | tr -d '\\n')99; \
             do echo $name; done > calls; head -c 100000 /dev/zero > calls; echo > calls; "
        );
        assert_eq!(setting.script(&format!("{call} cat {secret}")), "host secret");
        assert_eq!(setting.asked.len(), 1);
        // More than any may wait for at once.
        let many = "for i in $(seq 70); do sh -c 'sleep 1; echo ran' & done 2>&1; wait";
        let output = setting.script(many);
        assert_eq!(output.matches("ran\n").count(), MAX_CALLS, "{output}");
        assert_eq!(setting.asked.len(), 1 + MAX_CALLS);
    }

    #[test]
    fn much_more_than_any_buffer_holds_gets_through() {
        let Some(mut setting) = Setting::new("much") else { return };
        let mut output = |script| setting.script(script).trim().to_owned();
        assert_eq!(output("sh -c 'head -c 20000000 /dev/zero' | (sleep 1; wc -c)"), "20000000");
        assert_eq!(output("head -c 20000000 /dev/zero | sh -c 'sleep 1; wc -c'"), "20000000");
        assert_eq!(output("for i in $(seq 20000); do echo; done | sh -c 'wc -l'"), "20000");
        // Nobody reads the rest.
        assert_eq!(output("sh -c 'yes | head -c 5000000' | head -c 3"), "y\ny");
        assert_eq!(output("yes | sh -c 'exit 3'; echo $?"), "3");
        // Whoever writes to a program that takes no more input ends before that does.
        let closes = "{ (yes; echo over >&3) | sh -c 'read x; exec <&-; sleep 1; echo $x'; } 3>&1";
        assert_eq!(output(closes), "over\ny");
    }

    #[test]
    fn a_program_is_stopped_and_finishes_however_the_script_ends_it() {
        let Some(mut setting) = Setting::new("ends") else { return };
        let saving = "trap \"echo saved; exit 4\" INT USR2 RTMIN; echo up >&2; while :; do sleep 0.05; done";
        // Waits until the program has said that it is up.
        let (up, is_up) = ("mkfifo up;", "2> up & read _ < up;");
        for signal in ["INT", "USR2", "RTMIN"] {
            let script = format!("{up} sh -c '{saving}' {is_up} kill -{signal} $!; wait $!; echo $?");
            assert_eq!(setting.script(&script), "saved\n4\n", "{signal}");
        }
        // As nohup leaves it, a program hears nothing of the end of the terminal.
        let hup = saving.replace("trap", "trap \"echo hup\" HUP; trap");
        let script = format!("{up} trap '' HUP; sh -c '{hup}' {is_up} kill -HUP $!; sleep 0.3; kill -INT $!; wait $!");
        assert_eq!(setting.script(&script), "saved\n");
        for signal in ["TERM", "HUP"] {
            setting.pids.clear();
            setting.script(&format!("timeout -s {signal} 0.5 sh -c 'exec sleep 30' < /dev/zero; echo $?"));
            assert!(setting.pids.len() == 1 && !is_alive(setting.pids[0]), "{signal}");
        }
        // Killed in the sandbox it can pass nothing on any more.
        let saved = setting.host("saved");
        let script = format!(
            "{up} sh -c 'trap \"sleep 0.3; echo saving; echo > {saved}; exit\" TERM; {}' {is_up} kill -9 $!",
            "echo up >&2; while :; do sleep 0.05; done"
        );
        setting.script(&script);
        setting.until(|setting| setting.shell.is_empty());
        assert!(Path::new(&saved).exists());
    }
}
