//! The settings profiles of NetworkManager, and what their values are in QML.
//!
//! Ported from src/network/nm/{settings,utils,dbus_types}.cpp of dux-qt-runtime (LGPL-3.0-only).

use std::collections::{BTreeMap, HashMap};

use rune_dbus::Signature;

use crate::dbus::Value;
use crate::variant::{Variant, VariantMap};

/// Groups of settings, as NetworkManager has them.
pub(super) type SettingsMap = HashMap<String, HashMap<String, Value>>;

/// Settings to change, by group and name. None removes one or resets it to its default.
pub type SettingsChanges = BTreeMap<String, BTreeMap<String, Option<Variant>>>;

pub(super) fn setting<'a>(settings: &'a SettingsMap, group: &str, key: &str) -> Option<&'a Value> {
    settings.get(group)?.get(key)
}

/// Settings as QML shows them, which has no use for bytes.
pub(super) fn readable(settings: &SettingsMap) -> VariantMap {
    fn text(value: Variant) -> Variant {
        match value {
            Variant::Bytes(bytes) => Variant::String(String::from_utf8_lossy(&bytes).into_owned()),
            Variant::List(items) => Variant::List(items.into_iter().map(text).collect()),
            value => value,
        }
    }
    let group = |group: &HashMap<String, Value>| {
        Variant::Map(group.iter().map(|(key, value)| (key.clone(), text(value.clone().into()))).collect())
    };
    settings.iter().map(|(name, values)| (name.clone(), group(values))).collect()
}

/// Settings with changes made to them, and those that made no sense.
pub(super) fn changed(settings: &SettingsMap, changes: &SettingsChanges) -> (SettingsMap, Vec<String>) {
    let mut settings = settings.clone();
    let mut wrong = Vec::new();
    for (group, changes) in changes {
        for (key, value) in changes {
            match value {
                Some(value) => match from_qml(group, key, value) {
                    Some(value) => _ = settings.entry(group.clone()).or_default().insert(key.clone(), value),
                    None => wrong.push(format!("{group}.{key}")),
                },
                None => {
                    if let Some(settings) = settings.get_mut(group) {
                        settings.remove(key);
                    }
                }
            }
        }
        if settings.get(group).is_some_and(HashMap::is_empty) {
            settings.remove(group);
        }
    }
    (settings, wrong)
}

fn array(signature: &'static str, items: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(Signature::from_static(signature), items.into_iter().collect())
}

fn bytes(value: &Variant) -> Value {
    Value::Bytes(match value {
        Variant::Bytes(bytes) => bytes.clone(),
        value => value.to_text().unwrap_or_default().into_bytes(),
    })
}

fn number(value: &Variant) -> Value {
    Value::U32(value.to_int().and_then(|number| number.try_into().ok()).unwrap_or_default())
}

/// A value as the setting wants it, where QML has no such type. None if it can't be.
fn from_qml(group: &str, key: &str, value: &Variant) -> Option<Value> {
    let list = || match value {
        Variant::List(items) => Some(items.as_slice()),
        _ => None,
    };
    // Lists in a list, those of the wrong length left out.
    let rows = |length: Option<usize>| {
        Some(list()?.iter().filter_map(move |row| match row {
            Variant::List(fields) if length.is_none_or(|length| length == fields.len()) => Some(fields.as_slice()),
            _ => None,
        }))
    };
    Some(match (group, key) {
        (
            "802-1x",
            "ca-cert" | "client-cert" | "private-key" | "password-raw" | "phase2-ca-cert" | "phase2-client-cert"
            | "phase2-private-key",
        )
        | ("802-11-wireless", "ssid")
        | ("802-3-ethernet", "cloned-mac-address" | "mac-address") => match value {
            Variant::String(_) | Variant::Bytes(_) => bytes(value),
            _ => return None,
        },
        ("ipv6", "dns") => array("ay", list()?.iter().map(bytes)),
        ("ipv4", "dns") => array("u", list()?.iter().map(number)),
        ("ipv4", "addresses" | "routes") => {
            array("au", rows(None)?.map(|fields| array("u", fields.iter().map(number))))
        }
        ("ipv4" | "ipv6", "address-data" | "route-data" | "routing-rules") => {
            let maps = list()?.iter().filter(|value| matches!(value, Variant::Map(_)));
            array("a{sv}", maps.map(plain))
        }
        ("ipv6", "addresses") => {
            array("(ayuay)", rows(Some(3))?.map(|f| Value::Struct(vec![bytes(&f[0]), number(&f[1]), bytes(&f[2])])))
        }
        ("ipv6", "routes") => array(
            "(ayuayu)",
            rows(Some(4))?.map(|f| Value::Struct(vec![bytes(&f[0]), number(&f[1]), bytes(&f[2]), number(&f[3])])),
        ),
        ("connection", "permissions")
        | ("ipv4" | "ipv6", "dns-search")
        | ("802-11-wireless", "seen-bssids")
        | ("802-3-ethernet", "mac-address-blacklist" | "mac-address-denylist" | "s390-subchannels") => {
            array("s", list()?.iter().map(|value| value.to_text().unwrap_or_default().into()))
        }
        ("802-3-ethernet", "s390-options") => match value {
            Variant::Map(entries) => {
                let text = |value: &Variant| Value::Str(value.to_text().unwrap_or_default());
                let entries = entries.iter().map(|(key, value)| (key.as_str().into(), text(value))).collect();
                Value::Dict(Signature::from_static("s"), Signature::from_static("s"), entries)
            }
            _ => return None,
        },
        _ => plain(value),
    })
}

