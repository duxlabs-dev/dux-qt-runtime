//! Crashes this very program, and looks at what the handler made of it.
#![cfg(target_os = "linux")]

use std::hint::black_box;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use dux_services::cli::{Outcome, Program};
use dux_services::crash;
use dux_services::debuginfo::BuildInfo;
use dux_services::launch::Launch;
use dux_services::log;
use dux_services::log::DEFAULT;
use dux_services::qt::time::DateTime;
use nix::sys::pthread::{pthread_kill, pthread_self};
use nix::sys::signal::Signal;
use object::Object;
use rustix::process::{Resource, Rlimit, getpid, setrlimit};

mod common;
use common::TempDir;

const HOW: &str = "CRASH_HOW";
const AGE: &str = "CRASH_AGE";

/// Not a test, but the program that crashes. The handler starts it again with the same arguments.
#[test]
#[ignore = "crashes"]
fn victim() {
    let Ok(how) = std::env::var(HOW) else { return };
    // Whatever collects core dumps on this machine isn't meant to see these.
    setrlimit(Resource::Core, Rlimit { current: Some(1), maximum: Some(1) }).unwrap();
    let program = Program::current(BuildInfo::default());
    let env = program.env.clone();
    let relaunched = std::env::var_os("__QUICKSHELL_CRASH_INFO_FD").is_some();
    let config = env.get("CRASH_CONFIG").unwrap().to_owned();
    let request = match program.run(&["qs", "--log-times", "-vv", "--no-color", "-p", &config].map(str::to_owned)) {
        Outcome::Launch(request) => request,
        Outcome::Crashed(report) => {
            println!("reported pid {} app {}", report.pid, report.app_id);
            return;
        }
        Outcome::Exit(code) => std::process::exit(code),
        Outcome::Tooling(_) => unreachable!(),
    };
    println!("running {} as {}", request.config_path, getpid().as_raw_nonzero());
    if relaunched {
        // The processes of the handler don't stay as zombies.
        let end = Instant::now() + Duration::from_secs(60);
        let children = format!("/proc/self/task/{}/children", std::process::id());
        while !std::fs::read_to_string(&children).unwrap().is_empty() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(request.logger.default_level(), log::Level::Debug);
        println!("no children");
        return;
    }

    let age: i64 = env.get(AGE).unwrap().parse().unwrap();
    let time = DateTime::from_secs(DateTime::now().secs() - age);
    let launch = Launch::prepare(&request.config_path, time, &env, &request.logger).unwrap();
    request.logger.init_files(&launch.paths.instance_run_dir().unwrap());
    let _guard = crash::install(launch.paths.instance(), &env, &request.logger);
    log!(request.logger, DEFAULT, Info, "About to crash");
    crash_like(&how);
}

#[inline(never)]
fn crash_like(how: &str) {
    match how {
        "abort" => std::process::abort(),
        "overflow" => _ = overflow(1),
        "panic" => panic!("nobody catches this"),
        "caught" => {
            _ = std::panic::catch_unwind(|| panic!("somebody catches this"));
            _ = std::thread::spawn(|| panic!("a service fails")).join();
            println!("still running");
        }
        // Whichever lock of the allocator the signal finds held.
        "allocating" => {
            let thread = pthread_self();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                _ = pthread_kill(thread, Signal::SIGSEGV);
            });
            for size in (1..).step_by(977) {
                drop(black_box(Vec::<u8>::with_capacity(size % 300_000)));
            }
        }
        // A second crash while the first one is handled.
        "threads" => {
            for _ in 0..8 {
                std::thread::spawn(|| std::process::abort());
            }
            std::thread::sleep(Duration::from_secs(60));
        }
        _ => unreachable!(),
    }
}

#[inline(never)]
fn overflow(depth: usize) -> usize {
    let local = black_box([depth; 32]);
    if depth == 0 { 0 } else { overflow(depth + 1) + local[1] }
}

struct Crashed {
    dir: TempDir,
    status: ExitStatus,
    pid: u32,
    out: String,
}

fn crash(how: &str, age: u32, variables: &[(&str, &str)]) -> Crashed {
    let dir = TempDir::new();
    let config = dir.write("shell.qml", "//@ pragma AppId my.app\n//@ pragma ShellId my-shell\n");
    std::fs::create_dir(dir.path().join("run")).unwrap();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args(["--ignored", "--exact", "victim", "--nocapture", "--test-threads=1"]).arg0("my-name");
    command.env("HOME", dir.path()).env("XDG_RUNTIME_DIR", dir.path().join("run")).env_remove("XDG_CACHE_HOME");
    command.env(HOW, how).env(AGE, age.to_string()).env("CRASH_CONFIG", config).envs(variables.iter().copied());
    let child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let pid = child.id();
    // The reporter has the same output, so this waits for it as well.
    let output = child.wait_with_output().unwrap();
    let out = String::from_utf8(output.stdout).unwrap() + &String::from_utf8(output.stderr).unwrap();
    Crashed { dir, status: output.status, pid, out }
}

impl Crashed {
    fn reports(&self) -> Vec<String> {
        let Ok(crashes) = self.dir.path().join(".cache/quickshell/crashes").read_dir() else { return Vec::new() };
        crashes.map(|dir| std::fs::read_to_string(dir.unwrap().path().join("report.txt")).unwrap()).collect()
    }

