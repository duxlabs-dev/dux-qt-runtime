//! What the commands do, except for running a config.
//!
//! Ported from src/launch/command.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use super::{CommandState, IpcAction, Subcommand};
use crate::debuginfo::BuildInfo;
use crate::env::Env;
use crate::instance::InstanceLockInfo;
use crate::ipc::{Client, Failed};
use crate::launch::{ConfigSelection, ToolingHeader, locate_config};
use crate::log::{Level, LogConfig, Logger, ReadOptions, read_encoded_logs};
use crate::paths::{Instances, RuntimeDir, path_id};
use crate::qt::text::{json_string, quote};
use crate::qt::time::DateTime;

/// The exit code of everything that goes wrong after the command line was read.
const FAILURE: i32 = -1;

/// Where a command prints to. Clones print to the same place.
#[derive(Clone)]
pub struct Output(Arc<Mutex<dyn Write + Send>>);

impl Output {
    pub fn new(out: impl Write + Send + 'static) -> Self {
        Self(Arc::new(Mutex::new(out)))
    }
}

impl Write for Output {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).write(data)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).flush()
    }
}

/// The surroundings of a command.
pub struct Program {
    pub env: Env,
    pub cwd: PathBuf,
    pub build: BuildInfo,
    pub stdout: Output,
    pub stderr: Output,
}

impl Program {
    /// Those of this process.
    pub fn current(build: BuildInfo) -> Self {
        Self {
            env: Env::current(),
            cwd: std::env::current_dir().unwrap_or_default(),
            build,
            stdout: Output::new(io::stdout()),
            stderr: Output::new(io::stderr()),
        }
    }
}

/// What is left to do after a command line was dealt with.
pub enum Outcome {
    /// End with this code.
    Exit(i32),
    /// Run a config, starting with [`crate::launch::Launch::prepare`].
    Launch(LaunchRequest),
    /// Write the files that `qmlls` and `qmllint` need.
    Tooling(ToolingRequest),
    /// Show the user that a config crashed, in a process of its own. The report is written.
    #[cfg(target_os = "linux")]
    Crashed(crate::crash::CrashReport),
}

pub struct LaunchRequest {
    pub config_path: String,
    pub debug_port: Option<u16>,
    pub logger: Logger,
    /// Tell it when the config runs.
    #[cfg(target_os = "linux")]
    pub daemon: Option<super::daemon::Daemon>,
}

pub struct ToolingRequest {
    pub config_path: String,
    pub header: ToolingHeader,
    pub logger: Logger,
}

