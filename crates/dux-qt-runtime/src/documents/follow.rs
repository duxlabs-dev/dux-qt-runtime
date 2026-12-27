//! Which documents the engine asks for next.
//!
//! It checks each document it doesn't trust from the last start, whether anything of it is made or not. That loads the
//! types of all objects, of properties and of signals, and the scripts: these are certain. A type that only code
//! names, such as a singleton, is loaded when that code runs. Bindings run when their object is made, so those are
//! wanted too, while the names in handlers and functions wait until they are asked for.

use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};

use dux_qml::Scan;
use dux_qml::unit::{FunctionKind, ImportKind, PropertyType, TypeName, Unit};
use rustc_hash::FxHashSet;
use xxhash_rust::xxh3::xxh3_64;

use super::{Entry, File, Shared, State, Turn, names, path_of, start, url_of};
use dux_engine::link::folder;

/// How many threads compile at a time. Each touches memory and caches of its own: with six a cold start of the calendar
/// took 8 % more CPU than on one thread, with four 3 to 6 %, for a first frame some 10 ms later.
const COMPILERS: usize = 4;

/// What a worker does next.
pub(super) enum Task {
    Read(PathBuf),
    Compile(PathBuf, Box<Scan>),
    Follow(PathBuf, Arc<Unit>),
}

impl State {
    /// Whether something waits to be compiled ahead and another thread may do it.
    pub(super) fn can_compile(&self) -> bool {
        self.compiling < COMPILERS && !self.wanted.is_empty()
    }

    /// What the engine is about to ask for comes before what is only to be watched.
    pub(super) fn next(&mut self) -> Option<Task> {
        while self.can_compile()
            && let Some(path) = self.wanted.pop_front()
        {
            let Some(entry) = self.entries.get_mut(&path) else { continue };
            if let Some(scan) = entry.compile() {
                entry.ahead = Turn::Followed;
                self.compiling += 1;
                return Some(Task::Compile(path, scan));
            }
            match &entry.file {
                File::Waiting => return Some(self.claim(path)),
                File::Ready(Ok(unit)) if entry.ahead == Turn::Wanted => {
                    let unit = unit.clone();
                    entry.ahead = Turn::Followed;
                    self.compiling += 1;
                    return Some(Task::Follow(path, unit));
                }
                _ => {}
            }
        }
        while let Some(path) = self.queue.pop_front() {
            if self.entries.get(&path).is_some_and(|e| matches!(e.file, File::Waiting)) {
                return Some(self.claim(path));
            }
        }
        None
    }

    fn claim(&mut self, path: PathBuf) -> Task {
        if let Some(entry) = self.entries.get_mut(&path) {
            entry.file = File::Reading;
        }
        self.busy += 1;
        Task::Read(path)
    }
}

impl Shared {
    /// The names of the documents in a folder.
    pub(super) fn documents(&self, folder: &Path) -> Arc<Vec<String>> {
        if let Some(known) = self.lock().listed.get(folder) {
            return known.clone();
        }
        let mut all = names(folder);
        all.retain(|n| n.starts_with(char::is_uppercase) && n.ends_with(".qml"));
        let all = Arc::new(all);
        self.lock().listed.insert(folder.to_owned(), all.clone());
        all
    }

    /// Has a worker follow a document that the engine compiled itself, before all others: it is waiting for them.
    pub(super) fn follow_next(self: &Arc<Self>, mut state: MutexGuard<'_, State>, url: &str, path: &Path) {
        if self.building() || self.trusted().contains(&xxh3_64(url.as_bytes())) {
            return;
        }
        let Some(entry) = state.entries.get_mut(path) else { return };
        if entry.ahead == Turn::Followed || !matches!(entry.file, File::Ready(Ok(_))) {
            return;
        }
        entry.ahead = Turn::Wanted;
        state.wanted.push_front(path.to_owned());
        if state.workers == 0 {
            start(self, state, 1);
        } else {
            self.tell(&state);
        }
    }

    /// Wants what the engine asks for once it has this document.
    pub(super) fn follow(&self, path: &Path, unit: &Unit) {
        let url = url_of(path);
        if self.trusted().contains(&xxh3_64(url.as_bytes())) {
            return;
        }
        let wanted = self.named(&url, unit);
        let mut state = self.lock();
        let state = &mut *state;
        for path in wanted {
            let entry = state.entries.entry(path.clone()).or_insert_with(|| {
                // Whoever listed its folder is about to add it.
                state.queue.push_back(path.clone());
                Entry::waiting(false)
            });
            if entry.ahead == Turn::None && matches!(entry.file, File::Waiting | File::Reading | File::Scanned(_)) {
                entry.ahead = Turn::Wanted;
                state.wanted.push_back(path);
            }
        }
    }

    /// The documents of the config that a document names, in its order.
    fn named<'a>(&self, url: &str, unit: &'a Unit) -> Vec<PathBuf> {
        let Some(head) = unit.head() else { return Vec::new() };
        let mut found = Vec::new();
        let mut folders = Vec::new();
        if head.script.is_none() {
            folders.extend(path_of(folder(url)).map(|f| (None, f)));
        }
        for import in &head.imports {
            let folder = match import.kind {
                ImportKind::Module(uri) => self.module_path(uri),
                ImportKind::Directory(path) => path_of(&self.canonical(url, path)),
                ImportKind::Script(path) => {
                    found.extend(path_of(&self.canonical(url, path)));
                    None
                }
            };
            folders.extend(folder.map(|f| (import.alias, f)));
        }
        let folders: Vec<_> = folders
            .into_iter()
            .map(|(alias, f)| {
                let f: PathBuf = f.components().collect();
                let documents = self.documents(&f);
                (alias, f, documents)
            })
            .collect();
        if folders.is_empty() {
            return found;
        }
        let components = unit.components().unwrap_or_default();
        let mut seen: FxHashSet<_> = components.iter().filter_map(|c| Some((None, c.name?))).collect();
        let mut file = String::new();
        let mut find = |ty: TypeName<&'a str>| {
            // `Foo.Bar` is an inline component of `Foo`, unless `Foo` is what an import is called.
            let alias = ty.qualifier.filter(|q| head.imports.iter().any(|i| i.alias == Some(*q)));
            let name = if alias.is_some() { ty.name } else { ty.qualifier.unwrap_or(ty.name) };
            if !name.starts_with(char::is_uppercase) || !seen.insert((alias, name)) {
                return;
            }
            file.clear();
            file.push_str(name);
            file.push_str(".qml");
            // The last import wins, and the document's own folder comes after all of them.
            let all = folders.iter().rev().filter(|(a, ..)| *a == alias);
            found.extend(all.filter(|f| f.2.binary_search(&file).is_ok()).map(|f| f.1.join(&file)).next());
        };
        for (ty, properties, signals) in (0..unit.object_count() as u32).filter_map(|i| unit.declared(i)) {
            find(ty);
            for property in properties {
                if let PropertyType::Named(ty) | PropertyType::List(ty) = property.ty {
                    find(ty);
                }
            }
            signals.into_iter().flat_map(|s| s.params).filter_map(|p| p.1).for_each(&mut find);
        }
        for i in 0..unit.function_count() as u32 {
            if unit.kind(i) == Some(FunctionKind::Binding) {
                let free = unit.free_of(i).filter_map(|n| unit.free(n)).filter(|f| f.id.is_none());
                free.for_each(|f| find(TypeName { qualifier: None, name: f.name.text() }));
            }
        }
        found
    }
}