    /// The report of a crash after which the config runs again.
    fn restarted(&self) -> String {
        assert!(self.status.success(), "{:?}\n{}", self.status, self.out);
        // In the same process, so that whoever started it still knows it.
        let running = format!("running {}/shell.qml as {}\n", self.dir.path().display(), self.pid);
        assert_eq!(self.out.matches(&running).count(), 2, "{}", self.out);
        for expected in ["Quickshell has been restarted.", "no children", "app my.app"] {
            assert!(self.out.contains(expected), "{expected}\n{}", self.out);
        }
        let [report] = &self.reports()[..] else { panic!("{}", self.out) };
        let core = report.split_once("Crashed process ID: ").unwrap().1.split_once('\n').unwrap().0;
        assert!(core.parse::<u32>().is_ok_and(|core| core != self.pid));
        assert!(self.out.contains(&format!("Quickshell has crashed under pid {core} (")), "{}", self.out);
        report.clone()
    }
}

/// The functions of a report's stack trace that are of this file, by their names: a build may have no debug information.
fn own(report: &str) -> Vec<&str> {
    let (_, trace) = report.split_once("===== Stacktrace =====\n").unwrap();
    let (trace, _) = trace.split_once("===== Log Tail =====\n").unwrap();
    let names = trace.lines().filter_map(|line| Some(line.split_once(" in ")?.1.split_once(" at ")?.0));
    names.filter(|name| name.starts_with("crash::")).collect()
}

fn has_lines() -> bool {
    let program = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let program = object::File::parse(&*program).unwrap();
    program.section_by_name(".debug_line").is_some()
}

#[test]
fn an_abort_is_reported() {
    let crashed = crash("abort", 60, &[]);
    let report = crashed.restarted();
    assert_eq!(own(&report)[..2], ["crash::crash_like", "crash::victim"], "{report}");
    assert_eq!(report.contains("crates/dux-services/tests/crash.rs:"), has_lines(), "{report}");
    for expected in ["Signal: Aborted (6)\n", "Shell ID: my-shell\n", "INFO: About to crash\n"] {
        assert!(report.contains(expected), "{expected}\n{report}");
    }
    let instance = report.split_once("Run ID: ").unwrap().1.split_once('\n').unwrap().0;
    let dir = crashed.dir.path().join(".cache/quickshell/crashes").join(instance);
    assert!(std::fs::read(dir.join("log.qslog.log")).unwrap().len() > 100, "{report}");
    assert!(crashed.out.contains(dir.to_str().unwrap()), "{}", crashed.out);
}

#[test]
fn a_stack_overflow_is_reported() {
    let report = crash("overflow", 60, &[]).restarted();
    assert!(report.contains("Signal: Segmentation fault (11)\nAddress: 0x"), "{report}");
    let own = own(&report);
    assert!(own.len() > 200 && own.iter().all(|name| *name == "crash::overflow"), "{report}");
    assert!(report.contains("(more calls left out)"));
}

#[test]
fn a_crash_within_the_allocator_is_reported() {
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let report = crash("allocating", 60, &[]).restarted();
                assert!(own(&report).contains(&"crash::crash_like"), "{report}");
            });
        }
    });
}

#[test]
fn only_the_first_of_many_crashes_counts() {
    let report = crash("threads", 60, &[]).restarted();
    assert!(own(&report)[0].contains("crash_like::{closure"), "{report}");
}

#[test]
fn a_panic_is_a_crash_unless_caught() {
    let report = crash("panic", 60, &[]).restarted();
    let (_, log) = report.split_once("===== Log Tail =====\n").unwrap();
    assert!(log.contains("FATAL: panicked at crates/dux-services/tests/crash.rs:"), "{report}");
    assert!(log.contains("nobody catches this") && log.contains("crash::crash_like"), "{report}");

    let caught = crash("caught", 60, &[]);
    assert!(caught.status.success() && caught.out.contains("still running"), "{}", caught.out);
    let said = "Something of the runtime failed and has stopped, the rest goes on: panicked at crates/dux-services/";
    assert!(caught.out.contains(said) && caught.out.contains("a service fails"), "{}", caught.out);
    assert_eq!(caught.reports().len(), 0);
}

#[test]
fn a_crash_at_the_start_does_not_loop() {
    let crashed = crash("abort", 0, &[]);
    assert_eq!(crashed.status.code(), Some(255), "{}", crashed.out);
    assert!(crashed.out.contains("Not restarting to avoid a crash loop."), "{}", crashed.out);
    assert_eq!(crashed.out.matches("/shell.qml as ").count(), 1, "{}", crashed.out);
    assert_eq!(crashed.reports().len(), 1);
}

#[test]
fn the_handler_can_be_disabled() {
    use std::os::unix::process::ExitStatusExt;
    let crashed = crash("abort", 60, &[("QS_DISABLE_CRASH_HANDLER", "1")]);
    assert_eq!(crashed.status.signal(), Some(6), "{}", crashed.out);
    assert!(crashed.out.contains("Crash handling disabled.") && crashed.reports().is_empty());
}

#[test]
fn a_variable_without_its_file_is_ignored() {
    // As a program that a restarted config runs sees it.
    let crashed = crash("caught", 60, &[("__QUICKSHELL_CRASH_INFO_FD", "0")]);
    assert!(crashed.out.contains("running ") && !crashed.out.contains("crashed"), "{}", crashed.out);
}
