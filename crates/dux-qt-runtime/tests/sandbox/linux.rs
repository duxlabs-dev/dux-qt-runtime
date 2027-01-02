#[path = "../../../dux-sandbox/tests/confine/calls.rs"]
mod calls;
#[path = "library.rs"]
mod library;
#[path = "qml.rs"]
mod qml;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dux_sandbox::host::{Event, Order, SpawnOptions, Start, Worker};
use dux_sandbox::launch::{LaunchRequest, WORKER_ARGUMENT, unavailable};
use dux_sandbox::program::RUNTIME_FILE;
use dux_sandbox::window::{Frame, Memory, WindowEvent, WindowOrder};
use serde_json::{Value, json};

/// Makes this program do what [`calls`] tries.
const PROBE: &str = "--probe-calls";
const LONG: Duration = Duration::from_secs(60);

pub fn main() -> i32 {
    let arguments: Vec<String> = std::env::args().collect();
    if arguments.get(1).is_some_and(|argument| argument == WORKER_ARGUMENT) {
        // Like a program that only ever runs its own shell.
        return dux_qt_runtime::run(&["app".into(), "--path".into(), "/nonexistent/shell.qml".into()]);
    }
    if arguments.get(1).is_some_and(|argument| argument == PROBE) {
        return calls::probe();
    }
    if arguments.get(1).is_some_and(|argument| argument == library::ARGUMENT) {
        return library::run(&arguments[2..]);
    }
    let tests: [(&str, fn()); 15] = [
        ("a_worker_and_the_shell_exchange_messages_and_calls", exchange),
        ("a_plugin_reaches_only_what_it_was_given", confined),
        ("a_plugin_behind_links_writes_only_where_it_may", linked),
        ("a_plugin_on_the_network_asks_the_name_servers_of_the_host", network),
        ("a_plugin_hears_of_changed_files_and_leaves_watchers_for_others", watches),
        ("a_plugin_runs_programs_of_the_shell_only_through_it", programs),
        ("a_window_of_a_plugin_is_shown_by_the_shell", window),
        ("a_plugin_has_its_windows_programs_and_calls_in_a_shell", qml::plugin),
        ("a_config_that_does_not_load_says_why", broken),
        ("what_a_plugin_says_just_before_it_quits_arrives", quits),
        ("a_plugin_can_be_restarted_again_and_again", restarts),
        ("a_shell_that_opens_the_library_has_workers", opened),
        ("a_worker_that_floods_the_shell_keeps_no_other_from_its_answers", floods),
        ("a_plugin_reaches_the_hosts_it_may_over_https_and_no_other", https),
        ("nothing_of_a_worker_is_left_once_the_shell_lets_it_go", ends),
    ];
    // As cargo-nextest asks for them, which then starts this once for each.
    if arguments.iter().any(|argument| argument == "--list") {
        let all = if arguments.iter().any(|argument| argument == "--ignored") { &[][..] } else { &tests };
        all.iter().for_each(|(name, _)| println!("{name}: test"));
        return 0;
    }
    if let Some(reason) = unavailable() {
        println!("Skipped, as no worker can be confined here: {reason}");
        return 0;
    }
    let wanted = arguments[1..].iter().find(|argument| !argument.starts_with('-'));
    let is_exact = arguments.iter().any(|argument| argument == "--exact");
    for (name, test) in tests {
        if wanted.is_none_or(|wanted| if is_exact { name == wanted } else { name.contains(wanted.as_str()) }) {
            println!("{name}");
            test();
        }
    }
    0
}

/// A plugin that sends back `echo`, asks for what `ask` names, and tells the answer.
const ANSWERS: &str = r#"
import QtQuick
import Quickshell
import Quickshell.Sandbox
Scope {
    Connections {
        target: SandboxHost
        function onMessage(name, data) {
            if (name === "ask")
                SandboxHost.call(data, { of: SandboxHost.context },
                    (result, error) => SandboxHost.send("answer", error ? "refused: " + error : result));
            else
                SandboxHost.send(name, data);
        }
    }
}"#;

struct Plugin {
    dir: tempfile::TempDir,
    worker: Option<Worker>,
    woken: Receiver<()>,
    events: Vec<Event>,
}

