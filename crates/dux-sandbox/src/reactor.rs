//! Waits for files, deadlines and other threads, for a thread that does nothing else.
//!
//! Whatever is waited for belongs to a part of one worker, and [`Reactor::wait`] says for which something happened. Each
//! worker has its turn after the one before, however many things happened for one of them.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io;
use std::mem::MaybeUninit;
use std::ops::{Deref, DerefMut};
use std::os::fd::{AsFd, OwnedFd};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Instant;

use rustix::event::epoll::{self, EventData, EventFlags};
use rustix::event::{EventfdFlags, Timespec, eventfd};
use rustix::io::{Errno, read, retry_on_intr, write};

/// Of the event that other threads wake this one with.
const TOLD: u64 = 0;
const EVENTS: usize = 64;

/// Whose something is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Owner {
    /// Its number, which no other worker had or gets. 0 for what belongs to none.
    pub worker: u32,
    /// Which part of the host looks after it.
    pub part: u8,
}

/// One thing that is waited for. No other has the same, also not once it is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// A file can be read or written, or has no other end any more. Comes again as long as that is so. The other side of
    /// a socket that only stopped writing isn't `gone`: a read of nothing tells that.
    Ready { readable: bool, writable: bool, gone: bool },
    /// A deadline is over.
    Due,
    /// Asked for with [`Scope::again`].
    Again,
    /// Another thread said it, with [`Teller::tell`].
    Told(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Happened {
    pub owner: Owner,
    pub key: Key,
    pub what: What,
}

/// What to wait for. Without any, a file isn't looked at, also not for its end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interest {
    pub read: bool,
    pub write: bool,
    pub end: bool,
}

impl Interest {
    pub const NONE: Self = Self { read: false, write: false, end: false };
    pub const END: Self = Self { read: false, write: false, end: true };
    pub const READ: Self = Self { read: true, write: false, end: true };
    pub const WRITE: Self = Self { read: false, write: true, end: true };
    pub const BOTH: Self = Self { read: true, write: true, end: true };
}

struct Post {
    told: Mutex<Vec<(Key, u64)>>,
    event: OwnedFd,
}

struct Shared {
    epoll: OwnedFd,
    entries: RefCell<HashMap<Key, (Owner, Interest)>>,
    due: RefCell<BTreeSet<(Instant, Key)>>,
    again: RefCell<BTreeSet<Key>>,
    last: Cell<u64>,
    post: Arc<Post>,
}

/// What was found in a round, and has to hold still when its turn comes.
enum Found {
    Ready { readable: bool, writable: bool, gone: bool },
    Due(Instant),
    Again,
    Told(u64),
}

pub struct Reactor {
    shared: Rc<Shared>,
    /// By worker.
    round: BTreeMap<u32, VecDeque<(Key, Found)>>,
    /// Whose turn was the last.
    turn: u32,
}

impl Reactor {
    pub fn new() -> io::Result<Self> {
        let epoll = epoll::create(epoll::CreateFlags::CLOEXEC)?;
        let event = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?;
        epoll::add(&epoll, &event, EventData::new_u64(TOLD), EventFlags::IN)?;
        let post = Arc::new(Post { told: Mutex::default(), event });
        let shared = Shared {
            epoll,
            entries: RefCell::default(),
            due: RefCell::default(),
            again: RefCell::default(),
            last: Cell::new(TOLD),
            post,
        };
        Ok(Self { shared: Rc::new(shared), round: BTreeMap::new(), turn: 0 })
    }

    pub fn scope(&self, owner: Owner) -> Scope {
        Scope { shared: self.shared.clone(), owner }
    }

    /// The next thing that happened, after a wait if there is none. What is for something that is gone by now is left out.
    pub fn wait(&mut self) -> io::Result<Happened> {
        loop {
            while let Some((key, found)) = self.pop() {
                let Some((owner, interest)) = self.shared.entries.borrow().get(&key).copied() else { continue };
                let what = match found {
                    // What came before it in the round may have changed what it waits for.
                    Found::Ready { readable, writable, gone } => What::Ready {
                        readable: readable && interest.read,
                        writable: writable && interest.write,
                        gone: gone && interest != Interest::NONE,
                    },
                    Found::Due(at) if !self.shared.due.borrow_mut().remove(&(at, key)) => continue,
                    Found::Due(_) => What::Due,
                    Found::Again => What::Again,
                    Found::Told(value) => What::Told(value),
                };
                if what != (What::Ready { readable: false, writable: false, gone: false }) {
                    return Ok(Happened { owner, key, what });
                }
            }
            self.collect()?;
        }
    }

    fn pop(&mut self) -> Option<(Key, Found)> {
        let next = self.round.range(self.turn.saturating_add(1)..).next().or_else(|| self.round.first_key_value());
        self.turn = *next?.0;
        let list = self.round.get_mut(&self.turn)?;
        let found = list.pop_front();
        if list.is_empty() {
            self.round.remove(&self.turn);
        }
        found
    }

