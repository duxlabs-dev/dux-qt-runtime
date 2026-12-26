//! Values of any type, as other programs send them.

use std::collections::BTreeMap;

/// What QML would see as a `var`.
#[derive(Clone, Debug, PartialEq)]
pub enum Variant {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Double(f64),
    String(String),
    Bytes(Vec<u8>),
    List(Vec<Variant>),
    Map(VariantMap),
}

pub type VariantMap = BTreeMap<String, Variant>;

/// The conversions are those of QVariant.
impl Variant {
    pub fn to_bool(&self) -> bool {
        match self {
            Self::Bool(value) => *value,
            Self::Int(value) => *value != 0,
            Self::UInt(value) => *value != 0,
            Self::Double(value) => *value != 0.0,
            Self::String(value) => !matches!(value.to_ascii_lowercase().as_str(), "" | "0" | "false"),
            Self::Bytes(_) | Self::List(_) | Self::Map(_) => false,
        }
    }

    pub fn to_int(&self) -> Option<i64> {
        match self {
            Self::Bool(value) => Some((*value).into()),
            Self::Int(value) => Some(*value),
            Self::UInt(value) => Some(*value as i64),
            Self::Double(value) => Some(value.round() as i64),
            Self::String(value) => value.trim().parse().ok(),
            Self::Bytes(_) | Self::List(_) | Self::Map(_) => None,
        }
    }

    /// The text of a value. A list has one only if it is of a single string.
    pub fn to_text(&self) -> Option<String> {
        match self {
            Self::Bool(value) => Some(value.to_string()),
            Self::Int(value) => Some(value.to_string()),
            Self::UInt(value) => Some(value.to_string()),
            Self::Double(value) => Some(value.to_string()),
            Self::String(value) => Some(value.clone()),
            Self::Bytes(value) => Some(String::from_utf8_lossy(value).into_owned()),
            Self::List(items) => match items.as_slice() {
                [Self::String(value)] => Some(value.clone()),
                _ => None,
            },
            Self::Map(_) => None,
        }
    }
}

#[cfg(target_os = "linux")]
impl From<serde_json::Value> for Variant {
    /// Null becomes an empty text, as JSON has no other use for it here.
    fn from(value: serde_json::Value) -> Self {
        use serde_json::Value;
        match value {
            Value::Null => Self::String(String::new()),
            Value::Bool(value) => Self::Bool(value),
            Value::Number(value) => match (value.as_i64(), value.as_u64()) {
                (Some(value), _) => Self::Int(value),
                (None, Some(value)) => Self::UInt(value),
                (None, None) => Self::Double(value.as_f64().unwrap_or_default()),
            },
            Value::String(value) => Self::String(value),
            Value::Array(items) => Self::List(items.into_iter().map(Self::from).collect()),
            Value::Object(fields) => {
                Self::Map(fields.into_iter().map(|(name, value)| (name, Self::from(value))).collect())
            }
        }
    }
}

#[cfg(target_os = "linux")]
impl From<rune_dbus::Value> for Variant {
    fn from(mut value: rune_dbus::Value) -> Self {
        use rune_dbus::Value;
        use std::mem::{replace, take};
        match &mut value {
            Value::U8(value) => Self::UInt((*value).into()),
            Value::Bool(value) => Self::Bool(*value),
            Value::I16(value) => Self::Int((*value).into()),
            Value::U16(value) => Self::UInt((*value).into()),
            Value::I32(value) => Self::Int((*value).into()),
            Value::U32(value) => Self::UInt((*value).into()),
            Value::I64(value) => Self::Int(*value),
            Value::U64(value) => Self::UInt(*value),
            Value::F64(value) => Self::Double(*value),
            Value::Str(value) => Self::String(take(value)),
            Value::ObjectPath(value) => Self::String(value.as_str().to_owned()),
            Value::Signature(value) => Self::String(value.as_str().to_owned()),
            Value::Bytes(value) => Self::Bytes(take(value)),
            Value::Array(_, items) | Value::Struct(items) => {
                Self::List(take(items).into_iter().map(Self::from).collect())
            }
            Value::Dict(_, _, entries) => {
                let key = |key: Value| Self::from(key).to_text().unwrap_or_default();
                Self::Map(take(entries).into_iter().map(|(k, v)| (key(k), Self::from(v))).collect())
            }
            Value::Variant(value) => Self::from(replace(&mut **value, Value::U8(0))),
            // We never agree to be sent files.
            Value::Fd(_) => Self::Bytes(Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions() {
        let text = |text: &str| Variant::String(text.into());
        assert!(text("yes").to_bool() && !text("False").to_bool() && !text("0").to_bool() && !text("").to_bool());
        assert!(Variant::Int(-1).to_bool() && !Variant::List(vec![Variant::Bool(true)]).to_bool());
        assert_eq!(Variant::List(vec![text("one")]).to_text(), Some("one".into()));
        assert_eq!(Variant::List(vec![text("one"), text("two")]).to_text(), None);
        assert_eq!(text(" 12").to_int(), Some(12));
        assert_eq!(text("12a").to_int(), None);
    }
}
