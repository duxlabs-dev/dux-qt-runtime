//! A worker that a shell has started for QML it doesn't trust. See `dux-sandbox`.

/// The argument after which the numbers of its two connections to the shell come.
pub const ARGUMENT: &str = "--private-sandbox-worker";

pub fn is_meant(arguments: &[String]) -> bool {
    cfg!(target_os = "linux") && arguments.get(1).is_some_and(|argument| argument == ARGUMENT)
}

/// Whether this process is one. Nobody but its shell knows of it then, so it has no files, locks or sockets for others.
pub fn is_worker() -> bool {
    #[cfg(target_os = "linux")]
    return dux_sandbox::worker::connection().is_some();
    #[cfg(not(target_os = "linux"))]
    false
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
    let env = Env::current();
    // The shell has these lines in its own log.
    let logger = Logger::new(&env, LogConfig { color: false, sparse: true, ..LogConfig::default() });
    let config_path = worker.config().entry.clone();
    let code =
        crate::app::launch(LaunchRequest { config_path, debug_port: None, logger, daemon: None }, &env, app.types());
    if code != 0 {
        // Only the first of these counts.
        failed("The sandboxed config could not start.");
    }
    code
}

/// Its QML is loaded.
pub fn ready() {
    #[cfg(target_os = "linux")]
    if let Some(worker) = dux_sandbox::worker::connection() {
        worker.send(dux_sandbox::worker::Request::Ready);
    }
}

/// It isn't, and won't be.
pub fn failed(_reason: &str) {
    #[cfg(target_os = "linux")]
    if let Some(worker) = dux_sandbox::worker::connection() {
        worker.send(dux_sandbox::worker::Request::Failed(_reason.to_owned()));
    }
}
