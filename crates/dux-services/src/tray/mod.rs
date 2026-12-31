//! The system tray: the items that applications put there and their menus.
//!
//! Ported from src/services/status_notifier/{host,item,dbus_item_types,qml}.cpp of dux-qt-runtime (LGPL-3.0-only).

mod menu;
mod watcher;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

pub use menu::{ButtonType, CheckState, MenuEntry, MenuEntryChange, MenuIcon};
use rune_dbus::fdo;

use self::menu::Menu;
use self::watcher::Watcher;
use crate::dbus::{
    Bus, BusKind, Prop, Props, PropsEvent, Remote, SignalRule, State, SubscriptionId, Target, Value, error_text,
    is_error, optional, required, spawn,
};
use crate::env::Env;
use crate::icons::icon_url;
use crate::log;
use crate::log::{Category as LogCategory, Level, Logger};
use crate::pictures::Picture;
use crate::qt::time::DateTime;
use crate::quantizer::Image;
use crate::service::{EventSender, Waker, channel, named_enum, observed};

const HOST: LogCategory = LogCategory::new("quickshell.service.sni.host", Level::Warning);
const ITEM: LogCategory = LogCategory::new("quickshell.service.sni.item", Level::Warning);

const ITEM_INTERFACE: &str = "org.kde.StatusNotifierItem";

named_enum! {
    pub enum Status: u8 {
        /// It has nothing to say, and may be hidden.
        Passive = 0 => "Passive",
        Active = 1 => "Active",
        NeedsAttention = 2 => "NeedsAttention",
    }
}

named_enum! {
    pub enum Category: u8 {
        Hardware = 0 => "Hardware",
        SystemServices = 1 => "SystemServices",
        ApplicationStatus = 2 => "ApplicationStatus",
        Communications = 3 => "Communications",
    }
}

