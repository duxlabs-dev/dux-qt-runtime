//! Checks against the C++ runtime, both ways round. They need its binary:
//!
//! ```sh
//! DUX_QS=/path/to/dux-qt-runtime cargo test -p dux-services --test cpp_compat -- --ignored
//! ```
#![cfg(target_os = "linux")]

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use dux_services::cli::{Outcome, Output as CommandOutput, Program};
use dux_services::debuginfo::BuildInfo;
use dux_services::desktop::DesktopEntries;
use dux_services::env::Env;
use dux_services::icons::IconThemeIndex;
use dux_services::instance::{InstanceInfo, instance_id};
use dux_services::ipc::{Client, Event, IpcRegistry, IpcValue, Server, WireFunction, WireProperty, WireTarget};
use dux_services::log::{Category, Level, LogConfig, Logger, ReadOptions, read_encoded_logs};
use dux_services::paths::{DirOverrides, RuntimeDir, ShellPaths, path_id};
use dux_services::qt::color::Color;
use dux_services::qt::time::DateTime;
use dux_services::quantizer::{Image, Rect, Request, quantize};

mod common;
use common::dbus::Running;
use common::{SharedOutput, TempDir, logger};

const SHELL: &str = r#"
import QtQuick
import Quickshell
import Quickshell.Io
ShellRoot {
    IpcHandler {
        target: "demo"
        property real ratio: 0.25
        function add(a: int, b: int): int { return a + b; }
        function join(a: string, c: color): string { return a + c; }
    }
    Component.onCompleted: console.warn("héllo from qml")
}
"#;

struct Setup {
    dir: TempDir,
    qs: PathBuf,
    env: Env,
}

impl Setup {
    fn new() -> Self {
        let dir = TempDir::new();
        let qs = std::env::var_os("DUX_QS").expect("DUX_QS names the C++ runtime").into();
        for name in ["run", "home"] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        let path = |name| dir.path().join(name).to_str().unwrap().to_owned();
        let env = [
            ("XDG_RUNTIME_DIR", path("run")),
            ("HOME", path("home")),
            ("QT_QPA_PLATFORM", "offscreen".into()),
            ("LC_ALL", "C.UTF-8".into()),
            ("PATH", std::env::var("PATH").unwrap()),
        ];
        let env = env.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        Self { dir, qs, env }
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let mut command = Command::new(&self.qs);
        command.args(arguments).env_clear().envs(self.env.iter()).current_dir(self.dir.path());
        command
    }

    /// Runs the C++ command, and returns its stdout followed by its stderr.
    fn cpp(&self, arguments: &[&str]) -> String {
        let Output { stdout, stderr, .. } = self.command(arguments).output().unwrap();
        String::from_utf8(stdout).unwrap() + &String::from_utf8(stderr).unwrap()
    }

    /// Runs the same command here.
    fn rust(&self, arguments: &[&str], env: &Env) -> (i32, String) {
        let output = SharedOutput::default();
        let program = Program {
            env: env.clone(),
            cwd: self.dir.path().to_owned(),
            build: BuildInfo::default(),
            stdout: CommandOutput::new(output.clone()),
            stderr: CommandOutput::new(output.clone()),
        };
        let arguments: Vec<String> = ["qs"].iter().chain(arguments).map(|a| a.to_string()).collect();
        let Outcome::Exit(code) = program.run(&arguments) else { panic!("{arguments:?} does not end") };
        (code & 0xff, output.take())
    }
}

struct Registry;

impl IpcRegistry for Registry {
    fn targets(&self) -> Vec<WireTarget> {
        let functions = vec![WireFunction {
            name: "shout".into(),
            return_type: "string".into(),
            arguments: vec![("text".into(), "string".into())],
        }];
        let properties = vec![WireProperty { name: "tint".into(), type_name: "color".into() }];
        vec![WireTarget { name: "rust".into(), functions, properties, signals: Vec::new() }]
    }