impl Plugin {
    /// With a document that runs this script in the sandbox and logs what it prints.
    fn running(script: &str, change: impl FnOnce(&Path, &mut LaunchRequest)) -> Self {
        let qml = r#"
import Quickshell
import Quickshell.Io
Scope {
    Process {
        running: true
        command: ["sh", Quickshell.shellPath("run.sh")]
        stdout: SplitParser { onRead: line => console.warn(line) }
    }
}"#;
        Self::start(qml, script, change)
    }

    fn start(qml: &str, script: &str, change: impl FnOnce(&Path, &mut LaunchRequest)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        // Links in the way to it are for the tests of the launcher.
        let at = dir.path().canonicalize().unwrap();
        let plugin = at.join("plugin");
        fs::create_dir(&plugin).unwrap();
        fs::write(plugin.join("shell.qml"), qml).unwrap();
        fs::write(plugin.join("run.sh"), script).unwrap();
        fs::write(at.join("secret"), "secret").unwrap();
        let mut request = LaunchRequest {
            entry: plugin.join("shell.qml"),
            read_paths: vec![plugin],
            offscreen: true,
            software_renderer: true,
            ..LaunchRequest::default()
        };
        change(&at, &mut request);
        let start = Start {
            request,
            context: json!({ "theme": "dark" }),
            gpu: None,
            screens: Vec::new(),
            keyboard: None,
            scale: 1.,
            windows_hidden: false,
            ipc_targets: false,
            reserved_targets: Vec::new(),
        };
        let (wake, woken) = mpsc::channel();
        let wake = Mutex::new(wake);
        let wake = Arc::new(move || _ = wake.lock().unwrap().send(()));
        let worker = Some(Worker::start(start, wake).unwrap());
        Self { dir, worker, woken, events: Vec::new() }
    }

    fn order(&self, order: Order) {
        self.worker.as_ref().unwrap().order(order);
    }

    /// Waits for something it does. What else it did is left for the next time.
    fn until<T>(&mut self, mut found: impl FnMut(&Event) -> Option<T>) -> T {
        let end = Instant::now() + LONG;
        let mut looked = 0;
        loop {
            while let Some(event) = self.events.get(looked) {
                looked += 1;
                if let Some(result) = found(event) {
                    self.events.remove(looked - 1);
                    return result;
                }
                assert!(!matches!(event, Event::Ended { .. }), "it ended: {:#?}", self.events);
            }
            let left = end.saturating_duration_since(Instant::now());
            assert!(self.woken.recv_timeout(left).is_ok(), "nothing came: {:#?}", self.events);
            loop {
                let taken = self.worker.as_ref().unwrap().take();
                for event in &taken.events {
                    // As for a window that no item shows.
                    if let Event::Window(WindowEvent::Toplevel { window, .. }) = event {
                        self.order(Order::Window(WindowOrder::Resize { window: *window, size: None }));
                    }
                }
                self.events.extend(taken.events);
                if !taken.more {
                    break;
                }
            }
        }
    }

    fn ready(&mut self) {
        self.until(|event| matches!(event, Event::Ready).then_some(()));
    }

    fn message(&mut self, wanted: &str) -> Value {
        self.until(|event| match event {
            Event::Message { name, data } if name == wanted => Some(data.clone()),
            _ => None,
        })
    }

    /// The lines of the script up to `done`.
    fn printed(&mut self) -> Vec<String> {
        let mut lines = Vec::new();
        self.until(|event| {
            let Event::Log(line) = event else { return None };
            let (_, line) = line.split_once("qml: ")?;
            lines.push(line.to_owned());
            (line == "done").then_some(())
        });
        lines
    }

    fn lines(&mut self, count: usize) -> Vec<String> {
        (0..count)
            .map(|_| {
                self.until(|event| {
                    let Event::Log(line) = event else { return None };
                    Some(line.split_once("qml: ")?.1.to_owned())
                })
            })
            .collect()
    }

    fn at(&self, name: &str) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join(name)
    }
}

