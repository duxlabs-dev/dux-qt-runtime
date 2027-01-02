//! What a worker is started with.

use std::path::PathBuf;

#[path = "launcher.rs"]
mod launcher;
pub(crate) use launcher::plan;
pub use launcher::prefers_cpu;

/// The hidden first argument that makes `dqr_main` a worker.
pub const WORKER_ARGUMENT: &str = "--private-sandbox-worker";
/// The application id of a worker's windows that the shell shows inside of itself, by their names. A window with another
/// one is the worker's own, among the user's.
pub const SURFACE_APP_ID: &str = "dux.sandbox.surface";
/// Processes and threads a worker and all it starts may be, together.
pub const MAX_TASKS: u32 = 256;

/// A file or folder of the host, shown read only at another path in the sandbox.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub source: PathBuf,
    pub target: PathBuf,
}

/// The properties of `Sandbox` that count when it starts, as it has them then.
#[derive(Clone, Debug)]
pub struct LaunchRequest {
    /// The QML file the worker runs, as a path in the sandbox.
    pub entry: PathBuf,
    pub read_paths: Vec<PathBuf>,
    pub write_paths: Vec<PathBuf>,
    pub device_paths: Vec<PathBuf>,
    pub mounts: Vec<Mount>,
    /// All of the host's network.
    pub network: bool,
    /// Names the worker may reach over HTTPS through the shell. Empty for none.
    pub network_hosts: Vec<String>,
    /// On the processor, without a render node.
    pub software_renderer: bool,
    /// A folder of the host that is the worker's home. `None` for one that doesn't last.
    pub home: Option<PathBuf>,
    /// In megabytes, 0 for no limit.
    pub memory_limit: u32,
    /// Processes of the worker ask the shell to run them.
    pub host_processes: bool,
    /// Those that do. Empty for all.
    pub host_programs: Vec<String>,
    /// It may have windows of its own on the screens.
    pub layer_surfaces: bool,
    /// It draws into memory nobody sees and has no display, for tests.
    pub offscreen: bool,
}

impl Default for LaunchRequest {
    fn default() -> Self {
        Self {
            entry: PathBuf::new(),
            read_paths: Vec::new(),
            write_paths: Vec::new(),
            device_paths: Vec::new(),
            mounts: Vec::new(),
            network: false,
            network_hosts: Vec::new(),
            software_renderer: false,
            home: None,
            memory_limit: 1024,
            host_processes: false,
            host_programs: Vec::new(),
            layer_surfaces: false,
            offscreen: false,
        }
    }
}

/// Why there can be no workers here. `None` if there can. The first call takes a while, later ones know.
pub fn unavailable() -> Option<String> {
    launcher::host().as_ref().err().cloned()
}

/// Whether the system counts the memory and processes of a worker with all it starts.
pub fn limits_enforced() -> bool {
    launcher::limiter().is_some()
}

/// Where a program is the system's, whatever path it is called by.
pub(crate) const SYSTEM_DIRS: [&str; 3] = ["/usr/bin/", "/bin/", "/usr/local/bin/"];

/// Whether a command is one the shell is asked for, going by `Sandbox.hostPrograms`, of which none stands for all. The
/// worker uses it to choose where to start a program, and the shell to hold the worker to it.
pub fn is_host_program(programs: &[String], command: &[String]) -> bool {
    let Some(program) = command.first() else { return false };
    if programs.is_empty() {
        return true;
    }
    // A file anywhere else is the plugin's own, whatever its name, and runs in the sandbox.
    let (dir, name) = program.split_at(program.rfind('/').map_or(0, |slash| slash + 1));
    if !dir.is_empty() && !SYSTEM_DIRS.contains(&dir) {
        return false;
    }
    // With a space it is not a program, but one and its first argument.
    let listed = |wanted: &str| programs.iter().any(|program| program == wanted);
    !name.contains(' ')
        && (listed(name) || command.get(1).is_some_and(|argument| listed(&format!("{name} {argument}"))))
}
