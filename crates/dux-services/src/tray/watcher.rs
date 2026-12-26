//! The registry of tray items and of those who show them. The desktop has one, and we are it if nobody else is.
//!
//! Ported from src/services/status_notifier/watcher.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::HashMap;

use rune_dbus::Message;

use super::Service;
use crate::dbus::{Answer, Bus, Call, Interface, SubscriptionId, Value, answer};
use crate::log;
use crate::log::{Category, Level};

const WATCHER: Category = Category::new("quickshell.service.sni.watcher", Level::Warning);

pub(super) const SERVICE: &str = "org.kde.StatusNotifierWatcher";
pub(super) const PATH: &str = "/StatusNotifierWatcher";

const XML: &str = r#"
    <property name="ProtocolVersion" type="i" access="read"/>
    <property name="RegisteredStatusNotifierItems" type="as" access="read"/>
    <property name="IsStatusNotifierHostRegistered" type="b" access="read"/>
    <method name="RegisterStatusNotifierItem">
      <arg name="service" type="s" direction="in"/>
    </method>
    <method name="RegisterStatusNotifierHost">
      <arg name="service" type="s" direction="in"/>
    </method>
    <signal name="StatusNotifierItemRegistered">
      <arg name="service" type="s"/>
    </signal>
    <signal name="StatusNotifierItemUnregistered">
      <arg name="service" type="s"/>
    </signal>
    <signal name="StatusNotifierHostRegistered"/>
    <signal name="StatusNotifierHostUnregistered"/>
  "#;

pub(super) struct Watcher {
    registered: bool,
    items: Vec<String>,
    hosts: Vec<String>,
    /// The names of both, for when they go away.
    watched: HashMap<String, SubscriptionId>,
}

impl Watcher {
    pub fn new(bus: &mut Bus<Service>) -> Self {
        bus.export(
            PATH,
            Interface {
                name: SERVICE,
                xml: XML,
                methods: &[("RegisterStatusNotifierItem", "s"), ("RegisterStatusNotifierHost", "s")],
                call: |state, bus, member, call, message| state.watcher.call(bus, member, call, message),
                properties: &["ProtocolVersion", "RegisteredStatusNotifierItems", "IsStatusNotifierHostRegistered"],
                get: |state, property| match property {
                    "ProtocolVersion" => Value::I32(0),
                    "RegisteredStatusNotifierItems" => state.watcher.items.clone().into(),
                    // Items that are told otherwise don't show up.
                    _ => Value::Bool(true),
                },
            },
        );
        bus.watch_name(SERVICE, |_, bus, _, new| {
            if new.is_empty() {
                log!(bus.logger, WATCHER, Debug, "Active StatusNotifierWatcher unregistered, attempting registration");
                Self::register(bus);
            }
        });
        Self::register(bus);
        Self { registered: false, items: Vec::new(), hosts: Vec::new(), watched: HashMap::new() }
    }

    pub fn is_registered(&self) -> bool {
        self.registered
    }

    fn register(bus: &mut Bus<Service>) {
        bus.request_name(SERVICE, |state, bus, registered| {
            state.watcher.registered |= registered;
            if !registered {
                log!(
                    bus.logger,
                    WATCHER,
                    Debug,
                    "Could not register watcher at org.kde.StatusNotifierWatcher, presumably because one is already \
                     registered. Registration will be attempted again if the active service is unregistered."
                );
            }
        });
    }

    fn call(&mut self, bus: &mut Bus<Service>, member: &str, call: &Call, message: &Message) -> Answer {
        let name = match message.decode_body::<String>() {
            Ok(name) => name,
            Err(error) => return Answer::Error(error.into()),
        };
        if member == "RegisterStatusNotifierHost" {
            let service = name.clone();
            Self::add(bus, &service, move |watcher, bus| {
                if !watcher.hosts.contains(&name) {
                    watcher.hosts.push(name);
                    bus.emit(PATH, SERVICE, "StatusNotifierHostRegistered", &());
                }
            });
            return answer(&());
        }
        // Items leave out who they are, or where.
        let mut item = if name.starts_with('/') { format!("{}{name}", call.sender) } else { name };
        if !item.contains('/') {
            item += "/StatusNotifierItem";
        }
        let service = item.split('/').next().unwrap_or_default().to_owned();
        Self::add(bus, &service, move |watcher, bus| {
            if !watcher.items.contains(&item) {
                watcher.items.push(item.clone());
                bus.emit(PATH, SERVICE, "StatusNotifierItemRegistered", &(item,));
            }
        });
        answer(&())
    }

    /// Runs `then` if the name has an owner, whose end will be noticed.
    fn add(bus: &mut Bus<Service>, service: &str, then: impl FnOnce(&mut Self, &mut Bus<Service>) + 'static) {
        let key = service.to_owned();
        // Watched before it is asked for, so that it can't go away in between.
        let subscription = bus.watch_name(service, move |state, bus, _, new| {
            if new.is_empty() {
                state.watcher.remove(bus, &key);
            }
        });
        let service = service.to_owned();
        bus.name_owner(&service.clone(), move |state, bus, owner| {
            let watcher = &mut state.watcher;
            if owner.is_none() {
                log!(bus.logger, WATCHER, Warning, "Ignoring invalid registration of {service} to watcher");
                bus.unsubscribe(subscription);
                return;
            }
            if let Some(old) = watcher.watched.insert(service, subscription) {
                bus.unsubscribe(old);
            }
            then(watcher, bus);
        });
    }

    fn remove(&mut self, bus: &mut Bus<Service>, service: &str) {
        if let Some(subscription) = self.watched.remove(service) {
            bus.unsubscribe(subscription);
        }
        let of_service = |item: &mut String| item.split('/').next() == Some(service);
        for item in self.items.extract_if(.., of_service).collect::<Vec<_>>() {
            bus.emit(PATH, SERVICE, "StatusNotifierItemUnregistered", &(item,));
        }
        if self.hosts.iter().any(|host| host == service) {
            self.hosts.retain(|host| host != service);
            bus.emit(PATH, SERVICE, "StatusNotifierHostUnregistered", &());
        }
    }
}
