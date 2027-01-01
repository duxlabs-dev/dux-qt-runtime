//! Menus that applications send over the bus.
//!
//! Ported from src/dbus/dbusmenu/dbusmenu.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::{replace, take};
use std::sync::Arc;

use rune_dbus::{DecodeBody, Error, Message};

use super::{Service, TrayEvent};
use crate::dbus::{Bus, Prop, Props, SignalRule, SubscriptionId, Target, Value, error_text, optional};
use crate::icons::icon_url;
use crate::log;
use crate::log::{Category, Level, Logger};
use crate::qt::text::quote;
use crate::qt::time::DateTime;
use crate::service::{EventSender, named_enum, observed};
use crate::variant::Variant;

const MENU: Category = Category::new("quickshell.dbus.dbusmenu", Level::Warning);
const INTERFACE: &str = "com.canonical.dbusmenu";

named_enum! {
    pub enum ButtonType: u8 {
        None = 0 => "None",
        CheckBox = 1 => "CheckBox",
        RadioButton = 2 => "RadioButton",
    }
}

named_enum! {
    /// Numbered as Qt.CheckState.
    pub enum CheckState: u8 {
        Unchecked = 0 => "Unchecked",
        PartiallyChecked = 1 => "PartiallyChecked",
        Checked = 2 => "Checked",
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum MenuIcon {
    #[default]
    None,
    Url(String),
    /// A PNG file.
    Png(Arc<Vec<u8>>),
}

observed! {
    pub struct MenuEntry / MenuEntryChange {
        is_separator / IsSeparator: bool = false,
        enabled / Enabled: bool = true,
        /// Without the marks of access keys.
        text / Text: String = String::new(),
        icon / Icon: MenuIcon = MenuIcon::None,
        button_type / ButtonType: ButtonType = ButtonType::None,
        check_state / CheckState: CheckState = CheckState::Unchecked,
        /// It is a submenu, even if there is nothing in it.
        has_children / HasChildren: bool = false,
        /// The entries in it that are to be shown.
        children / Children: Vec<i32> = Vec::new(),
    }
}

type Properties = HashMap<String, Value>;

struct Node {
    entry: MenuEntry,
    icon_name: String,
    icon_data: Option<Arc<Vec<u8>>>,
    visible: bool,
    /// All of them, in order.
    children: Vec<i32>,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            entry: MenuEntry::default(),
            icon_name: String::new(),
            icon_data: None,
            visible: true,
            children: Vec::new(),
        }
    }
}

impl Node {
    fn set(&mut self, logger: &Logger, name: &str, value: Variant) {
        let text = || value.to_text();
        match name {
            "label" => self.entry.text = text().map(|text| clean_label(&text)).unwrap_or_default(),
            "enabled" => self.entry.enabled = value.to_bool(),
            "visible" => self.visible = value.to_bool(),
            "icon-name" => self.icon_name = text().unwrap_or_default(),
            "icon-data" => {
                self.icon_data = match value {
                    Variant::Bytes(data) if !data.is_empty() => Some(Arc::new(data)),
                    _ => None,
                };
            }
            "type" => self.entry.is_separator = text().as_deref() == Some("separator"),
            "toggle-type" => {
                self.entry.button_type = match text().unwrap_or_default().as_str() {
                    "" => ButtonType::None,
                    "checkmark" => ButtonType::CheckBox,
                    "radio" => ButtonType::RadioButton,
                    other => {
                        log!(logger, MENU, Warning, "Unrecognized toggle type {}", quote(other));
                        ButtonType::None
                    }
                }
            }
            "toggle-state" => {
                self.entry.check_state = match value.to_int().unwrap_or_default() {
                    0 => CheckState::Unchecked,
                    1 => CheckState::Checked,
                    _ => CheckState::PartiallyChecked,
                }
            }
            "children-display" => {
                self.entry.has_children = match text().unwrap_or_default().as_str() {
                    "" => false,
                    "submenu" => true,
                    other => {
                        log!(logger, MENU, Warning, "Unrecognized children-display mode {}", quote(other));
                        false
                    }
                }
            }
            _ => {}
        }
    }

    /// Back to what it is when nothing is said about it.
    fn reset(&mut self, name: &str) {
        let default = MenuEntry::default();
        match name {
            "label" => self.entry.text = default.text,
            "enabled" => self.entry.enabled = default.enabled,
            "visible" => self.visible = true,
            "icon-name" => self.icon_name.clear(),
            "icon-data" => self.icon_data = None,
            "type" => self.entry.is_separator = default.is_separator,
            "toggle-type" => self.entry.button_type = default.button_type,
            "toggle-state" => self.entry.check_state = default.check_state,
            "children-display" => self.entry.has_children = default.has_children,
            _ => {}
        }
    }

    fn update(&mut self, logger: &Logger, properties: Properties) {
        for (name, value) in properties.into_iter().collect::<BTreeMap<_, _>>() {
            self.set(logger, &name, value.into());
        }
    }
}

