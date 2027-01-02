//! Programs of the user's that the shell runs for a worker, after someone decided that it may.
//!
//! Their output goes to the worker as it comes and no faster than it takes it: what it doesn't take stays in the
//! program's pipe, and the program waits.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io::{self, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rustix::io::{Errno, read, retry_on_intr, write};
use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SocketFlags, SocketType, recvmsg, socketpair,
};
use rustix::pipe::{PipeFlags, pipe_with};
use rustix::process::{Pid, PidfdFlags, Signal, WaitId, WaitIdOptions, WaitIdStatus, pidfd_open, waitid};

use crate::channel::Stream;
use crate::files::{Place, WorkerFiles, WorkerRoot, files_left};
use crate::host::{MAX_PROCESSES, SpawnOptions};
use crate::reactor::{Interest, Key, Scope, Timer, Watched, What};
use crate::spawn;

/// What the worker has yet to take at which [`Processes::hold`] is due.
pub const MAX_QUEUED: usize = 1 << 20;
/// One piece of output.
const CHUNK: usize = 48 << 10;
/// What is still read of a program that is over. Something it left running can keep writing.
const MAX_REST: usize = 1 << 20;
/// What a program doesn't read of a worker's input before it is stopped.
const MAX_BACKLOG: usize = 8 << 20;
/// The same for all programs of a worker.
const MAX_BACKLOGS: usize = 32 << 20;
/// The worker is told to wait with more from here on.
const HOLD_BACKLOG: usize = 1 << 20;
/// How much of a program's input a worker sends before it waits to hear whether more is wanted.
pub const INPUT_STEP: usize = 256 << 10;
/// For a program that is asked to end, as a recorder that has to finish its file.
const STOP_GRACE: Duration = Duration::from_secs(5);
const MAX_ARGUMENTS: usize = 4096;

/// What of a program the worker asked to have. It only gets less by asking for less.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Streams {
    pub input: bool,
    pub output: bool,
    pub errors: bool,
}

#[derive(Debug)]
pub enum ProcessEvent {
    Started {
        call: u64,
        pid: u32,
    },
    Output {
        call: u64,
        stream: Stream,
        bytes: Vec<u8>,
    },
    /// What becomes of its input. Before [`ProcessEvent::Started`] for one that gets none.
    Input {
        call: u64,
        state: InputState,
    },
    /// Last for this call.
    Finished {
        call: u64,
        result: Result<Finished, String>,
    },
    /// One that was started detached and tracked is over.
    TrackedEnded {
        call: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputState {
    /// The program keeps up with it.
    Wanted,
    /// It is to get no more for now.
    Held,
    /// Nor ever again.
    Closed,
}

/// The exit code of one that crashed is the signal that ended it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finished {
    pub exit_code: i32,
    pub crashed: bool,
    pub timed_out: bool,
}

/// The programs of one worker, by the numbers the host gave the calls.
pub struct Processes {
    scope: Scope,
    root: WorkerRoot,
    running: Vec<Program>,
    /// Detached ones that were given files of the worker.
    left: Vec<Left>,
    held: bool,
    /// No worker to tell anything.
    ended: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Called(u64),
    /// Ends with the worker, which has nothing else to do with it.
    Tracked(u64),
}

/// A program that is no child of ours, and the folder to remove once it is over.
struct Left {
    process: Watched<OwnedFd>,
    place: Place,
}

struct Program {
    kind: Kind,
    pid: u32,
    /// Readable once it is over. Its key is what the program's own turns are asked for with.
    process: Watched<OwnedFd>,
    outputs: [Option<Watched<OwnedFd>>; 2],
    input: Option<Input>,
    /// When its time is over.
    limit: Option<Instant>,
    /// For that, or the end of its grace if it comes first.
    deadline: Timer,
    /// Yet to be told, in this order.
    input_state: Option<InputState>,
    started: bool,
    /// The worker was told to wait with input.
    input_held: bool,
    /// Bytes it was given since the worker heard whether more is wanted.
    input_given: usize,
    paused: bool,
    stopping: bool,
    timed_out: bool,
    /// Set once it is over, while the last of its output is still on the way.
    finished: Option<Finished>,
    rest: usize,
    place: Option<Place>,
}

struct Input {
    file: Watched<OwnedFd>,
    waiting: VecDeque<u8>,
    ends: bool,
}

impl Processes {
    pub fn new(scope: Scope) -> Self {
        Self { scope, root: WorkerRoot::default(), running: Vec::new(), left: Vec::new(), held: false, ended: false }
    }

    /// The worker runs, as a child of this process. Its files can be opened from now on.
    pub fn set_worker(&mut self, bubblewrap: u32) {
        self.root.take(bubblewrap);
    }

