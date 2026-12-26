//! A tray icon of ours as our own tray sees it, and the portal against one made up here.
#![cfg(target_os = "linux")]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use dux_services::portal::{Choose, FileRequest, Portal, PortalEvent};
use dux_services::status_item::{MenuNode, Picture, StatusItem, StatusItemEvent, StatusItemSpec};
use dux_services::tray::{ButtonType, CheckState, MenuEntry, Tray, TrayEvent, TrayIcon, TrayItem};
use rune_dbus::{MethodError, ObjectPath, Signature, Value, VarDict};

mod common;
use common::dbus::{Mock, TIMEOUT, TestBus, show};
use common::{Wakes, logger};

struct Host {
    tray: Tray,
    wakes: Wakes,
    items: BTreeMap<String, TrayItem>,
    entries: BTreeMap<i32, MenuEntry>,
}

impl Host {
    fn new(bus: &TestBus) -> Self {
        let wakes = Wakes::default();
        let tray = Tray::start(&bus.env, &logger().0, wakes.waker());
        Self { tray, wakes, items: BTreeMap::new(), entries: BTreeMap::new() }
    }

    fn read(&mut self) {
        for event in self.tray.drain() {
            match event {
                TrayEvent::ItemAdded(key, item) => _ = self.items.insert(key, *item),
                TrayEvent::ItemRemoved(key) => _ = self.items.remove(&key),
                TrayEvent::ItemChanged(key, change) => self.items.get_mut(&key).unwrap().apply(change),
                TrayEvent::EntryAdded(_, id, entry) => _ = self.entries.insert(id, *entry),
                TrayEvent::EntryRemoved(_, id) => _ = self.entries.remove(&id),
                TrayEvent::EntryChanged(_, id, change) => self.entries.get_mut(&id).unwrap().apply(change),
                _ => {}
            }
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + TIMEOUT;
        self.read();
        while !done(self) {
            assert!(self.wakes.wait(end - Instant::now()), "{what}: {:?} {:?}", self.items, self.entries);
            self.read();
        }
    }

    fn entry(&self, text: &str) -> Option<i32> {
        self.entries.iter().find(|(_, e)| e.text == text).map(|(id, _)| *id)
    }
}

fn collect<E>(wakes: &Wakes, count: usize, mut drain: impl FnMut() -> Vec<E>) -> Vec<E> {
    let end = Instant::now() + TIMEOUT;
    let mut all = drain();
    while all.len() < count {
        assert!(wakes.wait(end - Instant::now()), "only {} events", all.len());
        all.extend(drain());
    }
    all
}

fn spec() -> StatusItemSpec {
    let node = |id, text: &str| MenuNode { id, text: text.into(), enabled: true, ..Default::default() };
    StatusItemSpec {
        id: "calendar".into(),
        title: "Calendar".into(),
        tooltip: "Three events".into(),
        icon: Some(Picture { width: 1, height: 2, argb: vec![255, 1, 2, 3, 128, 4, 5, 6] }),
        menu: vec![
            node(1 << 40, "&Open_it"),
            MenuNode { separator: true, ..Default::default() },
            MenuNode { checked: Some(true), shortcut: "Ctrl+N".into(), ..node(7, "Notify") },
            MenuNode { enabled: false, children: vec![node(9, "Inner")], ..node(8, "More") },
        ],
    }
}

#[test]
fn shows_an_icon_with_a_menu() {
    let Some(bus) = TestBus::new() else { return };
    let wakes = Wakes::default();
    // Before there is a tray, which is when a desktop starts.
    let icon = StatusItem::new(spec(), &bus.env, &logger().0, wakes.waker());
    let mut host = Host::new(&bus);
    host.until("an icon", |h| h.items.len() == 1);
    let (key, item) = host.items.first_key_value().map(|(k, i)| (k.clone(), i.clone())).unwrap();
    assert_eq!((item.id.as_str(), item.title.as_str()), ("calendar", "Calendar"));
    assert_eq!((item.tooltip_title.as_str(), item.has_menu, item.only_menu), ("Three events", true, false));
    assert!(matches!(item.icon, TrayIcon::Drawn(..)), "{:?}", item.icon);

    host.tray.open_menu(&key);
    // Its entries come one by one.
    host.until("a menu", |h| {
        ["Notify", "More", "Inner"].iter().all(|text| h.entry(text).is_some())
            && h.entries.values().any(|e| e.is_separator)
    });
    let find = |h: &Host, text: &str| h.entries[&h.entry(text).unwrap()].clone();
    assert!(host.entries.values().any(|e| e.is_separator));
    let notify = find(&host, "Notify");
    assert_eq!((notify.button_type, notify.check_state), (ButtonType::CheckBox, CheckState::Checked));
    let more = find(&host, "More");
    assert!(more.has_children && !more.enabled);

    host.tray.entry_triggered(&key, host.entry("Notify").unwrap());
    host.tray.activate(&key, Some("a token"));
    use StatusItemEvent as E;
    let events = collect(&wakes, 3, || icon.drain().collect());
    assert_eq!(events, [E::Chosen(7), E::ActivationToken("a token".into()), E::Activated]);
    host.tray.secondary_activate(&key);
    assert_eq!(collect(&wakes, 1, || icon.drain().collect()), [E::MiddleClicked]);

    let mut next = spec();
    next.tooltip = "Two events".into();
    next.menu.remove(2);
    next.menu[0].text = "Close".into();
    icon.set(next);
    host.until("the changes", |h| {
        h.items[&key].tooltip_title == "Two events" && h.entry("Close").is_some() && h.entry("Notify").is_none()
    });
    drop(icon);
    host.until("nothing", |h| h.items.is_empty());
}

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const CHOOSER: &str = "org.freedesktop.portal.FileChooser";

#[test]
fn asks_the_portal() {
    let Some(bus) = TestBus::new() else { return };
    let mock = Mock::new(&bus, SERVICE);
    mock.object(PATH, SETTINGS, &[]).object(PATH, CHOOSER, &[]);
    mock.method(SETTINGS, "Read", |_, _| Ok((Value::Variant(Box::new(Value::U32(1))),)));
    let asked = Arc::new(Mutex::new(Vec::new()));
    for method in ["OpenFile", "SaveFile"] {
        let asked = asked.clone();
        mock.method(CHOOSER, method, move |_, arguments| {
            let Value::Dict(_, _, options) = &arguments[2] else { panic!("{arguments:?}") };
            let token = options.iter().find(|(k, _)| k.as_str() == Some("handle_token")).unwrap().1.clone();
            let token = token.unwrap_variants().as_str().unwrap().to_owned();
            let path = format!("{PATH}/request/1_1/{token}");
            asked.lock().unwrap().push(path.clone());
            ObjectPath::new(path).map(|p| (p,)).map_err(MethodError::from)
        });
    }
    let wait_asked = || {
        let end = Instant::now() + TIMEOUT;
        while asked.lock().unwrap().is_empty() && Instant::now() < end {
            std::thread::yield_now();
        }
    };
    let mock = mock.start();

    let wakes = Wakes::default();
    let portal = Portal::new(&bus.env, &logger().0, wakes.waker());
    let next = |count| collect(&wakes, count, || portal.drain().collect());
    portal.watch_dark();
    assert_eq!(next(1), [PortalEvent::Dark(Some(true))]);
    let change = |key: &str, to: u32| {
        mock.emit(PATH, SETTINGS, "SettingChanged", &("org.freedesktop.appearance", key, Value::U32(to)));
    };
    change("contrast", 2);
    change("color-scheme", 2);
    assert_eq!(next(1), [PortalEvent::Dark(Some(false))]);
    mock.take_calls();

    let request = FileRequest {
        choose: Choose::Files,
        title: "Pick".into(),
        parent: "wayland:abc".into(),
        folder: Some("/home".into()),
        name: String::new(),
        filters: vec![("Images".into(), vec!["*.png".into(), "*.jpg".into()]), (String::new(), vec!["*".into()])],
    };
    portal.choose_files(5, request.clone());
    wait_asked();
    let calls = mock.take_calls();
    let bytes = show(&Value::Bytes(b"/home\0".to_vec()));
    let wanted = [
        "OpenFile(\"wayland:abc\", \"Pick\", {".to_owned(),
        format!("\"current_folder\": {bytes}"),
        "[(\"Images\", [(U32(0), \"*.png\"), (U32(0), \"*.jpg\")]), (\"*\", [(U32(0), \"*\")])]".into(),
        "\"multiple\": Bool(true)".into(),
    ];
    assert!(wanted.iter().all(|w| calls[0].contains(w)), "{calls:?}");
    let answer = |code: u32, uris: &[&str]| {
        let uris = Value::Array(Signature::new("s").unwrap(), uris.iter().map(|u| (*u).into()).collect());
        let path = asked.lock().unwrap().pop().unwrap();
        let results: VarDict = [("uris".to_owned(), uris)].into_iter().collect();
        mock.emit(&path, "org.freedesktop.portal.Request", "Response", &(code, results));
    };
    answer(0, &["file:///a%20b", "file:///c"]);
    let files = Some(vec![PathBuf::from("/a b"), PathBuf::from("/c")]);
    assert_eq!(next(1), [PortalEvent::Files(5, files)]);

    portal.choose_files(6, FileRequest { choose: Choose::Destination, name: "new.txt".into(), ..request });
    wait_asked();
    let calls = mock.take_calls();
    assert!(calls[0].contains("SaveFile(") && calls[0].contains("\"current_name\": \"new.txt\""), "{calls:?}");
    answer(1, &[]);
    assert_eq!(next(1), [PortalEvent::Files(6, None)]);
}

#[test]
fn no_portal_is_an_answer() {
    let Some(bus) = TestBus::new() else { return };
    let wakes = Wakes::default();
    let portal = Portal::new(&bus.env, &logger().0, wakes.waker());
    portal.choose_files(1, FileRequest::default());
    assert_eq!(collect(&wakes, 1, || portal.drain().collect()), [PortalEvent::Files(1, None)]);

    let nowhere = bus.env.with("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent");
    let portal = Portal::new(&nowhere, &logger().0, wakes.waker());
    portal.choose_files(2, FileRequest::default());
    assert_eq!(collect(&wakes, 1, || portal.drain().collect()), [PortalEvent::Files(2, None)]);
}
