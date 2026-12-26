//! Desktop entries on disk: which one wins, how they are found, and following their changes.

mod common;

use std::time::Duration;

#[cfg(target_os = "linux")]
use common::SharedOutput;
use common::{TempDir, Wakes};
use dux_services::desktop::{DesktopEntries, Event};
use dux_services::env::Env;
#[cfg(target_os = "linux")]
use dux_services::log::LogConfig;
use dux_services::log::Logger;

const LIMIT: Duration = Duration::from_secs(10);
/// Longer than the debounce.
const QUIET: Duration = Duration::from_millis(400);

fn env(dir: &TempDir) -> Env {
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let separator = if cfg!(windows) { ';' } else { ':' };
    Env::from_iter([
        ("XDG_DATA_HOME", path("home")),
        ("XDG_DATA_DIRS", format!("{}{separator}{}", path("one"), path("two"))),
        ("LANG", "C".into()),
    ])
}

fn entry(name: &str, more: &str) -> String {
    format!("[Desktop Entry]\nType=Application\nName={name}\n{more}")
}

fn names(entries: &DesktopEntries) -> Vec<(&str, &str)> {
    entries.applications().map(|e| (e.id.as_str(), e.name.as_str())).collect()
}

fn next_events(entries: &mut DesktopEntries, wakes: &Wakes) -> Vec<Event> {
    assert!(wakes.wait(LIMIT), "no change was seen");
    entries.drain().collect()
}

#[test]
fn earlier_directories_win() {
    let dir = TempDir::new();
    dir.write("home/applications/mine.desktop", entry("Home", ""));
    dir.write("home/applications/masked.desktop", entry("Masked", "Hidden=true"));
    dir.write("one/applications/mine.desktop", entry("One", ""));
    dir.write("one/applications/kde/deep/tool.desktop", entry("Deep", ""));
    dir.write("two/applications/mine.desktop", entry("Two", ""));
    dir.write("two/applications/masked.desktop", entry("Shown", ""));
    dir.write("two/applications/quiet.desktop", entry("Quiet", "NoDisplay=true"));
    dir.write("two/applications/kept.desktop", entry("Kept", ""));
    // Not an application, so it doesn't replace the other.
    dir.write("one/applications/kept.desktop", "[Desktop Entry]\nType=Link\nName=x\n");
    dir.write("two/applications/.dot.desktop", entry("Dot", ""));
    dir.write("two/applications/notes.txt", entry("Notes", ""));

    let mut entries = DesktopEntries::start(&env(&dir), &Logger::default(), dux_services::service::noop_waker());
    entries.wait();
    let events: Vec<_> = entries.drain().collect();
    assert_eq!(names(&entries), [("kde-deep-tool", "Deep"), ("kept", "Kept"), ("mine", "Home")]);
    let added = ["kde-deep-tool", "kept", "mine", "quiet"].map(|id| Event::EntryAdded(id.into()));
    assert_eq!(events, [&added[..], &[Event::ApplicationsChanged]].concat());
    assert_eq!(entries.by_id("quiet").unwrap().name, "Quiet");
    assert!(entries.by_id("masked").is_none());
}

#[test]
fn finds_by_id_and_class() {
    let dir = TempDir::new();
    dir.write("one/applications/org.Example.App.desktop", entry("App", "StartupWMClass=Example-Class"));
    dir.write("one/applications/plain.desktop", entry("Plain", ""));
    let mut entries = DesktopEntries::start(&env(&dir), &Logger::default(), dux_services::service::noop_waker());
    entries.wait();
    assert!(entries.by_id("plain").is_none(), "nothing changes before it is drained");
    _ = entries.drain();

    let by_id = |id: &str| entries.by_id(id).map(|e| e.name.as_str());
    let lookup = |name: &str| entries.heuristic_lookup(name).map(|e| e.name.as_str());
    assert_eq!(by_id("org.Example.App"), Some("App"));
    assert_eq!(by_id("org.example.app"), Some("App"));
    assert_eq!(by_id("Example-Class"), None);
    assert_eq!(lookup("Example-Class"), Some("App"));
    assert_eq!(lookup("example-class"), Some("App"));
    assert_eq!(lookup("PLAIN"), Some("Plain"));
    assert_eq!(lookup(""), None);
}

