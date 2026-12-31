//! The best file for each icon name of the theme, its parents, hicolor and the loose directories. Scanned on another
//! thread, so that lookups never touch the disk, and kept in the cache for the next start.
//!
//! Ported from src/core/icontheme.cpp of dux-qt-runtime (LGPL-3.0-only).

mod kept;
mod table;
mod walk;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use crate::Waker;
use crate::env::Env;
use crate::io::{Mailbox, Source, WeakMailbox};
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::qt::path::to_string;
use crate::qt::text::quote;
use crate::service::{EventSender, channel};

use table::{Extension, Table};
use walk::{Root, Walk};

const ICON_THEME: Category = Category::new("quickshell.icontheme", Level::Warning);

const APPLICATION_SCORE: i64 = 3_000_000_000;
const CATEGORY_SCORE: i64 = 1_000_000_000;
const CONTEXT_SCORE: i64 = 100_000_000;
const CHAIN_SCORE: i64 = 1_000_000;
/// Lifts a large PNG over the SVGs of its theme and context, which may use what a renderer doesn't support.
const PREFERRED_PNG_SCORE: i64 = 200_000;
const SVG_SCORE: i64 = 100_000;
const SCALABLE_SCORE: i64 = 50_000;
/// Sizes step by 2 so the plain SVG tie-breaker stays below one size step.
const SIZE_STEP: i64 = 2;
const PLAIN_SVG_SCORE: i64 = 1;
/// Covers the largest icons a shell draws at a scale of 2.
const PREFERRED_RASTER_SIZE: i64 = 384;
/// Larger sizes tie. Keeps every size score below [`SCALABLE_SCORE`].
const LARGEST_RANKED_SIZE: i64 = 16_384;
/// Bounds size times scale.
const LARGEST_SEGMENT_NUMBER: i64 = 65_536;
const RESCAN_DELAY: Duration = Duration::from_secs(2);
/// Application directories can change every few seconds without any icon changing.
const UNCHANGED_RESCAN_DELAY: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// [`IconThemeIndex::theme`] is another one.
    ThemeChanged,
    /// [`IconThemeIndex::theme_revision`] went up.
    ThemeRevisionChanged,
    /// [`IconThemeIndex::revision`] went up, as [`IconThemeIndex::file`] may answer differently.
    RevisionChanged,
}

enum Message {
    /// Index a theme from here on. The number tells its scans from those of an earlier one.
    Theme(String, u64),
    ApplicationsChanged,
    /// A scan has ended, with nothing if it was cancelled.
    Scanned(u64, Option<Table>),
}

/// The icon theme and the index of its files, as of the last [`drain`](Self::drain).
pub struct IconThemeIndex {
    env: Env,
    logger: Logger,
    waker: Waker,
    build: &'static str,
    trim: fn(),
    system_theme: String,
    /// Hides the system's.
    own_theme: String,
    theme_revision: i32,
    /// Somebody set the theme, so there is to be an index once [`watched`](Self::watch).
    set: bool,
    watched: bool,
    worker: Option<Worker>,
    files: Arc<Table>,
    revision: i32,
    events: VecDeque<Event>,
}

struct Worker {
    messages: Mailbox<Message>,
    scans: Receiver<(u64, Arc<Table>)>,
    theme: String,
    /// Counts the changes of the theme. A scan of an older one stops.
    current: Arc<AtomicU64>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.current.fetch_add(1, Ordering::Release);
    }
}

impl IconThemeIndex {
    /// Nothing is scanned before the first [`file`](Self::file), or the first [`set_theme`](Self::set_theme) and
    /// [`watch`](Self::watch). `system_theme` is the theme of the desktop.
    pub fn start(env: &Env, system_theme: &str, logger: &Logger, waker: Waker) -> Self {
        Self {
            env: env.clone(),
            logger: logger.clone(),
            waker,
            build: "",
            trim: || {},
            system_theme: system_theme.into(),
            own_theme: String::new(),
            theme_revision: 0,
            set: false,
            watched: false,
            worker: None,
            files: Arc::default(),
            revision: 0,
            events: VecDeque::new(),
        }
    }

