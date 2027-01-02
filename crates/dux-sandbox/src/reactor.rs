//! Waits for files, deadlines and other threads, for a thread that does nothing else.
//!
//! Whatever is waited for belongs to a part of one worker, and [`Reactor::wait`] says for which something happened. Each
//! worker has its turn after the one before, however many things happened for one of them.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io;
use std::mem::MaybeUninit;
use std::ops::{Bound, Deref, DerefMut};
use std::os::fd::{AsFd, OwnedFd};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use rustix::event::epoll::{self, EventData, EventFlags};
use rustix::event::{EventfdFlags, Timespec, eventfd};
use rustix::io::{Errno, read, retry_on_intr, write};

/// Of the event that other threads wake this one with.
const TOLD: u64 = 0;
const EVENTS: usize = 64;
/// Turns between two looks at what else there is. Without them one worker's many files would come before all that is new.
const TURNS: u32 = 8;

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
    /// Another thread has something, since the last time this came: [`Teller::tell`].
    Told,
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
    told: Mutex<Vec<Key>>,
    event: OwnedFd,
}

struct Shared {
    epoll: OwnedFd,
    entries: RefCell<HashMap<Key, (Owner, Interest)>>,
    due: RefCell<BTreeSet<(Instant, Key)>>,
    /// Those that are over and have their turn to come.
    over: RefCell<BTreeSet<Key>>,
    again: RefCell<BTreeSet<Key>>,
    last: Cell<u64>,
    post: Arc<Post>,
}

/// What was found in a round, and has to hold still when its turn comes.
#[derive(Clone, Copy)]
enum Found {
    Ready,
    Due,
    Again,
    Told,
}

