//! The documents of a config: scanned on workers, which also compile what the engine is about to ask for.
//!
//! What it will ask for follows from what it has: a document that isn't known to be free of mistakes is checked, which
//! links everything it names. So the workers go from the root to the types each document names, the nearest first, and
//! leave all others as they were scanned. See `follow`.
//!
//! Which files belong to a config follows src/core/scan.cpp of dux-qt-runtime (LGPL-3.0-only): starting with the
//! root, all documents in the folder of each document and in those it imports.

use std::collections::hash_map::Entry as MapEntry;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::SystemTime;

use dux_engine::link::{folder, resolve_url, without_query};
use dux_engine::{Atom, Error, Source};
use dux_qml::cache::{self, Loaded};
use dux_qml::unit::{Import, ImportKind, Unit};
use dux_services::env::Env;
use xxhash_rust::xxh3::xxh3_64;

use crate::ahead::Ahead;
use crate::hands;
use crate::known::{Item, Kind, Known, Stamp};
use crate::preprocess;

mod follow;
pub(crate) mod package;

use follow::Task;

const JSON: &str = ".json";

/// The url of an absolute path. Only what would end the path early is escaped, as Qt prints them.
pub fn url_of(path: &Path) -> String {
    let path = path.to_string_lossy().replace('%', "%25").replace('#', "%23").replace('?', "%3F");
    let slash = if path.starts_with('/') { "" } else { "/" };
    let backslash = if cfg!(windows) { "/" } else { "%5C" };
    format!("file://{slash}{}", path.replace('\\', backslash))
}

