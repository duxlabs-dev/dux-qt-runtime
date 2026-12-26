//! greetd against a server made up here, and PAM with configs of its own that never ask for a real password. What
//! they should make of them was written down by the C++ runtime, which can do so again:
//!
//! ```sh
//! DUX_QS=/path/to/dux-qt-runtime DUX_BLESS=1 cargo test -p dux-services --test login -- --ignored
//! ```
#![cfg(target_os = "linux")]

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dux_services::greetd::{Greetd, GreetdEvent, GreetdStatus};
use dux_services::pam::{PamConfig, PamConversation, PamError, PamEvent, PamHelper, PamResult, pam_helper_main};
use dux_services::service::noop_waker;
use serde_json::{Value, json};

mod common;
use common::dbus::{CppShell, Shell, TestBus, Transcript, assert_golden};
use common::{TempDir, crowded, goes_on, logger, until};

/// Takes one connection, notes the requests, and sends what it is told to.
struct FakeGreetd {
    path: PathBuf,
    stream: Arc<Mutex<Option<UnixStream>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl FakeGreetd {
    fn start(dir: &Path) -> Self {
        let path = dir.join("greetd.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let (stream, requests) = (Arc::new(Mutex::new(None)), Arc::new(Mutex::new(Vec::new())));
        let (theirs, notes) = (stream.clone(), requests.clone());
        std::thread::spawn(move || {
            let mut reader = listener.accept().unwrap().0;
            *theirs.lock().unwrap() = Some(reader.try_clone().unwrap());
            let mut length = [0; 4];
            while reader.read_exact(&mut length).is_ok() {
                let mut text = vec![0; u32::from_ne_bytes(length) as usize];
                reader.read_exact(&mut text).unwrap();
                let mut request: Value = serde_json::from_slice(&text).unwrap();
                // A build with psychoscript's tests turns on `preserve_order`.
                request.sort_all_objects();
                notes.lock().unwrap().push(request.to_string());
            }
        });
        Self { path, stream, requests }
    }

    fn send(&self, responses: &[Value]) {
        let mut bytes = Vec::new();
        for response in responses {
            let text = response.to_string();
            bytes.extend((text.len() as u32).to_ne_bytes());
            bytes.extend(text.as_bytes());
        }
        self.stream.lock().unwrap().as_mut().unwrap().write_all(&bytes).unwrap();
    }

    fn take_requests(&self) -> String {
        std::mem::take(&mut *self.requests.lock().unwrap()).iter().map(|request| format!("> {request}\n")).collect()
    }
}

struct GreetdShell {
    greetd: Greetd,
    status: GreetdStatus,
    log: Vec<String>,
}

impl GreetdShell {
    fn start(bus: &TestBus, socket: &Path) -> Self {
        let env = bus.env.with("GREETD_SOCK", socket.to_str().unwrap());
        let greetd = Greetd::start(&env, &logger().0, noop_waker());
        Self { greetd, status: GreetdStatus::default(), log: Vec::new() }
    }
}

impl Shell for GreetdShell {
    fn dump(&mut self) -> String {
        for event in self.greetd.drain() {
            let state = self.status.state;
            self.log.push(match event {
                GreetdEvent::Changed(change) => {
                    self.status.apply(change);
                    continue;
                }
                GreetdEvent::AuthMessage { message, error, response_required, echo_response } => {
                    format!("message {message} {error} {response_required} {echo_response} {state}")
                }
                GreetdEvent::AuthFailure(message) => format!("failure {message}"),
                GreetdEvent::ReadyToLaunch => format!("ready {state}"),
                GreetdEvent::Launched => format!("launched {state}"),
                GreetdEvent::Error(message) => format!("error {message}"),
            });
        }
        format!("{}|{}|{}\n{}", self.status.available, self.status.state, self.status.user, self.log.join("\n"))
    }

    fn run(&mut self, command: &str) {
        match command.split('"').collect::<Vec<_>>()[..] {
            ["Greetd.createSession(", user, ")"] => self.greetd.create_session(user),
            ["Greetd.respond(", response, ")"] => self.greetd.respond(response),
            ["Greetd.cancelSession()"] => self.greetd.cancel_session(),
            ["Greetd.launch([", program, "], [", variable, "], false)"] => {
                self.greetd.launch(&[program.into()], &[variable.into()]);
            }
            _ => panic!("{command}"),
        }
    }
}

const GREETD_QML: &str = r#"
    property var log: []
    Connections {
        target: Greetd
        function onAuthMessage(message, error, required, echo) {
            root.log.push(["message", message, error, required, echo, GreetdState.toString(Greetd.state)].join(" "));
        }
        function onAuthFailure(message) { root.log.push("failure " + message); }
        function onReadyToLaunch() { root.log.push("ready " + GreetdState.toString(Greetd.state)); }
        function onLaunched() { root.log.push("launched " + GreetdState.toString(Greetd.state)); }
        function onError(message) { root.log.push("error " + message); }
    }
    function dump() {
        return [Greetd.available, GreetdState.toString(Greetd.state), Greetd.user].join("|") + "\n" + log.join("\n");
    }
"#;

fn greetd_scenario(start: &dyn Fn(&TestBus, &Path) -> Box<dyn Shell>) {
    let Some(bus) = TestBus::new() else { return };
    let server = FakeGreetd::start(bus.dir.path());
    let mut shell = start(&bus, &server.path);
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    let run = |t: &mut Transcript, command: &str| {
        t.run(command, &[]);
        t.text += &server.take_requests();
    };
    let send = |t: &mut Transcript, name: &str, responses: &[Value]| {
        t.step(name, &[], || server.send(responses));
        t.text += &server.take_requests();
    };
    let message =
        |kind: &str, text: &str| json!({"type": "auth_message", "auth_message_type": kind, "auth_message": text});
    let error = |kind: &str, text: &str| json!({"type": "error", "error_type": kind, "description": text});
    let success = json!({"type": "success"});

    t.step("start", &[], || {});
    run(&mut t, "Greetd.respond(\"early\")");
    run(&mut t, "Greetd.launch([\"early\"], [\"A=1\"], false)");
    run(&mut t, "Greetd.createSession(\"\")");
    run(&mut t, "Greetd.createSession(\"joe\")");
    send(&mut t, "a visible prompt", &[message("visible", "Name:")]);
    run(&mut t, "Greetd.respond(\"Joë\")");
    run(&mut t, "Greetd.respond(\"twice\")");
    send(&mut t, "information", &[message("info", "Hello")]);
    send(&mut t, "an error", &[message("error", "Finger not read")]);
    send(&mut t, "a secret prompt", &[message("secret", "Password:")]);
    run(&mut t, "Greetd.respond(\"wrong\")");
    send(&mut t, "a wrong password", &[error("auth_error", "No")]);
    send(&mut t, "the end of that session", std::slice::from_ref(&success));

    run(&mut t, "Greetd.createSession(\"ann\")");
    run(&mut t, "Greetd.cancelSession()");
    run(&mut t, "Greetd.createSession(\"bob\")");
    // Those to the first request, to cancelling it, and to the second.
    send(&mut t, "late responses", &[message("secret", "Late:"), success.clone(), message("secret", "Password:")]);
    run(&mut t, "Greetd.respond(\"right\")");
    send(&mut t, "a failure", &[error("error", "It broke")]);

    run(&mut t, "Greetd.createSession(\"eve\")");
    send(&mut t, "a session from before", &[error("error", "a session is already being configured")]);
    send(&mut t, "no session any more", std::slice::from_ref(&success));
    send(&mut t, "no password", std::slice::from_ref(&success));
    run(&mut t, "Greetd.launch([\"sway\"], [\"A=1\"], false)");
    send(&mut t, "launched", &[success]);
    assert_golden("greetd", &t.text);
}

#[test]
fn greetd() {
    greetd_scenario(&|bus, socket| Box::new(GreetdShell::start(bus, socket)));
}

#[test]
#[ignore = "needs the C++ runtime"]
fn greetd_cpp() {
    greetd_scenario(&|bus, socket| {
        let env = [("GREETD_SOCK", socket.to_str().unwrap())];
        Box::new(CppShell::start_with(bus, "import Quickshell.Services.Greetd", GREETD_QML, &env))
    });
}

#[test]
fn greetd_may_be_missing_go_away_or_be_something_else() {
    let dir = TempDir::new();
    let env = dux_services::env::Env::default();
    let wait = |greetd: &Greetd, wanted: &str| {
        let start = Instant::now();
        let mut seen = String::new();
        while !seen.contains(wanted) {
            assert!(start.elapsed() < Duration::from_secs(10), "{seen}");
            greetd.drain().for_each(|event| seen += &format!("{event:?}\n"));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let missing = Greetd::start(&env, &logger().0, noop_waker());
    missing.create_session("joe");
    let gone = Greetd::start(&env.with("GREETD_SOCK", "/nowhere"), &logger().0, noop_waker());
    gone.create_session("joe");

    for bytes in [&b""[..], b"HTTP/1.1 400 Bad Request", b"\x02\0\0\0{}", b"\x01\0\0\0\xff"] {
        let path = dir.path().join(format!("{}.sock", bytes.len()));
        let listener = UnixListener::bind(&path).unwrap();
        let greetd = Greetd::start(&env.with("GREETD_SOCK", path.to_str().unwrap()), &logger().0, noop_waker());
        greetd.create_session("joe");
        let mut stream = listener.accept().unwrap().0;
        wait(&greetd, "Authenticating");
        stream.write_all(bytes).unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        wait(&greetd, "Available(false)");
    }
    assert_eq!(missing.drain().count() + gone.drain().count(), 0);

    let path = dir.path().join("restart.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let greetd = Greetd::start(&env.with("GREETD_SOCK", path.to_str().unwrap()), &logger().0, noop_waker());
    greetd.create_session("joe");
    let mut stream = listener.accept().unwrap().0;
    wait(&greetd, "Authenticating");
    // It leaves with its answer: nothing can be sent any more.
    stream.shutdown(std::net::Shutdown::Read).unwrap();
    let description = "a session is already being configured";
    let answer = json!({"type": "error", "error_type": "error", "description": description}).to_string();
    stream.write_all(&[&(answer.len() as u32).to_ne_bytes(), answer.as_bytes()].concat()).unwrap();
    wait(&greetd, "State(Inactive)");
}

#[test]
fn a_greetd_that_hangs_is_not_available_and_holds_up_nothing_else() {
    let dir = TempDir::new();
    let path = dir.path().join("greetd.sock");
    let _hanging = crowded(&path);
    let env = dux_services::env::Env::default().with("GREETD_SOCK", path.to_str().unwrap());
    let (logger, said) = logger();
    let _greetd = Greetd::start(&env, &logger, noop_waker());
    assert!(goes_on(&env));
    assert!(said.take().contains("Could not connect to greetd"));
}

/// The process that authenticates, which is this test in a process of its own.
#[test]
#[ignore = "started by another test"]
fn pam_helper_process() {
    if std::env::var_os("DUX_TEST_PAM").is_some() {
        pam_helper_main();
    }
}

fn helper() -> PamHelper {
    // One that stands between them would take the socket along when it is killed.
    let arguments = ["-c", "DUX_TEST_PAM=1 exec \"$0\" --exact pam_helper_process --ignored --nocapture >/dev/null"];
    let mut arguments: Vec<_> = arguments.map(Into::into).into();
    arguments.push(std::env::current_exe().unwrap().into());
    PamHelper { program: "/bin/sh".into(), arguments, variables: Vec::new() }
}

fn pam_configs(dir: &TempDir) -> PathBuf {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pam-password.sh");
    let password = format!("auth required pam_exec.so quiet expose_authtok {}\n", script.display());
    dir.write("pam/hello", "Hello %u of %s");
    let hello = format!("auth optional pam_echo.so file={}\n", dir.path().join("pam/hello").display());
    let configs = [
        ("permit", "auth required pam_permit.so\n".to_owned()),
        ("deny", "auth required pam_deny.so\n".to_owned()),
        ("password", format!("{hello}{password}")),
        ("tries", "auth required pam_debug.so auth=maxtries\n".to_owned()),
        ("unavailable", "auth required pam_debug.so auth=authinfo_unavail\n".to_owned()),
        ("broken", "auth required pam_there_is_no_such_module.so\n".to_owned()),
        ("empty", String::new()),
    ];
    for (name, text) in configs {
        dir.write(&format!("pam/{name}"), text);
    }
    dir.path().join("pam")
}

struct PamShell {
    directory: PathBuf,
    conversation: Option<PamConversation>,
    /// message, messageIsError, responseRequired, responseVisible
    last: (String, bool, bool, bool),
    log: Vec<String>,
}

impl PamShell {
    fn abort(&mut self) {
        self.conversation = None;
        self.last = (String::new(), false, false, self.last.3);
    }
}

impl Shell for PamShell {
    fn dump(&mut self) -> String {
        let events: Vec<_> = self.conversation.iter().flat_map(PamConversation::drain).collect();
        for event in events {
            match event {
                PamEvent::Message { message, is_error, response_required, response_visible } => {
                    self.log.push(format!("{message},{is_error},{response_required},{response_visible}"));
                    self.last = (message, is_error, response_required, response_visible);
                }
                PamEvent::Error(error) => self.log.push(format!("error {error}")),
                PamEvent::Completed(result) => {
                    self.abort();
                    self.log.push(format!("completed {result}"));
                }
            }
        }
        let (message, is_error, required, visible) = &self.last;
        let active = self.conversation.is_some();
        format!("{active}|{message}|{is_error}|{required}|{visible}\n{}", self.log.join("\n"))
    }

    fn run(&mut self, command: &str) {
        match command.split('"').collect::<Vec<_>>()[..] {
            ["begin(", config, ", ", user, ")"] => {
                let config = PamConfig { directory: self.directory.clone(), config: config.into(), user: user.into() };
                self.conversation = PamConversation::start(&logger().0, &config, &helper(), noop_waker());
            }
            ["pam.respond(", response, ")"] => {
                if let Some(conversation) = &self.conversation {
                    conversation.respond(response);
                }
            }
            ["pam.abort()"] => self.abort(),
            _ => panic!("{command}"),
        }
    }
}

const PAM_QML: &str = r#"
    property var log: []
    PamContext {
        id: pam
        configDirectory: Quickshell.env("DUX_TEST_PAM_CONFIGS")
        onPamMessage: root.log.push([message, messageIsError, responseRequired, responseVisible].join())
        onError: error => root.log.push("error " + PamError.toString(error))
        onCompleted: result => root.log.push("completed " + PamResult.toString(result))
    }
    function begin(config, user) { pam.config = config; pam.user = user; pam.start(); }
    function dump() {
        return [pam.active, pam.message, pam.messageIsError, pam.responseRequired, pam.responseVisible].join("|") + "\n"
            + log.join("\n");
    }
"#;

fn pam_scenario(start: &dyn Fn(&TestBus, PathBuf) -> Box<dyn Shell>) {
    let Some(bus) = TestBus::new() else { return };
    let mut shell = start(&bus, pam_configs(&bus.dir));
    let mut t = Transcript { shell: &mut *shell, text: String::new() };
    let ended = |dump: &str| dump.starts_with("false|");
    let asks = |dump: &str| dump.starts_with("true|Password: ");
    t.run("pam.respond(\"early\")", &[]);
    for config in ["permit", "deny", "tries", "unavailable", "broken", "empty", "missing"] {
        t.run_until(&format!("begin(\"{config}\", \"root\")"), ended);
    }
    t.run_until("begin(\"permit\", \"nobody-has-this-name\")", ended);
    for password in ["right", "wrong", "", "r\u{ef}ght"] {
        t.run_until("begin(\"password\", \"root\")", asks);
        t.run_until(&format!("pam.respond(\"{password}\")"), ended);
    }
    t.run_until("begin(\"password\", \"root\")", asks);
    t.run("pam.abort()", &[]);
    assert_golden("pam", &t.text);
}

#[test]
fn pam() {
    pam_scenario(&|_, directory| {
        Box::new(PamShell { directory, conversation: None, last: Default::default(), log: Vec::new() })
    });
}

#[test]
#[ignore = "needs the C++ runtime"]
fn pam_cpp() {
    pam_scenario(&|bus, directory| {
        let env = [("DUX_TEST_PAM_CONFIGS", directory.to_str().unwrap())];
        Box::new(CppShell::start_with(bus, "import Quickshell.Services.Pam", PAM_QML, &env))
    });
}

fn events_until_completed(conversation: &PamConversation) -> Vec<PamEvent> {
    let start = Instant::now();
    let mut events = Vec::new();
    while !matches!(events.last(), Some(PamEvent::Completed(_))) {
        assert!(start.elapsed() < Duration::from_secs(20), "{events:?}");
        events.extend(conversation.drain());
        std::thread::sleep(Duration::from_millis(5));
    }
    events
}

#[test]
fn a_pam_helper_that_fails_is_an_error() {
    let dir = TempDir::new();
    let config = PamConfig { directory: pam_configs(&dir), config: "permit".into(), user: String::new() };
    let failed = vec![PamEvent::Error(PamError::InternalError), PamEvent::Completed(PamResult::Error)];
    for (program, argument) in [("/nowhere", ""), ("/bin/true", ""), ("/bin/sh", "echo nonsense >&0")] {
        let arguments = vec!["-c".into(), argument.into()];
        let helper = PamHelper { program: program.into(), arguments, variables: Vec::new() };
        let conversation = PamConversation::start(&logger().0, &config, &helper, noop_waker()).unwrap();
        assert_eq!(events_until_completed(&conversation), failed, "{program}");
    }
}

/// A module that waits for a fingerprint, say, does so in the helper's own thread.
#[test]
fn dropping_a_pam_conversation_ends_its_process() {
    let dir = TempDir::new();
    let (pid, script) = (dir.path().join("pid"), dir.path().join("wait.sh"));
    dir.write("wait.sh", format!("#!/bin/sh\necho $PPID > {}.new; mv {0}.new {0}\nexec sleep 3\n", pid.display()));
    std::process::Command::new("chmod").arg("+x").arg(&script).status().unwrap();
    dir.write("pam/wait", format!("auth required pam_exec.so quiet {}\n", script.display()));
    let config = PamConfig { directory: dir.path().join("pam"), config: "wait".into(), user: String::new() };
    let conversation = PamConversation::start(&logger().0, &config, &helper(), noop_waker()).unwrap();
    until("it starts", || pid.exists());
    let process = PathBuf::from("/proc").join(std::fs::read_to_string(&pid).unwrap().trim());
    assert!(process.exists());
    let start = Instant::now();
    drop(conversation);
    until("it ends", || !process.exists());
    assert!(start.elapsed() < Duration::from_secs(2));
}
