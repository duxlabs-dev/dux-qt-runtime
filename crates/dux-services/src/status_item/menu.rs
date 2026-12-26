//! The menu of a tray icon, which the tray draws.

use std::collections::{BTreeMap, HashMap};

use rune_dbus::{DbusEncode, Encoder, Error, Message, MethodError, Signature};

use super::{Item, MENU_PATH, StatusItemEvent};
use crate::dbus::{Answer, Bus, Interface, Value, answer};

const INTERFACE: &str = "com.canonical.dbusmenu";

const XML: &str = r#"
    <property name="Version" type="u" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
    <method name="GetLayout">
      <arg name="parentId" type="i" direction="in"/>
      <arg name="recursionDepth" type="i" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="revision" type="u" direction="out"/>
      <arg name="layout" type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="properties" type="a(ia{sv})" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg name="id" type="i" direction="in"/>
      <arg name="name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Event">
      <arg name="id" type="i" direction="in"/>
      <arg name="eventId" type="s" direction="in"/>
      <arg name="data" type="v" direction="in"/>
      <arg name="timestamp" type="u" direction="in"/>
    </method>
    <method name="EventGroup">
      <arg name="events" type="a(isvu)" direction="in"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <method name="AboutToShow">
      <arg name="id" type="i" direction="in"/>
      <arg name="needUpdate" type="b" direction="out"/>
    </method>
    <method name="AboutToShowGroup">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="updatesNeeded" type="ai" direction="out"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <signal name="ItemsPropertiesUpdated">
      <arg name="updatedProps" type="a(ia{sv})"/>
      <arg name="removedProps" type="a(ias)"/>
    </signal>
    <signal name="LayoutUpdated">
      <arg name="revision" type="u"/>
      <arg name="parent" type="i"/>
    </signal>
    <signal name="ItemActivationRequested">
      <arg name="id" type="i"/>
      <arg name="timestamp" type="u"/>
    </signal>
  "#;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuNode {
    /// What a click on it is told by. Unique in the menu, but for separators.
    pub id: u64,
    pub separator: bool,
    /// With `&` before its access key.
    pub text: String,
    pub enabled: bool,
    pub checked: Option<bool>,
    /// As `Ctrl+Q`.
    pub shortcut: String,
    pub children: Vec<MenuNode>,
}

type Properties = BTreeMap<&'static str, Value>;

#[derive(Clone, Default)]
struct Node {
    id: i32,
    properties: Properties,
    children: Vec<Node>,
}

impl Node {
    fn find(&self, id: i32) -> Option<&Self> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    fn all<'a>(&'a self, into: &mut Vec<&'a Self>) {
        into.push(self);
        self.children.iter().for_each(|c| c.all(into));
    }

    fn picked(&self, names: &[String]) -> Properties {
        let wanted = |name: &str| names.is_empty() || names.iter().any(|n| n == name);
        self.properties.iter().filter(|(k, _)| wanted(k)).map(|(k, v)| (*k, v.clone())).collect()
    }

    /// Its layout down to `depth` levels below it, all of them if negative.
    fn cut(&self, depth: i32, names: &[String]) -> Self {
        let below = if depth == 0 { &[][..] } else { &self.children };
        let children = below.iter().map(|c| c.cut(depth.saturating_sub(1).max(-1), names)).collect();
        Self { id: self.id, properties: self.picked(names), children }
    }
}

impl DbusEncode for Node {
    fn write_signature(out: &mut String) {
        out.push_str("(ia{sv}av)");
    }

    fn alignment() -> usize {
        8
    }

    fn encode(&self, encoder: &mut Encoder) -> Result<(), Error> {
        let signature = Signature::new("(ia{sv}av)")?;
        encoder.write_struct(|encoder| {
            encoder.write_i32(self.id);
            self.properties.encode(encoder)?;
            encoder.write_array(1, |encoder| {
                self.children.iter().try_for_each(|c| encoder.write_variant(&signature, |encoder| c.encode(encoder)))
            })
        })
    }
}

