//! The best file for each icon name of the theme, its parents, hicolor and the loose directories. Scanned on another
//! thread, so that lookups never touch the disk.
//!
//! Ported from src/core/icontheme.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::{HashMap, VecDeque};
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
/// Directories that link to each other are reachable by a factorial number of paths.
const MAX_WALKS_PER_LINK_TARGET: u32 = 32;
const RESCAN_DELAY: Duration = Duration::from_secs(2);
/// Application directories can change every few seconds without any icon changing.
const UNCHANGED_RESCAN_DELAY: Duration = Duration::from_secs(30);

type Files = HashMap<Box<str>, Box<str>>;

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
    Scanned(u64, Option<Files>),
}

/// The icon theme and the index of its files, as of the last [`drain`](Self::drain).
pub struct IconThemeIndex {
    env: Env,
    logger: Logger,
    waker: Waker,
    system_theme: String,
    /// Hides the system's.
    own_theme: String,
    theme_revision: i32,
    worker: Option<Worker>,
    files: Arc<Files>,
    revision: i32,
    events: VecDeque<Event>,
}

struct Worker {
    messages: Mailbox<Message>,
    scans: Receiver<(u64, Arc<Files>)>,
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
    /// Nothing is scanned before the first [`file`](Self::file) or [`set_theme`](Self::set_theme). `system_theme` is
    /// the theme of the desktop.
    pub fn start(env: &Env, system_theme: &str, logger: &Logger, waker: Waker) -> Self {
        Self {
            env: env.clone(),
            logger: logger.clone(),
            waker,
            system_theme: system_theme.into(),
            own_theme: String::new(),
            theme_revision: 0,
            worker: None,
            files: Arc::default(),
            revision: 0,
            events: VecDeque::new(),
        }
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
        self.index();
    }

    /// The best file of an icon. Starts the index on first use, and finds nothing until its scan is done.
    pub fn file(&mut self, icon: &str) -> Option<&str> {
        if self.worker.is_none() {
            self.index();
        }
        self.files.get(icon).map(AsRef::as_ref)
    }

