//! The index of installed applications, and its changes.
//!
//! Ported from src/core/desktopentry.cpp of dux-qt-runtime (LGPL-3.0-only).

mod monitor;
mod parse;
mod scan;

pub use parse::{DesktopAction, DesktopEntry, Locale, parse_entry, parse_exec};
pub use scan::desktop_paths;

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::Waker;
use crate::env::Env;
use crate::io::{Io, Mailbox, Source, Watch, WeakMailbox};
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::service::{EventSender, channel, lock};
use scan::Scanner;

const DESKTOP_ENTRY: Category = Category::new("quickshell.desktopentry", Level::Warning);

/// Installing a package changes many files.
const DEBOUNCE: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Entries {
    by_id: BTreeMap<String, Arc<DesktopEntry>>,
    by_lowercase: HashMap<String, String>,
}

/// What changed, by the id of the entry. The entries are already updated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    EntryAdded(String),
    EntryChanged(String),
    EntryRemoved(String),
    /// Sent once after a scan that found something new, and after every [`DesktopEntries::rescan`].
    ApplicationsChanged,
}

enum Message {
    Changed,
    Rescan,
}

/// The desktop entries as of the last [`drain`](Self::drain).
pub struct DesktopEntries {
    entries: Arc<Entries>,
    scans: Receiver<Arc<Entries>>,
    /// Reads them for the first time.
    first: Option<JoinHandle<()>>,
    /// Nothing if changes can't be waited for.
    messages: Option<Mailbox<Message>>,
}

impl DesktopEntries {
    /// Reads all entries on another thread, and watches them. The first [`drain`](Self::drain) after that tells of
    /// them as added. Who can't go on without them calls [`wait`](Self::wait) before.
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let scanner = Scanner { paths: desktop_paths(env), locale: Locale::system(env), logger: logger.clone() };
        let (results, scans) = channel(waker);
        let index = Arc::new(Mutex::new(Index { scanner, watches: Vec::new(), known: Arc::default(), results }));
        let rescans = index.clone();
        let io = env.io().clone();
        let said = logger.clone();
        let made = env.io().mailbox(move |messages, own| Rescans {
            logger: said,
            messages,
            index: rescans,
            told: (io, own),
            due: None,
            asked: false,
        });
        let messages = match made {
            Ok(messages) => Some(messages),
            Err(e) => {
                log!(logger, DESKTOP_ENTRY, Warning, "Desktop entries are not watched for changes: {e}");
                None
            }
        };
        let told = messages.as_ref().map(|messages| (env.io().clone(), messages.downgrade()));
        let first = {
            let (index, told) = (index.clone(), told.clone());
            scan_apart(move || lock(&index).scan(told.as_ref(), true))
        };
        let first = first.map_err(|_| lock(&index).scan(told.as_ref(), true)).ok();
        Self { entries: Arc::default(), scans, first, messages }
    }

    /// Returns once the entries were read for the first time, for [`drain`](Self::drain) to find them.
    pub fn wait(&mut self) {
        if let Some(first) = self.first.take() {
            // If it crashed, there are none.
            _ = first.join();
        }
    }

    /// Takes the results of finished scans, and what they changed.
    pub fn drain(&mut self) -> impl Iterator<Item = Event> + use<> {
        let mut events = Vec::new();
        while let Ok(new) = self.scans.try_recv() {
            let old = std::mem::replace(&mut self.entries, new);
            let new = &self.entries.by_id;
            events.extend(old.by_id.keys().filter(|id| !new.contains_key(*id)).cloned().map(Event::EntryRemoved));
            events.extend(new.iter().filter_map(|(id, entry)| match old.by_id.get(id) {
                None => Some(Event::EntryAdded(id.clone())),
                Some(before) if before != entry => Some(Event::EntryChanged(id.clone())),
                Some(_) => None,
            }));
            events.push(Event::ApplicationsChanged);
        }
        events.into_iter()
    }

    /// Reads all entries again.
    pub fn rescan(&self) {
        if let Some(messages) = &self.messages {
            messages.send(Message::Rescan);
        }
    }

    /// Every entry that belongs in a launcher, by id.
    pub fn applications(&self) -> impl Iterator<Item = &Arc<DesktopEntry>> {
        self.entries.by_id.values().filter(|entry| !entry.no_display)
    }

    /// The entry of this id, in any case if no other has it exactly.
    pub fn by_id(&self, id: &str) -> Option<&Arc<DesktopEntry>> {
        let entries = &self.entries;
        entries.by_id.get(id).or_else(|| entries.by_id.get(entries.by_lowercase.get(&id.to_lowercase())?))
    }

    /// The entry of this id or window class. Of several with the same class, the first by id.
    pub fn heuristic_lookup(&self, name: &str) -> Option<&Arc<DesktopEntry>> {
        if name.is_empty() {
            return None;
        }
        let lower = name.to_lowercase();
        let entries = || self.entries.by_id.values();
        self.by_id(name)
            .or_else(|| entries().find(|e| e.startup_class == name))
            .or_else(|| entries().find(|e| e.startup_class.to_lowercase() == lower))
    }
}

/// What a scan needs, and what the last one found.
struct Index {
    scanner: Scanner,
    watches: Vec<Watch>,
    known: Arc<Entries>,
    results: EventSender<Arc<Entries>>,
}

impl Index {
    fn scan(&mut self, told: Option<&(Io, WeakMailbox<Message>)>, asked: bool) {
        // Watched first, so that no change is missed between the two.
        if let Some((io, messages)) = told {
            self.watches = monitor::watch(io, &self.scanner, messages);
        }
        let mut found = self.scanner.scan();
        // The system tells of some changes late or twice, and of files that were only touched.
        if !asked && found.by_id == self.known.by_id {
            return;
        }
        for (id, entry) in &mut found.by_id {
            if let Some(old) = self.known.by_id.get(id).filter(|old| *old == entry) {
                *entry = old.clone();
            }
        }
        self.known = Arc::new(found);
        self.results.send(self.known.clone());
    }
}

fn scan_apart(scan: impl FnOnce() + Send + 'static) -> std::io::Result<JoinHandle<()>> {
    thread::Builder::new().name("desktop-entries".into()).spawn(scan)
}

/// Has the entries read again a while after the last change.
struct Rescans {
    logger: Logger,
    messages: Receiver<Message>,
    index: Arc<Mutex<Index>>,
    told: (Io, WeakMailbox<Message>),
    due: Option<Instant>,
    asked: bool,
}

impl Source for Rescans {
    fn due(&self) -> Option<Instant> {
        self.due
    }

    fn run(&mut self, _ready: bool) -> bool {
        loop {
            match self.messages.try_recv() {
                Ok(message) => {
                    self.asked |= matches!(message, Message::Rescan);
                    self.due = Some(Instant::now() + DEBOUNCE);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
        if self.due.take_if(|due| *due <= Instant::now()).is_some() {
            let (index, told, asked) = (self.index.clone(), self.told.clone(), std::mem::take(&mut self.asked));
            let logger = &self.logger;
            log!(logger, DESKTOP_ENTRY, Debug, "Directory change detected, performing full rescan");
            let scan = move || lock(&index).scan(Some(&told), asked);
            if let Err(e) = scan_apart(scan) {
                log!(logger, DESKTOP_ENTRY, Warning, "Could not read the desktop entries again: {e}");
            }
        }
        true
    }
}
