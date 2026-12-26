//! What the tests of the D-Bus services share: a bus of its own, services on it that do as they are told, and the C++ runtime to compare with.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dux_services::env::Env;
use rune_dbus::{CallContext, Connection, Decoder, EncodeBody, EncodedBody, Interface, MethodError, Value, VarDict};
use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::TempDir;

pub const TIMEOUT: Duration = Duration::from_secs(10);

/// Ends a process with the test.
pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

/// A `dbus-daemon` that knows no services and reaches nothing of the machine's.
pub struct TestBus {
    pub dir: TempDir,
    pub address: String,
    pub env: Env,
    _daemon: Running,
}

impl TestBus {
    /// None if there is no `dbus-daemon` here.
    pub fn new() -> Option<Self> {
        let dir = TempDir::new();
        let text = include_str!("../../../../tests/walks/bus.conf").replace("RUN", &dir.path().display().to_string());
        let config = dir.write("bus.conf", text);
        let daemon = Command::new("dbus-daemon")
            .arg(format!("--config-file={}", config.display()))
            .args(["--nofork", "--nopidfile", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn();
        let Ok(mut daemon) = daemon else {
            eprintln!("skipped: there is no dbus-daemon");
            return None;
        };
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        let address = address.trim().to_owned();
        for name in ["run", "home"] {
            std::fs::create_dir(dir.path().join(name)).unwrap();
        }
        let path = |name| dir.path().join(name).to_str().unwrap().to_owned();
        let env = [
            ("XDG_RUNTIME_DIR", path("run")),
            ("HOME", path("home")),
            ("DBUS_SESSION_BUS_ADDRESS", address.clone()),
            ("DBUS_SYSTEM_BUS_ADDRESS", address.clone()),
        ];
        let env = env.into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        Some(Self { dir, address, env, _daemon: Running(daemon) })
    }

    pub fn connect(&self) -> Connection {
        Connection::connect_address(&self.address, TIMEOUT).unwrap()
    }
}

type Method = Arc<dyn Fn(&str, &[Value]) -> Result<EncodedBody, MethodError> + Send + Sync>;
type Properties = BTreeMap<String, Value>;

#[derive(Default)]
struct Shared {
    properties: HashMap<(String, &'static str), Properties>,
    methods: HashMap<(&'static str, String), Method>,
    calls: Vec<String>,
    gets: Vec<String>,
    answers: Vec<String>,
    unanswered: usize,
    /// Who called last.
    caller: String,
}

/// A service that has the properties it is given, and notes what is asked of it.
pub struct Mock {
    /// Taken once it answers: who calls it before gets an error, not a wait.
    name: String,
    connection: Arc<Connection>,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

struct MockInterface {
    path: String,
    name: &'static str,
    shared: Arc<Mutex<Shared>>,
}

pub fn values(decoder: &mut Decoder<'_>, signature: &rune_dbus::Signature) -> Vec<Value> {
    signature.complete_types().map(|sig| decoder.decode_value_with_sig(sig).unwrap()).collect()
}

/// A body of values whose types are only known here.
pub fn encode_values(values: &[Value]) -> EncodedBody {
    let mut signature = String::new();
    let mut encoder = rune_dbus::Encoder::new();
    for value in values {
        signature += value.value_signature().unwrap().as_str();
        write(&mut encoder, value);
    }
    let mut body = EncodedBody::empty();
    body.signature = rune_dbus::Signature::new(signature).unwrap();
    body.bytes = encoder.into_bytes();
    body
}

fn write(encoder: &mut rune_dbus::Encoder, value: &Value) {
    use rune_dbus::DbusEncode;
    match value {
        Value::Struct(fields) => encoder.write_struct(|encoder| {
            fields.iter().for_each(|field| write(encoder, field));
            Ok(())
        }),
        Value::Array(signature, items) => encoder.write_array(signature.alignment(), |encoder| {
            for item in items {
                if signature.as_str() == "v" { item.encode(encoder)? } else { write(encoder, item) }
            }
            Ok(())
        }),
        Value::Dict(_, signature, entries) => encoder.write_array(8, |encoder| {
            for (key, value) in entries {
                encoder.write_struct(|encoder| {
                    write(encoder, key);
                    if signature.as_str() == "v" {
                        value.encode(encoder)?
                    } else {
                        write(encoder, value)
                    }
                    Ok(())
                })?;
            }
            Ok(())
        }),
        Value::Str(text) => encoder.write_str(text),
        Value::ObjectPath(path) => encoder.write_object_path(path),
        Value::I32(number) => {
            encoder.write_i32(*number);
            Ok(())
        }
        Value::U32(number) => {
            encoder.write_u32(*number);
            Ok(())
        }
        value => panic!("{value:?} is not needed yet"),
    }
    .unwrap();
}

/// A value the short way, with dictionaries in order.
pub fn show(value: &Value) -> String {
    let list = |items: &[Value]| items.iter().map(show).collect::<Vec<_>>().join(", ");
    match value {
        Value::Str(text) => format!("{text:?}"),
        Value::ObjectPath(path) => path.as_str().to_owned(),
        Value::Array(_, items) => format!("[{}]", list(items)),
        Value::Struct(items) => format!("({})", list(items)),
        Value::Dict(_, _, entries) => {
            let mut entries: Vec<_> = entries.iter().map(|(k, v)| format!("{}: {}", show(k), show(v))).collect();
            entries.sort();
            format!("{{{}}}", entries.join(", "))
        }
        Value::Variant(value) => format!("<{}>", show(value)),
        value => format!("{value:?}"),
    }
}

impl Interface for MockInterface {
    fn name(&self) -> &'static str {
        self.name
    }

    fn call(
        &self,
        context: &CallContext<'_>,
        member: &str,
        arguments: &mut Decoder<'_>,
    ) -> Result<EncodedBody, MethodError> {
        let arguments = values(arguments, &context.header.signature);
        let shown: Vec<_> = arguments.iter().map(show).collect();
        let method = {
            let mut shared = self.shared.lock().unwrap();
            shared.calls.push(format!("{} {member}({})", context.path, shown.join(", ")));
            shared.caller = context.header.sender.clone().unwrap_or_default();
            shared.methods.get(&(self.name, member.to_owned())).cloned()
        };
        match method {
            Some(method) => method(context.path, &arguments),
            None => Err(MethodError::unknown_method(format!("No such method {member}"))),
        }
    }

    fn get_property(&self, name: &str) -> Option<Result<Value, MethodError>> {
        let mut shared = self.shared.lock().unwrap();
        shared.gets.push(name.to_owned());
        shared.properties[&(self.path.clone(), self.name)].get(name).cloned().map(Ok)
    }

    fn set_property(&self, name: &str, value: Value) -> Option<Result<(), MethodError>> {
        let mut shared = self.shared.lock().unwrap();
        shared.calls.push(format!("{} {name} = {}", self.path, show(&value)));
        Some(Ok(()))
    }

    fn get_all_properties(&self, out: &mut VarDict) {
        out.extend(self.shared.lock().unwrap().properties[&(self.path.clone(), self.name)].clone());
    }
}

impl Mock {
    /// `name` may be empty for one that has none.
    pub fn new(bus: &TestBus, name: &str) -> Self {
        let connection = Arc::new(bus.connect());
        let stop = Arc::new(AtomicBool::new(false));
        Self { name: name.to_owned(), connection, shared: Arc::default(), stop, thread: None }
    }

    pub fn own(&self, name: &str) {
        let result = self.connection.request_name(name, 4, TIMEOUT).unwrap();
        assert!(matches!(result, 1 | 4), "{name} is taken");
    }

    pub fn disown(&self, name: &str) {
        self.connection.release_name(name, TIMEOUT).unwrap();
    }

    pub fn unique_name(&self) -> String {
        self.connection.unique_name().unwrap().to_owned()
    }

    pub fn object(&self, path: &str, interface: &'static str, properties: &[(&str, Value)]) -> &Self {
        let properties = properties.iter().map(|(name, value)| (name.to_string(), value.clone())).collect();
        self.shared.lock().unwrap().properties.insert((path.to_owned(), interface), properties);
        let served = MockInterface { path: path.to_owned(), name: interface, shared: self.shared.clone() };
        self.connection.serve_at(path, served);
        self
    }

    pub fn remove(&self, path: &str, interface: &'static str) {
        self.connection.remove_interface(path, interface);
    }

    pub fn method<B: EncodeBody>(
        &self,
        interface: &'static str,
        member: &str,
        method: impl Fn(&str, &[Value]) -> Result<B, MethodError> + Send + Sync + 'static,
    ) -> &Self {
        let method: Method = Arc::new(move |path, arguments| Ok(EncodedBody::encode(&method(path, arguments)?)?));
        self.shared.lock().unwrap().methods.insert((interface, member.to_owned()), method);
        self
    }

    /// For what is not known until it is asked for.
    pub fn raw_method(
        &self,
        interface: &'static str,
        member: &str,
        method: impl Fn(&str, &[Value]) -> Result<EncodedBody, MethodError> + Send + Sync + 'static,
    ) {
        self.shared.lock().unwrap().methods.insert((interface, member.to_owned()), Arc::new(method));
    }

    /// Calls a method that takes a string and returns nothing. Whether it worked doesn't matter.
    pub fn call(&self, service: &str, path: &str, member: &str, argument: &str) {
        let start = Instant::now();
        // The service may not be there yet.
        let has_owner = || self.connection.name_has_owner(service, TIMEOUT).unwrap();
        while !has_owner() && start.elapsed() < TIMEOUT {
            std::thread::sleep(Duration::from_millis(5));
        }
        _ = self.connection.call::<_, ()>(Some(service), path, Some(service), member, &(argument,), TIMEOUT);
    }

    /// The unique name of who called last.
    pub fn caller(&self) -> String {
        self.shared.lock().unwrap().caller.clone()
    }

    /// Calls a method without waiting, and notes what comes of it like a call.
    pub fn ask<B>(&self, service: &str, path: &str, interface: &str, member: &str, name: &str, body: B)
    where
        B: EncodeBody + Send + 'static,
    {
        let (connection, shared) = (self.connection.clone(), self.shared.clone());
        let [service, path, interface, member, name] = [service, path, interface, member, name].map(str::to_owned);
        shared.lock().unwrap().unanswered += 1;
        std::thread::spawn(move || {
            let result = connection.call::<_, ()>(Some(&service), &path, Some(&interface), &member, &body, TIMEOUT);
            let result = result.map_or_else(|error| error.to_string(), |()| "done".to_owned());
            let mut shared = shared.lock().unwrap();
            shared.answers.push(format!("{name}: {result}"));
            shared.unanswered -= 1;
        });
    }

    /// Methods that do nothing.
    pub fn accepts(&self, interface: &'static str, members: &[&str]) -> &Self {
        for member in members {
            self.method(interface, member, |_, _| Ok(()));
        }
        self
    }

    /// Answers from now on, and has its name.
    pub fn start(mut self) -> Self {
        let (connection, stop) = (self.connection.clone(), self.stop.clone());
        self.thread = Some(std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                // What a call from another thread read while it waited for its reply is dispatched there.
                let mut fds = [PollFd::from_borrowed_fd(connection.as_fd(), PollFlags::IN)];
                let timeout = Timespec { tv_sec: 0, tv_nsec: 5_000_000 };
                _ = poll(&mut fds, Some(&timeout));
                if connection.pump_incoming().is_err() {
                    break;
                }
            }
        }));
        if !self.name.is_empty() {
            self.own(&self.name);
        }
        self
    }

    pub fn emit<B: EncodeBody>(&self, path: &str, interface: &str, member: &str, body: &B) {
        self.connection.emit_signal(None, path, interface, member, body).unwrap();
    }

    /// Changes a property without telling.
    pub fn put(&self, path: &str, interface: &'static str, name: &str, value: Value) {
        let mut shared = self.shared.lock().unwrap();
        shared.properties.get_mut(&(path.to_owned(), interface)).unwrap().insert(name.to_owned(), value);
    }

    pub fn set(&self, path: &str, interface: &'static str, changes: &[(&str, Value)]) {
        for (name, value) in changes {
            self.put(path, interface, name, value.clone());
        }
        let changes = changes.iter().map(|(name, value)| (name.to_string(), value.clone())).collect();
        self.connection.emit_properties_changed(path, interface, changes, &[]).unwrap();
    }

    /// Says that a property changed but not to what.
    pub fn invalidate(&self, path: &str, interface: &'static str, name: &str) {
        self.connection.emit_properties_changed(path, interface, VarDict::new(), &[name]).unwrap();
    }

    pub fn gets(&self) -> Vec<String> {
        self.shared.lock().unwrap().gets.clone()
    }

    /// What was called and set since the last time.
    pub fn take_calls(&self) -> Vec<String> {
        let start = Instant::now();
        // Those that have an answer get it soon.
        while self.shared.lock().unwrap().unanswered != 0 && start.elapsed() < Duration::from_millis(700) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut shared = self.shared.lock().unwrap();
        let mut answers = std::mem::take(&mut shared.answers);
        answers.sort();
        let mut calls = std::mem::take(&mut shared.calls);
        calls.append(&mut answers);
        calls
    }
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.connection.close();
        if let Some(thread) = self.thread.take() {
            _ = thread.join();
        }
    }
}

