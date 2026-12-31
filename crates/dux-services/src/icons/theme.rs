//! Icon lookup by name and size, after the icon theme specification and the way Qt applies it.

pub(super) mod catalog;
use catalog::Catalog;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use crate::env::Env;

/// The theme every other one falls back to.
const HICOLOR: &str = "hicolor";

/// Where icons are looked for.
#[derive(Clone, Debug, Default)]
pub struct IconPaths {
    /// The directories that hold themes, the most important first.
    pub themes: Vec<PathBuf>,
    /// The directories that hold icons outside of any theme.
    pub loose: Vec<PathBuf>,
}

impl IconPaths {
    pub fn new(env: &Env) -> Self {
        let mut dirs = vec![env.data_home()];
        dirs.extend(env.data_dirs().into_iter().map(PathBuf::from));
        let themes = std::iter::once(env.home().join(".icons")).chain(dirs.iter().map(|d| d.join("icons")));
        Self { themes: themes.filter(|d| d.is_dir()).collect(), loose: crate::launch::pixmap_dirs(env) }
    }
}

/// Finds theme icons. Clones share what they have read, and any thread can use one.
#[derive(Clone)]
pub struct IconLookup(Arc<Shared>);

struct Shared {
    paths: IconPaths,
    theme: String,
    fallback_theme: String,
    /// The index of each theme is read once.
    themes: Mutex<HashMap<String, Arc<Theme>>>,
    loose: OnceLock<Catalog>,
}

#[derive(Default)]
struct Theme {
    candidates: OnceLock<Catalog>,
    valid: bool,
    /// Where the theme has files. One can be spread over several directories.
    roots: Vec<PathBuf>,
    dirs: Vec<ThemeDir>,
    parents: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SizeKind {
    Fixed,
    Scalable,
    Threshold,
    /// Of an icon without a theme.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ThemeDir {
    path: String,
    kind: SizeKind,
    size: i64,
    min: i64,
    max: i64,
    threshold: i64,
    scale: i64,
}

/// The files of one icon, in the order Qt prefers them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeIcon {
    /// The name it was found under, which can be a shorter one: `folder` for `folder-open`.
    pub name: String,
    files: Vec<(PathBuf, ThemeDir)>,
}

impl IconLookup {
    pub fn new(paths: IconPaths, theme: &str, fallback_theme: &str) -> Self {
        let themes = Mutex::default();
        Self(Arc::new(Shared {
            paths,
            theme: theme.into(),
            fallback_theme: fallback_theme.into(),
            themes,
            loose: OnceLock::new(),
        }))
    }

    /// Prepare a directory snapshot on a worker. Until it is available, use
    /// the ordinary lookup. A new theme or application scan replaces the lookup.
    pub fn prepare(&self, cache: &Path) {
        if self.0.theme.is_empty() {
            return;
        }
        let mut pending = vec![self.0.theme.clone(), self.0.fallback_theme.clone(), HICOLOR.to_owned()];
        let mut visited = std::collections::HashSet::new();
        while let Some(name) = pending.pop() {
            if name.is_empty() || !visited.insert(name.clone()) {
                continue;
            }
            let theme = self.theme(&name);
            if !theme.valid {
                continue;
            }
            pending.extend(theme.parents.iter().cloned());
            let dirs: Vec<_> =
                theme.roots.iter().flat_map(|r| theme.dirs.iter().map(move |d| r.join(&d.path))).collect();
            if let Ok(index) = Catalog::prepare(cache, &dirs) {
                let _ = theme.candidates.set(index);
            }
        }
        if let Ok(index) = Catalog::prepare(cache, &self.0.paths.loose) {
            let _ = self.0.loose.set(index);
        }
    }

    /// Looks through the theme, its parents and hicolor, then the same for the name without its last part, and last in
    /// the loose directories.
    pub fn icon(&self, name: &str) -> Option<ThemeIcon> {
        if name.is_empty() || self.0.theme.is_empty() {
            return None;
        }
        let (root_name, root) = self.root();
        let mut short = name;
        loop {
            let files = self.files(&root, short, &mut vec![root_name.to_owned()], false);
            if !files.is_empty() {
                return Some(ThemeIcon { name: short.to_owned(), files });
            }
            match short.rfind('-') {
                Some(dash) => short = &short[..dash],
                None => break,
            }
        }
        self.loose(name)
    }