    /// Starts one. With `detached` the call is over when this returns.
    pub fn spawn(&mut self, call: u64, mut options: SpawnOptions, streams: Streams) -> Result<(), String> {
        if options.command.first().is_none_or(String::is_empty) || options.command.len() > MAX_ARGUMENTS {
            return Err("no command to run".into());
        }
        if self.ended {
            return Err("the worker stopped".into());
        }
        let kind = if options.detached { Kind::Tracked(call) } else { Kind::Called(call) };
        let is_untied = options.detached && !options.tracked;
        // One with no ties at all isn't counted, as nothing of it is kept.
        let counts = !is_untied || !options.files.is_empty();
        let is_full = self.running.len() + self.left.len() >= MAX_PROCESSES;
        if counts && (is_full || self.running.iter().any(|program| program.kind == kind)) {
            return Err("too many running processes".into());
        }
        if !files_left() {
            return Err("the shell has too many files open".into());
        }
        let files = match options.files.is_empty() {
            true => WorkerFiles { open: Vec::new(), place: None },
            false => WorkerFiles::open(&self.root, &options.files, &mut options.command)?,
        };
        let failed = |_| "the program could not be started";
        if is_untied {
            self.left.extend(start_untied(&self.scope, &options, files).map_err(failed)?);
            return Ok(());
        }
        let program = Program::start(&self.scope, kind, &options, streams, files, self.held).map_err(failed)?;
        self.scope.again(program.process.key());
        self.running.push(program);
        Ok(())
    }

    fn of(&mut self, call: u64) -> Option<&mut Program> {
        self.running.iter_mut().find(|program| program.kind == Kind::Called(call))
    }

    /// Says at once if it is more than the program keeps up with.
    pub fn write(&mut self, call: u64, bytes: &[u8], events: &mut Vec<ProcessEvent>) {
        let waiting: usize =
            self.running.iter().filter_map(|program| Some(program.input.as_ref()?.waiting.len())).sum();
        if let Some(program) = self.of(call) {
            program.write(bytes, MAX_BACKLOGS.saturating_sub(waiting), events);
        }
    }

    pub fn end_input(&mut self, call: u64) {
        if let Some(program) = self.of(call)
            && let Some(input) = &mut program.input
        {
            input.ends = true;
            if input.waiting.is_empty() {
                program.input = None;
            }
        }
    }

    /// Leaves the output with the program, which then waits to write more.
    pub fn pause(&mut self, call: u64, paused: bool) {
        let held = self.held;
        if let Some(program) = self.of(call) {
            program.paused = paused;
            program.wait_for_output(held);
        }
    }

    pub fn signal(&mut self, call: u64, signal: i32) {
        if let Some(program) = self.of(call) {
            program.signal(signal);
        }
    }

    /// Asks it to end, and ends it if it doesn't in a few seconds.
    pub fn stop(&mut self, call: u64) {
        let scope = self.scope.clone();
        if let Some(program) = self.of(call) {
            program.stop(&scope);
        }
    }

    /// As [`Processes::stop`] for all that belong to the worker. Nothing more is told of them.
    pub fn stop_all(&mut self) {
        self.ended = true;
        self.root = WorkerRoot::default();
        for program in &mut self.running {
            program.stop(&self.scope);
        }
    }

    /// Reads no output of any as long as the worker has enough to take, which is [`MAX_QUEUED`].
    pub fn hold(&mut self, hold: bool) {
        if self.held == hold {
            return;
        }
        self.held = hold;
        for program in &mut self.running {
            program.wait_for_output(hold);
            if program.finished.is_some() {
                self.scope.again(program.process.key());
            }
        }
    }

    pub fn happened(&mut self, key: Key, what: What, events: &mut Vec<ProcessEvent>) {
        self.left.retain(|left| left.process.key() != key);
        let before = events.len();
        if let Some(at) = self.running.iter().position(|program| program.has(key)) {
            let program = &mut self.running[at];
            program.happened(&self.scope, key, what, self.held, events);
            if program.is_over() {
                let program = self.running.swap_remove(at);
                match (program.kind, program.finished) {
                    (Kind::Called(call), Some(finished)) => {
                        events.push(ProcessEvent::Finished { call, result: Ok(finished) });
                    }
                    (Kind::Tracked(call), _) => events.push(ProcessEvent::TrackedEnded { call }),
                    _ => {}
                }
            }
        }
        if self.ended {
            events.truncate(before);
        }
    }

    /// Whether nothing is left to look after. A detached program is only if it has files of the worker, whose place is to
    /// be removed at its end.
    pub fn is_empty(&self) -> bool {
        self.running.is_empty() && self.left.is_empty()
    }
}

impl Drop for Processes {
    fn drop(&mut self) {
        // Their programs still look for the files there.
        for left in &mut self.left {
            left.place.stay();
        }
    }
}

/// Starts one that has nothing to do with the shell from then on, also not as its child.
fn start_untied(scope: &Scope, options: &SpawnOptions, files: WorkerFiles) -> io::Result<Option<Left>> {
    let mut command = command(options)?;
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if !files.open.is_empty() {
        spawn::hand_over(&mut command, files.open);
    }
    let Some(mut place) = files.place else {
        spawn::detach(&mut command, None);
        command.spawn()?.wait()?;
        return Ok(None);
    };
    let (told, tell) = socketpair(AddressFamily::UNIX, SocketType::STREAM, SocketFlags::CLOEXEC, None)?;
    spawn::detach(&mut command, Some(tell));
    command.spawn()?.wait()?;
    // It was sent before the wait was over. Without this to tell its end, the files stay where it looks for them.
    match received(&told).and_then(|process| scope.watch(process, Interest::READ).ok()) {
        Some(process) => Ok(Some(Left { process, place })),
        None => {
            place.stay();
            Ok(None)
        }
    }
}

fn received(from: &OwnedFd) -> Option<OwnedFd> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut with = RecvAncillaryBuffer::new(&mut space);
    let flags = RecvFlags::CMSG_CLOEXEC | RecvFlags::DONTWAIT;
    recvmsg(from, &mut [IoSliceMut::new(&mut [0])], &mut with, flags).ok()?;
    with.drain().find_map(|message| match message {
        RecvAncillaryMessage::ScmRights(mut files) => files.next(),
        _ => None,
    })
}