    fn push(&mut self, key: Key, found: Found) {
        if let Some((owner, _)) = self.shared.entries.borrow().get(&key) {
            self.round.entry(owner.worker).or_default().push_back((key, found));
        }
    }

    fn collect(&mut self) -> io::Result<()> {
        let shared = self.shared.clone();
        let first = shared.due.borrow().first().map(|(at, _)| *at);
        let left = if shared.again.borrow().is_empty() {
            first.map(|at| at.saturating_duration_since(Instant::now()))
        } else {
            Some(std::time::Duration::ZERO)
        };
        let left = left
            .map(|left| Timespec { tv_sec: left.as_secs().min(1 << 30) as i64, tv_nsec: left.subsec_nanos().into() });
        let mut events = [MaybeUninit::<epoll::Event>::uninit(); EVENTS];
        let (events, _) = match epoll::wait(&shared.epoll, &mut events, left.as_ref()) {
            Ok(events) => events,
            Err(Errno::INTR) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let now = Instant::now();
        // First, so that much else doesn't put them off.
        let due: Vec<_> = shared.due.borrow().iter().take_while(|(at, _)| *at <= now).copied().collect();
        for (at, key) in due {
            self.push(key, Found::Due(at));
        }
        let mut told = false;
        for event in events.iter() {
            let (data, flags) = (event.data.u64(), event.flags);
            if data == TOLD {
                told = true;
                continue;
            }
            let found = Found::Ready {
                readable: flags.contains(EventFlags::IN),
                writable: flags.contains(EventFlags::OUT),
                gone: flags.intersects(EventFlags::HUP | EventFlags::ERR),
            };
            self.push(Key(data), found);
        }
        if told {
            // Emptied before the list is taken, so what is added after that wakes this thread again.
            let _ = retry_on_intr(|| read(&shared.post.event, &mut [0; 8]));
            let list = std::mem::take(&mut *shared.post.told.lock().unwrap_or_else(PoisonError::into_inner));
            for (key, value) in list {
                self.push(key, Found::Told(value));
            }
        }
        let again = std::mem::take(&mut *shared.again.borrow_mut());
        for key in again {
            self.push(key, Found::Again);
        }
        Ok(())
    }
}

/// Adds what one part of a worker waits for.
#[derive(Clone)]
pub struct Scope {
    shared: Rc<Shared>,
    owner: Owner,
}

impl Scope {
    fn entry(&self) -> Entry {
        let key = Key(self.shared.last.get() + 1);
        self.shared.last.set(key.0);
        self.shared.entries.borrow_mut().insert(key, (self.owner, Interest::NONE));
        Entry { key, shared: self.shared.clone() }
    }

    /// Looks after a file, which is closed when this is dropped. It must not be one on a disk.
    pub fn watch<F: AsFd>(&self, file: F, interest: Interest) -> io::Result<Watched<F>> {
        let mut watched = Watched { entry: self.entry(), interest: Interest::NONE, file };
        watched.wait_for(interest)?;
        Ok(watched)
    }

    pub fn timer(&self) -> Timer {
        Timer { entry: self.entry(), at: None }
    }

    /// What other threads send values to.
    pub fn listen(&self) -> Listener {
        Listener { entry: self.entry() }
    }

    /// Gives `key` a turn in the next round, for what it still has to do without a file that says so. Once, however
    /// often it is asked for.
    pub fn again(&self, key: Key) {
        self.shared.again.borrow_mut().insert(key);
    }
}

struct Entry {
    key: Key,
    shared: Rc<Shared>,
}

impl Drop for Entry {
    fn drop(&mut self) {
        self.shared.entries.borrow_mut().remove(&self.key);
        self.shared.again.borrow_mut().remove(&self.key);
    }
}

pub struct Watched<F: AsFd> {
    entry: Entry,
    interest: Interest,
    file: F,
}

impl<F: AsFd> Watched<F> {
    pub fn key(&self) -> Key {
        self.entry.key
    }

    pub fn wait_for(&mut self, interest: Interest) -> io::Result<()> {
        if interest == self.interest {
            return Ok(());
        }
        let mut flags = EventFlags::empty();
        flags.set(EventFlags::IN, interest.read);
        flags.set(EventFlags::OUT, interest.write);
        let (epoll, data) = (&self.entry.shared.epoll, EventData::new_u64(self.entry.key.0));
        if interest == Interest::NONE {
            epoll::delete(epoll, &self.file)?;
        } else if self.interest == Interest::NONE {
            epoll::add(epoll, &self.file, data, flags)?;
        } else {
            epoll::modify(epoll, &self.file, data, flags)?;
        }
        self.interest = interest;
        if let Some(entry) = self.entry.shared.entries.borrow_mut().get_mut(&self.entry.key) {
            entry.1 = interest;
        }
        Ok(())
    }
}

impl<F: AsFd> Deref for Watched<F> {
    type Target = F;

