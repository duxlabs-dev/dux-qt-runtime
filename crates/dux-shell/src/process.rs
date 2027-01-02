// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use crate::sandbox::worker::{self, Asked, Wanted};
use child::{Child, Event};
use std::borrow::Cow;
use std::process::{Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

pub fn register(e: &Engine) {
    e.register(
        "Quickshell.Io",
        &[],
        &[
            ("Process", &PROCESS),
            ("DataStream", &STREAM),
            ("DataStreamParser", &PARSER),
            ("StdioCollector", &COLLECTOR),
            ("SplitParser", &SPLIT),
        ],
    );
}

class! {
    pub(super) STREAM "DataStream", mod stream {
        qt: "DataStream";
        kind: Kind::Abstract("stream base");
        props {
            PARSER "parser": Ty::Object("DataStreamParser");
        }
        notify {
            "readerChanged" => "parser";
        }
    }
}
class! {
    PARSER "DataStreamParser", mod parser {
        qt: "DataStreamParser";
        kind: Kind::Abstract("parser base");
        signals {
            READ "read"("data");
        }
    }
}
class! {
    COLLECTOR "StdioCollector": PARSER, mod collector {
        qt: "StdioCollector";
        state: |_| Rc::new(Collected::default());
        props {
            TEXT "text": Ty::String, flag::READONLY | flag::COMPUTED;
            DATA "data": Ty::Var, flag::READONLY | flag::COMPUTED;
            WAIT "waitForEnd": Ty::Bool => Def::Bool(true);
        }
        signals {
            FINISHED "streamFinished";
        }
        notify {
            "dataChanged" => "text";
        }
    }
}
class! {
    SPLIT "SplitParser": PARSER, mod split {
        qt: "SplitParser";
        state: |_| Rc::new(Split::default());
        props {
            MARK "splitMarker": Ty::String => Def::Str("\n");
        }
    }
}
/// The text of these bytes. Nearly all are valid, which is quicker to find out for all of them at once.
fn text_of(bytes: &[u8]) -> Cow<'_, str> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(text);
    }
    let mut text = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        text.push_str(chunk.valid());
        text.extend(std::iter::repeat_n(char::REPLACEMENT_CHARACTER, chunk.invalid().len()));
    }
    Cow::Owned(text)
}
#[derive(Default)]
struct Collected {
    data: RefCell<Rc<[u8]>>,
    text: RefCell<Option<Value>>,
}
impl Native for Collected {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        if slot == collector::DATA {
            return o.engine().js().array_buffer(&self.data.borrow());
        }
        o.engine().track(o, collector::DATA);
        let text = || Value::str(text_of(&self.data.borrow()));
        self.text.borrow_mut().get_or_insert_with(text).clone()
    }
}
impl Collected {
    fn set(&self, o: &Obj, data: Rc<[u8]>) {
        self.data.replace(data);
        self.text.take();
        // Also when it is the same.
        o.announce(collector::DATA);
    }
}
#[derive(Default)]
struct Split {
    /// What is kept has yet to be searched for the new marker.
    is_new: Cell<bool>,
}
impl Native for Split {
    fn changed(&self, _: &Obj, slot: Slot, _: &Value) {
        if slot == split::MARK {
            self.is_new.set(true);
        }
    }
}
/// Gives `incoming` to the parser `p`, for which `kept` holds what it can't use yet.
pub fn feed(p: &Obj, kept: &RefCell<Vec<u8>>, incoming: &[u8]) {
    if p.state::<Collected>().is_some() {
        return collect(p, kept, incoming);
    }
    let mut records = Records::new(p, kept.take(), incoming.to_vec());
    let mut parts = Vec::new();
    while let Some(part) = records.next() {
        parts.push(part.to_vec());
    }
    kept.replace(records.rest());
    for part in parts {
        read(p, &part);
    }
}
fn read(p: &Obj, part: &[u8]) {
    p.emit(parser::READ, &[Value::str(text_of(part))]);
}
fn collect(p: &Obj, kept: &RefCell<Vec<u8>>, incoming: &[u8]) {
    kept.borrow_mut().extend_from_slice(incoming);
    if let Some(all) = p.state::<Collected>()
        && !p.flag(collector::WAIT)
    {
        // A handler may put another parser in its place, which empties `kept`.
        let data = kept.borrow()[..].into();
        all.set(p, data);
    }
}
/// What was read at once behind what was kept, on its way to a parser one record at a time. The marker is the one at
/// the time it was read.
struct Records {
    mark: Rc<str>,
    bytes: Vec<u8>,
    /// Of the next record.
    start: usize,
    /// Where to look for its end.
    from: usize,
    /// How much was kept, if that has yet to be searched for a new marker by itself.
    kept: Option<usize>,
    is_done: bool,
}
impl Records {
    fn new(p: &Obj, mut kept: Vec<u8>, incoming: Vec<u8>) -> Self {
        let mark = p.string(split::MARK);
        let count = kept.len();
        let bytes = if kept.is_empty() {
            incoming
        } else {
            kept.extend_from_slice(&incoming);
            kept
        };
        // Without a marker, what was kept is a record of its own.
        let is_apart = mark.is_empty() || p.state::<Split>().is_some_and(|s| s.is_new.take());
        let mut all = Self { mark, bytes, start: 0, from: 0, kept: is_apart.then_some(count), is_done: false };
        if !is_apart {
            all.join(count);
        }
        all
    }
    /// Only a marker spanning the join can start in what was kept.
    fn join(&mut self, kept: usize) {
        self.from = self.start + (kept - self.start).saturating_sub(self.mark.len() - 1);
    }
    /// Quickshell doesn't look for a marker right behind another: `a\n\nb\n` is `a` and `\nb`.
    fn next(&mut self) -> Option<&[u8]> {
        while !self.is_done {
            let start = self.start;
            let end = self.kept.unwrap_or(self.bytes.len());
            if self.mark.is_empty() {
                self.is_done = self.kept.take().is_none();
                self.start = end;
                if self.is_done || end > 0 {
                    return Some(&self.bytes[start..end]);
                }
            } else if let Some(i) = self.bytes.get(self.from..end).and_then(|b| find(b, self.mark.as_bytes())) {
                let end = self.from + i;
                self.start = end + self.mark.len();
                self.from = self.start + 1;
                return Some(&self.bytes[start..end]);
            } else if let Some(kept) = self.kept.take() {
                self.join(kept);
            } else {
                self.is_done = true;
            }
        }
        None
    }
    /// What has yet to end, once there is no next one.
    fn rest(mut self) -> Vec<u8> {
        if self.start == 0 { self.bytes } else { self.bytes.split_off(self.start) }
    }
}
fn find(bytes: &[u8], mark: &[u8]) -> Option<usize> {
    match mark {
        [byte] => memchr::memchr(*byte, bytes),
        _ => bytes.windows(mark.len()).position(|w| w == mark),
    }
}
/// No more comes for `p`.
fn end(p: &Obj, kept: &RefCell<Vec<u8>>) {
    let rest = kept.take();
    if let Some(all) = p.state::<Collected>() {
        if p.flag(collector::WAIT) {
            all.set(p, rest.into());
        }
        p.emit(collector::FINISHED, &[]);
    } else if !rest.is_empty() {
        read(p, &rest);
    }
}
class! {
    PROCESS "Process", mod process {
        qt: "Process";
        state: |_| Rc::new(Process::default());
        props {
            RUNNING "running": Ty::Bool, flag::COMPUTED;
            PID "processId": Ty::Var, flag::READONLY | flag::COMPUTED;
            COMMAND "command": Ty::Array;
            DIR "workingDirectory": Ty::String, flag::COMPUTED;
            ENV "environment": Ty::Var;
            CLEAR "clearEnvironment": Ty::Bool;
            OUT "stdout": Ty::Object("DataStreamParser");
            ERR "stderr": Ty::Object("DataStreamParser");
            STDIN "stdinEnabled": Ty::Bool;
        }
        signals {
            STARTED "started";
            EXITED "exited"("exitCode", "exitStatus");
        }
        notify {
            "environmentClearChanged" => "clearEnvironment";
            "stdoutParserChanged" => "stdout";
            "stderrParserChanged" => "stderr";
        }
        methods {
            "exec" => exec;
            "signal" => signal;
            "write" => |o, a| Ok(tell(o, |c| c.write(arg(a, 0).text().as_bytes())));
            "startDetached" => start_detached;
        }
    }
}
use self::process::*;
#[derive(Default)]
struct Process {
    /// It is to run as soon as it can. `running` says whether it does, which is so until it has ended.
    wanted: Cell<bool>,
    /// The config is in use.
    is_live: Cell<bool>,
    child: RefCell<Option<Rc<Program>>>,
    dir: RefCell<Rc<str>>,
    out: [Output; 2],
    unread: RefCell<Unread>,
    /// There is something to take from the child.
    has_more: Cell<bool>,
    /// It has ended with this exit code, or crashed with this signal, and is to say so once all it wrote was read.
    ended: Cell<Option<(i32, bool)>>,
    is_reading: Cell<bool>,
    /// A later turn goes on with it.
    goes_on: Cell<bool>,
}
pub(crate) enum Program {
    Here(Child),
    /// The shell runs it, outside of the sandbox this process is in.
    Asked(Asked),
}
impl Program {
    #[cfg(target_os = "linux")]
    pub fn asked(&self) -> Option<&Asked> {
        if let Self::Asked(asked) = self { Some(asked) } else { None }
    }
    fn id(&self) -> Option<i32> {
        match self {
            Self::Here(child) => Some(child.id()),
            Self::Asked(asked) => asked.id(),
        }
    }
    fn signal(&self, number: i32) {
        match self {
            Self::Here(child) => child.signal(number),
            Self::Asked(asked) => asked.signal(number),
        }
    }
    fn write(&self, data: &[u8]) {
        match self {
            Self::Here(child) => child.write(data),
            Self::Asked(asked) => asked.write(data),
        }
    }
    fn end_input(&self) {
        match self {
            Self::Here(child) => child.end_input(),
            Self::Asked(asked) => asked.end_input(),
        }
    }
    fn take(&self) -> [Vec<u8>; 2] {
        match self {
            Self::Here(child) => child.take(),
            Self::Asked(asked) => asked.take(),
        }
    }
}
/// What was taken from the child: first all of its output, then all of its errors.
#[derive(Default)]
struct Unread {
    streams: [Vec<u8>; 2],
    /// Of the stream that is being read, with the parser it had when that began.
    records: Option<(usize, Obj, Records)>,
}
/// How long the output of one process may keep the events and frames waiting. A handler that takes longer still does, and
/// so does a collector, which gets all of it at once.
const LONGEST_READ: Duration = Duration::from_millis(4);
#[derive(Default)]
struct Output {
    kept: RefCell<Vec<u8>>,
    /// Its parser was replaced while the process ran: nothing more is read.
    is_closed: Cell<bool>,
}
fn signal(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    let number = arg(a, 0).number() as i32;
    // It can only end a process there.
    if cfg!(windows) && ![KILL, TERMINATE].contains(&number) {
        if o.flag(RUNNING) {
            o.warn(&format!("Cannot send signal {number} as windows has no signals."));
        }
        return Ok(Value::Undefined);
    }
    tell(o, |c| {
        c.signal(number);
        if number == STOP
            && let Program::Here(child) = c
        {
            worker::stopped(o.engine(), child.id())
        }
    });
    Ok(Value::Undefined)
}
fn program_of(o: &Obj) -> Option<Rc<Program>> {
    o.state::<Process>()?.child.borrow().clone()
}
fn tell(o: &Obj, f: impl FnOnce(&Program)) -> Value {
    if let Some(program) = program_of(o) {
        f(&program);
    }
    Value::Undefined
}
fn context(o: &Obj, v: Value) -> Vec<(Slot, Value)> {
    if let Value::Js(r) = &v
        && !o.engine().js().is_array(r)
    {
        return o
            .engine()
            .js()
            .entries(r)
            .into_iter()
            .filter_map(|(k, v)| {
                Some((
                    match &*k {
                        "command" => COMMAND,
                        "environment" => ENV,
                        "clearEnvironment" => CLEAR,
                        "workingDirectory" => DIR,
                        _ => return None,
                    },
                    v,
                ))
            })
            .collect();
    }
    vec![(COMMAND, v)]
}
fn exec(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    o.set(RUNNING, false);
    for (s, v) in context(o, arg(a, 0)) {
        o.write(s, v)?
    }
    if values(o, &o.get(COMMAND)).is_empty() {
        o.warn(NO_COMMAND);
    } else {
        o.set(RUNNING, true);
    }
    Ok(Value::Undefined)
}
const NO_COMMAND: &str = "Cannot start process as command is empty.";

