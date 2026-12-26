//! Which directories are watched for desktop entries.
//!
//! Ported from src/core/desktopentrymonitor.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::scan::Scanner;
use super::{DESKTOP_ENTRY, Message};
use crate::io::{Interest, Io, Watch, WeakMailbox};
use crate::log;

/// Watches every directory with entries, and for the missing ones.
pub(super) fn watch(io: &Io, scanner: &Scanner, messages: &WeakMailbox<Message>) -> Vec<Watch> {
    let mut dirs = Vec::new();
    for path in &scanner.paths {
        dirs.push(path.clone());
        subdirectories(path, &mut dirs);
    }
    dirs.sort();
    dirs.dedup();
    let mut failed = false;
    let mut one = |dir: &PathBuf| {
        let messages = messages.clone();
        let watch = io.watch(dir, Interest::Entries, move || _ = messages.send(Message::Changed));
        if let Err(e) = &watch
            // One that can't be read has nothing to show either.
            && e.kind() != ErrorKind::PermissionDenied
            && !std::mem::replace(&mut failed, true)
        {
            log!(scanner.logger, DESKTOP_ENTRY, Warning, "Desktop entries are not watched for changes: {e}");
        }
        watch.ok()
    };
    dirs.iter().filter_map(&mut one).collect()
}

fn subdirectories(dir: &Path, dirs: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // A link can lead back up.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            dirs.push(entry.path());
            subdirectories(&entry.path(), dirs);
        }
    }
}
