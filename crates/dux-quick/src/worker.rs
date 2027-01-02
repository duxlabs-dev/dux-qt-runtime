//! Only the reply crosses threads. QML handles stay on the receiving engine.
use dux_engine::{Engine, Obj, WeakObj};
use dux_scene::Waker;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::ThreadId;
use std::time::Duration;

type Job = Box<dyn FnOnce() + Send>;
struct Jobs {
    waiting: VecDeque<Job>,
    threads: usize,
    /// One of the threads waits for its first job.
    ready: bool,
}
static JOBS: Mutex<Jobs> = Mutex::new(Jobs { waiting: VecDeque::new(), threads: 0, ready: false });
static CAME: Condvar = Condvar::new();

/// Makes a thread for the first job ahead, as making one takes long while a graphics driver is being loaded.
pub fn ready() {
    let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    if jobs.threads == 0 && std::thread::Builder::new().name("quick-worker".into()).spawn(wait).is_ok() {
        jobs.threads = 1;
        jobs.ready = true;
    }
}

/// Not for ever: many programs have nothing to do for it.
fn wait() {
    let jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    let came = CAME.wait_timeout_while(jobs, Duration::from_secs(5), |jobs| jobs.ready);
    came.unwrap_or_else(PoisonError::into_inner).0.ready = false;
    work();
}

/// Whether this is a thread that may wait for the others.
pub fn is_one() -> bool {
    std::thread::current().name() == Some("quick-worker")
}

/// Runs a job on one of a few threads, which end when nothing is left to do.
pub fn submit(job: impl FnOnce() + Send + 'static) {
    if let Err((_, job)) = schedule(Box::new(job)) {
        // Callers without a failure channel must still see completion.
        job();
    }
}

/// A caller with an error channel can avoid doing I/O on the engine thread.
pub fn try_submit(job: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    schedule(Box::new(job)).map_err(|(error, _)| error)
}

fn schedule(job: Job) -> Result<(), (std::io::Error, Job)> {
    let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
    enqueue(&mut jobs, job, || std::thread::Builder::new().name("quick-worker".into()).spawn(work).map(drop))
}
fn enqueue(
    jobs: &mut Jobs,
    job: Job,
    spawn: impl FnOnce() -> std::io::Result<()>,
) -> Result<(), (std::io::Error, Job)> {
    if std::mem::take(&mut jobs.ready) {
        CAME.notify_one();
    } else if jobs.threads < 3 {
        match spawn() {
            Ok(()) => jobs.threads += 1,
            Err(error) if jobs.threads == 0 => return Err((error, job)),
            Err(_) => {}
        }
    }
    jobs.waiting.push_back(job);
    Ok(())
}

#[test]
fn no_worker_must_release_the_reply() {
    let mut jobs = Jobs { threads: 0, waiting: VecDeque::new(), ready: false };
    let (tx, rx) = mpsc::channel::<()>();
    assert!(enqueue(&mut jobs, Box::new(move || drop(tx)), || Err(std::io::Error::other("no thread"))).is_err());
    assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Disconnected));
}
fn work() {
    loop {
        let job = {
            let mut jobs = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(job) = jobs.waiting.pop_front() else {
                jobs.threads -= 1;
                return;
            };
            job
        };
        // One that panics must not take the thread's place with it.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
    }
}

type Reply = Box<dyn FnOnce(&Engine) + Send>;
struct Inbox {
    tx: mpsc::Sender<Reply>,
    rx: mpsc::Receiver<Reply>,
    id: u64,
}
impl Drop for Inbox {
    fn drop(&mut self) {
        let mut engines = engines();
        engines.retain(|e| e.id != self.id);
        let thread = std::thread::current().id();
        if engines.iter().all(|e| e.thread != thread) {
            drop(engines);
            questions(thread);
        }
    }
}

#[derive(Clone)]
struct Listening {
    id: u64,
    thread: ThreadId,
    wake: Waker,
}
static ENGINES: Mutex<Vec<Listening>> = Mutex::new(Vec::new());
fn engines() -> MutexGuard<'static, Vec<Listening>> {
    ENGINES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Apart from the replies: an engine that waits for a worker answers them, and must not run anything else then.
static QUESTIONS: Mutex<Vec<(ThreadId, Reply)>> = Mutex::new(Vec::new());
fn questions(thread: ThreadId) -> Vec<Reply> {
    let mut all = QUESTIONS.lock().unwrap_or_else(PoisonError::into_inner);
    all.extract_if(.., |(asked, _)| *asked == thread).map(|(_, question)| question).collect()
}
fn answer(e: &Engine) {
    for question in questions(std::thread::current().id()) {
        question(e);
    }
}