fn environment(cmd: &mut Command, env: &Env, clear: bool) {
    // Changing PATH, even to its current value, makes std fork to search
    // for the program. Keep posix_spawn for the common inherited path so
    // writing to the shell heap after a launch does not fault every page.
    #[cfg(unix)]
    if !clear && std::env::var_os("PATH").as_deref() == env.get("PATH").map(std::ffi::OsStr::new) {
        for (key, _) in std::env::vars_os() {
            if key.to_str().is_none_or(|k| !env.is_set(k)) {
                cmd.env_remove(key);
            }
        }
        cmd.envs(env.iter().filter(|(key, _)| *key != "PATH"));
        return;
    }
    cmd.env_clear();
    if !clear {
        cmd.envs(env.iter());
    }
}

fn working_directory(o: &Obj) -> String {
    let global = o.engine().singleton(&o.engine().native_type(&GLOBAL));
    global.map_or_else(|_| config(o).working_directory.clone(), |g| g.string(global::DIR).to_string())
}

/// The file that `root://` stands for.
fn in_shell(o: &Obj, name: &str) -> Option<std::path::PathBuf> {
    let path = name.strip_prefix("root://")?;
    Some(std::path::Path::new(&config(o).shell_dir).join(path.trim_start_matches('/')))
}
/// The command, if this is a worker whose shell runs it.
pub fn relayed(o: &Obj, args: &[Value]) -> Option<Vec<String>> {
    let first = args.first()?.text();
    let first = in_shell(o, &first)
        .map_or_else(|| crate::file::local(&first).to_string(), |path| path.to_string_lossy().into_owned());
    let command: Vec<_> = [first].into_iter().chain(args.iter().skip(1).map(|v| v.text().to_string())).collect();
    worker::relays(o.engine(), &command).then_some(command)
}

