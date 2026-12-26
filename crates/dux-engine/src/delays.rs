//! Seeded timing perturbations for fixed walks. Each site has its own
//! sequence so an extra frame does not change all future incubation cuts.
use crate::Engine;
use std::cell::{Cell, RefCell};
use std::time::Duration;

thread_local! {
    static SEED: Cell<u64> = Cell::new(std::env::var("DUX_TEST_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or_default());
    static COUNTS: [Cell<u64>; 4] = Default::default();
}

#[derive(Clone, Copy)]
pub enum Site {
    Font,
    Frame,
    Posted,
    Slice,
}

fn sample(seed: u64, site: Site, n: u64) -> u64 {
    let mut x = seed ^ ((site as u64) << 60) ^ n.wrapping_mul(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn next(site: Site) -> Option<u64> {
    let seed = SEED.get();
    if seed == 0 {
        return None;
    }
    COUNTS.with(|counts| {
        let c = &counts[site as usize];
        c.set(c.get() + 1);
        Some(sample(seed, site, c.get()))
    })
}

pub fn pause(site: Site) {
    let Some(x) = next(site) else { return };
    let ms = match site {
        Site::Font => x % 27,
        Site::Frame if x % 13 == 0 => 10 + x % 43,
        _ => return,
    };
    std::thread::sleep(Duration::from_millis(ms));
}

type Poll = fn(&Engine);
#[derive(Default)]
struct Held(RefCell<Vec<Poll>>);

// Delay one inbox without holding up timers or unrelated services. Leave
// messages in the queue so a subsequent wake cannot overtake the first.
pub(crate) fn hold(e: &Engine, drain: Poll) -> bool {
    // The JS job queue is part of every turn, even in an empty engine.
    // Holding it would invent a timer when no service is running.
    if std::ptr::fn_addr_eq(drain, crate::js::Js::poll_job as Poll) {
        return false;
    }
    let Some(x) = next(Site::Posted) else { return false };
    let held = e.provided_or(Held::default);
    if held.0.borrow().iter().any(|&f| std::ptr::fn_addr_eq(f, drain)) {
        return true;
    }
    // Bound the number of extra wakes even when the application is idle.
    if e.turns() >= 250 || x % 23 != 0 {
        return false;
    }
    defer(e, drain, Duration::from_millis(20 + x % 301));
    true
}

fn defer(e: &Engine, drain: Poll, delay: Duration) {
    let held = e.provided_or(Held::default);
    held.0.borrow_mut().push(drain);
    e.after_with_engine(delay, move |e| {
        held.0.borrow_mut().retain(|&f| !std::ptr::fn_addr_eq(f, drain));
        drain(e);
    });
}

pub(crate) fn slice() -> Cell<usize> {
    Cell::new(next(Site::Slice).map_or(usize::MAX, |x| 2 + (x % 41) as usize))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn idle_turns_never_schedule_service_delays() {
        let saved = SEED.replace(1);
        let engine = Engine::new(crate::engine::tests::Empty);
        for _ in 0..250 {
            engine.poll();
            assert!(engine.next_due().is_none());
        }
        SEED.set(saved);
        engine.shut_down();
    }

    #[test]
    fn delayed_inbox_is_released_once() {
        let engine = Engine::new(crate::engine::tests::Empty);
        let calls = engine.provided_or(Cell::<usize>::default);
        defer(
            &engine,
            |e| {
                assert!(e.provided::<Held>().unwrap().0.borrow().is_empty());
                let n = e.provided::<Cell<usize>>().unwrap();
                n.set(n.get() + 1);
            },
            Duration::ZERO,
        );
        assert_eq!(calls.get(), 0);
        engine.poll();
        engine.poll();
        assert_eq!(calls.get(), 1);
        engine.shut_down();
    }

    #[test]
    fn repeatable_independent_streams() {
        let sequence = |seed, site| (1..=16).map(|n| sample(seed, site, n)).collect::<Vec<_>>();
        let first = sequence(1, Site::Font);
        assert_ne!(first, sequence(1, Site::Frame));
        assert_ne!(first, sequence(2, Site::Font));
        assert_eq!(first, sequence(1, Site::Font));
    }
}