impl Program {
    fn start(
        scope: &Scope,
        kind: Kind,
        options: &SpawnOptions,
        streams: Streams,
        files: WorkerFiles,
        held: bool,
    ) -> io::Result<Self> {
        let reads = if held { Interest::NONE } else { Interest::READ };
        let called = matches!(kind, Kind::Called(_));
        let mut command = command(options)?;
        let (mut input, mut outputs) = (None, [None, None]);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if called && streams.input && options.input {
            let (theirs, ours) = pipe_with(PipeFlags::CLOEXEC)?;
            command.stdin(theirs);
            input = Some(Input { file: watch(scope, ours, Interest::END)?, waiting: VecDeque::new(), ends: false });
        }
        if called && streams.output {
            let (ours, theirs) = pipe_with(PipeFlags::CLOEXEC)?;
            command.stdout(theirs);
            outputs[0] = Some(watch(scope, ours, reads)?);
        }
        if called && streams.errors {
            let (ours, theirs) = pipe_with(PipeFlags::CLOEXEC)?;
            command.stderr(theirs);
            outputs[1] = Some(watch(scope, ours, reads)?);
        }
        if !called {
            // What ends the shell from a terminal isn't meant for it.
            command.process_group(0);
        }
        spawn::end_with_us(&mut command);
        if !files.open.is_empty() {
            spawn::hand_over(&mut command, files.open);
        }
        let mut child = command.spawn()?;
        // It is a child of ours and nobody has waited for it, so the number is still its own.
        let process = i32::try_from(child.id()).ok().and_then(Pid::from_raw).ok_or(Errno::SRCH);
        let process = process.and_then(|pid| pidfd_open(pid, PidfdFlags::empty())).map_err(io::Error::from);
        let process = match process.and_then(|process| scope.watch(process, Interest::READ)) {
            Ok(process) => process,
            Err(error) => {
                // Without this to tell its end it would never be looked after.
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        };
        let mut deadline = scope.timer();
        let limit = options.timeout.and_then(|time| Instant::now().checked_add(time));
        deadline.set(limit);
        Ok(Self {
            kind,
            pid: child.id(),
            process,
            outputs,
            // Before its start is told, so that a script's input isn't read for a program that gets none.
            input_state: input.is_none().then_some(InputState::Closed),
            input,
            limit,
            deadline,
            started: false,
            input_held: false,
            input_given: 0,
            paused: false,
            stopping: false,
            timed_out: false,
            finished: None,
            rest: MAX_REST,
            place: files.place,
        })
    }

    fn has(&self, key: Key) -> bool {
        self.process.key() == key
            || self.deadline.key() == key
            || self.outputs.iter().flatten().any(|output| output.key() == key)
            || self.input.as_ref().is_some_and(|input| input.file.key() == key)
    }

    fn is_over(&self) -> bool {
        self.finished.is_some() && self.outputs.iter().all(Option::is_none)
    }

    fn signal(&self, number: i32) {
        if self.finished.is_none() {
            spawn::signal(&*self.process, number);
        }
    }

    fn stop(&mut self, scope: &Scope) {
        if self.stopping {
            return;
        }
        self.stopping = true;
        // What it still writes is read and dropped.
        self.wait_for_output(false);
        if self.finished.is_some() {
            return scope.again(self.process.key());
        }
        self.signal(Signal::TERM.as_raw());
        // One that is stopped gets nothing before this.
        self.signal(Signal::CONT.as_raw());
        let grace = Instant::now() + STOP_GRACE;
        self.deadline.set(Some(self.limit.map_or(grace, |limit| limit.min(grace))));
    }

    /// Whether its output is read now.
    fn reads(&self, held: bool) -> bool {
        self.stopping || (!held && (!self.paused || self.finished.is_some()))
    }

    fn watch_outputs(&mut self, held: bool) -> io::Result<()> {
        // At its end the output is read to the end without waiting for more.
        let reads = self.reads(held) && self.finished.is_none();
        for output in self.outputs.iter_mut().flatten() {
            output.wait_for(if reads { Interest::READ } else { Interest::NONE })?;
        }
        Ok(())
    }

    fn wait_for_output(&mut self, held: bool) {
        // One that can't be waited for is as good as closed.
        if self.watch_outputs(held).is_err() {
            self.outputs = [None, None];
        }
    }

    /// `left` is how much more may wait for all programs of the worker.
    fn write(&mut self, bytes: &[u8], left: usize, events: &mut Vec<ProcessEvent>) {
        let Some(input) = self.input.as_mut().filter(|input| !input.ends) else { return };
        // What the program doesn't read is kept here, in the shell.
        if self.finished.is_none() && bytes.len() > left.min(MAX_BACKLOG.saturating_sub(input.waiting.len())) {
            self.input = None;
            return self.signal(Signal::KILL.as_raw());
        }
        input.waiting.extend(bytes);
        self.input_given += bytes.len();
        self.feed(events);
    }

    /// Gives the program what it takes, and says whether the worker is to wait with more if that changes, and after each
    /// [`INPUT_STEP`].
    fn feed(&mut self, events: &mut Vec<ProcessEvent>) {
        self.write_waiting();
        let Some(waiting) = self.input.as_ref().map(|input| input.waiting.len()) else { return self.tell(events) };
        let held = if self.input_held { waiting > HOLD_BACKLOG / 2 } else { waiting >= HOLD_BACKLOG };
        if held != self.input_held || (!held && self.input_given >= INPUT_STEP) {
            // Its start comes before all else of it.
            self.tell(events);
            (self.input_held, self.input_given) = (held, 0);
            self.input_state = Some(if held { InputState::Held } else { InputState::Wanted });
            self.tell(events);
        }
    }

    fn write_waiting(&mut self) {
        let Some(input) = &mut self.input else { return };
        let mut open = true;
        while open && !input.waiting.is_empty() {
            match retry_on_intr(|| write(&*input.file, input.waiting.as_slices().0)) {
                Ok(count) => drop(input.waiting.drain(..count)),
                Err(Errno::AGAIN) => break,
                Err(_) => open = false,
            }
        }
        let waits = !input.waiting.is_empty();
        if open && !waits && input.ends {
            self.input = None;
        } else if !open || input.file.wait_for(if waits { Interest::WRITE } else { Interest::END }).is_err() {
            // The program doesn't read it any more.
            (self.input, self.input_state) = (None, Some(InputState::Closed));
        } else if !waits {
            input.waiting.shrink_to(CHUNK);
        }
    }

    fn happened(&mut self, scope: &Scope, key: Key, what: What, held: bool, events: &mut Vec<ProcessEvent>) {
        self.tell(events);
        if key == self.deadline.key() {
            self.timed_out |= self.limit.is_some_and(|limit| limit <= Instant::now());
            self.signal(Signal::KILL.as_raw());
        } else if self.input.as_ref().is_some_and(|input| input.file.key() == key) {
            if matches!(what, What::Ready { gone: true, .. }) {
                // Told at once: a script then leaves what comes next to who reads on after the program.
                (self.input, self.input_state) = (None, Some(InputState::Closed));
            }
            self.feed(events);
        } else if let Some(at) = self.outputs.iter().position(|output| output.as_ref().is_some_and(|o| o.key() == key))
        {
            if self.finished.is_none() && self.reads(held) {
                self.read(at, events);
            }
        } else if self.finished.is_none() && matches!(what, What::Ready { .. }) {
            self.end(held);
            scope.again(key);
        } else if self.finished.is_some() && self.reads(held) {
            // One piece a turn, so a program that left much leaves the others theirs.
            for at in 0..self.outputs.len() {
                self.read(at, events);
            }
            if !self.is_over() {
                scope.again(key);
            }
        }
    }

    fn tell(&mut self, events: &mut Vec<ProcessEvent>) {
        let Kind::Called(call) = self.kind else { return };
        if let Some(state) = self.input_state.take() {
            events.push(ProcessEvent::Input { call, state });
        }
        if !std::mem::replace(&mut self.started, true) {
            events.push(ProcessEvent::Started { call, pid: self.pid });
        }
    }

    /// Takes note of its end, of which the system has told.
    fn end(&mut self, held: bool) {
        let Ok(status) = waitid(WaitId::PidFd(self.process.as_fd()), WaitIdOptions::EXITED | WaitIdOptions::NOHANG)
        else {
            // Someone else has waited for it. There is nothing more to know.
            self.finished = Some(Finished { exit_code: -1, crashed: true, timed_out: self.timed_out });
            return self.ended(held);
        };
        let Some(status) = status else { return };
        let signal = status.terminating_signal();
        let exit_code = signal.or_else(|| WaitIdStatus::exit_status(&status)).unwrap_or(-1);
        self.finished = Some(Finished { exit_code, crashed: signal.is_some(), timed_out: self.timed_out });
        self.ended(held);
    }

    fn ended(&mut self, held: bool) {
        let _ = self.process.wait_for(Interest::NONE);
        self.deadline.set(None);
        (self.input, self.place) = (None, None);
        self.wait_for_output(held);
    }

    /// Reads once, so a program that never stops writing leaves the others their turn.
    fn read(&mut self, at: usize, events: &mut Vec<ProcessEvent>) {
        let Some(output) = &self.outputs[at] else { return };
        let mut bytes = vec![0; CHUNK];
        let count = match retry_on_intr(|| read(&**output, &mut bytes[..])) {
            Err(Errno::AGAIN) if self.finished.is_none() => return,
            count => count.unwrap_or(0),
        };
        if self.finished.is_some() {
            self.rest = self.rest.saturating_sub(count);
        }
        if count == 0 || self.rest == 0 {
            self.outputs[at] = None;
        }
        if let Kind::Called(call) = self.kind
            && count > 0
            && !self.stopping
        {
            bytes.truncate(count);
            let stream = if at == 0 { Stream::Output } else { Stream::Errors };
            events.push(ProcessEvent::Output { call, stream, bytes });
        }
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // Only if the shell ends first.
        self.signal(Signal::KILL.as_raw());
    }
}

/// Never waits for what it is the other end of.
fn watch(scope: &Scope, file: OwnedFd, interest: Interest) -> io::Result<Watched<OwnedFd>> {
    rustix::io::ioctl_fionbio(&file, true)?;
    scope.watch(file, interest)
}

fn command(options: &SpawnOptions) -> io::Result<Command> {
    let (name, arguments) = options.command.split_first().ok_or(io::ErrorKind::NotFound)?;
    let mut command = Command::new(find(name).ok_or(io::ErrorKind::NotFound)?);
    command.arg0(name).args(arguments);
    command.current_dir(
        options.working_directory.as_deref().filter(|d| !d.as_os_str().is_empty()).unwrap_or("/".as_ref()),
    );
    if options.clear_environment {
        command.env_clear();
    }
    for (name, value) in &options.environment {
        // With nothing else of it, the shell's own value is what is asked for.
        let own = || std::env::var_os(name).filter(|_| options.clear_environment);
        match value.as_ref().map(OsString::from).or_else(own) {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    Ok(command)
}

/// The shell's program of that name, whatever PATH it is started with.
fn find(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return Some(name.into());
    }
    let runs =
        |path: &PathBuf| path.metadata().is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0);
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into());
    std::env::split_paths(&path).filter(|folder| folder.is_absolute()).map(|folder| folder.join(name)).find(runs)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::host::{FileArgument, FileMode};
    use crate::reactor::{Owner, Reactor};