pub fn command(o: &Obj, args: &[Value], dir: &str, clear: bool, env: Value) -> Result<Command, Error> {
    let Some(first) = args.first() else { return Err(Error::new(NO_COMMAND)) };
    let c = config(o);
    let first = first.text();
    let mut cmd = match in_shell(o, &first) {
        Some(path) => Command::new(path),
        #[cfg(unix)]
        None => program(crate::file::local(&first), &c.env),
        #[cfg(not(unix))]
        None => Command::new(crate::file::local(&first)),
    };
    cmd.args(args.iter().skip(1).map(|v| v.text().to_string()));
    environment(&mut cmd, &c.env, clear);
    if let Value::Js(r) = env {
        for (k, v) in o.engine().js().entries(&r) {
            if v.is_nullish() {
                if clear && let Some(text) = c.env.get(&k) {
                    cmd.env(k.as_ref(), text);
                } else {
                    cmd.env_remove(k.as_ref());
                }
            } else {
                cmd.env(k.as_ref(), v.text().as_ref());
            }
        }
    }
    worker::mark(o.engine(), o.state::<Process>().map(|_| o), &mut cmd);
    let path = std::path::Path::new(&working_directory(o)).join(dir);
    if !path.as_os_str().is_empty() {
        cmd.current_dir(path);
    }
    Ok(cmd)
}

