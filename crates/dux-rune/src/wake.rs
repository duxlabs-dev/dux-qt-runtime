//! How other threads wake the event loop of rune-window.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use rune_window::event_loop::EventLoopProxy;

/// What the proxy carries. The reason is in the shared state.
#[derive(Debug)]
pub(crate) struct Wake;

#[derive(Default)]
pub(crate) struct WakeState {
    pub proxy: Mutex<Option<EventLoopProxy<Wake>>>,
    /// Woken and not yet served: further wakes add nothing.
    pub pending: AtomicBool,
}

impl WakeState {
    pub fn wake(&self) {
        if !self.pending.swap(true, Ordering::AcqRel)
            && let Some(p) = &*self.proxy.lock().unwrap_or_else(|e| e.into_inner())
        {
            // A closed loop has nothing left to wake.
            let _ = p.send_event(Wake);
        }
    }
}
