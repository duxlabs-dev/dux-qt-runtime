// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_quick::Unread;
use dux_services::io::{Interest, Watch};
use dux_services::replace::Replaced;
use dux_services::service::lock;
use std::time::{Duration, Instant};
use std::{
    collections::VecDeque,
    fs,
    io::{self, Read, Write},
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        mpsc::{self, Receiver, Sender},
    },
};
pub fn register(e: &Engine) {
    e.register(
        "Quickshell.Io",
        &["QtQml"],
        &[
            ("FileView", &FILE),
            ("FileViewInternal", &FILE),
            ("FileViewError", &ERROR),
            ("FileViewAdapter", &json::BASE),
            ("JsonAdapter", &json::ADAPTER),
            ("JsonObject", &json::OBJECT),
        ],
    );
}
class! {
    ERROR "FileViewError", mod error {
        qt: "qs::io::FileViewError";
        kind: Kind::Singleton;
        methods {
            "toString" => |_, a| {
                Ok([
                    "Success",
                    "An unknown error has occurred",
                    "The specified file does not exist",
                    "Permission denied",
                    "The specified path was not a file",
                ]
                .get(arg(a, 0).number() as i32 as usize)
                .copied()
                .unwrap_or("Invalid error")
                .into())
            };
        }
        enums {
            "Enum" { Success = 0, Unknown = 1, FileNotFound = 2, PermissionDenied = 3, NotAFile = 4 }
        }
    }
}
class! {
    FILE "FileView", mod file {
        qt: "qs::io::FileView";
        state: |_| Rc::new(File::default());
        default: "adapter";
        props {
            BLOCK_WRITES "blockWrites": Ty::Bool;
            ATOMIC "atomicWrites": Ty::Bool => Def::Bool(true);
            WATCH "watchChanges": Ty::Bool;
            ADAPTER "adapter": Ty::Object("FileViewAdapter");
            LOADED "loaded": Ty::Bool, flag::READONLY;
            PRELOAD "preload": Ty::Bool => Def::Bool(true);
            BLOCK "blockLoading": Ty::Bool;
            ALL "blockAllReads": Ty::Bool;
            PRINT "printErrors": Ty::Bool => Def::Bool(true);
            PATH "path": Ty::String;
            TEXT "__text": Ty::String, flag::READONLY;
            DATA "__data": Ty::Var, flag::READONLY | flag::COMPUTED;
        }
        signals {
            LOAD "loaded";
            FAIL "loadFailed"("error");
            SAVE "saved";
            ERROR "saveFailed"("error");
            CHANGE "fileChanged";
            UPDATE "adapterUpdated";
            TEXT_CHANGED "textChanged";
            DATA_CHANGED "dataChanged";
            READY "loadedOrAsyncChanged";
        }
        methods {
            "text" => |o, _| Ok(state(o).read(o, file::TEXT));
            "data" => |o, _| Ok(state(o).read(o, file::DATA));
            "waitForJob" => |o, _| Ok(state(o).wait(o).into());
            "reload" => |o, _| {
                state(o).start(o);
                Ok(Value::Undefined)
            };
            "setText" => |o, a| Ok(state(o).write(o, arg(a, 0).text().as_bytes().to_vec(), false).into());
            "setData" => |o, a| {
                let v = arg(a, 0);
                let bytes = if let Some(s) = v.as_str() {
                    s.as_bytes().to_vec()
                } else if let Value::Js(r) = &v && let Some(data) = o.engine().js().bytes(r) {
                    data
                } else {
                    values(o, &v).iter().map(|n| n.number() as u8).collect()
                };
                Ok(state(o).write(o, bytes, false).into())
            };
            "writeAdapter" => |o, _| {
                let Some(a) = o.obj(file::ADAPTER) else {
                    o.warn("Cannot call writeAdapter without an adapter.");
                    return Ok(false.into());
                };
                let bytes = json::to_text(&json::encode(o, a.into(), 0)).into_bytes();
                Ok(state(o).write(o, bytes, true).into())
            };
        }
    }
}
use self::file::*;
static SAVING: Mutex<usize> = Mutex::new(0);
static SAVED: Condvar = Condvar::new();
/// What is to be written. The program doesn't end before it is gone.
struct Save(Arc<Vec<u8>>);
impl Save {
    fn new(bytes: Arc<Vec<u8>>) -> Self {
        *lock(&SAVING) += 1;
        Self(bytes)
    }
}
impl Drop for Save {
    fn drop(&mut self) {
        *lock(&SAVING) -= 1;
        SAVED.notify_all();
    }
}
/// Waits for the saves that a worker still has to do, as Qt's thread pool does at exit.
pub fn finish_saves() {
    let saving = lock(&SAVING);
    drop(SAVED.wait_while(saving, |n| *n > 0));
    dux_services::replace::finish();
}
struct Failure {
    error: io::Error,
    not_a_file: bool,
    attempted: Option<(Vec<u8>, bool)>,
}
impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self { error, not_a_file: false, attempted: None }
    }
}
type Data = Result<Vec<u8>, Failure>;
struct Job {
    path: PathBuf,
    write: Option<Save>,
    atomic: bool,
    id: u64,
    done: Sender<Data>,
}
fn run(job: &Job, replaced: &mut Replaced) -> Data {
    let path = &job.path;
    let Some(Save(bytes)) = &job.write else { return load(path) };
    let existed = path.exists();
    *replaced = save(path, bytes, job.atomic).map_err(|error| Failure {
        error,
        not_a_file: false,
        attempted: Some((bytes.to_vec(), existed)),
    })?;
    Ok(bytes.to_vec())
}
fn load(path: &Path) -> Data {
    let (mut file, _) = dux_quick::open_regular(path).map_err(|e| {
        let not_a_file = matches!(e, Unread::Device | Unread::NotAFile(_));
        Failure { error: e.into(), not_a_file, attempted: None }
    })?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}