fn exchange() {
    let mut plugin = Plugin::start(ANSWERS, "", |_, _| {});
    // Before it runs, so this waits for it.
    plugin.order(Order::Send { name: "early".into(), data: json!([1, "two"]) });
    assert_eq!(plugin.message("early"), json!([1, "two"]));
    plugin.ready();
    plugin.order(Order::Context(json!({ "theme": "light" })));
    for (result, answer) in
        [(Ok(json!({ "fine": true })), json!({ "fine": true })), (Err("no".into()), json!("refused: no"))]
    {
        plugin.order(Order::Send { name: "ask".into(), data: json!("weather") });
        let call = plugin.until(|event| match event {
            Event::Call { call, name, arguments } if name == "weather" => {
                assert_eq!(arguments, &json!({ "of": { "theme": "light" } }));
                Some(*call)
            }
            _ => None,
        });
        plugin.order(Order::Answer { call, result });
        assert_eq!(plugin.message("answer"), answer);
    }
}

fn confined() {
    let script = r#"
"$PROGRAM" --probe-calls
at=$(dirname "$0"); base=$(dirname "$at")
test -r "$at/run.sh" && echo own files
cat "$base/secret" 2>/dev/null
cat "$base/given" && echo
echo x > "$at/new" 2>/dev/null && echo wrote to itself
echo written > "$base/shared/new" && echo wrote where it may
printf '#!/bin/sh\necho runs what it wrote\n' > "$base/shared/own"; chmod +x "$base/shared/own"; "$base/shared/own" 2>/dev/null
mkfifo "$base/shared/pipe" 2>/dev/null && echo made a pipe where the shell looks
mkfifo "$XDG_RUNTIME_DIR/pipe" && echo made a pipe of its own
ls / 2>/dev/null
ln -s "$base/secret" "$base/shared/link"; cat "$base/shared/link" 2>/dev/null
ls /home /root "$HOME" 2>/dev/null | grep -v '^$' | grep -v :
ls /proc | grep -c '^[0-9]' | { read count; test "$count" -lt 12 || echo "sees $count processes"; }
echo > /dev/tcp/127.0.0.1/22 2>/dev/null && echo network
unshare -U true 2>/dev/null && echo namespaces
awk '/pending signals/ && $5 > 1024' /proc/self/limits
grep -h '^Cap[IPEA]' /proc/self/status /proc/$PPID/status | grep -v '\s0*$'
env | grep -i 'secret\|dbus\|session'
echo done
"#;
    // One of the system's is where it always is.
    let program = std::env::current_exe().unwrap().display().to_string().replace('\'', r"'\''");
    let program = format!("$(test -e {RUNTIME_FILE} && echo {RUNTIME_FILE} || echo '{program}')");
    let script = script.replace("$PROGRAM", &program);
    let mut plugin = Plugin::running(&script, |at, request| {
        fs::create_dir(at.join("shared")).unwrap();
        fs::write(at.join("given"), "given").unwrap();
        request.read_paths.push(at.join("given"));
        request.write_paths.push(at.join("shared"));
    });
    assert_eq!(
        plugin.printed(),
        ["pair", "own files", "given", "wrote where it may", "made a pipe of its own", "done"]
    );
    assert_eq!(fs::read_to_string(plugin.at("shared/new")).unwrap(), "written\n");
}

/// As with a folder of settings that is kept elsewhere.
fn linked() {
    let script = r#"
base=$(dirname "$(dirname "$(dirname "$(dirname "$0")")")")
for at in config/shell/worker store/worker; do
    echo x 2>/dev/null > "$base/$at/run.sh" && echo "changed itself in $at"
done
for at in config/shell/worker/data config/shell/data config/shell/away store/data; do
    echo x 2>/dev/null > "$base/$at/new" && echo "wrote in $at"
done
echo done
"#;
    let cases = [
        (&["config"][..], "config/shell/worker/data", "wrote in config/shell/worker/data"),
        (&["config/shell"], "config/shell/worker/data", "wrote in config/shell/worker/data"),
        (&["config/shell"], "config/shell/away", "wrote in config/shell/away"),
        (&[], "config/shell", "wrote in config/shell/data"),
        (&[], "store", "wrote in store/data"),
    ];
    for (read, write, expected) in cases {
        let mut plugin = Plugin::running(script, |at, request| {
            fs::create_dir_all(at.join("store/data")).unwrap();
            ["config", "state"].into_iter().for_each(|name| fs::create_dir(at.join(name)).unwrap());
            std::os::unix::fs::symlink("../state", at.join("store/away")).unwrap();
            fs::rename(at.join("plugin"), at.join("store/worker")).unwrap();
            fs::create_dir(at.join("store/worker/data")).unwrap();
            std::os::unix::fs::symlink("../store", at.join("config/shell")).unwrap();
            request.entry = at.join("config/shell/worker/shell.qml");
            request.read_paths = read.iter().map(|path| at.join(path)).collect();
            request.write_paths = vec![at.join(write)];
        });
        assert_eq!(plugin.printed(), [expected, "done"], "with {read:?} and {write}");
        assert_eq!(plugin.at("state/new").exists(), write.ends_with("away"));
    }
}

