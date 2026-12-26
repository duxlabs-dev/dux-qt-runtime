//! Waking the loop from other threads.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, ThreadId};

use rustix::event::{EventfdFlags, eventfd};
use rustix::fd::{AsFd, BorrowedFd, OwnedFd};

pub(crate) struct Wake {
    /// `None` where the process is out of descriptors.
    fd: Option<OwnedFd>,
    /// Woken and not yet served: further wakes add nothing.
    pending: AtomicBool,
    /// The one that waits. It looks at `pending` before it does, so its own wakes need no descriptor.
    home: ThreadId,
}

impl Default for Wake {
    fn default() -> Self {
        Self {
            fd: eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).ok(),
            pending: AtomicBool::new(false),
            home: thread::current().id(),
        }
    }
}

impl Wake {
    pub fn waker(self: &Arc<Self>) -> dux_scene::Waker {
        let wake = self.clone();
        Arc::new(move || wake.wake())
    }

    pub fn wake(&self) {
        if !self.pending.swap(true, Ordering::AcqRel)
            && thread::current().id() != self.home
            && let Some(fd) = &self.fd
        {
            // It can only fail full, which wakes as well.
            _ = rustix::io::write(fd, &1u64.to_ne_bytes());
        }
    }

    /// Whether someone called since the last time. Taken ahead of serving, so that a wake meanwhile leads to another.
    pub fn take(&self) -> bool {
        self.pending.swap(false, Ordering::AcqRel)
    }

    // Drain only on readiness. A worker can finish its write after the loop already took its wake.
    pub fn drain(&self) {
        if let Some(fd) = &self.fd {
            _ = rustix::io::read(fd, &mut [0u8; 8]);
        }
    }

    pub fn is_pending(&self) -> bool {
        self.pending.load(Ordering::Acquire)
    }

    pub fn fd(&self) -> Option<BorrowedFd<'_>> {
        self.fd.as_ref().map(AsFd::as_fd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(wake: &Wake) -> bool {
        rustix::io::read(wake.fd().unwrap(), &mut [0u8; 8]).is_ok()
    }

    #[test]
    fn only_other_threads_need_the_descriptor() {
        let wake = Arc::new(Wake::default());
        wake.wake();
        assert!(wake.is_pending() && !written(&wake));
        assert!(wake.take() && !wake.take());
        let waker = wake.waker();
        thread::spawn(move || waker()).join().unwrap();
        assert!(wake.take() && written(&wake));
        let waker = wake.waker();
        thread::spawn(move || waker()).join().unwrap();
        wake.drain();
        assert!(wake.take() && !written(&wake));
    }
}
