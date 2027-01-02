//! One thread that waits for everything the services wait for, so that a config that idles has one that sleeps.
//!
//! What waits is a [`Source`]. It is made and stays on the thread, and must never block there: work that takes long
//! goes to a thread that ends with it.

mod watch;

use std::io;
#[cfg(unix)]
use std::os::fd::BorrowedFd;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use watch::Watches;
#[cfg(target_os = "linux")]
pub use watch::use_watcher;
pub use watch::{Interest, Watch};

/// Ends the thread once all clones and everything that waits are gone.
#[derive(Clone, Default)]
pub struct Io(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// Nothing until it is needed.
    thread: Mutex<Option<Handle>>,
    watches: OnceLock<Arc<Watches>>,
    next: AtomicU64,
}

#[derive(Clone)]
struct Handle {
    jobs: Sender<Job>,
    wake: Arc<Wake>,
}

enum Job {
    Add(u64, Box<dyn FnOnce() -> Box<dyn Source> + Send>),
    /// Something was left for a source by other means.
    Poke(u64),
    Run(Box<dyn FnOnce() + Send>),
}

/// Something the thread waits for.
pub trait Source {
    /// Readable, or writable if [`Self::writes`].
    #[cfg(unix)]
    fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        None
    }

    #[cfg(unix)]
    fn writes(&self) -> bool {
        false
    }

    fn due(&self) -> Option<Instant> {
        None
    }

    /// Called when the descriptor is ready, the time has come or it was poked. False when it has ended.
    fn run(&mut self, ready: bool) -> bool;
}

/// Wakes a source from any thread. It keeps neither the source nor the thread.
struct Poke {
    id: u64,
    io: Weak<Shared>,
}

impl Poke {
    fn poke(&self) {
        if let Some(io) = self.io.upgrade() {
            // Without the thread there is nothing to wake.
            _ = Io(io).send(Job::Poke(self.id));
        }
    }
}

impl std::fmt::Debug for Io {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Io")
    }
}

/// Leaves messages for a source and wakes it. With the last clone, the source finds its channel disconnected.
pub struct Mailbox<M>(Arc<Sending<M>>);

/// The same, but the source may end while it is there.
pub struct WeakMailbox<M>(Weak<Sending<M>>);

struct Sending<M> {
    sender: Option<Sender<M>>,
    poke: Poke,
}

impl<M> Drop for Sending<M> {
    fn drop(&mut self) {
        self.sender = None;
        self.poke.poke();
    }
}

impl<M> Clone for Mailbox<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<M> Clone for WeakMailbox<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<M> Mailbox<M> {
    /// False once the source has ended.
    pub fn send(&self, message: M) -> bool {
        let sent = self.0.sender.as_ref().is_some_and(|sender| sender.send(message).is_ok());
        if sent {
            self.0.poke.poke();
        }
        sent
    }

    pub fn downgrade(&self) -> WeakMailbox<M> {
        WeakMailbox(Arc::downgrade(&self.0))
    }
}

impl<M> WeakMailbox<M> {
    pub fn send(&self, message: M) -> bool {
        self.0.upgrade().is_some_and(|inner| Mailbox(inner).send(message))
    }
}

impl Io {
    /// Makes a source that is told what to do through a mailbox.
    pub fn mailbox<M: Send + 'static, S: Source + 'static>(
        &self,
        make: impl FnOnce(Receiver<M>, WeakMailbox<M>) -> S + Send + 'static,
    ) -> io::Result<Mailbox<M>> {
        let (sender, messages) = mpsc::channel();
        let poke = Poke { id: self.0.next.fetch_add(1, Ordering::Relaxed), io: Arc::downgrade(&self.0) };
        let id = poke.id;
        let mailbox = Mailbox(Arc::new(Sending { sender: Some(sender), poke }));
        let own = mailbox.downgrade();
        self.send(Job::Add(id, Box::new(move || Box::new(make(messages, own)))))?;
        Ok(mailbox)
    }