#[cfg(unix)]
fn program(name: &str, env: &Env) -> Command {
    use rustix::fs::{Access, access};
    if name.contains('/') {
        return Command::new(name);
    }
    let path = env.get("PATH").map(std::ffi::OsString::from).or_else(|| std::env::var_os("PATH"));
    let Some(path) = path else { return Command::new(name) };
    let found = std::env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|file| file.is_file() && access(file, Access::EXEC_OK).is_ok());
    found.map_or_else(|| Command::new(name), Command::new)
}

#[cfg(unix)]
#[test]
fn a_childs_path_does_not_choose_the_program() {
    let o = crate::tests::qml(
        r#"import Quickshell.Io
        Process { environment: ({ PATH: "/no/such/bin" }) }"#,
    );
    let args = ["sh", "-c", "echo $0; echo $PATH"].map(Value::from);
    let mut cmd = command(&o, &args, "", false, o.get(ENV)).unwrap();
    let output = String::from_utf8(cmd.output().unwrap().stdout).unwrap();
    let mut lines = output.lines();
    let name = lines.next().unwrap();
    assert!(name.starts_with('/') && name.ends_with("/sh"), "{name}");
    assert_eq!(lines.next(), Some("/no/such/bin"));
}

#[cfg(unix)]
#[test]
fn programs_see_their_whole_path_as_their_name() {
    let name = |file: &str| {
        let mut cmd = program(file, &Env::current());
        cmd.args(["-c", "echo $0"]);
        String::from_utf8(cmd.output().unwrap().stdout).unwrap().trim().to_owned()
    };
    assert!(name("sh").starts_with('/') && name("sh").ends_with("/sh"), "{}", name("sh"));
    assert_eq!(name("/bin/sh"), "/bin/sh");
}
pub fn exec_detached(o: &Obj, a: &[Value]) -> Result<Value, Error> {
    let value = arg(a, 0);
    let option = |name: &str| match &value {
        Value::Js(r) => o.engine().js().entries(r).into_iter().find(|(k, _)| &**k == name).map(|(_, v)| v),
        _ => None,
    };
    let (activation, unbind) = (option("xdgActivation"), option("unbindStdout"));
    let fields = context(o, value);
    let field = |s| fields.iter().find(|(k, _)| *k == s).map(|(_, v)| v.clone()).unwrap_or_default();
    let command_line = values(o, &field(COMMAND));
    if command_line.is_empty() {
        o.engine().warn(&Error::new(NO_COMMAND));
        return Ok(Value::Undefined);
    }
    let dir = field(DIR);
    let (dir, clear, environment) = (dir.as_str().map_or("", AsRef::as_ref), field(CLEAR).truthy(), field(ENV));
    if let Some(command) = relayed(o, &command_line) {
        worker::start_detached(o.engine(), Wanted { command, dir, clear, environment });
        return Ok(Value::Undefined);
    }
    let mut cmd = command(o, &command_line, dir, clear, environment)?;
    detach(&mut cmd);
    if unbind.is_some_and(|v| !v.truthy()) {
        cmd.stdout(Stdio::inherit()).stderr(Stdio::inherit());
    }
    if activation.is_some_and(|v| v.truthy()) {
        activation_token(o.engine(), move |token| {
            if let Some(token) = token {
                cmd.env("XDG_ACTIVATION_TOKEN", &token).env("DESKTOP_STARTUP_ID", token);
            }
            let_go(cmd);
        });
    } else {
        let_go(cmd);
    }
    Ok(Value::Undefined)
}
fn start_detached(o: &Obj, _: &[Value]) -> Result<Value, Error> {
    let args = values(o, &o.get(COMMAND));
    if args.is_empty() {
        o.warn(NO_COMMAND);
        return Ok(Value::Undefined);
    }
    let dir = o.state::<Process>().map(|p| p.dir.borrow().clone()).unwrap_or_default();
    let (clear, environment) = (o.flag(CLEAR), o.get(ENV));
    if let Some(command) = relayed(o, &args) {
        worker::start_detached(o.engine(), Wanted { command, dir: &dir, clear, environment });
        return Ok(Value::Undefined);
    }
    let mut cmd = command(o, &args, &dir, clear, environment)?;
    detach(&mut cmd);
    let_go(cmd);
    Ok(Value::Undefined)
}
/// Starts it on its own. Like Qt, this doesn't say when it can't.
pub fn let_go(mut cmd: Command) {
    // Somebody has to take note of its end.
    _ = thread::Builder::new().name("detached".into()).stack_size(256 << 10).spawn(move || {
        if let Ok(mut child) = crate::child::alone(|| cmd.spawn()) {
            _ = child.wait();
        }
    });
}
pub fn detach(cmd: &mut Command) {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
}
impl Native for Process {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        let child = self.child.borrow().clone();
        match slot {
            RUNNING => child.is_some().into(),
            PID => child.and_then(|c| c.id()).map_or(Value::Null, Value::from),
            _ if self.dir.borrow().is_empty() => Value::str(working_directory(o)),
            _ => self.dir.borrow().clone().into(),
        }
    }
    fn filter(&self, o: &Obj, slot: Slot, v: Value) -> Option<Value> {
        match slot {
            RUNNING => {
                self.wanted.set(v.truthy());
                if v.truthy() {
                    self.start(o);
                } else if let Some(c) = self.child.borrow().as_ref() {
                    c.signal(TERMINATE);
                }
                None
            }
            DIR => {
                let dir = v.text();
                let dir = if dir.is_empty() {
                    dir
                } else {
                    let path = std::path::Path::new(&working_directory(o)).join(&*dir);
                    dux_services::qt::path::clean(&path.to_string_lossy()).into()
                };
                if self.dir.replace(dir.clone()) != dir {
                    o.announce(DIR);
                }
                None
            }
            // A binding that gives the same command anew changes nothing.
            COMMAND => {
                let text = |v: &Value| values(o, v).iter().map(Value::text).collect::<Vec<_>>();
                (text(&v) != text(&o.get(COMMAND))).then_some(v)
            }
            _ => Some(v),
        }
    }
    fn complete(&self, o: &Obj) {
        reload::after(o, |o| {
            if let Some(p) = o.state::<Process>() {
                p.is_live.set(true);
                p.start(o);
            }
        })
    }
    fn changed(&self, o: &Obj, s: Slot, old: &Value) {
        match s {
            OUT | ERR => {
                let i = usize::from(s == ERR);
                if self.child.borrow().is_some() && !old.is_nullish() {
                    self.out[i].is_closed.set(true);
                    self.out[i].kept.take();
                }
            }
            COMMAND => self.start(o),
            STDIN if !o.flag(STDIN) => {
                if let Some(c) = self.child.borrow().as_ref() {
                    c.end_input();
                }
            }
            _ => {}
        }
    }
    fn leaving(&self, _: &Obj) {
        self.child.take();
        self.unread.take();
    }
}
const TERMINATE: i32 = 15;
const KILL: i32 = 9;
const STOP: i32 = if cfg!(target_os = "linux") { 19 } else { 17 };
impl Process {
    fn start(&self, o: &Obj) {
        if !self.wanted.get() || !self.is_live.get() || self.child.borrow().is_some() {
            return;
        }
        let args = values(o, &o.get(COMMAND));
        let (dir, clear, environment) = (self.dir.borrow().clone(), o.flag(CLEAR), o.get(ENV));
        if let Some(command) = relayed(o, &args) {
            self.begin();
            let streams = [o.flag(STDIN), o.obj(OUT).is_some(), o.obj(ERR).is_some()];
            let asked = worker::start(o, Wanted { command, dir: &dir, clear, environment }, streams);
            _ = self.child.replace(asked.map(|asked| Rc::new(Program::Asked(asked))));
            return;
        }
        let Ok(mut cmd) = command(o, &args, &dir, clear, environment) else { return };
        // Without a parser, what it writes is thrown away.
        let output = |slot| if o.obj(slot).is_some() { Stdio::piped() } else { Stdio::null() };
        let input = if o.flag(STDIN) { Stdio::piped() } else { Stdio::null() };
        cmd.stdout(output(OUT)).stderr(output(ERR)).stdin(input);
        self.begin();
        let to = events::target(o);
        let child = Child::start(cmd, move |event| to.post(move |o| happened(o, event)));
        match child {
            Ok(child) => _ = self.child.replace(Some(Rc::new(Program::Here(child)))),
            Err(e) => o.warn(&e.to_string()),
        }
    }
    fn begin(&self) {
        self.wanted.set(false);
        for out in &self.out {
            out.kept.take();
            out.is_closed.set(false);
        }
    }
    /// Has the parsers read what there is, for a while in this turn of the event loop and the rest in the next ones.
    fn receive(&self, o: &Obj) {
        // A handler can run the event loop.
        if self.goes_on.get() || self.is_reading.replace(true) {
            return;
        }
        let end = Instant::now() + LONGEST_READ;
        let mut unread = self.unread.take();
        let mut is_late = false;
        while !is_late && !o.is_ending() && self.read_next(o, &mut unread) {
            is_late = Instant::now() >= end;
        }
        self.is_reading.set(false);
        if o.is_ending() {
            return;
        }
        if is_late {
            self.unread.replace(unread);
            self.goes_on.set(true);
            // A timer, as the loop may take several turns for what is put off before it looks at the input. One that
            // is set before the timers of this turn would still run in it.
            let w = o.downgrade();
            o.engine().after_turn(move || {
                if let Some(o) = w.upgrade() {
                    o.engine().after(Duration::ZERO, move || go_on(&w));
                }
            });
        } else if let Some(end) = self.ended.take() {
            self.finish(o, end);
        }
    }
    /// Takes one step: a record, or what comes before the first of a stream. False if there is nothing left.
    fn read_next(&self, o: &Obj, unread: &mut Unread) -> bool {
        // A parser that is replaced still gets the records of this stream, but nobody the rest.
        if let Some((_, parser, records)) = &mut unread.records
            && let Some(record) = records.next()
        {
            read(parser, record);
            return true;
        }
        if let Some((i, _, records)) = unread.records.take()
            && !self.out[i].is_closed.get()
        {
            self.out[i].kept.replace(records.rest());
        }
        if let Some(i) = unread.streams.iter().position(|s| !s.is_empty()) {
            let data = std::mem::take(&mut unread.streams[i]);
            let out = &self.out[i];
            if let Some(p) = o.obj([OUT, ERR][i]).filter(|_| !out.is_closed.get()) {
                if p.state::<Collected>().is_some() {
                    collect(&p, &out.kept, &data);
                } else {
                    let records = Records::new(&p, out.kept.take(), data);
                    unread.records = Some((i, p, records));
                }
            }
            return true;
        }
        let child = self.child.borrow().clone().filter(|_| self.has_more.take());
        child.map(|c| unread.streams = c.take()).is_some()
    }
    fn finish(&self, o: &Obj, (code, crashed): (i32, bool)) {
        self.child.take();
        for (slot, out) in [OUT, ERR].into_iter().zip(&self.out) {
            if let Some(parser) = o.obj(slot) {
                end(&parser, &out.kept);
            }
            out.kept.take();
            if o.is_ending() {
                return;
            }
        }
        o.emit(EXITED, &[code.into(), i32::from(crashed).into()]);
        for slot in [RUNNING, PID] {
            if o.is_ending() {
                return;
            }
            o.announce(slot);
        }
        if o.is_ending() {
            return;
        }
        // `running` may have been set again before it had ended.
        self.start(o);
    }
}
fn go_on(o: &dux_engine::WeakObj) {
    if let Some(o) = o.upgrade().filter(|o| !o.is_ending())
        && let Some(p) = o.state::<Process>()
    {
        p.goes_on.set(false);
        p.receive(&o);
    }
}
/// The command as Qt writes it.
fn written(o: &Obj) -> String {
    let command: Vec<_> = values(o, &o.get(COMMAND)).iter().map(|a| format!("{:?}", a.text())).collect();
    format!("QList({})", command.join(", "))
}
#[cfg(target_os = "linux")]
/// The one that the shell runs for it.
pub fn asked(o: &Obj) -> Option<Rc<Program>> {
    program_of(o).filter(|p| p.asked().is_some())
}
#[cfg(target_os = "linux")]
/// The shell won't run it.
pub fn refused(o: &Obj, why: &str) {
    let Some(p) = o.state::<Process>().filter(|_| !o.is_ending()) else { return };
    p.child.take();
    o.warn(&format!("Process was not started: {why} Command: {}", written(o)));
    o.announce(RUNNING);
    if !o.is_ending() {
        p.start(o)
    }
}
pub fn ended(o: &Obj, code: i32, crashed: bool) {
    let Some(p) = o.state::<Process>().filter(|_| !o.is_ending()) else { return };
    p.has_more.set(true);
    p.ended.set(Some((code, crashed)));
    p.receive(o);
}
pub fn happened(o: &Obj, event: Event) {
    let Some(p) = o.state::<Process>().filter(|_| !o.is_ending()) else { return };
    match event {
        Event::Started => {
            o.announce(PID);
            o.announce(RUNNING);
            o.emit(STARTED, &[]);
        }
        Event::Failed => {
            o.engine().warn(&Error::new(format!(
                "Process failed to start, likely because the binary could not be found. Command: {}",
                written(o)
            )));
            p.child.take();
            o.announce(RUNNING);
        }
        Event::Output => {
            p.has_more.set(true);
            p.receive(o);
        }
        Event::Ended(status) => {
            let (code, crashed) = outcome(status);
            ended(o, code, crashed)
        }
    }
}
/// The exit code, or the signal that ended it.
fn outcome(status: Option<ExitStatus>) -> (i32, bool) {
    let Some(status) = status else { return (-1, true) };
    if let Some(code) = status.code() {
        return (code, false);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        (status.signal().unwrap_or(-1), true)
    }
    #[cfg(not(unix))]
    (-1, true)
}

