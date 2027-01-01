//! Which request may run, across all worker engines. A host has six at once, as in Qt. A thread is needed while bytes
//! move or an answer is awaited, but not while a [`Turn::Wait`] waits for a machine that may be off.
//!
//! Hosts that take a request and then say nothing keep others waiting only once there are very many: from 24 threads on
//! (12 for pictures) a host without any still gets one, and 60 such hosts have all 80 (14 all 24 for pictures).
use super::{Request, Response, Transport};
use crate::{Obj, WeakObj, builtin};
use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use std::time::Duration;

const PER_HOST: usize = 6;
/// Pictures that are in memory until a decoder takes them, so that a long list isn't there all at once.
const BODIES: usize = 12;
/// Before the place of a request that was given up is taken. What goes away often gives up all its requests, one after
/// another, and the next in line would only be begun to be given up too.
const REST: Duration = Duration::from_millis(2);

/// Pictures and other requests don't wait for each other. Qt has a network manager for each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Requests,
    Pictures,
}
impl Lane {
    fn pool(self) -> MutexGuard<'static, Pool> {
        static POOLS: [Mutex<Pool>; 2] = [const { Mutex::new(Pool::new()) }; 2];
        POOLS[self as usize].lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// How many threads any host can have, and how many there are at most. Those between are for hosts without one, so
    /// that a few hosts with answers that take for ever don't have them all.
    fn threads(self) -> (usize, usize) {
        match self {
            Lane::Requests => (24, 80),
            Lane::Pictures => (12, 24),
        }
    }
}

/// What a transport has after some time on a thread.
pub enum Turn {
    Over(Result<Response, String>),
    /// The host can't be found or doesn't answer. As in Qt, this is what those that wait for it get too, so that they
    /// don't become ever more while it is off.
    Unreachable(String),
    /// Nothing to do before another machine answers.
    Wait {
        /// Told what to call then. If that is dropped instead, the request is over.
        until: Box<dyn FnOnce(&Transfer, Wake) + Send>,
        then: Next,
    },
}
pub type Wake = Box<dyn FnOnce() + Send>;
type Next = Box<dyn FnOnce(&Transfer) -> Turn + Send>;