/// A value the way QML's are sent when nothing is known about the setting.
fn plain(value: &Variant) -> Value {
    match value {
        Variant::Bool(value) => Value::Bool(*value),
        Variant::Int(value) => i32::try_from(*value).map_or(Value::I64(*value), Value::I32),
        Variant::UInt(value) => u32::try_from(*value).map_or(Value::U64(*value), Value::U32),
        // QML has only these numbers, and settings have none of them.
        Variant::Double(value) if value.trunc() == *value && i32::try_from(*value as i64).is_ok() => {
            Value::I32(*value as i32)
        }
        Variant::Double(value) => Value::F64(*value),
        Variant::String(value) => Value::Str(value.clone()),
        Variant::Bytes(value) => Value::Bytes(value.clone()),
        Variant::List(items) => array("v", items.iter().map(|item| Value::Variant(Box::new(plain(item))))),
        Variant::Map(entries) => Value::Dict(
            Signature::from_static("s"),
            Signature::from_static("v"),
            entries.iter().map(|(key, value)| (key.as_str().into(), Value::Variant(Box::new(plain(value))))).collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Variant {
        Variant::String(text.into())
    }

    fn one(group: &str, key: &str, value: Option<Variant>) -> SettingsChanges {
        [(group.to_owned(), [(key.to_owned(), value)].into())].into()
    }

    #[test]
    fn values_become_what_the_setting_wants() {
        let signature = |group: &str, key: &str, value: Variant| {
            from_qml(group, key, &value).map(|value| value.value_signature().unwrap().to_string())
        };
        let list = |items: &[Variant]| Variant::List(items.to_vec());
        let (one, address) = (Variant::Int(1), list(&[text("a"), Variant::Int(64), text("b")]));
        assert_eq!(signature("802-11-wireless", "ssid", text("x")).as_deref(), Some("ay"));
        assert_eq!(signature("802-11-wireless", "ssid", one.clone()), None);
        assert_eq!(signature("ipv4", "dns", list(std::slice::from_ref(&one))).as_deref(), Some("au"));
        assert_eq!(signature("ipv4", "addresses", list(&[list(std::slice::from_ref(&one))])).as_deref(), Some("aau"));
        assert_eq!(signature("ipv6", "dns", list(&[text("x")])).as_deref(), Some("aay"));
        assert_eq!(signature("ipv6", "addresses", list(std::slice::from_ref(&address))).as_deref(), Some("a(ayuay)"));
        assert_eq!(signature("ipv6", "routes", list(&[])).as_deref(), Some("a(ayuayu)"));
        assert_eq!(signature("ipv6", "routes", text("x")), None);
        assert_eq!(signature("ipv4", "route-data", list(&[Variant::Map([].into())])).as_deref(), Some("aa{sv}"));
        assert_eq!(signature("ipv4", "dns-search", list(&[text("x")])).as_deref(), Some("as"));
        assert_eq!(signature("802-3-ethernet", "s390-options", Variant::Map([].into())).as_deref(), Some("a{ss}"));
        assert_eq!(signature("connection", "autoconnect-priority", Variant::Double(3.0)).as_deref(), Some("i"));
        // Rows that make no sense are left out.
        assert_eq!(
            from_qml("ipv6", "addresses", &list(&[address, list(&[one])])).unwrap().as_array().unwrap().1.len(),
            1
        );
    }

    #[test]
    fn changes() {
        let settings = changed(&SettingsMap::new(), &one("a", "b", Some(text("c")))).0;
        assert_eq!(setting(&settings, "a", "b"), Some(&"c".into()));
        let (more, wrong) = changed(&settings, &one("ipv4", "dns", Some(text("c"))));
        assert_eq!((more, wrong), (settings.clone(), vec!["ipv4.dns".to_owned()]));
        // A group goes with its last setting.
        assert!(changed(&settings, &one("a", "b", None)).0.is_empty());
        assert_eq!(changed(&settings, &one("b", "b", None)).0, settings);
    }

    #[test]
    fn bytes_are_text() {
        let settings = SettingsMap::from([("a".into(), HashMap::from([("b".into(), Value::Bytes(b"ssid".to_vec()))]))]);
        assert_eq!(readable(&settings)["a"], Variant::Map([("b".into(), text("ssid"))].into()));
    }
}