    const ALL: Streams = Streams { input: true, output: true, errors: true };

    struct Shell {
        reactor: Reactor,
        processes: Processes,
        /// Of each call.
        output: BTreeMap<u64, [String; 2]>,
        finished: BTreeMap<u64, Finished>,
        pids: BTreeMap<u64, u32>,
        inputs: Vec<InputState>,
        tracked_ended: usize,
    }

    impl Shell {
        fn new() -> Self {
            let reactor = Reactor::new().unwrap();
            let processes = Processes::new(reactor.scope(Owner { worker: 1, part: 1 }));
            let (output, finished, pids) = Default::default();
            Self { reactor, processes, output, finished, pids, inputs: Vec::new(), tracked_ended: 0 }
        }

        fn turn(&mut self) {
            let happened = self.reactor.wait().unwrap();
            let mut events = Vec::new();
            self.processes.happened(happened.key, happened.what, &mut events);
            self.note(events);
        }

        fn note(&mut self, events: Vec<ProcessEvent>) {
            for event in events {
                match event {
                    ProcessEvent::Started { call, pid } => drop(self.pids.insert(call, pid)),
                    ProcessEvent::Output { call, stream, bytes } => {
                        let at = usize::from(stream == Stream::Errors);
                        self.output.entry(call).or_default()[at] += str::from_utf8(&bytes).unwrap();
                    }
                    ProcessEvent::Input { state, .. } => self.inputs.push(state),
                    ProcessEvent::Finished { call, result } => drop(self.finished.insert(call, result.unwrap())),
                    ProcessEvent::TrackedEnded { .. } => self.tracked_ended += 1,
                }
            }
        }

