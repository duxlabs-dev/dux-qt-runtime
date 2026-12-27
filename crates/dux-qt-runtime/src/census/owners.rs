//! Who holds the heap. A random sample of the allocations is remembered with their backtraces until they are freed, and
//! all are counted. What C libraries allocate isn't seen.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::backtrace::Backtrace;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// An allocation is remembered with a chance of its size to this, or always.
const PERIOD: usize = 4 << 10;
/// How many functions name an owner.
const DEPTH: usize = 12;

struct Sampled;

#[global_allocator]
static ALLOCATOR: Sampled = Sampled;

struct Sample {
    /// The bytes it stands for.
    bytes: usize,
    size: usize,
    from: Backtrace,
}

/// The samples take memory themselves, about as much as the shell.
static ON: AtomicBool = AtomicBool::new(false);
static SAMPLES: Mutex<Option<HashMap<usize, Sample>>> = Mutex::new(None);
/// A bit for each place a sample may be at, so that few frees have to look.
static MAYBE: [AtomicU64; 1 << 12] = [const { AtomicU64::new(0) }; 1 << 12];

/// All that is allocated: how many, their bytes, and those with what glibc puts around them.
static COUNT: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicUsize = AtomicUsize::new(0);
static TAKEN: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static RANDOM: Cell<u64> = const { Cell::new(1) };
    /// Within the sampling, which allocates itself.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn bit(at: usize) -> (&'static AtomicU64, u64) {
    let hash = (at as u64 >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 46;
    (&MAYBE[(hash >> 6) as usize], 1 << (hash & 63))
}

fn aside(f: impl FnOnce()) {
    // A thread that ends has no such place any more, and isn't sampled.
    _ = BUSY.try_with(|busy| {
        if !busy.replace(true) {
            f();
            busy.set(false);
        }
    });
}

/// A header of eight bytes, in steps of sixteen.
fn chunk(size: usize) -> usize {
    ((size + 8).next_multiple_of(16)).max(32)
}

/// At fixed distances it would be the same one each time round a loop.
fn due(random: &Cell<u64>, size: usize) -> bool {
    let next = random.get().wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
    random.set(next);
    next >> (64 - PERIOD.ilog2()) < size as u64
}

fn made(at: usize, size: usize) {
    if at == 0 {
        return;
    }
    COUNT.fetch_add(1, Ordering::Relaxed);
    ASKED.fetch_add(size, Ordering::Relaxed);
    TAKEN.fetch_add(chunk(size), Ordering::Relaxed);
    if ON.load(Ordering::Relaxed) && RANDOM.try_with(|random| due(random, size)) == Ok(true) {
        aside(|| {
            let sample = Sample { bytes: size.max(PERIOD), size, from: Backtrace::force_capture() };
            let old = {
                let mut all = SAMPLES.lock().unwrap_or_else(PoisonError::into_inner);
                let (word, mask) = bit(at);
                word.fetch_or(mask, Ordering::Relaxed);
                all.get_or_insert_default().insert(at, sample)
            };
            drop(old);
        });
    }
}

fn gone(at: usize, size: usize) {
    COUNT.fetch_sub(1, Ordering::Relaxed);
    ASKED.fetch_sub(size, Ordering::Relaxed);
    TAKEN.fetch_sub(chunk(size), Ordering::Relaxed);
    let (word, mask) = bit(at);
    if word.load(Ordering::Relaxed) & mask != 0 {
        aside(|| {
            let old = SAMPLES.lock().unwrap_or_else(PoisonError::into_inner).as_mut().and_then(|all| all.remove(&at));
            drop(old);
        });
    }
}

// SAFETY: everything is passed on to the system's allocator as it came.
unsafe impl GlobalAlloc for Sampled {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller keeps to the same contract.
        let at = unsafe { System.alloc(layout) };
        made(at.addr(), layout.size());
        at
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as above.
        let at = unsafe { System.alloc_zeroed(layout) };
        made(at.addr(), layout.size());
        at
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        gone(at.addr(), layout.size());
        // SAFETY: as above.
        unsafe { System.dealloc(at, layout) }
    }
    unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        gone(at.addr(), layout.size());
        // SAFETY: as above.
        let new = unsafe { System.realloc(at, layout, size) };
        // If it failed, the old one is lost to the sums.
        made(new.addr(), size);
        new
    }
}

pub fn start() {
    ON.store(true, Ordering::Relaxed);
}

/// How many allocations there are, the bytes asked for, and those they take. With the sampling on, its own as well.
pub fn sums() -> [usize; 3] {
    [&COUNT, &ASKED, &TAKEN].map(|n| n.load(Ordering::Relaxed))
}

/// The bytes by size of the allocation and the innermost functions of ours that asked for it.
pub fn owners() -> BTreeMap<String, usize> {
    let mut all = BTreeMap::new();
    aside(|| {
        let samples = SAMPLES.lock().unwrap_or_else(PoisonError::into_inner);
        for s in samples.iter().flat_map(HashMap::values) {
            *all.entry(format!("{}|{}", s.size, owner(&s.from.to_string()))).or_default() += s.bytes;
        }
    });
    all
}

/// Our functions in a backtrace, innermost first. With line tables the names have no crate, but the files do.
fn owner(trace: &str) -> String {
    let mut shown: Vec<String> = Vec::new();
    let mut name = "";
    for line in trace.lines().map(str::trim_start) {
        if shown.len() == DEPTH {
            break;
        }
        if let Some(at) = line.strip_prefix("at ") {
            let ours = at.split_once("crates/").or_else(|| at.split_once("vendor/")).map(|(_, file)| file);
            if let Some(file) = ours.filter(|f| f.contains("/src/") && !f.contains("/census/")) {
                shown.push(format!("{name} {}", file.replace("/src/", "/")));
            }
        } else if let Some((number, n)) = line.split_once(": ")
            && number.parse::<u32>().is_ok()
        {
            name = n.rsplit_once("::h").map_or(n, |(name, _)| name);
            let bare = name.trim_start_matches(['<', '&']);
            let ours = ["dux_", "psychoscript", "rune_", "wayland_"].iter().any(|c| bare.starts_with(c));
            if ours && !name.contains("::census::") {
                shown.push(name.into());
            }
        }
    }
    if shown.is_empty() { "others".into() } else { shown.join(" < ") }
}

#[test]
fn finds_who_holds_it() {
    start();
    let held = vec![1u8; 40 << 20];
    let find = || owners().values().any(|n| *n >= 40 << 20);
    assert!(find());
    drop(held);
    assert!(!find());
}

#[test]
fn takes_both_of_a_pair() {
    let random = Cell::new(1);
    let mut counts = [0; 2];
    for _ in 0..10_000 {
        for n in &mut counts {
            *n += u32::from(due(&random, PERIOD / 2));
        }
    }
    assert!(counts.iter().all(|n| (4700..5300).contains(n)), "{counts:?}");
    assert!(due(&random, PERIOD) && !due(&random, 0));
}
