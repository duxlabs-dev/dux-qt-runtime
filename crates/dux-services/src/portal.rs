//! What the desktop does for applications through its portal: whether it is dark, and file dialogs.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

use rune_dbus::{Message, ObjectPath, Signature, VarDict};

use crate::dbus::{self, Bus, BusKind, NO_REPLY, Remote, SignalRule, State, Target, Value, error_text, is_error};
use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::service::{EventSender, Waker, channel};

const PORTAL: Category = Category::new("dux.portal", Level::Warning);

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";
const APPEARANCE: &str = "org.freedesktop.appearance";
const COLOR_SCHEME: &str = "color-scheme";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Choose {
    #[default]
    File,
    Files,
    Folder,
    /// Where to write a file.
    Destination,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileRequest {
    pub choose: Choose,
    pub title: String,
    /// The window it belongs to, as `wayland:HANDLE`, or empty.
    pub parent: String,
    pub folder: Option<PathBuf>,
    pub name: String,
    /// A label and its patterns.
    pub filters: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PortalEvent {
    /// Whether the desktop is dark, if it cares.
    Dark(Option<bool>),
    /// The answer to a request, `None` if the user took it back or there is no such dialog.
    Files(u64, Option<Vec<PathBuf>>),
}

pub struct Portal {
    remote: Remote<Desktop>,
    sender: EventSender<PortalEvent>,
    events: Receiver<PortalEvent>,
}

impl Portal {
    pub fn new(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let events_of_desktop = sender.clone();
        let init = move |bus: &mut Bus<Desktop>| {
            bus.subscribe(
                SignalRule { arg0: Some(APPEARANCE.into()), ..SignalRule::of(&portal(SETTINGS), "SettingChanged") },
                Desktop::setting_changed,
            );
            let answers = SignalRule { path: None, ..SignalRule::of(&portal(REQUEST), "Response") };
            bus.subscribe(answers, Desktop::answered);
            Desktop { events: events_of_desktop, dark: None, open: BTreeMap::new() }
        };
        let remote = dbus::spawn("portal", BusKind::Session, env, logger, init, |_| {});
        Self { remote, sender, events }
    }

    /// Asks for [`PortalEvent::Dark`], which also comes with each change from then on.
    pub fn watch_dark(&self) {
        self.remote.run(|_, bus| {
            bus.call(&portal(SETTINGS), "Read", &(APPEARANCE, COLOR_SCHEME), |desktop, bus, reply| {
                match reply.and_then(|m| m.decode_body::<Value>()) {
                    Ok(value) => desktop.scheme(&value),
                    Err(error) => log!(bus.logger, PORTAL, Debug, "No colour scheme: {}", error_text(&error)),
                }
            });
        });
    }

    /// Answered by [`PortalEvent::Files`] with the same `id`.
    pub fn choose_files(&self, id: u64, request: FileRequest) {
        let asked = Asked { id, events: self.sender.clone(), files: None };
        self.remote.run(move |desktop, bus| desktop.choose(bus, asked, request));
    }

    pub fn drain(&self) -> impl Iterator<Item = PortalEvent> + '_ {
        self.events.try_iter()
    }
}

fn portal(interface: &'static str) -> Target {
    Target::new(SERVICE, PATH, interface)
}

/// Answers when it is dropped, wherever a request ends, even with a bus that was never there.
struct Asked {
    id: u64,
    events: EventSender<PortalEvent>,
    files: Option<Vec<PathBuf>>,
}

impl Drop for Asked {
    fn drop(&mut self) {
        self.events.send(PortalEvent::Files(self.id, self.files.take()));
    }
}

struct Desktop {
    events: EventSender<PortalEvent>,
    dark: Option<bool>,
    /// Dialogs by their token, the last part of their object's path.
    open: BTreeMap<String, Asked>,
}

impl State for Desktop {}

impl Desktop {
    fn scheme(&mut self, value: &Value) {
        let dark = match value.as_u32() {
            Some(1) => Some(true),
            Some(2) => Some(false),
            _ => None,
        };
        if std::mem::replace(&mut self.dark, dark) != dark {
            self.events.send(PortalEvent::Dark(dark));
        }
    }

    fn setting_changed(&mut self, _: &mut Bus<Self>, message: &Message) {
        if let Ok((_, key, value)) = message.decode_body::<(String, String, Value)>()
            && key == COLOR_SCHEME
        {
            self.scheme(&value);
        }
    }

    fn choose(&mut self, bus: &mut Bus<Self>, asked: Asked, request: FileRequest) {
        let token = format!("dux_{}_{}", std::process::id(), asked.id);
        let method = if request.choose == Choose::Destination { "SaveFile" } else { "OpenFile" };
        let body = (request.parent.as_str(), request.title.as_str(), options(&request, &token));
        self.open.insert(token.clone(), asked);
        bus.call_for::<_, ObjectPath>(&portal(CHOOSER), method, &body, move |desktop, bus, reply| {
            let Err(error) = reply else { return };
            // Portals that ask before they reply may take longer than a call does.
            if is_error(&error, NO_REPLY) {
                return;
            }
            log!(bus.logger, PORTAL, Warning, "No file dialog: {}", error_text(&error));
            desktop.open.remove(&token);
        });
    }

    fn answered(&mut self, _: &mut Bus<Self>, message: &Message) {
        let token = message.header.path.as_ref().and_then(|p| p.as_str().rsplit('/').next());
        let Some(mut asked) = token.and_then(|t| self.open.remove(t)) else { return };
        let Ok((0, results)) = message.decode_body::<(u32, VarDict)>() else { return };
        let uris = results.get("uris").map(Value::unwrap_variants).and_then(Value::as_array);
        asked.files = uris.map(|(_, all)| all.iter().filter_map(Value::as_str).filter_map(local).collect());
    }
}

fn options(request: &FileRequest, token: &str) -> BTreeMap<&'static str, Value> {
    let mut all: BTreeMap<_, Value> = [("handle_token", token.into())].into();
    match request.choose {
        Choose::File | Choose::Destination => {}
        Choose::Files => _ = all.insert("multiple", true.into()),
        Choose::Folder => _ = all.insert("directory", true.into()),
    }
    if let Some(folder) = &request.folder {
        let path = folder.as_os_str().as_bytes().iter().copied().chain([0]).collect();
        all.insert("current_folder", Value::Bytes(path));
    }
    if request.choose == Choose::Destination && !request.name.is_empty() {
        all.insert("current_name", request.name.as_str().into());
    }
    if !request.filters.is_empty() {
        let list = |of: &str, items| Value::Array(Signature::new(of).expect("a signature"), items);
        let glob = |p: &String| Value::Struct(vec![Value::U32(0), p.as_str().into()]);
        let filter = |(label, globs): &(String, Vec<String>)| {
            // A dialog shows only the label, and one without looks broken.
            let label = if label.is_empty() { globs.join(" ") } else { label.clone() };
            Value::Struct(vec![label.into(), list("(us)", globs.iter().map(glob).collect())])
        };
        all.insert("filters", list("(sa(us))", request.filters.iter().map(filter).collect()));
    }
    all
}

/// The path of a `file:` URL.
fn local(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file://")?;
    let bytes = &path.as_bytes()[path.find('/')?..];
    let out = crate::qt::path::unescape(bytes);
    Some(OsString::from_vec(out).into())
}

#[test]
fn urls_become_paths() {
    let is = |url: &str, path: Option<&str>| assert_eq!(local(url), path.map(PathBuf::from));
    is("file:///home/a%20b/%C3%A4.txt", Some("/home/a b/ä.txt"));
    is("file://host/share/100%", Some("/share/100%"));
    is("https://example.org/", None);
}

#[test]
fn malformed_percent_sequences_are_literal() {
    let path = local("file:///a%+1/%xy/%ff/%0").unwrap();
    assert_eq!(path.as_os_str().as_bytes(), b"/a%+1/%xy/\xff/%0");
}
