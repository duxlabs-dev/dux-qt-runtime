//! Settings stores declared properties together, including changes arriving through aliases.
//! All objects of an engine that are on the same file share it, as they share a QSettings file in Qt.
use super::*;
use dux_engine::{Error, Native, SigId, Slot, WeakEngine, WeakObj, class};
use dux_services::replace::Replaced;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::rc::Weak;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};
type R = Result<Value, Error>;
class! {
    pub SETTINGS "Settings":dux_engine::builtin::QT_OBJECT,mod core{
        state: |_|Rc::new(Store::default());
        props { CATEGORY "category":Ty::String; LOCATION "location":Ty::Url; }
        methods { "value"=>value; "setValue"=>put; "sync"=>sync; }
    }
}
class! {
    pub LEGACY "Settings":dux_engine::builtin::QT_OBJECT,mod legacy{
        state: |_|Rc::new(Store::default());
        props { CATEGORY "category":Ty::String; FILE "fileName":Ty::String; }
        methods { "value"=>value; "setValue"=>put; "sync"=>sync; }
    }
}

fn file(o: &Obj) -> Option<PathBuf> {
    let cfg = config(o);
    let name = o.string(core::LOCATION);
    if name.is_empty() {
        // The second is Windows'.
        cfg.var("HOME").or_else(|| cfg.var("USERPROFILE"))?;
        return Some(cfg.locations(13).first()?.join(format!("{APPLICATION}.conf")));
    }
    if o.is_class(&SETTINGS)
        && let Some(ctx) = o.ctx()
    {
        return cfg.path(&dux_engine::link::resolve_url(ctx.doc().url(), &name));
    }
    cfg.path(&name)
}
type Ini = BTreeMap<String, BTreeMap<String, String>>;
fn read(file: &Path) -> io::Result<Ini> {
    // A pipe would wait for its writer, and a device may have no end.
    let regular = |meta: fs::Metadata| match meta.is_file() {
        true => fs::read_to_string(file),
        false => Err(io::Error::new(io::ErrorKind::InvalidInput, "Not a regular file")),
    };
    let text = match fs::metadata(file).and_then(regular) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        r => r?,
    };
    let mut ini = Ini::new();
    let mut group = "General".to_owned();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with(';') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            group = if name == "%General" { name.into() } else { respelled(name) }
        } else if let Some((key, v)) = line.split_once('=') {
            ini.entry(group.clone()).or_default().insert(respelled(key.trim()), v.trim().to_owned());
        }
    }
    Ok(ini)
}
/// Tells whether a file is still the one that was read.
#[derive(PartialEq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    inode: (u64, u64),
}
impl Stamp {
    fn of(file: &Path) -> Option<Self> {
        let meta = fs::metadata(file).ok()?;
        Some(Self {
            len: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)]
            inode: {
                use std::os::unix::fs::MetadataExt;
                (meta.dev(), meta.ino())
            },
        })
    }
}
/// A save replaces what has this name in the folder, however the folder is spelled. It may not exist yet.
fn place(file: &Path) -> PathBuf {
    let known = file.ancestors().skip(1).find_map(|folder| Some((folder, fs::canonicalize(folder).ok()?)));
    known.and_then(|(folder, real)| Some(real.join(file.strip_prefix(folder).ok()?))).unwrap_or_else(|| file.into())
}
/// The files that somebody in this process is reading or writing.
static BUSY: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
static FREE: Condvar = Condvar::new();
/// Two engines write the same file during a reload. Without turns one could undo what the other just saved.
struct Turn(PathBuf);
impl Turn {
    fn of(file: &Path) -> Self {
        let file = place(file);
        let busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
        let mut busy = FREE.wait_while(busy, |busy| busy.contains(&file)).unwrap_or_else(PoisonError::into_inner);
        busy.insert(file.clone());
        Self(file)
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        BUSY.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.0);
        FREE.notify_all()
    }
}
fn write(file: &Path, ini: &Ini) -> io::Result<Option<Stamp>> {
    use std::fmt::Write as _;
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?
    }
    let mut text = String::new();
    for (group, values) in ini {
        _ = writeln!(text, "[{group}]");
        for (key, value) in values {
            _ = writeln!(text, "{key}={value}")
        }
    }
    let tmp = file.with_extension(format!("tmp.{}.{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(&tmp)?;
    let result = (|| {
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        // Afterwards it could be the stamp of a file that somebody else put there.
        let stamp = Stamp::of(&tmp);
        dux_services::replace::rename(&tmp, file).map(Replaced::close_later)?;
        Ok(stamp)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
type Saved = io::Result<(Ini, Option<Stamp>)>;
/// What a save adds to a file.
#[derive(Default)]
struct Changes {
    set: Ini,
    /// Of properties that weren't in the file. Whoever wrote them since knows better.
    defaults: Ini,
}
impl Changes {
    fn is_empty(&self) -> bool {
        self.set.is_empty() && self.defaults.is_empty()
    }
    fn add(ini: &mut Ini, group: &str, key: &str, text: &str) {
        ini.entry(group.to_owned()).or_default().insert(key.to_owned(), text.to_owned());
    }
}
/// Adds the values of one that it doesn't have.
fn fill(ini: &mut Ini, from: &Ini) {
    for (group, values) in from {
        let group = ini.entry(group.clone()).or_default();
        for (key, text) in values {
            group.entry(key.clone()).or_insert_with(|| text.clone());
        }
    }
}
/// Adds the changes to what is in the file now, whoever wrote that.
fn save(file: &Path, changes: &Changes) -> Saved {
    let _turn = Turn::of(file);
    let mut ini = read(file)?;
    for (group, values) in &changes.set {
        ini.entry(group.clone()).or_default().extend(values.clone())
    }
    fill(&mut ini, &changes.defaults);
    let stamp = write(file, &ini)?;
    Ok((ini, stamp))
}
fn json(o: &Obj, method: &str, v: Value) -> R {
    let js = o.engine().js();
    let obj = js.global("JSON").unwrap_or_default();
    let Value::Js(r) = &obj else { return Err(Error::new("ReferenceError: JSON is not defined")) };
    o.engine().call(&js.get(r, method), &obj, &[v])
}
fn encode(o: &Obj, v: Value) -> Result<String, Error> {
    Ok(match v {
        Value::Array(_) | Value::Js(_) => match json(o, "stringify", v)? {
            Value::String(text) => format!("@Json({text})"),
            _ => return Err(Error::new("JSON has no text for it")),
        },
        Value::Null | Value::Undefined => "@Invalid()".into(),
        Value::Date(n) => format!("@Date({n})"),
        _ => {
            let mut s = v.text().replace('\\', "\\\\").replace('\n', "\\n").replace('\r', "\\r").replace('"', "\\\"");
            if s.starts_with('@') {
                s.insert(0, '@')
            }
            if s.trim() != s || s.contains([',', ';', '=']) { format!("\"{s}\"") } else { s }
        }
    })
}
fn decode(o: &Obj, v: &str) -> Value {
    if let Some(json_text) = v.strip_prefix("@Json(").and_then(|s| s.strip_suffix(')')) {
        return json(o, "parse", Value::str(json_text)).unwrap_or_else(|e| {
            o.warn(&format!("Cannot read a saved value: {}", e.message));
            Value::Undefined
        });
    }
    if let Some(date) = v.strip_prefix("@Date(").and_then(|s| s.strip_suffix(')')).and_then(|s| s.parse().ok()) {
        return Value::Date(date);
    }
    if v == "@Invalid()" {
        return Value::Undefined;
    }
    let v = v.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(v);
    let v = v.strip_prefix("@@").map_or(v, |_| &v[1..]);
    let mut chars = v.chars();
    let mut result = String::new();
    while let Some(c) = chars.next() {
        result.push(if c == '\\' {
            match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some(c) => c,
                None => '\\',
            }
        } else {
            c
        })
    }
    Value::str(result)
}
/// A changed property is saved once its object had no other change for this long, as in Qt.
const QUIET: Duration = Duration::from_millis(500);
/// A file as all objects of an engine see it. Without a path it is only in memory.
#[derive(Default)]
struct File {
    path: Option<PathBuf>,
    place: Option<PathBuf>,
    /// As it was read or written last.
    known: RefCell<Ini>,
    stamp: RefCell<Option<Stamp>>,
    /// The last try to read it failed, and nothing was saved since.
    unreadable: Cell<bool>,
    /// The last save failed and has been told of. On a full disk every change would tell again.
    failing: Cell<bool>,
    /// Values by group and key, each as long as its text is the current one. Those without a text can't be saved.
    values: RefCell<BTreeMap<(String, String), (Option<String>, Value)>>,
    /// Changed properties, those of the object that changed last at the end. The timer is for the first.
    waiting: RefCell<Vec<Waiting>>,
    timer: Cell<Option<u64>>,
    /// What the next save adds.
    added: RefCell<Changes>,
    /// A save is due at the next turn of the event loop.
    soon: Cell<bool>,
    writing: RefCell<Option<Writing>>,
    /// More was to be saved in the meantime.
    again: Cell<bool>,
}
struct Waiting {
    id: u64,
    owner: WeakObj,
    due: Instant,
    group: String,
    changes: BTreeMap<String, Changed>,
}
struct Changed {
    text: String,
    value: Value,
    is_default: bool,
}
/// A save on a thread of its own. The last object on the file waits for it, or else the end of the engine.
struct Writing {
    owner: WeakObj,
    changes: Arc<Changes>,
    done: Receiver<Saved>,
}
impl File {
    fn text(&self, group: &str, key: &str) -> Option<String> {
        let of = |ini: &Ini| ini.get(group)?.get(key).cloned();
        of(&self.added.borrow().set)
            .or_else(|| of(&self.writing.borrow().as_ref()?.changes.set))
            .or_else(|| of(&self.known.borrow()))
            .or_else(|| of(&self.added.borrow().defaults))
            .or_else(|| of(&self.writing.borrow().as_ref()?.changes.defaults))
    }
    fn value(&self, o: &Obj, group: &str, key: &str) -> Option<Value> {
        let text = self.text(group, key);
        let place = (group.to_owned(), key.to_owned());
        if let Some((of, v)) = self.values.borrow().get(&place)
            && (of.is_none() || *of == text)
        {
            return Some(v.clone());
        }
        let v = decode(o, text.as_ref()?);
        self.keep(place, text, &v);
        Some(v)
    }
    /// Everybody gets an array or object of their own, as in Qt. Only what setValue() got is the same for all.
    fn keep(&self, place: (String, String), text: Option<String>, v: &Value) {
        let mut values = self.values.borrow_mut();
        if matches!(v, Value::Js(_)) {
            values.remove(&place);
        } else {
            values.insert(place, (text, v.clone()));
        }
    }
    /// What has no text leaves the saved value as it is.
    fn encode(&self, o: &Obj, group: &str, key: &str, v: &Value) -> Option<String> {
        encode(o, v.clone())
            .map_err(|e| {
                o.warn(&format!("Cannot save {key}: {}", e.message));
                self.values.borrow_mut().insert((group.to_owned(), escaped(key)), (None, v.clone()));
            })
            .ok()
    }
    /// Qt saves what setValue() got at the next turn of the event loop.
    fn set(self: &Rc<Self>, o: &Obj, group: &str, key: &str, v: Value) {
        let Some(text) = self.encode(o, group, key, &v) else { return };
        let key = escaped(key);
        Changes::add(&mut self.added.borrow_mut().set, group, &key, &text);
        self.values.borrow_mut().insert((group.to_owned(), key), (Some(text), v));
        if !self.soon.replace(true) {
            let (file, engine, owner) = (Rc::downgrade(self), o.engine().downgrade(), o.downgrade());
            o.engine().later(move || {
                if let (Some(file), Some(e)) = (file.upgrade(), engine.upgrade())
                    && file.soon.get()
                {
                    file.store(&e, &owner)
                }
            })
        }
    }
    fn property_changed(self: &Rc<Self>, o: &Obj, group: &str, key: &str, value: Value, is_default: bool) {
        let Some(text) = self.encode(o, group, key, &value) else { return };
        let (e, now) = (o.engine(), Instant::now());
        let mut waiting = self.waiting.borrow_mut();
        let at = waiting.iter().position(|w| w.id == o.id() && w.group == group);
        let mut own = at.map_or_else(
            || Waiting {
                id: o.id(),
                owner: o.downgrade(),
                due: now,
                group: group.to_owned(),
                changes: BTreeMap::new(),
            },
            |at| waiting.remove(at),
        );
        own.due = now + QUIET;
        own.changes.insert(escaped(key), Changed { text, value, is_default });
        waiting.push(own);
        match self.timer.get() {
            None => {
                let file = Rc::downgrade(self);
                self.timer.set(Some(e.after_with_engine(QUIET, move |e| {
                    let Some(file) = file.upgrade() else { return };
                    file.timer.take();
                    let owner = file.waiting.borrow().first().map(|w| w.owner.clone());
                    if let Some(owner) = owner {
                        file.store(e, &owner)
                    }
                })))
            }
            Some(timer) if at == Some(0) => e.postpone(timer, waiting[0].due - now),
            Some(_) => {}
        }
    }
    /// Whether nobody set or saved a value there since.
    fn is_default_now(&self, place: &(String, String), default: &str) -> bool {
        let text = self.text(&place.0, &place.1);
        let has_value = |(of, _): &(Option<String>, Value)| of.is_none() || *of == text;
        text.as_deref() == Some(default) && !self.values.borrow().get(place).is_some_and(has_value)
    }
    /// One save takes what every object on the file has changed.
    fn gather(&self) {
        for w in self.waiting.take() {
            for (key, Changed { text, value, is_default }) in w.changes {
                let place = (w.group.clone(), key);
                let mut added = self.added.borrow_mut();
                let to = if is_default { &mut added.defaults } else { &mut added.set };
                Changes::add(to, &place.0, &place.1, &text);
                drop(added);
                if !is_default || self.is_default_now(&place, &text) {
                    self.keep(place, Some(text), &value)
                }
            }
        }
    }
    /// The same before the timer is due.
    fn gather_early(&self, e: &Engine) {
        if let Some(timer) = self.timer.take() {
            e.cancel(timer)
        }
        self.gather()
    }
    /// Saves without waiting for the disk.
    fn store(&self, e: &Engine, owner: &WeakObj) {
        self.gather_early(e);
        self.soon.set(false);
        let Some(path) = self.path.clone() else { return };
        if self.added.borrow().is_empty() {
            return;
        }
        if self.writing.borrow().is_some() {
            self.again.set(true);
            return;
        }
        let changes = Arc::new(self.added.take());
        let (tx, done) = mpsc::channel();
        let (own, wake) = (changes.clone(), e.waker());
        self.writing.replace(Some(Writing { owner: owner.clone(), changes, done }));
        let work = move || {
            if tx.send(save(&path, &own)).is_ok() {
                wake()
            }
        };
        if std::thread::Builder::new().name("settings".into()).spawn(work).is_err() {
            self.finish(e, owner)
        }
    }
    /// What was added is in the file afterwards, or has been told of.
    fn finish(&self, e: &Engine, owner: &WeakObj) {
        if let Err(why) = self.write_added() {
            self.tell(e, owner, &why)
        }
    }
    fn write_added(&self) -> io::Result<()> {
        self.soon.set(false);
        self.again.set(false);
        if let Some(writing) = self.writing.take() {
            // What fails here is tried again right away.
            _ = self.saved(&writing.changes, writing.done.recv().unwrap_or_else(|e| Err(io::Error::other(e))));
        }
        let Some(path) = &self.path else { return Ok(()) };
        let changes = self.added.take();
        if changes.is_empty() { Ok(()) } else { self.saved(&changes, save(path, &changes)) }
    }
    fn saved(&self, changes: &Changes, result: Saved) -> io::Result<()> {
        match result {
            Ok(new) => {
                self.has(new);
                self.failing.set(false);
                Ok(())
            }
            Err(why) => {
                self.put_back(changes);
                Err(why)
            }
        }
    }
    fn tell(&self, e: &Engine, owner: &WeakObj, why: &io::Error) {
        if self.failing.replace(true) {
            return;
        }
        let path = self.path.as_deref().unwrap_or(Path::new(""));
        let text = format!("Cannot save {}: {why}", dux_engine::path_text(path));
        match owner.upgrade() {
            Some(o) => o.warn(&text),
            None => e.warn(&Error::new(text)),
        }
    }
    fn has(&self, (ini, stamp): (Ini, Option<Stamp>)) {
        self.known.replace(ini);
        self.stamp.replace(stamp);
        self.unreadable.set(false);
    }
    /// What couldn't be saved goes with the next save, except where there is something newer.
    fn put_back(&self, changes: &Changes) {
        let mut added = self.added.borrow_mut();
        fill(&mut added.set, &changes.set);
        fill(&mut added.defaults, &changes.defaults);
    }
    /// Reads the file if it is another one than before. False if that fails: what was known of it stays.
    fn refresh(&self, o: &Obj) -> bool {
        let Some(path) = &self.path else { return true };
        self.take_result(o.engine());
        let same = Stamp::of(path).is_some_and(|now| self.stamp.borrow().as_ref() == Some(&now));
        if same {
            return true;
        }
        // The interface doesn't wait for our own save. Its changes come before what is read here.
        let turn = self.writing.borrow().is_none().then(|| Turn::of(path));
        let stamp = Stamp::of(path);
        let result = read(path);
        drop(turn);
        match result {
            Ok(ini) => self.has((ini, stamp)),
            Err(e) => {
                self.unreadable.set(true);
                self.stamp.take();
                o.warn(&format!("Cannot read {}: {e}", dux_engine::path_text(path)))
            }
        }
        !self.unreadable.get()
    }
    /// Notes how a save ended, if it did.
    fn take_result(&self, e: &Engine) {
        let result = match self.writing.borrow().as_ref().map(|w| w.done.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Err(e)) => Err(io::Error::other(e)),
            Some(Ok(result)) => result,
        };
        let Some(writing) = self.writing.take() else { return };
        if let Err(why) = self.saved(&writing.changes, result) {
            self.tell(e, &writing.owner, &why)
        }
        if self.again.take() {
            self.store(e, &writing.owner)
        }
    }
    /// Without a path nothing can be saved.
    fn is_unsaved(&self) -> bool {
        self.path.is_some()
            && (self.writing.borrow().is_some() || !self.added.borrow().is_empty() || !self.waiting.borrow().is_empty())
    }
}
thread_local! {
    /// Those of all engines. A reload makes the new config before the old one goes.
    static ALL: RefCell<Vec<(WeakEngine, Weak<File>)>> = const { RefCell::new(Vec::new()) };
}
/// The files of an engine that objects are on, or that have something left to save.
struct Files {
    engine: WeakEngine,
    all: RefCell<Vec<Rc<File>>>,
}
impl Files {
    fn of(e: &Engine) -> Rc<Self> {
        e.provided_or(|| {
            e.on_poll(Self::poll);
            Self { engine: e.downgrade(), all: RefCell::default() }
        })
    }
    fn open(&self, path: Option<PathBuf>) -> Rc<File> {
        self.tidy();
        let known = |is: &dyn Fn(&File) -> bool| self.all.borrow().iter().find(|f| is(f)).cloned();
        if let Some(file) = known(&|f| f.path == path) {
            return file;
        }
        let place = path.as_deref().map(place);
        let is_same = |f: &File| f.place == place;
        if let Some(file) = known(&is_same) {
            return file;
        }
        Self::save_elsewhere(&place);
        // Somebody who was told that this failed can have opened it.
        if let Some(file) = known(&is_same) {
            return file;
        }
        let file = Rc::new(File { path, place, ..File::default() });
        ALL.with_borrow_mut(|all| all.push((self.engine.clone(), Rc::downgrade(&file))));
        self.all.borrow_mut().push(file.clone());
        file
    }
    /// Writes what another engine hasn't saved yet, so that it is there to be read.
    fn save_elsewhere(place: &Option<PathBuf>) {
        let all = ALL.with_borrow_mut(|all| {
            all.retain(|(_, file)| file.strong_count() > 0);
            all.clone()
        });
        for (engine, file) in all {
            if let (Some(e), Some(file)) = (engine.upgrade(), file.upgrade())
                && file.place == *place
                && file.is_unsaved()
            {
                let waiting = file.waiting.borrow().first().map(|w| w.owner.clone());
                let owner = waiting.or_else(|| Some(file.writing.borrow().as_ref()?.owner.clone()));
                file.gather_early(&e);
                file.finish(&e, &owner.unwrap_or_default())
            }
        }
    }
    fn tidy(&self) {
        self.all.borrow_mut().retain(|f| Rc::strong_count(f) > 1 || f.is_unsaved())
    }
    fn poll(e: &Engine) {
        let Some(files) = e.provided::<Self>() else { return };
        let mut i = 0;
        loop {
            let Some(file) = files.all.borrow().get(i).cloned() else { return };
            file.take_result(e);
            i += 1
        }
    }
}
/// An object without a parent isn't told that the engine ends, so this is what is sure to happen.
impl Drop for Files {
    fn drop(&mut self) {
        let engine = self.engine.upgrade();
        for file in self.all.take() {
            file.gather();
            match &engine {
                Some(e) => file.finish(e, &WeakObj::default()),
                None => _ = file.write_added(),
            }
        }
    }
}
#[derive(Default)]
struct Store {
    /// The file and the group in it.
    place: RefCell<Option<(Rc<File>, Rc<str>)>>,
    loading: Cell<bool>,
}
fn store(o: &Obj) -> &Store {
    o.state().unwrap()
}
fn value(o: &Obj, a: &[Value]) -> R {
    let (file, group) = store(o).place(o);
    Ok(file.value(o, &group, &escaped(&arg(a, 0).text())).unwrap_or_else(|| arg(a, 1)))
}
const ESCAPES: [(&str, &str); 9] = [
    ("\n", "%0A"),
    ("\r", "%0D"),
    ("\t", "%09"),
    (" ", "%20"),
    ("#", "%23"),
    (";", "%3B"),
    ("=", "%3D"),
    ("[", "%5B"),
    ("]", "%5D"),
];
fn escaped(s: &str) -> String {
    ESCAPES.iter().fold(s.replace('%', "%25"), |s, (c, code)| s.replace(c, code))
}
fn unescaped(s: &str) -> String {
    ESCAPES.iter().fold(s.to_owned(), |s, (c, code)| s.replace(code, c)).replace("%25", "%")
}
/// Older files, and those written by hand, have some of these as they are.
fn respelled(s: &str) -> String {
    escaped(&unescaped(s))
}
fn put(o: &Obj, a: &[Value]) -> R {
    let (file, group) = store(o).place(o);
    file.set(o, &group, &arg(a, 0).text(), arg(a, 1));
    Ok(Value::Undefined)
}
fn sync(o: &Obj, _: &[Value]) -> R {
    let (file, _) = store(o).place(o);
    // As in Qt, a changed property still waits for its time.
    file.finish(o.engine(), &o.downgrade());
    file.refresh(o);
    file.values.borrow_mut().retain(|(group, key), (of, _)| of.is_some() || file.text(group, key).is_none());
    Ok(Value::Undefined)
}
impl Store {
    /// Functions can be called before the object is complete.
    fn place(&self, o: &Obj) -> (Rc<File>, Rc<str>) {
        let place = self.place.borrow().clone();
        place.unwrap_or_else(|| self.open(o).0)
    }
    /// Says as well whether the file could be read.
    fn open(&self, o: &Obj) -> ((Rc<File>, Rc<str>), bool) {
        let group = match &*o.string(core::CATEGORY) {
            "" => "General".to_string(),
            "General" => "%General".to_string(),
            s => escaped(s),
        };
        let place = (Files::of(o.engine()).open(file(o)), Rc::from(group));
        self.place.replace(Some(place.clone()));
        let read = place.0.refresh(o);
        (place, read)
    }
    fn remember(&self, o: &Obj, slot: Slot) {
        if self.loading.get() {
            return;
        }
        let (file, group) = self.place(o);
        file.property_changed(o, &group, o.ty().props[slot].name.str(), o.get(slot), false)
    }
    /// Only the last object on a file waits for the disk. Gives the file for the caller to let go of.
    fn leave(&self, o: &Obj) -> Option<Rc<File>> {
        let (file, _) = self.place.take()?;
        let (e, owner) = (o.engine(), o.downgrade());
        // One is here and one with the files of the engine.
        if Rc::strong_count(&file) <= 2 {
            file.gather_early(e);
            file.finish(e, &owner)
        } else if file.waiting.borrow().iter().any(|w| w.id == o.id()) {
            file.store(e, &owner)
        }
        Some(file)
    }
    fn load(&self, o: &Obj) {
        // Held until the next is open, which is often the same.
        let _before = self.leave(o);
        let ((file, group), read) = self.open(o);
        self.loading.set(true);
        for slot in o.ty().declared() {
            let prop = &o.ty().props[slot];
            let key = prop.name.str();
            if let Some(mut v) = file.value(o, &group, &escaped(key)) {
                if let Value::String(s) = &v
                    && matches!(o.get(slot), Value::Bool(_))
                {
                    v = Value::Bool(!matches!(&**s, "false" | "0" | ""))
                }
                if !prop.has(dux_engine::flag::READONLY)
                    && let Err(e) = o.write(slot, v)
                {
                    o.engine().warn(&e)
                }
            } else if read {
                // Over a file that can't be read now, the default could replace what is in it later.
                file.property_changed(o, &group, key, o.get(slot), true)
            }
        }
        self.loading.set(false);
    }
}
impl Native for Store {
    fn complete(&self, o: &Obj) {
        if o.is_class(&LEGACY) {
            o.warn("The Settings type from Qt.labs.settings is deprecated and will be removed in a future release. Please use the one from QtCore instead.")
        }
        self.load(o);
        for slot in o.ty().declared() {
            o.on(SigId::changed(slot), move |o, _| store(o).remember(o, slot));
        }
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if o.is_complete() && matches!(slot, core::CATEGORY | core::LOCATION) && !self.loading.get() {
            self.load(o)
        }
    }
    fn leaving(&self, o: &Obj) {
        drop(self.leave(o));
        if let Some(files) = o.engine().provided::<Files>() {
            files.tidy()
        }
    }
}
pub fn register(e: &Engine) {
    e.register("QtCore", &["QtQml"], &[("Settings", &SETTINGS)]);
    e.register("Qt.labs.settings", &["QtQml"], &[("Settings", &LEGACY)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{create, temp_dir};
    fn part(o: &Obj, name: &str) -> Obj {
        o.get_named(name).unwrap().as_object().unwrap()
    }
    fn set(o: &Obj, key: &str, v: i32) {
        put(o, &[Value::str(key), v.into()]).unwrap();
    }
    #[test]
    fn category_and_alias_across_engines() {
        let dir = temp_dir("settings");
        let home = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        let cfg = LabsConfig::new([(home, dir.to_string_lossy())], "/");
        let file = cfg.locations(13)[0].join("quickshell.conf");
        let o = create(
            r#"import QtQml
import QtCore
QtObject {
    id: root
    property int value: 3
    property Settings settings: Settings {
        category: "one"
        property alias stored: root.value
    }
    Component.onCompleted: {
        value = 42
        settings.setValue("other","a=b")
        settings.category = "two"
        value = 12
    }
}"#,
            cfg.clone(),
        );
        o.destroy();
        let data = read(&file).unwrap();
        assert_eq!(data["one"]["stored"], "42");
        assert_eq!(data["two"]["stored"], "12");
        let o = create(
            r#"import QtQml
import QtCore
Settings {category:"one"; property int stored:0; property string other:""}"#,
            cfg,
        );
        assert_eq!(o.get_named("stored").unwrap().number(), 42.);
        assert_eq!(&*o.get_named("other").unwrap().text(), "a=b");
        o.destroy();
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn without_a_location_they_are_with_the_users_own() {
        let home = temp_dir("home");
        // Windows sets no HOME.
        let cfg = LabsConfig::new([("USERPROFILE", home.to_string_lossy())], "/");
        let o = create("import QtQml\nimport QtCore\nSettings { property int stored: 5 }", cfg.clone());
        o.destroy();
        let file = cfg.locations(13)[0].join("quickshell.conf");
        assert!(file.starts_with(&home));
        assert_eq!(read(&file).unwrap()["General"]["stored"], "5");
        fs::remove_dir_all(home).unwrap();
    }
    /// Settings in a file of their own, and what is told from here on.
    fn in_file(dir: &Path, qml: &'static str) -> (Obj, Rc<RefCell<Vec<String>>>) {
        let home = [("HOME", dir.to_string_lossy()), ("USERPROFILE", dir.to_string_lossy())];
        let o = create(qml, LabsConfig::new(home, "/"));
        let told = Rc::new(RefCell::new(Vec::new()));
        let to = told.clone();
        o.engine().on_warning(move |e| to.borrow_mut().push(e.to_string()));
        (o, told)
    }
    #[test]
    fn what_json_cannot_hold_leaves_the_saved_value() {
        let dir = temp_dir("json");
        let (root, told) = in_file(
            &dir,
            "import QtQml
import QtCore
QtObject {
    property var round
    property var call: () => 1
    property Settings store: Settings { property var kept: ({ n: 1 }) }
    Component.onCompleted: { store.setValue('kept', store.kept); const a = {}; a.self = a; round = a }
}",
        );
        let o = root.get_named("store").unwrap().as_object().unwrap();
        let file = file(&o).unwrap();
        let (round, call) = (root.get_named("round").unwrap(), root.get_named("call").unwrap());
        for value in [round, call] {
            sync(&o, &[]).unwrap();
            assert!(told.take().is_empty());
            o.set(o.ty().slot(dux_engine::Atom::new("kept")).unwrap(), value.clone());
            put(&o, &[Value::str("kept"), value]).unwrap();
            let told = told.take();
            assert_eq!(told.len(), 2, "{told:?}");
            assert!(
                told.iter().all(|w| w.starts_with("file:///Main.qml:6:30: ") && w.contains("Cannot save kept: ")),
                "{told:?}"
            );
            sync(&o, &[]).unwrap();
            assert_eq!(read(&file).unwrap()["General"]["kept"], r#"@Json({"n":1})"#);
        }
        root.destroy();
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_file_that_cannot_be_read_is_told_of() {
        let dir = temp_dir("unreadable");
        let (o, told) = in_file(&dir, "import QtQml\nimport QtCore\nSettings { property int stored: 5 }");
        let file = file(&o).unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "[General]\nstored=@Json({)\n").unwrap();
        sync(&o, &[]).unwrap();
        assert!(matches!(value(&o, &[Value::str("stored")]).unwrap(), Value::Undefined));
        fs::write(&file, b"\xff").unwrap();
        sync(&o, &[]).unwrap();
        let told = told.take();
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].contains("Cannot read a saved value: SyntaxError"), "{told:?}");
        assert!(told[1].contains(&format!("Cannot read {}: ", dux_engine::path_text(&file))), "{told:?}");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn any_key_is_read_back() {
        let dir = temp_dir("keys");
        let code = r##"import QtQml
import QtCore
Settings {
    category: "my #g[x]"
    property var keys: ["#a", ";a", " a", "a\tb", "[x", "50%", "%20"]
    function write() { keys.forEach(k => setValue(k, "a]")) }
    function read() { return keys.filter(k => value(k) !== "a]").join() }
}"##;
        let (o, told) = in_file(&dir, code);
        o.engine().invoke(&o, "write", &[]).unwrap().unwrap();
        o.destroy();
        let (o, _) = in_file(&dir, code);
        assert_eq!(&*o.engine().invoke(&o, "read", &[]).unwrap().unwrap().text(), "");
        assert!(told.take().is_empty());
        o.destroy();
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn older_files_keep_their_categories_and_keys() {
        let dir = temp_dir("older");
        let (o, _) = in_file(&dir, "import QtQml\nimport QtCore\nSettings { category: \"my group\" }");
        let file = file(&o).unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "[my group]\na key=1\n").unwrap();
        put(&o, &[Value::str("a key"), Value::str("2")]).unwrap();
        o.destroy();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[my%20group]\na%20key=2\n");
        fs::remove_dir_all(dir).unwrap();
    }
    const TWO: &str = "import QtQml
import QtCore
QtObject {
    property Settings a: Settings { property int x: 1 }
    property Settings b: Settings { category: \"b\" }
    property Settings c: Settings {}
    property Component late: Component { Settings { property int w: 1 } }
    function make() { return late.createObject(this) }
}";
    #[test]
    fn a_save_keeps_what_another_program_wrote() {
        let dir = temp_dir("others");
        let (o, _) = in_file(&dir, TWO);
        let (a, b) = (part(&o, "a"), part(&o, "b"));
        let file = file(&a).unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "[General]\nk=0\ntheirs=1\n[else]\nq=2\n").unwrap();
        set(&a, "k", 1);
        assert!(matches!(value(&part(&o, "c"), &[Value::str("k")]).unwrap(), Value::Number(1.)));
        // This one starts a save, and the objects go while it may still be in progress.
        o.engine().poll();
        set(&b, "l", 2);
        o.destroy();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[General]\nk=1\ntheirs=1\nx=1\n[b]\nl=2\n[else]\nq=2\n");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn what_could_not_be_saved_is_tried_again() {
        let dir = temp_dir("failing");
        let (o, told) = in_file(&dir, TWO);
        let (a, b) = (part(&o, "a"), part(&o, "b"));
        let file = file(&a).unwrap();
        fs::create_dir_all(&file).unwrap();
        set(&a, "k", 1);
        let end = Instant::now() + Duration::from_secs(10);
        while told.borrow().is_empty() {
            assert!(Instant::now() < end);
            o.engine().poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        fs::remove_dir(&file).unwrap();
        set(&b, "l", 2);
        o.destroy();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[General]\nk=1\nx=1\n[b]\nl=2\n");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn defaults_do_not_replace_what_could_not_be_read() {
        let dir = temp_dir("defaults");
        let home = [("HOME", dir.to_string_lossy()), ("USERPROFILE", dir.to_string_lossy())];
        let config = LabsConfig::new(home, "/");
        let file = config.locations(13)[0].join("quickshell.conf");
        fs::create_dir_all(&file).unwrap();
        let e = Engine::new(crate::tests::Document(TWO));
        e.provide(Rc::new(config));
        register(&e);
        let o = e.create("file:///Main.qml").unwrap();
        fs::remove_dir(&file).unwrap();
        fs::write(&file, "[General]\nx=42\n").unwrap();
        let a = part(&o, "a");
        set(&a, "y", 2);
        sync(&a, &[]).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[General]\nx=42\ny=2\n");
        // Another program's, while a save is in progress.
        fs::write(&file, "[General]\nw=7\nx=42\n").unwrap();
        set(&a, "y", 3);
        o.engine().poll();
        o.engine().invoke(&o, "make", &[]).unwrap().unwrap();
        o.destroy();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[General]\nw=7\nx=42\ny=3\n");
        fs::remove_dir_all(dir).unwrap();
    }
    /// A reload makes the new config while the old one still has changes to save.
    #[test]
    fn a_reload_keeps_what_was_just_changed() {
        let dir = temp_dir("reload");
        let (old, _) = in_file(&dir, "import QtQml\nimport QtCore\nSettings { property int x: 1 }");
        let file = file(&old).unwrap();
        old.set(old.ty().slot(dux_engine::Atom::new("x")).unwrap(), 42);
        let (new, _) = in_file(
            &dir,
            "import QtQml
import QtCore
QtObject {
    property Settings s: Settings {
        property int x: 1; property int y: 1; property int z: 1
        property bool no: true
        property var o: 0
    }
    property var own: ({})
    function change() { s.setValue('z', 3); s.setValue('no', false); s.setValue('o', own) }
    function values() { return [s.value('z') === 3, s.value('no') === false, s.value('o') === own].join() }
}",
        );
        assert_eq!(part(&new, "s").get_named("x").unwrap().number(), 42.);
        // What the old one still does as it goes isn't undone by a default of the new one.
        set(&old, "y", 2);
        old.destroy();
        // Nor is what a script sets, which stays what it is.
        new.engine().invoke(&new, "change", &[]).unwrap().unwrap();
        new.engine().poll();
        assert_eq!(&*new.engine().invoke(&new, "values", &[]).unwrap().unwrap().text(), "true,true,true");
        new.destroy();
        assert_eq!(fs::read_to_string(&file).unwrap(), "[General]\nno=false\no=@Json({})\nx=42\ny=2\nz=3\n");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn objects_do_not_share_an_array() {
        let dir = temp_dir("arrays");
        let code = "import QtQml
import QtCore
QtObject {
    property Component one: Component { Settings { property var l: ['a'] } }
    function list() {
        one.createObject(this).l.push('b')
        return one.createObject(this).l.join()
    }
}";
        // The first time it is the default, then what is in the file.
        for _ in 0..2 {
            let (o, _) = in_file(&dir, code);
            assert_eq!(&*o.engine().invoke(&o, "list", &[]).unwrap().unwrap().text(), "a");
            o.destroy();
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