impl Program {
    /// Does what a command line says. The first argument is the name of the program.
    ///
    /// With `--daemonize`, this process starts itself again with its own arguments, and waits here for the config to
    /// run there.
    pub fn run(mut self, arguments: &[String]) -> Outcome {
        #[cfg(target_os = "linux")]
        if crate::pam::is_helper(&self.env) {
            crate::pam::pam_helper_main();
        }
        #[cfg(target_os = "linux")]
        if let Some(outcome) = crate::crash::resume(&mut self) {
            return outcome;
        }
        let state = match CommandState::parse(arguments, &self.env) {
            Ok(state) => state,
            Err(exit) => {
                // There is nobody left to tell if printing fails.
                _ = write!(self.stdout, "{}", exit.stdout).and_then(|()| self.stdout.flush());
                _ = write!(self.stderr, "{}", exit.stderr);
                return Outcome::Exit(exit.code);
            }
        };
        if state.misc.check_compat {
            // Of the build with the installed Qt, which there is none of.
            return Outcome::Exit(0);
        }

        #[cfg(target_os = "linux")]
        {
            use super::daemon::Side;
            let daemon = if state.misc.daemonize {
                match super::daemon::daemonize(&mut self.env) {
                    Ok(Side::Daemon(daemon)) => Some(daemon),
                    Ok(Side::Waited(code)) => return Outcome::Exit(code),
                    Err(error) => {
                        _ = writeln!(self.stderr, "Failed to start daemon: {error}");
                        return Outcome::Exit(FAILURE);
                    }
                }
            } else {
                None
            };
            match (self.run_command(state), daemon) {
                (Outcome::Launch(request), daemon) => Outcome::Launch(LaunchRequest { daemon, ..request }),
                (Outcome::Exit(code), Some(daemon)) => {
                    _ = daemon.ready(code);
                    Outcome::Exit(code)
                }
                (outcome, _) => outcome,
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            if state.misc.daemonize {
                _ = writeln!(self.stderr, "--daemonize is not supported on this platform.");
                return Outcome::Exit(FAILURE);
            }
            self.run_command(state)
        }
    }

    fn run_command(self, state: CommandState) -> Outcome {
        let logger = Logger::new(
            &self.env,
            LogConfig {
                color: !state.log.no_color,
                timestamp: state.log.timestamp,
                sparse: state.log.sparse,
                default_level: match state.log.verbosity {
                    0 => Level::Warning,
                    1 => Level::Info,
                    _ => Level::Debug,
                },
                rules: state.log.rules.clone(),
                prefix: if state.subcommand == Some(Subcommand::Log) { "READER" } else { "" }.to_owned(),
                output: Box::new(self.stdout.clone()),
            },
        );
        if state.misc.print_version {
            logger.bare(
                Level::Info,
                if state.log.verbosity == 0 {
                    format!("Quickshell {}", self.build.version())
                } else {
                    self.build.combined(&self.env)
                },
            );
            return Outcome::Exit(0);
        }

        let mut command = Command { program: self, state, logger };
        let done = match command.state.subcommand {
            None => return command.launch(),
            Some(Subcommand::Tooling) => return command.tooling(),
            Some(Subcommand::Log) => command.log(),
            Some(Subcommand::List) => command.list(),
            Some(Subcommand::Kill) => command.kill(),
            Some(Subcommand::Ipc | Subcommand::Msg) => command.ipc(),
        };
        Outcome::Exit(if done.is_some() { 0 } else { FAILURE })
    }
}

struct Command {
    program: Program,
    state: CommandState,
    logger: Logger,
}

fn sort(instances: &mut [InstanceLockInfo], newest_first: bool) {
    instances.sort_by_key(|i| i.instance.launch_time);
    if newest_first {
        instances.reverse();
    }
}

/// `None` as a result means that the command failed, and said why.
impl Command {
    fn say(&self, message: impl Into<String>) {
        self.logger.bare(Level::Info, message);
    }

    fn say_ids(&self, instances: &[InstanceLockInfo]) {
        instances.iter().for_each(|i| self.say(format!(" - {}", i.instance.instance_id)));
    }

    fn say_mismatched(&self, instances: &[InstanceLockInfo]) {
        self.say("Some instances on other displays match:");
        for InstanceLockInfo { instance, .. } in instances {
            self.say(format!(" - {} ({})", instance.instance_id, instance.display));
        }
    }

    fn runtime(&self) -> Option<RuntimeDir> {
        RuntimeDir::open(&self.program.env, &self.logger)
    }

    fn locate(&self) -> Option<String> {
        let config = &self.state.config;
        let selection =
            ConfigSelection { path: config.path.clone(), manifest: config.manifest.clone(), name: config.name.clone() };
        locate_config(&selection, &self.program.env, &self.program.cwd, &self.logger)
    }

    /// The display instances must be on, or nothing if it doesn't matter.
    fn display(&self) -> String {
        if self.state.config.any_display { String::new() } else { self.program.env.display_connection() }
    }