fn save(path: &Path, bytes: &[u8], atomic: bool) -> io::Result<Replaced> {
    if let Some(parent) = path.parent() {
        // That is what Quickshell calls any reason.
        fs::create_dir_all(parent).map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?
    }
    if !atomic {
        return fs::write(path, bytes).map(|()| Replaced::default());
    }
    atomic_write(path, bytes)
}
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<Replaced> {
    let mut target = path.to_owned();
    for _ in 0..40 {
        match fs::symlink_metadata(&target) {
            Ok(meta) if meta.is_symlink() => {
                let next = fs::read_link(&target)?;
                target.pop();
                target.push(next);
            }
            Ok(meta) => {
                #[cfg(unix)]
                rustix::fs::access(&target, rustix::fs::Access::WRITE_OK)?;
                return replace(&target, bytes, Some(meta.permissions()));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => return replace(&target, bytes, None),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("too many symbolic links"))
}
fn replace(path: &Path, bytes: &[u8], permissions: Option<fs::Permissions>) -> io::Result<Replaced> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    tmp.write_all(bytes)?;
    if let Some(permissions) = permissions {
        tmp.as_file().set_permissions(permissions)?
    }
    let replaced = Replaced::of(path);
    // Windows refuses while somebody has the file open, if only to look at its size. That is over in a moment.
    let soon = Instant::now() + Duration::from_millis(250);
    loop {
        match tmp.persist(path) {
            Ok(_) => return Ok(replaced),
            Err(e) if cfg!(windows) && e.error.kind() == io::ErrorKind::PermissionDenied && Instant::now() < soon => {
                tmp = e.file;
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e.error),
        }
    }
}

#[test]
fn a_reader_does_not_stop_an_atomic_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings");
    fs::write(&path, "old").unwrap();
    let reader = fs::File::open(&path).unwrap();
    let reading = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        drop(reader);
    });
    drop(atomic_write(&path, b"new").unwrap());
    assert_eq!(fs::read(&path).unwrap(), b"new");
    reading.join().unwrap();
    assert_eq!(dir.path().read_dir().unwrap().count(), 1);
}
struct Pending {
    /// Nothing for a read.
    written: Option<Arc<Vec<u8>>>,
    /// What is written is what the adapter has.
    of_adapter: bool,
    result: Receiver<Data>,
}
#[derive(Default)]
struct File {
    revision: Cell<u64>,
    /// How often there was something new to show.
    turn: Cell<u64>,
    /// The path as it was last taken over from the program.
    target: RefCell<Rc<str>>,
    /// Something of this path was shown.
    is_known: Cell<bool>,
    prepared: Cell<bool>,
    failed: Cell<bool>,
    bytes: RefCell<Rc<[u8]>>,
    jobs: Arc<Mutex<Option<VecDeque<Job>>>>,
    pending: RefCell<Option<Pending>>,
    watch: RefCell<Vec<Watch>>,
    adapter: RefCell<Option<(dux_engine::WeakObj, u64)>>,
}
fn state(o: &Obj) -> &File {
    o.state().unwrap()
}
impl Native for File {
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        // Most views only use text or a JSON adapter. Materialize the JS
        // ArrayBuffer only for data(), and never expose our saved bytes for mutation.
        if slot == DATA { o.engine().js().array_buffer(&self.bytes.borrow()) } else { Value::Undefined }
    }

    fn complete(&self, o: &Obj) {
        self.connect(o);
        if !self.path(o, true) {
            self.watch(o)
        }
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if !o.is_complete() {
            return;
        }
        match s {
            PATH => _ = self.path(o, true),
            WATCH => self.watch(o),
            ADAPTER => {
                self.connect(o);
                if let Some(a) = o.obj(ADAPTER)
                    && o.flag(LOADED)
                {
                    json::load(&a, o.string(TEXT).as_bytes())
                }
            }
            PRELOAD if o.flag(PRELOAD) && !self.prepared.get() => self.start(o),
            _ => {}
        }
    }
    fn leaving(&self, _: &Obj) {
        self.watch.take();
    }
}
impl File {
    fn connect(&self, o: &Obj) {
        if let Some((old, id)) = self.adapter.take() {
            old.disconnect(id);
        }
        if let Some(a) = o.obj(ADAPTER) {
            let w = o.downgrade();
            let id = a.on(json::base::UPDATE, move |_, _| {
                if let Some(o) = w.upgrade() {
                    o.emit(UPDATE, &[])
                }
            });
            self.adapter.replace(Some((a.downgrade(), id)));
        }
    }
    /// Goes over to the path that the program gave, if it is another. `starts`: whether to read it now if it is to be
    /// preloaded.
    fn path(&self, o: &Obj, starts: bool) -> bool {
        let target = o.string(PATH);
        if *self.target.borrow() == target {
            return false;
        }
        self.target.replace(target);
        self.pending.take();
        self.prepared.set(false);
        self.turn.set(self.turn.get() + 1);
        self.is_known.set(false);
        self.watch(o);
        self.bytes.take();
        o.set_together(&[(LOADED, false.into()), (TEXT, "".into())]);
        o.announce(DATA);
        // Who was told can have had it read.
        if starts && o.flag(PRELOAD) && !self.prepared.get() && self.pending.borrow().is_none() {
            self.start(o)
        }
        true
    }
    fn watch(&self, o: &Obj) {
        self.watch.take();
        if !o.flag(WATCH) || o.string(PATH).is_empty() {
            return;
        }
        let path = path(o);
        self.watch_path(o, &path, &path);
        // A directory FileView also reports entry changes in its parent.
        // Omarchy watches current/theme when it replaces current/background.
        if path.is_dir()
            && let Some(parent) = path.parent()
        {
            self.watch_path(o, &path, parent);
        }
    }
    fn watch_path(&self, o: &Obj, path: &Path, source: &Path) {
        let target = events::target(o);
        let stamp = |p: &Path| fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
        let old = Mutex::new(stamp(source));
        let watched = path.to_owned();
        let observed = source.to_owned();
        let changed = move || {
            let new = stamp(&observed);
            if std::mem::replace(&mut *lock(&old), new) == new {
                return;
            }
            let watched = watched.clone();
            target.post(move |o| {
                if o.flag(WATCH) && self::path(o) == watched {
                    o.emit(CHANGE, &[])
                }
            })
        };
        let interest = if source == path { Interest::Contents } else { Interest::Entries };
        match config(o).env.io().watch(source, interest, changed) {
            Ok(watch) => self.watch.borrow_mut().push(watch),
            Err(e) => o.warn(&format!("{} is not watched for changes: {e}", source.display())),
        }
    }
    fn read(&self, o: &Obj, s: Slot) -> Value {
        o.read(PATH);
        // A binding can run before the change of its path arrives here. What it has read is no news to it.
        o.engine().reading(o, s, || self.path(o, false));
        let waits = || o.flag(ALL) || (o.flag(BLOCK) && !o.flag(LOADED));
        if !self.prepared.get() && self.pending.borrow().is_none() {
            self.request(o, None, false, waits())
        }
        if waits() {
            o.engine().reading(o, s, || self.wait(o));
        }
        o.read(s)
    }
    fn write(&self, o: &Obj, bytes: Vec<u8>, of_adapter: bool) -> bool {
        if o.string(PATH).is_empty() {
            if !bytes.is_empty() {
                o.warn("Cannot write file, as no path has been specified.")
            }
            return false;
        }
        let is_same = match self.pending.borrow().as_ref() {
            Some(last) => last.written.as_deref() == Some(&bytes),
            None => {
                self.prepared.get()
                    && !self.failed.get()
                    && o.flag(LOADED)
                    && &**self.bytes.borrow() == bytes.as_slice()
            }
        };
        if is_same {
            return false;
        }
        self.request(o, Some(bytes), of_adapter, false);
        true
    }
    fn start(&self, o: &Obj) {
        self.request(o, None, false, false);
    }
    /// `waits`: whether the caller goes on to wait for the result.
    fn request(&self, o: &Obj, write: Option<Vec<u8>>, of_adapter: bool, waits: bool) {
        if o.string(PATH).is_empty() {
            return;
        }
        let id = self.revision.get() + 1;
        self.revision.set(id);
        let (tx, result) = mpsc::channel();
        let written = write.map(Arc::new);
        let saving = written.is_some();
        self.pending.replace(Some(Pending { written: written.clone(), of_adapter, result }));
        let job = Job { path: path(o), write: written.map(Save::new), atomic: o.flag(ATOMIC), id, done: tx };
        let block = saving && o.flag(BLOCK_WRITES);
        self.enqueue(o, job, waits || block);
        if block {
            self.wait(o);
        }
    }
    // Keep requests on one FileView in order, even when a write is followed by
    // a blocking read. A queue exists only while a worker is draining it.
    fn enqueue(&self, o: &Obj, job: Job, waits: bool) {
        self.dispatch(o, job, waits, dux_quick::worker::try_submit).close_later();
    }
    fn dispatch(
        &self,
        o: &Obj,
        mut job: Job,
        waits: bool,
        submit: impl FnOnce(Box<dyn FnOnce() + Send>) -> io::Result<()>,
    ) -> Replaced {
        {
            let mut queue = lock(&self.jobs);
            if let Some(tail) = queue.as_mut() {
                tail.push_back(job);
                return Replaced::default();
            }
            if waits {
                // Sooner done here than handed to a thread.
                drop(queue);
                let mut replaced = Replaced::default();
                _ = job.done.send(run(&job, &mut replaced));
                return replaced;
            }
            *queue = Some(VecDeque::new());
        }
        let target = events::target(o);
        let jobs = self.jobs.clone();
        let done = job.done.clone();
        let id = job.id;
        if let Err(error) = submit(Box::new(move || {
            loop {
                let id = job.id;
                let mut replaced = Replaced::default();
                let result = std::panic::catch_unwind(AssertUnwindSafe(|| run(&job, &mut replaced)))
                    .unwrap_or_else(|_| Err(io::Error::other("FileView worker panicked").into()));
                if job.done.send(result).is_ok() {
                    target.post(move |o| {
                        if state(o).revision.get() == id {
                            state(o).wait(o);
                        }
                    });
                }
                // Not before the answer, which the interface may be waiting for.
                drop(replaced);
                let mut queue = lock(&jobs);
                let Some(next) = queue.as_mut().and_then(VecDeque::pop_front) else {
                    *queue = None;
                    return;
                };
                job = next;
            }
        })) {
            // Only the engine enqueues. Until submit returns there is no tail.
            lock(&self.jobs).take();
            _ = done.send(Err(error.into()));
            events::target(o).post(move |o| {
                if state(o).revision.get() == id {
                    state(o).wait(o);
                }
            });
        }
        Replaced::default()
    }