    fn call(&mut self, _: &str, _: &str, arguments: Vec<IpcValue>) -> IpcValue {
        IpcValue::String(arguments[0].to_string().to_uppercase())
    }

    fn read_property(&mut self, _: &str, _: &str) -> IpcValue {
        IpcValue::Color(dux_services::qt::color::Color::rgb(1, 2, 3))
    }
}

#[test]
#[ignore = "needs the C++ runtime"]
fn cpp_commands_reach_a_rust_instance() {
    let setup = Setup::new();
    let config = setup.dir.write("conf/shell.qml", "").to_str().unwrap().to_owned();
    let output = SharedOutput::default();
    let log_config = LogConfig { color: false, output: Box::new(output.clone()), ..Default::default() };
    let logger = Logger::new(&setup.env, log_config);

    let launch_time = DateTime::now();
    let path_id = path_id(&config);
    let instance = InstanceInfo {
        instance_id: instance_id(std::process::id(), launch_time),
        config_path: config.clone(),
        shell_id: path_id.clone(),
        app_id: "org.quickshell".into(),
        launch_time,
        pid: std::process::id() as i32,
        display: setup.env.display_connection(),
    };
    let id = instance.instance_id.clone();
    let paths = ShellPaths::new(&setup.env, instance, path_id.clone(), DirOverrides::default(), &logger);
    paths.link_run_dir();
    paths.link_path_dir();
    logger.init_files(&paths.instance_run_dir().unwrap());
    let lock = paths.create_lock().unwrap();
    let category = Category::new("quickshell.test", Level::Warning);
    logger.log(&category, Level::Debug, "a hidden message");
    logger.log_dynamic("qml", Level::Debug, Level::Warning, "wärning 🦀".into());

    let server = Server::start(
        &paths.runtime().unwrap().ipc_path(&id),
        setup.env.io(),
        &logger,
        dux_services::service::noop_waker(),
    )
    .unwrap();
    let killed = Arc::new(AtomicBool::new(false));
    let was_killed = killed.clone();
    let owner = std::thread::spawn(move || {
        loop {
            for event in server.drain() {
                match event {
                    Event::Request(request) => request.answer(Some(&mut Registry)),
                    Event::Exit(_) => {
                        was_killed.store(true, Ordering::Release);
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    });

    let list = setup.cpp(&["list", "--all"]);
    assert!(list.contains(&format!("Instance {id}:")), "{list}");
    assert!(list.contains(&format!("Process ID: {}", std::process::id())), "{list}");
    assert!(list.contains(&format!("Shell ID: {}", path_id)), "{list}");
    let ipc = |more: &[&str]| setup.cpp(&[&["ipc", "-p", "conf"], more].concat());
    assert_eq!(ipc(&["show"]), "target rust\n  function shout(text: string): string\n  property tint: color\n");
    assert_eq!(ipc(&["call", "rust", "shout", "hey ü"]), "HEY Ü\n");
    assert_eq!(ipc(&["prop", "get", "rust", "tint"]), "#ff010203\n");
    let log = setup.cpp(&["log", "-p", "conf", "--no-color", "-r", "quickshell.test.debug=true"]);
    assert!(log.contains("a hidden message") && log.contains("wärning 🦀"), "{log}");
    let shown = setup.cpp(&["log", "-p", "conf", "--no-color"]);
    assert!(!shown.contains("a hidden message") && shown.contains("wärning 🦀"), "{shown}");
    assert_eq!(setup.cpp(&["kill", "-p", "conf", "--no-color"]).lines().last(), Some(&*format!("Killed {id}")));
    assert!(killed.load(Ordering::Acquire));
    owner.join().unwrap();
    drop(lock);
}

#[test]
#[ignore = "needs the C++ runtime"]
fn rust_reaches_a_cpp_instance() {
    let setup = Setup::new();
    let config = setup.dir.write("conf/shell.qml", SHELL).to_str().unwrap().to_owned();
    let mut child =
        Running(setup.command(&["-p", "conf"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let (logger, output) = logger();
    let runtime = RuntimeDir::open(&setup.env, &logger).unwrap();
    let by_path = runtime.by_path().join(path_id(&config));

    let start = Instant::now();
    let instance = loop {
        let mut found = runtime.collect(&by_path, "");
        if let Some(instance) = found.live.pop() {
            break instance;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "the C++ runtime did not start");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(instance.pid, Some(child.0.id() as i32));
    assert_eq!(instance.instance.config_path, config);
    assert_eq!(instance.instance.shell_id, path_id(&config));
    assert_eq!(instance.instance.instance_id, instance_id(child.0.id(), instance.instance.launch_time));
    assert!((DateTime::now().0 - instance.instance.launch_time.0).abs() < 60_000);

    let id = &instance.instance.instance_id;
    let connect = || loop {
        match Client::connect(&runtime.ipc_path(id), &logger) {
            Ok(client) => break client,
            Err(_) => assert!(start.elapsed() < Duration::from_secs(30), "no IPC server"),
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    while connect().query_metadata("", "").is_err() {
        assert!(start.elapsed() < Duration::from_secs(30), "no config was loaded");
        std::thread::sleep(Duration::from_millis(20));
    }
    let shown = output.take();
    // The C++ side keeps functions in a hash, so their order varies.
    let mut lines: Vec<&str> = shown.lines().rev().take(5).collect();
    lines.sort();
    let expected = [
        "  function add(a: int, b: int): int",
        "  function join(a: string, c: color): string",
        "  property ratio: real",
        "  signal ratioChanged()",
        "target demo",
    ];
    assert_eq!(lines, expected);

    let mut out = Vec::new();
    connect().call_function("demo", "add", &["2".into(), "40".into()], &mut out).unwrap();
    connect().call_function("demo", "join", &["ü".into(), "f00".into()], &mut out).unwrap();
    connect().get_property("demo", "ratio", &mut out).unwrap();
    assert_eq!(String::from_utf8_lossy(&out), "42\nü#ff0000\n0.25\n");
    assert!(connect().call_function("demo", "add", &["2".into()], &mut out).is_err());
    let few = "Too few arguments provided (2 required but 1 were provided.)\n\
               Function definition: function add(a: int, b: int): int\n";
    assert_eq!(output.take(), few);

    // Both read the same log, with everything in it.
    let path = runtime.instance(id).join("log.qslog");
    let read = |rules: &str, timestamps| {
        let mut out = Vec::new();
        let options = ReadOptions { rules: rules.into(), timestamps, ..Default::default() };
        assert!(read_encoded_logs(&path, &options, &mut out, &logger));
        String::from_utf8(out).unwrap()
    };
    assert!(read("", false).contains("héllo from qml"));
    // No messages are added while the two read, as nothing talks to the instance.
    let rules = "quickshell.*=true";
    let cpp = || setup.cpp(&["log", "-p", "conf", "--no-color", "--log-times", "-r", rules]);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(read(rules, true), cpp());

    // Following ends with the instance.
    let follow_path = path.clone();
    let follower = std::thread::spawn(move || {
        let mut out = Vec::new();
        let options = ReadOptions { follow: true, ..Default::default() };
        let whole = read_encoded_logs(&follow_path, &options, &mut out, &Logger::default());
        (whole, String::from_utf8(out).unwrap())
    });
    connect().kill();
    assert!(child.0.wait().unwrap().success());
    let (whole, followed) = follower.join().unwrap();
    assert!(whole && followed.contains("Exiting due to IPC request."), "{followed}");
    assert_eq!(runtime.collect(&by_path, "").dead.len(), 1);
}

/// Waits until a config runs, and returns the id of its instance.
fn wait_for(runtime: &RuntimeDir, config: &str, pid: u32) -> String {
    let start = Instant::now();
    loop {
        let found = runtime.collect(&runtime.by_path().join(path_id(config)), "").live;
        if let Some(instance) = found.into_iter().find(|i| i.pid == Some(pid as i32)) {
            let id = instance.instance.instance_id;
            let client = Client::connect(&runtime.ipc_path(&id), &Logger::default());
            if client.is_ok_and(|mut c| c.query_metadata("", "").is_ok()) {
                return id;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(30), "the C++ runtime did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Every command prints the same as the C++ one, about the same instances.
#[test]
#[ignore = "needs the C++ runtime"]
fn commands_print_the_same() {
    let setup = Setup::new();
    let config = setup.dir.write("conf/shell.qml", SHELL).to_str().unwrap().to_owned();
    setup.dir.write("home/.config/quickshell/named/shell.qml", "import Quickshell\nShellRoot {}\n");
    setup.dir.write("dirs/quickshell/shell.qml", "");
    setup.dir.write("manifest", "# comment\n\nmine = conf/shell.qml\nlost = nowhere\n");
    setup.dir.write("bad-manifest", "a = b = c\n");
    setup.dir.write("not-a-log", "\u{9}garbage");
    let start = || Running(setup.command(&["-p", "conf"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let runtime = RuntimeDir::open(&setup.env, &Logger::default()).unwrap();

    // Two that ended and two that run, launched in different seconds.
    let mut ids = Vec::new();
    let mut running = Vec::new();
    for i in 0..4 {
        let child = start();
        ids.push(wait_for(&runtime, &config, child.0.id()));
        if i >= 2 {
            running.push(child);
        }
        std::thread::sleep(Duration::from_millis(1100));
    }
    let pid = running[0].0.id().to_string();
    let dead_log = runtime.instance(&ids[0]).join("log.log").to_str().unwrap().to_owned();
    let (dead, live) = (ids[0].as_str(), ids[2].as_str());

    let commands: &[&[&str]] = &[
        &["list"],
        &["list", "-p", "conf"],
        &["list", "-p", "conf/../conf/"],
        &["list", "-p", "conf", "-n"],
        &["list", "-p", "conf", "--show-dead"],
        &["list", "-p", "conf", "--show-dead", "--no-color"],
        &["list", "-p", "conf", "-j", "--show-dead"],
        &["list", "--all"],
        &["list", "--all", "--json"],
        &["list", "-c", "named"],
        &["list", "-c", "missing"],
        &["list", "-p", "missing"],
        &["list", "-m", "manifest", "-c", "mine"],
        &["list", "-m", "manifest", "-c", "lost"],
        &["list", "-m", "manifest", "-c", "none"],
        &["list", "-m", "bad-manifest", "-c", "a"],
        &["list", "-m", "no-manifest"],
        &["kill", "--pid", "1"],
        &["kill", "-i", "zz"],
        &["kill", "-i", dead],
        &["kill", "-c", "named"],
        &["kill", "-i", ""],
        &["ipc", "show"],
        &["ipc", "-i", live, "call", "demo", "add", "1", "2"],
        &["ipc", "--pid", &pid, "call", "demo", "add", "1", "x"],
        &["ipc", "--pid", &pid, "call", "demo", "add"],
        &["ipc", "-p", "conf", "call", "demo", "nope"],
        &["ipc", "-p", "conf", "call", "nope", "nope"],
        &["ipc", "-p", "conf", "call"],
        &["ipc", "-p", "conf", "call", "demo"],
        &["ipc", "-p", "conf", "show", "-v"],
        &["ipc", "-p", "conf", "prop", "get", "demo", "ratio"],
        &["ipc", "-p", "conf", "prop", "get", "demo", "nope"],
        &["ipc", "-p", "conf", "prop", "get"],
        &["ipc", "-p", "conf", "wait", "demo", "nope"],
        &["ipc", "-p", "conf", "listen"],
        &["msg", "-p", "conf", "demo", "join", "a", "blue"],
        &["msg", "-p", "conf", "-s", "demo", "add"],
        &["log", "-p", "conf"],
        &["log", "-p", "conf", "-n", "--log-times", "--no-color"],
        &["log", "-p", "conf", "-t", "3", "-r", "quickshell.*=true"],
        &["log", "-i", dead, "-r", "*.info=true;broken;x.y.z=1"],
        &["log", "--pid", "1"],
        &["log", "missing-file"],
        &["log", "not-a-log"],
        &["log", &dead_log],
        &["-c", "missing"],
    ];
    let environments = [
        setup.env.clone(),
        setup.env.with("DISPLAY", ":7"),
        setup.env.with("XDG_CONFIG_DIRS", setup.dir.path().join("dirs").to_str().unwrap()),
        setup.env.with("QT_LOGGING_RULES", "*.debug=true"),
    ];
    let failure = |env: &Env, command: &[&str]| {
        let cpp = || {
            // One that launches a config after all must not run forever.
            let mut limited = Command::new("timeout");
            limited.arg("20").arg(&setup.qs).args(command).current_dir(setup.dir.path());
            let output = limited.env_clear().envs(env.iter()).output().unwrap();
            let text = String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned();
            (output.status.code().unwrap(), comparable(&text))
        };
        let rust = || {
            let (code, text) = setup.rust(command, env);
            (code, comparable(&text))
        };
        // A second may pass between the two.
        let same = (0..3).any(|_| cpp() == rust());
        (!same).then(|| {
            let ((cpp_code, cpp), (rust_code, rust)) = (cpp(), rust());
            format!("{command:?}\n--- C++ {cpp_code}\n{cpp}\n--- Rust {rust_code}\n{rust}\n")
        })
    };
    let mut cases: Vec<_> = environments.iter().flat_map(|env| commands.iter().map(move |c| (env, *c))).collect();
    // On another display, this would launch another instance.
    cases.push((&setup.env, &["-p", "conf", "-n"]));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let failures: Vec<String> = std::thread::scope(|scope| {
        let work = || {
            let next = || cases.get(next.fetch_add(1, Ordering::Relaxed));
            std::iter::from_fn(next).filter_map(|(env, command)| failure(env, command)).collect::<Vec<_>>()
        };
        let threads: Vec<_> = (0..6).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    assert!(failures.is_empty(), "{} differ\n{}", failures.len(), failures.join("\n"));
}

/// Leaves out what differs by design: messages about the inner workings.
fn comparable(text: &str) -> String {
    let inner = ["quickshell.paths", "quickshell.logging", "quickshell.ipc", "qt.", "QStandardPaths"];
    let mut lines: Vec<&str> = text.lines().filter(|l| !inner.iter().any(|i| l.contains(i))).collect();
    // Functions are described in the order of a hash.
    if text.starts_with("target ") {
        lines.sort();
    }
    lines.join("\n")
}

/// The applications and icons of this machine, and some odd entries.
#[test]
#[ignore = "needs the C++ runtime"]
fn applications_and_icons_are_the_same() {
    let setup = Setup::new();
    let entry = |lines: &str| format!("[Desktop Entry]\nType=Application\n{lines}\n");
    for (name, text) in [
        (
            "odd",
            entry("Name=a\nName[de]=b\nName[de_AT]=c\nName[C]=d\nExec=sh -c \"a\\\\\\\\b \\\\$x\" 'q r' %U %% a\\ b"),
        ),
        ("sub/dir/deep.tar", entry("Name = spaced \nKeywords=;a;;b;\nTerminal=True\nX[y=1\nBroken")),
        (
            "actions",
            entry(
                "Name=A\nActions=y;x;z;y;\n[Desktop Action x]\nName=X\nExec=x \"\\s\\q\"\n[Desktop Action y]\nName=Y",
            ),
        ),
        ("Case", entry("Name=Upper")),
        ("link", "[Desktop Entry]\nType=Link\nName=n\n".into()),
        ("firefox", entry("Hidden=true\nName=gone")),
    ] {
        setup.dir.write(&format!("home/.local/share/applications/{name}.desktop"), text);
    }

    let mut entries = DesktopEntries::start(&setup.env, &Logger::default(), dux_services::service::noop_waker());
    entries.wait();
    _ = entries.drain();
    let mut index = IconThemeIndex::start(&setup.env, "Yaru", &Logger::default(), dux_services::service::noop_waker());
    index.file("");
    let start = Instant::now();
    while index.revision() == 0 {
        _ = index.drain();
        assert!(start.elapsed() < Duration::from_secs(30), "no scan was published");
        std::thread::sleep(Duration::from_millis(10));
    }
    let find = ["-L", "/usr/share/icons/Yaru", "/usr/share/icons/hicolor", "/usr/share/pixmaps", "-type", "f"];
    let installed = String::from_utf8(Command::new("find").args(find).output().unwrap().stdout).unwrap();
    let mut names: Vec<&str> =
        installed.lines().filter_map(|l| Some(l.rsplit_once('/')?.1.rsplit_once('.')?.0)).collect();
    names.sort();
    names.dedup();
    let icons: Vec<String> = entries.applications().map(|e| e.icon.clone()).collect();
    names.extend(icons.iter().map(String::as_str));

    let qml = r#"
import QtQuick
import Quickshell
import Quickshell.Io
ShellRoot {
    Component.onCompleted: Quickshell.iconTheme = "Yaru"
    IpcHandler {
        target: "demo"
        function entries(): string {
            const all = [...DesktopEntries.applications.values].sort((a, b) => a.id < b.id ? -1 : 1);
            return all.map(e => [e.id, e.name, e.genericName, e.startupClass, e.comment, e.icon, e.execString,
                e.command.join("|"), e.workingDirectory, e.runInTerminal, e.categories.join("|"),
                e.keywords.join("|"), e.actions.map(a => [a.id, a.name, a.icon, a.command.join("|")].join("~")).join("|")]
                .join("\t")).join("\n");
        }
        function icons(from: int): string {
            Quickshell.iconFile("");
            return Quickshell.iconIndexRevision == 0 ? "" : NAMES.slice(from, from + 200).map(n => Quickshell.iconFile(n)).join("\n");
        }
    }
}
"#;
    let quoted: Vec<String> = names.iter().map(|n| dux_services::qt::text::json_string(n)).collect();
    setup.dir.write("conf/shell.qml", qml.replace("NAMES", &format!("[{}]", quoted.join(","))));
    let _child = Running(setup.command(&["-p", "conf"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let ask = |call: &[&str], lines: usize| loop {
        let answer = setup.cpp(&[&["ipc", "-p", "conf", "call", "demo"], call].concat());
        if answer.split('\n').count() > lines {
            break answer;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "no answer: {answer}");
        std::thread::sleep(Duration::from_millis(100));
    };

    let ours = entries.applications().map(|e| {
        let actions = e.actions.iter().map(|a| [&*a.id, &a.name, &a.icon, &a.command.join("|")].join("~"));
        let fields = [
            &*e.id,
            &e.name,
            &e.generic_name,
            &e.startup_class,
            &e.comment,
            &e.icon,
            &e.exec_string,
            &e.command.join("|"),
            &e.working_directory,
            &e.run_in_terminal.to_string(),
            &e.categories.join("|"),
            &e.keywords.join("|"),
            &actions.collect::<Vec<_>>().join("|"),
        ];
        fields.join("\t")
    });
    let ours = ours.collect::<Vec<_>>().join("\n");
    let theirs = ask(&["entries"], 5);
    assert!(ours.lines().count() > 5);
    for (ours, theirs) in ours.lines().zip(theirs.lines()) {
        assert_eq!(ours, theirs);
    }
    assert_eq!(ours.lines().count(), theirs.trim_end().lines().count());

    let mut found = 0;
    // The C++ side drops the end of long answers.
    for (from, names) in (0..).step_by(200).zip(names.chunks(200)) {
        let answer = ask(&["icons", &from.to_string()], names.len());
        for (name, theirs) in names.iter().zip(answer.split('\n')) {
            let ours = index.file(name).unwrap_or_default();
            found += usize::from(!ours.is_empty());
            // A file reached by two paths of the same rank is a tie, which the C++ side leaves to the file system.
            let real = |path: &str| std::fs::canonicalize(path).ok();
            assert!(ours == theirs || real(&ours) == real(theirs), "{name}: {ours} is not {theirs}");
        }
    }
    assert!(found > 100, "only {found} icons are installed");
}

/// Equal but for what sorting equal pixels and resampling leave open.
#[test]
#[ignore = "needs the C++ runtime"]
fn quantized_colors_are_close() {
    let (width, height) = (240u32, 150u32);
    let pixels: Vec<[u8; 4]> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| [(x * 255 / width) as u8, (y * y / 90) as u8, ((x * 7 + y * 13) % 97 + (x / 60) * 50) as u8, 255])
        .collect();
    let setup = Setup::new();
    let ppm: Vec<u8> = pixels.iter().flat_map(|p| p[..3].to_vec()).collect();
    setup.dir.write("conf/image.ppm", [format!("P6 {width} {height} 255\n").as_bytes(), &ppm].concat());
    let image = Image { width, height, pixels };

    let rect = |x, y, width, height| Some(Rect { x, y, width, height });
    let cases = [
        (0.0, None, 0),
        (3.0, None, 0),
        (2.5, rect(20, 30, 100, 50), 0),
        (4.0, None, 64),
        (2.0, rect(100, 0, 40, 120), 32),
        (1.0, None, 1000),
    ];
    let quantizers = cases.iter().map(|(depth, rect, size)| {
        let rect = rect.map(|r| format!("imageRect: Qt.rect({}, {}, {}, {});", r.x, r.y, r.width, r.height));
        let source = "source: Qt.resolvedUrl(\"image.ppm\")";
        format!("ColorQuantizer {{ {source}; depth: {depth}; {} rescaleSize: {size} }}", rect.unwrap_or_default())
    });
    let qml = r#"
import QtQuick
import Quickshell
import Quickshell.Io
ShellRoot {
    property list<QtObject> all: [ALL]
    IpcHandler {
        target: "demo"
        function colors(): string { return all.map(q => q.colors.map(c => String(c)).join(" ")).join("\n"); }
    }
}
"#;
    setup.dir.write("conf/shell.qml", qml.replace("ALL", &quantizers.collect::<Vec<_>>().join(",\n")));
    let _child = Running(setup.command(&["-p", "conf"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let start = Instant::now();
    let theirs = loop {
        let answer = setup.cpp(&["ipc", "-p", "conf", "call", "demo", "colors"]);
        if answer.lines().filter(|l| l.starts_with('#')).count() == cases.len() {
            break answer;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "no colors: {answer}");
        std::thread::sleep(Duration::from_millis(100));
    };
    for ((depth, image_rect, rescale_size), theirs) in cases.into_iter().zip(theirs.lines()) {
        let request = Request { depth, image_rect, rescale_size, ..Default::default() };
        let ours = quantize(image.clone(), &request).unwrap();
        let theirs: Vec<Color> = theirs.split(' ').map(|c| Color::parse(c).unwrap()).collect();
        assert_eq!(ours.len(), theirs.len());
        for (ours, theirs) in ours.iter().zip(&theirs) {
            let off = [(ours.r, theirs.r), (ours.g, theirs.g), (ours.b, theirs.b)].map(|(a, b)| a.abs_diff(b));
            assert!(off.iter().all(|o| *o <= 3), "{request:?}: {} is not {}", ours.hex_argb(), theirs.hex_argb());
        }
    }
}