    fn deref(&self) -> &F {
        &self.file
    }
}

impl<F: AsFd> DerefMut for Watched<F> {
    fn deref_mut(&mut self) -> &mut F {
        &mut self.file
    }
}

impl<F: AsFd> Drop for Watched<F> {
    fn drop(&mut self) {
        // Closing it isn't enough if another process has it too.
        let _ = self.wait_for(Interest::NONE);
    }
}

/// One deadline, which can be set again and again.
pub struct Timer {
    entry: Entry,
    at: Option<Instant>,
}

impl Timer {
    pub fn key(&self) -> Key {
        self.entry.key
    }

    /// Replaces the one before. Over once it was told.
    pub fn set(&mut self, at: Option<Instant>) {
        let mut due = self.entry.shared.due.borrow_mut();
        if let Some(before) = self.at.take() {
            due.remove(&(before, self.entry.key));
        }
        if let Some(at) = at {
            due.insert((at, self.entry.key));
        }
        self.at = at;
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        self.set(None);
    }
}

pub struct Listener {
    entry: Entry,
}

impl Listener {
    pub fn key(&self) -> Key {
        self.entry.key
    }

    pub fn teller(&self) -> Teller {
        Teller { key: self.entry.key, post: Arc::downgrade(&self.entry.shared.post) }
    }
}

/// Sends values to a [`Listener`] from any thread, in order. Once that is gone they are dropped. Whoever has one sees to
/// it that only so many can be on their way: nothing here holds it up.
#[derive(Clone)]
pub struct Teller {
    key: Key,
    post: Weak<Post>,
}

impl Teller {
    pub fn tell(&self, value: u64) {
        let Some(post) = self.post.upgrade() else { return };
        let mut told = post.told.lock().unwrap_or_else(PoisonError::into_inner);
        let first = told.is_empty();
        told.push((self.key, value));
        drop(told);
        if first {
            let _ = retry_on_intr(|| write(&post.event, &1u64.to_ne_bytes()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    use super::*;

    const ONE: Owner = Owner { worker: 1, part: 0 };
    const TWO: Owner = Owner { worker: 2, part: 0 };

    /// Streams that can always be read, each with its other end.
    fn streams(scope: &Scope, count: usize) -> Vec<(Watched<UnixStream>, UnixStream)> {
        let stream = |_| {
            let (ours, theirs) = UnixStream::pair().unwrap();
            write(&theirs, b"more than is ever read").unwrap();
            (scope.watch(ours, Interest::READ).unwrap(), theirs)
        };
        (0..count).map(stream).collect()
    }

    #[test]
    fn a_busy_worker_leaves_the_others_their_turn() {
        let mut reactor = Reactor::new().unwrap();
        let _many = streams(&reactor.scope(ONE), 30);
        let _one = streams(&reactor.scope(TWO), 1);
        let turns: Vec<_> = (0..2).map(|_| reactor.wait().unwrap().owner.worker).collect();
        assert!(turns.contains(&2), "{turns:?}");
    }

    #[test]
    fn what_was_called_off_in_the_same_round_does_not_come() {
        let mut reactor = Reactor::new().unwrap();
        let scope = reactor.scope(ONE);
        let mut streams = streams(&scope, 2);
        let mut timers = [scope.timer(), scope.timer()];
        timers.iter_mut().for_each(|timer| timer.set(Some(Instant::now())));
        let first = reactor.wait().unwrap();
        assert_eq!(first, Happened { owner: ONE, key: timers[0].key(), what: What::Due });
        timers[1].set(Some(Instant::now() + Duration::from_secs(600)));
        streams[0].0.wait_for(Interest::END).unwrap();
        for _ in 0..3 {
            assert_eq!(reactor.wait().unwrap().key, streams[1].0.key());
        }
    }

    #[test]
    fn nothing_is_told_of_what_is_gone() {
        let mut reactor = Reactor::new().unwrap();
        let (one, two) = (reactor.scope(ONE), reactor.scope(TWO));
        let (ours, theirs) = UnixStream::pair().unwrap();
        // Another copy keeps the connection open after ours is closed.
        let _copy = ours.try_clone().unwrap();
        let ours = one.watch(ours, Interest::READ).unwrap();
        let listener = one.listen();
        let mut late = one.timer();
        late.set(Some(Instant::now()));
        write(&theirs, b"x").unwrap();
        listener.teller().tell(7);
        one.again(late.key());
        drop((ours, listener, late));

        let listener = two.listen();
        let teller = listener.teller();
        std::thread::spawn(move || teller.tell(8)).join().unwrap();
        assert_eq!(reactor.wait().unwrap(), Happened { owner: TWO, key: listener.key(), what: What::Told(8) });
    }

    #[test]
    fn a_deadline_comes_once_and_not_early() {
        let mut reactor = Reactor::new().unwrap();
        let (mut short, mut long) = (reactor.scope(ONE).timer(), reactor.scope(TWO).timer());
        let at = Instant::now() + Duration::from_millis(20);
        long.set(Some(at + Duration::from_millis(20)));
        short.set(Some(at + Duration::from_secs(600)));
        short.set(Some(at));
        assert_eq!(reactor.wait().unwrap().key, short.key());
        assert!(Instant::now() >= at);
        assert_eq!(reactor.wait().unwrap().key, long.key());
    }
}