/// What the newest engine says, for a worker that can't go on without it. Nothing on the engine's own thread.
/// `question` runs no code of the program.
pub(crate) fn ask<T: Send + 'static>(question: impl FnOnce(&Engine) -> T + Send + 'static) -> Option<T> {
    ask_one(|_| true, question)
}

fn ask_one<T: Send + 'static>(
    which: impl Fn(&Listening) -> bool,
    question: impl FnOnce(&Engine) -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    let engine = {
        // Held until the question is there, which an engine that ends takes with it.
        let engines = engines();
        let engine = engines.iter().rfind(|e| which(e)).cloned().filter(|e| e.thread != std::thread::current().id())?;
        let question: Reply = Box::new(move |e| _ = tx.send(question(e)));
        QUESTIONS.lock().unwrap_or_else(PoisonError::into_inner).push((engine.thread, question));
        engine
    };
    (engine.wake)();
    rx.recv_timeout(Duration::from_secs(10)).ok()
}

/// Waits for a worker on the engine's thread. All workers may themselves wait for an answer of [`ask`] meanwhile.
pub fn wait_for<T>(e: &Engine, rx: &mpsc::Receiver<T>) -> Option<T> {
    loop {
        answer(e);
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok(result) => return Some(result),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}
fn drain(e: &Engine) {
    answer(e);
    if let Some(inbox) = e.provided::<Inbox>() {
        for f in inbox.rx.try_iter() {
            let weak = e.downgrade();
            e.later(move || {
                if let Some(e) = weak.upgrade() {
                    f(&e)
                }
            });
        }
    }
}

fn inbox(e: &Engine) -> mpsc::Sender<Reply> {
    let inbox = e.provided_or(|| {
        e.on_poll(drain);
        let (tx, rx) = mpsc::channel();
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        engines().push(Listening { id, thread: std::thread::current().id(), wake: e.waker() });
        Inbox { tx, rx, id }
    });
    inbox.tx.clone()
}

/// Of a reply that never comes, as when its job panicked: what waits for it must not stay for ever.
struct Unanswered<T: 'static> {
    wake: dux_scene::Waker,
    answered: bool,
    tx: mpsc::Sender<Reply>,
    id: u64,
    what: std::marker::PhantomData<fn(T)>,
}
impl<T> Drop for Unanswered<T> {
    fn drop(&mut self) {
        let id = self.id;
        if !self.answered && self.tx.send(Box::new(move |e| drop(take::<T>(e, id)))).is_ok() {
            (self.wake)();
        }
    }
}
fn take<T: 'static>(e: &Engine, id: u64) -> Option<Callback<T>> {
    e.provided::<Pending<T>>()?.0.borrow_mut().remove(&id)
}

type Callback<T> = Box<dyn FnOnce(T)>;
struct Pending<T>(RefCell<HashMap<u64, Callback<T>>>);
pub fn reply<T: Send + 'static>(o: &Obj, apply: impl FnOnce(&Obj, T) + 'static) -> impl FnOnce(T) + Send + 'static {
    let w = o.downgrade();
    reply_to_engine(o.engine(), move |result| {
        if let Some(o) = w.upgrade() {
            apply(&o, result)
        }
    })
}

pub(crate) fn reply_to_engine<T: Send + 'static>(
    e: &Engine,
    apply: impl FnOnce(T) + 'static,
) -> impl FnOnce(T) + Send + 'static {
    let tx = inbox(e);
    let wake = e.waker();
    let id = e.next_id();
    e.provided_or(|| Pending::<T>(RefCell::default())).0.borrow_mut().insert(id, Box::new(apply));
    let pending = Unanswered::<T> { tx, wake, answered: false, id, what: std::marker::PhantomData };
    move |result| {
        let mut pending = pending;
        pending.answered = true;
        if pending
            .tx
            .send(Box::new(move |e| {
                if let Some(f) = take(e, id) {
                    f(result)
                }
            }))
            .is_ok()
        {
            (pending.wake)();
        }
    }
}