    /// Makes a source on the thread. An error means that there is no thread.
    pub(crate) fn add<S: Source + 'static>(&self, make: impl FnOnce() -> S + Send + 'static) -> io::Result<()> {
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        self.send(Job::Add(id, Box::new(move || Box::new(make()))))
    }

    /// Does something short on the thread.
    pub fn run(&self, task: impl FnOnce() + Send + 'static) -> io::Result<()> {
        self.send(Job::Run(Box::new(task)))
    }

    /// The same after a while.
    pub fn after(&self, delay: Duration, task: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let due = Instant::now() + delay;
        self.add(move || Timer { due, task: Some(task) })
    }

    /// Calls `changed` whenever something at a path may have changed, or for a directory something directly in it. The
    /// path need not exist yet. It is called on another thread, so once more may come after the watch was dropped.
    pub fn watch(
        &self,
        path: &std::path::Path,
        interest: Interest,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Watch> {
        let watches = match self.0.watches.get() {
            Some(watches) => watches,
            None => {
                // One at a time: there may be only one watcher to have.
                static ONE: Mutex<()> = Mutex::new(());
                let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
                match self.0.watches.get() {
                    Some(watches) => watches,
                    None => {
                        let new = Watches::start(self)?;
                        self.0.watches.get_or_init(|| new)
                    }
                }
            }
        };
        watches.add(self, path, interest, Arc::new(changed))
    }

    fn send(&self, job: Job) -> io::Result<()> {
        let mut thread = self.0.thread.lock().unwrap_or_else(PoisonError::into_inner);
        if thread.is_none() {
            *thread = Some(start()?);
        }
        if let Some(Handle { jobs, wake }) = &*thread {
            jobs.send(job).map_err(|_| io::ErrorKind::BrokenPipe)?;
            wake.wake();
        }
        Ok(())
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        if let Some(Handle { jobs, wake }) = self.thread.get_mut().unwrap_or_else(PoisonError::into_inner).take() {
            drop(jobs);
            wake.wake();
        }
    }
}

struct Timer<F> {
    due: Instant,
    task: Option<F>,
}

impl<F: FnOnce()> Source for Timer<F> {
    fn due(&self) -> Option<Instant> {
        Some(self.due)
    }

    fn run(&mut self, _ready: bool) -> bool {
        if let Some(task) = self.task.take_if(|_| self.due <= Instant::now()) {
            task();
        }
        self.task.is_some()
    }
}

fn start() -> io::Result<Handle> {
    let (jobs, incoming) = mpsc::channel();
    let (wake, sleep) = wake::pair()?;
    let wake = Arc::new(wake);
    std::thread::Builder::new().name("io".into()).spawn(move || run(&incoming, &sleep))?;
    Ok(Handle { jobs, wake })
}

fn run(jobs: &Receiver<Job>, sleep: &Sleep) {
    let mut sources: Vec<(u64, Box<dyn Source>)> = Vec::new();
    // A handler that panics takes its source with it, but no other.
    let step =
        |source: &mut Box<dyn Source>, ready| catch_unwind(AssertUnwindSafe(|| source.run(ready))).unwrap_or(false);
    let mut ended = false;
    loop {
        // A producer can keep the channel nonempty indefinitely. After a full batch
        // poll without sleeping, as the wake for the remaining jobs can be coalesced.
        let mut more = true;
        for _ in 0..256 {
            match jobs.try_recv() {
                Ok(Job::Run(task)) => _ = catch_unwind(AssertUnwindSafe(task)),
                Ok(Job::Add(id, make)) => {
                    if let Ok(source) = catch_unwind(AssertUnwindSafe(make)) {
                        sources.push((id, source));
                    }
                }
                Ok(Job::Poke(id)) => {
                    if let Some(at) = sources.iter().position(|(own, _)| *own == id)
                        && !step(&mut sources[at].1, false)
                    {
                        drop(sources.remove(at));
                    }
                }
                Err(TryRecvError::Empty) => {
                    more = false;
                    break;
                }
                Err(TryRecvError::Disconnected) => {
                    ended = true;
                    break;
                }
            }
        }
        if ended {
            // Each finishes what it has to say to its peer.
            sources.iter_mut().for_each(|(_, source)| _ = step(source, false));
            return;
        }

        let due = if more { Some(Instant::now()) } else { sources.iter().filter_map(|(_, source)| source.due()).min() };
        let ready = sleep.wait(&sources, due);
        let now = Instant::now();
        let mut index = 0;
        sources.retain_mut(|(_, source)| {
            let ready = ready.get(index).copied().unwrap_or(false);
            index += 1;
            !(ready || source.due().is_some_and(|due| due <= now)) || step(source, ready)
        });
    }
}

