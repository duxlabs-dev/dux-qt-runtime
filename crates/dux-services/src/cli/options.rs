//! The commands and options of `qs`.
//!
//! Ported from src/launch/parsecommand.cpp of dux-qt-runtime (LGPL-3.0-only).

use super::app::{AppId, Cli, Failure, Kind, OptionId, ROOT, Range, Value};
use crate::env::Env;

/// What the program should do instead of going on: a mistake in the arguments, or a request for help.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exit {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subcommand {
    Log,
    List,
    Kill,
    Tooling,
    Ipc,
    /// The old name of `ipc call`.
    Msg,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum IpcAction {
    Show,
    GetProperty,
    Wait,
    Listen,
    #[default]
    Call,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogState {
    pub timestamp: bool,
    pub no_color: bool,
    pub sparse: bool,
    pub verbosity: i64,
    /// Print all lines at 0.
    pub tail: i32,
    pub follow: bool,
    /// For what this process logs.
    pub rules: String,
    /// For the log that is read.
    pub readout_rules: String,
    pub file: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigState {
    pub path: String,
    pub manifest: String,
    pub name: String,
    pub newest: bool,
    pub any_display: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DebugState {
    pub port: Option<u16>,
    pub wait: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstanceState {
    pub id: String,
    pub pid: Option<i64>,
    pub all: bool,
    pub include_dead: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IpcState {
    pub action: IpcAction,
    pub target: String,
    /// Of the function, property or signal.
    pub name: String,
    pub arguments: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MiscState {
    pub check_compat: bool,
    pub print_version: bool,
    pub no_duplicate: bool,
    pub daemonize: bool,
}

/// A command line that was read without mistakes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandState {
    /// Nothing to launch a config.
    pub subcommand: Option<Subcommand>,
    pub log: LogState,
    pub config: ConfigState,
    pub debug: DebugState,
    pub instance: InstanceState,
    /// Print a list as JSON.
    pub json: bool,
    pub ipc: IpcState,
    pub misc: MiscState,
}

/// Where the value of an option goes.
#[derive(Clone, Copy)]
enum Field {
    LogTimestamp,
    LogNoColor,
    LogSparse,
    LogVerbosity,
    LogTail,
    LogFollow,
    LogRules,
    LogReadoutRules,
    LogFile,
    ConfigPath,
    ConfigManifest,
    ConfigName,
    ConfigNewest,
    ConfigAnyDisplay,
    DebugPort,
    DebugWait,
    InstanceId,
    InstancePid,
    InstanceAll,
    InstanceIncludeDead,
    Json,
    IpcTarget,
    IpcName,
    IpcArguments,
    IpcShowOld,
    CheckCompat,
    PrintVersion,
    NoDuplicate,
    Daemonize,
}

const CONFIG_SELECTION: &str = "Quickshell detects configurations as named directories under each XDG config \
directory as `<xdg dir>/quickshell/<config name>/shell.qml`.\n\n\
If `<xdg dir>/quickshell/shell.qml` exists, it will be registered as the \
'default' configuration, and no subdirectories will be considered. \
If --config is not passed, 'default' will be assumed.\n\n\
Alternatively, a config can be selected by path with --path.\n\n\
Examples:\n\
- `~/.config/quickshell/shell.qml` can be run with `qs`\n\
- `/etc/xdg/quickshell/myconfig/shell.qml` can be run with `qs -c myconfig`\n\
- `~/myshell/shell.qml` can be run with `qs -p ~/myshell`\n\
- `~/myshell/randomfile.qml` can be run with `qs -p ~/myshell/randomfile.qml`";

struct Builder {
    cli: Cli,
    fields: Vec<(OptionId, Field)>,
}

struct Commands {
    subcommands: [(AppId, Subcommand); 6],
    actions: [(AppId, IpcAction); 4],
}

impl Builder {
    fn add(
        &mut self,
        app: AppId,
        names: &'static str,
        kind: Kind,
        field: Field,
        description: &'static str,
    ) -> OptionId {
        let option = self.cli.option(app, names, kind, description);
        self.fields.push((option, field));
        option
    }

    fn config_selection(&mut self, app: AppId, filtering: bool) -> AppId {
        let group = self.cli.group(app, "Config Selection", CONFIG_SELECTION);
        let path = self.add(group, "-p,--path", Kind::Text, Field::ConfigPath, "Path to a QML file or config folder.");
        let name =
            self.add(group, "-c,--config", Kind::Text, Field::ConfigName, "Name of a quickshell configuration to run.");
        let manifest = self.add(
            group,
            "-m,--manifest",
            Kind::Text,
            Field::ConfigManifest,
            "[DEPRECATED] Path to a quickshell manifest.\n\
             If a manifest is specified, configs named by -c will point to its entries.\n\
             Defaults to $XDG_CONFIG_HOME/quickshell/manifest.conf",
        );
        for (option, env) in [(path, "QS_CONFIG_PATH"), (name, "QS_CONFIG_NAME"), (manifest, "QS_MANIFEST")] {
            self.cli.options[option].env = Some(env);
        }
        self.cli.exclude(name, path);
        self.cli.exclude(manifest, path);

        if filtering {
            self.add(
                group,
                "-n,--newest",
                Kind::Flag,
                Field::ConfigNewest,
                "Operate on the most recently launched instance instead of the oldest",
            );
            self.add(
                group,
                "--any-display",
                Kind::Flag,
                Field::ConfigAnyDisplay,
                "If passed, instances will not be filtered by the display connection they were launched on.",
            );
        }
        group
    }

    fn debug_options(&mut self, app: AppId) {
        let group = self.cli.group(app, "Debugging", "Options for QML debugging.");
        let description = "Open the given port for a QML debugger connection.";
        let port = self.add(group, "--debug", Kind::Int(32), Field::DebugPort, description);
        self.cli.options[port].env = Some("QS_DEBUG_PORT");
        self.cli.options[port].range = Some(Range { min: 0, max: 65535, description: "INT in [0 - 65535]" });
        let description = "Wait for a QML debugger to connect before executing the configuration.";
        let wait = self.add(group, "--waitfordebug", Kind::Flag, Field::DebugWait, description);
        self.cli.options[wait].needs.push(port);
    }

    fn logging_options(&mut self, app: AppId, hidden: bool) {
        let group = self.cli.group(app, if hidden { "" } else { "Logging" }, "");
        self.add(
            group,
            "--no-color",
            Kind::Flag,
            Field::LogNoColor,
            "Disables colored logging.\n\
             Colored logging can also be disabled by specifying a non empty value for the NO_COLOR environment \
             variable.",
        );
        let description = "Log timestamps with each message.";
        self.add(group, "--log-times", Kind::Flag, Field::LogTimestamp, description);
        let description = "Log rules to apply, in the format of QT_LOGGING_RULES.";
        self.add(group, "--log-rules", Kind::Text, Field::LogRules, description);
        self.add(
            group,
            "-v,--verbose",
            Kind::Count,
            Field::LogVerbosity,
            "Increases log verbosity.\n\
             -v will show INFO level internal logs.\n\
             -vv will show DEBUG level internal logs.",
        );
        let group = self.cli.group(app, "", "");
        self.add(group, "--no-detailed-logs", Kind::Flag, Field::LogSparse, "");
    }

    fn instance_selection(&mut self, app: AppId) -> AppId {
        let group = self.cli.group(app, "Instance Selection", "");
        self.add(
            group,
            "-i,--id",
            Kind::Text,
            Field::InstanceId,
            "The instance id to operate on.\n\
             You may also use a substring the id as long as it is unique, \
             for example \"abc\" will select \"abcdefg\".",
        );
        let description = "The process id of the instance to operate on.";
        self.add(group, "--pid", Kind::Int(64), Field::InstancePid, description);
        group
    }

    fn root_options(&mut self) {
        self.config_selection(ROOT, false);
        self.logging_options(ROOT, false);
        self.debug_options(ROOT);
        let group = self.cli.group(ROOT, "", "");
        self.add(group, "--private-check-compat", Kind::Flag, Field::CheckCompat, "");
        let description = "Print quickshell's version and exit.";
        self.add(ROOT, "-V,--version", Kind::Flag, Field::PrintVersion, description);
        let description = "Exit immediately if another instance of the given config is running.";
        self.add(ROOT, "-n,--no-duplicate", Kind::Flag, Field::NoDuplicate, description);
        let description = "Detach from the controlling terminal.";
        self.add(ROOT, "-d,--daemonize", Kind::Flag, Field::Daemonize, description);
    }

    fn log(&mut self) -> AppId {
        let log = self.cli.subcommand(ROOT, "log", "Print quickshell logs.");
        let file = self.add(log, "file", Kind::Text, Field::LogFile, "Log file to read.");
        let description = "Maximum number of lines to print, starting from the bottom.";
        let tail = self.add(log, "-t,--tail", Kind::Int(32), Field::LogTail, description);
        self.cli.options[tail].range = Some(Range { min: 1, max: i32::MAX.into(), description: "INT > 0" });
        let description = "Keep reading the log until the logging process terminates.";
        self.add(log, "-f,--follow", Kind::Flag, Field::LogFollow, description);
        let description = "Rules to apply to the log being read, in the format of QT_LOGGING_RULES.";
        self.add(log, "-r,--rules", Kind::Text, Field::LogReadoutRules, description);

        let instance = self.instance_selection(log);
        self.cli.apps[instance].excluded_options.push(file);
        let config = self.config_selection(log, true);
        self.cli.exclude_apps(config, instance);
        self.cli.apps[config].excluded_options.push(file);
        self.logging_options(log, false);
        log
    }

    fn list(&mut self) -> AppId {
        let list = self.cli.subcommand(ROOT, "list", "List running quickshell instances.");
        // The words run together in the C++ program too.
        let description = "List all instances.\nIf unspecified, only instances ofthe selected config will be listed.";
        let all = self.add(list, "-a,--all", Kind::Flag, Field::InstanceAll, description);
        self.add(list, "-j,--json", Kind::Flag, Field::Json, "Output the list as a json.");
        let description = "Include dead instances in the list.";
        self.add(list, "--show-dead", Kind::Flag, Field::InstanceIncludeDead, description);
        let config = self.config_selection(list, true);
        self.cli.apps[config].excluded_options.push(all);
        self.logging_options(list, true);
        list
    }

    /// The options of a command that talks to one instance.
    fn instance_options(&mut self, app: AppId) {
        let instance = self.instance_selection(app);
        let config = self.config_selection(app, true);
        self.cli.exclude_apps(config, instance);
        self.logging_options(app, true);
    }

    fn call_options(&mut self, app: AppId) {
        self.add(app, "target", Kind::Text, Field::IpcTarget, "The target to message.");
        self.add(app, "function", Kind::Text, Field::IpcName, "The function to call in the target.");
        self.add(app, "arguments", Kind::List, Field::IpcArguments, "Arguments to the called function.");
    }

    fn ipc(&mut self) -> (AppId, [(AppId, IpcAction); 4]) {
        let ipc = self.cli.subcommand(ROOT, "ipc", "Communicate with other Quickshell instances.");
        self.cli.apps[ipc].min_subcommands = 1;
        self.cli.apps[ipc].max_subcommands = 0;
        self.instance_options(ipc);

        let show = self.cli.subcommand(ipc, "show", "Print information about available IPC targets.");
        let call = self.cli.subcommand(ipc, "call", "Call an IpcHandler function.");
        self.call_options(call);

        let [wait, listen] =
            [("wait", "Wait for one IpcHandler signal."), ("listen", "Listen for IpcHandler signals.")].map(
                |(name, description)| {
                    let command = self.cli.subcommand(ipc, name, description);
                    self.add(command, "target", Kind::Text, Field::IpcTarget, "The target to listen on.");
                    self.add(command, "signal", Kind::Text, Field::IpcName, "The signal to listen for.");
                    command
                },
            );

        let property = self.cli.subcommand(ipc, "prop", "Manipulate IpcHandler properties.");
        self.cli.apps[property].min_subcommands = 1;
        let get = self.cli.subcommand(property, "get", "Read the value of a property.");
        self.add(get, "target", Kind::Text, Field::IpcTarget, "The target to read the property of.");
        self.add(get, "property", Kind::Text, Field::IpcName, "The property to read.");

        // In the order in which they win if several are given.
        let actions = [
            (show, IpcAction::Show),
            (get, IpcAction::GetProperty),
            (wait, IpcAction::Wait),
            (listen, IpcAction::Listen),
        ];
        (ipc, actions)
    }

    fn build(program: &str) -> (Self, Commands) {
        let mut builder = Self { cli: Cli::new(program), fields: Vec::new() };
        // Without a limit, arguments could be read as more subcommands.
        builder.cli.apps[ROOT].max_subcommands = 1;
        builder.root_options();

        let log = builder.log();
        let list = builder.list();
        let kill = builder.cli.subcommand(ROOT, "kill", "Kill quickshell instances.");
        builder.instance_options(kill);

        let tooling = builder.cli.subcommand(
            ROOT,
            "tooling",
            "Write the files qmlls and qmllint need for a config without launching it.\n\
             A running instance of the config already keeps them current.",
        );
        builder.config_selection(tooling, false);
        builder.logging_options(tooling, true);

        let (ipc, actions) = builder.ipc();

        let msg = builder.cli.subcommand(ROOT, "msg", "[DEPRECATED] Moved to `ipc call`.");
        builder.cli.apps[msg].requires_option = true;
        builder.call_options(msg);
        builder.add(
            msg,
            "-s,--show",
            Kind::Flag,
            Field::IpcShowOld,
            "Print information about a function or target if given, or all available targets if not.",
        );
        builder.instance_options(msg);

        let subcommands = [
            (log, Subcommand::Log),
            (list, Subcommand::List),
            (kill, Subcommand::Kill),
            (tooling, Subcommand::Tooling),
            (msg, Subcommand::Msg),
            (ipc, Subcommand::Ipc),
        ];
        (builder, Commands { subcommands, actions })
    }
}

impl CommandState {
    /// Reads a command line, whose first argument is the program itself.
    pub fn parse(arguments: &[String], env: &Env) -> Result<Self, Exit> {
        let (program, arguments) = arguments.split_first().map_or(("", &[][..]), |(p, a)| (p.as_str(), a));
        let (mut builder, commands) = Builder::build(program);
        builder.cli.parse(arguments, env).map_err(|failure| match failure {
            Failure::Help => Exit { code: 0, stdout: builder.cli.help(), stderr: String::new() },
            Failure::Error(code, message) => {
                let stderr = format!("{message}\nRun with --help for more information.\n");
                Exit { code, stdout: String::new(), stderr }
            }
        })?;

        let cli = &builder.cli;
        let mut state = Self::default();
        state.log.no_color = env.non_empty("NO_COLOR").is_some();
        let called = |app: AppId| cli.apps[app].parsed > 0;
        state.subcommand = commands.subcommands.iter().find(|(app, _)| called(*app)).map(|(_, s)| *s);
        if let Some((_, action)) = commands.actions.iter().find(|(app, _)| called(*app)) {
            state.ipc.action = *action;
        }
        for option in cli.in_order(ROOT) {
            if let Some((_, field)) = builder.fields.iter().find(|(o, _)| *o == option)
                && let Ok(Some(value)) = cli.options[option].value()
            {
                state.set(*field, value);
            }
        }
        Ok(state)
    }

    fn set(&mut self, field: Field, value: Value) {
        match (field, value) {
            (Field::LogTimestamp, Value::Flag(value)) => self.log.timestamp = value,
            (Field::LogNoColor, Value::Flag(value)) => self.log.no_color = value,
            (Field::LogSparse, Value::Flag(value)) => self.log.sparse = value,
            (Field::LogVerbosity, Value::Count(value)) => self.log.verbosity = value,
            (Field::LogTail, Value::Int(value)) => self.log.tail = i32::try_from(value).unwrap_or(i32::MAX),
            (Field::LogFollow, Value::Flag(value)) => self.log.follow = value,
            (Field::LogRules, Value::Text(value)) => self.log.rules = value,
            (Field::LogReadoutRules, Value::Text(value)) => self.log.readout_rules = value,
            (Field::LogFile, Value::Text(value)) => self.log.file = value,
            (Field::ConfigPath, Value::Text(value)) => self.config.path = value,
            (Field::ConfigManifest, Value::Text(value)) => self.config.manifest = value,
            (Field::ConfigName, Value::Text(value)) => self.config.name = value,
            (Field::ConfigNewest, Value::Flag(value)) => self.config.newest = value,
            (Field::ConfigAnyDisplay, Value::Flag(value)) => self.config.any_display = value,
            (Field::DebugPort, Value::Int(value)) => self.debug.port = u16::try_from(value).ok(),
            (Field::DebugWait, Value::Flag(value)) => self.debug.wait = value,
            (Field::InstanceId, Value::Text(value)) => self.instance.id = value,
            // -1 stands for none.
            (Field::InstancePid, Value::Int(value)) => self.instance.pid = Some(value).filter(|v| *v != -1),
            (Field::InstanceAll, Value::Flag(value)) => self.instance.all = value,
            (Field::InstanceIncludeDead, Value::Flag(value)) => self.instance.include_dead = value,
            (Field::Json, Value::Flag(value)) => self.json = value,
            (Field::IpcTarget, Value::Text(value)) => self.ipc.target = value,
            (Field::IpcName, Value::Text(value)) => self.ipc.name = value,
            (Field::IpcArguments, Value::List(value)) => self.ipc.arguments = value,
            (Field::IpcShowOld, Value::Flag(true)) => self.ipc.action = IpcAction::Show,
            (Field::CheckCompat, Value::Flag(value)) => self.misc.check_compat = value,
            (Field::PrintVersion, Value::Flag(value)) => self.misc.print_version = value,
            (Field::NoDuplicate, Value::Flag(value)) => self.misc.no_duplicate = value,
            (Field::Daemonize, Value::Flag(value)) => self.misc.daemonize = value,
            _ => {}
        }
    }
}
