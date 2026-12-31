//! A program that runs: one thread that waits for its output, its end and what it is to be told, all at once.

use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::process::{ChildStdin, Command, ExitStatus};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;

use dux_services::service::lock;
use rustix::event::{PollFd, PollFlags, poll};
use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process, waitid};

/// Once this much waits for the reader, the program waits as well.
const MOST_UNREAD: usize = 1 << 20;

pub enum Event {
    Started,
    Failed,
    /// There is something to [`Child::take`]. Not said again before that.
    Output,
    Ended(Option<ExitStatus>),
}

pub struct Child(Arc<Shared>);

struct Shared {
    phase: Mutex<Phase>,
    decided: Condvar,
    id: AtomicI32,
    io: Mutex<Io>,
    /// Gets the thread to look at `io`.
    wake: UnixStream,
}

enum Phase {
    /// With the signals it gets as soon as it runs.
    Starting(Vec<i32>),
    Up(Pid),
    /// Its number may be another program's by now.
    Gone,
}

#[derive(Default)]
struct Io {
    unread: [Vec<u8>; 2],
    /// `Output` was said and nothing taken since.
    said: bool,
    input: Vec<u8>,
    input_ends: bool,
}

/// Makes pipes and programs one at a time where a pipe is open to every program until it is marked: one that starts
/// in between would hold it open, and its other end never hear the end.
pub(crate) fn alone<T>(make: impl FnOnce() -> T) -> T {
    #[cfg(target_vendor = "apple")]
    static TURN: Mutex<()> = Mutex::new(());
    #[cfg(target_vendor = "apple")]
    let _turn = lock(&TURN);
    make()
}

impl Child {
    /// `tell` is called from another thread. The output that the command pipes is read.
    pub fn start(cmd: Command, tell: impl Fn(Event) + Send + 'static) -> std::io::Result<Self> {
        let (wake, woken) = alone(UnixStream::pair)?;
        wake.set_nonblocking(true)?;
        woken.set_nonblocking(true)?;
        let shared = Arc::new(Shared {
            phase: Mutex::new(Phase::Starting(Vec::new())),
            decided: Condvar::new(),
            id: AtomicI32::new(0),
            io: Mutex::default(),
            wake,
        });
        let to = shared.clone();
        thread::Builder::new()
            .name("process".into())
            .stack_size(256 << 10)
            .spawn(move || run(cmd, &to, woken, tell))?;
        Ok(Self(shared))
    }

    /// Its number, also after its end. 0 for one that couldn't start.
    pub fn id(&self) -> i32 {
        let mut phase = lock(&self.0.phase);
        while matches!(*phase, Phase::Starting(_)) {
            phase = self.0.decided.wait(phase).unwrap_or_else(PoisonError::into_inner);
        }
        self.0.id.load(Relaxed)
    }

    pub fn signal(&self, number: i32) {
        match &mut *lock(&self.0.phase) {
            Phase::Starting(signals) => signals.push(number),
            Phase::Up(pid) => send(*pid, number),
            Phase::Gone => {}
        }
    }

    pub fn write(&self, data: &[u8]) {
        let mut io = lock(&self.0.io);
        if !io.input_ends {
            io.input.extend_from_slice(data);
            drop(io);
            self.wake();
        }
    }

    /// Ends the input after what was written so far.
    pub fn end_input(&self) {
        lock(&self.0.io).input_ends = true;
        self.wake();
    }

    pub fn take(&self) -> [Vec<u8>; 2] {
        let mut io = lock(&self.0.io);
        io.said = false;
        let taken = std::mem::take(&mut io.unread);
        drop(io);
        if taken.iter().any(|t| t.len() >= MOST_UNREAD) {
            self.wake();
        }
        taken
    }

    fn wake(&self) {
        // When it is full, the thread has yet to look anyway.
        while matches!((&self.0.wake).write(&[1]), Err(e) if e.kind() == ErrorKind::Interrupted) {}
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.signal(Signal::KILL.as_raw());
    }
}

fn send(pid: Pid, number: i32) {
    if let Some(signal) = Signal::from_named_raw(number) {
        // It can have ended already.
        _ = kill_process(pid, signal);
    }
}

fn run(mut cmd: Command, shared: &Shared, woken: UnixStream, tell: impl Fn(Event)) {
    let spawned = alone(|| cmd.spawn());
    let mut phase = lock(&shared.phase);
    let mut child = match spawned {
        Ok(child) => child,
        Err(_) => {
            *phase = Phase::Gone;
            drop(phase);
            shared.decided.notify_all();
            return tell(Event::Failed);
        }
    };
    if let Some(pid) = Pid::from_raw(child.id() as i32) {
        if let Phase::Starting(signals) = std::mem::replace(&mut *phase, Phase::Up(pid)) {
            signals.into_iter().for_each(|n| send(pid, n));
        }
        shared.id.store(pid.as_raw_nonzero().get(), Relaxed);
        drop(phase);
        shared.decided.notify_all();
        tell(Event::Started);
        let pipes = [child.stdout.take().map(OwnedFd::from), child.stderr.take().map(OwnedFd::from)];
        // An error leaves only its end to wait for.
        _ = attend(shared, woken, pid, pipes, child.stdin.take(), &tell);
        // Its output may be read for a while yet, and nobody takes what is written to it by then.
        let mut io = lock(&shared.io);
        (io.input, io.input_ends) = (Vec::new(), true);
        drop(io);
        // Reaped with the lock held: nobody signals the number once it is free.
        _ = waitid(WaitId::Pid(pid), WaitIdOptions::EXITED | WaitIdOptions::NOWAIT);
        phase = lock(&shared.phase);
    }
    let status = child.wait().ok();
    *phase = Phase::Gone;
    drop(phase);
    tell(Event::Ended(status));
}