    /// Whether there is an icon of exactly this name.
    pub fn has_icon(&self, name: &str) -> bool {
        if name.is_empty() || self.0.theme.is_empty() {
            return false;
        }
        let (root_name, root) = self.root();
        let found = |icon| !self.files(&root, icon, &mut vec![root_name.to_owned()], true).is_empty();
        if found(name) {
            return true;
        }
        // Shorter themed names win over an exact loose file. Only look for
        // them if there is a loose file they could hide.
        if self.loose(name).is_none() {
            return false;
        }
        let mut short = name;
        while let Some((prefix, _)) = short.rsplit_once('-') {
            if found(prefix) {
                return false;
            }
            short = prefix;
        }
        true
    }

    /// Whether the theme itself exists.
    pub fn is_valid(&self) -> bool {
        self.root().1.valid
    }

    fn theme(&self, name: &str) -> Arc<Theme> {
        let mut themes = self.0.themes.lock().unwrap_or_else(PoisonError::into_inner);
        let theme = themes.entry(name.to_owned());
        theme.or_insert_with(|| Arc::new(Theme::read(&self.0.paths.themes, name))).clone()
    }

    /// The theme itself, or the fallback theme if it isn't installed. Parents that aren't have no such replacement.
    fn root(&self) -> (&str, Arc<Theme>) {
        let Shared { theme: name, fallback_theme: fallback, .. } = &*self.0;
        let theme = self.theme(name);
        if theme.valid { (name, theme) } else { (fallback, self.theme(fallback)) }
    }

    /// The files in a theme, or else in the first of its parents with any.
    fn files(
        &self,
        theme: &Theme,
        icon: &str,
        visited: &mut Vec<String>,
        first_only: bool,
    ) -> Vec<(PathBuf, ThemeDir)> {
        if !theme.valid {
            return Vec::new();
        }

        let mut rasters = Vec::new();
        let mut vectors = Vec::new();
        let count = theme.dirs.len();
        let mut probe = |i: usize| {
            let root = &theme.roots[i / count];
            let dir = &theme.dirs[i % count];
            let file = |extension: &str| root.join(&dir.path).join(format!("{icon}.{extension}"));
            let png = file("png");
            if png.exists() {
                rasters.push((png, dir.clone()));
                return first_only;
            }
            let svg = file("svg");
            if svg.exists() {
                vectors.push((svg, dir.clone()));
                return first_only;
            }
            false
        };
        if let Some(index) = theme.candidates.get().filter(|_| !icon.contains(['/', '\\'])) {
            index.candidates(icon).any(&mut probe);
        } else {
            (0..theme.roots.len() * count).any(&mut probe);
        }
        rasters.reverse();
        rasters.append(&mut vectors);
        if !rasters.is_empty() {
            return rasters;
        }

        let fallback = Some(&self.0.fallback_theme).filter(|name| !name.is_empty());
        let parents = theme.parents.iter().chain(fallback).filter(|name| *name != HICOLOR);
        for parent in parents.map(String::as_str).chain([HICOLOR]) {
            if visited.iter().any(|v| v == parent) {
                continue;
            }
            visited.push(parent.to_owned());
            let files = self.files(&self.theme(parent), icon, visited, first_only);
            if !files.is_empty() {
                return files;
            }
        }
        Vec::new()
    }

    fn loose(&self, name: &str) -> Option<ThemeIcon> {
        let dir = |path: &Path| ThemeDir { path: path.to_string_lossy().into(), ..ThemeDir::unknown() };
        let probe = |root: &PathBuf| {
            let mut files = ["png", "svg", "xpm"].iter().map(|e| root.join(format!("{name}.{e}")));
            files.find(|f| f.exists()).map(|f| vec![(f, dir(root))])
        };
        let roots = &self.0.paths.loose;
        let files = if let Some(index) = self.0.loose.get().filter(|_| !name.contains(['/', '\\'])) {
            index.candidates(name).find_map(|i| probe(&roots[i]))
        } else {
            roots.iter().find_map(probe)
        }?;
        Some(ThemeIcon { name: name.to_owned(), files })
    }
}