use wake::{Sleep, Wake};

#[cfg(unix)]
mod wake {
    use std::io::{self, Read, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    use super::Source;

    pub struct Wake {
        socket: UnixStream,
        /// Woken and not yet awake: another wake adds nothing.
        pending: Arc<AtomicBool>,
    }

    pub struct Sleep {
        socket: UnixStream,
        pending: Arc<AtomicBool>,
    }

    pub fn pair() -> io::Result<(Wake, Sleep)> {
        let (wake, sleep) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        sleep.set_nonblocking(true)?;
        let pending = Arc::new(AtomicBool::new(false));
        Ok((Wake { socket: wake, pending: pending.clone() }, Sleep { socket: sleep, pending }))
    }

    impl Wake {
        pub fn wake(&self) {
            if !self.pending.swap(true, Ordering::AcqRel) {
                _ = (&self.socket).write(&[0]);
            }
        }
    }

    impl Sleep {
        /// Waits for a wake, a time or a descriptor, and tells for each source whether its is ready.
        pub fn wait(&self, sources: &[(u64, Box<dyn Source>)], due: Option<Instant>) -> Vec<bool> {
            let timeout = due.map(|due| {
                let left = due.saturating_duration_since(Instant::now());
                Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos().into() }
            });
            let mut polled = vec![PollFd::new(&self.socket, PollFlags::IN)];
            let mut owners = Vec::with_capacity(sources.len());
            for (index, (_, source)) in sources.iter().enumerate() {
                if let Some(descriptor) = source.descriptor() {
                    let out = if source.writes() { PollFlags::OUT } else { PollFlags::empty() };
                    polled.push(PollFd::from_borrowed_fd(descriptor, PollFlags::IN | out));
                    owners.push(index);
                }
            }
            let mut ready = vec![false; sources.len()];
            if poll(&mut polled, timeout.as_ref()).is_err() {
                // Interrupted: nothing is known, and waiting again costs nothing.
                return ready;
            }
            if !polled[0].revents().is_empty() {
                while matches!((&self.socket).read(&mut [0; 16]), Ok(16)) {}
                // Cleared before the jobs are read, so that a later wake is not lost.
                self.pending.store(false, Ordering::Release);
            }
            for (polled, owner) in polled[1..].iter().zip(owners) {
                ready[owner] = !polled.revents().is_empty();
            }
            ready
        }
    }
}

