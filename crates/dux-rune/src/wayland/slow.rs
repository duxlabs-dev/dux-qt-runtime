//! Tells of turns of the event loop that keep frames waiting, with `DUX_SLOW_TURNS` set to a number of milliseconds.
use std::cell::Cell;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustix::time::{ClockId, clock_gettime};

pub(super) struct SlowTurns(Option<Turn>);

struct Turn {
    limit: Duration,
    /// By the clock, and what this thread had of a processor.
    began: Cell<(Instant, Duration)>,
    drawing: Cell<Duration>,
}

impl SlowTurns {
    pub fn asked() -> Self {
        let limit = std::env::var("DUX_SLOW_TURNS").ok().and_then(|ms| ms.parse::<f64>().ok());
        let limit = limit.and_then(|ms| Duration::try_from_secs_f64(ms / 1000.0).ok());
        Self(limit.map(|limit| Turn { limit, began: Cell::new(now()), drawing: Cell::default() }))
    }

    pub fn drew(&self, since: Instant) {
        if let Some(t) = &self.0 {
            t.drawing.set(t.drawing.get() + since.elapsed());
        }
    }

    pub fn ends(&self) {
        let Some(t) = &self.0 else { return };
        let ((wall, worked), (began, before)) = (now(), t.began.get());
        let took = wall - began;
        if took > t.limit {
            let ms = |d: Duration| d.as_secs_f64() * 1000.0;
            let (work, draw) = (ms(worked.saturating_sub(before)), ms(t.drawing.get()));
            let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
            eprintln!("dux-turn at={at:.3} ms={:.1} processor={work:.1} drawing={draw:.1}", ms(took));
        }
    }

    pub fn begins(&self) {
        if let Some(t) = &self.0 {
            t.began.set(now());
            t.drawing.take();
        }
    }
}

fn now() -> (Instant, Duration) {
    let t = clock_gettime(ClockId::ThreadCPUTime);
    (Instant::now(), Duration::new(t.tv_sec as u64, t.tv_nsec as u32))
}
