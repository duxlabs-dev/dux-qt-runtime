//! A buffer that keeps the newest items, looked up by how recent they are.
//!
//! Ported from src/core/ringbuf.hpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::VecDeque;

#[derive(Debug)]
pub struct RingBuffer<T> {
    items: VecDeque<T>,
    capacity: usize,
}

impl<T> RingBuffer<T> {
    pub fn new(capacity: usize) -> Self {
        Self { items: VecDeque::new(), capacity }
    }

    /// Adds an item at index 0, dropping the oldest one of a full buffer.
    pub fn push(&mut self, item: T) {
        if self.items.len() >= self.capacity {
            self.items.pop_back();
        }
        if self.capacity > 0 {
            self.items.push_front(item);
        }
    }

    pub fn get(&self, index: usize) -> Option<&T> {
        self.items.get(index)
    }

    /// From the oldest item to the newest.
    pub fn drain_oldest(&mut self) -> impl Iterator<Item = T> + '_ {
        self.items.drain(..).rev()
    }
}

impl<T: PartialEq> RingBuffer<T> {
    pub fn index_of(&self, item: &T) -> Option<usize> {
        self.items.iter().position(|i| i == item)
    }
}

// Ported from src/core/test/ringbuf.cpp.
#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;

    #[test]
    fn fill() {
        let counter = Rc::new(());
        let count = || Rc::strong_count(&counter) - 1;
        let mut ring = RingBuffer::new(3);

        for i in 1..=3 {
            ring.push((i, counter.clone()));
        }
        let ids = |ring: &RingBuffer<(i32, Rc<()>)>| (0..3).map(|i| ring.get(i).map(|v| v.0)).collect::<Vec<_>>();
        assert_eq!((count(), ring.items.len()), (3, 3));
        assert_eq!(ids(&ring), [Some(3), Some(2), Some(1)]);

        ring.push((4, counter.clone()));
        assert_eq!((count(), ring.items.len()), (3, 3));
        assert_eq!(ids(&ring), [Some(4), Some(3), Some(2)]);

        ring.push((5, counter.clone()));
        ring.push((6, counter.clone()));
        assert_eq!((count(), ring.items.len()), (3, 3));
        assert_eq!(ids(&ring), [Some(6), Some(5), Some(4)]);

        ring.drain_oldest().for_each(drop);
        assert_eq!((count(), ring.items.len()), (0, 0));
    }

    #[test]
    fn lookup() {
        let mut ring = RingBuffer::new(3);
        (1..=3).for_each(|i| ring.push(i));
        assert_eq!([3, 2, 1].map(|i| ring.index_of(&i)), [Some(0), Some(1), Some(2)]);
        ring.push(4);
        assert_eq!([4, 3, 2, 1].map(|i| ring.index_of(&i)), [Some(0), Some(1), Some(2), None]);
    }

    #[test]
    fn no_capacity_keeps_nothing() {
        let mut ring = RingBuffer::new(0);
        ring.push(1);
        assert!(ring.get(0).is_none());
    }
}
