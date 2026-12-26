//! The CPU clock the [`Clock::ThreadCpu`](crate::Clock::ThreadCpu) budgets use, public for hosts that time threads too.
//!
//! The CPU time a thread has used: time the OS scheduled it, not time it waited for a core, slept or blocked. A busy
//! machine stretches wall-clock time; a thread's CPU time only grows while the thread runs.
//!
//! [`ThreadClock::current`] takes the calling thread's clock; [`ThreadClock::now`] reads it from any thread, for
//! instance a host timing another thread's slice. [`ThreadClock::current_now`] reads the calling thread's own CPU time
//! directly without duplicating or allocating a cross-thread handle.
//!
//! - Linux and Android: `clock_gettime` on the thread's CPU clock (`Linux MAKE_THREAD_CPUCLOCK` for cross-thread clocks;
//!   `CLOCK_THREAD_CPUTIME_ID` directly for `current_now`). Once the kernel has released an ended thread the clock is
//!   gone and reads as zero. On Linux that is a moment after `join` returns (longer on a busy machine); until then the
//!   clock reads the thread's own final time. The clock names the thread by its id, which the kernel only resolves
//!   among the threads of this process: a new thread of this process given the same id (after the ids wrap around at
//!   `pid_max`) would be read instead.
//! - Apple platforms: `thread_info(THREAD_BASIC_INFO)`, user and system time, to the microsecond. Cross-thread clocks
//!   hold their own send right to the thread's port (`mach_thread_self`, released on drop), so once the thread has
//!   ended its name is a dead name that reads as zero, and can't be reused for another port while a clock holds it.
//!   `current_now` reads through `pthread_mach_thread_np(pthread_self())` with no send-right acquisition or release,
//!   and is safe across `fork()`.
//! - Windows: `GetThreadTimes`, kernel and user time in 100 ns units. Cross-thread clocks duplicate a real handle to
//!   the thread (closed when the last clone is dropped, keeping the thread's identity; reads as zero once ended).
//!   `current_now` passes `GetCurrentThread()`'s pseudo-handle directly with no handle duplication, wait, close, or
//!   heap allocation.
//! - Elsewhere (wasm, ...): monotonic wall-clock time since the first reading (`Some(...)`), which is what there is.
//!
//! Linux and Android use safe nix APIs. Apple and Windows use native thread handles.

#![deny(unsafe_op_in_unsafe_fn)]

use std::time::Duration;

/// A thread's CPU clock: taken on the thread, read from any thread.
#[derive(Clone, Debug)]
#[cfg_attr(not(any(target_vendor = "apple", windows)), derive(Copy))]
pub struct ThreadClock(sys::Handle);

impl ThreadClock {
    /// The calling thread's clock.
    pub fn current() -> ThreadClock {
        ThreadClock(sys::current())
    }

    /// CPU time (user + system) the thread has used; zero once it has ended and the OS has released it. On Linux a
    /// joined thread's clock reads its final time for a moment after `join` returns (see the module docs).
    pub fn now(&self) -> Duration {
        sys::now(&self.0)
    }

