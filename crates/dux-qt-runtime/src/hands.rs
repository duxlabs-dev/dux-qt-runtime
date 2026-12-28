//! Threads that are there before the graphics driver is loaded.
//!
//! While glibc maps and relocates a library, it holds a lock that making a thread takes as well. A driver can bring a
//! whole compiler, so whoever makes a thread meanwhile waits for milliseconds. Giving work to one that is there
//! doesn't.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

type Job = Box<dyn FnOnce() + Send>;

/// Each of them does one job. Those without any end with this.
pub struct Hands(Arc<Shared>);

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    jobs: VecDeque<Job>,
    /// How many more jobs there are threads for.
    free: usize,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self) {
        loop {
            let mut state = self.lock();
            let job = loop {
                if let Some(job) = state.jobs.pop_front() {
                    break job;
                }
                if state.free == 0 {
                    return;
                }
                state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
            };
            drop(state);
            job();
        }
    }
}

/// Each thread makes the next, as the main thread has enough to do. When that fails, the others do its job.
fn start(shared: Arc<Shared>, threads: usize, first: Job) -> io::Result<()> {
    make(move || {
        if threads > 1 {
            _ = start(shared.clone(), threads - 1, Box::new(|| {}));
        }
        first();
        shared.work();
    })
}

/// Deeply nested sources need more than the usual two megabytes.
pub fn make(job: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new().name("qml".into()).stack_size(16 << 20).spawn(job).map(drop)
}

impl Hands {
    /// One of the threads does `first` before it takes a job.
    pub fn new(threads: usize, first: impl FnOnce() + Send + 'static) -> Self {
        let state = Mutex::new(State { jobs: VecDeque::new(), free: threads });
        let shared = Arc::new(Shared { state, changed: Condvar::new() });
        if threads > 0 && start(shared.clone(), threads, Box::new(first)).is_err() {
            shared.lock().free = 0;
        }
        Self(shared)
    }

    /// On one of these, or on a new thread once each has had its job.
    pub fn run(&self, job: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let mut state = self.0.lock();
        if state.free == 0 {
            drop(state);
            return make(job);
        }
        state.free -= 1;
        state.jobs.push_back(Box::new(job));
        // The last one leaves nothing to wait for.
        if state.free == 0 {
            self.0.changed.notify_all()
        } else {
            self.0.changed.notify_one()
        }
        Ok(())
    }

    /// Ends those without a job.
    pub fn enough(&self) {
        self.0.lock().free = 0;
        self.0.changed.notify_all();
    }
}

impl Drop for Hands {
    fn drop(&mut self) {
        self.enough();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    fn gone(shared: &Arc<Shared>) -> bool {
        let end = std::time::Instant::now() + LONG;
        while Arc::strong_count(shared) > 1 && std::time::Instant::now() < end {
            thread::sleep(Duration::from_millis(1));
        }
        Arc::strong_count(shared) == 1
    }

    #[test]
    fn more_jobs_than_threads_all_run_and_none_waits_for_another() {
        let hands = Hands::new(2, || {});
        let (tell, told) = mpsc::channel();
        let all = Arc::new(std::sync::Barrier::new(5));
        for i in 0..4 {
            let (tell, all) = (tell.clone(), all.clone());
            hands
                .run(move || {
                    all.wait();
                    tell.send(i).unwrap();
                })
                .unwrap();
        }
        all.wait();
        let mut done: Vec<_> = (0..4).map(|_| told.recv_timeout(LONG).unwrap()).collect();
        done.sort_unstable();
        assert_eq!(done, [0, 1, 2, 3]);
        assert!(gone(&hands.0), "nobody waits for a job that can't come");
    }

    #[test]
    fn those_without_a_job_end() {
        let hands = Hands::new(3, || {});
        hands.run(|| {}).unwrap();
        hands.enough();
        assert!(gone(&hands.0));
        let (tell, told) = mpsc::channel();
        hands.run(move || tell.send(()).unwrap()).unwrap();
        assert!(told.recv_timeout(LONG).is_ok(), "a later job gets a thread of its own");
    }
}
