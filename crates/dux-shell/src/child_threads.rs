//! `child.rs` for systems without `poll`: a thread for each of its pipes and one for its end.

use std::cell::RefCell;
use std::io::{Read, Write};
use std::process::{Command, ExitStatus};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use dux_services::service::lock;

/// Once this much waits for the reader, the program waits as well.
const MOST_UNREAD: usize = 1 << 20;
/// For what is still in the pipes when the program has ended.
const LAST_OUTPUT: Duration = Duration::from_millis(100);

pub enum Event {
    Started,
    Failed,
    /// There is something to [`Child::take`]. Not said again before that.
    Output,
    Ended(Option<ExitStatus>),
}

/// Pipes aren't inherited here by those that aren't meant to have them.
pub(crate) fn alone<T>(make: impl FnOnce() -> T) -> T {
    make()
}

pub struct Child {
    shared: Arc<Shared>,
    id: i32,
    /// Dropping it ends the input once all of it is written.
    input: RefCell<Option<Sender<Vec<u8>>>>,
}

#[derive(Default)]
struct Shared {
    child: Mutex<Option<std::process::Child>>,
    output: Mutex<Output>,
    has_room: Condvar,
    pipe_ended: Condvar,
}

#[derive(Default)]
struct Output {
    unread: [Vec<u8>; 2],
    /// `Output` was said and nothing taken since.
    said: bool,
    open_pipes: usize,
    has_ended: bool,
    is_closed: bool,
}

impl Output {
    fn is_full(&self, i: usize) -> bool {
        // What it wrote before its end is there already, and a pipe holds no more than this.
        let most = if self.has_ended { 2 * MOST_UNREAD } else { MOST_UNREAD };
        !self.is_closed && self.unread[i].len() >= most
    }
}

/// What blocks until the program has ended, and leaves its status to be asked for.
#[cfg(windows)]
fn end_of(child: &std::process::Child) -> std::io::Result<impl FnOnce() + Send + use<>> {
    use dux_services::windows::{Event, wait};
    use std::os::windows::io::AsHandle;
    let end = Event::end_of(child.as_handle())?;
    Ok(move || _ = wait(&[&end]))
}
#[cfg(unix)]
fn end_of(child: &std::process::Child) -> std::io::Result<impl FnOnce() + Send + use<>> {
    use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
    let id = WaitId::Pid(Pid::from_child(child));
    Ok(move || _ = rustix::io::retry_on_intr(|| waitid(id.clone(), WaitIdOptions::EXITED | WaitIdOptions::NOWAIT)))
}

impl Shared {
    fn read(&self, i: usize, mut pipe: impl Read, tell: &impl Fn(Event)) {
        let mut buffer = vec![0; 64 << 10];
        while let Ok(n @ 1..) = pipe.read(&mut buffer) {
            let output = lock(&self.output);
            let mut output = self.has_room.wait_while(output, |o| o.is_full(i)).unwrap_or_else(PoisonError::into_inner);
            if output.is_closed {
                return;
            }
            output.unread[i].extend_from_slice(&buffer[..n]);
            let is_new = !std::mem::replace(&mut output.said, true);
            drop(output);
            if is_new {
                tell(Event::Output);
            }
        }
        lock(&self.output).open_pipes -= 1;
        self.pipe_ended.notify_all();
    }

    /// One that it started may hold its pipes open and go on writing.
    fn close_output(&self) {
        let mut output = lock(&self.output);
        output.has_ended = true;
        self.has_room.notify_all();
        let (mut output, _) = self
            .pipe_ended
            .wait_timeout_while(output, LAST_OUTPUT, |o| o.open_pipes > 0)
            .unwrap_or_else(PoisonError::into_inner);
        output.is_closed = true;
        self.has_room.notify_all();
    }
}

impl Child {
    pub fn start(mut cmd: Command, tell: impl Fn(Event) + Send + Sync + 'static) -> std::io::Result<Self> {
        let (shared, tell) = (Arc::<Shared>::default(), Arc::new(tell));
        let Ok(mut child) = cmd.spawn() else {
            tell(Event::Failed);
            return Ok(Self { shared, id: 0, input: RefCell::default() });
        };
        tell(Event::Started);
        let id = child.id() as i32;
        let stdin = child.stdin.take();
        let out = child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>);
        let err = child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>);
        let wait_for_end = end_of(&child);
        *lock(&shared.child) = Some(child);
        // From here on an error ends the program too.
        let started = Self { shared: shared.clone(), id, input: RefCell::default() };
        let wait_for_end = wait_for_end?;
        if let Some(mut stdin) = stdin {
            let (input, written) = channel::<Vec<u8>>();
            thread::Builder::new()
                .name("child's input".into())
                .spawn(move || written.iter().try_for_each(|data| stdin.write_all(&data)))?;
            started.input.replace(Some(input));
        }
        let pipes: Vec<_> = [out, err].into_iter().enumerate().filter_map(|(i, pipe)| Some((i, pipe?))).collect();
        lock(&shared.output).open_pipes = pipes.len();
        for (i, pipe) in pipes {
            let (shared, tell) = (shared.clone(), tell.clone());
            thread::Builder::new().name("child's output".into()).spawn(move || shared.read(i, pipe, &*tell))?;
        }
        let waiter = if cfg!(target_os = "linux") { format!("wait {id}") } else { "child's end".into() };
        thread::Builder::new().name(waiter).spawn(move || {
            wait_for_end();
            let status = lock(&shared.child).as_mut().and_then(|c| c.try_wait().ok().flatten());
            shared.close_output();
            tell(Event::Ended(status));
        })?;
        Ok(started)
    }

    pub fn id(&self) -> i32 {
        self.id
    }

    pub fn signal(&self, _: i32) {
        if let Some(child) = &mut *lock(&self.shared.child) {
            _ = child.kill();
        }
    }

    pub fn write(&self, data: &[u8]) {
        if let Some(input) = &*self.input.borrow() {
            _ = input.send(data.to_vec());
        }
    }

    /// Ends the input after what was written so far.
    pub fn end_input(&self) {
        self.input.take();
    }

    pub fn take(&self) -> [Vec<u8>; 2] {
        let mut output = lock(&self.shared.output);
        output.said = false;
        self.shared.has_room.notify_all();
        std::mem::take(&mut output.unread)
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        self.signal(9);
    }
}