    /// CPU time (user + system) the calling thread has used, without allocating or duplicating a cross-thread handle.
    /// Returns `None` if the OS clock call fails. On platforms without a thread CPU clock (such as wasm32), returns
    /// `Some` with monotonic wall-clock time since the first reading.
    pub fn current_now() -> Option<Duration> {
        #[cfg(feature = "test-clock")]
        if let Some(now) = crate::time::fake::cpu() {
            return Some(now);
        }
        sys::current_now()
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod sys {
    use std::time::Duration;

    use nix::{time::ClockId, unistd::gettid};

    pub type Handle = ClockId;

    pub fn current() -> Handle {
        // Linux MAKE_THREAD_CPUCLOCK(tid, CPUCLOCK_SCHED). The low three
        // bits select a thread (4) and its scheduler CPU clock (2).
        ClockId::from_raw((!gettid().as_raw() << 3) | 6)
    }

    pub fn now(clock: &Handle) -> Duration {
        clock.now().map(Duration::from).unwrap_or_default()
    }

    pub fn current_now() -> Option<Duration> {
        ClockId::CLOCK_THREAD_CPUTIME_ID
            .now()
            .ok()
            .map(Duration::from)
    }
}

#[cfg(target_vendor = "apple")]
#[allow(deprecated)] // libc marks the mach bindings deprecated in favour of the mach2 crate, which has the same calls.
mod sys {
    use std::time::Duration;

    // SAFETY: these declarations match libSystem Mach port routines for task-local port names.
    // The safe ones only give out the names of the calling thread and of its task, which is set before `main`.
    unsafe extern "C" {
        safe static mach_task_self_: libc::mach_port_t;
        safe fn mach_thread_self() -> libc::mach_port_t;
        safe fn pthread_self() -> libc::pthread_t;
        fn mach_port_mod_refs(
            task: libc::mach_port_t,
            name: libc::mach_port_t,
            right: libc::c_uint,
            delta: libc::c_int,
        ) -> libc::kern_return_t;
        fn mach_port_deallocate(
            task: libc::mach_port_t,
            name: libc::mach_port_t,
        ) -> libc::kern_return_t;
    }

    const MACH_PORT_NULL: libc::mach_port_t = 0;
    const MACH_PORT_RIGHT_SEND: libc::c_uint = 0;
    const MACH_PORT_RIGHT_DEAD_NAME: libc::c_uint = 4;

    /// A thread's port name with one user reference this handle owns: a send right while the thread lives, a dead
    /// name once it has ended. Holding it keeps the name from naming another port.
    #[derive(Debug)]
    pub struct Handle(libc::mach_port_t);

    impl Clone for Handle {
        fn clone(&self) -> Self {
            // Another reference, of whichever right the name is now: the clone's drop gives back only its own.
            for right in [MACH_PORT_RIGHT_SEND, MACH_PORT_RIGHT_DEAD_NAME] {
                if self.0 != MACH_PORT_NULL
                    // SAFETY: adds one user reference to a name this task holds; it fails if the name isn't that right.
                    && unsafe { mach_port_mod_refs(mach_task_self_, self.0, right, 1) } == libc::KERN_SUCCESS
                {
                    return Handle(self.0);
                }
            }
            Handle(MACH_PORT_NULL)
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            if self.0 != MACH_PORT_NULL {
                // SAFETY: gives back the one user reference this handle owns, of a send right or a dead name.
                unsafe { mach_port_deallocate(mach_task_self_, self.0) };
            }
        }
    }

    pub fn current() -> Handle {
        Handle(mach_thread_self())
    }

    fn read(port: libc::mach_port_t) -> Option<Duration> {
        let zero = libc::time_value_t {
            seconds: 0,
            microseconds: 0,
        };
        let mut info = libc::thread_basic_info {
            user_time: zero,
            system_time: zero,
            cpu_usage: 0,
            policy: 0,
            run_state: 0,
            flags: 0,
            suspend_count: 0,
            sleep_time: 0,
        };
        let mut count = libc::THREAD_BASIC_INFO_COUNT;
        // SAFETY: `info` and `count` are valid out pointers, `count` the size of `info` in words. A dead name (the
        // thread ended) or the null name fails, and reads as `None`.
        let kr = unsafe {
            libc::thread_info(
                port,
                libc::THREAD_BASIC_INFO as libc::thread_flavor_t,
                &mut info as *mut libc::thread_basic_info as libc::thread_info_t,
                &mut count,
            )
        };
        if kr != libc::KERN_SUCCESS {
            return None;
        }
        let micros = |t: libc::time_value_t| {
            u64::try_from(t.seconds)
                .ok()?
                .checked_mul(1_000_000)?
                .checked_add(u64::try_from(t.microseconds).ok()?)
        };
        let total_us = micros(info.user_time)?.checked_add(micros(info.system_time)?)?;
        Some(Duration::from_micros(total_us))
    }

    pub fn now(thread: &Handle) -> Duration {
        read(thread.0).unwrap_or(Duration::ZERO)
    }

    pub fn current_now() -> Option<Duration> {
        // SAFETY: the calling thread's own Mach port, which needs no send-right release and caches nothing across `fork()`.
        let port = unsafe { libc::pthread_mach_thread_np(pthread_self()) };
        read(port)
    }
}

#[cfg(windows)]
mod sys {
    use std::os::windows::io::{AsHandle, BorrowedHandle, OwnedHandle};
    use std::sync::Arc;
    use std::time::Duration;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    const WAIT_OBJECT_0: u32 = 0;

    // SAFETY: the Win32 system ABI, where `BorrowedHandle` is a handle and a reference a pointer that isn't null.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        /// A pseudo-handle, of whichever thread uses it.
        safe fn GetCurrentThread() -> BorrowedHandle<'static>;
        safe fn WaitForSingleObject(handle: BorrowedHandle<'_>, millis: u32) -> u32;
        safe fn GetThreadTimes(
            thread: BorrowedHandle<'_>,
            creation: &mut FileTime,
            exit: &mut FileTime,
            kernel: &mut FileTime,
            user: &mut FileTime,
        ) -> i32;
    }

    pub type Handle = Option<Arc<OwnedHandle>>;

    pub fn current() -> Handle {
        GetCurrentThread().try_clone_to_owned().ok().map(Arc::new)
    }

    fn times(thread: BorrowedHandle<'_>) -> Option<Duration> {
        let (mut creation, mut exit, mut kernel, mut user) = Default::default();
        if GetThreadTimes(thread, &mut creation, &mut exit, &mut kernel, &mut user) == 0 {
            return None;
        }
        filetime_duration(kernel, user)
    }

    fn filetime_duration(kernel: FileTime, user: FileTime) -> Option<Duration> {
        let ticks = |t: FileTime| (u64::from(t.high) << 32) | u64::from(t.low);
        let total = ticks(kernel).checked_add(ticks(user))?;
        let secs = total / 10_000_000;
        let nanos = ((total % 10_000_000) * 100) as u32;
        Some(Duration::new(secs, nanos))
    }

    pub fn now(thread: &Handle) -> Duration {
        let Some(thread) = thread else {
            return Duration::ZERO;
        };
        // A thread's handle is signalled once it has ended.
        if WaitForSingleObject(thread.as_handle(), 0) == WAIT_OBJECT_0 {
            return Duration::ZERO;
        }
        times(thread.as_handle()).unwrap_or(Duration::ZERO)
    }

    pub fn current_now() -> Option<Duration> {
        times(GetCurrentThread())
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "android",
    target_vendor = "apple",
    windows
)))]
mod sys {
    use crate::time::Instant;
    use std::time::Duration;

