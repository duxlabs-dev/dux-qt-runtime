//! A worker that a shell has started for QML it doesn't trust. See `dux-sandbox`.

use std::sync::atomic::{AtomicBool, Ordering};

use dux_services::log::{Category, DEFAULT, Level};

#[cfg(target_os = "linux")]
pub fn is_meant(arguments: &[String]) -> bool {
    arguments.get(1).is_some_and(|argument| argument == dux_sandbox::launch::WORKER_ARGUMENT)
}

/// Whether this process is one. Nobody but its shell knows of it then, so it has no files, locks or sockets for others.
pub fn is_worker() -> bool {
    #[cfg(target_os = "linux")]
    return dux_sandbox::worker::connection().is_some();
    #[cfg(not(target_os = "linux"))]
    false
}

/// Where it is logged that a config starts. A shell may start many workers, and its log is not about them.
pub fn start_log() -> (&'static Category, Level) {
    static WORKER: Category = Category::new("quickshell.sandbox.start", Level::Warning);
    if is_worker() { (&WORKER, Level::Debug) } else { (&DEFAULT, Level::Info) }
}

/// Confines the process before anything else happens, and runs what the shell asked for.
#[cfg(target_os = "linux")]
pub fn run(app: crate::App, arguments: &[String]) -> i32 {
    use dux_services::cli::LaunchRequest;
    use dux_services::env::Env;
    use dux_services::log::{LogConfig, Logger};

    let arguments: Vec<_> = arguments.iter().map(Into::into).collect();
    let worker = match dux_sandbox::worker::prepare(&arguments) {
        Ok(worker) => worker,
        Err(code) => return code,
    };
    if let Some(watcher) = worker.take_watcher() {
        dux_services::io::use_watcher(watcher)
    }
    // The one GPU the shell has mounted for it, if any.
    dux_rune::stay_small(worker.config().gpu);
    let env = Env::current();
    // The shell has these lines in its own log.
    let logger = Logger::new(&env, LogConfig { color: false, sparse: true, ..LogConfig::default() });
    let config_path = worker.config().entry.clone();
    let code =
        crate::app::launch(LaunchRequest { config_path, debug_port: None, logger, daemon: None }, &env, app.types());
    if code != 0 && !SAID.load(Ordering::Relaxed) {
        failed("The sandboxed config could not start.");
    }
    worker.finish();
    code
}

/// The shell knows whether the QML was loaded, or why not.
static SAID: AtomicBool = AtomicBool::new(false);

/// Its QML is loaded.
pub fn ready() {
    SAID.store(true, Ordering::Relaxed);
    #[cfg(target_os = "linux")]
    if let Some(worker) = dux_sandbox::worker::connection() {
        worker.send(dux_sandbox::worker::Request::Ready);
    }
}

/// It isn't, and won't be.
pub fn failed(_reason: &str) {
    SAID.store(true, Ordering::Relaxed);
    #[cfg(target_os = "linux")]
    if let Some(worker) = dux_sandbox::worker::connection() {
        worker.send(dux_sandbox::worker::Request::Failed(_reason.to_owned()));
    }
}
