//! The notification server of the desktop.
//!
//! Ported from src/services/notifications/{server,notification,dbusimage}.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use crate::dbus::{Answer, Bus, BusKind, Call, Interface, Remote, State, Value, answer, spawn};
use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::qt::time::DateTime;
use crate::quantizer::Image;
use crate::service::{EventSender, Waker, channel, named_enum, observed};
use crate::variant::{Variant, VariantMap};

const NOTIFICATIONS: Category = Category::new("quickshell.service.notifications", Level::Warning);

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

named_enum! {
    pub enum Urgency: u8 {
        Low = 0 => "Low",
        Normal = 1 => "Normal",
        Critical = 2 => "Critical",
    }
}

named_enum! {
    pub enum CloseReason: u8 {
        /// It timed out.
        Expired = 1 => "Expired",
        /// The user closed it.
        Dismissed = 2 => "Dismissed",
        /// The application closed it.
        CloseRequested = 3 => "CloseRequested",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// Also the name of an icon if the notification has action icons.
    pub identifier: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NotificationImage {
    #[default]
    None,
    Pixels(Arc<Image>),
    /// A `file:` URL as it was sent, or that of an icon.
    Url(String),
}

observed! {
    pub struct Notification / NotificationChange {
        /// As it was sent: milliseconds, 0 for never and -1 for what the server likes.
        expire_timeout / ExpireTimeout: i32 = -1,
        app_name / AppName: String = String::new(),
        /// As it was sent. One without has the icon of its desktop entry, which the owner looks up.
        app_icon / AppIcon: String = String::new(),
        summary / Summary: String = String::new(),
        body / Body: String = String::new(),
        urgency / Urgency: Urgency = Urgency::Normal,
        actions / Actions: Vec<Action> = Vec::new(),
        has_action_icons / HasActionIcons: bool = false,
        /// It stays after an action was invoked.
        resident / Resident: bool = false,
        /// It is not to be kept anywhere.
        transient / Transient: bool = false,
        desktop_entry / DesktopEntry: String = String::new(),
        image / Image: NotificationImage = NotificationImage::None,
        has_inline_reply / HasInlineReply: bool = false,
        inline_reply_placeholder / InlineReplyPlaceholder: String = String::new(),
        /// All but the pixels of images.
        hints / Hints: VariantMap = VariantMap::new(),
    }
}

/// What the server says that it can do. The default is as in the C++ runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Support {
    pub persistence: bool,
    pub body: bool,
    pub body_markup: bool,
    pub body_hyperlinks: bool,
    pub body_images: bool,
    pub actions: bool,
    pub action_icons: bool,
    pub image: bool,
    pub inline_reply: bool,
    pub extra_hints: Vec<String>,
}

impl Default for Support {
    fn default() -> Self {
        Self {
            persistence: false,
            body: true,
            body_markup: false,
            body_hyperlinks: false,
            body_images: false,
            actions: false,
            action_icons: false,
            image: false,
            inline_reply: false,
            extra_hints: Vec::new(),
        }
    }
}

impl Support {
    fn capabilities(&self) -> Vec<&str> {
        let mut capabilities = Vec::new();
        let mut add = |supported: bool, name| {
            if supported {
                capabilities.push(name);
            }
        };
        add(self.persistence, "persistence");
        add(self.body, "body");
        add(self.body && self.body_markup, "body-markup");
        add(self.body && self.body_hyperlinks, "body-hyperlinks");
        add(self.body && self.body_images, "body-images");
        add(self.actions, "actions");
        add(self.actions && self.action_icons, "action-icons");
        add(self.image, "icon-static");
        add(self.inline_reply, "inline-reply");
        capabilities.extend(self.extra_hints.iter().map(String::as_str));
        capabilities
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum NotificationEvent {
    /// A new one. It stays until the owner or the application closes it.
    Notification {
        id: u32,
        notification: Box<Notification>,
        /// It was there before the owner started over.
        last_generation: bool,
    },
    /// The application replaced a part of it.
    Changed(u32, NotificationChange),
    /// It is gone, and its id with it.
    Closed(u32, CloseReason),
}

/// The server, until dropped.
pub struct NotificationServer {
    remote: Remote<Service>,
    events: Receiver<NotificationEvent>,
}

impl NotificationServer {
    /// `version` is what applications are told that they talk to.
    pub fn start(env: &Env, logger: &Logger, waker: Waker, support: Support, version: &str) -> Self {
        let (sender, events) = channel(waker);
        let version = version.to_owned();
        let remote = spawn(
            "dux-notifications",
            BusKind::Session,
            env,
            logger,
            |bus| Service::new(bus, sender, support, version),
            |logger| {
                log!(logger, NOTIFICATIONS, Warning, "Could not connect to DBus. Notification service will not work.");
            },
        );
        Self { remote, events }
    }

    pub fn drain(&self) -> impl Iterator<Item = NotificationEvent> {
        self.events.try_iter()
    }

    /// Applications ask for this once, so it is best set at the start.
    pub fn set_support(&self, support: Support) {
        self.remote.run(move |state, _| state.support = support);
    }

    /// Ends it because its time is over.
    pub fn expire(&self, id: u32) {
        self.remote.run(move |state, bus| state.close(bus, id, CloseReason::Expired));
    }

    /// Ends it because the user wanted that.
    pub fn dismiss(&self, id: u32) {
        self.remote.run(move |state, bus| state.close(bus, id, CloseReason::Dismissed));
    }

    /// Tells the application of an action once the activation token is there, and dismisses the notification if it
    /// isn't resident. It is not closed before: some applications don't listen after that.
    pub fn begin_action(&self, id: u32, identifier: &str) -> PendingAction {
        self.remote.run(move |state, _| {
            if let Some(entry) = state.entries.get_mut(&id) {
                entry.pending_actions += 1;
            }
        });
        PendingAction(Some((self.remote.clone(), id, identifier.to_owned())))
    }

    pub fn send_inline_reply(&self, id: u32, text: &str) {
        let text = text.to_owned();
        self.remote.run(move |state, bus| state.reply(bus, id, &text));
    }

    /// Starts over, as when the shell is reloaded: sends all notifications again, or expires them.
    pub fn switch_generation(&self, send_again: bool) {
        self.remote.run(move |state, bus| {
            if send_again {
                for (id, entry) in &state.entries {
                    state.events.send(NotificationEvent::Notification {
                        id: *id,
                        notification: Box::new(entry.notification.clone()),
                        last_generation: true,
                    });
                }
            } else {
                for id in state.entries.keys().copied().collect::<Vec<_>>() {
                    state.remove(bus, id, CloseReason::Expired);
                }
            }
        });
    }
}

/// An action that waits for an activation token. It is sent without one if this is dropped.
pub struct PendingAction(Option<(Remote<Service>, u32, String)>);

impl PendingAction {
    pub fn complete(mut self, token: Option<&str>) {
        self.send(token);
    }

    fn send(&mut self, token: Option<&str>) {
        let Some((remote, id, identifier)) = self.0.take() else { return };
        let token = token.unwrap_or_default().to_owned();
        remote.run(move |state, bus| state.invoke(bus, id, &identifier, &token));
    }
}

impl Drop for PendingAction {
    fn drop(&mut self) {
        self.send(None);
    }
}

struct Entry {
    notification: Notification,
    pending_actions: u32,
    deferred_close: Option<CloseReason>,
}

struct Service {
    events: EventSender<NotificationEvent>,
    support: Support,
    version: String,
    entries: BTreeMap<u32, Entry>,
    next_id: u32,
}

impl State for Service {}

const XML: &str = r#"
    <method name="GetCapabilities">
      <arg name="capabilities" type="as" direction="out"/>
    </method>
    <method name="Notify">
      <arg name="appName" type="s" direction="in"/>
      <arg name="replacesId" type="u" direction="in"/>
      <arg name="appIcon" type="s" direction="in"/>
      <arg name="summary" type="s" direction="in"/>
      <arg name="body" type="s" direction="in"/>
      <arg name="actions" type="as" direction="in"/>
      <arg name="hints" type="a{sv}" direction="in"/>
      <arg name="expireTimeout" type="i" direction="in"/>
      <arg name="id" type="u" direction="out"/>
    </method>
    <method name="CloseNotification">
      <arg name="id" type="u" direction="in"/>
    </method>
    <method name="GetServerInformation">
      <arg name="name" type="s" direction="out"/>
      <arg name="vendor" type="s" direction="out"/>
      <arg name="version" type="s" direction="out"/>
      <arg name="specVersion" type="s" direction="out"/>
    </method>
    <signal name="NotificationClosed">
      <arg name="id" type="u"/>
      <arg name="reason" type="u"/>
    </signal>
    <signal name="ActionInvoked">
      <arg name="id" type="u"/>
      <arg name="actionKey" type="s"/>
    </signal>
    <signal name="NotificationReplied">
      <arg name="id" type="u"/>
      <arg name="replyText" type="s"/>
    </signal>
    <signal name="ActivationToken">
      <arg name="id" type="u"/>
      <arg name="activationToken" type="s"/>
    </signal>
  "#;

type NotifyArguments = (String, u32, String, String, String, Vec<String>, HashMap<String, Value>, i32);

impl Service {
    fn new(bus: &mut Bus<Self>, events: EventSender<NotificationEvent>, support: Support, version: String) -> Self {
        bus.export(
            PATH,
            Interface {
                name: SERVICE,
                xml: XML,
                methods: &[
                    ("GetCapabilities", ""),
                    ("Notify", "susssasa{sv}i"),
                    ("CloseNotification", "u"),
                    ("GetServerInformation", ""),
                ],
                call: Self::call,
                properties: &[],
                get: |_, _| Value::Bool(false),
            },
        );
        bus.watch_name(SERVICE, |state, bus, _, new| {
            if new.is_empty() {
                log!(
                    bus.logger,
                    NOTIFICATIONS,
                    Debug,
                    "Active notification server unregistered, attempting registration"
                );
                state.register(bus);
            }
        });
        // Applications keep the ids of an earlier server, which never told them that they are closed.
        let now = DateTime::now().secs().max(0);
        let state = Self { events, support, version, entries: BTreeMap::new(), next_id: now as u32 };
        state.register(bus);
        state
    }

    fn register(&self, bus: &mut Bus<Self>) {
        bus.request_name(SERVICE, |_, bus, registered| {
            if registered {
                log!(bus.logger, NOTIFICATIONS, Info, "Registered notification server with dbus.");
                return;
            }
            log!(
                bus.logger,
                NOTIFICATIONS,
                Warning,
                "Could not register notification server at org.freedesktop.Notifications, presumably because one is \
                 already registered."
            );
            log!(
                bus.logger,
                NOTIFICATIONS,
                Warning,
                "Registration will be attempted again if the active service is unregistered."
            );
        });
    }

    fn call(&mut self, bus: &mut Bus<Self>, member: &str, _: &Call, message: &rune_dbus::Message) -> Answer {
        match member {
            "GetCapabilities" => answer(&(self.support.capabilities(),)),
            "GetServerInformation" => answer(&("quickshell", "quickshell", self.version.as_str(), "1.2")),
            "CloseNotification" => match message.decode_body::<u32>() {
                Ok(id) => {
                    self.remove(bus, id, CloseReason::CloseRequested);
                    answer(&())
                }
                Err(error) => Answer::Error(error.into()),
            },
            _ => match message.decode_body::<NotifyArguments>() {
                Ok(arguments) => answer(&(self.notify(&bus.logger, arguments),)),
                Err(error) => Answer::Error(error.into()),
            },
        }
    }

    fn notify(&mut self, logger: &Logger, arguments: NotifyArguments) -> u32 {
        let replaces = arguments.1;
        let support = &self.support;
        if let Some(entry) = self.entries.get_mut(&replaces) {
            let new = read(logger, support, arguments, &entry.notification);
            for change in entry.notification.changes_to(&new) {
                self.events.send(NotificationEvent::Changed(replaces, change));
            }
            entry.notification = new;
            return replaces;
        }
        let notification = read(logger, support, arguments, &Notification::default());
        // 0 means that nothing is replaced. One that is still open was given out before the count began anew.
        while self.next_id == 0 || self.entries.contains_key(&self.next_id) {
            self.next_id = self.next_id.wrapping_add(1);
        }
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        self.events.send(NotificationEvent::Notification {
            id,
            notification: Box::new(notification.clone()),
            last_generation: false,
        });
        self.entries.insert(id, Entry { notification, pending_actions: 0, deferred_close: None });
        id
    }

    fn close(&mut self, bus: &mut Bus<Self>, id: u32, reason: CloseReason) {
        let Some(entry) = self.entries.get_mut(&id) else {
            log!(bus.logger, NOTIFICATIONS, Debug, "Notification {id} is already closed");
            return;
        };
        if entry.pending_actions > 0 {
            entry.deferred_close = Some(reason);
        } else {
            self.remove(bus, id, reason);
        }
    }

    fn remove(&mut self, bus: &mut Bus<Self>, id: u32, reason: CloseReason) {
        if self.entries.remove(&id).is_some() {
            self.events.send(NotificationEvent::Closed(id, reason));
            bus.emit(PATH, SERVICE, "NotificationClosed", &(id, reason as u32));
        }
    }

    fn invoke(&mut self, bus: &mut Bus<Self>, id: u32, identifier: &str, token: &str) {
        // The application still wants to know if it closed the notification meanwhile.
        if !token.is_empty() {
            bus.emit(PATH, SERVICE, "ActivationToken", &(id, token));
        }
        bus.emit(PATH, SERVICE, "ActionInvoked", &(id, identifier));
        let Some(entry) = self.entries.get_mut(&id) else { return };
        entry.pending_actions = entry.pending_actions.saturating_sub(1);
        if entry.pending_actions > 0 {
            return;
        }
        if let Some(reason) = entry.deferred_close.take() {
            self.remove(bus, id, reason);
        } else if !entry.notification.resident {
            self.remove(bus, id, CloseReason::Dismissed);
        }
    }

    fn reply(&mut self, bus: &mut Bus<Self>, id: u32, text: &str) {
        let problem = match self.entries.get(&id) {
            _ if !self.support.inline_reply => "Inline reply support disabled on server",
            None => "Cannot send reply to destroyed notification",
            Some(entry) if !entry.notification.has_inline_reply => {
                "Cannot send reply to notification without inline-reply action"
            }
            Some(entry) => {
                let resident = entry.notification.resident;
                bus.emit(PATH, SERVICE, "NotificationReplied", &(id, text));
                if !resident {
                    self.close(bus, id, CloseReason::Dismissed);
                }
                return;
            }
        };
        log!(bus.logger, NOTIFICATIONS, Critical, "{problem}");
    }
}

fn read(logger: &Logger, support: &Support, arguments: NotifyArguments, old: &Notification) -> Notification {
    let (app_name, _, app_icon, summary, body, actions, mut hints, expire_timeout) = arguments;

    // The pixels are large, and nobody wants them a second time.
    let pixels = ["image-data", "image_data", "icon_data"].map(|name| hints.remove(name));
    let hints: VariantMap = hints.into_iter().map(|(name, value)| (name, value.into())).collect();
    let flag = |name| hints.get(name).is_some_and(Variant::to_bool);
    let text = |name| hints.get(name).and_then(Variant::to_text);

    let image = pixels.into_iter().flatten().next().and_then(|value| {
        let image = image(value);
        if image.is_none() {
            log!(logger, NOTIFICATIONS, Warning, "Invalid notification image data");
        }
        image
    });
    let image = match image {
        Some(image) => NotificationImage::Pixels(Arc::new(image)),
        None if !hints.contains_key("image-path") && !hints.contains_key("image_path") => NotificationImage::None,
        None => {
            let name = if hints.contains_key("image-path") { "image-path" } else { "image_path" };
            let path = text(name).unwrap_or_default();
            NotificationImage::Url(if path.starts_with("file:") { path } else { crate::icons::icon_url(&path, "", "") })
        }
    };

    let mut notification = Notification {
        expire_timeout,
        app_name,
        app_icon,
        summary,
        body,
        urgency: hints
            .get("urgency")
            .and_then(Variant::to_int)
            .and_then(Urgency::from_number)
            .unwrap_or(Urgency::Normal),
        actions: Vec::new(),
        has_action_icons: flag("action-icons"),
        resident: flag("resident"),
        transient: flag("transient"),
        desktop_entry: text("desktop-entry").unwrap_or_default(),
        image,
        has_inline_reply: false,
        inline_reply_placeholder: String::new(),
        hints,
    };

    if actions.len() % 2 != 0 {
        let name = &notification.app_name;
        log!(logger, NOTIFICATIONS, Warning, "{name} sent an action set of an invalid length.");
        notification.actions = old.actions.clone();
        notification.has_inline_reply = old.has_inline_reply;
        notification.inline_reply_placeholder = old.inline_reply_placeholder.clone();
        return notification;
    }
    let mut actions = actions.into_iter();
    while let (Some(identifier), Some(text)) = (actions.next(), actions.next()) {
        if identifier != "inline-reply" || !support.inline_reply {
            notification.actions.push(Action { identifier, text });
        } else if notification.has_inline_reply {
            let name = &notification.app_name;
            log!(logger, NOTIFICATIONS, Warning, "{name} sent an action set with duplicate inline-reply actions.");
        } else {
            notification.has_inline_reply = true;
            notification.inline_reply_placeholder = text;
        }
    }
    notification
}

/// Reads `(iiibiiay)`: width, height, row stride, alpha, bits, channels and pixels.
fn image(value: Value) -> Option<Image> {
    let fields = value.as_struct()?;
    let [width, height, stride, alpha, bits, channels, data] = fields else { return None };
    let size = |value: &Value| usize::try_from(value.as_i32()?).ok();
    let (width, height, stride) = (size(width)?, size(height)?, size(stride)?);
    let channels_wanted = if alpha.as_bool()? { 4 } else { 3 };
    if width == 0 || height == 0 || bits.as_i32()? != 8 || size(channels)? != channels_wanted {
        return None;
    }
    let data = data.as_bytes()?;
    let row = width.checked_mul(channels_wanted)?;
    // GdkPixbuf leaves the padding of the last row out.
    let needed = stride.checked_mul(height - 1)?.checked_add(row)?;
    if stride < row || data.len() < needed {
        return None;
    }
    let pixels = data
        .chunks(stride)
        .take(height)
        .flat_map(|line| line[..row].chunks_exact(channels_wanted))
        .map(|pixel| [pixel[0], pixel[1], pixel[2], pixel.get(3).copied().unwrap_or(255)])
        .collect();
    Some(Image { width: width as u32, height: height as u32, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixmap(width: i32, height: i32, stride: i32, alpha: bool, channels: i32, bytes: usize) -> Option<Image> {
        image(Value::Struct(vec![
            width.into(),
            height.into(),
            stride.into(),
            alpha.into(),
            8.into(),
            channels.into(),
            (0..bytes).map(|i| i as u8).collect::<Vec<_>>().into(),
        ]))
    }

    #[test]
    fn images() {
        let image = pixmap(2, 2, 8, false, 3, 14).unwrap();
        assert_eq!(image.pixels, [[0, 1, 2, 255], [3, 4, 5, 255], [8, 9, 10, 255], [11, 12, 13, 255]]);
        assert_eq!(pixmap(1, 2, 4, true, 4, 8).unwrap().pixels, [[0, 1, 2, 3], [4, 5, 6, 7]]);
        assert!(pixmap(2, 2, 8, false, 3, 13).is_none(), "too short");
        assert!(pixmap(2, 2, 5, false, 3, 100).is_none(), "rows overlap");
        assert!(pixmap(2, 2, 8, true, 3, 100).is_none(), "alpha without its channel");
        assert!(pixmap(-1, 2, 8, false, 3, 100).is_none());
        assert!(pixmap(i32::MAX, i32::MAX, i32::MAX, true, 4, 100).is_none());
        assert!(super::image(Value::Bool(true)).is_none());
    }
}