/// Becomes readable at the end of the program.
fn end_of(pid: Pid) -> std::io::Result<OwnedFd> {
    #[cfg(target_os = "linux")]
    if let Ok(fd) = rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()) {
        return Ok(fd);
    }
    let (end, told) = alone(UnixStream::pair)?;
    thread::Builder::new().name("process end".into()).stack_size(64 << 10).spawn(move || {
        _ = waitid(WaitId::Pid(pid), WaitIdOptions::EXITED | WaitIdOptions::NOWAIT);
        drop(told);
    })?;
    Ok(end.into())
}

/// Until the program ends. Its output is what it wrote until then: one that it started may go on writing.
fn attend(
    shared: &Shared,
    mut woken: UnixStream,
    pid: Pid,
    mut pipes: [Option<OwnedFd>; 2],
    mut stdin: Option<ChildStdin>,
    tell: &impl Fn(Event),
) -> std::io::Result<()> {
    let end = end_of(pid)?;
    for pipe in pipes.iter().flatten() {
        rustix::io::ioctl_fionbio(pipe, true)?;
    }
    if let Some(stdin) = &stdin {
        rustix::io::ioctl_fionbio(stdin, true)?;
    }
    let mut buffer = vec![0; 64 << 10];
    loop {
        let (full, has_input) = {
            let mut io = lock(&shared.io);
            if io.input.is_empty() && io.input_ends {
                stdin = None;
            }
            if stdin.is_none() {
                io.input = Vec::new();
            }
            ([0, 1].map(|i| io.unread[i].len() >= MOST_UNREAD), !io.input.is_empty())
        };
        let mut fds = vec![PollFd::new(&end, PollFlags::IN), PollFd::new(&woken, PollFlags::IN)];
        let read: Vec<usize> = (0..2).filter(|&i| pipes[i].is_some() && !full[i]).collect();
        fds.extend(
            read.iter().filter_map(|&i| Some(PollFd::from_borrowed_fd(pipes[i].as_ref()?.as_fd(), PollFlags::IN))),
        );
        fds.extend(stdin.as_ref().filter(|_| has_input).map(|s| PollFd::new(s, PollFlags::OUT)));
        match poll(&mut fds, None) {
            Err(rustix::io::Errno::INTR) => continue,
            other => other?,
        };
        let ready: Vec<bool> = fds.iter().map(|f| !f.revents().is_empty()).collect();
        if ready[1] {
            _ = woken.read(&mut [0; 256]);
        }
        // What it wrote before its end is there already, and a pipe holds no more than this.
        let most = if ready[0] { 2 * MOST_UNREAD } else { MOST_UNREAD };
        for (i, pipe) in pipes.iter_mut().enumerate() {
            let is_ready = ready[0] || read.iter().position(|&r| r == i).is_some_and(|at| ready[2 + at]);
            if is_ready && pipe.is_some() {
                receive(shared, pipe, i, most, &mut buffer, tell);
            }
        }
        if ready[0] {
            return Ok(());
        }
        if has_input && ready[2 + read.len()..].iter().any(|r| *r) {
            let mut io = lock(&shared.io);
            match stdin.as_mut().map(|s| s.write(&io.input)) {
                Some(Ok(n)) => _ = io.input.drain(..n),
                Some(Err(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
                _ => stdin = None,
            }
        }
    }
}

/// Reads what is there, until `most` waits for the reader.
fn receive(
    shared: &Shared,
    from: &mut Option<OwnedFd>,
    i: usize,
    most: usize,
    buffer: &mut [u8],
    tell: &impl Fn(Event),
) {
    while let Some(pipe) = from {
        match rustix::io::read(pipe, &mut *buffer) {
            Ok(0) => *from = None,
            Ok(n) => {
                let mut io = lock(&shared.io);
                io.unread[i].extend_from_slice(&buffer[..n]);
                let (is_full, is_new) = (io.unread[i].len() >= most, !std::mem::replace(&mut io.said, true));
                drop(io);
                if is_new {
                    tell(Event::Output);
                }
                if is_full {
                    return;
                }
            }
            Err(rustix::io::Errno::INTR) => {}
            Err(rustix::io::Errno::AGAIN) => return,
            Err(_) => *from = None,
        }
    }
}

/// The pipes of one are not left open in another that starts at the same time.
#[test]
fn many_started_at_once_hear_their_input_end() {
    let (to, ends) = std::sync::mpsc::channel();
    let start = |name: &str, arg: &str| {
        let mut cmd = Command::new(name);
        cmd.arg(arg).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
        let (to, waited) = (to.clone(), name == "wc");
        let child = Child::start(cmd, move |e| {
            if waited && matches!(e, Event::Ended(_)) {
                _ = to.send(());
            }
        });
        child.unwrap()
    };
    let mut all = Vec::new();
    for _ in 0..40 {
        all.push(start("sleep", "60"));
        let count = start("wc", "-c");
        count.write(b"some");
        count.end_input();
        all.push(count);
    }
    for i in 0..40 {
        assert!(ends.recv_timeout(std::time::Duration::from_secs(5)).is_ok(), "{i} of 40 ended");
    }
}
