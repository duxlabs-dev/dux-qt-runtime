//! Notifications, the colour scheme and links, for the daemon's D-Bus calls.

use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use rune_dbus::{EncodedBody, Message, ObjectPath, Value, VarDict};
use rune_notify::{Click, Notification, Urgency};

use crate::bus::{Bus, Failure, Services, body, invalid, unknown};
use crate::volumes::{self, Volumes};

const NOTIFICATIONS: (&str, &str) = ("org.freedesktop.Notifications", "/org/freedesktop/Notifications");
const PORTAL: (&str, &str) = ("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop");
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const APPEARANCE: (&str, &str) = ("org.freedesktop.appearance", "color-scheme");

pub struct Desktop {
    bus: Bus,
    volumes: Option<Arc<Volumes>>,
    dark: AtomicBool,
    last: AtomicU32,
    /// Notifications outlive the app, whose numbers start over.
    run: String,
}

impl Desktop {
    pub fn new(bus: Bus, dark: bool, volumes: Option<Arc<Volumes>>) -> Arc<Self> {
        let run = std::time::UNIX_EPOCH.elapsed().map_or(0, |t| t.as_secs());
        Arc::new(Self { bus, volumes, dark: dark.into(), last: AtomicU32::new(0), run: format!("{run:x}") })
    }

    /// To be called on the main thread, before the app has launched: a click may be what launched it.
    pub fn listen_for_clicks(self: &Arc<Self>) {
        rune_notify::prepare();
        let me = Arc::downgrade(self);
        rune_notify::on_click(move |click| {
            if let Some(me) = me.upgrade() {
                me.clicked(&click);
            }
        });
        // Asked for now and not at the first reminder, which would be lost.
        rune_notify::request_permission_with_options(rune_notify::PermissionOptions::default().sound(true), |_| {});
    }

    fn clicked(&self, click: &Click) {
        let Some(id) = self.number(&click.id) else { return };
        let (interface, path) = NOTIFICATIONS;
        self.bus.signal(path, interface, "ActionInvoked", &(id, click.action().unwrap_or("default")));
        // 2: by the user. macOS takes it away with the click.
        self.bus.signal(path, interface, "NotificationClosed", &(id, 2u32));
    }

    fn name(&self, id: u32) -> String {
        format!("{}-{id}", self.run)
    }

    fn number(&self, name: &str) -> Option<u32> {
        name.strip_prefix(&*self.run)?.strip_prefix('-')?.parse().ok()
    }

    pub fn set_dark(&self, dark: bool) {
        if self.dark.swap(dark, Ordering::Relaxed) != dark {
            let (namespace, key) = APPEARANCE;
            self.bus.signal(PORTAL.1, SETTINGS, "SettingChanged", &(namespace, key, self.scheme()));
        }
    }

    fn scheme(&self) -> Value {
        // The portal's numbers: 1 prefers dark, 2 light.
        Value::U32(if self.dark.load(Ordering::Relaxed) { 1 } else { 2 })
    }

    fn notify(&self, message: &Message) -> Result<EncodedBody, Failure> {
        type Arguments = (String, u32, String, String, String, Vec<String>, VarDict, i32);
        let (_, replaces, _, title, text, actions, hints, _): Arguments = message.decode_body().map_err(invalid)?;
        let id = if replaces != 0 { replaces } else { self.last.fetch_add(1, Ordering::Relaxed) + 1 };
        rune_notify::post(&notification(self.name(id), title, text, &actions, &hints));
        body(&(id,))
    }
}

fn notification(name: String, title: String, text: String, actions: &[String], hints: &VarDict) -> Notification {
    let hint = |name: &str| hints.get(name).map(Value::unwrap_variants);
    let mut n = Notification::new(name, title).body(text);
    for [key, label] in actions.as_chunks::<2>().0 {
        // The click itself.
        if key != "default" {
            n = n.action(&**key, &**label);
        }
    }
    let silent = hint("suppress-sound").and_then(Value::as_bool).unwrap_or(false);
    n = n.sound(hint("sound-name").is_some() && !silent);
    match hint("urgency").and_then(Value::as_u8) {
        Some(0) => n.urgency(Urgency::Low),
        Some(2) => n.urgency(Urgency::Critical),
        _ => n,
    }
}

impl Services for Desktop {
    fn owns(&self, name: &str) -> bool {
        name == NOTIFICATIONS.0 || name == PORTAL.0 || (name == volumes::NAME && self.volumes.is_some())
    }