fn watches() {
    let qml = r#"
import Quickshell
import Quickshell.Io
Scope {
    FileView {
        path: Quickshell.shellPath("run.sh")
        watchChanges: true
        onLoaded: { console.warn(text()); how.running = true }
        onFileChanged: reload()
    }
    Process {
        id: how
        command: ["sh", "-c", "grep -hm1 -o '^inotify' /proc/$PPID/fdinfo/*"]
        stdout: SplitParser { onRead: line => console.warn(line) }
    }
}"#;
    let mut plugin = Plugin::start(qml, "one", |_, _| {});
    // It would look again and again without.
    assert_eq!(plugin.lines(2), ["one", "inotify"]);
    let file = plugin.at("plugin/run.sh");
    fs::write(file.with_extension("new"), "two").unwrap();
    fs::rename(file.with_extension("new"), &file).unwrap();
    assert_eq!(plugin.lines(1), ["two"]);
}

/// Its files are replaced when the network or the time zone changes, so the worker has copies that follow them.
fn network() {
    let script =
        "grep . /etc/resolv.conf; (echo x > /etc/resolv.conf) 2>/dev/null && echo wrote it; date +%Z; echo done";
    let servers = fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let zone = Command::new("date").arg("+%Z").output().unwrap().stdout;
    let zone = String::from_utf8(zone).unwrap();
    let expected: Vec<_> = servers.lines().filter(|line| !line.is_empty()).chain([zone.trim(), "done"]).collect();
    // Also where the host's own are in the place of theirs.
    for paths in [&[][..], &["/etc"], &["/run"], &["/etc", "/run"], &["/etc", "/etc/resolv.conf", "/etc/localtime"]] {
        let mut plugin = Plugin::running(script, |_, request| {
            request.network = true;
            request.read_paths.extend(paths.iter().map(PathBuf::from));
        });
        assert_eq!(plugin.printed(), expected, "with {paths:?}");
    }
}

fn programs() {
    let script = "cat \"$(dirname \"$(dirname \"$0\")\")/secret\"; echo; cat nothing; echo $?; head -c 3 \"$0\"; echo; echo done\n";
    let mut plugin = Plugin::running(script, |_, request| {
        request.host_processes = true;
        request.host_programs = vec!["cat".into()];
    });
    let secret = plugin.at("secret");
    let call = |event: &Event| match event {
        Event::Call { call, name, arguments } if name == "process" => Some((*call, arguments["command"].clone())),
        _ => None,
    };
    let (number, command) = plugin.until(call);
    assert_eq!(command, json!(["cat", secret]));
    let options = SpawnOptions { command: vec!["cat".into(), secret.to_str().unwrap().into()], ..Default::default() };
    plugin.order(Order::Spawn { call: number, options });
    let (number, command) = plugin.until(call);
    assert_eq!(command, json!(["cat", "nothing"]));
    plugin.order(Order::Answer { call: number, result: Err("not this".into()) });
    assert_eq!(plugin.printed(), ["secret", "126", "cat", "done"]);
}

/// There is a driver that draws on the processor.
fn draws() -> bool {
    let drivers = fs::read_dir("/usr/share/vulkan/icd.d").into_iter().flatten().flatten();
    drivers.into_iter().any(|file| file.file_name().to_string_lossy().starts_with("lvp"))
}

