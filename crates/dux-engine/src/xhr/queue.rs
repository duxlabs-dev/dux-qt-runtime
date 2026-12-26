//! XHR and image traffic share admission, including across worker engines.
//! A busy origin must not occupy threads waiting for a connection.
use super::{Request, Response, Transport};
use crate::{Obj, WeakObj, builtin};
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering::Relaxed},
};

const PER_HOST: usize = 6;
const WORKERS: usize = 12;

/// Cancellation shared with a single active transport.
#[derive(Default)]
pub struct Transfer {
    cancelled: AtomicBool,
    interrupt: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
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
    fn cancel(&self) {
        if self.cancelled.swap(true, Relaxed) {
            return;
        }
        let stop = self.interrupt.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(stop) = stop {
            stop();
        }
        let mut queue = POOL.lock().unwrap_or_else(PoisonError::into_inner);
        let job =
            queue.waiting.iter().position(|j| std::ptr::eq(&*j.transfer, self)).and_then(|i| queue.waiting.remove(i));
        // Releasing a reply can invoke the host waker.
        drop(queue);
        drop(job);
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
        let host = network.host(&req);
        let job = Job { host, transfer: self.transfer.clone(), network, req, done: Box::new(done) };
        let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
        if pool.workers < WORKERS && pool.available(&job.host) {
            match std::thread::Builder::new().name("qml-request".into()).spawn(work) {
                Ok(_) => pool.workers += 1,
                Err(e) if pool.workers == 0 => {
                    drop(pool);
                    (job.done)(Err(e.to_string()));
                    return;
                }
                Err(_) => {}
            }
        }
        if sync { pool.waiting.push_front(job) } else { pool.waiting.push_back(job) }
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
    host: String,
    transfer: Arc<Transfer>,
    network: Arc<dyn Transport>,
    req: Request,
    done: Box<dyn FnOnce(Result<Response, String>) + Send>,
}
struct Pool {
    waiting: VecDeque<Job>,
    active: Vec<String>,
    workers: usize,
}
static POOL: Mutex<Pool> = Mutex::new(Pool { waiting: VecDeque::new(), active: Vec::new(), workers: 0 });
impl Pool {
    fn available(&self, host: &str) -> bool {
        self.active.iter().filter(|h| *h == host).count() < PER_HOST
    }
}

fn work() {
    let mut previous: Option<String> = None;
    loop {
        let Job { host, transfer, network, req, done } = {
            let mut pool = POOL.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(last) = previous.take()
                && let Some(i) = pool.active.iter().position(|h| *h == last)
            {
                pool.active.swap_remove(i);
            }
            let Some(i) = pool.waiting.iter().position(|j| pool.available(&j.host)) else {
                pool.workers -= 1;
                return;
            };
            let job = pool.waiting.remove(i).unwrap();
            pool.active.push(job.host.clone());
            job
        };
        previous = Some(host);
        let _ = catch_unwind(AssertUnwindSafe(move || {
            if transfer.cancelled() {
                return;
            }
            let result = catch_unwind(AssertUnwindSafe(|| network.transfer(req, &transfer)))
                .unwrap_or_else(|_| Err("The transport panicked".into()));
            if !transfer.cancelled() {
                done(result)
            }
        }));
    }
}
