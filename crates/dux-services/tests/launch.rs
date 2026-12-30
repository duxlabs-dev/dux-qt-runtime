//! From a command line to an instance that others find.
#![cfg(unix)]

#[cfg(target_os = "linux")]
use std::process::Command;

use dux_services::cli::{Outcome, Output, Program};
use dux_services::debuginfo::BuildInfo;
use dux_services::env::Env;
use dux_services::launch::{EnvChange, Launch};
use dux_services::log::Logger;
use dux_services::paths::path_id;
use dux_services::qt::time::DateTime;

mod common;
use common::{SharedOutput, TempDir, logger};

fn env(dir: &TempDir) -> Env {
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    std::fs::create_dir_all(dir.path().join("run")).unwrap();
    Env::from_iter([("XDG_RUNTIME_DIR", path("run")), ("HOME", path("home"))])
}

fn run(dir: &TempDir, arguments: &[&str]) -> (Outcome, String) {
    let output = SharedOutput::default();
    let program = Program {
        env: env(dir),
        cwd: dir.path().to_owned(),
        build: BuildInfo { revision: "abc".into(), distributor: "Me".into(), ..Default::default() },
        stdout: Output::new(output.clone()),
        stderr: Output::new(output.clone()),
    };
    let arguments: Vec<String> = ["qs"].iter().chain(arguments).map(|a| a.to_string()).collect();
    (program.run(&arguments), output.take())
}

#[test]
fn an_unreadable_manifest_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let dir = TempDir::new();
    let config = env(&dir).app_config();
    std::fs::create_dir_all(&config).unwrap();
    let manifest = config.join("manifest.conf");
    std::fs::write(&manifest, "bar = bar\n").unwrap();
    std::fs::set_permissions(&manifest, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads it all the same.
    if std::fs::read(&manifest).is_ok() {
        return;
    }
    let (_, said) = run(&dir, &["-c", "bar"]);
    assert!(said.contains(&format!("Could not open manifest at path {manifest:?}")), "{said}");
}

#[test]
fn a_launch_prepares_an_instance() {
    let dir = TempDir::new();
    let config = dir.write(
        "home/.config/quickshell/bar/shell.qml",
        "//@ pragma ShellId my-bar\n//@ pragma DataDir $BASE/bar\n//@ pragma DropExpensiveFonts\n\
         //@ pragma Env QS_DISABLE_RENDER_CONTROL = 1\n//@ pragma RenderControl\nimport Quickshell\n",
    );
    let (Outcome::Launch(request), _) = run(&dir, &["-c", "bar", "--debug", "99", "--waitfordebug"]) else {
        panic!("no launch")
    };
    assert_eq!(request.config_path, config.to_str().unwrap());
    assert_eq!(request.debug_port, Some(99));

    let (logger, _) = logger();
    let launch = Launch::prepare(&request.config_path, DateTime::now(), &env(&dir), &logger).unwrap();
    let runtime = launch.paths.runtime().unwrap();
    let id = &launch.paths.instance().instance_id;
    let instance_dir = runtime.root().join("by-id").join(id).canonicalize().unwrap();
    for link in [
        runtime.root().join("by-shell/my-bar").join(id),
        runtime.by_pid().join(std::process::id().to_string()),
        runtime.by_path().join(path_id(&request.config_path)).join(id),
    ] {
        assert_eq!(link.canonicalize().unwrap(), instance_dir);
    }
    assert!(!launch.pragmas.render_control);
    assert_eq!(launch.paths.shell_data_dir(), launch.env.data_home().join("bar"));
    assert!(launch.paths.shell_cache_dir().ends_with("quickshell/by-shell/my-bar"));

    let fonts = instance_dir.join("fonts-override.conf");
    assert!(std::fs::read_to_string(&fonts).unwrap().contains("/etc/fonts/fonts.conf</include>"));
    let last = launch.env_changes.last().unwrap();
    assert!(matches!(last, EnvChange::Set(name, path) if name == "FONTCONFIG_FILE" && path.ends_with("override.conf")));

    // Before the lock is taken, the instance does not count as one.
    let all = || runtime.collect(&runtime.by_pid(), "");
    assert_eq!((all().live.len(), all().dead.len()), (0, 0));
    let _lock = launch.paths.create_lock().unwrap();
    assert_eq!(runtime.check_lock(&instance_dir).unwrap().instance, *launch.paths.instance());
}

#[test]
fn a_command_without_a_config_fails() {
    let dir = TempDir::new();
    let (outcome, text) = run(&dir, &["-c", "none"]);
    assert!(matches!(outcome, Outcome::Exit(-1)));
    assert_eq!(text, "Could not find \"none\" config directory in any valid config path.\n");
    assert!(Launch::prepare("/no/such/shell.qml", DateTime::now(), &env(&dir), &Logger::default()).is_none());
}

#[test]
fn the_version_names_its_origin() {
    let dir = TempDir::new();
    let (_, text) = run(&dir, &["--version"]);
    assert_eq!(text, "Quickshell 0.4.93 (revision abc, distributed by Me)\n");
    let (_, text) = run(&dir, &["--version", "-v"]);
    assert!(text.starts_with("===== Version Information =====\nQuickshell: 0.4.93 (revision abc"), "{text}");
}

#[test]
fn tooling_reads_the_same_header() {
    let dir = TempDir::new();
    dir.write("conf/shell.qml", "//@ pragma ShellId x\n//@ pragma DefaultEnv HOME = a\n//@ pragma Env B = c\n");
    let (Outcome::Tooling(request), _) = run(&dir, &["tooling", "-p", "conf"]) else { panic!("no tooling") };
    assert_eq!(request.header.shell_id, "x");
    assert_eq!(request.header.env_changes, [EnvChange::Set("B".into(), "c".into())]);
}

/// Runs in a process of its own, as it forks.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "started by another test"]
fn daemon_process() {
    let Some(marker) = std::env::var_os("DUX_TEST_DAEMON") else { return };
    let arguments = ["qs", "-d", "-p", "conf"].map(str::to_owned);
    match Program::current(BuildInfo::default()).run(&arguments) {
        Outcome::Launch(request) => {
            let leads_session = rustix::process::getsid(None).unwrap() == rustix::process::getpid();
            std::fs::write(marker, format!("{leads_session}")).unwrap();
            request.daemon.unwrap().ready(7).unwrap();
            std::process::exit(0);
        }
        Outcome::Exit(code) => std::process::exit(code),
        Outcome::Tooling(_) | Outcome::Crashed(_) => unreachable!(),
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_daemon_passes_on_its_exit_code() {
    let dir = TempDir::new();
    dir.write("conf/shell.qml", "");
    let start = |marker: &str| {
        let marker = dir.path().join(marker);
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "daemon_process", "--ignored", "--nocapture"])
            .current_dir(dir.path())
            .env("DUX_TEST_DAEMON", &marker)
            .env("XDG_RUNTIME_DIR", dir.path())
            .output()
            .unwrap()
            .status;
        (status.code(), std::fs::read_to_string(marker).ok())
    };
    assert_eq!(start("marker"), (Some(7), Some("true".into())));
    std::fs::remove_file(dir.path().join("conf/shell.qml")).unwrap();
    assert_eq!(start("other"), (Some(255), None));
}