    /// The instance the command line names. One that ended is an option if `dead` is.
    fn select(&self, dead: bool, explain: bool) -> Option<InstanceLockInfo> {
        let runtime = self.runtime()?;
        if let Some(pid) = self.state.instance.pid {
            let found = runtime.check_lock(&runtime.by_pid().join(pid.to_string()));
            let found = found.filter(|i| dead || !i.is_dead());
            if found.is_none() && explain {
                self.say(format!("No instance found for pid {pid}"));
            }
            return found;
        }
        if !self.state.instance.id.is_empty() {
            return self.select_by_id(&runtime, dead, explain);
        }

        let config_path = self.locate()?;
        let by_path = runtime.by_path().join(path_id(&config_path));
        let Instances { live, mismatched, dead: mut ended } = runtime.collect(&by_path, &self.display());
        let use_ended = live.is_empty() && dead;
        let mut instances = if use_ended { ended.clone() } else { live };
        // Of those that ended, the last one is the one to look at.
        sort(&mut instances, self.state.config.newest || use_ended);
        if instances.is_empty() && explain {
            let config_path = quote(&config_path);
            if ended.len() > 1 {
                self.say(format!("No running instances for {config_path}"));
                self.say("Dead instances:");
                sort(&mut ended, self.state.config.newest);
                self.say_ids(&ended);
            } else if !mismatched.is_empty() {
                let display = quote(&self.program.env.display_connection());
                self.say(format!("No running instances for {config_path}  present on the current display {display}"));
                self.say_mismatched(&mismatched);
            } else {
                self.say(format!("No running instances for {config_path}"));
            }
        }
        instances.into_iter().next()
    }

    fn select_by_id(&self, runtime: &RuntimeDir, dead: bool, explain: bool) -> Option<InstanceLockInfo> {
        let id = &self.state.instance.id;
        let mut found = runtime.collect(&runtime.by_pid(), &self.display());
        for list in [&mut found.live, &mut found.mismatched, &mut found.dead] {
            list.retain(|i| i.instance.instance_id.starts_with(id));
        }
        let Instances { live, mismatched, dead: ended } = found;
        let mut instances = if live.is_empty() && dead { ended.clone() } else { live };
        if instances.len() == 1 {
            return instances.pop();
        }
        if !explain {
            return None;
        }

        let id = quote(id);
        if !instances.is_empty() {
            self.say(format!("More than one instance starts with {id}"));
            for info in &instances {
                let state = if info.is_dead() { "(dead)" } else { "" };
                self.say(format!(" - {} {state}", info.instance.instance_id));
            }
            return None;
        }
        if !mismatched.is_empty() {
            let display = quote(&self.program.env.display_connection());
            self.say(format!("No running instances on the current display {display} start with {id}"));
            self.say_mismatched(&mismatched);
        }
        if dead {
            self.say(format!("No instances start with {id}"));
        } else {
            self.say(format!("No running instances start with {id}"));
            if !ended.is_empty() {
                self.say("Some dead instances match:");
                self.say_ids(&ended);
            }
        }
        None
    }

    fn log(&mut self) -> Option<()> {
        let log = &self.state.log;
        let path = if log.file.is_empty() {
            let instance = self.select(true, true)?;
            self.runtime()?.instance(&instance.instance.instance_id).join("log.qslog")
        } else {
            let path = self.program.cwd.join(&log.file);
            if std::fs::File::open(&path).is_err() {
                self.logger.bare(Level::Critical, format!("Failed to open log file {}", quote(&log.file)));
                return None;
            }
            path
        };
        let options = ReadOptions {
            color: self.logger.color(),
            timestamps: log.timestamp,
            tail: usize::try_from(log.tail).unwrap_or(0),
            follow: log.follow,
            rules: log.readout_rules.clone(),
        };
        read_encoded_logs(&path, &options, &mut self.program.stdout, &self.logger).then_some(())
    }

    fn list(&mut self) -> Option<()> {
        let runtime = self.runtime()?;
        let all = self.state.instance.all;
        let mut config_path = String::new();
        let dir = if all {
            runtime.by_pid()
        } else {
            let Some(path) = self.locate() else {
                self.say("Use --all to list all instances.");
                return None;
            };
            config_path = path;
            runtime.by_path().join(path_id(&config_path))
        };
        let Instances { mut live, mut dead, .. } =
            runtime.collect(&dir, &if all { String::new() } else { self.display() });

        let newest = self.state.config.newest;
        sort(&mut live, newest);
        let instances = if self.state.instance.include_dead {
            sort(&mut dead, newest);
            dead.append(&mut live);
            dead
        } else {
            live
        };

        if instances.is_empty() {
            if all {
                self.say("No running instances.");
            } else {
                self.say(format!("No running instances for {}", quote(&config_path)));
                self.say("Use --all to list all instances.");
            }
        } else if self.state.json {
            _ = self.program.stdout.write_all(json(&instances).as_bytes());
        } else {
            instances.iter().for_each(|i| self.say(describe(i, !self.state.log.no_color)));
        }
        Some(())
    }