/// Takes the marks of access keys out. A doubled one stands for itself.
fn clean_label(label: &str) -> String {
    let mut clean = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(char) = chars.next() {
        match chars.peek() {
            Some(_) if char == '_' => clean.extend(chars.next()),
            _ => clean.push(char),
        }
    }
    clean
}

/// `(ia{sv}av)`
struct Layout {
    id: i32,
    properties: Properties,
    children: Vec<Layout>,
}

impl Layout {
    fn read(value: Value) -> Option<Self> {
        let mut value = value.into_unwrapped();
        let Value::Struct(fields) = &mut value else { return None };
        let [id, properties, Value::Array(_, children)] = fields.as_mut_slice() else { return None };
        Some(Self {
            id: id.as_i32()?,
            properties: Properties::try_from(replace(properties, Value::U8(0))).ok()?,
            children: take(children).into_iter().filter_map(Self::read).collect(),
        })
    }
}

impl DecodeBody for Layout {
    /// The reply of GetLayout: a revision before it.
    fn decode_body(message: &Message) -> Result<Self, Error> {
        if message.header.signature.as_str() != "u(ia{sv}av)" {
            return Err(Error::Protocol(format!("unexpected layout {:?}", message.header.signature.as_str())));
        }
        let mut decoder = message.decoder();
        decoder.read_u32()?;
        Self::read(decoder.decode_value_with_sig("(ia{sv}av)")?).ok_or_else(|| Error::Protocol("invalid layout".into()))
    }
}

const PROPERTIES: &[Prop] = &[optional("IconThemePath", "as")];

pub(super) struct Menu {
    address: String,
    props: Props<Service>,
    signals: Vec<SubscriptionId>,
    nodes: HashMap<i32, Node>,
    /// What the owner knows, once there is something to know.
    known: Option<HashMap<i32, MenuEntry>>,
    updated: Vec<i32>,
}

impl Menu {
    pub fn new(bus: &mut Bus<Service>, address: &str, service: &str, path: &str) -> Self {
        let target = Target::new(service, path, INTERFACE);
        let key = address.to_owned();
        let layout = bus.subscribe(SignalRule::of(&target, "LayoutUpdated"), move |state, bus, message| {
            if let (Some(menu), Ok((_, parent))) = (find(state, &key), message.decode_body::<(u32, i32)>()) {
                menu.load_layout(bus, parent);
            }
        });
        let key = address.to_owned();
        let changed = bus.subscribe(SignalRule::of(&target, "ItemsPropertiesUpdated"), move |state, bus, message| {
            type Update = (Vec<(i32, Properties)>, Vec<(i32, Vec<String>)>);
            let (Some(menu), Ok((updated, removed))) = (find(state, &key), message.decode_body::<Update>()) else {
                return;
            };
            for (id, properties) in updated {
                if let Some(node) = menu.nodes.get_mut(&id) {
                    node.update(&bus.logger, properties);
                }
            }
            for (id, names) in removed {
                if let Some(node) = menu.nodes.get_mut(&id) {
                    names.iter().for_each(|name| node.reset(name));
                }
            }
        });
        let key = address.to_owned();
        let props =
            Props::follow(bus, target.clone(), PROPERTIES, move |s| Some(&mut find(s, &key)?.props), |_, _, _| {});
        let menu = Self {
            address: address.to_owned(),
            props,
            signals: vec![layout, changed],
            nodes: HashMap::from([(0, Node::default())]),
            known: None,
            updated: Vec::new(),
        };
        // Some applications fill the menu only now.
        let key = address.to_owned();
        let id = menu.signals[0];
        bus.call_for(&target, "AboutToShow", &(0i32,), move |state, bus, reply: Result<bool, _>| {
            if let Err(error) = reply {
                log!(bus.logger, MENU, Debug, "Error in AboutToShow, but showing anyway: {}", error_text(&error));
            }
            if let Some(menu) = find(state, &key).filter(|menu| menu.signals[0] == id) {
                menu.load_layout(bus, 0);
            }
        });
        menu
    }

    pub fn path(&self) -> &str {
        &self.props.target.path
    }

    /// True if the owner knew of it.
    pub fn close(self, bus: &mut Bus<Service>) -> bool {
        for signal in self.signals {
            bus.unsubscribe(signal);
        }
        self.props.close(bus);
        self.known.is_some()
    }

