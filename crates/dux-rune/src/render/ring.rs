//! Buffers that are written anew for each frame, in memory that the processor and the GPU share. Through the queue the
//! same takes a copy, barriers and commands of its own.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, PoisonError};

use rune_gpu as gpu;

use crate::gpu::Gpu;

/// Bytes that hold most frames.
const LEAST: u64 = 64 << 10;
/// As many as frames can be on their way to the screen, and the one being written.
const MOST: usize = 4;
/// Bytes of a buffer that stays while nothing moves. The first frames of a popup would wait for the kernel to map new
/// ones.
const KEPT: u64 = 512 << 10;

pub(super) struct Ring {
    /// What the last frame was written into.
    pub now: gpu::Buffer,
    /// What was written and not submitted yet.
    held: RefCell<Vec<gpu::Buffer>>,
    /// Those the GPU is done with, mapped again.
    back: Arc<Mutex<Vec<gpu::Buffer>>>,
}

fn make(g: &Gpu, size: u64) -> gpu::Buffer {
    g.device.create_buffer(&gpu::BufferDescriptor {
        label: Some("dux frame"),
        size,
        usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::MAP_WRITE,
        mapped_at_creation: true,
    })
}

impl Ring {
    pub fn new(g: &Gpu) -> Self {
        let now = make(g, LEAST);
        Self { back: Arc::new(Mutex::new(vec![now.clone()])), now, held: RefCell::default() }
    }

    /// Puts `parts` one after the other into [`Ring::now`]. [`Ring::sent`] has to follow.
    pub fn write(&mut self, g: &Gpu, parts: &[&[u8]]) {
        let need = parts.iter().map(|p| p.len() as u64).sum::<u64>();
        self.now = self.free(need).unwrap_or_else(|| make(g, need.next_power_of_two().max(LEAST)));
        // It fails once the GPU is lost, which then draws nothing.
        if need > 0
            && let Ok(mut to) = self.now.get_mapped_range_mut(..need)
        {
            let mut at = 0;
            for p in parts {
                to.slice(at..at + p.len()).copy_from_slice(p);
                at += p.len();
            }
        }
        self.now.unmap();
        self.held.borrow_mut().push(self.now.clone());
    }

    /// One that is large enough. Smaller ones go: the next frames need as much.
    fn free(&self, need: u64) -> Option<gpu::Buffer> {
        let mut back = self.back.lock().unwrap_or_else(PoisonError::into_inner);
        back.retain(|b| b.size() >= need);
        back.pop()
    }

    /// The frames that draw from what was written are submitted.
    pub fn sent(&self, g: &Gpu) {
        let held = self.held.take();
        if held.is_empty() {
            return;
        }
        for buffer in held {
            let (back, same) = (self.back.clone(), buffer.clone());
            buffer.map_async(gpu::MapMode::Write, .., move |mapped| {
                let mut back = back.lock().unwrap_or_else(PoisonError::into_inner);
                if mapped.is_ok() && back.len() < MOST {
                    back.push(same);
                }
            });
        }
        // Takes back what the frames before used, each soon after its end. Rune keeps few of the memories for commands
        // when several frames end at once, and a popup's first ones have no older image to wait for.
        _ = g.device.poll(gpu::PollType::Poll);
    }

    /// Nothing moves any more.
    pub fn rest(&self) {
        self.back.lock().unwrap_or_else(PoisonError::into_inner).retain(|b| b.size() <= KEPT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::{PATIENCE, finish};

    #[test]
    fn a_rest_leaves_what_the_next_popup_draws_from() {
        let off = crate::Offscreen::default();
        off.with(|p| {
            let g = &p.gpu;
            let mut ring = Ring::new(g);
            let mut draw = |bytes: u64| {
                ring.write(g, &[&vec![1; bytes as usize]]);
                ring.sent(g);
                finish(&g.device, PATIENCE).unwrap();
                ring.rest();
                (ring.now.clone(), ring.back.lock().unwrap().len())
            };
            let (first, _) = draw(KEPT - 1);
            let (second, back) = draw(KEPT - 1);
            assert!(first == second && back == 1);
            // Large ones go.
            assert_eq!(draw(KEPT + 1).1, 0);
        })
        .unwrap();
    }
}