/// Cancellation shared with a single active transport.
#[derive(Default)]
pub struct Transfer {
    cancelled: AtomicBool,
    interrupt: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// Where it waits for its first turn.
    line: OnceLock<(Lane, Arc<str>, u64)>,
    /// Whether it is one of the [`BODIES`].
    receives: AtomicBool,
}
static RECEIVING: Mutex<usize> = Mutex::new(0);
static RECEIVED: Condvar = Condvar::new();
impl Transfer {
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Relaxed)
    }
    /// Install an interrupt for this transfer only. Detach it before pooling
    /// the connection, so a late abort never closes another user's socket.
    pub fn interrupt_with(&self, f: impl FnOnce() + Send + 'static) -> Result<(), String> {
        let mut stop = self.interrupt.lock().unwrap_or_else(PoisonError::into_inner);
        if self.cancelled() {
            return Err("request cancelled".into());
        }
        *stop = Some(Box::new(f));
        Ok(())
    }
    pub fn detach(&self) -> bool {
        self.interrupt.lock().unwrap_or_else(PoisonError::into_inner).take().is_some()
    }
    /// Waits until there is room for the body of one more picture. It has it until its answer was taken.
    pub fn receive(&self) -> Result<(), String> {
        let receiving = RECEIVING.lock().unwrap_or_else(PoisonError::into_inner);
        let full = |n: &mut usize| *n >= BODIES && !self.cancelled();
        let mut receiving = RECEIVED.wait_while(receiving, full).unwrap_or_else(PoisonError::into_inner);
        if self.cancelled() {
            return Err("request cancelled".into());
        }
        if !self.receives.swap(true, Relaxed) {
            *receiving += 1;
        }
        Ok(())
    }
    fn received(&self) {
        if self.receives.swap(false, Relaxed) {
            *RECEIVING.lock().unwrap_or_else(PoisonError::into_inner) -= 1;
            RECEIVED.notify_one();
        }
    }
    fn cancel(&self) {
        if self.cancelled.swap(true, Relaxed) {
            return;
        }
        let stop = self.interrupt.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(stop) = stop {
            stop();
        }
        let Some((lane, host, number)) = self.line.get() else { return };
        let mut pool = lane.pool();
        let job = pool.hosts.get_mut(host).and_then(|h| {
            let woken = |h: &mut Host| {
                let at = h.woken.iter().position(|job| std::ptr::eq(&*job.transfer, self))?;
                h.woken.remove(at)
            };
            h.waiting.remove(number).or_else(|| woken(h))
        });
        if job.is_some() {
            pool.list(host);
        }
        drop(pool);
        // Releasing a reply can invoke the host waker, and its place needs the pool.
        drop(job);
        if *lane == Lane::Pictures {
            // One that is about to wait has the lock until it does.
            drop(RECEIVING.lock());
            RECEIVED.notify_all();
        }
    }
}
impl Drop for Transfer {
    fn drop(&mut self) {
        self.received();
    }
}
/// Held on the owner thread. Replacing the source, aborting or destroying
/// the component cancels even a request that hasn't acquired a worker.
pub struct Ticket {
    transfer: Arc<Transfer>,
    connection: Option<(WeakObj, u64)>,
}
impl Ticket {
    pub fn new(owner: Option<&Obj>) -> Self {
        let transfer = Arc::new(Transfer::default());
        let connection = owner.map(|o| {
            let a = o.attached(&builtin::COMPONENT_ATTACHED);
            let stop = transfer.clone();
            let id = a.on(builtin::component_attached::DESTRUCTION, move |_, _| stop.cancel());
            (a.downgrade(), id)
        });
        Self { transfer, connection }
    }
    pub fn cancel(&self) {
        self.transfer.cancel()
    }
    pub fn cancelled(&self) -> bool {
        self.transfer.cancelled()
    }
    pub fn start(
        &self,
        network: Arc<dyn Transport>,
        req: Request,
        sync: bool,
        done: impl FnOnce(Result<Response, String>) + Send + 'static,
    ) {
        let (lane, host) = (network.lane(), Arc::<str>::from(network.host(&req)));
        let next = Box::new(move |transfer: &Transfer| network.turn(req, transfer));
        let job = Job { place: None, transfer: self.transfer.clone(), next, done: Box::new(done) };
        if sync {
            // The engine stands still for it, so it has a thread and a connection of its own, as in Qt.
            return alone(job);
        }
        let mut pool = lane.pool();
        pool.count += 1;
        let number = pool.count;
        _ = self.transfer.line.set((lane, host.clone(), number));
        pool.hosts.entry(host.clone()).or_default().waiting.insert(number, job);
        pool.list(&host);
        if let Err(e) = pool.staff(lane) {
            let job = pool.hosts.get_mut(&host).and_then(|h| h.waiting.remove(&number));
            pool.list(&host);
            drop(pool);
            if let Some(job) = job {
                answer(job.done, Err(e.to_string()));
            }
        }
    }
}
impl Drop for Ticket {
    fn drop(&mut self) {
        if let Some((weak, id)) = &self.connection
            && let Some(o) = weak.upgrade()
        {
            o.disconnect(*id);
        }
        self.transfer.cancel();
    }
}

struct Job {
    /// Once it had a turn. A synchronous request has none.
    place: Option<Place>,
    transfer: Arc<Transfer>,
    next: Next,
    done: Done,
}
type Done = Box<dyn FnOnce(Result<Response, String>) + Send>;

