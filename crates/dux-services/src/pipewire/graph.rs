//! A node's part in PipeWire's graph: each time the graph runs, it is woken, looks at its buffers and wakes the nodes
//! that wait for it. The layout of what is shared for that is `struct pw_node_activation`.

use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::{Arc, Mutex, PoisonError};

use rustix::event::{PollFd, PollFlags, poll};

use super::shm::Map;

const STATUS: usize = 0;
const NOT_TRIGGERED: u32 = 0;
const TRIGGERED: u32 = 1;
const AWAKE: u32 = 2;
const FINISHED: u32 = 3;

const FLAGS: usize = 4;
const PENDING_SYNC: u32 = 2;
const RESULT: usize = 8;
const PENDING: usize = 16;
const SIGNAL_TIME: usize = 32;
const AWAKE_TIME: usize = 40;
const FINISH_TIME: usize = 48;
/// 0 up to PipeWire 1.0.
const SERVER_VERSION: usize = 544;

const NEED_DATA: u32 = 1;
const HAVE_DATA: u32 = 2;

const CHUNK_EMPTY: u32 = 2;

pub struct Buffer {
    pub memory: Arc<Map>,
    /// Where in that its chunk is.
    pub chunk: usize,
    pub data: Arc<Map>,
    /// Where in that its samples start.
    pub start: usize,
    pub size: usize,
}

/// One link's end at a port.
pub struct Mix {
    pub port: usize,
    pub id: u32,
    pub io: Option<Map>,
    pub buffers: Vec<Buffer>,
}

/// A node that waits for this one.
pub struct Target {
    pub node: u32,
    pub activation: Map,
    pub wake: OwnedFd,
}

/// What the thread of the graph needs, and the service changes.
#[derive(Default)]
pub struct Graph {
    pub running: bool,
    pub ports: usize,
    pub mixes: Vec<Mix>,
    pub targets: Vec<Target>,
}

fn now() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64
}

fn set_time(activation: &Map, at: usize) {
    if let Some(time) = activation.long(at) {
        time.store(now(), Relaxed);
    }
}

fn change_status(activation: &Map, from: u32, to: u32) -> bool {
    activation.word(STATUS).is_some_and(|status| status.compare_exchange(from, to, AcqRel, Relaxed).is_ok())
}

impl Target {
    /// Wakes it if this was the last one it waited for.
    fn trigger(&self) -> Option<()> {
        if self.activation.word(PENDING)?.fetch_sub(1, AcqRel) != 1 {
            return None;
        }
        if self.activation.word(SERVER_VERSION)?.load(Relaxed) == 0 {
            self.activation.word(STATUS)?.store(TRIGGERED, Release);
        } else if !change_status(&self.activation, NOT_TRIGGERED, TRIGGERED) {
            return None;
        }
        set_time(&self.activation, SIGNAL_TIME);
        _ = rustix::io::write(&self.wake, &1_u64.to_ne_bytes());
        Some(())
    }
}

impl Mix {
    /// The highest sample of the buffer that is there, which is given back.
    fn peak(&self) -> Option<f32> {
        let io = self.io.as_ref()?;
        let (status, buffer) = (io.word(0)?, io.word(4)?);
        if status.load(Acquire) != HAVE_DATA {
            return None;
        }
        let buffer = self.buffers.get(buffer.load(Relaxed) as usize).map(Buffer::peak);
        status.store(NEED_DATA, Release);
        buffer
    }
}

impl Buffer {
    fn peak(&self) -> f32 {
        let field = |at| self.memory.word(self.chunk + at).map_or(0, |field| field.load(Relaxed));
        let (offset, size, flags) = (field(0) as usize, field(4) as usize, field(12));
        if flags & CHUNK_EMPTY != 0 || self.size == 0 {
            return 0.0;
        }
        let offset = offset % self.size;
        let end = offset + size.min(self.size - offset);
        let samples = (offset..end).step_by(4).map_while(|at| self.data.word(self.start + at));
        samples.fold(0.0, |peak, sample| f32::from_bits(sample.load(Relaxed)).abs().max(peak))
    }
}

impl Graph {
    /// The peak of each port, unless it isn't this node's turn or it is paused.
    fn process(&self, activation: &Map) -> Option<Vec<f32>> {
        if !change_status(activation, TRIGGERED, AWAKE) {
            return None;
        }
        set_time(activation, AWAKE_TIME);
        if let Some(flags) = activation.word(FLAGS) {
            flags.fetch_and(!PENDING_SYNC, Relaxed);
        }
        let mut peaks = None;
        if self.running {
            for mix in &self.mixes {
                if let Some(peak) = mix.peak() {
                    let peaks = peaks.get_or_insert_with(|| vec![0.0_f32; self.ports]);
                    if let Some(highest) = peaks.get_mut(mix.port) {
                        *highest = highest.max(peak);
                    }
                }
            }
        }
        if let Some(result) = activation.word(RESULT) {
            result.store(NEED_DATA | HAVE_DATA, Relaxed);
        }
        set_time(activation, FINISH_TIME);
        // The server takes its place if it is removed meanwhile.
        if change_status(activation, AWAKE, FINISHED) {
            for target in &self.targets {
                target.trigger();
            }
        }
        peaks
    }
}

/// The thread that follows the graph, until dropped.
pub struct Follower {
    _stop: UnixStream,
}

