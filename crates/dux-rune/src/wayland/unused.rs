//! Lets go of the GPU in a process that is to stay small, once all its windows were still for a while. A driver has 10 MB
//! or more of the GPU's memory for each that draws, whatever it draws, and what Rune takes is in large pieces.

use std::cell::Cell;
use std::sync::Weak;
use std::time::{Duration, Instant};

use super::RunePlatform;

/// How long all has to be still first. To draw again takes some 20 ms more then.
const CALM: Duration = Duration::from_secs(10);
/// And at most: what draws again soon after isn't worth it.
const RESTLESS: Duration = Duration::from_secs(640);
/// Without it for as long as this was worth it.
const WORTH: Duration = Duration::from_secs(60);

pub(super) struct Unused {
    calm: Cell<Duration>,
    at: Cell<Option<Instant>>,
    since: Cell<Option<Instant>>,
}

impl Default for Unused {
    fn default() -> Self {
        Self { calm: Cell::new(CALM), at: Cell::default(), since: Cell::default() }
    }
}

impl RunePlatform {
    /// To call when there is nothing to do. Says when to ask again.
    pub(super) fn rest_the_gpu(&self, now: Instant) -> Option<Instant> {
        // Without one there is only our own memory, and little of that goes.
        if !crate::small::has_gpu() || !self.draw.has_gpu() {
            return None;
        }
        let u = &self.unused;
        if let Some(since) = u.since.take() {
            let soon = now.duration_since(since) < WORTH;
            u.calm.set(if soon { (u.calm.get() * 4).min(RESTLESS) } else { CALM });
        }
        if !self.needs_no_gpu() {
            u.at.set(None);
            return None;
        }
        let at = u.at.get().unwrap_or(now + u.calm.get());
        if at > now {
            u.at.set(Some(at));
            return Some(at);
        }
        u.at.set(None);
        u.since.set(Some(now));
        self.let_gpu_go();
        None
    }

    /// A video that is paused has its picture nowhere else, and it can be wanted again in a window that is hidden now. So
    /// does a layer that is to stay as it is.
    fn needs_no_gpu(&self) -> bool {
        self.windows().iter().all(|w| w.needs_no_gpu()) && !self.draw.has_pictures_to_lose()
    }

    /// Lets go of the GPU if all windows can do without it, until something is to be drawn.
    #[doc(hidden)]
    pub fn let_gpu_go(&self) -> bool {
        let can = self.needs_no_gpu();
        if can {
            self.desk.captures.forget_exporter();
            self.videos.borrow().iter().filter_map(Weak::upgrade).for_each(|v| v.let_go());
            self.draw.let_go();
            self.windows().iter().for_each(|w| w.outlives_the_gpu(self.draw.times_lost()));
        }
        can
    }
}