impl ThemeIcon {
    /// The file for a size in logical pixels at a whole scale factor.
    pub fn file(&self, size: u32, scale: u32) -> &Path {
        let (size, scale) = (i64::from(size), i64::from(scale));
        let exact = self.files.iter().find(|(_, dir)| dir.matches(size, scale));
        let closest = || self.files.iter().min_by_key(|(_, dir)| dir.distance(size, scale));
        exact.or_else(closest).map_or(Path::new(""), |(path, _)| path)
    }
}

impl ThemeDir {
    fn unknown() -> Self {
        Self { path: String::new(), kind: SizeKind::Unknown, size: 0, min: 0, max: 0, threshold: 0, scale: 1 }
    }

    fn matches(&self, size: i64, scale: i64) -> bool {
        self.scale == scale
            && match self.kind {
                SizeKind::Fixed => self.size == size,
                SizeKind::Scalable => (self.min..=self.max).contains(&size),
                SizeKind::Threshold => (size - self.size).abs() <= self.threshold,
                SizeKind::Unknown => false,
            }
    }

    /// How many pixels the icons here are off, the least is the best. Unlike the specification Qt rather makes an icon
    /// smaller than larger: those of a fixed size that would have to grow come after all others.
    fn distance(&self, size: i64, scale: i64) -> (bool, i64) {
        let wanted = size * scale;
        let (low, high) = match self.kind {
            SizeKind::Fixed => {
                let spare = self.size * self.scale - wanted;
                return (spare <= 0, spare.abs());
            }
            SizeKind::Scalable => (self.min, self.max),
            SizeKind::Threshold => (self.size - self.threshold, self.size + self.threshold),
            SizeKind::Unknown => return (true, i64::MAX),
        };
        let off = if wanted < low * self.scale {
            self.min * self.scale - wanted
        } else if wanted > high * self.scale {
            wanted - self.max * self.scale
        } else {
            0
        };
        (false, off)
    }
}

impl Theme {
    fn read(search: &[PathBuf], name: &str) -> Self {
        let mut theme = Self::default();
        if name.is_empty() {
            return theme;
        }
        for root in search.iter().map(|dir| dir.join(name)).filter(|root| root.is_dir()) {
            if !theme.valid
                && let Ok(index) = super::read(&root.join("index.theme"), super::MOST)
            {
                theme.valid = true;
                theme.read_index(&String::from_utf8_lossy(&index));
            }
            theme.roots.push(root);
        }
        theme
    }

    fn read_index(&mut self, index: &str) {
        let mut groups = BTreeMap::<&str, HashMap<&str, &str>>::new();
        let mut group = "";
        for line in index.lines().map(str::trim).filter(|l| !l.starts_with(';')) {
            if let Some(name) = line.strip_prefix('[') {
                group = name.split(']').next().unwrap_or("").trim();
            } else if let Some((key, value)) = line.split_once('=') {
                groups.entry(group).or_default().insert(key.trim(), value.trim().trim_matches('"'));
            }
        }

        if let Some(parents) = groups.get("Icon Theme").and_then(|g| g.get("Inherits")) {
            self.parents = parents.split(',').map(str::trim).filter(|p| !p.is_empty()).map(str::to_owned).collect();
        }
        for (path, keys) in groups {
            let number = |key: &str| keys.get(key).and_then(|v| v.parse::<i32>().ok()).map(i64::from);
            let Some(size) = number("Size").filter(|size| *size != 0) else { continue };
            self.dirs.push(ThemeDir {
                path: path.to_owned(),
                kind: match keys.get("Type") {
                    Some(&"Fixed") => SizeKind::Fixed,
                    Some(&"Scalable") => SizeKind::Scalable,
                    _ => SizeKind::Threshold,
                },
                size,
                min: number("MinSize").unwrap_or(size),
                max: number("MaxSize").unwrap_or(size),
                threshold: number("Threshold").unwrap_or(2),
                scale: number("Scale").unwrap_or(1),
            });
        }
    }
}