    pub fn load_layout(&self, bus: &mut Bus<Service>, parent: i32) {
        let key = self.address.clone();
        let id = self.signals[0];
        let body = (parent, -1i32, Vec::<String>::new());
        bus.call_for(&self.props.target, "GetLayout", &body, move |state, bus, reply: Result<Layout, _>| {
            let Some(menu) = find(state, &key).filter(|menu| menu.signals[0] == id) else { return };
            match reply {
                Ok(layout) if menu.nodes.contains_key(&layout.id) => {
                    menu.updated.push(layout.id);
                    menu.apply(&bus.logger, layout, &mut HashSet::new());
                    menu.drop_unused();
                }
                // An entry that is gone meanwhile.
                Ok(_) => {}
                Err(error) => {
                    let error = error_text(&error);
                    log!(bus.logger, MENU, Warning, "Error updating layout for menu {parent} of {key} {error}");
                }
            }
        });
    }

    fn apply(&mut self, logger: &Logger, layout: Layout, seen: &mut HashSet<i32>) {
        seen.insert(layout.id);
        let node = self.nodes.entry(layout.id).or_default();
        // Some applications mean that nothing changed when they say nothing.
        if !layout.properties.is_empty() {
            let old = std::mem::take(node);
            node.children = old.children;
            node.update(logger, layout.properties);
        }
        // One in two places would never end.
        let children: Vec<_> = layout.children.into_iter().filter(|child| seen.insert(child.id)).collect();
        node.children = children.iter().map(|child| child.id).collect();
        for child in children {
            self.apply(logger, child, seen);
        }
    }

    fn order(&self) -> Vec<i32> {
        let mut order = Vec::new();
        let mut seen = HashSet::new();
        let mut open = vec![0];
        while let Some(id) = open.pop() {
            if seen.insert(id)
                && let Some(node) = self.nodes.get(&id)
            {
                order.push(id);
                open.extend(&node.children);
            }
        }
        // Children come before their parents.
        order.reverse();
        order
    }

    fn drop_unused(&mut self) {
        let used: HashSet<_> = self.order().into_iter().collect();
        self.nodes.retain(|id, _| used.contains(id));
    }

    pub fn send_event(&self, bus: &mut Bus<Service>, entry: i32, event: &'static str) {
        let now = DateTime::now().secs().max(0) as u32;
        let address = self.address.clone();
        bus.call(&self.props.target, "Event", &(entry, event, Value::I32(0), now), move |_, bus, reply| {
            if let Err(error) = reply {
                let error = error_text(&error);
                log!(bus.logger, MENU, Warning, "Error sending event {event} to {entry} of {address} {error}");
            }
        });
    }

    fn read(&self, id: i32) -> MenuEntry {
        let node = &self.nodes[&id];
        let icon = if !node.icon_name.is_empty() {
            MenuIcon::Url(icon_url(&node.icon_name, &self.props.strings("IconThemePath").join(":"), ""))
        } else {
            node.icon_data.clone().map_or(MenuIcon::None, MenuIcon::Png)
        };
        let shown = |child: &i32| self.nodes.get(child).is_some_and(|node| node.visible);
        MenuEntry {
            icon,
            has_children: node.entry.has_children || id == 0,
            children: node.children.iter().copied().filter(shown).collect(),
            ..node.entry.clone()
        }
    }

    pub fn settle(&mut self, address: &str, events: &EventSender<TrayEvent>) {
        // Until the first layout there is nothing to show.
        if self.known.is_none() && self.updated.is_empty() {
            return;
        }
        if self.known.is_none() {
            events.send(TrayEvent::MenuAdded(address.to_owned()));
        }
        let mut known = self.known.take().unwrap_or_default();
        let order = self.order();
        let mut added = Vec::new();
        for id in order.iter().filter(|id| !known.contains_key(id)) {
            let entry = self.read(*id);
            events.send(TrayEvent::EntryAdded(address.to_owned(), *id, Box::new(entry.clone())));
            added.push((*id, entry));
        }
        for id in &order {
            if let Some(old) = known.get_mut(id) {
                let entry = self.read(*id);
                for change in old.changes_to(&entry) {
                    events.send(TrayEvent::EntryChanged(address.to_owned(), *id, change));
                }
                *old = entry;
            }
        }
        if known.len() + added.len() > order.len() {
            let order: HashSet<_> = order.into_iter().collect();
            let mut gone: Vec<_> = known.extract_if(|id, _| !order.contains(id)).map(|(id, _)| id).collect();
            gone.sort_unstable();
            for id in gone {
                events.send(TrayEvent::EntryRemoved(address.to_owned(), id));
            }
        }
        known.extend(added);
        for id in self.updated.drain(..) {
            events.send(TrayEvent::LayoutUpdated(address.to_owned(), id));
        }
        self.known = Some(known);
    }
}

fn find<'a>(state: &'a mut Service, address: &str) -> Option<&'a mut Menu> {
    state.items.get_mut(address)?.menu.as_mut()
}

#[cfg(test)]
mod tests {
    use super::clean_label;

    #[test]
    fn labels() {
        for (label, clean) in [("_File", "File"), ("a__b", "a_b"), ("end_", "end_"), ("___x", "_x"), ("__", "_")] {
            assert_eq!(clean_label(label), clean, "{label}");
        }
    }
}
