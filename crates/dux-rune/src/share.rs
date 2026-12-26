//! Work of one paint that several threads share.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::thread;

/// As many more as are of use beside what else runs.
const OTHERS: usize = 3;

/// Has `work` take the numbers below `n` one after the other, here and on up to `others` more threads at a time.
pub(crate) fn share<T: Send>(
    n: usize,
    others: usize,
    work: impl Fn(&mut dyn Iterator<Item = usize>) -> T + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let work = || work(&mut std::iter::from_fn(|| Some(next.fetch_add(1, Relaxed)).filter(|i| *i < n)));
    thread::scope(|s| {
        // One that doesn't start leaves its share to the others.
        let others: Vec<_> = (0..others.min(OTHERS).min(n.saturating_sub(1)))
            .filter_map(|_| thread::Builder::new().name("paint".into()).spawn_scoped(s, work).ok())
            .collect();
        let mut all = vec![work()];
        all.extend(others.into_iter().map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))));
        all
    })
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn everything_is_done_once() {
        for (n, others) in [(0, 0), (0, 9), (1, 9), (500, 0), (500, 9)] {
            let mut done = share(n, others, |all| all.collect::<Vec<_>>()).concat();
            done.sort_unstable();
            assert!(done.into_iter().eq(0..n));
        }
    }
}
