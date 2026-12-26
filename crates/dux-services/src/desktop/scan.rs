//! Reading every desktop entry.
//!
//! Ported from src/core/desktopentry.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::parse::{DesktopEntry, Locale, parse_entry};
use super::{DESKTOP_ENTRY, Entries};
use crate::env::Env;
use crate::log;
use crate::log::Logger;
use crate::qt::path;
use crate::qt::text::quote;

pub(super) struct Scanner {
    /// The most important directory first.
    pub paths: Vec<PathBuf>,
    pub locale: Locale,
    pub logger: Logger,
}

/// The directories that hold desktop entries, the most important first.
pub fn desktop_paths(env: &Env) -> Vec<PathBuf> {
    let home = env.non_empty("XDG_DATA_HOME").map(str::to_owned);
    let home = home.or_else(|| env.get("HOME").map(|home| format!("{home}/.local/share")));
    let mut dirs = env.paths("XDG_DATA_DIRS");
    // Windows has none of these directories unless they are named to it.
    if env.non_empty("XDG_DATA_DIRS").is_none() && !cfg!(windows) {
        dirs = vec!["/usr/local/share".into(), "/usr/share".into()];
    }
    home.into_iter().chain(dirs).map(|dir| Path::new(&dir).join("applications")).collect()
}

impl Scanner {
    pub fn scan(&self) -> Entries {
        let mut found = Vec::new();
        for path in self.paths.iter().rev().filter(|p| p.is_dir()) {
            self.directory(path, "", &mut Vec::new(), &mut found);
        }
        self.merge(found)
    }

    fn directory(&self, dir: &Path, prefix: &str, ancestors: &mut Vec<PathBuf>, found: &mut Vec<DesktopEntry>) {
        let Ok(canonical) = dir.canonicalize() else { return };
        if ancestors.contains(&canonical) {
            return;
        }
        ancestors.push(canonical);

        for path in path::sorted_entries(dir) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let id = |name: &str| if prefix.is_empty() { name.to_owned() } else { format!("{prefix}-{name}") };
            if path.is_dir() {
                self.directory(&path, &id(&name), ancestors, found);
            } else if path.is_file() {
                let shown = quote(&path::to_string(&path));
                let Some(base) = name.strip_suffix(".desktop") else {
                    log!(self.logger, DESKTOP_ENTRY, Debug, "Skipping file {shown} as it has no .desktop extension");
                    continue;
                };
                let Ok(content) = std::fs::read(&path) else {
                    log!(self.logger, DESKTOP_ENTRY, Debug, "Could not open file {shown}");
                    continue;
                };
                found.push(parse_entry(&id(base), &String::from_utf8_lossy(&content), &self.locale, &self.logger));
            }
        }
        ancestors.pop();
    }

    /// A later entry replaces an earlier one of its id.
    fn merge(&self, found: Vec<DesktopEntry>) -> Entries {
        let mut by_id = BTreeMap::<String, Arc<DesktopEntry>>::new();
        let mut by_lowercase = HashMap::<String, String>::new();
        // Visit the highest priority directory first. A mask applies to
        // just that spelling, even when two ids share a lowercase key.
        let mut seen = HashSet::new();
        for entry in found.into_iter().rev() {
            if !entry.hidden && entry.name.is_empty() {
                continue;
            }
            if !seen.insert(entry.id.clone()) || entry.hidden {
                continue;
            }
            let lower = entry.id.to_lowercase();
            if by_lowercase.get(&lower).is_some_and(|other| *other != entry.id) {
                log!(
                    self.logger,
                    DESKTOP_ENTRY,
                    Info,
                    "Multiple desktop entries have the same lowercased id {}. This can cause ambiguity when byId \
                     requests are not made with the correct case already.",
                    quote(&lower)
                );
            }
            by_lowercase.entry(lower).or_insert_with(|| entry.id.clone());
            by_id.insert(entry.id.clone(), Arc::new(entry));
        }
        Entries { by_id, by_lowercase }
    }
}
