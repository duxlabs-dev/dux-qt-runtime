//! The clocks: `std::time`, except in a browser (wasm32), where it panics and `web-time` reads `performance.now()`
//! and `Date.now()` instead, and in the tests that use a [`fake`] one.

#[cfg(feature = "test-clock")]
pub use fake::Instant;
#[cfg(not(any(target_arch = "wasm32", feature = "test-clock")))]
pub use std::time::Instant;
#[cfg(not(target_arch = "wasm32"))]
pub use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(all(target_arch = "wasm32", not(feature = "test-clock")))]
pub use web_time::Instant;
#[cfg(target_arch = "wasm32")]
pub use web_time::{SystemTime, UNIX_EPOCH};

/// What the timer thread sees: no work of a program, so a fake clock stands still for it.
pub(crate) fn timer_now() -> Instant {
    #[cfg(feature = "test-clock")]
    return Instant::unmoved();
    #[cfg(not(feature = "test-clock"))]
    Instant::now()
}

/// How long the timer thread sleeps for a deadline `left` away. A fake clock doesn't wake it.
pub(crate) fn timer_sleep(left: std::time::Duration) -> std::time::Duration {
    #[cfg(feature = "test-clock")]
    if fake::is_set() {
        return std::time::Duration::from_millis(1);
    }
    left
}

/// A clock for tests that is independent of the machine: each reading moves it on by a step, so a program's own work
/// makes the time pass. One is set for the process at a time.
#[cfg(feature = "test-clock")]
pub mod fake {
    use std::ops::{Add, AddAssign, Sub};
    use std::sync::{Condvar, LazyLock, Mutex, MutexGuard};
    use std::time::Duration;

    struct State {
        wall: Duration,
        cpu: Duration,
        step: Duration,
        /// Where whoever reads the clock has to wait.
        hold: Option<Duration>,
        held: bool,
        /// A program on `Clock::ThreadCpu` waits for its host, since the last sleep in a wait.
        waits: bool,
    }

    static STATE: Mutex<Option<State>> = Mutex::new(None);
    static CHANGED: Condvar = Condvar::new();
    static ORIGIN: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);

    fn state() -> MutexGuard<'static, Option<State>> {
        STATE.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait(state: MutexGuard<'static, Option<State>>) -> MutexGuard<'static, Option<State>> {
        CHANGED.wait(state).unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn is_set() -> bool {
        state().is_some()
    }

    /// The time and the CPU time after a step.
    fn read() -> Option<(Duration, Duration)> {
        let mut guard = state();
        loop {
            let clock = guard.as_mut()?;
            if clock.hold.is_none_or(|at| clock.wall < at) {
                clock.wall += clock.step;
                clock.cpu += clock.step;
                return Some((clock.wall, clock.cpu));
            }
            clock.held = true;
            CHANGED.notify_all();
            guard = wait(guard);
        }
    }

    pub(crate) fn wait_began() {
        if let Some(clock) = state().as_mut() {
            clock.waits = true;
        }
        CHANGED.notify_all();
    }

    pub(crate) fn cpu() -> Option<Duration> {
        read().map(|(_, cpu)| cpu)
    }

    /// Sets the fake clock until it is dropped.
    pub struct FakeClock {
        _alone: MutexGuard<'static, ()>,
    }

    impl FakeClock {
        pub fn new(step: Duration) -> Self {
            static ALONE: Mutex<()> = Mutex::new(());
            let alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
            *state() = Some(State {
                wall: Duration::ZERO,
                cpu: Duration::ZERO,
                step,
                hold: None,
                held: false,
                waits: false,
            });
            FakeClock { _alone: alone }
        }

        fn change(&self, f: impl FnOnce(&mut State)) {
            f(state().as_mut().expect("set until the drop"));
            CHANGED.notify_all();
        }

        /// The time since the clock was set, which this leaves as it is.
        pub fn elapsed(&self) -> Duration {
            state().as_ref().expect("set until the drop").wall
        }

        /// Lets time pass that no thread works in.
        pub fn sleep(&self, time: Duration) {
            self.change(|clock| clock.wall += time);
        }

        /// Stops the program where it next reads the clock once `time` more has passed. Returns when it stands there,
        /// or false once it doesn't run any more.
        pub fn hold_after(&self, time: Duration, runs: &dyn Fn() -> bool) -> bool {
            self.change(|clock| {
                clock.hold = Some(clock.wall + time);
                clock.held = false;
            });
            let mut guard = state();
            while guard.as_ref().is_some_and(|clock| !clock.held) {
                if !runs() {
                    return false;
                }
                let waited = CHANGED.wait_timeout(guard, Duration::from_millis(1));
                guard = waited.unwrap_or_else(|e| e.into_inner()).0;
            }
            true
        }

        /// Lets `time` pass once a program on `Clock::ThreadCpu` waits for its host.
        pub fn sleep_in_wait(&self, time: Duration) {
            let mut guard = state();
            while guard.as_ref().is_some_and(|clock| !clock.waits) {
                guard = wait(guard);
            }
            drop(guard);
            self.change(|clock| {
                clock.waits = false;
                clock.wall += time;
            });
        }

        pub fn release(&self) {
            self.change(|clock| clock.hold = None);
        }
    }

    impl Drop for FakeClock {
        fn drop(&mut self) {
            *state() = None;
            CHANGED.notify_all();
        }
    }

    /// `Date.now()` on the fake clock.
    pub struct FakeDate;

    impl crate::ClockProvider for FakeDate {
        fn now_ms(&self) -> Result<f64, String> {
            let (wall, _) = read().ok_or("no fake clock is set")?;
            Ok(wall.as_secs_f64() * 1000.0)
        }
    }

    /// `std::time::Instant`, on the fake clock while one is set.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Instant(std::time::Instant);

    impl Instant {
        pub fn now() -> Self {
            Instant(read().map_or_else(std::time::Instant::now, |(wall, _)| *ORIGIN + wall))
        }

        pub(super) fn unmoved() -> Self {
            let wall = state().as_ref().map(|clock| clock.wall);
            Instant(wall.map_or_else(std::time::Instant::now, |wall| *ORIGIN + wall))
        }

        pub fn elapsed(&self) -> Duration {
            Self::now().saturating_duration_since(*self)
        }

        pub fn saturating_duration_since(&self, earlier: Self) -> Duration {
            self.0.saturating_duration_since(earlier.0)
        }

        pub fn checked_sub(&self, time: Duration) -> Option<Self> {
            self.0.checked_sub(time).map(Instant)
        }
    }

    impl Add<Duration> for Instant {
        type Output = Self;
        fn add(self, time: Duration) -> Self {
            Instant(self.0 + time)
        }
    }

    impl AddAssign<Duration> for Instant {
        fn add_assign(&mut self, time: Duration) {
            self.0 += time;
        }
    }

    impl Sub for Instant {
        type Output = Duration;
        fn sub(self, earlier: Self) -> Duration {
            self.0 - earlier.0
        }
    }
}