    #[derive(Clone, Copy, Debug)]
    pub struct Handle;

    static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

    pub fn current() -> Handle {
        Handle
    }

    pub fn now(_: &Handle) -> Duration {
        ORIGIN.get_or_init(Instant::now).elapsed()
    }

    pub fn current_now() -> Option<Duration> {
        Some(now(&Handle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const MEASURES_CPU: bool = cfg!(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        windows
    ));

    fn spin(for_: Duration) {
        let start = Instant::now();
        let mut x = 0u64;
        while start.elapsed() < for_ {
            x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7));
        }
    }

    /// The clock of a joined thread, read once it reads zero or after five seconds. `join` returns once the kernel has
    /// cleared the thread's id, a moment before it forgets the thread (longer on a busy machine): until then the
    /// clock still reads the thread's time.
    fn settled(clock: &ThreadClock) -> Duration {
        let start = Instant::now();
        loop {
            let read = clock.now();
            if read == Duration::ZERO || start.elapsed() > Duration::from_secs(5) {
                return read;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn assert_send_sync<T: Send + Sync>() {}

    #[test]
    fn an_ended_thread_s_clock_reads_zero_and_never_another_thread_s() {
        if !MEASURES_CPU {
            return;
        }
        // The clocks of threads that used CPU time and ended, and clones of them.
        let ended: Vec<ThreadClock> = (0..16)
            .map(|_| {
                std::thread::spawn(|| {
                    spin(Duration::from_millis(2));
                    ThreadClock::current()
                })
                .join()
                .unwrap()
            })
            .collect();
        for clock in &ended {
            assert_eq!(settled(clock), Duration::ZERO);
        }
        let copies: Vec<ThreadClock> = ended.to_vec();
        // Two thousand threads come and go since, each taking its own clock and spinning while the ended ones are
        // read: a port name (Apple) or thread id (Linux) of an ended thread given to one of them would read its time.
        for round in 0..250 {
            let batch: Vec<_> = (0..8)
                .map(|_| {
                    std::thread::spawn(|| {
                        let clock = ThreadClock::current();
                        let start = Instant::now();
                        // Linux 7.3 rarely reads a new thread's clock as zero, even after 200 us.
                        while clock.now() == Duration::ZERO && start.elapsed() < Duration::from_secs(5) {
                            spin(Duration::from_micros(200));
                        }
                        clock.now()
                    })
                })
                .collect();
            for (i, clock) in ended.iter().chain(&copies).enumerate() {
                assert_eq!(clock.now(), Duration::ZERO, "round {round}, clock {i}");
            }
            for t in batch {
                assert!(t.join().unwrap() > Duration::ZERO);
            }
        }
        // The clones hold their own references: dropping the originals leaves them reading zero.
        drop(ended);
        for clock in &copies {
            assert_eq!(clock.now(), Duration::ZERO);
        }
    }

    #[test]
    fn a_spinning_thread_s_clock_grows_and_a_sleeping_one_s_does_not() {
        assert_send_sync::<ThreadClock>();
        let clock = ThreadClock::current();
        let before = clock.now();
        // Until it has grown 30 ms, however busy the machine, or five seconds have passed.
        let start = Instant::now();
        while clock.now() - before < Duration::from_millis(30)
            && start.elapsed() < Duration::from_secs(5)
        {
            spin(Duration::from_micros(100));
        }
        let spun = clock.now() - before;
        assert!(spun >= Duration::from_millis(30), "{spun:?}");
        let before = clock.now();
        std::thread::sleep(Duration::from_millis(100));
        let slept = clock.now() - before;
        if MEASURES_CPU {
            assert!(slept < Duration::from_millis(20), "{slept:?}");
        }
    }

    // Clones and drops as on the platforms where the clock isn't `Copy`.
    #[allow(clippy::clone_on_copy, dropping_copy_types)]
    #[test]
    fn another_thread_s_clock_is_read_from_here_and_reads_zero_once_it_ended() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (spun, done) = std::sync::mpsc::channel::<()>();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            let own = ThreadClock::current();
            tx.send(own.clone()).unwrap();
            // 60 ms by its own clock, however busy the machine; then blocked, so its clock stops.
            let start = own.now();
            while own.now() - start < Duration::from_millis(60) {
                spin(Duration::from_micros(100));
            }
            spun.send(()).unwrap();
            wait.recv().unwrap();
        });
        let clock = rx.recv().unwrap();
        let copy = clock.clone();
        done.recv().unwrap();
        let read = clock.now();
        assert!(read >= Duration::from_millis(40), "{read:?}");
        if MEASURES_CPU {
            assert!(read < Duration::from_millis(110), "{read:?}");
        }
        go.send(()).unwrap();
        worker.join().unwrap();
        if MEASURES_CPU {
            // Ended: zero, from the clock and its clone, while new threads come and go.
            let others: Vec<_> = (0..32)
                .map(|_| std::thread::spawn(|| spin(Duration::from_millis(2))))
                .collect();
            assert_eq!(settled(&clock), Duration::ZERO);
            assert_eq!(copy.now(), Duration::ZERO);
            others.into_iter().for_each(|t| t.join().unwrap());
            drop(clock);
            assert_eq!(copy.now(), Duration::ZERO);
        }
    }

    #[test]
    fn current_thread_now_is_monotonic_and_tracks_cpu_work() {
        let mut prev = ThreadClock::current_now().expect("current thread clock available");
        let start = prev;
        let wall = Instant::now();
        while prev.saturating_sub(start) < Duration::from_millis(20)
            && wall.elapsed() < Duration::from_secs(5)
        {
            spin(Duration::from_micros(100));
            let cur = ThreadClock::current_now().expect("current thread clock available");
            assert!(cur >= prev, "clock moved backwards: {prev:?} -> {cur:?}");
            prev = cur;
        }
        assert!(
            prev.saturating_sub(start) >= Duration::from_millis(20),
            "expected >= 20ms CPU time, got {:?}",
            prev.saturating_sub(start)
        );
        if MEASURES_CPU {
            let before_sleep = ThreadClock::current_now().unwrap();
            std::thread::sleep(Duration::from_millis(80));
            let after_sleep = ThreadClock::current_now().unwrap();
            assert!(after_sleep >= before_sleep);
            assert!(
                after_sleep - before_sleep < Duration::from_millis(20),
                "sleep advanced CPU time by {:?}",
                after_sleep - before_sleep
            );
        }
    }
}