    fn call(&self, interface: &str, member: &str, message: &Message) -> Result<EncodedBody, Failure> {
        match (interface, member) {
            ("org.freedesktop.Notifications", "Notify") => self.notify(message),
            ("org.freedesktop.Notifications", "CloseNotification") => {
                let (id,): (u32,) = message.decode_body().map_err(invalid)?;
                rune_notify::remove(&[&self.name(id)]);
                // 3: closed by a call.
                self.bus.signal(NOTIFICATIONS.1, NOTIFICATIONS.0, "NotificationClosed", &(id, 3u32));
                Ok(EncodedBody::empty())
            }
            ("org.freedesktop.Notifications", "GetCapabilities") => {
                body(&(["actions", "body", "sound"].map(str::to_owned).to_vec(),))
            }
            (SETTINGS, "ReadOne" | "Read") => {
                let (namespace, key): (String, String) = message.decode_body().map_err(invalid)?;
                if (&*namespace, &*key) != APPEARANCE {
                    return Err(("org.freedesktop.portal.Error.NotFound", format!("There is no {namespace} {key}.")));
                }
                body(&(if member == "Read" { Value::Variant(Box::new(self.scheme())) } else { self.scheme() },))
            }
            ("org.freedesktop.portal.OpenURI", "OpenURI") => {
                let (_, uri, _): (String, String, VarDict) = message.decode_body().map_err(invalid)?;
                open_uri(&uri).map_err(|e| ("org.freedesktop.portal.Error.Failed", e))?;
                body(&(ObjectPath::new("/org/freedesktop/portal/desktop/request/1").map_err(invalid)?,))
            }
            _ => self.volumes.as_ref().map_or_else(|| Err(unknown(member)), |v| v.call(interface, member, message)),
        }
    }
}

/// Opens a link with the user's app for it.
pub fn open_uri(uri: &str) -> Result<(), String> {
    let uri = for_mac(uri).ok_or_else(|| format!("{uri} is no link."))?;
    let status = Command::new("/usr/bin/open").arg(&uri).status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err(format!("Nothing opens {uri}.")) }
}

/// A place is a link of its own kind to Maps.
fn for_mac(uri: &str) -> Option<String> {
    let (scheme, rest) = uri.split_once(':')?;
    let fine = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
    // A file might be a program.
    if !fine || scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    if !scheme.eq_ignore_ascii_case("geo") {
        return Some(uri.to_owned());
    }
    let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
    let place = place.split(';').next().unwrap_or("");
    let search = query.split('&').find(|q| q.starts_with("q=")).map(str::to_owned);
    // 0,0 stands for no place next to a search.
    let point = (place != "0,0" || search.is_none()).then(|| format!("ll={place}"));
    Some(format!("maps://?{}", [search, point].into_iter().flatten().collect::<Vec<_>>().join("&")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_that_macos_knows() {
        assert_eq!(for_mac("https://a/b?c").as_deref(), Some("https://a/b?c"));
        assert_eq!(for_mac("geo:0,0?q=A%20B").as_deref(), Some("maps://?q=A%20B"));
        assert_eq!(for_mac("geo:1.5,2;u=3").as_deref(), Some("maps://?ll=1.5,2"));
        for bad in ["-a Calculator", "/tmp", "file:///tmp/a", "a b:c", ":c"] {
            assert_eq!(for_mac(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_notification_as_macos_shows_it() {
        let actions = ["default", "Open", "snooze", "Snooze 5 min"].map(str::to_owned);
        let hints = |all: Vec<(&str, Value)>| all.into_iter().map(|(k, v)| (k.to_owned(), v)).collect::<VarDict>();
        let make = |h| notification("1-2".into(), "T".into(), "B".into(), &actions, &hints(h));
        let same = |n: Notification, other: Notification| assert_eq!(format!("{n:?}"), format!("{other:?}"));
        let plain = || Notification::new("1-2", "T").body("B").action("snooze", "Snooze 5 min");
        same(make(vec![("urgency", Value::U8(1))]), plain());
        let sound = ("sound-name", Value::Str("x".into()));
        same(make(vec![sound.clone()]), plain().sound(true));
        same(make(vec![sound, ("suppress-sound", Value::Bool(true))]), plain());
    }

    #[test]
    fn a_click_on_an_older_run_is_not_mistaken() {
        let desktop = Desktop::new(Bus::default(), true, None);
        assert_eq!(desktop.number(&desktop.name(7)), Some(7));
        assert_eq!(desktop.number("0-7"), None);
        assert_eq!(desktop.scheme(), Value::U32(1));
        desktop.set_dark(false);
        assert_eq!(desktop.scheme(), Value::U32(2));
    }

    /// What the daemon hears after a press on a button of its notification.
    #[test]
    fn a_click_reaches_who_listens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bus");
        let bus = Bus::default();
        let desktop = Desktop::new(bus.clone(), true, None);
        bus.serve(Bus::bind(&path).unwrap(), desktop.clone()).unwrap();
        let mut peer = crate::bus::tests::Peer::new(&path);
        peer.call("org.freedesktop.DBus", "AddMatch", "interface='org.freedesktop.Notifications'");
        let id = desktop.name(4);
        desktop.clicked(&Click { id, info: vec![("rune.action".into(), "snooze".into())] });
        let mut next = || crate::bus::read(&mut peer.0).unwrap().unwrap();
        let (number, action): (u32, String) = next().decode_body().unwrap();
        assert_eq!((number, &*action), (4, "snooze"));
        let (number, _): (u32, u32) = next().decode_body().unwrap();
        assert_eq!(number, 4);
    }
}