    fn wait(&self, o: &Obj) -> bool {
        let Some(Pending { written, of_adapter, result }) = self.pending.take() else { return false };
        let saving = written.is_some();
        let Some(data) = dux_quick::worker::wait_for(o.engine(), &result) else { return false };
        self.prepared.set(true);
        self.failed.set(data.is_err());
        let (bytes, exists, code) = match data {
            Ok(bytes) => (bytes, true, None),
            Err(Failure { error: e, not_a_file, attempted }) => {
                let code = match e.kind() {
                    _ if not_a_file => 4,
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => 2,
                    io::ErrorKind::PermissionDenied => 3,
                    io::ErrorKind::IsADirectory => 4,
                    _ => 1,
                };
                if o.flag(PRINT) {
                    if saving {
                        o.warn(&format!("Write of {} failed: {e}", path(o).display()))
                    } else {
                        let reason = match code {
                            2 => "File does not exist.",
                            3 => "Permission denied.",
                            4 => "Not a file.",
                            _ => "Unknown failure when opening file.",
                        };
                        o.warn(&format!("Read of {} failed: {reason}", path(o).display()))
                    }
                }
                // What couldn't be written is shown all the same, as in Quickshell.
                let (bytes, existed) = attempted.unwrap_or_default();
                (bytes, existed, Some(code))
            }
        };
        let is_latest = self.show(o, bytes, exists, of_adapter);
        match code {
            Some(code) if saving => o.emit(file::ERROR, &[code.into()]),
            None if saving => o.emit(SAVE, &[]),
            // A handler had another one read, or something written.
            _ if !is_latest => {}
            Some(code) => o.emit(FAIL, &[code.into()]),
            None => o.emit(LOAD, &[]),
        }
        true
    }
    /// Takes over what was read or written. As in Quickshell only what differs is told of and given to the adapter: what
    /// the program changed there since isn't lost to the same file read again. Nor is what it changed since it had the
    /// adapter written, which Quickshell takes back. Gives whether that is still the latest when all were told.
    fn show(&self, o: &Obj, bytes: Vec<u8>, exists: bool, of_adapter: bool) -> bool {
        let turn = self.turn.get() + 1;
        self.turn.set(turn);
        let is_latest = || self.turn.get() == turn;
        let differs = !self.is_known.replace(true) || **self.bytes.borrow() != *bytes;
        let mut news = vec![];
        if o.flag(LOADED) != exists {
            news.push((LOADED, exists.into()))
        }
        if differs {
            news.push((TEXT, String::from_utf8_lossy(&bytes).into_owned().into()));
            self.bytes.replace(bytes.into());
        }
        // Who hears that it is loaded finds the text.
        o.set_together(&news);
        if news.iter().any(|(slot, _)| *slot == LOADED) {
            o.emit(READY, &[])
        }
        if !differs || !is_latest() {
            return is_latest();
        }
        let bytes = self.bytes.borrow().clone();
        o.announce(DATA);
        if is_latest() {
            o.emit(DATA_CHANGED, &[])
        }
        if is_latest()
            && !of_adapter
            && let Some(a) = o.obj(ADAPTER)
        {
            json::load(&a, &bytes)
        }
        if is_latest() {
            o.emit(TEXT_CHANGED, &[])
        }
        is_latest()
    }
}
fn path(o: &Obj) -> PathBuf {
    local(&o.string(PATH)).into()
}
/// The path that a `file:` URL names, as it stands there. Anything else is taken to be a path already.
pub fn local(path: &str) -> &str {
    let Some(path) = path.strip_prefix("file://") else { return path };
    // "file:///C:/dir" leaves "/C:/dir".
    let drive = cfg!(windows) && path.starts_with('/') && path.as_bytes().get(2) == Some(&b':');
    if drive { &path[1..] } else { path }
}
#[test]
fn paths_of_urls() {
    assert_eq!(["/a%20b", "file:///a%20b", "C:/a", ""].map(local), ["/a%20b", "/a%20b", "C:/a", ""]);
    assert_eq!(local("file:///C:/a b"), if cfg!(windows) { "C:/a b" } else { "/C:/a b" });
}