/// One of the six of a host, until the request is over or was given up.
struct Place {
    lane: Lane,
    host: Arc<str>,
    held: bool,
    /// [`Host::news`] when it was taken.
    news: u64,
}
impl Place {
    fn answered(&self) {
        if let Some(host) = self.lane.pool().hosts.get_mut(&self.host) {
            host.news += 1;
        }
    }
    /// Those in line, in order. None if the host answered another meanwhile, or if they are there because the line was
    /// told already.
    fn take_waiting(&self) -> Vec<Job> {
        let mut pool = self.lane.pool();
        let host = pool.hosts.get_mut(&self.host).filter(|host| host.news == self.news);
        let all = host.map(|host| {
            host.news += 1;
            std::mem::take(&mut host.waiting)
        });
        pool.list(&self.host);
        all.into_iter().flat_map(BTreeMap::into_values).collect()
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        if !self.held {
            return;
        }
        let mut pool = self.lane.pool();
        if let Some(host) = pool.hosts.get_mut(&self.host) {
            host.active -= 1;
        }
        pool.list(&self.host);
        let mut stranded = Vec::new();
        if !pool.rests && pool.turn(self.lane, pool.threads).is_some() {
            match pool.spawn(self.lane, true) {
                Ok(()) => pool.rests = true,
                // Nobody else would get to them.
                Err(e) if pool.threads == 0 => {
                    stranded.extend(pool.take_all().into_iter().map(|job| (job, e.to_string())))
                }
                Err(_) => {}
            }
        }
        drop(pool);
        for (job, why) in stranded {
            answer(job.done, Err(why));
        }
    }
}

#[derive(Default)]
struct Host {
    /// By number, so that one that is given up is found.
    waiting: BTreeMap<u64, Job>,
    /// Those that waited for a machine and go on.
    woken: VecDeque<Job>,
    active: usize,
    threads: usize,
    /// How often it answered, or all in line were told that it doesn't.
    news: u64,
    /// In [`Pool::ready`].
    listed: bool,
}
impl Host {
    /// How many threads it has something to do for.
    fn wants(&self) -> usize {
        self.woken.len() + self.waiting.len().min(PER_HOST - self.active)
    }
}

struct Pool {
    hosts: BTreeMap<Arc<str>, Host>,
    /// Hosts with something to do for a thread, which take turns.
    ready: VecDeque<Arc<str>>,
    threads: usize,
    /// Of those, the ones that have yet to look for something to do.
    coming: usize,
    /// One of the threads [rests](REST).
    rests: bool,
    count: u64,
}
impl Pool {
    const fn new() -> Self {
        Self { hosts: BTreeMap::new(), ready: VecDeque::new(), threads: 0, coming: 0, rests: false, count: 0 }
    }

    /// To be called whenever what a host has to do may have changed.
    fn list(&mut self, name: &Arc<str>) {
        let Some(host) = self.hosts.get_mut(name) else { return };
        let (listed, wants) = (host.listed, host.wants() != 0);
        host.listed = wants;
        if wants && !listed {
            self.ready.push_back(name.clone());
        } else if listed && !wants {
            self.ready.retain(|other| other != name);
        }
        // A thread may still be about to leave a request that was given up.
        if host.active == 0 && host.threads == 0 && !wants {
            self.hosts.remove(name);
        }
    }

    /// The host whose turn it is, for a thread beside `others`.
    fn turn(&self, lane: Lane, others: usize) -> Option<usize> {
        let (shared, most) = lane.threads();
        if others >= most {
            None
        } else if others < shared {
            (!self.ready.is_empty()).then_some(0)
        } else {
            self.ready.iter().position(|name| self.hosts.get(name).is_some_and(|host| host.threads == 0))
        }
    }

    fn next(&mut self, lane: Lane) -> Option<Job> {
        let at = self.turn(lane, self.threads - 1)?;
        let name = self.ready.remove(at)?;
        let host = self.hosts.get_mut(&name)?;
        host.listed = false;
        host.threads += 1;
        let job = host.woken.pop_front().or_else(|| {
            let (_, mut job) = host.waiting.pop_first()?;
            host.active += 1;
            job.place = Some(Place { lane, host: name.clone(), held: true, news: host.news });
            Some(job)
        });
        self.list(&name);
        // This thread may be gone for long, and another host may be left without one.
        _ = self.staff(lane);
        job
    }

