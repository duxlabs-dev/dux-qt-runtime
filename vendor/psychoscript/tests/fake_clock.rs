//! Budgets on a clock that only moves with the program's work, so that no busy machine changes what they measure.

#![cfg(feature = "compiler")]

use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::thread;
use std::time::Duration;

use psychoscript::time::fake::{FakeClock, FakeDate};
use psychoscript::{
    Clock, DiagnosticKind, HostFunction, HostValue, Limits, Outcome, Program, ProgramOptions,
    RunOutcome, Runtime, Suspender,
};
use serde_json::json;

const STEP: Duration = Duration::from_millis(1);

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

fn limits(ms: u64, clock: Clock) -> Limits {
    Limits {
        timeout_ms: Some(ms),
        clock,
        ..Limits::default()
    }
}

fn sliced(ms: u64, clock: Clock) -> Limits {
    Limits {
        slice_ms: Some(ms),
        clock,
        ..Limits::default()
    }
}

fn ended_by(outcome: &Outcome, kind: DiagnosticKind) -> bool {
    matches!(&outcome.result, Err(d) if d.kind == kind)
}

/// `tick()` settles at once, `wait()` never.
fn runtime(limits: Limits) -> Runtime {
    Runtime::make().limits(limits).clock(FakeDate).globals(|_| {
        [
            (
                "tick",
                HostValue::from(HostFunction::new_async(|_, _| async {
                    Ok(HostValue::Number(1.0))
                })),
            ),
            (
                "wait",
                HostValue::from(
                    HostFunction::new_async(|_, _| std::future::pending()).idempotent(),
                ),
            ),
        ]
    })
}

/// Runs `program` on another thread. `meanwhile` gets what suspends it, and whether it still runs.
fn beside(program: Program, meanwhile: impl FnOnce(&Suspender, &dyn Fn() -> bool)) -> RunOutcome {
    let suspender = program.suspender();
    thread::scope(|s| {
        let running = s.spawn(move || program.run_resumable().unwrap());
        meanwhile(&suspender, &|| !running.is_finished());
        running.join().unwrap()
    })
}

fn suspend_waiting(suspender: &Suspender, runs: &dyn Fn() -> bool) {
    while runs() && suspender.suspend(None).is_err() {
        thread::yield_now();
    }
}

#[test]
fn a_busy_loop_on_the_run_s_worker_is_stopped_at_its_cpu_budget() {
    struct Unpark(thread::Thread);
    impl std::task::Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let clock = FakeClock::new(STEP);
    // Driven as a future, the loop moves to the run's worker thread after a millisecond: its CPU time counts there.
    let rt = runtime(limits(200, Clock::ThreadCpu));
    let options = ProgramOptions::new();
    let mut run = std::pin::pin!(rt.execute_async("while (true) {}", &options));
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let outcome = loop {
        if let Poll::Ready(outcome) = run.as_mut().poll(&mut Context::from_waker(&waker)) {
            break outcome.unwrap();
        }
        thread::park();
    };
    assert!(ended_by(&outcome, DiagnosticKind::TimeoutExceeded));
    let took = clock.elapsed();
    assert!(took >= ms(200) && took < ms(300), "{took:?}");
}

#[test]
fn a_huge_join_stops_at_its_timeout() {
    let clock = FakeClock::new(STEP);
    // A sparse array of five million holes: joining it walks every one in Rust.
    let code = "return new Array(5_000_000).join(\",\").length";
    let outcome = runtime(Limits::default()).execute(code);
    assert_eq!(outcome.result.unwrap(), json!(4_999_999));
    let before = clock.elapsed();
    let outcome = runtime(limits(5, Clock::Wall)).execute(code);
    let took = clock.elapsed() - before;
    assert!(ended_by(&outcome, DiagnosticKind::TimeoutExceeded));
    assert!(took >= ms(5) && took < ms(20), "{took:?}");
}

#[test]
fn a_program_that_awaits_the_host_often_runs_past_the_slice() {
    // Fifty stretches of 10 ms, half a second in all, under a 50 ms slice.
    let code = "for (let i = 0; i < 50; i++) { const t = Date.now(); while (Date.now() - t < 10) {} await tick() } return 1";
    for kind in [Clock::Wall, Clock::ThreadCpu] {
        let clock = FakeClock::new(STEP);
        let outcome = runtime(sliced(50, kind)).execute(code);
        assert_eq!(outcome.result.unwrap(), json!(1), "{kind:?}");
        assert!(clock.elapsed() >= ms(500), "{kind:?}");
    }
}

