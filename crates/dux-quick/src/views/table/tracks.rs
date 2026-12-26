//! A track not yet measured uses the mean of those seen. Prefix corrections
//! keep a large, mostly unseen model independent of its row count.
use std::{collections::BTreeMap, ops::Range};
#[derive(Default, Clone, PartialEq)]
pub(super) struct Tracks {
    pub count: usize,
    pub gap: f64,
    pub explicit: BTreeMap<usize, f64>,
    pub implicit: BTreeMap<usize, f64>,
    pub resolved: BTreeMap<usize, f64>,
    pub order: BTreeMap<usize, usize>,
    prefix: Vec<(usize, f64)>,
    estimate: f64,
}
impl Tracks {
    pub fn clear(&mut self) {
        self.implicit.clear();
        self.resolved.clear();
        self.prefix.clear();
    }
    pub fn visual(&self, i: usize) -> usize {
        self.order.iter().find_map(|(&k, &v)| (v == i).then_some(k)).unwrap_or(i)
    }
    pub fn logical(&self, i: usize) -> usize {
        self.order.get(&i).copied().unwrap_or(i)
    }
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from >= self.count || to >= self.count || from == to {
            return;
        }
        let saved = self.logical(from);
        if from < to {
            for i in from..to {
                self.order.insert(i, self.logical(i + 1));
            }
        } else {
            for i in (to + 1..=from).rev() {
                self.order.insert(i, self.logical(i - 1));
            }
        }
        self.order.insert(to, saved);
    }
    pub fn build(&mut self) {
        self.prefix.clear();
        let mut total = 0.;
        let mut measured = 0;
        for (&index, &size) in self.resolved.range(..self.count) {
            if size > 0. {
                total += size;
                measured += 1
            }
            self.prefix.push((index, total + self.gap * measured as f64));
        }
        self.estimate = if measured > 0 { total / measured as f64 } else { 50. };
    }
    pub fn start(&self, i: usize) -> f64 {
        let n = self.prefix.partition_point(|&(j, _)| j < i);
        let before = if n == 0 { 0. } else { self.prefix[n - 1].1 };
        before + (i - n) as f64 * (self.estimate + self.gap)
    }
    pub fn size(&self, i: usize) -> f64 {
        self.resolved.get(&i).copied().unwrap_or(self.estimate)
    }
    pub fn extent(&self) -> f64 {
        (self.start(self.count) - self.gap).max(0.)
    }
    fn first(&self, x: f64) -> usize {
        let (mut lo, mut hi) = (0, self.count);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.start(mid) + self.size(mid) <= x { lo = mid + 1 } else { hi = mid }
        }
        lo
    }
    pub fn at(&self, x: f64, include_spacing: bool) -> Option<usize> {
        let i = self.first(x);
        if i == self.count || x < 0. {
            return None;
        }
        if x >= self.start(i) {
            return Some(i);
        }
        if !include_spacing {
            return None;
        }
        Some(if x < self.start(i) - self.gap / 2. { i.saturating_sub(1) } else { i })
    }
    pub fn range(&self, x: f64, w: f64) -> Range<usize> {
        if w <= 0. {
            return 0..0;
        }
        let first = self.first(x);
        let mut end = first;
        while end < self.count && self.start(end) < x + w {
            end += 1
        }
        first..end
    }
}
#[test]
fn sparse() {
    let mut a = Tracks { count: 10_000_000, gap: 2., ..Tracks::default() };
    a.resolved.extend([(0, 10.), (1, 0.), (2, 20.)]);
    a.build();
    assert_eq!(a.at(11., false), None);
    assert_eq!(a.at(12., false), Some(2));
    assert_eq!(a.range(a.start(8_000_000), 30.), 8_000_000..8_000_002);
    assert_eq!(a.extent(), 169_999_981.);
}