    /// All that wait for a thread.
    fn take_all(&mut self) -> Vec<Job> {
        self.ready.clear();
        let mut all = Vec::new();
        for host in self.hosts.values_mut() {
            host.listed = false;
            all.extend(host.woken.drain(..));
            all.extend(std::mem::take(&mut host.waiting).into_values());
        }
        self.hosts.retain(|_, host| host.active != 0 || host.threads != 0);
        all
    }

    /// Starts a thread if there is something to do for one more. It fails if there is none at all.
    fn staff(&mut self, lane: Lane) -> std::io::Result<()> {
        let next = self.turn(lane, self.threads).and_then(|at| self.hosts.get(&self.ready[at]));
        // Each that takes something calls the next one.
        if next.is_none_or(|host| host.wants() <= self.coming) {
            return Ok(());
        }
        match self.spawn(lane, false) {
            Err(e) if self.threads == 0 => Err(e),
            _ => Ok(()),
        }
    }

    fn spawn(&mut self, lane: Lane, rests: bool) -> std::io::Result<()> {
        thread().spawn(move || work(lane, rests))?;
        self.threads += 1;
        self.coming += usize::from(!rests);
        Ok(())
    }
}

fn thread() -> std::thread::Builder {
    std::thread::Builder::new().name("qml-request".into())
}

fn work(lane: Lane, rests: bool) {
    let mut pool = if rests { rest(lane) } else { lane.pool() };
    pool.coming -= usize::from(!rests);
    while let Some(job) = pool.next(lane) {
        drop(pool);
        let (name, transfer) = (job.place.as_ref().map(|place| place.host.clone()), job.transfer.clone());
        let place = run(job);
        pool = lane.pool();
        if let Some(name) = name
            && let Some(host) = pool.hosts.get_mut(&name)
        {
            host.threads -= 1;
            if let Some(mut place) = place {
                // Given back here, as this thread sees to the next one.
                place.held = false;
                host.active -= 1;
            }
            pool.list(&name);
        }
        if transfer.cancelled() {
            if std::mem::replace(&mut pool.rests, true) {
                // Another does, and calls more.
                break;
            }
            drop(pool);
            pool = rest(lane);
        }
    }
    pool.threads -= 1;
}

fn rest(lane: Lane) -> MutexGuard<'static, Pool> {
    std::thread::sleep(REST);
    let mut pool = lane.pool();
    pool.rests = false;
    pool
}

/// Gives back the place of one that is over.
fn run(mut job: Job) -> Option<Place> {
    let transfer = job.transfer.clone();
    if transfer.cancelled() {
        return job.place;
    }
    let next = job.next;
    match catch_unwind(AssertUnwindSafe(|| next(&transfer))) {
        Ok(Turn::Wait { until, then }) => {
            job.next = then;
            let job = Asleep(Some(job));
            _ = catch_unwind(AssertUnwindSafe(|| until(&transfer, Box::new(move || job.wake()))));
            return None;
        }
        over => {
            let mut others = Vec::new();
            let result = match over {
                Ok(Turn::Over(result)) => result,
                Ok(Turn::Unreachable(why)) => {
                    if !transfer.cancelled() {
                        others.extend(job.place.iter().flat_map(Place::take_waiting));
                    }
                    Err(why)
                }
                _ => Err("The transport panicked".into()),
            };
            if result.is_ok() {
                job.place.iter().for_each(Place::answered);
            }
            let why = result.as_ref().err().cloned().unwrap_or_default();
            if !transfer.cancelled() {
                answer(job.done, result);
            }
            for other in others.into_iter().filter(|other: &Job| !other.transfer.cancelled()) {
                answer(other.done, Err(why.clone()));
            }
        }
    }
    transfer.received();
    job.place
}

fn answer(done: Done, result: Result<Response, String>) {
    _ = catch_unwind(AssertUnwindSafe(|| done(result)));
}

/// A request that waits for a machine. When what would wake it is gone, by a panic, it is over.
struct Asleep(Option<Job>);
impl Asleep {
    fn wake(mut self) {
        if let Some(job) = self.0.take() {
            wake(job);
        }
    }
}
impl Drop for Asleep {
    fn drop(&mut self) {
        if let Some(job) = self.0.take()
            && !job.transfer.cancelled()
        {
            answer(job.done, Err("The transport panicked".into()));
        }
    }
}