    /// Names the build of the program. It doesn't use what another one kept, as that may prefer other files.
    pub fn of_build(mut self, build: &'static str) -> Self {
        self.build = build;
        self
    }

    /// Runs this on the thread of a scan that walked directories, once it is done. The allocator would keep the memory
    /// that a walk used: 10 MB with Papirus-Dark.
    pub fn trim_with(mut self, trim: fn()) -> Self {
        self.trim = trim;
        self
    }

    pub fn theme(&self) -> &str {
        if self.own_theme.is_empty() { &self.system_theme } else { &self.own_theme }
    }

    /// Counts the changes of the theme's name. Unlike [`revision`](Self::revision) it needs no scan.
    pub fn theme_revision(&self) -> i32 {
        self.theme_revision
    }

    /// Counts the changes of the index.
    pub fn revision(&self) -> i32 {
        self.revision
    }

    /// Uses this theme. An empty name returns to the system's.
    pub fn set_theme(&mut self, theme: &str) {
        let previous = self.theme().to_owned();
        theme.clone_into(&mut self.own_theme);
        self.announce(&previous);
        self.set = true;
        if self.watched || self.worker.is_some() {
            self.index();
        }
    }

    /// Somebody reads [`revision`](Self::revision). Until then nobody can tell that a theme that was set has no index.
    pub fn watch(&mut self) {
        self.watched = true;
        if self.set && self.worker.is_none() {
            self.index();
        }
    }

    /// The best file of an icon. Starts the index on first use, and finds nothing until its scan is done.
    pub fn file(&mut self, icon: &str) -> Option<String> {
        if self.worker.is_none() {
            self.index();
        }
        self.files.path(icon)
    }

    /// Installing an application usually installs its icons, so call this when the desktop entries change.
    pub fn applications_changed(&mut self) {
        // Its events also tell of new icons those who only set the theme.
        let first = self.set && self.worker.is_none();
        if first {
            self.index();
        }
        // The first index is still scanning when the desktop entries first load.
        if (first || self.revision != 0)
            && let Some(worker) = &self.worker
        {
            _ = worker.messages.send(Message::ApplicationsChanged);
        }
    }

    pub fn drain(&mut self) -> impl Iterator<Item = Event> + use<> {
        if let Some(worker) = &self.worker {
            let current = worker.current.load(Ordering::Acquire);
            while let Ok((number, files)) = worker.scans.try_recv() {
                if number != current || (self.revision != 0 && files == self.files) {
                    continue;
                }
                self.files = files;
                self.revision += 1;
                self.events.push_back(Event::RevisionChanged);
            }
        }
        std::mem::take(&mut self.events).into_iter()
    }

    fn announce(&mut self, previous: &str) {
        if self.theme() == previous {
            return;
        }
        let (from, to) = (quote(previous), quote(self.theme()));
        log!(self.logger, ICON_THEME, Debug, "Icon theme changed from {from} to {to}");
        self.theme_revision += 1;
        self.events.extend([Event::ThemeChanged, Event::ThemeRevisionChanged]);
        (self.waker)();
    }

    fn index(&mut self) {
        let theme = self.theme().to_owned();
        if let Some(worker) = &mut self.worker {
            if worker.theme != theme {
                worker.theme.clone_from(&theme);
                let number = worker.current.fetch_add(1, Ordering::AcqRel) + 1;
                _ = worker.messages.send(Message::Theme(theme, number));
            }
            return;
        }

        let (results, scans) = channel(self.waker.clone());
        let current = Arc::new(AtomicU64::new(0));
        let (env, logger, latest) = (self.env.clone(), self.logger.clone(), current.clone());
        let (build, trim) = (self.build, self.trim);
        let started = self.env.io().mailbox(move |messages, own| Scans {
            env,
            logger,
            build,
            trim,
            latest,
            messages,
            own,
            results,
            theme: String::new(),
            number: 0,
            last: None,
            unchanged_until: Instant::now(),
            due: None,
            scanning: false,
        });
        match started {
            Ok(messages) => {
                messages.send(Message::Theme(theme.clone(), 0));
                self.worker = Some(Worker { messages, scans, theme, current });
            }
            Err(error) => log!(self.logger, ICON_THEME, Warning, "The icon theme is not indexed: {error}"),
        }
    }
}