#[cfg(test)]
mod tests {
    use std::process::Stdio;

    use super::*;

    fn run(line: &str, pipe: fn() -> Stdio) -> (Child, std::sync::mpsc::Receiver<Event>) {
        let (shell, flag) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
        let mut cmd = Command::new(shell);
        cmd.args([flag, line]).stdin(Stdio::null()).stdout(pipe()).stderr(pipe());
        let (tx, rx) = channel();
        (Child::start(cmd, move |e| _ = tx.send(e)).unwrap(), rx)
    }

    #[test]
    fn a_child_ends_with_its_code_after_its_output() {
        for (pipe, is_read) in [(Stdio::piped as fn() -> _, true), (Stdio::null, false)] {
            let (child, events) = run("echo done&& exit 3", pipe);
            let events: Vec<_> = events.iter().collect();
            assert!(matches!(events.first(), Some(Event::Started)));
            assert!(matches!(events.last(), Some(Event::Ended(Some(s))) if s.code() == Some(3)));
            assert_eq!(child.take()[0].starts_with(b"done"), is_read);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_child_that_lives_on_is_left_alone() {
        for pipe in [Stdio::piped, Stdio::null] {
            let (child, events) = run("exec sleep 60", pipe);
            let waiter = format!("wait {}", child.id());
            let wakes = || {
                let task = std::fs::read_dir("/proc/self/task")
                    .unwrap()
                    .flatten()
                    .find(|t| std::fs::read_to_string(t.path().join("comm")).is_ok_and(|n| n.trim() == waiter))?;
                let status = std::fs::read_to_string(task.path().join("status")).unwrap();
                let wakes = status.lines().find_map(|l| l.strip_prefix("voluntary_ctxt_switches:"));
                wakes.unwrap().trim().parse::<u32>().ok()
            };
            let start = std::time::Instant::now();
            while wakes().is_none() {
                assert!(start.elapsed() < Duration::from_secs(10), "no child waiter");
                thread::sleep(Duration::from_millis(5));
            }
            // A thread that starts waits for locks of the process, more often the more other tests start some too.
            thread::sleep(Duration::from_millis(200));
            let at_first = wakes().unwrap();
            thread::sleep(Duration::from_secs(1));
            let wakes = wakes().unwrap() - at_first;
            assert!(wakes < 5, "{wakes} times in a second");
            drop(child);
            assert!(matches!(events.iter().last(), Some(Event::Ended(_))));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_child_that_does_not_read_holds_nobody_up() {
        let mut cmd = Command::new("sleep");
        cmd.arg("3").stdin(Stdio::piped());
        let child = Child::start(cmd, |_| {}).unwrap();
        let start = std::time::Instant::now();
        child.write(&[0; 1 << 20]);
        child.end_input();
        assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    }

    #[cfg(unix)]
    #[test]
    fn input_ends_after_all_that_was_written() {
        let mut cmd = Command::new("wc");
        cmd.arg("-c").stdin(Stdio::piped()).stdout(Stdio::piped());
        let (tx, events) = channel();
        let child = Child::start(cmd, move |e| _ = tx.send(e)).unwrap();
        child.write(&[0; 1 << 20]);
        child.write(b"end");
        child.end_input();
        assert!(matches!(events.iter().last(), Some(Event::Ended(Some(s))) if s.success()));
        assert_eq!(String::from_utf8_lossy(&child.take()[0]).trim(), "1048579");
    }

    #[cfg(unix)]
    #[test]
    fn a_child_ends_while_one_it_started_holds_its_output() {
        let (child, events) = run("sleep 5 & echo done; exit 4", Stdio::piped);
        let start = std::time::Instant::now();
        let status = events.iter().find_map(|e| if let Event::Ended(status) = e { status } else { None });
        assert_eq!(status.and_then(|s| s.code()), Some(4));
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        assert_eq!(child.take()[0], b"done\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_child_ahead_of_its_reader_waits() {
        let (child, events) = run("yes | head -c 9000000; echo done >&2", Stdio::piped);
        let next = || events.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(matches!(next(), Event::Started));
        assert!(matches!(next(), Event::Output));
        thread::sleep(Duration::from_millis(300));
        assert!(events.try_recv().is_err(), "told once until it is taken");
        let mut read = [0; 2];
        let mut take = || {
            let taken = child.take();
            assert!(taken.iter().all(|t| t.len() <= 3 << 20), "{} at once", taken[0].len());
            read = [read[0] + taken[0].len(), read[1] + taken[1].len()];
        };
        take();
        while !matches!(next(), Event::Ended(Some(s)) if s.success()) {
            take();
        }
        take();
        assert_eq!(read, [9_000_000, 5]);
    }
}