/// A picture to draw an icon from.
#[derive(Clone, Debug, PartialEq)]
pub enum IconSource {
    /// An icon of the theme.
    Url(String),
    /// The same in several sizes, never empty.
    Pixmaps(Arc<Vec<Image>>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TrayIcon {
    None,
    Url(String),
    /// To be drawn at the size it is shown in, and the second picture over the first.
    Drawn(IconSource, Option<IconSource>),
}

/// The pixmap to scale to a size: the smallest that covers it, or else the largest.
pub fn closest_pixmap(pixmaps: &[Image], width: u32, height: u32) -> Option<&Image> {
    let area = |pixmap: &Image| u64::from(pixmap.width) * u64::from(pixmap.height);
    let covers = |pixmap: &&Image| pixmap.width >= width && pixmap.height >= height;
    // The first of equal ones.
    pixmaps
        .iter()
        .filter(covers)
        .min_by_key(|pixmap| area(pixmap))
        .or_else(|| pixmaps.iter().rev().max_by_key(|pixmap| area(pixmap)))
}

/// Draws a [`TrayIcon::Drawn`] at a size in pixels. `theme` draws the icon of a URL at most that large. Pixmaps are
/// stretched to the size, as Qt does. None if there is nothing to draw.
pub fn draw_icon(
    base: &IconSource,
    overlay: Option<&IconSource>,
    (width, height): (u32, u32),
    theme: &dyn Fn(&str, u32, u32) -> Option<Picture>,
) -> Option<Picture> {
    let picture = |source: &IconSource, width, height| match source {
        IconSource::Url(url) => theme(url, width, height),
        IconSource::Pixmaps(pixmaps) => {
            closest_pixmap(pixmaps, width, height).map(|pixmap| Picture::from(pixmap).scaled(width, height))
        }
    };
    let mut icon = picture(base, width, height)?;
    if let Some(overlay) = overlay.and_then(|overlay| picture(overlay, icon.width, icon.height)) {
        icon.draw(&overlay);
    }
    Some(icon)
}

observed! {
    pub struct TrayItem / TrayItemChange {
        id / Id: String = String::new(),
        title / Title: String = String::new(),
        status / Status: Status = Status::Passive,
        category / Category: Category = Category::Hardware,
        icon / Icon: TrayIcon = TrayIcon::None,
        tooltip_title / TooltipTitle: String = String::new(),
        tooltip_description / TooltipDescription: String = String::new(),
        has_menu / HasMenu: bool = false,
        /// It does nothing when activated.
        only_menu / OnlyMenu: bool = false,
    }
}

impl TrayItem {
    /// Where the C++ runtime puts a new item among those that are shown.
    pub fn insert_position(&self, items: &[&TrayItem]) -> usize {
        let before =
            |other: &TrayItem| self.category < other.category || self.id.to_lowercase() >= other.id.to_lowercase();
        items.iter().take_while(|item| before(item)).count()
    }
}

/// Items go by their address: the name of their application on the bus and their object path.
#[derive(Clone, Debug, PartialEq)]
pub enum TrayEvent {
    ItemAdded(String, Box<TrayItem>),
    ItemRemoved(String),
    ItemChanged(String, TrayItemChange),
    /// The entries of a menu that was asked for follow it, with children before their parents. Entry 0 is the menu.
    MenuAdded(String),
    /// The menu is gone with all its entries.
    MenuRemoved(String),
    EntryAdded(String, i32, Box<MenuEntry>),
    EntryRemoved(String, i32),
    EntryChanged(String, i32, MenuEntryChange),
    /// The application answered with the layout from this entry on, whether or not it changed.
    LayoutUpdated(String, i32),
}

/// The service, until dropped.
pub struct Tray {
    remote: Remote<Service>,
    events: Receiver<TrayEvent>,
}

impl Tray {
    pub fn start(env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let remote = spawn(
            "dux-tray",
            BusKind::Session,
            env,
            logger,
            |bus| Service::new(bus, sender),
            |logger| {
                log!(logger, HOST, Warning, "Could not connect to DBus. StatusNotifier service will not work.");
            },
        );
        Self { remote, events }
    }

    pub fn drain(&self) -> impl Iterator<Item = TrayEvent> {
        self.events.try_iter()
    }

    fn item(&self, item: &str, command: impl FnOnce(&mut Item, &mut Bus<Service>) + Send + 'static) {
        let item = item.to_owned();
        self.remote.run(move |state, bus| {
            if let Some(item) = state.items.get_mut(&item) {
                command(item, bus);
            }
        });
    }

    /// What a left click does. The token lets the application take the focus.
    pub fn activate(&self, item: &str, token: Option<&str>) {
        let token = token.unwrap_or_default().to_owned();
        self.item(item, move |item, bus| {
            if token.is_empty() {
                item.call(bus, "Activate");
                return;
            }
            let address = item.address.clone();
            bus.call(&item.props.target, "ProvideXdgActivationToken", &(token,), move |state, bus, reply| {
                if let Err(error) = reply
                    && !is_error(&error, fdo::ERR_UNKNOWN_METHOD)
                {
                    log!(bus.logger, ITEM, Warning, "Error providing activation token: {}", error_text(&error));
                }
                if let Some(item) = state.items.get(&address) {
                    item.call(bus, "Activate");
                }
            });
        });
    }

    /// What a middle click does.
    pub fn secondary_activate(&self, item: &str) {
        self.item(item, |item, bus| item.call(bus, "SecondaryActivate"));
    }

    pub fn scroll(&self, item: &str, delta: i32, horizontal: bool) {
        self.item(item, move |item, bus| {
            let orientation = if horizontal { "horizontal" } else { "vertical" };
            bus.call(&item.props.target, "Scroll", &(delta, orientation), |_, bus, reply| {
                if let Err(error) = reply {
                    log!(bus.logger, ITEM, Debug, "Error scrolling: {}", error_text(&error));
                }
            });
        });
    }

    /// Loads the menu of an item and keeps it, until it was closed as often as it was opened. Opening it again loads
    /// it anew, for applications that don't tell what changes in it.
    pub fn open_menu(&self, item: &str) {
        self.item(item, |item, bus| {
            item.menu_uses += 1;
            if let Some(menu) = &item.menu {
                menu.load_layout(bus, 0);
            }
        });
    }

    pub fn close_menu(&self, item: &str) {
        self.item(item, |item, _| item.menu_uses = item.menu_uses.saturating_sub(1));
    }

    fn menu(&self, item: &str, command: impl FnOnce(&mut Menu, &mut Bus<Service>) + Send + 'static) {
        self.item(item, |item, bus| {
            if let Some(menu) = &mut item.menu {
                command(menu, bus);
            }
        });
    }

    /// Loads an entry and those below it again.
    pub fn update_layout(&self, item: &str, entry: i32) {
        self.menu(item, move |menu, bus| menu.load_layout(bus, entry));
    }

    /// Tells the application that a submenu is shown.
    pub fn entry_opened(&self, item: &str, entry: i32) {
        self.menu(item, move |menu, bus| menu.send_event(bus, entry, "opened"));
    }

    pub fn entry_closed(&self, item: &str, entry: i32) {
        self.menu(item, move |menu, bus| menu.send_event(bus, entry, "closed"));
    }

    pub fn entry_triggered(&self, item: &str, entry: i32) {
        self.menu(item, move |menu, bus| menu.send_event(bus, entry, "clicked"));
    }
}

const PROPERTIES: &[Prop] = &[
    required("Id", "s"),
    required("Title", "s"),
    required("Status", "s").checked(|value| value.as_str().and_then(Status::from_name).is_some()),
    optional("Category", "s").checked(|value| value.as_str().and_then(Category::from_name).is_some()),
    optional("IconThemePath", "s"),
    optional("IconName", "s"),
    optional("IconPixmap", "a(iiay)"),
    optional("OverlayIconName", "s"),
    optional("OverlayIconPixmap", "a(iiay)"),
    optional("AttentionIconName", "s"),
    optional("AttentionIconPixmap", "a(iiay)"),
    optional("ToolTip", "(sa(iiay)ss)"),
    optional("ItemIsMenu", "b"),
    optional("Menu", "o"),
];

/// Which properties to read again when an item says that one of these changed.
const SIGNALS: &[(&str, &[&str])] = &[
    ("NewTitle", &["Title"]),
    ("NewIcon", &["IconName", "IconPixmap", "IconThemePath"]),
    ("NewOverlayIcon", &["OverlayIconName", "OverlayIconPixmap", "IconThemePath"]),
    ("NewAttentionIcon", &["AttentionIconName", "AttentionIconPixmap", "IconThemePath"]),
    ("NewToolTip", &["ToolTip"]),
];

/// Reads `a(iiay)`: ARGB, the most significant byte first. Those that make no sense are left out.
fn pixmaps(value: &Value) -> Vec<Image> {
    let pixmap = |value: &Value| {
        let [width, height, data] = value.as_struct()? else { return None };
        let (width, height) = (u32::try_from(width.as_i32()?).ok()?, u32::try_from(height.as_i32()?).ok()?);
        let count = usize::try_from(u64::from(width) * u64::from(height)).ok().filter(|count| *count != 0)?;
        let data = data.as_bytes()?.get(..count.checked_mul(4)?)?;
        let pixels = data.as_chunks::<4>().0.iter().map(|p| [p[1], p[2], p[3], p[0]]).collect();
        Some(Image { width, height, pixels })
    };
    value.as_array().map(|(_, items)| items.iter().filter_map(pixmap).collect()).unwrap_or_default()
}

#[derive(Default)]
struct PixmapCache {
    pixmaps: Arc<Vec<Image>>,
}

impl PixmapCache {
    fn update(&mut self, value: Option<Value>) {
        let Some(value) = value else { return };
        let images = pixmaps(&value);
        if *self.pixmaps != images {
            self.pixmaps = Arc::new(images);
        }
    }

    fn source(&self) -> Option<IconSource> {
        (!self.pixmaps.is_empty()).then(|| IconSource::Pixmaps(self.pixmaps.clone()))
    }
}

struct Item {
    address: String,
    props: Props<Service>,
    signals: Vec<SubscriptionId>,
    icon: PixmapCache,
    overlay: PixmapCache,
    attention: PixmapCache,
    known: TrayItem,
    announced: bool,
    menu: Option<Menu>,
    menu_uses: u32,
}

impl Item {
    fn new(bus: &mut Bus<Service>, address: &str) -> Self {
        // Nobody agrees on what an address is, so either part may be missing.
        let (service, path) = match address.find('/') {
            Some(index) => address.split_at(index),
            None => (address, "/StatusNotifierItem"),
        };
        let target = Target::new(service, path, ITEM_INTERFACE);
        let mut signals: Vec<_> = SIGNALS
            .iter()
            .map(|(signal, properties)| {
                let key = address.to_owned();
                bus.subscribe(SignalRule::of(&target, signal), move |state, bus, _| {
                    let Some(item) = state.items.get(&key) else { return };
                    for property in *properties {
                        if *property != "IconThemePath" || item.props.exists(property) {
                            item.props.read(bus, property);
                        }
                    }
                })
            })
            .collect();
        let key = address.to_owned();
        signals.push(bus.subscribe(SignalRule::of(&target, "NewStatus"), move |state, bus, message| {
            let Some(item) = state.items.get_mut(&key) else { return };
            let value = Value::from(message.decode_body::<String>().unwrap_or_default());
            if value.as_str().and_then(Status::from_name).is_some() {
                item.props.put("Status", value);
            } else {
                log!(bus.logger, ITEM, Warning, "Received invalid status update for {key} {value:?}");
            }
        }));
        let key = address.to_owned();
        let failed = address.to_owned();
        let props = Props::follow(
            bus,
            target,
            PROPERTIES,
            move |state| state.items.get_mut(&key).map(|item| &mut item.props),
            move |state, bus, event| {
                let ready = state.items.get(&failed).is_some_and(|item| item.props.is_ready());
                if event != PropsEvent::Failed || ready {
                    return;
                }
                // It is not shown: it is almost certainly broken.
                log!(bus.logger, ITEM, Warning, "Failed to load tray item {failed}");
                if !state.watcher.is_registered() {
                    log!(
                        bus.logger,
                        ITEM,
                        Warning,
                        "Another StatusNotifier host seems to be running. Please disable it and check that the \
                         problem persists before reporting an issue."
                    );
                }
            },
        );
        Self {
            address: address.to_owned(),
            props,
            signals,
            icon: PixmapCache::default(),
            overlay: PixmapCache::default(),
            attention: PixmapCache::default(),
            known: TrayItem::default(),
            announced: false,
            menu: None,
            menu_uses: 0,
        }
    }

    fn close(mut self, bus: &mut Bus<Service>, events: &EventSender<TrayEvent>) {
        self.drop_menu(bus, events);
        for signal in self.signals {
            bus.unsubscribe(signal);
        }
        self.props.close(bus);
        if self.announced {
            events.send(TrayEvent::ItemRemoved(self.address));
        }
    }

    /// Activates the item at a position that no application looks at.
    fn call(&self, bus: &mut Bus<Service>, method: &'static str) {
        let target = self.props.target.clone();
        bus.call(&self.props.target, method, &(0i32, 0i32), move |_, bus, reply| match reply {
            Err(error) if is_error(&error, fdo::ERR_UNKNOWN_METHOD) => {
                let service = &target.service;
                log!(
                    bus.logger,
                    ITEM,
                    Debug,
                    "Tried to call {method} method of StatusNotifierItem {service} but it does not exist."
                );
            }
            Err(error) => {
                let service = &target.service;
                log!(bus.logger, ITEM, Warning, "Error calling {method} method of StatusNotifierItem {service}");
                log!(bus.logger, ITEM, Warning, "{}", error_text(&error));
            }
            Ok(_) => {}
        });
    }

    fn menu_path(&self) -> Option<String> {
        // KDE knows this name for no menu.
        Some(self.props.path("Menu")).filter(|path| !path.is_empty() && path != "/NO_DBUSMENU")
    }

    /// Has the menu loaded if someone uses it. It is dropped in `settle` otherwise, which has to tell.
    fn update_menu(&mut self, bus: &mut Bus<Service>) {
        if self.menu_uses > 0
            && self.menu.is_none()
            && let Some(path) = self.menu_path()
        {
            self.menu = Some(Menu::new(bus, &self.address, &self.props.target.service, &path));
        }
    }

    fn drop_menu(&mut self, bus: &mut Bus<Service>, events: &EventSender<TrayEvent>) {
        if let Some(menu) = self.menu.take()
            && menu.close(bus)
        {
            events.send(TrayEvent::MenuRemoved(self.address.clone()));
        }
    }

    fn read(&mut self) -> TrayItem {
        self.icon.update(self.props.take("IconPixmap"));
        self.overlay.update(self.props.take("OverlayIconPixmap"));
        self.attention.update(self.props.take("AttentionIconPixmap"));
        let tooltip = self.props.take("ToolTip");
        let props = &self.props;
        let path = props.str("IconThemePath");
        let url = |name| Some(props.str(name)).filter(|name| !name.is_empty()).map(|name| icon_url(&name, &path, ""));

        let status = props.get("Status").and_then(Value::as_str).and_then(Status::from_name).unwrap_or(Status::Passive);
        let icon = if status == Status::NeedsAttention {
            match url("AttentionIconName") {
                Some(url) => TrayIcon::Url(url),
                None => match self.attention.source().or_else(|| self.icon.source()) {
                    Some(source) => TrayIcon::Drawn(source, None),
                    None => TrayIcon::None,
                },
            }
        } else {
            let named_overlay = url("OverlayIconName");
            let overlay = || named_overlay.clone().map(IconSource::Url).or_else(|| self.overlay.source());
            match (url("IconName"), self.icon.source()) {
                (Some(url), _) if named_overlay.is_none() => TrayIcon::Url(url),
                (Some(url), _) => TrayIcon::Drawn(IconSource::Url(url), overlay()),
                (None, Some(source)) => TrayIcon::Drawn(source, overlay()),
                (None, None) => TrayIcon::None,
            }
        };
        let (title, description) = match tooltip.as_ref().and_then(Value::as_struct) {
            Some([_, _, title, description]) => {
                (title.as_str().unwrap_or_default(), description.as_str().unwrap_or_default())
            }
            _ => (self.known.tooltip_title.as_str(), self.known.tooltip_description.as_str()),
        };
        let category = props.get("Category").and_then(Value::as_str).and_then(Category::from_name);
        TrayItem {
            id: props.str("Id"),
            title: props.str("Title"),
            status,
            category: category.unwrap_or(Category::Hardware),
            icon,
            tooltip_title: title.to_owned(),
            tooltip_description: description.to_owned(),
            has_menu: self.menu_path().is_some(),
            only_menu: props.bool("ItemIsMenu"),
        }
    }
}

struct Service {
    events: EventSender<TrayEvent>,
    watcher: Watcher,
    items: BTreeMap<String, Item>,
}

impl Service {
    fn new(bus: &mut Bus<Self>, events: EventSender<TrayEvent>) -> Self {
        // There has to be a watcher, and it may as well be ours.
        let watcher = Watcher::new(bus);
        let target = Target::new(watcher::SERVICE, watcher::PATH, watcher::SERVICE);
        bus.subscribe(SignalRule::of(&target, "StatusNotifierItemRegistered"), |state, bus, message| {
            if let Ok(item) = message.decode_body::<String>() {
                state.add(bus, &item);
            }
        });
        bus.subscribe(SignalRule::of(&target, "StatusNotifierItemUnregistered"), |state, bus, message| {
            if let Ok(item) = message.decode_body::<String>() {
                state.remove(bus, &item);
            }
        });
        let now = DateTime::now().0.max(0);
        let host = format!("org.kde.StatusNotifierHost-{}-{now}", std::process::id());
        bus.request_name(&host.clone(), |_, bus, registered| {
            if !registered {
                log!(
                    bus.logger,
                    HOST,
                    Warning,
                    "Could not register StatusNotifierHost object with DBus. StatusNotifer service will not work."
                );
                return;
            }
            bus.follow_name(
                watcher::SERVICE,
                |_, _| {},
                move |state, bus, running| {
                    if running {
                        state.connect(bus, &host);
                    } else {
                        for item in std::mem::take(&mut state.items).into_values() {
                            item.close(bus, &state.events);
                        }
                    }
                },
            );
        });
        Self { events, watcher, items: BTreeMap::new() }
    }

    fn connect(&self, bus: &mut Bus<Self>, host: &str) {
        let target = Target::new(watcher::SERVICE, watcher::PATH, watcher::SERVICE);
        bus.call(&target, "RegisterStatusNotifierHost", &(host,), |_, _, _| {});
        bus.get_property(&target, "RegisteredStatusNotifierItems", |state, bus, reply| match reply {
            Ok(items) => {
                for item in Vec::<String>::try_from(items).unwrap_or_default() {
                    state.add(bus, &item);
                }
            }
            Err(error) => {
                log!(
                    bus.logger,
                    HOST,
                    Warning,
                    "Error reading \"RegisteredStatusNotifierItems\" property of watcher {}",
                    watcher::SERVICE
                );
                log!(bus.logger, HOST, Warning, "{}", error_text(&error));
            }
        });
    }

    fn add(&mut self, bus: &mut Bus<Self>, address: &str) {
        if !self.items.contains_key(address) {
            log!(bus.logger, HOST, Debug, "Registering StatusNotifierItem {address} to host");
            self.items.insert(address.to_owned(), Item::new(bus, address));
        }
    }

    fn remove(&mut self, bus: &mut Bus<Self>, address: &str) {
        match self.items.remove(address) {
            Some(item) => item.close(bus, &self.events),
            None => {
                log!(bus.logger, HOST, Warning, "Ignoring unregistration for missing StatusNotifierItem at {address}");
            }
        }
    }
}

impl State for Service {
    fn settle(&mut self, bus: &mut Bus<Self>) {
        for (address, item) in &mut self.items {
            if !item.props.is_ready() {
                continue;
            }
            let state = item.read();
            if item.announced {
                for change in item.known.changes_to(&state) {
                    self.events.send(TrayEvent::ItemChanged(address.clone(), change));
                }
            } else {
                item.announced = true;
                self.events.send(TrayEvent::ItemAdded(address.clone(), Box::new(state.clone())));
            }
            item.known = state;

            let path = item.menu_path();
            let stale =
                item.menu.as_ref().is_some_and(|menu| item.menu_uses == 0 || Some(menu.path()) != path.as_deref());
            if stale {
                item.drop_menu(bus, &self.events);
            }
            item.update_menu(bus);
            if let Some(menu) = &mut item.menu {
                menu.settle(address, &self.events);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> Image {
        Image { width, height, pixels: Vec::new() }
    }

    #[test]
    fn closest_pixmaps() {
        let sizes = [image(16, 16), image(48, 48), image(32, 32), image(64, 8)];
        let closest = |width, height| closest_pixmap(&sizes, width, height).map(|p| (p.width, p.height));
        assert_eq!(closest(10, 10), Some((16, 16)));
        assert_eq!(closest(17, 17), Some((32, 32)));
        assert_eq!(closest(60, 4), Some((64, 8)));
        assert_eq!(closest(100, 100), Some((48, 48)));
        assert_eq!(closest_pixmap(&[], 1, 1), None);
    }

    #[test]
    fn draws_icons() {
        let pixmaps = |sizes: &[u32], pixel| {
            let image = |&size: &u32| Image { width: size, height: size, pixels: vec![pixel; (size * size) as usize] };
            IconSource::Pixmaps(Arc::new(sizes.iter().map(image).collect()))
        };
        let theme = |url: &str, width: u32, height: u32| {
            // A raster icon of 2 by 1, which isn't enlarged.
            let (width, height) = (width.min(2), height.min(1));
            (url == "red").then(|| Picture { width, height, rgba: [255, 0, 0, 255].repeat((width * height) as usize) })
        };
        let draw = |base: &IconSource, overlay: Option<&IconSource>| {
            let icon = draw_icon(base, overlay, (4, 4), &theme)?;
            Some((icon.width, icon.height, <[u8; 4]>::try_from(&icon.rgba[..4]).unwrap()))
        };
        let [red, gone] = ["red", "gone"].map(|url| IconSource::Url(url.into()));
        let green = pixmaps(&[1, 8], [0, 255, 0, 255]);
        let faint = pixmaps(&[16], [0, 0, 255, 51]);
        assert_eq!(draw(&green, None), Some((4, 4, [0, 255, 0, 255])));
        assert_eq!(draw(&green, Some(&faint)), Some((4, 4, [0, 204, 51, 255])));
        assert_eq!(draw(&red, Some(&faint)), Some((2, 1, [204, 0, 51, 255])));
        assert_eq!(draw(&green, Some(&red)), Some((4, 4, [255, 0, 0, 255])));
        assert_eq!(draw(&green, Some(&gone)), Some((4, 4, [0, 255, 0, 255])));
        assert_eq!(draw(&gone, Some(&green)), None);
    }

    #[test]
    fn absent_updates_keep_pixmaps_and_empty_arrays_clear_them() {
        let array = |items| Value::Array(rune_dbus::Signature::from_static("(iiay)"), items);
        let icon = || array(vec![Value::Struct(vec![1.into(), 1.into(), vec![255u8, 1, 2, 3].into()])]);
        let mut cache = PixmapCache::default();
        cache.update(Some(icon()));
        let pixels = Arc::downgrade(&cache.pixmaps);
        cache.update(None);
        assert!(cache.source().is_some());
        cache.update(Some(icon()));
        assert!(pixels.upgrade().is_some());
        cache.update(Some(array(vec![])));
        assert!(cache.source().is_none());
        assert!(pixels.upgrade().is_none());
    }

    #[test]
    fn invalid_pixmaps_are_left_out() {
        let pixmap = |width: i32, height: i32, bytes: usize| {
            Value::Struct(vec![width.into(), height.into(), (0..bytes).map(|b| b as u8).collect::<Vec<_>>().into()])
        };
        let all = [pixmap(1, 2, 8), pixmap(2, 2, 15), pixmap(0, 1, 8), pixmap(-1, 1, 8), pixmap(i32::MAX, i32::MAX, 8)];
        let read = pixmaps(&Value::Array(rune_dbus::Signature::from_static("(iiay)"), all.to_vec()));
        assert_eq!(read, [Image { width: 1, height: 2, pixels: vec![[1, 2, 3, 0], [5, 6, 7, 4]] }]);
    }
}