        fn until(&mut self, done: impl Fn(&Self) -> bool) {
            let mut limit = self.reactor.scope(Owner { worker: 0, part: 0 }).timer();
            let end = Instant::now() + Duration::from_secs(20);
            limit.set(Some(end));
            while !done(self) {
                self.turn();
                assert!(Instant::now() < end, "it takes too long");
            }
        }

        fn write(&mut self, call: u64, bytes: &[u8]) {
            let mut events = Vec::new();
            self.processes.write(call, bytes, &mut events);
            self.note(events);
        }

        fn shell(&mut self, call: u64, script: &str) {
            self.processes.spawn(call, options(&["sh", "-c", script]), ALL).unwrap();
        }

        fn finish(&mut self, call: u64) -> (String, String, Finished) {
            self.until(|shell| shell.finished.contains_key(&call));
            let [output, errors] = self.output.remove(&call).unwrap_or_default();
            (output, errors, self.finished[&call])
        }

        fn run(&mut self, options: SpawnOptions) -> String {
            self.processes.spawn(0, options, ALL).unwrap();
            self.processes.end_input(0);
            let (output, errors, _) = self.finish(0);
            self.finished.clear();
            output + &errors
        }
    }

    fn options(command: &[&str]) -> SpawnOptions {
        SpawnOptions { command: command.iter().map(|&part| part.to_owned()).collect(), ..SpawnOptions::default() }
    }