/// Decides when to scan, which happens on a thread that ends with it.
struct Scans {
    env: Env,
    logger: Logger,
    build: &'static str,
    trim: fn(),
    latest: Arc<AtomicU64>,
    messages: Receiver<Message>,
    own: WeakMailbox<Message>,
    results: EventSender<(u64, Arc<Table>)>,
    theme: String,
    number: u64,
    last: Option<Arc<Table>>,
    unchanged_until: Instant,
    due: Option<Instant>,
    scanning: bool,
}

impl Source for Scans {
    fn due(&self) -> Option<Instant> {
        self.due.filter(|_| !self.scanning)
    }

    fn run(&mut self, _ready: bool) -> bool {
        loop {
            match self.messages.try_recv() {
                Ok(Message::Theme(name, number)) => {
                    (self.theme, self.number, self.last) = (name, number, None);
                    self.unchanged_until = Instant::now();
                    self.due = Some(self.unchanged_until);
                }
                Ok(Message::ApplicationsChanged) => {
                    self.due = Some(self.unchanged_until.max(Instant::now() + RESCAN_DELAY));
                }
                Ok(Message::Scanned(number, files)) => {
                    self.scanning = false;
                    if let Some(files) = files.filter(|_| number == self.number) {
                        self.found(files);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
        if !self.scanning && self.due.take_if(|due| *due <= Instant::now()).is_some() {
            self.scan();
        }
        true
    }
}

impl Scans {
    fn scan(&mut self) {
        let theme = self.theme.clone();
        log!(self.logger, ICON_THEME, Debug, "Scanning icon theme {}", quote(&theme));
        let (env, latest, number, own) = (self.env.clone(), self.latest.clone(), self.number, self.own.clone());
        let (logger, build, trim) = (self.logger.clone(), self.build, self.trim);
        let scan = move || {
            let cancelled = || latest.load(Ordering::Acquire) != number;
            let done = |files| _ = own.send(Message::Scanned(number, files));
            let scanned = scan_theme(&env, build, &theme, &cancelled, done);
            if let Err(error) = scanned.saved {
                log!(logger, ICON_THEME, Debug, "The index of {} is not kept: {error}", quote(&theme));
            }
            if scanned.walked {
                trim();
            }
        };
        match std::thread::Builder::new().name("icon-index".into()).spawn(scan) {
            Ok(_) => self.scanning = true,
            Err(error) => log!(self.logger, ICON_THEME, Warning, "The icon theme is not indexed: {error}"),
        }
    }

    fn found(&mut self, files: Table) {
        if self.last.as_deref() == Some(&files) {
            self.unchanged_until = Instant::now() + UNCHANGED_RESCAN_DELAY;
            return;
        }
        log!(self.logger, ICON_THEME, Debug, "Indexed {} icons of {}", files.len(), quote(&self.theme));
        let files = Arc::new(files);
        self.last = Some(files.clone());
        self.results.send((self.number, files));
    }
}

struct ScanDirs {
    /// The theme's own directories, then its parents'.
    search: Vec<String>,
    /// Directories that hold icons outside of any theme.
    loose: Vec<String>,
}

struct Scanned {
    /// Whether any directory was, which takes many small allocations.
    walked: bool,
    /// Whether what was found could be kept.
    saved: std::io::Result<()>,
}

/// Walks those directories that something has changed in since they were last. `done` gets the files before they are
/// kept, as a disk can be slow, and nothing if the scan was cancelled.
fn scan_theme(
    env: &Env,
    build: &str,
    theme: &str,
    cancelled: &dyn Fn() -> bool,
    done: impl FnOnce(Option<Table>),
) -> Scanned {
    let dirs = ScanDirs::new(env, theme);
    let roots: Vec<(&str, bool)> = dirs.roots().collect();
    let (cache, key) = (env.app_cache(), kept::Key { build, roots: &roots });
    let (kept, dependencies) = kept::read(&cache, &key);
    let mut walk = Walk::new(&dirs, cancelled, dependencies);
    let (mut walked, mut news) = (false, false);
    let mut found = Vec::new();
    for (&(root, recursive), kept) in roots.iter().zip(kept) {
        found.push(kept.unwrap_or_else(|| {
            let root = walk.root(root, recursive);
            walked = true;
            news |= root.certain;
            root
        }));
    }
    if cancelled() {
        done(None);
        return Scanned { walked, saved: Ok(()) };
    }
    done(Some(merge(&dirs, &found)));
    let saved = if news { kept::write(&cache, &key, &found, &walk.dependencies) } else { Ok(()) };
    Scanned { walked, saved }
}

/// The best file of all roots for each name, the first one of those that tie.
fn merge(dirs: &ScanDirs, found: &[Root]) -> Table {
    let tables: Vec<_> = dirs.roots().zip(found).map(|((root, _), found)| (root, &found.files)).collect();
    let scores: Vec<Vec<DirectoryScores>> = tables
        .iter()
        .map(|(root, table)| table.parts().0.iter().map(|dir| DirectoryScores::new(dirs, dir, root)).collect())
        .collect();
    let mut all: Vec<(&str, usize, usize)> = Vec::with_capacity(tables.iter().map(|(_, table)| table.len()).sum());
    for (number, (_, table)) in tables.iter().enumerate() {
        all.extend((0..table.len()).map(|at| (table.name(at), number, at)));
    }
    all.sort_by_key(|&(name, ..)| name);
    let score = |&&(name, number, at): &&(&str, usize, usize)| {
        let file = tables[number].1.file(at).1;
        scores[number][file.dir as usize].of(name, file.extension)
    };
    Table::new(all.chunk_by(|a, b| a.0 == b.0).map(|same| {
        let best = same.iter().reduce(|best, next| if score(&next) > score(&best) { next } else { best });
        let &(name, number, at) = best.unwrap();
        let (dir, file) = tables[number].1.file(at);
        (name, (number, file.dir), dir, file.extension)
    }))
}

fn inherited_themes(index: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read(index) else { return Vec::new() };
    let text = String::from_utf8_lossy(&text);
    let Some(parents) = text.lines().find_map(|line| line.strip_prefix("Inherits=")) else { return Vec::new() };
    parents.trim().replace('"', "").split([',', ' ']).filter(|p| !p.is_empty()).map(str::to_owned).collect()
}

impl ScanDirs {
    fn new(env: &Env, theme: &str) -> Self {
        let home = to_string(&env.data_home());
        let mut data = vec![home.clone()];
        data.extend(env.data_dirs());
        data.extend([format!("{home}/flatpak/exports/share"), "/var/lib/flatpak/exports/share".into()]);

        let mut bases = vec![to_string(&env.home().join(".icons"))];
        let mut loose = vec![bases[0].clone(), format!("{home}/icons")];
        for dir in data {
            push_new(&mut bases, format!("{dir}/icons"));
            push_new(&mut loose, format!("{dir}/pixmaps"));
        }
        Self { search: theme_dirs(theme, &bases), loose }
    }

    /// In the order of their scan, and whether the directories in them are part of it.
    fn roots(&self) -> impl Iterator<Item = (&str, bool)> {
        let search = self.search.iter().map(|dir| (&**dir, true));
        search.chain(self.loose.iter().map(|dir| (&**dir, false)))
    }

    /// The position of the scan directory that holds a directory.
    fn chain_index(&self, directory: &str) -> usize {
        let holds = |dir: &&String| directory.strip_prefix(dir.as_str()).is_some_and(|rest| rest.starts_with('/'));
        let mut all = self.search.iter().chain(&self.loose);
        all.position(|dir| holds(&dir)).unwrap_or(self.search.len() + self.loose.len())
    }
}

fn push_new(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

fn theme_dirs(theme: &str, bases: &[String]) -> Vec<String> {
    let mut themes: Vec<String> = Vec::new();
    let mut queue = VecDeque::from([theme.to_owned()]);
    while let Some(name) = queue.pop_front() {
        if matches!(&*name, "" | "." | "..") || name.contains('/') || themes.contains(&name) {
            continue;
        }
        let index = bases.iter().map(|base| PathBuf::from(format!("{base}/{name}/index.theme"))).find(|p| p.is_file());
        queue.extend(index.iter().flat_map(|index| inherited_themes(index)));
        themes.push(name);
    }
    push_new(&mut themes, "hicolor".into());
    let dirs = themes.iter().flat_map(|name| bases.iter().map(move |base| format!("{base}/{name}")));
    dirs.filter(|dir| Path::new(dir).is_dir()).collect()
}

/// The size and scale that a path segment such as `48`, `48x48@2` or `48x48@2x` names.
fn segment_size(segment: &str) -> Option<(i64, i64)> {
    let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
    let number = |text: &str| text.parse::<i64>().ok().filter(|n| *n > 0).map(|n| n.min(LARGEST_SEGMENT_NUMBER));

    let (size, mut rest) = segment.split_at(digits(segment));
    let size = number(size)?;
    if let Some(height) = rest.strip_prefix('x') {
        let end = digits(height);
        rest = (end > 0).then(|| &height[end..])?;
    }
    let mut scale = 1;
    if let Some(factor) = rest.strip_prefix('@') {
        let (value, end) = factor.split_at(digits(factor));
        scale = number(value)?;
        rest = end.strip_prefix('x').unwrap_or(end);
    }
    rest.is_empty().then_some((size, scale))
}

/// Prefers the closest size at or above the preferred one, so icons scale down rather than up.
fn size_score(size: i64) -> i64 {
    if size < PREFERRED_RASTER_SIZE {
        return size * SIZE_STEP;
    }
    (LARGEST_RANKED_SIZE - (size.min(LARGEST_RANKED_SIZE) - PREFERRED_RASTER_SIZE)) * SIZE_STEP
}

#[derive(Clone, Copy)]
struct DirectoryScores {
    /// Rasters count pixels, so a scaled directory counts its size times its scale.
    raster: i64,
    /// A vector's size is the size it was designed for.
    vector: i64,
    preferred_png: bool,
}

impl DirectoryScores {
    /// Of a directory below a root, with a slash at its end. Application icons win over other contexts, then earlier
    /// themes, then preferred PNGs, then scalable and large sizes.
    fn new(dirs: &ScanDirs, directory: &str, root: &str) -> Self {
        let count = dirs.search.len() + dirs.loose.len();
        let chain_score = (count - dirs.chain_index(directory)).min(99) as i64 * CHAIN_SCORE;
        let folder = &directory[root.len()..];
        let contexts = ["/places/", "/devices/", "/mimetypes/", "/status/", "/actions/"];
        let score = chain_score
            + match () {
                () if folder.contains("/apps/") => APPLICATION_SCORE,
                () if folder.contains("/categories/") => CATEGORY_SCORE,
                () if contexts.iter().any(|c| folder.contains(c)) => CONTEXT_SCORE,
                () => 0,
            };
        if folder.contains("/scalable/") {
            let score = score + SCALABLE_SCORE;
            return Self { raster: score, vector: score, preferred_png: false };
        }
        let Some((size, scale)) = folder.split('/').find_map(segment_size) else {
            return Self { raster: score, vector: score, preferred_png: false };
        };
        Self {
            raster: score + size_score(size * scale),
            vector: score + size_score(size),
            preferred_png: size * scale >= PREFERRED_RASTER_SIZE && !folder.contains("/symbolic/"),
        }
    }

    fn of(&self, name: &str, extension: Extension) -> i64 {
        match extension {
            // Wins ties: some callers only read plain SVG.
            Extension::Svg => self.vector + SVG_SCORE + PLAIN_SVG_SCORE,
            Extension::Svgz => self.vector + SVG_SCORE,
            Extension::Png if self.preferred_png && !is_symbolic(name) => self.raster + PREFERRED_PNG_SCORE,
            Extension::Png | Extension::Xpm => self.raster,
        }
    }
}

fn is_symbolic(name: &str) -> bool {
    ["-symbolic", "-symbolic-rtl", "-symbolic-ltr", ".symbolic"].iter().any(|end| name.ends_with(end))
}

#[cfg(all(test, unix))]
mod tests;