#[cfg(not(unix))]
mod wake {
    use std::io;
    use std::sync::{Arc, Condvar, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use super::Source;

    type Woken = Arc<(Mutex<bool>, Condvar)>;

    pub struct Wake(Woken);

    pub struct Sleep(Woken);

    pub fn pair() -> io::Result<(Wake, Sleep)> {
        let woken = Woken::default();
        Ok((Wake(woken.clone()), Sleep(woken)))
    }

    impl Wake {
        pub fn wake(&self) {
            *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
            self.0.1.notify_one();
        }
    }

    impl Sleep {
        /// Waits for a wake or a time.
        pub fn wait(&self, _sources: &[(u64, Box<dyn Source>)], due: Option<Instant>) -> Vec<bool> {
            let woken = self.0.0.lock().unwrap_or_else(PoisonError::into_inner);
            let mut woken = match due {
                None => self.0.1.wait_while(woken, |woken| !*woken).unwrap_or_else(PoisonError::into_inner),
                Some(due) => {
                    let left = due.saturating_duration_since(Instant::now()).max(Duration::from_millis(1));
                    let waited = self.0.1.wait_timeout_while(woken, left, |woken| !*woken);
                    waited.unwrap_or_else(PoisonError::into_inner).0
                }
            };
            *woken = false;
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_job_queue_yields_to_due_timers() {
        let io = Io::default();
        let other = io.clone();
        let (sender, received) = mpsc::channel();
        io.run(move || {
            let timer = sender.clone();
            other.after(Duration::ZERO, move || timer.send("timer").unwrap()).unwrap();
            for _ in 0..1024 {
                other.run(|| {}).unwrap();
            }
            other.run(move || sender.send("end").unwrap()).unwrap();
        })
        .unwrap();
        let next = || received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!((next(), next()), ("timer", "end"));
    }

    #[test]
    fn runs_in_order_and_ends_with_its_owner() {
        let io = Io::default();
        let (sender, received) = mpsc::channel();
        for n in 0..3 {
            let sender = sender.clone();
            io.run(move || sender.send(n).unwrap()).unwrap();
        }
        let late = sender.clone();
        let start = Instant::now();
        io.after(Duration::from_millis(30), move || late.send(4).unwrap()).unwrap();
        io.run(|| panic!("on purpose")).unwrap();
        io.run(move || sender.send(3).unwrap()).unwrap();
        assert_eq!(received.iter().collect::<Vec<_>>(), [0, 1, 2, 3, 4]);
        assert!(start.elapsed() >= Duration::from_millis(30));
    }

    #[cfg(unix)]
    #[test]
    fn waits_for_descriptors() {
        use std::io::{Read, Write};
        use std::os::fd::AsFd;
        use std::os::unix::net::UnixStream;

        struct Echo(UnixStream, Sender<Option<u8>>, Option<Receiver<()>>);
        impl Source for Echo {
            fn descriptor(&self) -> Option<BorrowedFd<'_>> {
                Some(self.0.as_fd())
            }

            fn run(&mut self, ready: bool) -> bool {
                _ = self.2.as_ref().map(|messages| messages.try_iter().count());
                let mut byte = [0];
                let got = ready.then(|| self.0.read_exact(&mut byte)).map(|read| read.is_ok());
                self.1.send(got.unwrap_or(false).then_some(byte[0])).unwrap();
                got != Some(false)
            }
        }
        impl Drop for Echo {
            fn drop(&mut self) {
                self.2 = None;
                self.1.send(Some(99)).unwrap();
            }
        }

        let io = Io::default();
        let (mut ours, theirs) = UnixStream::pair().unwrap();
        let (sender, received) = mpsc::channel();
        let poke = io.mailbox(move |messages, _| Echo(theirs, sender, Some(messages))).unwrap();
        let next = || received.recv_timeout(Duration::from_secs(10)).unwrap();
        ours.write_all(&[7]).unwrap();
        assert_eq!(next(), Some(7));
        assert!(poke.send(()));
        assert_eq!(next(), None);
        drop(ours);
        assert_eq!((next(), next()), (None, Some(99)));
        assert!(!poke.send(()));

        // The last owner takes the thread with it, and what waits on it.
        let (_open, theirs) = UnixStream::pair().unwrap();
        let (sender, received) = mpsc::channel();
        io.add(move || Echo(theirs, sender, None)).unwrap();
        drop(io);
        let last: Vec<_> = received.iter().collect();
        assert_eq!(last, [None, Some(99)]);
    }
}