#[cfg(target_os = "linux")]
#[test]
fn tells_of_ambiguous_ids() {
    let dir = TempDir::new();
    dir.write("two/applications/App.desktop", entry("Upper", ""));
    dir.write("one/applications/app.desktop", entry("Lower", ""));
    let output = SharedOutput::default();
    let rules = "quickshell.desktopentry.info=true".into();
    let config = LogConfig { color: false, rules, output: Box::new(output.clone()), ..Default::default() };
    let logger = Logger::new(&Env::default(), config);
    let mut entries = DesktopEntries::start(&env(&dir), &logger, dux_services::service::noop_waker());
    entries.wait();
    _ = entries.drain();
    assert_eq!(entries.by_id("APP").unwrap().name, "Lower");
    assert_eq!(entries.by_id("App").unwrap().name, "Upper");
    let printed = output.take();
    assert!(printed.contains("Multiple desktop entries have the same lowercased id \"app\". This can"), "{printed}");
}

#[test]
fn follows_changes() {
    let dir = TempDir::new();
    let app = dir.write("home/applications/app.desktop", entry("Before", ""));
    dir.write("one/other/file", "");
    let wakes = Wakes::default();
    let mut entries = DesktopEntries::start(&env(&dir), &Logger::default(), wakes.waker());
    next_events(&mut entries, &wakes);

    // As package managers and editors replace files.
    let new = dir.write("home/new", entry("After", ""));
    std::fs::rename(new, &app).unwrap();
    assert_eq!(next_events(&mut entries, &wakes), [Event::EntryChanged("app".into()), Event::ApplicationsChanged]);
    assert_eq!(names(&entries), [("app", "After")]);

    #[cfg(target_os = "linux")]
    {
        std::fs::write(&app, entry("In place", "")).unwrap();
        next_events(&mut entries, &wakes);
        assert_eq!(names(&entries), [("app", "In place")]);
    }

    // A directory that was missing.
    dir.write("one/applications/sub/late.desktop", entry("Late", ""));
    let events = next_events(&mut entries, &wakes);
    assert!(events.contains(&Event::EntryAdded("sub-late".into())), "{events:?}");
    dir.write("one/applications/sub/later.desktop", entry("Later", ""));
    let events = next_events(&mut entries, &wakes);
    assert!(events.contains(&Event::EntryAdded("sub-later".into())), "{events:?}");

    // One that goes away and comes back.
    std::fs::remove_dir_all(dir.path().join("home/applications")).unwrap();
    let events = next_events(&mut entries, &wakes);
    assert!(events.contains(&Event::EntryRemoved("app".into())), "{events:?}");
    dir.write("home/applications/app.desktop", entry("Back", ""));
    next_events(&mut entries, &wakes);
    assert!(names(&entries).contains(&("app", "Back")));

    // Nothing of ours.
    dir.write("one/other/more", "");
    dir.write("home/unrelated", "");
    assert!(!wakes.wait(QUIET));

    // The same as before.
    dir.write("home/applications/app.desktop", entry("Back", ""));
    assert!(!wakes.wait(QUIET));

    entries.rescan();
    assert_eq!(next_events(&mut entries, &wakes), [Event::ApplicationsChanged]);
}

/// Stops whoever logs until it is let go.
#[cfg(target_os = "linux")]
struct Gate(std::sync::mpsc::Receiver<()>);