    /// Installing an application usually installs its icons, so call this when the desktop entries change.
    pub fn applications_changed(&self) {
        // The first index is still scanning when the desktop entries first load.
        if self.revision != 0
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
        let started = self.env.io().mailbox(move |messages, own| Scans {
            env,
            logger,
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
    latest: Arc<AtomicU64>,
    messages: Receiver<Message>,
    own: WeakMailbox<Message>,
    results: EventSender<(u64, Arc<Files>)>,
    theme: String,
    number: u64,
    last: Option<Arc<Files>>,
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
        let scan = move || {
            let files = scan_theme(&env, &theme, &|| latest.load(Ordering::Acquire) != number);
            own.send(Message::Scanned(number, files));
        };
        match std::thread::Builder::new().name("icon-index".into()).spawn(scan) {
            Ok(_) => self.scanning = true,
            Err(error) => log!(self.logger, ICON_THEME, Warning, "The icon theme is not indexed: {error}"),
        }
    }

    fn found(&mut self, files: Files) {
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

/// Nothing if it was cancelled.
fn scan_theme(env: &Env, theme: &str, cancelled: &dyn Fn() -> bool) -> Option<Files> {
    let dirs = ScanDirs::new(env, theme);
    let mut scan =
        Scan { dirs: &dirs, cancelled, found: HashMap::new(), ancestors: Vec::new(), link_walks: HashMap::new() };
    for (roots, recursive) in [(&dirs.search, true), (&dirs.loose, false)] {
        for root in roots {
            scan.link_walks.clear();
            scan.directory(root, root.len(), recursive, false);
        }
    }
    (!cancelled()).then(|| scan.found.into_iter().map(|(name, (_, path))| (name, path)).collect())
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

/// Application icons win over other contexts, then earlier themes, then preferred PNGs, then scalable and large sizes.
/// `folder` is the part of the directory below its root.
fn directory_scores(chain_score: i64, folder: &str) -> DirectoryScores {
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
        return DirectoryScores { raster: score, vector: score, preferred_png: false };
    }
    let Some((size, scale)) = folder.split('/').find_map(segment_size) else {
        return DirectoryScores { raster: score, vector: score, preferred_png: false };
    };
    DirectoryScores {
        raster: score + size_score(size * scale),
        vector: score + size_score(size),
        preferred_png: size * scale >= PREFERRED_RASTER_SIZE && !folder.contains("/symbolic/"),
    }
}

fn is_symbolic(name: &str) -> bool {
    ["-symbolic", "-symbolic-rtl", "-symbolic-ltr", ".symbolic"].iter().any(|end| name.ends_with(end))
}

/// Walks directories much like `find -L` does: links are followed, so a directory is scanned under the paths that
/// reach it, up to a limit, and one that contains itself is skipped.
struct Scan<'a> {
    dirs: &'a ScanDirs,
    cancelled: &'a dyn Fn() -> bool,
    /// The score and path of the best file for each name.
    found: HashMap<Box<str>, (i64, Box<str>)>,
    ancestors: Vec<PathBuf>,
    link_walks: HashMap<PathBuf, u32>,
}

impl Scan<'_> {
    fn directory(&mut self, path: &str, root_end: usize, recursive: bool, linked: bool) {
        if (self.cancelled)() {
            return;
        }
        let Ok(canonical) = Path::new(path).canonicalize() else { return };
        if self.ancestors.contains(&canonical) {
            return;
        }
        if linked {
            let walks = self.link_walks.entry(canonical.clone()).or_default();
            *walks += 1;
            if *walks > MAX_WALKS_PER_LINK_TARGET {
                return;
            }
        }
        self.ancestors.push(canonical);

        let count = self.dirs.search.len() + self.dirs.loose.len();
        let directory = format!("{path}/");
        let chain = (count - self.dirs.chain_index(&directory)).min(99) as i64 * CHAIN_SCORE;
        let scores = directory_scores(chain, &directory[root_end..]);

        let mut entries = Vec::new();
        let mut has_dirs = false;
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            let Ok(kind) = entry.file_type() else { continue };
            let linked = kind.is_symlink();
            let kind = if linked {
                let Ok(meta) = std::fs::metadata(entry.path()) else { continue };
                meta.file_type()
            } else {
                kind
            };
            if kind.is_dir() && recursive {
                has_dirs = true;
                entries.push((name, Some(linked)));
            } else if kind.is_file() {
                entries.push((name, None));
            }
        }
        // Only sibling directories and loose PNG/XPM pairs can tie. Within a
        // theme directory the file extensions always have distinct scores.
        if has_dirs || !recursive {
            entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
        for (name, subdir) in entries {
            if let Some(linked) = subdir {
                self.directory(&format!("{directory}{name}"), root_end, recursive, linked);
            } else {
                self.add_file(&directory, &name, scores, recursive);
            }
        }
        self.ancestors.pop();
    }

    fn add_file(&mut self, directory: &str, file: &str, scores: DirectoryScores, themed: bool) {
        let Some((name, extension)) = file.rsplit_once('.').filter(|(name, _)| !name.is_empty()) else { return };
        if !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-')) {
            return;
        }
        let score = match extension {
            // Wins ties: some callers only read plain SVG.
            "svg" => scores.vector + SVG_SCORE + PLAIN_SVG_SCORE,
            "svgz" => scores.vector + SVG_SCORE,
            "png" if scores.preferred_png && !is_symbolic(name) => scores.raster + PREFERRED_PNG_SCORE,
            "png" => scores.raster,
            "xpm" if !themed => scores.raster,
            _ => return,
        };
        let path = || [directory, file].concat().into_boxed_str();
        match self.found.get_mut(name) {
            Some(best) if score > best.0 => *best = (score, path()),
            Some(_) => {}
            None => {
                self.found.insert(name.into(), (score, path()));
            }
        }
    }
}
