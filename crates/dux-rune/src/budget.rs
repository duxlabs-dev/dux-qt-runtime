//! Scheduling background creation around surface presentation.
use std::time::{Duration, Instant};

/// The refreshes of a screen: the time of one, and between two.
#[derive(Clone, Copy)]
pub(crate) struct Grid {
    pub seen: Instant,
    pub refresh: Duration,
}

impl Grid {
    pub(crate) fn next(self, now: Instant) -> Instant {
        // Centuries fit, and a remainder of 128 bits takes long.
        let nanos = |d: Duration| d.as_nanos() as u64;
        let step = nanos(self.refresh);
        now + Duration::from_nanos(step - nanos(now.saturating_duration_since(self.seen)) % step)
    }
}

/// Reserve the previous frame's drawing cost until the next refresh.
/// Once a full period goes by without drawing, don't let a slow frame
/// indefinitely starve asynchronous Loaders in an otherwise idle window.
#[derive(Default)]
pub(crate) struct Budget {
    last: Option<(Instant, Duration)>,
    waiting_since: Option<Instant>,
}

/// Without a frame for this long nothing moves.
const STILL: Duration = Duration::from_millis(50);

/// How long input may wait for idle work.
pub(crate) const IDLE_SLICE: Duration = Duration::from_millis(2);

/// Between two pictures, where the system doesn't say.
pub(crate) const REFRESH: Duration = Duration::from_nanos(16_666_667);

impl Budget {
    /// When nothing moves any more, if no other frame is drawn.
    pub fn still(&self) -> Option<Instant> {
        self.last.map(|(end, _)| end + STILL)
    }

    pub fn drew(&mut self, start: Instant, end: Instant) {
        self.last = Some((end, end.saturating_duration_since(start)));
    }

    /// A slow frame from before the next loader began doesn't count towards its wait.
    pub fn nothing_loads(&mut self) {
        self.waiting_since = None;
    }

    pub fn until(&mut self, now: Instant, grid: Grid) -> (Instant, Instant) {
        let next = grid.next(now);
        let cost = self
            .last
            .filter(|(end, _)| now.saturating_duration_since(*end) < grid.refresh)
            .map_or(Duration::ZERO, |(_, cost)| cost);
        let spare = (next - now).saturating_sub(cost);
        if spare >= LEAST {
            self.waiting_since = None;
            return (now + spare, next);
        }
        let since = self.waiting_since.get_or_insert(now);
        if now.duration_since(*since) < grid.refresh * 2 {
            return (now + spare, next);
        }
        self.waiting_since = None;
        (now + LEAST, next)
    }

    /// Gives background work the time that is left, and says when to ask again.
    #[cfg(any(target_os = "macos", windows, all(target_os = "linux", feature = "x11")))]
    pub fn spare(
        &mut self,
        app: &mut dyn dux_scene::App,
        busy: &mut bool,
        grid: impl FnOnce(Instant) -> Option<Grid>,
    ) -> Option<Instant> {
        let mut retry = None;
        if !app.has_incubators() {
            self.nothing_loads();
        } else {
            let now = Instant::now();
            let grid = grid(now).unwrap_or(Grid { seen: now, refresh: REFRESH });
            let (until, next) = self.until(now, grid);
            let stop = stop(now, until, app.deadline());
            if stop > now {
                app.incubate_until(stop);
                *busy = true;
            }
            if app.has_incubators() {
                retry = Some(next);
            }
        }
        if *busy || retry.is_some() {
            return retry;
        }
        let now = Instant::now();
        let still = self.still();
        if still.is_some_and(|at| at <= now) {
            // Short, for input to be heard in between.
            return app.idle(now + IDLE_SLICE).then_some(now);
        }
        if app.idle(now) { still } else { None }
    }
}

/// What background work gets even while events wait: code that asks for the next turn in every turn may wait for that work.
const LEAST: Duration = Duration::from_millis(1);

/// When background work that may go on `until` then has to stop for an event that is `due`.
pub(crate) fn stop(now: Instant, until: Instant, due: Option<Instant>) -> Instant {
    due.map_or(until, |d| d.max(now + LEAST).min(until))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_events_leave_background_work_some_time() {
        let now = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(stop(now, now + ms(8), None), now + ms(8));
        assert_eq!(stop(now, now + ms(8), Some(now + ms(5))), now + ms(5));
        assert_eq!(stop(now, now + ms(8), Some(now)), now + LEAST);
        assert_eq!(stop(now, now, Some(now)), now);
    }

    #[test]
    fn a_spinner_that_takes_a_whole_refresh_still_lets_its_loader_finish() {
        let seen = Instant::now();
        let grid = Grid { seen, refresh: REFRESH };
        let mut budget = Budget::default();
        let mut slices = 0;
        for frame in 1..=12 {
            let now = seen + REFRESH * frame;
            budget.drew(now - REFRESH, now);
            let (until, retry) = budget.until(now, grid);
            assert_eq!(retry, now + REFRESH);
            if until > now {
                assert_eq!(until - now, LEAST);
                slices += 1;
            }
        }
        assert!((2..12).contains(&slices));
    }

    #[test]
    fn a_loader_that_begins_later_waits_for_its_own_slow_frames() {
        let seen = Instant::now();
        let grid = Grid { seen, refresh: REFRESH };
        let mut budget = Budget::default();
        let slow = |budget: &mut Budget, frame: u32| {
            let now = seen + REFRESH * frame;
            budget.drew(now - REFRESH, now);
            budget.until(now, grid).0 > now
        };
        assert!(!slow(&mut budget, 1));
        budget.nothing_loads();
        assert!(!slow(&mut budget, 100));
        assert!(!slow(&mut budget, 101));
        assert!(slow(&mut budget, 102));
    }

    #[test]
    fn incubation_reserves_draw_time_at_144_hz() {
        let seen = Instant::now();
        let ms = Duration::from_millis;
        let grid = Grid { seen, refresh: Duration::from_nanos(6_944_444) };
        let mut budget = Budget::default();
        budget.drew(seen, seen + ms(2));
        let (until, retry) = budget.until(seen + ms(2), grid);
        assert_eq!(until - seen, grid.refresh - ms(2));
        assert_eq!(retry, seen + grid.refresh);
        assert_eq!(budget.until(seen + ms(6), grid).0, seen + ms(6));
        budget.drew(seen, seen + ms(9));
        assert_eq!(budget.until(seen + ms(9), grid).0, seen + ms(9));
        assert!(budget.until(seen + ms(17), grid).0 > seen + ms(17));
    }
}