pub struct Reactor {
    shared: Rc<Shared>,
    /// By worker.
    round: BTreeMap<u32, VecDeque<(Key, Found)>>,
    /// Of files in `round`, so that each is in there once: readable, writable, gone.
    ready: HashMap<Key, [bool; 3]>,
    /// Those in `round` for having asked, also once each.
    asked: BTreeSet<Key>,
    /// Whose turn was the last.
    turn: u32,
    turns: u32,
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
            over: RefCell::default(),
            again: RefCell::default(),
            last: Cell::new(TOLD),
            post,
        };
        Ok(Self {
            shared: Rc::new(shared),
            round: BTreeMap::new(),
            ready: HashMap::new(),
            asked: BTreeSet::new(),
            turn: 0,
            turns: 0,
        })
    }

    pub fn scope(&self, owner: Owner) -> Scope {
        Scope { shared: self.shared.clone(), owner }
    }

    /// The next thing that happened, after a wait if there is none. What is for something that is gone by now is left out.
    pub fn wait(&mut self) -> io::Result<Happened> {
        loop {
            if self.round.is_empty() || self.turns >= TURNS {
                self.collect()?;
            }
            let Some((key, found)) = self.pop() else { continue };
            let ready = if let Found::Ready = found { self.ready.remove(&key) } else { None };
            if let Found::Again = found {
                self.asked.remove(&key);
            }
            let Some((owner, interest)) = self.shared.entries.borrow().get(&key).copied() else { continue };
            let what = match found {
                Found::Ready => {
                    // What came before it in the round may have changed what it waits for.
                    let [readable, writable, gone] = ready.unwrap_or_default();
                    let (readable, writable) = (readable && interest.read, writable && interest.write);
                    let gone = gone && interest != Interest::NONE;
                    if !(readable || writable || gone) {
                        continue;
                    }
                    What::Ready { readable, writable, gone }
                }
                Found::Due if !self.shared.over.borrow_mut().remove(&key) => continue,
                Found::Due => What::Due,
                Found::Again => What::Again,
                Found::Told => What::Told,
            };
            return Ok(Happened { owner, key, what });
        }
    }

    fn pop(&mut self) -> Option<(Key, Found)> {
        let next = self
            .round
            .range((Bound::Excluded(self.turn), Bound::Unbounded))
            .next()
            .or_else(|| self.round.first_key_value());
        self.turn = *next?.0;
        self.turns += 1;
        let list = self.round.get_mut(&self.turn)?;
        let found = list.pop_front();
        if list.is_empty() {
            self.round.remove(&self.turn);
        }
        found
    }

    fn push(&mut self, key: Key, found: Found) -> bool {
        let owner = self.shared.entries.borrow().get(&key).map(|(owner, _)| *owner);
        if let Some(owner) = owner {
            self.round.entry(owner.worker).or_default().push_back((key, found));
        }
        owner.is_some()
    }

    /// Adds what there is to the round, and waits for it if that is empty.
    fn collect(&mut self) -> io::Result<()> {
        self.turns = 0;
        let shared = self.shared.clone();
        let first = shared.due.borrow().first().map(|(at, _)| *at);
        let left = if self.round.is_empty() && shared.again.borrow().is_empty() {
            first.map(|at| at.saturating_duration_since(Instant::now()))
        } else {
            Some(Duration::ZERO)
        };
        let left = left
            .map(|left| Timespec { tv_sec: left.as_secs().min(1 << 30) as i64, tv_nsec: left.subsec_nanos().into() });
        let mut events = [MaybeUninit::<epoll::Event>::uninit(); EVENTS];
        let (events, _) = match epoll::wait(&shared.epoll, &mut events, left.as_ref()) {
            Ok(events) => events,
            Err(Errno::INTR) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        // First, so that much else doesn't put them off.
        let now = Instant::now();
        let later = shared.due.borrow_mut().split_off(&(now, Key(u64::MAX)));
        for (_, key) in shared.due.replace(later) {
            shared.over.borrow_mut().insert(key);
            self.push(key, Found::Due);
        }
        let mut told = false;
        for event in events.iter() {
            let (data, flags) = (event.data.u64(), event.flags);
            if data == TOLD {
                told = true;
                continue;
            }
            let (key, gone) = (Key(data), flags.intersects(EventFlags::HUP | EventFlags::ERR));
            let ready = [flags.contains(EventFlags::IN), flags.contains(EventFlags::OUT), gone];
            if self.ready.contains_key(&key) || self.push(key, Found::Ready) {
                self.ready.insert(key, ready);
            }
        }
        if told {
            // Emptied before the list is taken, so what is added after that wakes this thread again.
            let _ = retry_on_intr(|| read(&shared.post.event, &mut [0; 8]));
            let list = std::mem::take(&mut *shared.post.told.lock().unwrap_or_else(PoisonError::into_inner));
            for key in list {
                self.push(key, Found::Told);
            }
        }
        let again = std::mem::take(&mut *shared.again.borrow_mut());
        for key in again {
            if self.asked.insert(key) && !self.push(key, Found::Again) {
                self.asked.remove(&key);
            }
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

    /// What other threads can wake this one for.
    pub fn listen(&self) -> Listener {
        Listener { entry: self.entry(), waits: Arc::default() }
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
        self.entry.shared.over.borrow_mut().remove(&self.entry.key);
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
    /// A wake is on its way.
    waits: Arc<AtomicBool>,
}

impl Listener {
    pub fn key(&self) -> Key {
        self.entry.key
    }

    /// To be called before looking at what the other threads left, so that what they add after it wakes this one again.
    pub fn heard(&self) {
        self.waits.store(false, Ordering::SeqCst);
    }

    pub fn teller(&self) -> Teller {
        let post = Arc::downgrade(&self.entry.shared.post);
        Teller { key: self.entry.key, waits: Arc::downgrade(&self.waits), post }
    }
}

/// Wakes the one with the [`Listener`] from any thread, once until it has [heard](Listener::heard) it. What there is to
/// tell is kept elsewhere, by whoever has both and limits it. Does nothing once the listener is gone.
#[derive(Clone)]
pub struct Teller {
    key: Key,
    waits: Weak<AtomicBool>,
    post: Weak<Post>,
}

impl Teller {
    pub fn tell(&self) {
        let Some((waits, post)) = self.waits.upgrade().zip(self.post.upgrade()) else { return };
        if waits.swap(true, Ordering::SeqCst) {
            return;
        }
        post.told.lock().unwrap_or_else(PoisonError::into_inner).push(self.key);
        let _ = retry_on_intr(|| write(&post.event, &1u64.to_ne_bytes()));
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;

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
        // The last of all numbers, after which the first has its turn.
        let _many = streams(&reactor.scope(Owner { worker: u32::MAX, part: 0 }), 30);
        let _one = streams(&reactor.scope(TWO), 1);
        let turns: Vec<_> = (0..60).map(|_| reactor.wait().unwrap().owner.worker).collect();
        assert!(turns.chunks(TURNS as usize + 2).all(|few| few.contains(&2)), "{turns:?}");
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
        listener.teller().tell();
        one.again(late.key());
        drop((ours, listener, late));

        let listener = two.listen();
        let teller = listener.teller();
        std::thread::spawn(move || (0..3).for_each(|_| teller.tell())).join().unwrap();
        assert_eq!(reactor.wait().unwrap(), Happened { owner: TWO, key: listener.key(), what: What::Told });
        listener.heard();
        listener.teller().tell();
        assert_eq!(reactor.wait().unwrap().what, What::Told);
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