fn wake(job: Job) {
    let Some(place) = &job.place else { return alone(job) };
    let (lane, name) = (place.lane, place.host.clone());
    let mut pool = lane.pool();
    // One that is cancelled from here on is looked for among the woken.
    let host = if job.transfer.cancelled() { None } else { pool.hosts.get_mut(&name) };
    let Some(host) = host else {
        // Its place needs the pool.
        drop(pool);
        return drop(job);
    };
    host.woken.push_back(job);
    pool.list(&name);
    if let Err(e) = pool.staff(lane) {
        let job = pool.hosts.get_mut(&name).and_then(|h| h.woken.pop_back());
        pool.list(&name);
        drop(pool);
        if let Some(job) = job {
            answer(job.done, Err(e.to_string()));
        }
    }
}

/// One that is synchronous. If there is no thread for it, whoever waits is told by the drop.
fn alone(job: Job) {
    _ = thread().spawn(move || run(job));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    /// The queue is one for the whole process, so these tests take turns.
    static ALONE: Mutex<()> = Mutex::new(());
    const LONG: Duration = Duration::from_secs(20);

    struct Fake<F>(Lane, F);
    impl<F: Fn(String, &Transfer) -> Turn + Send + Sync> Transport for Fake<F> {
        fn request(&self, _: Request) -> Result<Response, String> {
            unreachable!()
        }
        fn host(&self, r: &Request) -> String {
            r.url.split('/').next().unwrap().into()
        }
        fn lane(&self) -> Lane {
            self.0
        }
        fn turn(&self, r: Request, transfer: &Transfer) -> Turn {
            (self.1)(r.url, transfer)
        }
    }
    type Answers = Receiver<Result<Response, String>>;
    fn ask(network: &Arc<dyn Transport>, url: String, sync: bool) -> (Ticket, Answers) {
        let (answer, answers) = channel();
        let ticket = Ticket::new(None);
        let req = Request { url, ..Default::default() };
        ticket.start(network.clone(), req, sync, move |result| _ = answer.send(result));
        (ticket, answers)
    }
    fn answered(answers: &Answers) -> bool {
        answers.recv_timeout(LONG).is_ok_and(|answer| answer.is_ok())
    }
    fn good() -> Turn {
        Turn::Over(Ok(Response::default()))
    }
    /// Keeps its thread until it is given up.
    fn silent(transfer: &Transfer) -> Turn {
        let (stop, stopped) = channel::<()>();
        if transfer.interrupt_with(move || drop(stop)).is_ok() {
            _ = stopped.recv();
        }
        Turn::Over(Err("given up".into()))
    }

    #[test]
    fn silent_hosts_keep_only_their_own_waiting() {
        let _alone = ALONE.lock();
        let (begins, begun) = channel();
        let network: Arc<dyn Transport> = Arc::new(Fake(Lane::Requests, move |url: String, transfer: &Transfer| {
            if url.starts_with("good") {
                return good();
            }
            begins.send(url).unwrap();
            silent(transfer)
        }));
        let silent: Vec<_> = (0..240).map(|i| ask(&network, format!("silent{}/{i}", i / 6), false)).collect();
        // Each has one at least.
        let mut hosts = std::collections::HashSet::new();
        let mut threads = 0;
        while hosts.len() < 40 {
            let url = begun.recv_timeout(LONG).unwrap();
            hosts.insert(url.split('/').next().unwrap().to_owned());
            threads += 1;
        }
        for i in 0..20 {
            assert!(answered(&ask(&network, format!("good/{i}"), false).1));
        }
        threads += begun.try_iter().count();
        assert!(threads <= 80, "{threads} threads");
        drop(silent);

        // As many as leave the last threads to other hosts, which come before all of these have theirs.
        for round in 0..50 {
            let of = |i| format!("silent{round}.{}/{i}", i / 6);
            let _silent: Vec<_> = (0..24).map(|i| ask(&network, of(i), false)).collect();
            let good: Vec<_> = (0..20).map(|i| ask(&network, format!("good/{i}"), false)).collect();
            assert!(good.iter().all(|(_, answers)| answered(answers)), "in round {round}");
        }
    }

    #[test]
    fn six_of_a_host_in_order_without_a_thread_while_they_wait() {
        let _alone = ALONE.lock();
        let (begins, begun) = channel();
        let network: Arc<dyn Transport> = Arc::new(Fake(Lane::Requests, move |url: String, _: &Transfer| {
            let begins = begins.clone();
            // The test has what wakes it, or gives it up by dropping that.
            let until = move |_: &Transfer, wake: Wake| begins.send((url, wake)).unwrap();
            Turn::Wait { until: Box::new(until), then: Box::new(|_| good()) }
        }));
        let next = || begun.recv_timeout(LONG).unwrap();
        let mut asked: Vec<_> = (0..12).map(|i| ask(&network, format!("host/{i}"), false)).collect();
        let mut first: Vec<_> = (0..6).map(|_| next()).collect();
        first.sort_by(|a, b| a.0.cmp(&b.0));
        assert!(first.iter().map(|(url, _)| &**url).eq(["host/0", "host/1", "host/2", "host/3", "host/4", "host/5"]));
        // More hosts than there can be threads.
        let others: Vec<_> = (0..600).map(|i| ask(&network, format!("off{}/{i}", i / 6), false)).collect();
        let waiting: Vec<_> = (0..600).map(|_| next()).collect();
        assert!(waiting.iter().all(|(url, _)| url.starts_with("off")), "a seventh");

        first.remove(0).1();
        assert!(answered(&asked[0].1));
        let (seventh, _wake) = next();
        assert_eq!(seventh, "host/6");
        // One in line is forgotten, and one that waits for a machine leaves its place.
        asked.remove(7);
        drop(first.remove(0));
        let (after, _wake) = next();
        assert_eq!(after, "host/8");
        drop((asked, others, waiting, first));
    }

    #[test]
    fn a_synchronous_request_waits_for_no_other() {
        let _alone = ALONE.lock();
        let (begins, begun) = channel();
        let network: Arc<dyn Transport> = Arc::new(Fake(Lane::Requests, move |url: String, transfer: &Transfer| {
            if url == "one/sync" {
                return Turn::Wait { until: Box::new(|_, wake| wake()), then: Box::new(|_| good()) };
            }
            begins.send(()).unwrap();
            silent(transfer)
        }));
        let silent: Vec<_> = (0..8).map(|i| ask(&network, format!("one/{i}"), false)).collect();
        (0..6).for_each(|_| begun.recv_timeout(LONG).unwrap());
        assert!(answered(&ask(&network, "one/sync".into(), true).1));
        assert!(begun.try_recv().is_err());
        drop(silent);
    }

    #[test]
    fn when_all_are_given_up_hardly_any_is_begun() {
        let _alone = ALONE.lock();
        let (begins, begun) = channel();
        let network: Arc<dyn Transport> = Arc::new(Fake(Lane::Requests, move |url: String, _: &Transfer| {
            if url.starts_with("good") {
                return good();
            }
            begins.send(()).unwrap();
            let until = |transfer: &Transfer, wake: Wake| _ = transfer.interrupt_with(move || drop(wake));
            Turn::Wait { until: Box::new(until), then: Box::new(|_| good()) }
        }));
        let asked: Vec<_> = (0..1000).map(|i| ask(&network, format!("view/{i}"), false)).collect();
        (0..6).for_each(|_| begun.recv_timeout(LONG).unwrap());
        asked.iter().for_each(|(ticket, _)| ticket.cancel());
        assert!(answered(&ask(&network, "good/".into(), false).1));
        let more = begun.try_iter().count();
        assert!(more < 100, "{more} were begun");
    }

    #[test]
    fn a_line_is_told_by_the_first_that_found_nobody() {
        let _alone = ALONE.lock();
        let (begins, begun) = channel();
        let network: Arc<dyn Transport> = Arc::new(Fake(Lane::Requests, move |url: String, _: &Transfer| {
            let (begins, off) = (begins.clone(), url.contains("off"));
            let until = move |_: &Transfer, wake: Wake| begins.send((url, wake)).unwrap();
            let then = move |_: &Transfer| if off { Turn::Unreachable("off".into()) } else { good() };
            Turn::Wait { until: Box::new(until), then: Box::new(then) }
        }));
        let wakes = std::cell::RefCell::new(BTreeMap::new());
        let begin = |url: &str| {
            while !wakes.borrow().contains_key(url) {
                wakes.borrow_mut().extend([begun.recv_timeout(LONG).unwrap()]);
            }
        };
        let wake = |url: &str| {
            begin(url);
            let wake: Wake = wakes.borrow_mut().remove(url).unwrap();
            wake();
        };
        let failed = |(_, answers): &(Ticket, Answers)| answers.recv_timeout(LONG).is_ok_and(|answer| answer.is_err());
        // One is asked again before all that were begun have failed.
        let mut dead: Vec<_> = (0..10).map(|i| ask(&network, format!("dead/off{i}"), false)).collect();
        (0..6).for_each(|i| begin(&format!("dead/off{i}")));
        wake("dead/off0");
        assert!(failed(&dead[0]) && dead[6..].iter().all(failed));
        dead.push(ask(&network, "dead/again".into(), false));
        dead.extend((0..6).map(|i| ask(&network, format!("dead/again{i}"), false)));
        for (i, one) in dead.iter().enumerate().take(6).skip(1) {
            wake(&format!("dead/off{i}"));
            assert!(failed(one));
        }
        wake("dead/again");
        for i in 0..6 {
            wake(&format!("dead/again{i}"));
        }
        assert!(dead[10..].iter().all(|(_, answers)| answered(answers)));

        // It answered another meanwhile.
        let some: Vec<_> =
            ["good", "off", "2", "3", "4", "5", "6", "7"].map(|i| ask(&network, format!("some/{i}"), false)).into();
        ["good", "off", "2", "3", "4", "5"].iter().for_each(|i| begin(&format!("some/{i}")));
        wake("some/good");
        assert!(answered(&some[0].1));
        wake("some/off");
        assert!(failed(&some[1]));
        for (i, (_, answers)) in some.iter().enumerate().skip(2) {
            wake(&format!("some/{i}"));
            assert!(answered(answers));
        }
    }

    #[test]
    fn pictures_are_apart_and_only_some_are_in_memory() {
        let _alone = ALONE.lock();
        let (begins, begun) = channel();
        let held = Arc::new(Mutex::new((0, 0)));
        let now = held.clone();
        let pictures: Arc<dyn Transport> = Arc::new(Fake(Lane::Pictures, move |_, transfer: &Transfer| {
            transfer.receive().unwrap();
            let mut held = now.lock().unwrap();
            held.0 += 1;
            held.1 = held.0.max(held.1);
            begins.send(()).unwrap();
            good()
        }));
        // Each keeps its place until the decoder takes it. There are threads for all hosts.
        let (take, taken) = channel::<()>();
        let taken = Arc::new(Mutex::new(taken));
        let _tickets: Vec<_> = (0..30)
            .map(|i| {
                let (ticket, taken, held) = (Ticket::new(None), taken.clone(), held.clone());
                let req = Request { url: format!("host{}/{i}", i % 20), ..Default::default() };
                ticket.start(pictures.clone(), req, false, move |_| {
                    _ = taken.lock().unwrap().recv();
                    held.lock().unwrap().0 -= 1;
                });
                ticket
            })
            .collect();
        (0..BODIES).for_each(|_| begun.recv_timeout(LONG).unwrap());
        let requests: Arc<dyn Transport> = Arc::new(Fake(Lane::Requests, |_, _: &Transfer| good()));
        assert!(answered(&ask(&requests, "host0/data".into(), false).1));
        drop(take);
        (BODIES..30).for_each(|_| begun.recv_timeout(LONG).unwrap());
        assert_eq!(held.lock().unwrap().1, BODIES);
    }
}