fn window() {
    if !draws() {
        return println!("Skipped, as there is no driver that draws on the processor");
    }
    let qml = r#"
import QtQuick
import Quickshell
FloatingWindow {
    implicitWidth: 300
    implicitHeight: 200
    Rectangle { anchors.fill: parent; color: "red" }
}"#;
    let mut plugin = Plugin::start(qml, "", |_, request| {
        request.offscreen = false;
        request.layer_surfaces = true;
    });
    let size = plugin.until(|event| {
        let Event::Window(WindowEvent::Content { content, .. }) = event else { return None };
        let Frame { size, memory: Memory::Pixels { bytes, .. }, .. } = content.frame.as_ref()? else { return None };
        let bytes: &[u8] = (**bytes).as_ref();
        assert!(bytes.starts_with(&[0, 0, 255, 255]), "it isn't red: {:?}", bytes.get(..4));
        Some(*size)
    });
    assert_eq!(size, (300, 200));
    plugin.until(|event| matches!(event, Event::Window(WindowEvent::Mapped { mapped: true, .. })).then_some(()));
}

/// The program that has the shell is another one than the library, and the worker starts from the library alone.
fn opened() {
    let Some(library) = library::path() else {
        return println!("Skipped, as the library isn't built");
    };
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
    fs::create_dir(dir.path().join("worker")).unwrap();
    write(
        "shell.qml",
        r#"
import Quickshell
import Quickshell.Sandbox
Scope {
    Sandbox {
        entry: Quickshell.shellPath("worker/shell.qml")
        softwareRenderer: true
        context: ({ name: "shell" })
        running: true
        onRequest: request => request.reply({ twice: request.args.number * 2 })
        onMessage: (name, data) => {
            console.warn(name, JSON.stringify(data));
            Qt.exit(5);
        }
        onExited: code => {
            console.warn("ended", code, error);
            Qt.exit(3);
        }
    }
}"#,
    );
    write(
        "worker/shell.qml",
        r#"
import QtQuick
import Quickshell
import Quickshell.Sandbox
Scope {
    Component.onCompleted: SandboxHost.call("double", { number: 21 }, result => {
        SandboxHost.send("answer", { result: result, context: SandboxHost.context });
    })
}"#,
    );
    let mut shell = Command::new(std::env::current_exe().unwrap());
    shell.arg(library::ARGUMENT).arg(library).arg("--no-color").arg("--path").arg(dir.path());
    let output = shell.env("QT_QPA_PLATFORM", "offscreen").output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains(r#"answer {"context":{"name":"shell"},"result":{"twice":42}}"#), "{text}");
    assert_eq!(output.status.code(), Some(5));
}

fn floods() {
    let start = |qml: &str| Plugin::start(qml, "", |_, _| {});
    let mut answers = start(ANSWERS);
    answers.ready();
    let mut sends = start(
        r#"
import QtQuick
import Quickshell.Sandbox
Timer {
    interval: 1; running: true; repeat: true
    onTriggered: { for (let i = 0; i < 100; i++) SandboxHost.send("flood", i) }
}"#,
    );
    // Nobody takes what this one prints, so it has to wait.
    let prints = start(
        r#"
import QtQml
QtObject { Component.onCompleted: { while (true) console.warn("x".repeat(1000)) } }"#,
    );
    let begin = Instant::now();
    for number in 0..500 {
        answers.order(Order::Send { name: "echo".into(), data: json!(number) });
        assert_eq!(answers.message("echo"), json!(number));
    }
    assert!(begin.elapsed() < Duration::from_secs(10), "{:?}", begin.elapsed());
    let error = sends.until(|event| if let Event::Ended { error, .. } = event { Some(error.clone()) } else { None });
    assert!(error.contains("too many"), "{error}");
    drop(prints);
}

/// Only when asked for, as it needs the internet.
fn https() {
    if std::env::var_os("DUX_TEST_INTERNET").is_none() {
        return println!("Skipped without DUX_TEST_INTERNET=1");
    }
    let qml = r#"
import QtQuick
import Quickshell
Scope {
    function get(url) {
        const request = new XMLHttpRequest();
        request.onreadystatechange = () => {
            if (request.readyState === XMLHttpRequest.DONE)
                console.warn(url, request.status, request.responseText.includes("Example Domain"));
        };
        request.open("GET", url);
        request.send();
    }
    Component.onCompleted: ["https://example.com/", "https://example.org/", "http://example.com/"].forEach(get)
}"#;
    let mut plugin = Plugin::start(qml, "", |_, request| request.network_hosts = vec!["example.com".into()]);
    let mut lines = plugin.lines(3);
    lines.sort();
    assert_eq!(lines, ["http://example.com/ 0 false", "https://example.com/ 200 true", "https://example.org/ 0 false"]);
}

fn broken() {
    let mut plugin = Plugin::start("import Quickshell\nScope { nothing: 1 }", "", |_, _| {});
    let (code, error) = plugin.until(|event| match event {
        Event::Ended { code, error } => Some((*code, error.clone())),
        _ => None,
    });
    assert!(code != 0 && error.contains("nothing"), "{code} {error}");
}

fn quits() {
    let qml = r#"
import Quickshell
import Quickshell.Sandbox
Scope {
    Component.onCompleted: {
        for (let i = 0; i < 50; i++) SandboxHost.send("part", "x".repeat(50000) + i);
        Qt.exit(7);
    }
}"#;
    let mut plugin = Plugin::start(qml, "", |_, _| {});
    for number in 0..50 {
        assert_eq!(plugin.message("part"), format!("{}{number}", "x".repeat(50000)));
    }
    let end = plugin.until(|event| match event {
        Event::Ended { code, error } => Some((*code, error.clone())),
        _ => None,
    });
    assert_eq!(end, (7, "the worker exited with code 7".into()));
}

fn restarts() {
    let start = || Plugin::start("import Quickshell\nScope {}", "", |_, _| {}).ready();
    // The first leaves what all others use as well.
    start();
    let end = Instant::now() + LONG;
    while left()[2] > 0 || left()[1] > 1 {
        assert!(Instant::now() < end, "{:?}", left());
        std::thread::sleep(Duration::from_millis(5));
    }
    let [files, ..] = left();
    (0..20).for_each(|_| start());
    while left() != [files, 1, 0] {
        assert!(Instant::now() < end, "files, threads and processes: {:?}, with {files} files before", left());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn ends() {
    let mut plugin = Plugin::running("sleep 1000 & setsid sleep 1000 & echo done; wait", |_, _| {});
    let pid = plugin.until(|event| if let Event::Started { pid } = event { Some(*pid) } else { None });
    let pid = rustix::process::Pid::from_raw(pid as i32).unwrap();
    let process = rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()).unwrap();
    plugin.printed();
    let inside = children(pid.as_raw_nonzero().get());
    assert!(inside.len() >= 3, "{inside:?}");
    plugin.worker = None;
    let mut ended = [rustix::event::PollFd::new(&process, rustix::event::PollFlags::IN)];
    let limit = rustix::event::Timespec { tv_sec: 10, tv_nsec: 0 };
    assert_eq!(rustix::event::poll(&mut ended, Some(&limit)), Ok(1), "it still runs");
    // The kernel ends the rest with the first process of the sandbox, which may take a moment.
    let end = Instant::now() + Duration::from_secs(10);
    while inside.iter().any(|pid| Path::new(&format!("/proc/{pid}")).exists()) {
        assert!(Instant::now() < end, "something is left");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// All below a process.
fn children(pid: i32) -> Vec<i32> {
    let threads = fs::read_dir(format!("/proc/{pid}/task")).into_iter().flatten().flatten();
    let lists = threads.filter_map(|thread| fs::read_to_string(thread.path().join("children")).ok());
    let direct: Vec<i32> =
        lists.flat_map(|list| list.split(' ').filter_map(|pid| pid.parse().ok()).collect::<Vec<_>>()).collect();
    direct.into_iter().flat_map(|pid: i32| std::iter::once(pid).chain(children(pid))).collect()
}

/// Of this process: open files, threads and child processes.
fn left() -> [usize; 3] {
    let count = |path: &str| fs::read_dir(path).unwrap().count();
    [count("/proc/self/fd"), count("/proc/self/task"), children(std::process::id() as i32).len()]
}
