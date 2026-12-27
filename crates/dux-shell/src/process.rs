// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use child::{Child, Event};
use std::borrow::Cow;
use std::process::{Command, Stdio};
use std::thread;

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
    fn set(&self, o: &Obj, data: &[u8]) {
        self.data.replace(data.into());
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
    let mut bytes = kept.take();
    if let Some(all) = p.state::<Collected>() {
        bytes.extend_from_slice(incoming);
        if !p.flag(collector::WAIT) {
            all.set(p, &bytes);
        }
        kept.replace(bytes);
        return;
    }
    let mark = p.string(split::MARK);
    let mut parts = Vec::new();
    if mark.is_empty() {
        parts.extend(Some(bytes).filter(|b| !b.is_empty()));
        parts.push(incoming.to_vec());
    } else {
        if p.state::<Split>().is_some_and(|s| s.is_new.take()) {
            let all = std::mem::take(&mut bytes);
            cut(mark.as_bytes(), &mut bytes, &all, &mut parts);
        }
        cut(mark.as_bytes(), &mut bytes, incoming, &mut parts);
        kept.replace(bytes);
    }
    for part in parts {
        p.emit(parser::READ, &[Value::str(text_of(&part))]);
    }
}
/// Quickshell doesn't look for a marker right behind another: `a\n\nb\n` is `a` and `\nb`.
fn cut(mark: &[u8], kept: &mut Vec<u8>, incoming: &[u8], parts: &mut Vec<Vec<u8>>) {
    // Only a marker spanning the join can start in what was kept.
    let mut from = kept.len().saturating_sub(mark.len() - 1);
    kept.extend_from_slice(incoming);
    let mut start = 0;
    while let Some(i) = kept.get(from..).and_then(|rest| find(rest, mark)) {
        parts.push(kept[start..from + i].to_vec());
        start = from + i + mark.len();
        from = start + 1;
    }
    kept.drain(..start);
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
            all.set(p, &rest);
        }
        p.emit(collector::FINISHED, &[]);
    } else if !rest.is_empty() {
        p.emit(parser::READ, &[Value::str(text_of(&rest))]);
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
            "write" => |o, a| tell(o, |c| c.write(arg(a, 0).text().as_bytes()));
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
    child: RefCell<Option<Rc<Child>>>,
    dir: RefCell<Rc<str>>,
    out: [Output; 2],
}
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
    tell(o, |c| c.signal(number))
}
fn tell(o: &Obj, f: impl FnOnce(&Child)) -> Result<Value, Error> {
    let child = o.state::<Process>().and_then(|p| p.child.borrow().clone());
    if let Some(c) = child {
        f(&c);
    }
    Ok(Value::Undefined)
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

pub fn command(o: &Obj, args: &[Value], dir: &str, clear: bool, env: Value) -> Result<Command, Error> {
    let Some(first) = args.first() else { return Err(Error::new(NO_COMMAND)) };
    let c = config(o);
    let first = first.text();
    let mut cmd = match first.strip_prefix("root://") {
        Some(path) => Command::new(std::path::Path::new(&c.shell_dir).join(path.trim_start_matches('/'))),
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
    let mut cmd = command(o, &command_line, dir.as_str().map_or("", AsRef::as_ref), field(CLEAR).truthy(), field(ENV))?;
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
    let mut cmd = command(o, &args, &dir, o.flag(CLEAR), o.get(ENV))?;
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
            PID => child.map_or(Value::Null, |c| c.id().into()),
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
    }
}
const TERMINATE: i32 = 15;
const KILL: i32 = 9;
impl Process {
    fn start(&self, o: &Obj) {
        if !self.wanted.get() || !self.is_live.get() || self.child.borrow().is_some() {
            return;
        }
        let args = values(o, &o.get(COMMAND));
        let Ok(mut cmd) = command(o, &args, &self.dir.borrow(), o.flag(CLEAR), o.get(ENV)) else { return };
        self.wanted.set(false);
        // Without a parser, what it writes is thrown away.
        let output = |slot| if o.obj(slot).is_some() { Stdio::piped() } else { Stdio::null() };
        let input = if o.flag(STDIN) { Stdio::piped() } else { Stdio::null() };
        cmd.stdout(output(OUT)).stderr(output(ERR)).stdin(input);
        for out in &self.out {
            out.kept.take();
            out.is_closed.set(false);
        }
        let to = events::target(o);
        let child = Child::start(cmd, move |event| to.post(move |o| happened(o, event)));
        match child {
            Ok(child) => _ = self.child.replace(Some(Rc::new(child))),
            Err(e) => o.warn(&e.to_string()),
        }
    }
    fn receive(&self, o: &Obj) {
        let Some(child) = self.child.borrow().clone() else { return };
        for ((slot, out), data) in [OUT, ERR].into_iter().zip(&self.out).zip(child.take()) {
            if !data.is_empty()
                && !out.is_closed.get()
                && let Some(p) = o.obj(slot)
            {
                feed(&p, &out.kept, &data);
            }
        }
    }
}
fn happened(o: &Obj, event: Event) {
    let Some(p) = o.state::<Process>() else { return };
    match event {
        Event::Started => {
            o.announce(PID);
            o.announce(RUNNING);
            o.emit(STARTED, &[]);
        }
        Event::Failed => {
            let command: Vec<_> = values(o, &o.get(COMMAND)).iter().map(|a| format!("{:?}", a.text())).collect();
            o.engine().warn(&Error::new(format!(
                "Process failed to start, likely because the binary could not be found. Command: QList({})",
                command.join(", ")
            )));
            p.child.take();
            o.announce(RUNNING);
        }
        Event::Output => p.receive(o),
        Event::Ended(status) => {
            p.receive(o);
            p.child.take();
            for (slot, out) in [OUT, ERR].into_iter().zip(&p.out) {
                if let Some(parser) = o.obj(slot) {
                    end(&parser, &out.kept);
                }
                out.kept.take();
            }
            let (code, crashed) = outcome(status);
            o.emit(EXITED, &[code.into(), i32::from(crashed).into()]);
            o.announce(RUNNING);
            o.announce(PID);
            // `running` may have been set again before it had ended.
            p.start(o);
        }
    }
}
/// The exit code, or the signal that ended it.
fn outcome(status: Option<std::process::ExitStatus>) -> (i32, bool) {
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