#[cfg(target_os = "linux")]
impl std::io::Write for Gate {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        _ = self.0.recv();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A logger that stops the scan at the first file that is no entry, for as long as the sender lives.
#[cfg(target_os = "linux")]
fn gate() -> (std::sync::mpsc::Sender<()>, Logger) {
    let (hold, held) = std::sync::mpsc::channel();
    let rules = "quickshell.desktopentry.debug=true".into();
    let config = LogConfig { color: false, rules, output: Box::new(Gate(held)), ..Default::default() };
    (hold, Logger::new(&Env::default(), config))
}

#[cfg(target_os = "linux")]
#[test]
fn a_reader_waits_for_the_first_scan() {
    let dir = TempDir::new();
    dir.write("one/applications/app.desktop", entry("App", ""));
    dir.write("one/applications/notes.txt", "");
    dir.write("one/applications/other.desktop", entry("Other", ""));
    let (hold, logger) = gate();
    let mut entries = DesktopEntries::start(&env(&dir), &logger, dux_services::service::noop_waker());
    assert_eq!(entries.drain().count(), 0);
    assert!(entries.by_id("app").is_none());

    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        drop(hold);
    });
    entries.wait();
    let events: Vec<_> = entries.drain().collect();
    assert_eq!(names(&entries), [("app", "App"), ("other", "Other")]);
    let added = ["app", "other"].map(|id| Event::EntryAdded(id.into()));
    assert_eq!(events, [&added[..], &[Event::ApplicationsChanged]].concat());
    letting_go.join().unwrap();
    entries.wait();
    assert_eq!(entries.drain().count(), 0);
}

#[cfg(target_os = "linux")]
#[test]
fn sees_a_change_during_the_first_scan() {
    let dir = TempDir::new();
    let app = dir.write("one/applications/app.desktop", entry("Before", ""));
    dir.write("one/applications/notes.txt", "");
    let (hold, logger) = gate();
    let wakes = Wakes::default();
    let mut entries = DesktopEntries::start(&env(&dir), &logger, wakes.waker());
    // It was read by then, or is read again.
    std::thread::sleep(Duration::from_millis(100));
    std::fs::write(app, entry("After", "")).unwrap();
    dir.write("one/applications/new.desktop", entry("New", ""));
    // The change is due while the first scan still runs.
    assert!(!wakes.wait(QUIET));
    drop(hold);
    entries.wait();
    _ = entries.drain();
    assert_eq!(names(&entries)[0].0, "app");
    if names(&entries) != [("app", "After"), ("new", "New")] {
        next_events(&mut entries, &wakes);
        while names(&entries).len() < 2 {
            next_events(&mut entries, &wakes);
        }
    }
    assert_eq!(names(&entries), [("app", "After"), ("new", "New")]);
}

#[test]
fn starts_without_any_directory() {
    let dir = TempDir::new();
    let wakes = Wakes::default();
    let mut entries = DesktopEntries::start(&env(&dir), &Logger::default(), wakes.waker());
    entries.wait();
    assert_eq!(entries.drain().collect::<Vec<_>>(), [Event::ApplicationsChanged]);
    assert!(names(&entries).is_empty() && entries.by_id("app").is_none());
    // Wakes for what was drained already.
    assert!(wakes.wait(LIMIT));

    dir.write("two/applications/app.desktop", entry("App", ""));
    next_events(&mut entries, &wakes);
    assert_eq!(names(&entries), [("app", "App")]);
}

#[cfg(unix)]
#[test]
fn follows_links_once() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new();
    dir.write("real/app.desktop", entry("App", ""));
    std::fs::create_dir_all(dir.path().join("home")).unwrap();
    symlink(dir.path().join("real"), dir.path().join("home/applications")).unwrap();
    symlink(dir.path().join("real"), dir.path().join("real/loop")).unwrap();
    symlink("/nonexistent", dir.path().join("real/broken.desktop")).unwrap();
    let wakes = Wakes::default();
    let mut entries = DesktopEntries::start(&env(&dir), &Logger::default(), wakes.waker());
    next_events(&mut entries, &wakes);
    assert_eq!(names(&entries), [("app", "App")]);

    dir.write("real/second.desktop", entry("Second", ""));
    next_events(&mut entries, &wakes);
    assert_eq!(names(&entries), [("app", "App"), ("second", "Second")]);
}

#[test]
fn hiding_one_spelling_keeps_the_other_available_by_lowercase_id() {
    let dir = TempDir::new();
    dir.write("two/applications/App.desktop", entry("Visible", ""));
    dir.write("one/applications/app.desktop", entry("Overridden", ""));
    dir.write("home/applications/app.desktop", entry("Mask", "Hidden=true"));
    let mut entries = DesktopEntries::start(&env(&dir), &Logger::default(), dux_services::service::noop_waker());
    entries.wait();
    _ = entries.drain();
    assert_eq!(entries.by_id("APP").map(|entry| entry.name.as_str()), Some("Visible"));
}