#[test]
fn a_suspended_run_keeps_its_clock() {
    let clock = FakeClock::new(STEP);
    let suspended = |limits: Limits, code: &str| {
        let program = runtime(limits).program(code, &ProgramOptions::new());
        match beside(program, suspend_waiting) {
            RunOutcome::Suspended(s) => s.state,
            RunOutcome::Done(o) => panic!("the run ended: {:?}", o.result),
        }
    };
    let code = "let n = 0; for (let i = 0; i < 1000; i++) n += i; await wait(); return n";
    let state = suspended(limits(50, Clock::ThreadCpu), code);
    assert_eq!(state.0["header"]["limits"]["clock"], json!("threadCpu"));
    let slice = Limits {
        slice_ms: Some(50),
        ..limits(1000, Clock::ThreadCpu)
    };
    let slice = suspended(slice, code);
    assert_eq!(slice.0["header"]["limits"]["sliceMs"], json!(50));
    // A runtime without limits resumes it with its own: the wait ends at the backstop, ten times the timeout.
    let before = clock.elapsed();
    let resumed = runtime(Limits::default()).resume(&state).unwrap();
    let outcome = beside(resumed, |_, runs| {
        while runs() {
            clock.sleep(STEP);
            thread::sleep(Duration::from_micros(100));
        }
    });
    let RunOutcome::Done(outcome) = outcome else {
        panic!("nothing suspended it")
    };
    assert!(ended_by(&outcome, DiagnosticKind::TimeoutExceeded));
    let took = clock.elapsed() - before;
    assert!(took >= ms(450), "{took:?}");
    // A wall-clock run's header names no clock.
    let state = suspended(limits(50, Clock::Wall), "await wait()");
    assert_eq!(
        state.0["header"]["limits"],
        json!({ "timeoutMs": 50, "maxOutputBytes": null })
    );
}

/// Runs `code` to its end, suspended every 40 ms and resumed from its state's bytes: its outcome, how many times it
/// resumed, and the time it ran.
fn resumed_every_40ms(
    rt: &Runtime,
    code: &str,
    clock: &FakeClock,
    meanwhile: impl Fn(&Suspender, &dyn Fn() -> bool),
) -> (Outcome, u32, Duration) {
    let start = clock.elapsed();
    let mut program = rt.program(code, &ProgramOptions::new());
    for resumes in 0.. {
        match beside(program, &meanwhile) {
            RunOutcome::Done(outcome) => return (outcome, resumes, clock.elapsed() - start),
            RunOutcome::Suspended(s) => {
                let bytes = psychoscript::to_bytes(&s.state);
                program = rt.resume_bytes(&bytes).unwrap();
            }
        }
    }
    unreachable!()
}

#[test]
fn a_run_resumed_again_and_again_keeps_its_slice_and_its_timeout() {
    use DiagnosticKind::{SliceExceeded, TimeoutExceeded};
    let ends = |limits: Limits, budget: u64, kind: DiagnosticKind| {
        let clock = FakeClock::new(STEP);
        let what = format!("{:?} {kind:?} {budget}", limits.clock);
        let code = "await tick(); while (true) {}";
        // The last stretch ends the run before it is 40 ms long, so the hold must not wait for more.
        let (outcome, resumes, ran) =
            resumed_every_40ms(&runtime(limits), code, &clock, |suspender, runs| {
                if !clock.hold_after(ms(40), runs) {
                    return;
                }
                thread::scope(|s| {
                    s.spawn(|| suspender.suspend(None));
                    while !suspender.is_waiting() {
                        thread::yield_now();
                    }
                    clock.release();
                });
            });
        assert!(ended_by(&outcome, kind), "{what}: {:?}", outcome.result);
        assert!(resumes >= 1, "{what}: never resumed");
        // Reading the clocks at each resume takes a few steps.
        assert!(
            ran >= ms(budget) && ran < ms(budget * 2),
            "{what}: {resumes} resumes, {ran:?}"
        );
    };
    for clock in [Clock::Wall, Clock::ThreadCpu] {
        ends(sliced(300, clock), 300, SliceExceeded);
        ends(limits(300, clock), 300, TimeoutExceeded);
    }
    // A stretch's CPU time isn't measured before it has run a sixteenth of the slice, here 200 ms, longer than the run
    // goes between resumes: each resume measures it from there on.
    ends(sliced(3200, Clock::ThreadCpu), 3200, SliceExceeded);
}

#[test]
fn a_run_resumed_again_and_again_keeps_its_waits() {
    // Waits under a 30 ms CPU timeout end the run at the backstop, ten times it.
    let clock = FakeClock::new(STEP / 100);
    let rt = runtime(limits(30, Clock::ThreadCpu));
    let (outcome, resumes, ran) =
        resumed_every_40ms(&rt, "await wait()", &clock, |suspender, runs| {
            clock.sleep_in_wait(ms(40));
            suspend_waiting(suspender, runs);
        });
    assert!(ended_by(&outcome, DiagnosticKind::TimeoutExceeded));
    assert!(resumes >= 1 && ran >= ms(300) && ran < ms(400), "{resumes} resumes, {ran:?}");
}