impl Follower {
    /// `started` is told the id of the thread. `peaks` returns false for it to end.
    pub fn start(
        graph: Arc<Mutex<Graph>>,
        activation: Map,
        wake: OwnedFd,
        started: impl FnOnce(i32) + Send + 'static,
        peaks: impl Fn(Vec<f32>) -> bool + Send + 'static,
    ) -> io::Result<Self> {
        let (stop, stopped) = UnixStream::pair()?;
        std::thread::Builder::new().name("pipewire-peaks".into()).spawn(move || {
            started(rustix::thread::gettid().as_raw_nonzero().get());
            loop {
                let mut fds = [PollFd::new(&wake, PollFlags::IN), PollFd::new(&stopped, PollFlags::IN)];
                match poll(&mut fds, None) {
                    Err(rustix::io::Errno::INTR) => continue,
                    Err(_) => return,
                    Ok(_) => {}
                }
                let ready = fds.map(|fd| fd.revents());
                if !ready[1].is_empty() || ready[0].intersects(PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL) {
                    return;
                }
                if rustix::io::read(&wake, &mut [0; 8]).is_err() {
                    continue;
                }
                let levels = graph.lock().unwrap_or_else(PoisonError::into_inner).process(&activation);
                if levels.is_some_and(|levels| !peaks(levels)) {
                    return;
                }
            }
        })?;
        Ok(Self { _stop: stop })
    }
}

#[cfg(test)]
mod tests {
    use rustix::fs::{MemfdFlags, ftruncate, memfd_create};

    use super::*;

    /// A mapping of new memory, and the numbers in it.
    fn memory(words: &[(usize, u32)]) -> Map {
        let fd = memfd_create("test", MemfdFlags::CLOEXEC).unwrap();
        ftruncate(&fd, 4096).unwrap();
        let map = Map::new(&fd, 0, 4096).unwrap();
        words.iter().for_each(|(at, word)| map.word(*at).unwrap().store(*word, Relaxed));
        map
    }

    fn word(map: &Map, at: usize) -> u32 {
        map.word(at).unwrap().load(Relaxed)
    }

    fn mix(samples: &[f32], chunk: [u32; 4]) -> Mix {
        let mut words: Vec<_> = samples.iter().enumerate().map(|(n, sample)| (64 + n * 4, sample.to_bits())).collect();
        words.extend(chunk.iter().enumerate().map(|(n, field)| (n * 4, *field)));
        let memory = Arc::new(memory(&words));
        let buffer = Buffer { memory: memory.clone(), chunk: 0, data: memory, start: 64, size: 64 };
        Mix { port: 1, id: 0, io: Some(self::memory(&[(0, HAVE_DATA), (4, 0)])), buffers: vec![buffer] }
    }

    fn target(server_version: u32, status: u32, pending: u32) -> Target {
        let activation = memory(&[(STATUS, status), (PENDING, pending), (SERVER_VERSION, server_version)]);
        let wake = rustix::event::eventfd(0, rustix::event::EventfdFlags::NONBLOCK).unwrap();
        Target { node: 5, activation, wake }
    }

    fn was_woken(target: &Target) -> bool {
        rustix::io::read(&target.wake, &mut [0; 8]).is_ok()
    }

    #[test]
    fn peaks_are_taken_and_the_next_are_woken() {
        let graph = Graph {
            running: true,
            ports: 2,
            mixes: vec![mix(&[0.25, -0.5, 0.125, 9.0], [0, 12, 4, 0])],
            targets: vec![target(0, FINISHED, 1), target(1, NOT_TRIGGERED, 1), target(1, FINISHED, 1), target(0, 0, 2)],
        };
        let own = memory(&[(STATUS, TRIGGERED), (FLAGS, 3)]);
        assert_eq!(graph.process(&own), Some(vec![0.0, 0.5]));
        assert_eq!((word(&own, STATUS), word(&own, FLAGS), word(&own, RESULT)), (FINISHED, 1, 3));
        assert_eq!(word(graph.mixes[0].io.as_ref().unwrap(), 0), NEED_DATA);
        // The third had its turn already, and the fourth waits for another one.
        assert_eq!(graph.targets.iter().map(was_woken).collect::<Vec<_>>(), [true, true, false, false]);
        assert_eq!(word(&graph.targets[3].activation, PENDING), 1);

        // It isn't its turn.
        assert_eq!(graph.process(&own), None);
        assert_eq!(word(&graph.targets[3].activation, PENDING), 1);
        // There is no new buffer.
        own.word(STATUS).unwrap().store(TRIGGERED, Relaxed);
        assert_eq!(graph.process(&own), None);
        assert!(was_woken(&graph.targets[3]));
    }

    #[test]
    fn chunks_may_be_anything() {
        let samples = [0.25, -0.5, 0.125, 0.75];
        let peak = |chunk| mix(&samples, chunk).peak();
        assert_eq!(peak([8, 4, 4, 0]), Some(0.125));
        assert_eq!(peak([0, 16, 4, CHUNK_EMPTY]), Some(0.0));
        assert_eq!(peak([0, 0, 0, 0]), Some(0.0));
        assert_eq!(peak([64 + 12, u32::MAX, 4, 0]), Some(0.75));
        // Not aligned.
        assert_eq!(peak([1, 8, 4, 0]), Some(0.0));
        let mut other = mix(&samples, [0, 16, 4, 0]);
        other.io.as_ref().unwrap().word(4).unwrap().store(u32::MAX, Relaxed);
        assert_eq!(other.peak(), None);
        other.io = None;
        assert_eq!(other.peak(), None);
    }

    #[test]
    fn a_paused_node_still_wakes_the_next() {
        let graph = Graph { targets: vec![target(1, NOT_TRIGGERED, 1)], ..Default::default() };
        assert_eq!(graph.process(&memory(&[(STATUS, TRIGGERED)])), None);
        assert!(was_woken(&graph.targets[0]));
    }
}