/// A path that is there, without links in it, and as an address of a file can have it.
pub fn real(path: &Path) -> io::Result<PathBuf> {
    let path = path.canonicalize()?;
    // Windows puts this ahead of a path it has resolved.
    let plain = path.to_str().and_then(|p| p.strip_prefix(r"\\?\")).filter(|p| !p.starts_with("UNC"));
    Ok(plain.map(PathBuf::from).unwrap_or(path))
}

pub fn path_of(url: &str) -> Option<PathBuf> {
    let path = without_query(url).strip_prefix("file://")?;
    let bytes = dux_services::qt::path::unescape(path.as_bytes());
    let path = String::from_utf8_lossy(&bytes).into_owned();
    let drive = cfg!(windows) && path.as_bytes().get(2) == Some(&b':') && path.starts_with('/');
    Some(PathBuf::from(if drive { &path[1..] } else { &path }))
}

enum File {
    Waiting,
    /// Watched for reload, with the full unit loaded on demand.
    Trimmed,
    Reading,
    /// It has `//@ if` blocks, for the main thread to evaluate.
    Conditional(String),
    /// The watch scan reached its imports. Its body waits for a request from the engine.
    Scanned(Box<dux_qml::Scan>),
    /// Of what was scanned. Unlike for [`File::Reading`] the entry already tells what the file was like.
    Compiling,
    Ready(Loaded),
}

struct Entry {
    file: File,
    /// Of what was read, to tell a change from a file that was only touched.
    hash: u64,
    /// The file as it was before it was read.
    stamp: Option<Stamp>,
    json: bool,
    /// Only asked for while the config ran, not reached by its imports.
    asked: bool,
    ahead: Turn,
}

/// Where a document is on the way to being compiled ahead.
#[derive(Clone, Copy, Default, PartialEq)]
enum Turn {
    #[default]
    None,
    /// Something names it that the engine has or is about to have.
    Wanted,
    /// What it names is wanted too.
    Followed,
}

impl Entry {
    fn waiting(asked: bool) -> Self {
        Self { file: File::Waiting, hash: 0, stamp: None, json: false, asked, ahead: Turn::None }
    }

    /// Takes what was scanned, for the caller to compile.
    fn compile(&mut self) -> Option<Box<dux_qml::Scan>> {
        if !matches!(self.file, File::Scanned(_)) {
            return None;
        }
        match std::mem::replace(&mut self.file, File::Compiling) {
            File::Scanned(scan) => Some(scan),
            _ => None,
        }
    }
}

/// What is to be remembered for the next start.
#[derive(Default)]
struct Notes {
    /// Documents without mistakes that the last start didn't know of, by the hash of their url.
    checked: Vec<u64>,
    /// How many of them were written down.
    written: usize,
    /// The documents the engine asked for while the config started, in order.
    needed: Vec<PathBuf>,
    /// Startup order for later additions to this snapshot.
    startup: Arc<Vec<PathBuf>>,
    /// Those of the last start, if this one goes by what that found out.
    before: Option<HashSet<PathBuf>>,
    /// The start is over.
    started: bool,
    trimmed: bool,
    warming: bool,
    /// The engine only asks to have things ready.
    preparing: bool,
    /// It asked for a document it didn't have before since [`Documents::is_news`] was last asked.
    news: bool,
    /// Folders the engine listed, before it did.
    listed: HashMap<PathBuf, Option<Stamp>>,
    /// What the documents known from the last start go by, whether this one asks for it or not.
    held: Vec<Item>,
}

struct State {
    entries: HashMap<PathBuf, Entry>,
    inputs: HashMap<PathBuf, (Option<Stamp>, String, bool)>,
    queue: VecDeque<PathBuf>,
    /// Those to compile ahead, the nearest first, and compiled ones whose names are still to be followed.
    wanted: VecDeque<PathBuf>,
    /// The names of the documents in each folder that was listed, in order.
    listed: HashMap<PathBuf, Arc<Vec<String>>>,
    workers: usize,
    /// Units being compiled, which may name others to compile.
    compiling: usize,
    /// What was compiled, and whether the engine had to do it itself.
    #[cfg(test)]
    compiled: Vec<(PathBuf, bool)>,
    /// Those whose documents belong to the config, before they were listed.
    folders: HashMap<PathBuf, Option<Stamp>>,
    /// Files being read, which may name more of them.
    busy: usize,
    /// A file has `//@ if` blocks, which can come out differently each time.
    conditions: bool,
    notes: Notes,
    /// Nobody is left to ask for documents.
    closed: bool,
}

struct Shared {
    replacements: std::collections::BTreeMap<PathBuf, String>,
    custom_types: bool,
    package: Option<Arc<package::Package>>,
    root: PathBuf,
    /// Compiled units are kept here, or nowhere.
    cache: Option<PathBuf>,
    env: Env,
    /// Folders with modules, which come before the runtime's own.
    imports: Vec<PathBuf>,
    root_file: PathBuf,
    opened: SystemTime,
    /// The documents the last start found free of mistakes, if nothing changed since. By the hash of their url.
    trusted: OnceLock<HashSet<u64>>,
    /// Sees each text that is read before it is asked for.
    ahead: Option<Arc<Ahead>>,
    /// How many threads may read and compile at a time.
    threads: usize,
    state: Mutex<State>,
    /// For idle workers: there is something to do, or nothing more will come.
    more: Condvar,
    /// For requests: a document was read or compiled.
    arrived: Condvar,
}

/// Clones share the files.
#[derive(Clone)]
pub struct Documents {
    shared: Arc<Shared>,
    files: Files,
    _owner: Rc<Owner>,
}

/// The files read so far.
#[derive(Clone)]
pub struct Files(Arc<Shared>);

impl Files {
    /// Names before resolving a possible .qml.json fallback. No disk access under the lock.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.0
            .lock()
            .entries
            .iter()
            .filter(|(_, e)| !matches!(e.file, File::Waiting))
            .map(|(path, _)| path.clone())
            .collect()
    }

    /// The caller already watches the parent. One lookup suffices for a regular file
    /// that was old enough at load time for its stamp to identify its contents.
    pub fn inspect(&self, path: &Path, mut watch_link: impl FnMut(&Path)) -> bool {
        let metadata = path.symlink_metadata();
        if let Ok(meta) = &metadata
            && meta.is_file()
        {
            if meta.len() == 0 {
                return false;
            }
            if let Some(stamp) = Stamp::new(meta)
                && stamp.certain(self.0.opened)
                && self.0.lock().entries.get(path).is_some_and(|e| !e.json && e.stamp == Some(stamp))
            {
                return false;
            }
            return self.changed(path);
        }
        let fallback = json_of(path);
        let file = fallback.as_deref().unwrap_or(path);
        if file.is_symlink() {
            watch_link(file);
        }
        file.metadata().is_ok_and(|m| !m.is_file() || m.len() > 0) && self.changed(file)
    }

    /// Where they are, for watching them.
    pub fn all(&self) -> Vec<PathBuf> {
        let state = self.0.lock();
        let read = state.entries.iter().filter(|(_, e)| !matches!(e.file, File::Waiting));
        read.map(|(path, _)| json_of(path).unwrap_or_else(|| path.clone())).collect()
    }

    /// Whether a file reads differently than it did.
    pub fn changed(&self, path: &Path) -> bool {
        if self.0.replacements.contains_key(path) {
            return false;
        }
        let document = match path.to_str().and_then(|p| p.strip_suffix(JSON)) {
            Some(stem) => PathBuf::from(stem),
            None => path.to_owned(),
        };
        // The initial watch can overlap compilation on a worker. Its zero
        // placeholder isn't a hash of the source and would force a reload.
        let before = {
            let state = self.0.lock();
            let Some(entry) = state.entries.get(&document) else { return false };
            if matches!(entry.file, File::Waiting | File::Reading) {
                return false;
            }
            entry.hash
        };
        read(path).map_or(0, |text| xxh3_64(text.as_bytes())) != before
    }

    /// Whether it was read, or tried to.
    pub fn has(&self, path: &Path) -> bool {
        let document = path.to_str().and_then(|p| p.strip_suffix(JSON)).map_or(path, Path::new);
        self.0.lock().entries.get(document).is_some_and(|e| !matches!(e.file, File::Waiting))
    }

    pub fn count(&self) -> usize {
        self.0.lock().entries.values().filter(|e| !matches!(e.file, File::Waiting)).count()
    }

    /// Whether both are of the same documents.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

struct Owner(Arc<Shared>);

impl Drop for Owner {
    fn drop(&mut self) {
        self.0.lock().closed = true;
        self.0.more.notify_all();
    }
}

#[cfg(test)]
thread_local!(static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

fn read(path: &Path) -> io::Result<String> {
    #[cfg(test)]
    READS.set(READS.get() + 1);
    // Like Qt, which replaces what isn't UTF-8.
    let text =
        String::from_utf8(fs::read(path)?).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
    Ok(text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text))
}

/// `Foo.qml` may be written as `Foo.qml.json`.
fn json_of(path: &Path) -> Option<PathBuf> {
    let json = PathBuf::from(format!("{}{JSON}", path.to_str()?));
    (path.extension()? == "qml" && !path.is_file() && json.is_file()).then_some(json)
}

/// The text of a document and whether it is JSON, with what the file was like before.
fn source_of(path: &Path) -> (Option<Stamp>, io::Result<(String, bool)>) {
    let stamp = Stamp::of(path);
    match read(path) {
        Ok(text) => (stamp, Ok((text, false))),
        Err(e) => match json_of(path) {
            Some(json) => (Stamp::of(&json), read(&json).map(|text| (text, true))),
            None => (None, Err(e)),
        },
    }
}

fn imports(unit: &Unit) -> Vec<Import<&str>> {
    unit.head().map(|h| h.imports).unwrap_or_default()
}

impl Shared {
    fn source(&self, path: &Path) -> (Option<Stamp>, io::Result<(String, bool)>) {
        if self.package.is_some()
            && let Some((stamp, text, json)) = self.lock().inputs.remove(path)
        {
            return (stamp, Ok((text, json)));
        }
        match self.replacements.get(path) {
            Some(text) => (Stamp::of(path), Ok((text.clone(), false))),
            None => source_of(path),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn mapped(&self, url: &str, text: &str) -> Option<Unit> {
        if let Some(package) = &self.package {
            return package.load(&self.root, url, text);
        }
        // Cold scans do not probe the user cache. The demand path will check it once.
        if !self.trusted().contains(&xxh3_64(url.as_bytes())) {
            return None;
        }
        cache::lookup(url, text, self.cache.as_ref()?)
    }

    fn compile(&self, url: &str, text: &str) -> Loaded {
        if let Some(unit) = self.package.as_ref().and_then(|p| p.load(&self.root, url, text)) {
            return Ok(Arc::new(unit));
        }
        match &self.cache {
            Some(dir) => cache::load(url, text, dir),
            None => dux_qml::compile(url, text).map(Arc::new),
        }
    }

    /// Reads and compiles until nothing is left that could name more.
    fn work(self: &Arc<Self>) {
        self.trusted();
        let mut state = self.lock();
        loop {
            if state.closed {
                break;
            }
            let Some(task) = state.next() else {
                if state.busy == 0 && state.compiling == 0 {
                    break;
                }
                state = self.more.wait(state).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            self.tell(&state);
            // Only a late request finds fewer threads than there may be.
            if state.can_compile() && state.workers < self.threads {
                state.workers += 1;
                drop(state);
                spawn(self.clone(), 1);
            } else {
                drop(state);
            }
            state = match task {
                Task::Read(path) => self.read(path),
                Task::Compile(path, scan) => {
                    let loaded = scan.load(self.cache.as_deref());
                    let unit = loaded.clone();
                    drop(self.compiled(&path, loaded, false));
                    if let Ok(unit) = unit {
                        self.follow(&path, &unit);
                    }
                    let mut state = self.lock();
                    state.compiling -= 1;
                    state
                }
                Task::Follow(path, unit) => {
                    self.follow(&path, &unit);
                    let mut state = self.lock();
                    state.compiling -= 1;
                    state
                }
            };
        }
        state.workers -= 1;
        self.tell(&state);
    }

    /// Wakes one worker if there is something left to do. Each looks again when it has taken its part, so the next
    /// wakes up in turn, and no more of them than there is work for. When nothing more can come all may go.
    fn tell(&self, state: &State) {
        if !state.queue.is_empty() || state.can_compile() {
            self.more.notify_one();
        } else if state.busy + state.compiling == 0 {
            self.more.notify_all();
            #[cfg(test)]
            self.arrived.notify_all();
        }
    }

    fn read(&self, path: PathBuf) -> MutexGuard<'_, State> {
        let url = url_of(&path);
        let mut found = Vec::new();
        let mut conditions = false;
        let mut entries = None;
        let (stamp, source) = self.source(&path);
        let (hash, json, file) = match source {
            Err(e) => (0, false, File::Ready(cache::unreadable(&url, &e))),
            Ok((text, json)) => {
                entries = self.ahead.as_ref().filter(|ahead| ahead.read(&text));
                let hash = xxh3_64(text.as_bytes());
                conditions = preprocess::has_conditions(&text);
                let file = if json || conditions {
                    File::Conditional(text)
                } else if let Some(unit) = self.mapped(&url, &text) {
                    found = self.reached(&url, &imports(&unit));
                    File::Ready(Ok(Arc::new(unit)))
                } else {
                    let scan = dux_qml::Scan::new(&url, text);
                    found = self.reached(&url, scan.imports());
                    File::Scanned(Box::new(scan))
                };
                (hash, json, file)
            }
        };
        let mut state = self.lock();
        state.conditions |= conditions;
        // The last start needed it, and its unit is gone.
        let needed = matches!(file, File::Scanned(_)) && state.notes.before.as_ref().is_some_and(|b| b.contains(&path));
        let (asked, ahead) = state.entries.get(&path).map_or((false, Turn::None), |e| (e.asked, e.ahead));
        if needed || ahead == Turn::Wanted && matches!(file, File::Scanned(_)) {
            state.wanted.push_front(path.clone());
        }
        let ahead = if needed { Turn::Wanted } else { ahead };
        self.finish(&mut state, path, Entry { file, hash, stamp, json, asked, ahead }, found);
        if let Some(ahead) = entries {
            // Whoever needs this document doesn't wait for that.
            drop(state);
            ahead.begin();
            state = self.lock();
        }
        state
    }

    /// Keeps the unit of a document that was scanned before.
    fn compiled(&self, path: &Path, loaded: Loaded, _asked: bool) -> MutexGuard<'_, State> {
        let mut state = self.lock();
        #[cfg(test)]
        state.compiled.push((path.to_owned(), _asked));
        if let Some(entry) = state.entries.get_mut(path) {
            entry.file = File::Ready(loaded);
        }
        self.arrived.notify_all();
        state
    }

    fn finish(&self, state: &mut State, path: PathBuf, entry: Entry, found: Vec<PathBuf>) {
        let asked = entry.asked;
        state.entries.insert(path, entry);
        state.busy -= 1;
        for path in found {
            state.entries.entry(path.clone()).or_insert_with(|| {
                state.queue.push_back(path);
                Entry::waiting(asked)
            });
        }
        self.arrived.notify_all();
        self.tell(state);
    }

    /// What besides the files decides whether a document is free of mistakes.
    fn environment(&self) -> &str {
        self.env.get("QT_QUICK_CONTROLS_STYLE").unwrap_or_default()
    }

    /// Looks at what the last start found out, once. The documents it needed are read first and in its order, the
    /// others only when they are asked for.
    fn trusted(&self) -> &HashSet<u64> {
        self.trusted.get_or_init(|| {
            // A package certifies its own checks. The local snapshot can still tell the
            // scanner what to watch and which units this installation used at startup.
            let packaged = self.package.as_ref().map(|package| package.trusted(self));
            if packaged.as_ref().is_some_and(HashSet::is_empty) {
                return HashSet::new();
            }
            let read = |dir: &PathBuf| Known::read(&Known::place(dir, &self.root_file), self.environment());
            let Some(known) = self.cache.as_ref().and_then(read) else { return packaged.unwrap_or_default() };
            let mut state = self.lock();
            let state = &mut *state;
            state.notes.held.clone_from(&known.items);
            for Item { kind, json, stamp, hash, path } in known.items {
                match kind {
                    Kind::Folder => _ = state.folders.entry(path).or_insert(stamp),
                    // Its config may never ask for it this time.
                    Kind::Asked => {}
                    Kind::File => {
                        let file = if known.needed.is_empty() { File::Waiting } else { File::Trimmed };
                        if matches!(file, File::Waiting) && !state.entries.contains_key(&path) {
                            state.queue.push_back(path.clone());
                        }
                        state.entries.entry(path).or_insert(Entry {
                            file,
                            hash,
                            stamp,
                            json,
                            asked: false,
                            ahead: Turn::None,
                        });
                    }
                }
            }
            for path in &known.needed {
                if let Some(entry) = state.entries.get_mut(path)
                    && matches!(entry.file, File::Trimmed)
                {
                    entry.file = File::Waiting;
                    state.queue.push_back(path.clone());
                }
            }
            state.notes.before = Some(known.needed.iter().cloned().collect());
            state.notes.startup = Arc::new(known.needed);
            packaged.unwrap_or_else(|| known.checked.into_iter().collect())
        })
    }

    /// The files a document makes part of the config.
    fn reached<N: AsRef<str>>(&self, url: &str, imports: &[Import<N>]) -> Vec<PathBuf> {
        let mut folders: Vec<_> = path_of(folder(url)).into_iter().collect();
        let mut files = Vec::new();
        for import in imports {
            match &import.kind {
                ImportKind::Module(uri) => folders.extend(self.module_path(uri.as_ref())),
                ImportKind::Directory(path) => folders.extend(path_of(&self.canonical(url, path.as_ref()))),
                ImportKind::Script(path) => files.extend(path_of(&self.canonical(url, path.as_ref()))),
            }
        }
        let folders: Vec<PathBuf> = {
            let mut state = self.lock();
            let folders = folders.iter().map(|f| f.components().collect());
            folders
                .filter(|f: &PathBuf| match state.folders.entry(f.clone()) {
                    MapEntry::Occupied(_) => false,
                    // Marked before it is listed, by the one thread that will.
                    MapEntry::Vacant(at) => {
                        at.insert(Stamp::of(f));
                        true
                    }
                })
                .collect()
        };
        for folder in folders {
            files.extend(self.documents(&folder).iter().map(|name| folder.join(name)));
        }
        files
    }

    fn module_path(&self, uri: &str) -> Option<PathBuf> {
        let relative: PathBuf = uri.split('.').collect();
        let imported = self.imports.iter().map(|dir| dir.join(&relative)).find(|dir| dir.join("qmldir").is_file());
        if imported.is_some() {
            return imported;
        }
        let rest = uri.strip_prefix("qs")?;
        let mut dir = self.root.clone();
        if !rest.is_empty() {
            rest.strip_prefix('.')?.split('.').for_each(|part| dir.push(part));
        }
        Some(dir)
    }

    fn building(&self) -> bool {
        self.package.as_ref().is_some_and(|p| p.building())
    }

    fn module(&self, uri: &str) -> Option<String> {
        let dir = self.module_path(uri.as_ref())?;
        dir.is_dir().then(|| url_of(&dir) + "/")
    }

    /// Resolves an import, which may start at the config's root.
    fn canonical(&self, base: &str, path: &str) -> String {
        let inside = path.strip_prefix("root:").or_else(|| path.strip_prefix("qs:@/qs"));
        match inside {
            Some(path) => format!("{}/{}", url_of(&self.root), path.trim_start_matches('/')),
            None => resolve_url(base, path),
        }
    }
}

/// The names in a folder, with documents written as JSON under the name they stand for.
fn names(dir: &Path) -> Vec<String> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten();
    let mut all: Vec<String> = all
        .filter_map(|f| f.file_name().into_string().ok())
        .map(|n| match n.strip_suffix(JSON) {
            Some(stem) if stem.ends_with(".qml") => stem.to_owned(),
            _ => n,
        })
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// The folders with what a worker has in the place of a module's types that need the user's session. Those of its
/// inner modules, whose names start with `_`, are for the module itself.
fn stand_ins(root: &Path, uri: &str) -> Vec<String> {
    let module = root.join(uri.split('.').collect::<PathBuf>());
    let inner = names(&module).into_iter().filter(|name| name.starts_with('_')).map(|name| module.join(name));
    let mut folders: Vec<_> = inner.collect();
    folders.push(module);
    let types = folders.iter().map(|folder| folder.join("types")).filter(|types| types.join("qmldir").is_file());
    types.map(|types| url_of(&types) + "/").collect()
}

/// How many read a config at once.
pub fn threads() -> usize {
    // Many of them may start at once, and each counts for the memory.
    if crate::sandboxed::is_worker() {
        return 1;
    }
    thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(1)).clamp(1, 6)
}

/// Starts threads that read and compile. They count from here on, but nobody waits for the lock while one is made:
/// that can take as long as another thread loads a library.
fn start(shared: &Arc<Shared>, mut state: MutexGuard<'_, State>, threads: usize) {
    state.workers += threads;
    drop(state);
    spawn(shared.clone(), threads);
}

/// Each thread starts the next, as this can take a while and the main thread has enough to do.
fn spawn(shared: Arc<Shared>, threads: usize) {
    let all = shared.clone();
    let work = move || {
        if threads > 1 {
            spawn(shared.clone(), threads - 1);
        }
        shared.work();
    };
    // Without threads, `unit` does it all.
    let made = match &all.ahead {
        Some(ahead) => ahead.hands.run(work),
        None => hands::make(work),
    };
    if made.is_err() {
        all.lock().workers -= threads;
    }
}

impl Documents {
    /// Starts reading the config `root_file` belongs to.
    #[cfg(test)]
    pub fn open(root_file: &Path, cache: Option<PathBuf>, env: Env, ahead: Option<Arc<Ahead>>) -> Self {
        Self::open_with(root_file, cache, env, ahead, Vec::new(), &crate::App::new())
    }

    pub fn open_with(
        root_file: &Path,
        cache: Option<PathBuf>,
        env: Env,
        ahead: Option<Arc<Ahead>>,
        imports: Vec<PathBuf>,
        app: &crate::App,
    ) -> Self {
        let threads = threads();
        let mut root = Entry::waiting(false);
        root.ahead = Turn::Wanted;
        let shared = Arc::new(Shared {
            replacements: app.sources.clone(),
            custom_types: app.custom_types(),
            package: app.package.clone(),
            root: root_file.parent().unwrap_or(Path::new("/")).to_owned(),
            cache,
            env,
            root_file: root_file.to_owned(),
            opened: SystemTime::now(),
            trusted: OnceLock::new(),
            ahead,
            imports,
            threads,
            state: Mutex::new(State {
                inputs: HashMap::new(),
                entries: HashMap::from([(root_file.to_owned(), root)]),
                queue: VecDeque::from([root_file.to_owned()]),
                wanted: VecDeque::new(),
                listed: HashMap::new(),
                workers: 0,
                compiling: 0,
                #[cfg(test)]
                compiled: Vec::new(),
                folders: HashMap::new(),
                busy: 0,
                conditions: false,
                notes: Notes::default(),
                closed: false,
            }),
            more: Condvar::new(),
            arrived: Condvar::new(),
        });
        if !shared.building() {
            start(&shared, shared.lock(), threads);
        }
        Self { _owner: Rc::new(Owner(shared.clone())), files: Files(shared.clone()), shared }
    }

    /// As messages show a url: `@Common/Theme.qml` for what is in the config.
    pub fn shown<'a>(&self, url: &'a str) -> std::borrow::Cow<'a, str> {
        // Asked for once more it is still the same file.
        let url = without_query(url);
        match url.strip_prefix(&url_of(&self.shared.root)).and_then(|rest| rest.strip_prefix('/')) {
            Some(rest) => format!("@{rest}").into(),
            None => url.into(),
        }
    }

    /// What was read, for any thread.
    pub fn files(&self) -> &Files {
        &self.files
    }

    /// Lets go of units that nothing asked for. One that is asked for later is read again.
    pub fn trim(&self) {
        let Some(work) = self.trim_for_cache() else { return };
        _ = thread::Builder::new().name("qml-ahead".into()).stack_size(16 << 20).spawn(work);
    }

    fn trim_for_cache(&self) -> Option<impl FnOnce() + Send + use<>> {
        let mut state = self.shared.lock();
        state.inputs.clear();
        state.listed.clear();
        let first = state.notes.started && !std::mem::replace(&mut state.notes.trimmed, true);
        let warm = first && self.shared.package.is_none() && self.shared.cache.is_some();
        let mut scans = Vec::new();
        let unused = |e: &&mut Entry| {
            matches!(e.file, File::Scanned(_) | File::Conditional(_))
                || matches!(&e.file, File::Ready(Ok(unit)) if Arc::strong_count(unit) == 1)
        };
        for entry in state.entries.values_mut().filter(unused) {
            let file = std::mem::replace(&mut entry.file, File::Trimmed);
            if warm && let File::Scanned(scan) = file {
                scans.push(scan);
            }
        }
        if scans.is_empty() {
            return None;
        }
        drop(state);
        let dir = self.shared.cache.clone()?;
        let mut scans = scans.into_iter();
        let first = scans.find(|scan| cache::missing(scan, &dir))?;
        self.shared.lock().notes.warming = true;
        let shared = Arc::downgrade(&self.shared);
        Some(move || {
            #[cfg(target_os = "linux")]
            let _ = rustix::process::setpriority_process(None, 19);
            for scan in std::iter::once(first).chain(scans) {
                let Some(shared) = shared.upgrade() else { break };
                let state = shared.lock();
                if state.closed || !state.notes.warming {
                    break;
                }
                drop(state);
                if cache::missing(&scan, &dir) {
                    cache::store(*scan, &dir);
                }
            }
            #[cfg(all(target_os = "linux", target_env = "gnu"))]
            crate::heap::trim();
        })
    }

    pub fn stop_compiling(&self) {
        self.shared.lock().notes.warming = false;
    }

    /// Whether the config asked for documents since the last call.
    pub fn is_news(&self) -> bool {
        std::mem::take(&mut self.shared.lock().notes.news)
    }

    /// Runs what asks for documents without a need for them yet.
    pub fn prepare<T>(&self, run: impl FnOnce() -> T) -> T {
        self.shared.lock().notes.preparing = true;
        let made = run();
        self.shared.lock().notes.preparing = false;
        made
    }

    /// Reads these on another thread, before they are asked for.
    pub fn fetch(&self, urls: impl Iterator<Item = String>) {
        let mut guard = self.shared.lock();
        let state = &mut *guard;
        for path in urls.filter_map(|url| path_of(&url)) {
            // What isn't part of the config may never be asked for.
            if let Some(entry) = state.entries.get_mut(&path)
                && matches!(entry.file, File::Trimmed)
            {
                entry.file = File::Waiting;
                state.queue.push_back(path);
            }
        }
        if !state.queue.is_empty() {
            start(&self.shared, guard, 1);
        }
    }

    /// The config is up. What nobody asked for by now can wait until somebody does.
    pub fn started(&self) {
        let mut state = self.shared.lock();
        let state = &mut *state;
        for path in state.wanted.drain(..) {
            if let Some(entry) = state.entries.get_mut(&path) {
                entry.ahead = Turn::None;
            }
        }
    }

    /// Has the next start map less, on a thread of its own. Not on Windows, which doesn't replace the entries that this
    /// process has mapped: each start would try again.
    pub fn deflate(&self) {
        if let Some(dir) = self.shared.cache.clone()
            && !cfg!(windows)
            && cache::has_plain(&dir)
        {
            // Packing uses one unit at a time. Leave the process-wide trim to the quiet
            // point after collection instead of sweeping every arena for each popup.
            _ = hands::make(move || cache::deflate(&dir));
        }
    }

    /// Writes down for the next start what this one found out, if there is anything new. What the engine asked for
    /// up to the first time is what a start needs.
    pub fn remember(&self) {
        let shared = &self.shared;
        let Some(cache) = &shared.cache else { return };
        let packaged = shared.package.is_some() && !shared.trusted().is_empty();
        let mut state = shared.lock();
        let first = !std::mem::replace(&mut state.notes.started, true);
        let (asked, before) = (std::mem::take(&mut state.notes.needed), state.notes.before.take());
        if state.busy > 0 || state.conditions {
            return;
        }
        let mut needed = Vec::new();
        // A start that checks everything asks for everything. The next one tells what is needed.
        // The package already checked its inputs at build time.
        if before.is_some() || packaged {
            let mut seen = HashSet::new();
            needed.extend(asked.iter().filter(|path| seen.insert(*path)).cloned());
        }
        let same =
            before.map_or(!packaged || !first, |b| needed.iter().all(|p| b.contains(p)) && b.len() <= needed.len() * 2);
        if state.notes.checked.len() == state.notes.written && same {
            return;
        }
        state.notes.written = state.notes.checked.len();
        let files = state.entries.iter().filter(|(_, e)| !matches!(e.file, File::Waiting)).map(|(path, e)| {
            let kind = if e.asked { Kind::Asked } else { Kind::File };
            Item { kind, json: e.json, stamp: e.stamp, hash: e.hash, path: path.clone() }
        });
        let listed = state.notes.listed.iter().filter(|(path, _)| !state.folders.contains_key(*path));
        let folders = state.folders.iter().chain(listed).map(|(path, stamp)| Item {
            kind: Kind::Folder,
            json: false,
            stamp: *stamp,
            hash: 0,
            path: path.clone(),
        });
        let mut items: Vec<_> = files.chain(folders).collect();
        // There, but it couldn't be read, or came since.
        if items.iter().any(|i| i.stamp.is_none() && !i.holds()) {
            return;
        }
        // These three tables already index the snapshot above. Only documents still
        // waiting to be read need the old stamp even though they have an entry.
        items.extend(
            state
                .notes
                .held
                .iter()
                .filter(|i| {
                    !state.folders.contains_key(&i.path)
                        && !state.notes.listed.contains_key(&i.path)
                        && state.entries.get(&i.path).is_none_or(|e| matches!(e.file, File::Waiting))
                })
                .cloned(),
        );
        if first {
            state.notes.startup = Arc::new(needed);
        }
        let startup = state.notes.startup.clone();
        let mut checked: Vec<_> = shared.trusted().iter().chain(&state.notes.checked).copied().collect();
        drop(state);
        let (place, shared) = (Known::place(cache, &shared.root_file), shared.clone());
        dux_quick::worker::submit(move || {
            // Serialization order is private to the cache. Compare the stored spelling
            // directly instead of walking every path component on the UI thread.
            items.sort_unstable_by(|a, b| a.path.as_os_str().cmp(b.path.as_os_str()));
            checked.sort_unstable();
            checked.dedup();
            let needed = (*startup).clone();
            // Without it the next start checks everything.
            _ = Known { items, checked, needed }.write(&place, shared.environment(), shared.opened);
        });
    }

    /// Until everything the config reaches was read.
    #[cfg(test)]
    pub fn wait(&self) {
        let mut state = self.shared.lock();
        while state.busy + state.compiling > 0 || !(state.queue.is_empty() && state.wanted.is_empty()) {
            state = self.shared.arrived.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// A url with a query is how a config asks for a file as it is now, whatever was read of it before.
    fn load_anew(&self, url: &str, path: &Path) -> Result<Arc<Unit>, Vec<Error>> {
        let errors = |all: Vec<dux_qml::Diagnostic>| all.into_iter().map(Error::from).collect();
        let (text, json) = match source_of(path).1 {
            Ok(read) => read,
            Err(e) => return cache::unreadable(url, &e).map_err(errors),
        };
        let text = preprocess::prepare(url, &text, json, &self.shared.env)?;
        self.shared.compile(url, &text).map_err(errors)
    }

    fn load(&self, url: &str, path: &Path) -> Result<Arc<Unit>, Vec<Error>> {
        let errors = |all: Vec<dux_qml::Diagnostic>| all.into_iter().map(Error::from).collect();
        let shared = &self.shared;
        shared.trusted();
        let mut asked;
        let mut state = shared.lock();
        loop {
            // Once all that the imports reach is known, the rest was asked for.
            asked = state.notes.before.is_some() || state.busy == 0 && state.queue.is_empty();
            match state.entries.get(path).map(|e| &e.file) {
                Some(File::Ready(loaded)) => return loaded.clone().map_err(errors),
                Some(File::Reading | File::Compiling) => {
                    state = shared.arrived.wait(state).unwrap_or_else(PoisonError::into_inner);
                }
                Some(File::Waiting | File::Trimmed | File::Conditional(_) | File::Scanned(_)) | None => break,
            }
        }
        let idle = state.busy == 0 && state.queue.is_empty();
        if let Some(scan) = state.entries.get_mut(path).and_then(Entry::compile) {
            drop(state);
            let loaded = scan.load(shared.cache.as_deref());
            shared.follow_next(shared.compiled(path, loaded.clone(), true), url, path);
            return loaded.map_err(errors);
        }
        let old = state.entries.insert(path.to_owned(), Entry { file: File::Reading, ..Entry::waiting(asked) });
        asked = old.as_ref().map_or(asked, |e| e.asked);
        state.busy += 1;
        drop(state);

        let mut result = Err(Vec::new());
        let mut conditions = false;
        let (stamp, source) = match old {
            Some(Entry { file: File::Conditional(text), stamp, json, .. }) => (stamp, Ok((text, json))),
            _ => shared.source(path),
        };
        let is_json = matches!(source, Ok((_, true)));
        let (hash, loaded) = match source {
            Err(e) => (0, cache::unreadable(url, &e)),
            Ok((text, json)) => {
                let hash = xxh3_64(text.as_bytes());
                conditions = preprocess::has_conditions(&text);
                match preprocess::prepare(url, &text, json, &shared.env) {
                    Ok(text) => (hash, shared.compile(url, &text)),
                    Err(all) => {
                        result = Err(all);
                        (hash, Err(Vec::new()))
                    }
                }
            }
        };
        if loaded.is_ok() || matches!(&result, Err(e) if e.is_empty()) {
            result = loaded.clone().map_err(errors);
        }
        let found = if let Ok(unit) = &loaded { shared.reached(url, &imports(unit)) } else { Vec::new() };
        // A failure isn't kept: the errors of the preprocessor are not the compiler's.
        let file = if loaded.is_ok() { File::Ready(loaded) } else { File::Trimmed };
        let mut state = shared.lock();
        state.conditions |= conditions;
        #[cfg(test)]
        state.compiled.push((path.to_owned(), true));
        let entry = Entry { file, hash, stamp, json: is_json, asked, ahead: Turn::None };
        shared.finish(&mut state, path.to_owned(), entry, found);
        // A late Loader or a conditional import can discover a directory after all
        // scanners have left. Its other documents still belong to the watch list.
        if idle && !state.queue.is_empty() && !shared.building() {
            start(shared, state, 1);
            state = shared.lock();
        }
        shared.follow_next(state, url, path);
        result
    }
}

impl Source for Documents {
    fn unit(&self, url: &str) -> Result<Arc<Unit>, Vec<Error>> {
        match path_of(&self.shared.canonical("", url)) {
            Some(path) => {
                let mut state = self.shared.lock();
                state.notes.warming = false;
                if !state.notes.preparing {
                    if !state.notes.started {
                        state.notes.needed.push(path.clone());
                    }
                    state.notes.news = true;
                }
                drop(state);
                if url.contains('?') { self.load_anew(url, &path) } else { self.load(url, &path) }
            }
            None => Err(vec![Error::new("Not a file").at(&url.into(), Default::default())]),
        }
    }

    fn list(&self, folder: &str) -> Option<Vec<String>> {
        let dir: PathBuf = path_of(&self.shared.canonical("", folder))?.components().collect();
        let stamp = Stamp::of(&dir);
        self.shared.lock().notes.listed.insert(dir.clone(), stamp);
        if dir.is_dir() {
            return Some(names(&dir));
        }
        // A quoted QML file imports no types. Siblings remain visible through the implicit directory.
        (dir.extension().is_some_and(|s| s == "qml") && dir.is_file()).then(Vec::new)
    }

    fn text(&self, url: &str) -> Option<String> {
        fs::read_to_string(path_of(&self.shared.canonical("", url))?).ok()
    }

    fn trusts(&self, url: &str) -> bool {
        // App registrations can change independently of the runtime build ID.
        !self.shared.custom_types && self.shared.trusted().contains(&xxh3_64(url.as_bytes()))
    }

    fn checked(&self, urls: &[Atom]) {
        self.shared.lock().notes.checked.extend(urls.iter().map(|url| xxh3_64(url.str().as_bytes())));
    }

    fn module(&self, uri: &str) -> Option<String> {
        self.shared.module(uri)
    }

    fn stand_ins(&self, uri: &str) -> Vec<String> {
        // The shell mounts them next to the worker's program.
        if crate::sandboxed::is_worker() && uri.starts_with("Quickshell.") {
            stand_ins(Path::new("/"), uri)
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_uncertain_documents_are_read_again() {
        let dir = config(&[("shell.qml", "import QtQml\nQtObject {}")]);
        let file = dir.join("shell.qml");
        thread::sleep(crate::known::CERTAIN * 2);
        let docs = Documents::open(&file, None, Env::default(), None);
        docs.wait();
        let inspect = || docs.files().inspect(&file, |_| panic!("no link"));
        READS.set(0);
        assert!(!inspect());
        assert_eq!(READS.get(), 0);
        fs::write(&file, "").unwrap();
        assert!(!inspect());
        assert_eq!(READS.get(), 0);
        fs::write(&file, "import QtQml\nQtObject {}").unwrap();
        assert!(!inspect());
        assert_eq!(READS.get(), 1);
        fs::write(&file, "import QtQml\nQtObject { id: fresh }").unwrap();
        assert!(inspect());
        assert_eq!(READS.get(), 2);
    }
    use super::*;

    /// CALENDAR=/path/to/quickshell cargo test --release -p dux-qt-runtime calendar_load -- --ignored --nocapture
    #[test]
    #[ignore = "needs the calendar checkout and its DCommon submodule"]
    fn calendar_load() {
        let root = PathBuf::from(std::env::var_os("CALENDAR").unwrap()).canonicalize().unwrap();
        let cache = std::env::temp_dir().join(format!("calendar-cache-{}", std::process::id()));
        fs::create_dir(&cache).unwrap();
        for pass in ["cold", "cached"] {
            let start = std::time::Instant::now();
            let docs = Documents::open(&root.join("shell.qml"), Some(cache.clone()), Env::current(), None);
            loop {
                docs.wait();
                let state = docs.shared.lock();
                let pending: Vec<_> = state
                    .entries
                    .iter()
                    .filter(|(_, e)| matches!(e.file, File::Conditional(_) | File::Scanned(_)))
                    .map(|(path, _)| path.clone())
                    .collect();
                drop(state);
                if pending.is_empty() {
                    break;
                }
                for path in pending {
                    docs.unit(&url_of(&path)).unwrap();
                }
            }
            let elapsed = start.elapsed();
            let state = docs.shared.lock();
            let failed = state.entries.iter().find(|(_, e)| matches!(e.file, File::Ready(Err(_))));
            if let Some((path, Entry { file: File::Ready(Err(errors)), .. })) = failed {
                panic!("{path:?}: {errors:?}");
            }
            println!("{pass}: {} documents in {elapsed:?}", state.entries.len());
        }
        fs::remove_dir_all(cache).unwrap();
    }

    struct Config(tempfile::TempDir);

    impl std::ops::Deref for Config {
        type Target = Path;

        fn deref(&self) -> &Path {
            self.0.path()
        }
    }

    fn config(files: &[(&str, &str)]) -> Config {
        let dir = Config(tempfile::tempdir().unwrap());
        for (path, text) in files {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        dir
    }

    #[test]
    fn a_module_has_the_stand_ins_of_its_inner_modules() {
        let root = config(&[
            ("Quickshell/Services/Mpris/types/qmldir", ""),
            ("Quickshell/Wayland/_Idle/types/qmldir", ""),
            ("Quickshell/Wayland/Other/types/qmldir", ""),
        ]);
        let of = |uri| stand_ins(&root, uri);
        let at = |folder: &str| vec![format!("file://{}/Quickshell/{folder}/types/", root.display())];
        assert_eq!(of("Quickshell.Services.Mpris"), at("Services/Mpris"));
        assert_eq!(of("Quickshell.Wayland"), at("Wayland/_Idle"));
        assert!(of("Quickshell").is_empty());
    }

    fn remember(docs: &Documents, place: &Path) {
        let before = Stamp::of(place);
        docs.remember();
        for _ in 0..10 {
            // Looking opens the file, and Windows replaces none that is open.
            thread::sleep(std::time::Duration::from_millis(50));
            if Stamp::of(place) != before {
                break;
            }
        }
    }

    #[test]
    fn importing_a_sibling_document_does_not_hide_the_local_type() {
        let dir = config(&[
            ("shell.qml", "import \"./Base.qml\"\nBase {}"),
            ("Base.qml", "import QtQml\nQtObject { property int value: 17 }"),
            ("Other.qml", "import \"./sub/Part.qml\"\nPart {}"),
            ("sub/Part.qml", "import QtQml\nQtObject {}"),
        ]);
        let file = dir.join("shell.qml");
        let docs = Documents::open(&file, None, Env::default(), None);
        docs.wait();
        let engine = dux_engine::Engine::new(docs);
        let root = engine.create(&url_of(&file)).unwrap();
        assert_eq!(root.get_named("value").unwrap().number(), 17.);
        root.destroy();
        let errors = engine.load(&url_of(&dir.join("Other.qml"))).err().unwrap();
        assert!(errors[0].to_string().contains("Part is not a type"));
        engine.shut_down();
    }

    #[test]
    fn urls_and_paths_match() {
        assert_eq!(path_of("file:///a%+1").as_deref(), Some(Path::new("/a%+1")));
        #[cfg(unix)]
        for (path, url) in [(r"/a:b/C.qml", "file:///a:b/C.qml"), (r"/a\b/C.qml", "file:///a%5Cb/C.qml")] {
            assert_eq!(url_of(Path::new(path)), url);
            assert_eq!(path_of(url).as_deref(), Some(Path::new(path)));
        }
        for (path, url) in [("/a b/C.qml", "file:///a b/C.qml"), ("/50%#/x?", "file:///50%25%23/x%3F")] {
            assert_eq!(url_of(Path::new(path)), url);
            assert_eq!(path_of(url).as_deref(), Some(Path::new(path)));
        }
        assert_eq!(path_of("file:///a%20b%2").as_deref(), Some(Path::new("/a b%2")));
        assert_eq!(path_of("https://x/y"), None);
        let here = real(Path::new(".")).unwrap();
        assert_eq!(path_of(&url_of(&here)), Some(here));
        assert_eq!(path_of("file:///a/B.qml?revision=1#x").as_deref(), Some(Path::new("/a/B.qml")));
    }

    #[test]
    fn watching_during_the_first_read_does_not_reload() {
        let dir = config(&[("shell.qml", "import QtQml\nQtObject {}")]);
        let file = dir.join("shell.qml");
        let documents = Documents::open(&file, None, Env::default(), None);
        documents.wait();
        let before = documents
            .shared
            .lock()
            .entries
            .insert(file.clone(), Entry { file: File::Reading, ..Entry::waiting(false) });
        assert!(!documents.files().changed(&file));
        documents.shared.lock().entries.insert(file.clone(), before.unwrap());
        fs::write(&file, "import QtQml\nQtObject { property int n: 1 }").unwrap();
        assert!(documents.files().changed(&file));
    }

    #[test]
    fn deferred_siblings_still_contribute_imports_and_load_on_demand() {
        let large =
            format!("pragma ComponentBehavior: Bound\nimport \"inner\"\nQtObject {{}} //{}", " ".repeat(2 << 20));
        let dir = config(&[
            ("shell.qml", "import QtQml\nQtObject {}"),
            ("Later.qml", &large),
            ("inner/Part.qml", "import QtQml\nQtObject {}"),
        ]);
        let docs = Documents::open(&dir.join("shell.qml"), None, Env::default(), None);
        docs.wait();
        let later = dir.join("Later.qml");
        assert!(matches!(docs.shared.lock().entries[&later].file, File::Scanned(_)));
        assert!(docs.files().all().contains(&dir.join("inner/Part.qml")));
        assert!(!docs.files().changed(&later));
        // Force a change between scanning and demand. The current generation must compile the
        // bytes it scanned, and the watcher still has to see the replacement.
        fs::write(&later, "invalid {").unwrap();
        assert!(docs.files().changed(&later));
        assert_eq!(docs.unit(&url_of(&later)).unwrap().object_count(), 1);
    }

    #[test]
    fn late_load_starts_another_watch_scan() {
        let dir = config(&[
            ("shell.qml", "import QtQml\nQtObject {}"),
            ("popup/Popup.qml", "import QtQml\nQtObject {}"),
            ("popup/Other.qml", "import \"sub\"\nQtObject {}"),
            ("popup/sub/Part.qml", "import QtQml\nQtObject {}"),
        ]);
        let docs = Documents::open(&dir.join("shell.qml"), None, Env::default(), None);
        docs.wait();
        let part = dir.join("popup/sub/Part.qml");
        assert!(!docs.files().has(&part));
        docs.unit(&url_of(&dir.join("popup/Popup.qml"))).unwrap();
        docs.wait();
        let state = docs.shared.lock();
        assert!(state.entries[&part].asked);
        assert!(matches!(state.entries[&part].file, File::Scanned(_)));
        drop(state);
    }

    #[test]
    fn scripts_and_json_stay_in_the_watch_set_without_compiling() {
        let dir = config(&[
            ("shell.qml", "import QtQuick\nItem {}"),
            ("Later.qml", "import \"first.js\" as F\nimport \"next.mjs\" as N\nItem {}"),
            ("first.js", ".import \"lib/last.js\" as L\nfunction f() { return L.n }"),
            ("lib/last.js", "var n = 2"),
            ("next.mjs", "export { a } from './lib/a.mjs';"),
            ("lib/a.mjs", "export const a = 1;"),
            ("Data.qml.json", "{\"value\":3}"),
        ]);
        let cache = dir.join(".units");
        let docs = Documents::open(&dir.join("shell.qml"), Some(cache.clone()), Env::default(), None);
        docs.wait();
        assert!(docs.files().has(&dir.join("lib/last.js")));
        assert!(docs.files().has(&dir.join("lib/a.mjs")));
        assert_eq!(compiled(&docs, &dir), [(false, "shell.qml".into())]);
        assert_eq!(names(&cache).len(), 1);
        let data = dir.join("Data.qml.json");
        fs::write(&data, "invalid").unwrap();
        assert!(docs.files().changed(&data));
        assert!(docs.unit(&url_of(&data.with_extension(""))).unwrap().head().unwrap().singleton);
        assert_eq!(names(&cache).len(), 2);
        // Windows removes no file that is mapped, and a worker may still have one.
        drop(docs);
    }

    fn below(file: &Path, dir: &Path) -> String {
        file.strip_prefix(dir).unwrap().display().to_string().replace('\\', "/")
    }

    /// Which documents were compiled, and whether for a request that had to wait for it. In the order of their names.
    fn compiled(docs: &Documents, dir: &Path) -> Vec<(bool, String)> {
        let state = docs.shared.lock();
        let name = |p: &PathBuf| below(p, dir);
        let mut all: Vec<_> = state.compiled.iter().map(|(p, asked)| (*asked, name(p))).collect();
        all.sort();
        all
    }

    const NAMED: &[(&str, &str)] = &[
        (
            "shell.qml",
            "import QtQml
            import qs.Common
            import \"parts\" as P
            import \"lib/use.js\" as Use
            Base {
                component Inline: QtObject { property Held held }
                property Component never: Component { P.Far {} }
                property var size: Theme.size
                property Outer.Inner inner
                signal told(Told what)
                Component.onCompleted: if (size > 100) print(Rare.n)
            }",
        ),
        ("Base.qml", "import QtQml\nDeep { property list<Listed> all }"),
        ("Deep.qml", "import QtQml\nQtObject {}"),
        ("Held.qml", "import QtQml\nQtObject {}"),
        ("Told.qml", "import QtQml\nQtObject {}"),
        ("Listed.qml", "import QtQml\nQtObject {}"),
        ("Outer.qml", "import QtQml\nQtObject { component Inner: QtObject {} }"),
        // The import wins over the folder of the document.
        ("Theme.qml", "import QtQml\nQtObject {}"),
        ("Common/Theme.qml", "pragma Singleton\nimport QtQml\nQtObject { property int size: 3 }"),
        ("Common/Rare.qml", "pragma Singleton\nimport QtQml\nQtObject { property int n: 3 }"),
        ("Common/Unused.qml", "import QtQml\nHeld {}"),
        ("parts/Far.qml", "import QtQml\nNear {}"),
        ("parts/Near.qml", "import QtQml\nQtObject {}"),
        ("parts/Unused.qml", "import QtQml\nNear {}"),
        ("lib/use.js", ".import \"more.js\" as More\nfunction f() { return More.n }"),
        ("lib/more.js", "var n = 1"),
        ("Unused.qml", "import QtQml\nBase {}"),
    ];

    /// What a first start costs the thread of the windows depends on this: it must find all of it compiled, and the
    /// workers must not have spent time on anything else.
    #[test]
    fn workers_compile_what_the_engine_asks_for_and_nothing_else() {
        let dir = config(NAMED);
        let docs = Documents::open(&dir.join("shell.qml"), None, Env::default(), None);
        docs.wait();
        let ahead = compiled(&docs, &dir);
        let engine = dux_engine::Engine::new(docs.clone());
        let root = engine.create(&url_of(&dir.join("shell.qml"))).unwrap();
        assert_eq!(compiled(&docs, &dir), ahead, "the engine had to compile");
        let mut asked: Vec<_> = {
            let state = docs.shared.lock();
            state.notes.needed.iter().map(|p| (false, below(p, &dir))).collect()
        };
        asked.sort();
        asked.dedup();
        assert_eq!(ahead, asked);
        assert_eq!(ahead.len(), 12);
        root.destroy();
        engine.shut_down();
    }

    #[test]
    fn only_a_missing_reached_unit_needs_idle_work() {
        let text = "import QtQml\nQtObject {}";
        let dir = config(&[("shell.qml", text), ("Unused.qml", text), ("other/A.qml", text)]);
        let root = dir.join("shell.qml");
        let cache = tempfile::tempdir().unwrap();
        let place = cache.path();
        let open = |app: &crate::App, folder| {
            let docs = Documents::open_with(&root, folder, Env::default(), None, Vec::new(), app);
            docs.wait();
            docs.started();
            docs
        };
        let app = crate::App::new();
        let loaded = |name| cache::lookup(&url_of(&dir.join(name)), text, place).is_some();
        let docs = open(&app, Some(place.into()));
        assert!(!loaded("Unused.qml"));
        docs.remember();
        let job = docs.trim_for_cache().unwrap();
        thread::spawn(job).join().unwrap();
        assert!(loaded("Unused.qml"));
        assert!(!loaded("other/A.qml"));
        assert!(matches!(docs.shared.lock().entries[&dir.join("Unused.qml")].file, File::Trimmed));
        assert!(docs.trim_for_cache().is_none());
        let full = open(&app, Some(place.into()));
        full.remember();
        assert!(full.trim_for_cache().is_none());
        let uncached = open(&app, None);
        assert!(uncached.trim_for_cache().is_none());

        let package = tempfile::tempdir().unwrap();
        package::build(&root, package.path(), package::Check::Root).unwrap();
        let mut installed = crate::App::new();
        installed.package = Some(Arc::new(package::Package::open(package.path()).unwrap()));
        fs::write(dir.join("Extra.qml"), text).unwrap();
        let shipped = open(&installed, Some(place.into()));
        shipped.remember();
        assert!(shipped.trim_for_cache().is_none());
        assert!(!loaded("Extra.qml"));
    }

    #[test]
    fn demand_and_shutdown_cancel_idle_work_and_errors_wait_for_demand() {
        let text = "import QtQml\nQtObject {}";
        let dir = config(&[("shell.qml", text), ("Unused.qml", text), ("Bad.qml", "QtObject {")]);
        let cache = tempfile::tempdir().unwrap();
        let open = || {
            let docs = Documents::open(&dir.join("shell.qml"), Some(cache.path().into()), Env::default(), None);
            docs.wait();
            docs.remember();
            let job = docs.trim_for_cache().unwrap();
            (docs, job)
        };
        let (docs, job) = open();
        let bad = url_of(&dir.join("Bad.qml"));
        let error = docs.unit(&bad).unwrap_err();
        thread::spawn(job).join().unwrap();
        let loaded = || cache::lookup(&url_of(&dir.join("Unused.qml")), text, cache.path()).is_some();
        assert!(!loaded());
        let (docs, job) = open();
        docs.stop_compiling();
        thread::spawn(job).join().unwrap();
        assert!(!loaded());
        let (docs, job) = open();
        let files = docs.files().clone();
        drop(docs);
        thread::spawn(job).join().unwrap();
        assert!(!loaded());
        drop(files);
        let (docs, job) = open();
        thread::spawn(job).join().unwrap();
        assert!(loaded());
        assert_eq!(docs.unit(&bad).unwrap_err(), error);
    }

    /// Without waiting for the workers first: whoever comes first, each document is compiled once.
    #[test]
    fn a_race_for_a_document_has_one_winner() {
        let dir = config(NAMED);
        for _ in 0..50 {
            let docs = Documents::open(&dir.join("shell.qml"), None, Env::default(), None);
            let engine = dux_engine::Engine::new(docs.clone());
            engine.create(&url_of(&dir.join("shell.qml"))).unwrap().destroy();
            docs.wait();
            let mut all: Vec<_> = compiled(&docs, &dir).into_iter().map(|(_, name)| name).collect();
            all.sort();
            let count = all.len();
            all.dedup();
            assert_eq!((count, all.len()), (12, 12), "{all:?}");
            engine.shut_down();
        }
    }

    #[test]
    fn a_late_request_has_the_rest_compiled_ahead() {
        let mut files = NAMED.to_vec();
        files[0] = ("shell.qml", "import QtQml\nQtObject {}");
        let dir = config(&files);
        let docs = Documents::open(&dir.join("shell.qml"), None, Env::default(), None);
        docs.wait();
        assert_eq!(compiled(&docs, &dir), [(false, "shell.qml".into())]);
        docs.started();
        // One that was scanned, and one of a folder that nothing imported.
        docs.unit(&url_of(&dir.join("Base.qml"))).unwrap();
        docs.wait();
        docs.unit(&url_of(&dir.join("parts/Far.qml"))).unwrap();
        docs.wait();
        let want = [
            (false, "Deep.qml"),
            (false, "Listed.qml"),
            (false, "parts/Near.qml"),
            (false, "shell.qml"),
            (true, "Base.qml"),
            (true, "parts/Far.qml"),
        ];
        assert_eq!(compiled(&docs, &dir), want.map(|(asked, name)| (asked, name.to_owned())));
    }

    #[test]
    fn a_change_while_it_is_compiled_is_noticed() {
        let dir = config(&[("shell.qml", "import QtQml\nQtObject {}"), ("A.qml", "QtObject {}")]);
        let docs = Documents::open(&dir.join("shell.qml"), None, Env::default(), None);
        docs.wait();
        let file = dir.join("A.qml");
        let scan = docs.shared.lock().entries.get_mut(&file).unwrap().compile().unwrap();
        assert!(!docs.files().changed(&file));
        fs::write(&file, "QtObject { id: a }").unwrap();
        assert!(docs.files().changed(&file));
        drop(docs.shared.compiled(&file, scan.load(None), false));
        assert!(docs.files().changed(&file));
    }

    #[test]
    fn the_next_start_reads_only_what_this_one_needed() {
        let dir = config(&[
            ("shell.qml", "import QtQml\nimport qs.Common\nA {}"),
            ("Common/A.qml", "import QtQml\nQtObject {}"),
            ("Common/Unused.qml", "import QtQml\nQtObject {}"),
            ("Data.qml.json", "{\"a\": 1}"),
            ("plugins/P.qml", "import QtQml\nQtObject {}"),
        ]);
        let cache = tempfile::tempdir().unwrap();
        let url = |name: &str| url_of(&dir.join(name));
        let path = |name: &str| dir.join(name);
        let start = |check: bool| {
            // Files that were written just now aren't trusted.
            thread::sleep(crate::known::CERTAIN * 2);
            let docs = Documents::open(&dir.join("shell.qml"), Some(cache.path().into()), Env::default(), None);
            let trusted = docs.trusts(&url("shell.qml"));
            docs.wait();
            if check {
                let all = ["shell.qml", "Common/A.qml", "plugins/P.qml"].map(|f| {
                    docs.unit(&url(f)).unwrap();
                    Atom::new(&url(f))
                });
                docs.checked(&all);
            } else {
                docs.unit(&url("shell.qml")).unwrap();
            }
            (docs, trusted)
        };
        let end = |docs: Documents| remember(&docs, &Known::place(cache.path(), &dir.join("shell.qml")));

        let (docs, trusted) = start(true);
        assert!(!trusted);
        end(docs);
        // Knows what is free of mistakes, not what it needs, so it reads all.
        let (docs, trusted) = start(false);
        assert!(trusted && docs.trusts(&url("plugins/P.qml")) && !docs.trusts(&url("Common/Unused.qml")));
        assert!(matches!(docs.shared.lock().entries[&path("Common/Unused.qml")].file, File::Scanned(_)));
        let count = docs.files().count();
        end(docs);

        let (docs, trusted) = start(false);
        assert!(trusted);
        {
            let state = docs.shared.lock();
            assert!(matches!(state.entries[&path("shell.qml")].file, File::Ready(_)));
            assert!(matches!(state.entries[&path("Common/Unused.qml")].file, File::Trimmed));
            assert!(!state.entries.contains_key(&path("plugins/P.qml")));
            assert!(state.compiled.is_empty());
        }
        // All of them are watched all the same, and only for real changes.
        assert_eq!(docs.files().count(), count);
        // A popup can extend the snapshot even if the cache was cleared after startup.
        let place = Known::place(cache.path(), &path("shell.qml"));
        let order = Known::read(&place, docs.shared.environment()).unwrap().needed;
        assert!(!order.is_empty());
        docs.remember();
        fs::remove_file(&place).unwrap();
        docs.unit(&url("Common/Unused.qml")).unwrap();
        docs.checked(&[Atom::new(&url("Common/Unused.qml"))]);
        docs.remember();
        for _ in 0..100 {
            if place.exists() {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(Known::read(&place, docs.shared.environment()).unwrap().needed, order);
        assert!(docs.files().all().contains(&path("Data.qml.json")));
        assert!(docs.files().all().iter().all(|f| !docs.files().changed(f)));
        assert!(docs.unit(&url("Common/Unused.qml")).is_ok());
        fs::write(path("Common/A.qml"), "import QtQml\nItem {}").unwrap();
        assert!(docs.files().changed(&path("Common/A.qml")));
        end(docs);
        assert!(!start(false).1);
    }

    #[test]
    fn what_was_asked_for_once_stays_known() {
        let dir = config(&[("shell.qml", "import QtQml\nQtObject {}"), ("p/P.qml", "import QtQml\nQtObject {}")]);
        let cache = tempfile::tempdir().unwrap();
        let place = Known::place(cache.path(), &dir.join("shell.qml"));
        let [shell, asked, gone] = ["shell.qml", "p/P.qml", "Gone.qml"].map(|name| url_of(&dir.join(name)));
        // Whether a start trusts the second document, after which it tells that `checked` were.
        let start = |checked: &[&String]| {
            thread::sleep(crate::known::CERTAIN * 2);
            let docs = Documents::open(&dir.join("shell.qml"), Some(cache.path().into()), Env::default(), None);
            let trusted = docs.trusts(&asked);
            docs.wait();
            // As at every start of this config.
            assert_eq!(docs.unit(&gone).is_ok(), dir.join("Gone.qml").exists());
            for url in checked {
                docs.unit(url).unwrap();
            }
            docs.checked(&checked.iter().map(|url| Atom::new(url)).collect::<Vec<_>>());
            remember(&docs, &place);
            trusted
        };
        assert!(!start(&[&shell, &asked]));
        // Written again by a start that doesn't ask for it.
        assert!(start(&[&shell]));
        fs::write(dir.join("Gone.qml"), "import QtQml\nQtObject {}").unwrap();
        assert!(!start(&[&shell, &asked]));
        assert!(start(&[&shell, &asked]));
        fs::write(dir.join("p/P.qml"), "import QtQml\nQtObject { nope: 1 }").unwrap();
        assert!(!start(&[]));
    }

    #[test]
    fn a_config_is_what_its_root_reaches() {
        let dir = config(&[
            ("shell.qml", "import QtQml\nimport qs.Common\nimport \"lib/u.js\" as U\nQtObject {}"),
            ("Beside.qml", "import QtQml\nimport \"Deep/er\"\nQtObject {}"),
            ("Common/A.qml", "import QtQml\nQtObject {}"),
            ("Common/lower.qml", "import QtQml\nQtObject {}"),
            ("Common/J.qml.json", "{\"a\": 1}"),
            ("Deep/er/B.qml", "QtObject {"),
            ("lib/u.js", "function f() {}"),
            ("Other/C.qml", "import QtQml\nQtObject {}"),
        ]);
        let cache = dir.join(".cache");
        let documents = Documents::open(&dir.join("shell.qml"), Some(cache.clone()), Env::default(), None);
        documents.wait();
        let mut files: Vec<String> = documents.files().all().iter().map(|f| below(f, &dir)).collect();
        files.sort();
        let want = ["Beside.qml", "Common/A.qml", "Common/J.qml.json", "Deep/er/B.qml", "lib/u.js", "shell.qml"];
        assert_eq!(files, want);
        assert_eq!(compiled(&documents, &dir), [(false, "lib/u.js".into()), (false, "shell.qml".into())]);

        let url = |name: &str| url_of(&dir.join(name));
        assert_eq!(documents.module("qs.Common"), Some(url("Common/")));
        assert_eq!(documents.module("qs.Nope"), None);
        assert_eq!(documents.list(&url("Common/")).unwrap(), ["A.qml", "J.qml", "lower.qml"]);
        assert!(documents.unit(&url("Common/A.qml")).is_ok());
        assert!(documents.unit(&url("Common/J.qml")).unwrap().head().unwrap().singleton);
        let error = &documents.unit(&url("Deep/er/B.qml")).unwrap_err()[0];
        assert_eq!(documents.shown(error.url.as_deref().unwrap()), "@Deep/er/B.qml");
        let error = &documents.unit(&url("Gone.qml")).unwrap_err()[0];
        let missing = fs::read(dir.join("Gone.qml")).unwrap_err().to_string();
        assert!(missing.starts_with(&error.message), "{}", error.message);

        assert!(!documents.files().changed(&dir.join("Common/J.qml.json")));
        fs::write(dir.join("Common/J.qml.json"), "{\"a\": 2}").unwrap();
        assert!(documents.files().changed(&dir.join("Common/J.qml.json")));
        documents.trim();
        assert!(documents.files().all().contains(&dir.join("Common/A.qml")));
        assert!(documents.unit(&url("Common/A.qml")).is_ok());
        drop(documents);
    }
}