/// What a scenario runs: this crate, or the C++ runtime.
pub trait Shell {
    /// What it knows, as text that is the same for both.
    fn dump(&mut self) -> String;
    /// Has it do something: a name and arguments that both understand.
    fn run(&mut self, command: &str);
}

/// How often a dump has to stay the same. Unlike a time, that takes longer where threads wait for a processor.
const ROUNDS: u32 = 15;

/// Waits until the dump stays as it is.
pub fn settled(shell: &mut dyn Shell) -> String {
    let start = Instant::now();
    let (mut last, mut quiet) = (shell.dump(), 0);
    while quiet < ROUNDS {
        assert!(start.elapsed() < 3 * TIMEOUT, "it never settles: {last}");
        std::thread::sleep(Duration::from_millis(20));
        let dump = shell.dump();
        quiet = if dump == last { quiet + 1 } else { 0 };
        last = dump;
    }
    last
}

/// Waits for something that has to come, however long the processor is busy with others.
pub fn until(shell: &mut dyn Shell, done: impl Fn(&str) -> bool) -> String {
    let start = Instant::now();
    loop {
        let dump = shell.dump();
        if done(&dump) {
            return dump;
        }
        assert!(start.elapsed() < 6 * TIMEOUT, "it never comes: {dump}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Writes down what a shell knows and asks for in each step.
pub struct Transcript<'a> {
    pub shell: &'a mut dyn Shell,
    pub text: String,
}

impl Transcript<'_> {
    pub fn step(&mut self, name: &str, mocks: &[&Mock], action: impl FnOnce()) {
        action();
        self.note(name, mocks);
    }

    /// Runs a command in the shell.
    pub fn run(&mut self, command: &str, mocks: &[&Mock]) {
        self.shell.run(command);
        self.note(command, mocks);
    }

    /// [`Self::run`] for what other programs take their time with.
    pub fn run_until(&mut self, command: &str, done: impl Fn(&str) -> bool) {
        self.shell.run(command);
        until(self.shell, done);
        self.note(command, &[]);
    }

    fn note(&mut self, name: &str, mocks: &[&Mock]) {
        eprintln!("== {name}");
        let dump = settled(self.shell);
        self.text += &format!("== {name}\n{dump}\n");
        for mock in mocks {
            for call in mock.take_calls() {
                self.text += &format!("> {call}\n");
            }
        }
    }
}

/// The C++ runtime with a shell that evaluates what it is asked over its IPC.
pub struct CppShell {
    qs: PathBuf,
    env: Env,
    config: PathBuf,
    _child: Running,
    pub log: PathBuf,
}

impl CppShell {
    /// `imports` and `qml` are part of the shell; `dump()` in it returns what it knows.
    pub fn start(bus: &TestBus, imports: &str, qml: &str) -> Self {
        Self::start_with(bus, imports, qml, &[])
    }

    pub fn start_with(bus: &TestBus, imports: &str, qml: &str, env: &[(&str, &str)]) -> Self {
        let qs: PathBuf = std::env::var_os("DUX_QS").expect("DUX_QS names the C++ runtime").into();
        let config = bus.dir.write(
            "conf/shell.qml",
            format!(
                "import QtQuick\nimport Quickshell\nimport Quickshell.Io\n{imports}\nShellRoot {{ id: root\n{qml}\n\
                 IpcHandler {{ target: \"test\"\n property string text\n\
                 function run(code: string): string {{ return String(eval(code)); }}\n\
                 function take(): int {{ try {{ text = root.dump(); }} catch (e) {{ text = String(e); }} return text.length; }}\n\
                 function part(from: int): string {{ return \"|\" + text.substring(from, from + 1000) + \"|\"; }}\n\
                 }} }}\n"
            ),
        );
        let mut env = env.iter().fold(bus.env.clone(), |all, (name, value)| all.with(name, value));
        for (name, value) in [("QT_QPA_PLATFORM", "offscreen"), ("LC_ALL", "C.UTF-8")] {
            env = env.with(name, value);
        }
        env = env.with("PATH", &std::env::var("PATH").unwrap());
        let log = bus.dir.path().join("cpp.log");
        let output = std::fs::File::create(&log).unwrap();
        let child = Command::new(&qs)
            .arg("-p")
            .arg(&config)
            .env_clear()
            .envs(env.iter())
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .spawn()
            .unwrap();
        let shell = Self { qs, env, config, _child: Running(child), log };
        let start = Instant::now();
        while shell.call(&["take"]).is_none() {
            assert!(start.elapsed() < TIMEOUT, "{}", std::fs::read_to_string(&shell.log).unwrap());
            std::thread::sleep(Duration::from_millis(20));
        }
        shell
    }

    fn call(&self, arguments: &[&str]) -> Option<String> {
        let output = Command::new(&self.qs)
            .args(["ipc", "-p"])
            .arg(&self.config)
            .args(["call", "test"])
            .args(arguments)
            .env_clear()
            .envs(self.env.iter())
            .output()
            .unwrap();
        output.status.success().then(|| String::from_utf8(output.stdout).unwrap())
    }

    pub fn eval(&self, code: &str) -> String {
        self.call(&["run", code]).unwrap_or_else(|| panic!("{code}: {}", std::fs::read_to_string(&self.log).unwrap()))
    }
}

impl Shell for CppShell {
    /// In parts, as the C++ runtime cuts long answers short.
    fn dump(&mut self) -> String {
        let length = self.call(&["take"]).expect("the shell answers");
        let length: usize = length.trim().parse().unwrap_or_else(|_| {
            panic!("{length:?} is no length: {}", std::fs::read_to_string(&self.log).unwrap());
        });
        (0..length)
            .step_by(1000)
            .map(|from| {
                let part = self.call(&["part", &from.to_string()]).unwrap();
                part.trim_end().strip_prefix('|').unwrap().strip_suffix('|').unwrap().to_owned()
            })
            .collect()
    }

    fn run(&mut self, command: &str) {
        self.eval(command);
    }
}

/// Compares a transcript with the one of the C++ runtime that is kept with the tests.
pub fn assert_golden(name: &str, text: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name).with_extension("txt");
    if std::env::var_os("DUX_BLESS").is_some() {
        let is_recording = std::env::args().any(|argument| argument == "--ignored");
        assert!(is_recording, "only the C++ runtime records: add -- --ignored");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        return;
    }
    let golden = std::fs::read_to_string(&path).unwrap_or_default();
    if golden == text {
        return;
    }
    let lines = golden.lines().zip(text.lines()).position(|(a, b)| a != b);
    let line = lines.unwrap_or_else(|| golden.lines().count().min(text.lines().count()));
    let around = |text: &str| text.lines().skip(line.saturating_sub(6)).take(9).collect::<Vec<_>>().join("\n");
    let (ours, golden) = (around(text), around(&golden));
    panic!("{} differs in line {}\n--- expected\n{golden}\n--- got\n{ours}\n", path.display(), line + 1);
}