#[test]
fn split_parser_strips_one_leading_byte_order_mark_per_record() {
    let parser = super::tests::qml(
        r#"import Quickshell.Io
        SplitParser {
            property string output: ""
            onRead: part => output += "[" + part + "]"
        }"#,
    );
    let kept = RefCell::default();
    feed(&parser, &kept, b"\xef\xbb");
    feed(&parser, &kept, b"\xbfabc\n\xef\xbb\xbfhello\xef\xbb\xbf\n\xef\xbb\xbfbye");
    end(&parser, &kept);
    assert_eq!(parser.get_named("output").unwrap().text().as_ref(), "[abc][hello\u{feff}][bye]");
    parser.destroy();
}

#[test]
fn stream_text_replaces_each_bad_byte() {
    assert_eq!(text_of(b"ab\xf0\x9f"), "ab��");
    assert_eq!(text_of(b"ab\xf0\x9f\x98\x8a"), "ab😊");
    assert_eq!(text_of(b"\xe0\xa0\0"), "��\0");
}

#[test]
fn collector_handlers_run_in_reverse_declaration_order() {
    for (handlers, expected) in [
        (r#"onTextChanged: events += "text "; onDataChanged: events += "data ""#, "data text end"),
        (r#"onDataChanged: events += "data "; onTextChanged: events += "text ""#, "text data end"),
    ] {
        let o = super::tests::qml(&format!(
            r#"import Quickshell.Io
            StdioCollector {{
                id: collector
                property string events: ""
                property string copy: text
                property int size: data.byteLength
                property string signalType: typeof collector.textChanged
                property string observed: ""
                Component.onCompleted: dataChanged.connect(() => observed = copy + size)
                {handlers}
                onStreamFinished: events += "end"
            }}"#,
        ));
        let kept = RefCell::default();
        for wait in [true, false] {
            o.set(o.ty().slot(dux_engine::Atom::new("events")).unwrap(), "");
            o.set(collector::WAIT, wait);
            feed(&o, &kept, b"one");
            end(&o, &kept);
            assert_eq!(&*o.get_named("events").unwrap().text(), expected);
            assert_eq!(&*o.get_named("copy").unwrap().text(), "one");
            assert_eq!(&*o.get_named("size").unwrap().text(), "3");
            assert_eq!(&*o.get_named("signalType").unwrap().text(), "undefined");
            assert_eq!(&*o.get_named("observed").unwrap().text(), "one3");
        }
        o.destroy();
    }
}

#[test]
fn stream_separator_can_span_reads_and_change() {
    let parser = super::tests::qml(
        r#"import Quickshell.Io
SplitParser {
    splitMarker: "::"
    property string output: ""
    onRead: part => output += "[" + part + "]"
}"#,
    );
    let kept = RefCell::default();
    feed(&parser, &kept, b"ab:");
    feed(&parser, &kept, b":c--d");
    parser.set(split::MARK, "--");
    feed(&parser, &kept, b"--");
    // As in Quickshell, which passes over a marker behind another.
    feed(&parser, &kept, b"e----f--");
    feed(&parser, &kept, b"tail");
    end(&parser, &kept);
    assert_eq!(parser.get_named("output").unwrap().text().as_ref(), "[ab][c][d][e][--f][tail]");
    parser.destroy();
}

#[cfg(unix)]
#[test]
fn a_program_ahead_of_its_reader_waits() {
    use std::sync::mpsc;
    use std::time::Duration;
    let mut cmd = Command::new("sh");
    cmd.args(["-c", "yes | head -c 9000000; echo done >&2"]).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (tx, rx) = mpsc::channel();
    let child = Child::start(cmd, move |e| _ = tx.send(e)).unwrap();
    let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(matches!(next(), Event::Started));
    assert!(matches!(next(), Event::Output));
    thread::sleep(Duration::from_millis(100));
    assert!(rx.try_recv().is_err());
    let mut read = [0; 2];
    let mut take = || {
        let taken = child.take();
        assert!(taken.iter().all(|t| t.len() <= 3 << 20));
        read = [read[0] + taken[0].len(), read[1] + taken[1].len()];
    };
    take();
    while !matches!(next(), Event::Ended(Some(s)) if s.success()) {
        take();
    }
    take();
    assert_eq!(read, [9_000_000, 5]);
}

#[cfg(unix)]
#[test]
fn process_keeps_the_search_path_and_only_the_configured_environment() {
    let path = std::env::var("PATH").unwrap();
    let env = [("PATH", path.as_str()), ("DUX_TEST", "yes")].into_iter().collect();
    let mut cmd = Command::new("env");
    environment(&mut cmd, &env, false);
    assert!(!cmd.get_envs().any(|(key, _)| key == "PATH"));
    let output = cmd.output().unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let mut lines: Vec<_> = text.lines().collect();
    lines.sort();
    assert_eq!(lines, ["DUX_TEST=yes", &format!("PATH={path}")]);

    let mut empty = Command::new("env");
    environment(&mut empty, &env, true);
    assert!(empty.output().unwrap().stdout.is_empty());
    let mut other = Command::new("env");
    environment(&mut other, &env.with("PATH", "/no/such/bin"), false);
    assert_eq!(other.output().unwrap_err().kind(), std::io::ErrorKind::NotFound);
}
