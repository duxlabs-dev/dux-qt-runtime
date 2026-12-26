//! When frames are shown.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub(super) use crate::budget::{Budget, Grid};

#[derive(Default)]
pub(crate) struct Pace {
    gap: Cell<Duration>,
    known: Cell<Duration>,
    /// What the last frame on each set of outputs was drawn for.
    aims: RefCell<BTreeMap<Vec<u32>, Instant>>,
}

impl Pace {
    /// When a frame drawn now is shown, by a window that drew its last one for `last`. No window draws two for the same
    /// refresh, and all that draw for one get the same time, as they share their animations.
    pub fn aim(&self, outputs: &[u32], grid: Grid, last: Option<Instant>, now: Instant) -> Instant {
        let next = grid.next(now);
        let mut aims = self.aims.borrow_mut();
        let ahead = aims.get(outputs).copied().filter(|aim| *aim + grid.refresh / 2 > next);
        let at = match ahead {
            Some(aim) if last == Some(aim) && aim < now + grid.refresh * 2 => aim + grid.refresh,
            Some(aim) => aim,
            None => next,
        };
        aims.insert(outputs.to_vec(), at);
        at
    }

    /// Learns the time between two refreshes where the compositor doesn't say, as a nested one. Two gaps in a row have
    /// to agree: frames come late, and the first after a rest can come early. It can be a multiple, so nothing is
    /// drawn for a time that follows from it.
    pub fn guess(&self, last: Option<Instant>, at: Instant) {
        let gap = last.map_or(Duration::ZERO, |last| at.saturating_duration_since(last));
        let before = self.gap.replace(gap);
        let plausible = Duration::from_millis(2)..Duration::from_millis(50);
        if plausible.contains(&gap) && gap.abs_diff(before) < gap / 8 {
            self.known.set(gap);
        }
    }

    /// Zero until there is a guess.
    pub fn known(&self) -> Duration {
        self.known.get()
    }
}

/// Whether what `changed` last was moving at `then`: a picture may be missing between the two.
pub(super) fn was_moving(changed: Option<Instant>, then: Instant, refresh: Duration) -> bool {
    changed.is_some_and(|at| then.saturating_duration_since(at) < refresh * 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_refresh_is_guessed_from_two_gaps() {
        let (start, pace) = (Instant::now(), Pace::default());
        let mut last = None;
        let told = [0, 3, 9, 15, 27, 33, 900, 906].map(|at| {
            pace.guess(last, start + ms(at));
            last = Some(start + ms(at));
            pace.known().as_millis()
        });
        assert_eq!(told, [0, 0, 0, 6, 6, 6, 6, 6]);
    }

    #[test]
    fn what_rests_is_not_moving() {
        let start = Instant::now();
        let moving = |changed: u64, then| was_moving(Some(start + ms(changed)), start + ms(then), ms(16));
        assert!(moving(0, 16));
        assert!(moving(0, 31));
        assert!(!moving(0, 32));
        assert!(moving(20, 16), "a picture drawn since the call began");
        assert!(!was_moving(None, start, ms(16)));
    }

    #[test]
    fn windows_draw_for_the_same_refresh() {
        let (seen, pace) = (Instant::now(), Pace::default());
        let grid = Grid { seen, refresh: ms(10) };
        let aim = |outputs: &[u32], last: Option<u64>, now| {
            pace.aim(outputs, grid, last.map(|l| seen + ms(l)), seen + ms(now)).duration_since(seen).as_millis()
        };
        assert_eq!(aim(&[1], None, 1), 10);
        assert_eq!(aim(&[1], None, 2), 10);
        // Its frame was taken at once.
        assert_eq!(aim(&[1], Some(10), 3), 20);
        assert_eq!(aim(&[1], Some(10), 4), 20);
        assert_eq!(aim(&[1], Some(20), 11), 30);
        assert_eq!(aim(&[1], Some(20), 12), 30);
        assert_eq!(aim(&[2], None, 12), 20);
        // Never far ahead.
        assert_eq!(aim(&[1], Some(30), 13), 40);
        assert_eq!(aim(&[1], Some(40), 14), 40);
        assert_eq!(aim(&[1], Some(40), 95), 100);
    }
}
