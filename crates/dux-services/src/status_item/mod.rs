//! A tray icon of our own, with its menu, for whoever shows the desktop's tray.

mod menu;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;

use rune_dbus::{Message, ObjectPath, Signature};

use crate::dbus::{self, Answer, Bus, BusKind, Interface, Remote, State, Target, Value, answer, error_text};
use crate::env::Env;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::service::{EventSender, Waker, channel};
use menu::Menu;
pub use menu::MenuNode;

const ITEM: Category = Category::new("dux.statusitem", Level::Warning);

const INTERFACE: &str = "org.kde.StatusNotifierItem";
const PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
/// What KDE's items say that have no menu.
const NO_MENU_PATH: &str = "/NO_DBUSMENU";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

const XML: &str = r#"
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="WindowId" type="i" access="read"/>
    <property name="IconThemePath" type="s" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconPixmap" type="a(iiay)" access="read"/>
    <property name="OverlayIconName" type="s" access="read"/>
    <property name="OverlayIconPixmap" type="a(iiay)" access="read"/>
    <property name="AttentionIconName" type="s" access="read"/>
    <property name="AttentionIconPixmap" type="a(iiay)" access="read"/>
    <property name="AttentionMovieName" type="s" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
    <method name="ContextMenu">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Activate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="SecondaryActivate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Scroll">
      <arg name="delta" type="i" direction="in"/>
      <arg name="orientation" type="s" direction="in"/>
    </method>
    <method name="ProvideXdgActivationToken">
      <arg name="token" type="s" direction="in"/>
    </method>
    <signal name="NewTitle"/>
    <signal name="NewIcon"/>
    <signal name="NewAttentionIcon"/>
    <signal name="NewOverlayIcon"/>
    <signal name="NewMenu"/>
    <signal name="NewToolTip"/>
    <signal name="NewStatus">
      <arg name="status" type="s"/>
    </signal>
  "#;

/// Straight ARGB, a pixel's alpha first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub argb: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StatusItemSpec {
    /// The application's name, by which trays remember the icon.
    pub id: String,
    pub title: String,
    pub tooltip: String,
    pub icon: Option<Picture>,
    pub menu: Vec<MenuNode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusItemEvent {
    Activated,
    MiddleClicked,
    MenuRequested,
    /// The [`MenuNode::id`] of what was clicked.
    Chosen(u64),
    /// Lets the window that the next event opens take the focus.
    ActivationToken(String),
}

/// Shows until it is dropped.
pub struct StatusItem {
    remote: Remote<Item>,
    events: Receiver<StatusItemEvent>,
}

impl StatusItem {
    pub fn new(spec: StatusItemSpec, env: &Env, logger: &Logger, waker: Waker) -> Self {
        let (sender, events) = channel(waker);
        let init = move |bus: &mut Bus<Item>| Item::new(bus, spec, sender);
        let remote = dbus::spawn("status-item", BusKind::Session, env, logger, init, |logger| {
            log!(logger, ITEM, Warning, "No tray icon without a session bus");
        });
        Self { remote, events }
    }

    pub fn set(&self, spec: StatusItemSpec) {
        self.remote.run(move |item, bus| item.set(bus, spec));
    }

    pub fn drain(&self) -> impl Iterator<Item = StatusItemEvent> + '_ {
        self.events.try_iter()
    }
}

struct Item {
    spec: StatusItemSpec,
    menu: Menu,
    events: EventSender<StatusItemEvent>,
}

impl State for Item {}