pub(super) struct Menu {
    root: Node,
    revision: u32,
    /// The numbers the tray knows entries by. They keep them, or a click on an old layout would hit another entry.
    numbers: HashMap<u64, i32>,
    last: i32,
}

impl Menu {
    pub fn new(nodes: &[MenuNode]) -> Self {
        let mut menu = Self { root: Node::default(), revision: 0, numbers: HashMap::new(), last: 0 };
        menu.set(nodes);
        menu
    }

    pub fn revision(&self) -> u32 {
        self.revision
    }

    pub fn set(&mut self, nodes: &[MenuNode]) {
        self.revision += 1;
        let children = self.build(nodes);
        let properties = [("children-display", Value::from("submenu"))].into();
        self.root = Node { id: 0, properties, children };
    }

    fn build(&mut self, nodes: &[MenuNode]) -> Vec<Node> {
        nodes
            .iter()
            .map(|n| Node { id: self.number(n), properties: properties(n), children: self.build(&n.children) })
            .collect()
    }

    fn number(&mut self, node: &MenuNode) -> i32 {
        if !node.separator
            && let Some(number) = self.numbers.get(&node.id)
        {
            return *number;
        }
        self.last += 1;
        if !node.separator {
            self.numbers.insert(node.id, self.last);
        }
        self.last
    }

    fn clicked(&self, number: i32) -> Option<u64> {
        self.root.find(number)?;
        self.numbers.iter().find(|(_, n)| **n == number).map(|(id, _)| *id)
    }

    fn call(&self, member: &str, message: &Message) -> Result<(Answer, Vec<u64>), MethodError> {
        let none = Vec::new();
        let gone = |id: i32| MethodError::invalid_args(format!("There is no entry {id}"));
        Ok(match member {
            "GetLayout" => {
                let (parent, depth, names) = message.decode_body::<(i32, i32, Vec<String>)>()?;
                let node = self.root.find(parent).ok_or_else(|| gone(parent))?;
                (answer(&(self.revision, node.cut(depth, &names))), none)
            }
            "GetGroupProperties" => {
                let (ids, names) = message.decode_body::<(Vec<i32>, Vec<String>)>()?;
                let mut all = Vec::new();
                self.root.all(&mut all);
                let wanted = all.iter().filter(|n| ids.is_empty() || ids.contains(&n.id));
                (answer(&(wanted.map(|n| (n.id, n.picked(&names))).collect::<Vec<_>>(),)), none)
            }
            "GetProperty" => {
                let (id, name) = message.decode_body::<(i32, String)>()?;
                let value = self.root.find(id).and_then(|n| n.properties.get(name.as_str()));
                (answer(&(value.ok_or_else(|| gone(id))?,)), none)
            }
            "Event" => {
                let (id, event, _, _) = message.decode_body::<(i32, String, Value, u32)>()?;
                (answer(&()), self.clicked(id).filter(|_| event == "clicked").into_iter().collect())
            }
            "EventGroup" => {
                let (events,) = message.decode_body::<(Vec<(i32, String, Value, u32)>,)>()?;
                let unknown: Vec<i32> = events.iter().map(|e| e.0).filter(|id| self.root.find(*id).is_none()).collect();
                let clicks = events.iter().filter(|e| e.1 == "clicked").filter_map(|e| self.clicked(e.0)).collect();
                (answer(&(unknown,)), clicks)
            }
            "AboutToShow" => (answer(&(false,)), none),
            _ => (answer(&(Vec::<i32>::new(), Vec::<i32>::new())), none),
        })
    }
}