    fn connect(&self) -> Option<(Client, String)> {
        let instance = self.select(false, true)?.instance;
        let client = Client::connect(&self.runtime()?.ipc_path(&instance.instance_id), &self.logger).ok()?;
        Some((client, instance.instance_id))
    }

    fn kill(&mut self) -> Option<()> {
        let (client, id) = self.connect()?;
        client.kill();
        self.say(format!("Killed {id}"));
        Some(())
    }

    fn ipc(&mut self) -> Option<()> {
        let (mut client, _) = self.connect()?;
        let ipc = &self.state.ipc;
        let out = &mut self.program.stdout;
        let result: Result<(), Failed> = match ipc.action {
            IpcAction::Show => client.query_metadata(&ipc.target, &ipc.name),
            IpcAction::GetProperty => client.get_property(&ipc.target, &ipc.name, out),
            IpcAction::Wait => client.listen_to_signal(&ipc.target, &ipc.name, true, out),
            IpcAction::Listen => client.listen_to_signal(&ipc.target, &ipc.name, false, out),
            IpcAction::Call => client.call_function(&ipc.target, &ipc.name, &ipc.arguments, out),
        };
        // The C++ program ends with 0 whenever it could connect, and scripts may count on it.
        _ = result;
        Some(())
    }

    fn launch(self) -> Outcome {
        let Some(config_path) = self.locate() else { return Outcome::Exit(FAILURE) };
        if self.state.misc.no_duplicate && self.select(false, false).is_some() {
            self.say("An instance of this configuration is already running.");
            return Outcome::Exit(0);
        }
        Outcome::Launch(LaunchRequest {
            config_path,
            debug_port: self.state.debug.port,
            logger: self.logger,
            #[cfg(target_os = "linux")]
            daemon: None,
        })
    }

    fn tooling(self) -> Outcome {
        let request = self.locate().and_then(|config_path| {
            let header = ToolingHeader::read(&config_path, &self.program.env, &self.logger)?;
            Some(ToolingRequest { config_path, header, logger: self.logger })
        });
        request.map_or(Outcome::Exit(FAILURE), Outcome::Tooling)
    }
}

fn json(instances: &[InstanceLockInfo]) -> String {
    let instances: Vec<String> = instances
        .iter()
        .map(|InstanceLockInfo { instance, .. }| {
            format!(
                "    {{\n        \"config_path\": {},\n        \"id\": {},\n        \"launch_time\": {},\n        \
                 \"pid\": {},\n        \"shell_id\": {}\n    }}",
                json_string(&instance.config_path),
                json_string(&instance.instance_id),
                json_string(&instance.launch_time.iso()),
                instance.pid,
                json_string(&instance.shell_id)
            )
        })
        .collect();
    format!("[\n{}\n]\n", instances.join(",\n"))
}

fn describe(info: &InstanceLockInfo, color: bool) -> String {
    let instance = &info.instance;
    let gray = color && info.is_dead();
    let mut out = format!(
        "{}Instance {}{}:\n  Process ID: {}\n  Shell ID: {}\n  Config path: {}\n  Display connection: {}\n  \
         Launch time: {}",
        if gray { "\x1b[90m" } else { "" },
        instance.instance_id,
        if info.is_dead() { " (dead)" } else { "" },
        instance.pid,
        instance.shell_id,
        instance.config_path,
        instance.display,
        instance.launch_time.format()
    );
    if !info.is_dead() {
        let seconds = instance.launch_time.secs_to(DateTime::now());
        let (minutes, seconds) = (seconds / 60, seconds % 60);
        let (hours, minutes) = (minutes / 60, minutes % 60);
        _ = write!(out, " (running for {hours} hours, {minutes} minutes, {seconds} seconds)");
    }
    out + if gray { "\n\x1b[0m" } else { "\n" }
}
