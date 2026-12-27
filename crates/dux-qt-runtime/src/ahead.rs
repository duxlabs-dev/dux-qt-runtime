//! Starts font discovery and desktop entry reads while the config is being compiled.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dux_services::Waker;
use dux_services::desktop::DesktopEntries;
use dux_services::env::Env;
use dux_services::log::Logger;

use crate::hands::Hands;

/// Starts finding the default font at the first document that likely shows text, and says whether that has begun.
/// A root that imports an app's modules counts, as its window is in another file. Text it misses asks on demand.
pub fn fonts(text: &str) -> bool {
    static START: std::sync::Once = std::sync::Once::new();
    if !START.is_completed()
        && ["Text", "Label", "Button", "font", "text:", "import qs."].iter().any(|name| text.contains(name))
    {
        START.call_once(dux_rune::text::warm_up);
    }
    START.is_completed()
}

pub struct Ahead {
    env: Env,
    logger: Logger,
    waker: Waker,
    /// What reads the documents.
    pub hands: Hands,
    /// Spares the search once they are being read.
    started: AtomicBool,
    state: Mutex<State>,
}

enum State {
    Idle,
    Started(Box<DesktopEntries>),
    Taken,
}

impl Ahead {
    pub fn new(env: &Env, logger: &Logger, waker: Waker, hands: Hands) -> Self {
        Self {
            env: env.clone(),
            logger: logger.clone(),
            waker,
            hands,
            started: AtomicBool::new(false),
            state: Mutex::new(State::Idle),
        }
    }

    fn start(&self) -> DesktopEntries {
        DesktopEntries::start(&self.env, &self.logger, self.waker.clone())
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the text of a document is the first to name them. Then `begin` is to be called.
    pub fn read(&self, text: &str) -> bool {
        fonts(text);
        !self.started.load(Ordering::Relaxed)
            && text.contains("DesktopEntries")
            && !self.started.swap(true, Ordering::Relaxed)
    }

    /// Makes a thread, which can take long while a driver is being loaded.
    pub fn begin(&self) {
        let mut state = self.lock();
        if matches!(*state, State::Idle) {
            *state = State::Started(self.start().into());
        }
    }

    /// The entries, for whoever comes first.
    pub fn take(&self) -> DesktopEntries {
        self.started.store(true, Ordering::Relaxed);
        let state = std::mem::replace(&mut *self.lock(), State::Taken);
        match state {
            State::Started(entries) => *entries,
            _ => self.start(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_once_and_only_when_named() {
        let dir = tempfile::tempdir().unwrap();
        let env =
            Env::default().with("XDG_DATA_HOME", dir.path().to_str().unwrap()).with("XDG_DATA_DIRS", "/nonexistent");
        let ahead = || Ahead::new(&env, &Logger::default(), dux_services::service::noop_waker(), Hands::new(0, || {}));
        let started = |a: &Ahead| matches!(*a.lock(), State::Started(_));
        let read = |a: &Ahead, text| {
            if a.read(text) {
                a.begin()
            }
        };
        let a = ahead();
        read(&a, "import Quickshell\nScope {}");
        assert!(!started(&a));
        read(&a, "property var apps: DesktopEntries.applications");
        assert!(started(&a));
        a.take();
        read(&a, "DesktopEntries");
        assert!(!started(&a));
        // Nothing named them before, as in code that is made at run time.
        ahead().take().wait();
    }
}