impl Item {
    fn new(bus: &mut Bus<Self>, spec: StatusItemSpec, events: EventSender<StatusItemEvent>) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let name = format!("{INTERFACE}-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        bus.export(
            PATH,
            Interface {
                name: INTERFACE,
                xml: XML,
                methods: &[
                    ("ContextMenu", "ii"),
                    ("Activate", "ii"),
                    ("SecondaryActivate", "ii"),
                    ("Scroll", "is"),
                    ("ProvideXdgActivationToken", "s"),
                ],
                call: |item, _, member, _, message| item.called(member, message),
                properties: &[
                    "Category",
                    "Id",
                    "Title",
                    "Status",
                    "WindowId",
                    "IconThemePath",
                    "Menu",
                    "ItemIsMenu",
                    "IconName",
                    "IconPixmap",
                    "OverlayIconName",
                    "OverlayIconPixmap",
                    "AttentionIconName",
                    "AttentionIconPixmap",
                    "AttentionMovieName",
                    "ToolTip",
                ],
                get: Self::property,
            },
        );
        bus.export(MENU_PATH, menu::interface());
        bus.request_name(&name.clone(), move |_, bus, _| {
            bus.follow_name(
                WATCHER,
                |_, bus| log!(bus.logger, ITEM, Debug, "Nobody shows tray icons yet"),
                move |_, bus, there| {
                    if there {
                        register(bus, &name);
                    }
                },
            );
        });
        let menu = Menu::new(&spec.menu);
        Self { spec, menu, events }
    }

    fn set(&mut self, bus: &mut Bus<Self>, spec: StatusItemSpec) {
        let old = std::mem::replace(&mut self.spec, spec);
        let new = &self.spec;
        for (changed, signal) in [
            (old.title != new.title, "NewTitle"),
            (old.icon != new.icon, "NewIcon"),
            (old.tooltip != new.tooltip, "NewToolTip"),
            (old.menu.is_empty() != new.menu.is_empty(), "NewMenu"),
        ] {
            if changed {
                bus.emit(PATH, INTERFACE, signal, &());
            }
        }
        if old.menu != new.menu {
            self.menu.set(&new.menu);
            menu::changed(bus, self.menu.revision());
        }
    }

    fn property(&self, name: &str) -> Value {
        let text = |text: &str| Value::Str(text.to_owned());
        match name {
            "Category" => text("ApplicationStatus"),
            "Id" => text(&self.spec.id),
            "Title" => text(&self.spec.title),
            "Status" => text("Active"),
            "WindowId" => Value::I32(0),
            "Menu" => {
                let path = if self.spec.menu.is_empty() { NO_MENU_PATH } else { MENU_PATH };
                Value::ObjectPath(ObjectPath::new(path).expect("a path"))
            }
            "ItemIsMenu" => Value::Bool(false),
            "IconPixmap" => pictures(self.spec.icon.as_ref()),
            "OverlayIconPixmap" | "AttentionIconPixmap" => pictures(None),
            "ToolTip" => Value::Struct(vec![text(""), pictures(None), text(&self.spec.tooltip), text("")]),
            _ => text(""),
        }
    }

    fn called(&mut self, member: &str, message: &Message) -> Answer {
        let event = match member {
            "Activate" => StatusItemEvent::Activated,
            "SecondaryActivate" => StatusItemEvent::MiddleClicked,
            "ContextMenu" => StatusItemEvent::MenuRequested,
            "ProvideXdgActivationToken" => match message.decode_body::<String>() {
                Ok(token) => StatusItemEvent::ActivationToken(token),
                Err(error) => return Answer::Error(error.into()),
            },
            _ => return answer(&()),
        };
        self.events.send(event);
        answer(&())
    }
}

fn register(bus: &mut Bus<Item>, name: &str) {
    let watcher = Target::new(WATCHER, WATCHER_PATH, WATCHER);
    bus.call_for::<_, ()>(&watcher, "RegisterStatusNotifierItem", &(name,), |_, bus, done| {
        if let Err(error) = done {
            log!(bus.logger, ITEM, Warning, "The tray refused the icon: {}", error_text(&error));
        }
    });
}

fn pictures(picture: Option<&Picture>) -> Value {
    let one = |p: &Picture| {
        Value::Struct(vec![Value::I32(p.width as i32), Value::I32(p.height as i32), Value::Bytes(p.argb.clone())])
    };
    Value::Array(Signature::new("(iiay)").expect("a signature"), picture.map(one).into_iter().collect())
}