pub(super) fn interface() -> Interface<Item> {
    Interface {
        name: INTERFACE,
        xml: XML,
        methods: &[
            ("GetLayout", "iias"),
            ("GetGroupProperties", "aias"),
            ("GetProperty", "is"),
            ("Event", "isvu"),
            ("EventGroup", "a(isvu)"),
            ("AboutToShow", "i"),
            ("AboutToShowGroup", "ai"),
        ],
        call: |item, _, member, _, message| match item.menu.call(member, message) {
            Ok((answer, clicks)) => {
                for id in clicks {
                    item.events.send(StatusItemEvent::Chosen(id));
                }
                answer
            }
            Err(error) => Answer::Error(error),
        },
        properties: &["Version", "TextDirection", "Status", "IconThemePath"],
        get: |_, name| match name {
            "Version" => Value::U32(3),
            "TextDirection" => "ltr".into(),
            "Status" => "normal".into(),
            _ => Vec::<String>::new().into(),
        },
    }
}

pub(super) fn changed(bus: &mut Bus<Item>, revision: u32) {
    bus.emit(MENU_PATH, INTERFACE, "LayoutUpdated", &(revision, 0i32));
}

/// Only what isn't as the specification has it anyway.
fn properties(node: &MenuNode) -> Properties {
    if node.separator {
        return [("type", Value::from("separator"))].into();
    }
    let mut all: Properties = [("label", Value::Str(label(&node.text)))].into();
    if !node.enabled {
        all.insert("enabled", false.into());
    }
    if let Some(on) = node.checked {
        all.insert("toggle-type", "checkmark".into());
        all.insert("toggle-state", i32::from(on).into());
    }
    if let Some(keys) = keys(&node.shortcut) {
        let texts = |sig: &str, items| Value::Array(Signature::new(sig).expect("a signature"), items);
        let keys = texts("s", keys.into_iter().map(Value::Str).collect());
        all.insert("shortcut", texts("as", vec![keys]));
    }
    if !node.children.is_empty() {
        all.insert("children-display", "submenu".into());
    }
    all
}

/// Marks the access key with `_` in place of `&`.
fn label(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '_' => out += "__",
            '&' => match chars.next() {
                Some('&') => out.push('&'),
                Some('_') => out += "__",
                Some(' ') => out += "& ",
                Some(key) => out.extend(['_', key]),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

fn keys(shortcut: &str) -> Option<Vec<String>> {
    let (modifiers, key) = match shortcut.strip_suffix('+') {
        Some(rest) => (rest.trim_end_matches('+'), "plus"),
        None => shortcut.rsplit_once('+').unwrap_or(("", shortcut)),
    };
    if key.is_empty() {
        return None;
    }
    let named = |m: &str| match m {
        "Ctrl" => "Control".to_owned(),
        "Meta" => "Super".to_owned(),
        m => m.to_owned(),
    };
    Some(modifiers.split('+').filter(|m| !m.is_empty()).map(named).chain([key.to_owned()]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_mark_their_access_key() {
        let cases =
            [("&Quit", "_Quit"), ("Save & Quit", "Save & Quit"), ("A && B", "A & B"), ("a_b", "a__b"), ("x&", "x")];
        for (text, wanted) in cases {
            assert_eq!(label(text), wanted);
        }
    }

    #[test]
    fn shortcuts_are_lists_of_keys() {
        assert_eq!(keys("Ctrl+Shift+Q").unwrap(), ["Control", "Shift", "Q"]);
        assert_eq!(keys("Ctrl++").unwrap(), ["Control", "plus"]);
        assert_eq!(keys("F5").unwrap(), ["F5"]);
        assert!(keys("").is_none());
    }

    #[test]
    fn entries_keep_their_numbers() {
        let node = |id, text: &str| MenuNode { id, text: text.into(), enabled: true, ..Default::default() };
        let separator = MenuNode { separator: true, ..Default::default() };
        let mut menu = Menu::new(&[node(70, "A"), separator.clone(), node(90, "B")]);
        assert_eq!((menu.clicked(1), menu.clicked(2), menu.clicked(3)), (Some(70), None, Some(90)));
        menu.set(&[node(90, "B"), separator, node(80, "C")]);
        assert_eq!((menu.clicked(1), menu.clicked(3), menu.clicked(5)), (None, Some(90), Some(80)));
        assert_eq!(menu.revision(), 2);
    }
}
