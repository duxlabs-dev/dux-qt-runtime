//! The crash handler: a crashed config is started again, in the same process, and another process writes a report.
//!
//! Ported from src/crash and src/launch/main.cpp of dux-qt-runtime (LGPL-3.0-only).

mod handler;
mod panics;
mod report;
mod snapshot;
mod trace;

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::PathBuf;

use rustix::fs::{MemfdFlags, memfd_create};

pub use panics::PanicGuard;
use snapshot::Snapshot;

use crate::cli::{LaunchRequest, Outcome, Program};
use crate::env::Env;
use crate::instance::{InstanceInfo, RelaunchInfo};
use crate::log;
use crate::log::{Category, DEFAULT, Level, LogConfig, Logger};
use crate::paths::ShellPaths;
use crate::qt::datastream::{Reader, Wire};
use crate::qt::path::to_string;
use crate::qt::text::quote;
use crate::qt::time::DateTime;

const HANDLER: Category = Category::new("quickshell.crashhandler", Level::Warning);
const REPORTER: Category = Category::new("quickshell.crashreporter", Level::Warning);
/// Holds the descriptor of the file with the [`RelaunchInfo`] and the [`Snapshot`].
const INFO: &str = "__QUICKSHELL_CRASH_INFO_FD";
const FILE: &str = "quickshell:crash";
/// A config that crashes sooner than this many seconds after its start would only do it again.
const LOOP: i64 = 10;

/// Handles crashes from here on, for the rest of the process. Nothing if `QS_DISABLE_CRASH_HANDLER` is set or it
/// fails, which the logger is told. Call it on the main thread, once the log is in its files.
pub fn install(instance: &InstanceInfo, env: &Env, logger: &Logger) -> Option<PanicGuard> {
    if env.is_set("QS_DISABLE_CRASH_HANDLER") {
        log!(logger, DEFAULT, Info, "Crash handling disabled.");
        return None;
    }
    log!(logger, HANDLER, Debug, "Starting crash handler...");
    let info = RelaunchInfo {
        instance: instance.clone(),
        no_color: !logger.color(),
        timestamp: logger.timestamp(),
        sparse_logs_only: logger.is_sparse(),
        default_log_level: logger.default_level(),
        log_rules: logger.rules().to_owned(),
    };
    if let Err(error) = try_install(&info) {
        log!(logger, HANDLER, Critical, "Failed to start the crash handler: {error}");
        return None;
    }
    log!(logger, HANDLER, Info, "Crash handler initialized.");
    Some(PanicGuard::new(logger))
}

fn try_install(info: &RelaunchInfo) -> io::Result<()> {
    let file = File::from(memfd_create(FILE, MemfdFlags::CLOEXEC)?);
    let mut encoded = Vec::new();
    info.write(&mut encoded);
    let data = [&(encoded.len() as u64).to_ne_bytes()[..], &encoded].concat();
    let at = data.len() as u64;
    (&file).write_all(&data)?;

    let variable = |(name, value): (OsString, OsString)| [name, "=".into(), value].into_iter().collect::<OsString>();
    let variables = std::env::vars_os().filter(|(name, _)| name != INFO).map(variable);
    let info = OsString::from(format!("{INFO}={}", file.as_raw_fd()));
    // The arguments don't count then, but others look for the process by them.
    let executable = std::env::current_exe()?.into_os_string();
    handler::install(file, at, executable, std::env::args_os(), variables.chain([info]))
}

/// A crash that was just reported.
pub struct CrashReport {
    /// The directory that holds the report.
    pub dir: PathBuf,
    /// The process the system keeps the core dump under.
    pub pid: i64,
    pub app_id: String,
    pub logger: Logger,
}

/// Goes on after a crash if this process was started by the handler.
pub(crate) fn resume(program: &mut Program) -> Option<Outcome> {
    let descriptor: i32 = program.env.get(INFO)?.parse().ok()?;
    program.env = program.env.without(INFO);
    let data = take(descriptor)?;
    let logger = |info: &RelaunchInfo| {
        let config = LogConfig {
            color: !info.no_color,
            timestamp: info.timestamp,
            sparse: info.sparse_logs_only,
            default_level: info.default_log_level,
            rules: info.log_rules.clone(),
            prefix: String::new(),
            output: Box::new(program.stdout.clone()),
        };
        Logger::new(&program.env, config)
    };
    let Some((info, (snapshot, stack, maps))) = parse(&data) else {
        let logger = Logger::new(&program.env, LogConfig::default());
        log!(logger, DEFAULT, Fatal, "Failed to read crash info. Cannot restart.");
        return Some(Outcome::Exit(-1));
    };
    let logger = logger(&info);
    let dir = ShellPaths::crash_dir(&program.env, &info.instance.instance_id);

    if info.instance.pid != std::process::id() as i32 {
        log!(logger, REPORTER, Info, "Starting crash reporter...");
        report::write(&dir, &info.instance, (&snapshot, stack, maps), program, &logger);
        let app_id = info.instance.app_id;
        return Some(Outcome::Crashed(CrashReport { dir, pid: snapshot.core, app_id, logger }));
    }

    reap([snapshot.core, snapshot.reporter]);
    let core = snapshot.core;
    log!(
        logger,
        DEFAULT,
        Critical,
        "Quickshell has crashed under pid {core} (Coredumps will be available under that pid.)"
    );
    log!(logger, DEFAULT, Critical, "Further crash information is stored under {}", quote(&to_string(&dir)));
    if info.instance.launch_time.secs_to(DateTime::now()) < LOOP {
        log!(
            logger,
            DEFAULT,
            Critical,
            "Quickshell crashed within 10 seconds of launching. Not restarting to avoid a crash loop."
        );
        return Some(Outcome::Exit(-1));
    }
    log!(logger, DEFAULT, Critical, "Quickshell has been restarted.");
    Some(Outcome::Launch(LaunchRequest {
        config_path: info.instance.config_path,
        debug_port: None,
        logger,
        daemon: None,
    }))
}

/// The content of the file behind a descriptor, which is closed. Nothing if it isn't one of [`install`]: a program
/// started by a config inherits the variable, but not the file.
fn take(descriptor: i32) -> Option<Vec<u8>> {
    let link = format!("/proc/self/fd/{descriptor}");
    let target = std::fs::read_link(&link).ok()?;
    if !target.to_str()?.starts_with(&format!("/memfd:{FILE}")) {
        return None;
    }
    let mut data = Vec::new();
    let read = File::open(link).and_then(|mut file| file.read_to_end(&mut data));
    _ = nix::unistd::close(descriptor);
    read.ok().map(|_| data)
}

fn parse(data: &[u8]) -> Option<(RelaunchInfo, (Snapshot, &[u8], &str))> {
    let (length, rest) = data.split_first_chunk()?;
    let (info, snapshot) = rest.split_at_checked(u64::from_ne_bytes(*length) as usize)?;
    Some((RelaunchInfo::read(&mut Reader::new(info)).ok()?, Snapshot::read(snapshot).ok()?))
}

/// The processes the handler started are children of this one, and stay as zombies until it asks for them.
fn reap(processes: [i64; 2]) {
    use rustix::process::{Pid, WaitOptions, waitpid};
    let wait = move || {
        for process in processes.into_iter().filter(|p| *p > 0) {
            _ = waitpid(Pid::from_raw(process as i32), WaitOptions::empty());
        }
    };
    _ = std::thread::Builder::new().name("qs-crash".into()).spawn(wait);
}