    fn is_alive(pid: u32) -> bool {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        stat.rsplit_once(')').is_some_and(|(_, rest)| !rest.starts_with(" Z"))
    }

    fn wait_for(path: &std::path::Path) {
        let end = Instant::now() + Duration::from_secs(20);
        while !path.exists() {
            assert!(Instant::now() < end, "{} never came", path.display());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_program_answers_with_its_output_and_exit_code() {
        let mut shell = Shell::new();
        shell.shell(1, "cat; echo err >&2; exit 3");
        shell.write(1, b"typed in ");
        shell.write(1, b"the sandbox");
        shell.processes.end_input(1);
        let finished = Finished { exit_code: 3, crashed: false, timed_out: false };
        assert_eq!(shell.finish(1), ("typed in the sandbox".into(), "err\n".into(), finished));
        assert!(shell.pids[&1] > 1);

        // Not in the folder that the shell was started in.
        assert_eq!(shell.run(options(&["pwd"])), "/\n");
        let environment = BTreeMap::from([("OWN".to_owned(), Some("yes".to_owned())), ("PATH".to_owned(), None)]);
        let mut given = SpawnOptions { environment, clear_environment: true, ..options(&["env"]) };
        let path = std::env::var("PATH").unwrap();
        let mut lines: Vec<_> = shell.run(given.clone()).lines().map(str::to_owned).collect();
        lines.sort();
        assert_eq!(lines, ["OWN=yes".to_owned(), format!("PATH={path}")]);
        given.clear_environment = false;
        let lines = shell.run(given);
        assert!(
            lines.contains("OWN=yes")
                && !lines.lines().any(|line| line.starts_with("PATH="))
                && lines.contains("HOME="),
            "{lines}"
        );

        shell.inputs.clear();
        shell.processes.spawn(2, SpawnOptions { input: false, ..options(&["cat"]) }, ALL).unwrap();
        shell.write(2, b"nobody reads this");
        assert_eq!(shell.finish(2).0, "");
        assert_eq!(shell.inputs, [InputState::Closed]);
        assert!(shell.processes.spawn(3, options(&["no-such-program"]), ALL).is_err());
        assert!(shell.processes.is_empty());
    }

    #[test]
    fn a_worker_that_takes_nothing_makes_the_program_wait() {
        let mut shell = Shell::new();
        shell.shell(1, "sleep 0.1; head -c 3000000 /dev/zero | tr '\\0' x; echo done >&2");
        shell.until(|shell| shell.pids.contains_key(&1));
        shell.processes.hold(true);
        let mut wait = shell.reactor.scope(Owner { worker: 1, part: 1 }).timer();
        wait.set(Some(Instant::now() + Duration::from_millis(400)));
        shell.turn();
        assert!(shell.output.is_empty() && shell.finished.is_empty());
        shell.processes.hold(false);
        shell.processes.pause(1, true);
        shell.processes.pause(1, false);
        let (output, errors, _) = shell.finish(1);
        assert_eq!((output.len(), &*errors), (3_000_000, "done\n"));
    }

    #[test]
    fn a_program_that_does_not_read_its_input_is_stopped() {
        let mut shell = Shell::new();
        shell.shell(1, "exec sleep 30");
        let piece = vec![b'x'; 1 << 20];
        shell.write(1, &piece);
        shell.write(1, &piece);
        assert_eq!((shell.inputs.last(), shell.pids.len()), (Some(&InputState::Held), 1));
        for _ in 0..8 {
            shell.write(1, &piece);
        }
        assert!(shell.finish(1).2.crashed);

        shell.inputs.clear();
        shell.shell(2, "sleep 0.2; wc -c");
        shell.write(2, &piece);
        shell.write(2, &piece);
        shell.until(|shell| shell.inputs.ends_with(&[InputState::Held, InputState::Wanted]));
        shell.processes.end_input(2);
        assert_eq!(shell.finish(2).0.trim(), (2 << 20).to_string());

        // Also if it takes the last of it just when the worker sends more.
        shell.inputs.clear();
        shell.shell(3, "exec cat > /dev/null");
        shell.processes.signal(3, libc::SIGSTOP);
        shell.write(3, &piece);
        shell.write(3, &piece);
        assert_eq!(shell.inputs.last(), Some(&InputState::Held));
        shell.processes.signal(3, libc::SIGCONT);
        let end = Instant::now() + Duration::from_secs(20);
        while !shell.inputs.ends_with(&[InputState::Held, InputState::Wanted]) {
            shell.write(3, b"");
            assert!(Instant::now() < end, "the worker waits for ever");
            std::thread::sleep(Duration::from_millis(1));
        }
        shell.processes.stop(3);
        shell.finish(3);

        // A worker that waits after each step hears that it can go on.
        shell.inputs.clear();
        shell.shell(4, "exec cat > /dev/null");
        for steps in 1..4 {
            (0..4).for_each(|_| shell.write(4, &piece[..INPUT_STEP / 4]));
            shell.until(|shell| shell.inputs == vec![InputState::Wanted; steps]);
        }
        shell.processes.stop(4);
        shell.finish(4);

        // One that reads no more and goes on is given no more.
        shell.inputs.clear();
        shell.shell(5, "exec <&-; echo closed; exec sleep 30");
        shell.until(|shell| !shell.inputs.is_empty());
        assert_eq!(shell.inputs, [InputState::Closed]);
        shell.write(5, b"late");
    }

    #[test]
    fn programs_that_do_not_read_their_input_share_a_limit() {
        let mut shell = Shell::new();
        let piece = vec![b'x'; 1 << 20];
        for call in 0..10 {
            shell.shell(call, "exec sleep 30");
            (0..4).for_each(|_| shell.write(call, &piece));
        }
        assert!(shell.finish(9).2.crashed);
        assert!(!shell.finished.contains_key(&0));
    }

    #[test]
    fn a_program_gets_time_to_finish_and_no_more() {
        let mut shell = Shell::new();
        shell.shell(1, "trap 'sleep 0.3; echo saved > /dev/null; exit 4' TERM; echo up; while :; do sleep 0.05; done");
        shell.shell(2, "trap '' TERM; echo up; while :; do sleep 0.05; done");
        shell.until(|shell| shell.output.len() == 2);
        // Also one that is stopped.
        shell.processes.signal(1, libc::SIGSTOP);
        let began = Instant::now();
        shell.processes.stop(1);
        shell.processes.stop(2);
        assert_eq!(shell.finish(1).2.exit_code, 4);
        assert!(began.elapsed() < STOP_GRACE);
        let finished = shell.finish(2).2;
        assert_eq!((finished.exit_code, finished.crashed, finished.timed_out), (9, true, false));
        assert!(began.elapsed() >= STOP_GRACE);

        let limited = SpawnOptions { timeout: Some(Duration::from_millis(100)), ..options(&["sleep", "30"]) };
        shell.processes.spawn(3, limited, ALL).unwrap();
        assert!(shell.finish(3).2.timed_out);

        // To stop it gives it no more time than it had.
        let command = options(&["sh", "-c", "trap '' TERM; echo up; while :; do sleep 0.05; done"]);
        let limited = SpawnOptions { timeout: Some(Duration::from_millis(500)), ..command };
        shell.output.clear();
        shell.processes.spawn(4, limited, ALL).unwrap();
        shell.until(|shell| shell.output.contains_key(&4));
        let began = Instant::now();
        shell.processes.stop(4);
        assert!(shell.finish(4).2.timed_out && began.elapsed() < STOP_GRACE);
    }

    #[test]
    fn a_program_ends_with_the_shell_however_that_ends() {
        let started = std::thread::spawn(|| {
            // Nothing is dropped when a process ends.
            let mut shell = std::mem::ManuallyDrop::new(Shell::new());
            shell.shell(1, "exec sleep 60");
            shell.until(|shell| shell.pids.contains_key(&1));
            shell.pids[&1]
        });
        let pid = started.join().unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while is_alive(pid) {
            assert!(Instant::now() < end, "it still runs");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn signals_reach_the_program() {
        let mut shell = Shell::new();
        shell.shell(1, "trap 'echo a; exit 5' RTMIN; echo up; while :; do sleep 0.05; done");
        shell.until(|shell| !shell.output.is_empty());
        for none in [0, -1, 32, 33, libc::SIGRTMAX() + 1, i32::MAX] {
            shell.processes.signal(1, none);
        }
        shell.processes.signal(1, libc::SIGRTMIN());
        let (output, _, finished) = shell.finish(1);
        assert_eq!((&*output, finished.exit_code), ("up\na\n", 5));
    }

    #[test]
    fn a_program_has_no_files_of_the_shell_and_the_shell_keeps_its_children() {
        let mut shell = Shell::new();
        let mut other = Command::new("sh").args(["-c", "exit 6"]).spawn().unwrap();
        shell.shell(1, "exec sleep 30");
        let list = ["-c", "for f in /proc/$$/fd/*; do [ -L $f ] && echo ${f##*/}; done; :"];
        // Whoever runs the tests may have left some open for all.
        let plain = Command::new("sh").args(list).output().unwrap();
        assert_eq!(shell.run(options(&["sh", list[0], list[1]])).as_bytes(), plain.stdout);
        assert_eq!(other.wait().unwrap().code(), Some(6));
        shell.processes.stop(1);
        shell.finish(1);
    }

    #[test]
    fn detached_programs_outlive_the_worker_and_tracked_ones_do_not() {
        let mut shell = Shell::new();
        let folder = std::env::temp_dir().join(format!("dux-sandbox-detached-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let done = folder.join("done");
        let script = format!("sleep 0.5; cut -d ' ' -f 4 /proc/$$/stat > {0}.new; mv {0}.new {0}", done.display());
        // The time is for those the shell keeps.
        let timeout = Some(Duration::from_millis(50));
        let detached = SpawnOptions { detached: true, timeout, ..options(&["sh", "-c", &script]) };
        shell.processes.spawn(1, detached.clone(), ALL).unwrap();
        assert!(shell.processes.is_empty());
        let missing = SpawnOptions { detached: true, ..options(&["/no/such/program"]) };
        assert!(shell.processes.spawn(1, missing, ALL).is_err());
        let tracked = |time| SpawnOptions { detached: true, tracked: true, ..options(&["sleep", time]) };
        shell.processes.spawn(100, tracked("0"), ALL).unwrap();
        shell.until(|shell| shell.tracked_ended == 1);
        for call in 0..MAX_PROCESSES as u64 {
            shell.processes.spawn(call, tracked("30"), ALL).unwrap();
        }
        assert!(shell.processes.spawn(200, options(&["true"]), ALL).unwrap_err().contains("too many"));
        let pids: Vec<_> = shell.processes.running.iter().map(|program| program.pid).collect();
        shell.processes.stop_all();
        shell.until(|shell| shell.processes.is_empty());
        assert!(!pids.iter().any(|pid| is_alive(*pid)));
        assert!(shell.processes.spawn(1, detached, ALL).is_err());
        assert!(shell.finished.is_empty() && shell.tracked_ended == 1);
        drop(shell);
        wait_for(&done);
        // Whoever takes note of its end, it isn't the shell.
        let parent = std::fs::read_to_string(&done).unwrap();
        assert_ne!(parent.trim(), std::process::id().to_string());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_program_works_on_the_files_of_the_sandbox() {
        let mut shell = Shell::new();
        // Names that nothing else on this machine has.
        let [file, made] = ["file", "made"].map(|name| format!("/tmp/dux-sandbox-{name}-{}", std::process::id()));
        let script = format!("echo plugin > {file}; echo up; exec sleep 30");
        let sandbox = [
            "--ro-bind",
            "/usr",
            "/usr",
            "--symlink",
            "usr/bin",
            "/bin",
            "--symlink",
            "usr/lib",
            "/lib",
            "--ro-bind-try",
            "/lib64",
            "/lib64",
            "--proc",
            "/proc",
            "--dev",
            "/dev",
            "--tmpfs",
            "/tmp",
        ];
        let command =
            [&["bwrap", "--unshare-user", "--unshare-pid", "--die-with-parent"], &sandbox[..], &["sh", "-c", &script]]
                .concat();
        if shell.processes.spawn(1, options(&command), ALL).is_err() {
            return eprintln!("left out: there is no bwrap");
        }
        let is_up = |shell: &Shell| shell.output.get(&1).is_some_and(|[output, _]| !output.is_empty());
        shell.until(|shell| is_up(shell) || shell.finished.contains_key(&1));
        if shell.finished.contains_key(&1) {
            return eprintln!("left out: {}", shell.output[&1][1]);
        }
        shell.processes.set_worker(shell.pids[&1]);
        let given = |command: &[&str], mode| {
            let file = FileArgument { argument: command.len() - 1, from: 0, mode };
            SpawnOptions { files: vec![file], ..options(command) }
        };
        let text = "case $1 in *.txt) exit;; esac; $(command -v head) \"$1\"";
        assert_eq!(shell.run(given(&["sh", "-c", text, "sh", &file], FileMode::Read)), "plugin\n");
        shell.run(given(&["sh", "-c", "echo made > \"$1\"", "sh", &made], FileMode::Path));
        assert_eq!(shell.run(given(&["cat", &made], FileMode::Read)), "made\n");
        assert!(!PathBuf::from(&made).exists());

        // A detached one has them for as long as it runs, and no longer.
        let text = format!("sleep 0.3; echo \"$1\" > {made}.path; cat \"$1\" > {made}.detached");
        let detached = SpawnOptions { detached: true, ..given(&["sh", "-c", &text, "sh", &file], FileMode::Read) };
        shell.processes.spawn(2, detached, ALL).unwrap();
        shell.until(|shell| shell.processes.left.is_empty());
        let [path, text] = ["path", "detached"].map(|name| {
            let path = format!("{made}.{name}");
            let text = std::fs::read_to_string(&path).unwrap();
            std::fs::remove_file(path).unwrap();
            text
        });
        assert!(text == "plugin\n" && path.contains("/dux-files-"), "{text} {path}");
        assert!(!PathBuf::from(path.trim()).ancestors().nth(2).unwrap().exists());
        let waits = ["sh", "-c", "sleep 1", "sh", &*file];
        let detached = SpawnOptions { detached: true, ..given(&waits, FileMode::Read) };
        let refused =
            (0..=MAX_PROCESSES as u64).find_map(|at| shell.processes.spawn(at + 2, detached.clone(), ALL).err());
        assert!(refused.unwrap().contains("too many"));
        shell.until(|shell| shell.processes.left.is_empty());
        let refused = shell.processes.spawn(2, given(&["cat", "/proc/1/environ"], FileMode::Read), ALL);
        assert!(refused.unwrap_err().contains("not a regular file"));
        shell.processes.stop(1);
        shell.finish(1);
    }
}