#[test]
fn failed_worker_reports_failure_and_releases_the_next_read() {
    let o = crate::tests::qml(
        r#"import Quickshell.Io
FileView { printErrors: false; property int failure: 0; onLoadFailed: code => failure = code }"#,
    );
    let view = state(&o);
    let (done, result) = mpsc::channel();
    view.pending.replace(Some(Pending { written: None, of_adapter: false, result }));
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    drop(view.dispatch(&o, Job { path: path.clone(), write: None, atomic: false, id: 0, done }, false, |_| {
        Err(io::Error::other("no thread"))
    }));
    view.wait(&o);
    assert_eq!(o.get_named("failure").unwrap().number(), 1.);
    assert!(view.jobs.lock().unwrap().is_none());
    o.set(PATH, path.to_str().unwrap());
    assert!(view.wait(&o));
    assert!(o.flag(LOADED));
}

#[cfg(target_os = "linux")]
#[test]
fn a_save_that_is_waited_for_leaves_the_old_file_open() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let held = || {
        let open = fs::read_dir("/proc/self/fd").unwrap().flatten();
        open.filter_map(|f| fs::read_link(f.path()).ok()).filter(|to| *to == folder.join("saved (deleted)")).count()
    };
    let o = crate::tests::qml("import Quickshell.Io\nFileView { preload: false }");
    let (path, link) = (folder.join("saved"), folder.join("link"));
    fs::write(&path, "old").unwrap();
    std::os::unix::fs::symlink("saved", &link).unwrap();
    let (done, saved) = mpsc::channel();
    let job = Job { path: link, write: Some(Save::new(Arc::new(b"new".into()))), atomic: true, id: 0, done };
    let replaced = state(&o).dispatch(&o, job, true, |_| unreachable!());
    assert!(saved.recv().unwrap().is_ok_and(|text| text == b"new"));
    assert_eq!((fs::read(&path).unwrap(), held()), (b"new".to_vec(), 1));
    replaced.close_later();
    finish_saves();
    assert_eq!(held(), 0);
}