struct Targets(RefCell<HashMap<u64, WeakObj>>);
/// Tells an object of things from another thread, as often as there are any.
pub struct Target {
    tx: mpsc::Sender<Reply>,
    wake: Waker,
    id: u64,
}
pub fn target(o: &Obj) -> Target {
    let e = o.engine();
    let id = e.next_id();
    e.provided_or(|| Targets(RefCell::default())).0.borrow_mut().insert(id, o.downgrade());
    Target { tx: inbox(e), wake: e.waker(), id }
}
impl Target {
    pub fn post(&self, f: impl FnOnce(&Obj) + Send + 'static) {
        let id = self.id;
        let find = move |e: &Engine| e.provided::<Targets>()?.0.borrow().get(&id)?.upgrade();
        let sent = self.tx.send(Box::new(move |e| {
            if let Some(o) = find(e) {
                f(&o)
            }
        }));
        if sent.is_ok() {
            (self.wake)()
        }
    }
}
impl Drop for Target {
    fn drop(&mut self) {
        let id = self.id;
        _ = self.tx.send(Box::new(move |e| {
            if let Some(targets) = e.provided::<Targets>() {
                targets.0.borrow_mut().remove(&id);
            }
        }));
    }
}

#[cfg(test)]
fn engine() -> Engine {
    struct Empty;
    impl dux_engine::Source for Empty {
        fn unit(&self, url: &str) -> Result<std::sync::Arc<dux_qml::unit::Unit>, Vec<dux_engine::Error>> {
            Err(vec![dux_engine::Error::new(url.to_string())])
        }
    }
    Engine::new(Empty)
}

#[test]
fn an_engine_that_waits_answers_the_workers() {
    let e = engine();
    inbox(&e);
    let here = std::thread::current().id();
    let mine = move |e: &Listening| e.thread == here;
    let (told, answers) = mpsc::channel();
    let (tx, rx) = mpsc::channel();
    // More than there are workers, before the one that is waited for.
    for i in 0..5 {
        let told = told.clone();
        submit(move || told.send(ask_one(mine, move |_| i)).unwrap());
    }
    submit(move || tx.send(()).unwrap());
    let start = std::time::Instant::now();
    assert_eq!(wait_for(&e, &rx), Some(()));
    let mut heard: Vec<_> = (0..5).map(|_| wait_for(&e, &answers).unwrap()).collect();
    heard.sort();
    assert_eq!(heard, (0..5).map(Some).collect::<Vec<_>>());

    submit(move || told.send(ask_one(mine, |_| 5)).unwrap());
    while QUESTIONS.lock().unwrap().iter().all(|(asked, _)| *asked != here) {
        std::thread::yield_now();
    }
    e.shut_down();
    drop(e);
    assert_eq!(answers.recv(), Ok(None), "nobody is left to answer");
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn forgets_what_is_never_answered() {
    let e = engine();
    let (wake, woken) = std::sync::mpsc::channel();
    e.set_waker(std::sync::Arc::new(move || wake.send(()).unwrap()));
    let o = crate::fixture::Root(Obj::of(&e, &dux_engine::builtin::QT_OBJECT));
    let waiting = || e.provided::<Pending<u8>>().unwrap().0.borrow().len();
    let heard = std::rc::Rc::new(std::cell::Cell::new(0));
    let to = heard.clone();
    let answer = reply(&o, move |_, n: u8| to.set(n));
    drop(reply(&o, |_, _: u8| unreachable!()));
    assert_eq!(waiting(), 2);
    assert!(woken.try_recv().is_ok(), "dropping the reply must wake an idle engine");
    e.poll();
    assert_eq!(waiting(), 1);
    answer(7);
    assert_eq!(woken.try_iter().count(), 1);
    e.poll();
    assert_eq!((waiting(), heard.get()), (0, 7));
}

#[test]
fn a_long_decode_queue_stays_on_the_workers() {
    let mut jobs = Jobs { threads: 3, waiting: VecDeque::new(), ready: false };
    for _ in 0..1500 {
        assert!(enqueue(&mut jobs, Box::new(|| {}), || unreachable!()).is_ok());
    }
    assert_eq!(jobs.waiting.len(), 1500);
}

#[test]
fn the_thread_that_waits_takes_the_first_job() {
    let mut jobs = Jobs { threads: 1, waiting: VecDeque::new(), ready: true };
    assert!(enqueue(&mut jobs, Box::new(|| {}), || unreachable!()).is_ok());
    assert_eq!((jobs.threads, jobs.waiting.len(), jobs.ready), (1, 1, false));
    assert!(enqueue(&mut jobs, Box::new(|| {}), || Ok(())).is_ok());
    assert_eq!((jobs.threads, jobs.waiting.len()), (2, 2));
}
