//! What compositors tell over sockets of their own.

pub mod hyprland;
pub mod i3;

use serde_json::Value;

use crate::variant::{Variant, VariantMap};

/// The fields of an object, and none of anything else.
fn fields(value: &Value) -> VariantMap {
    match Variant::from(value.clone()) {
        Variant::Map(map) => map,
        _ => VariantMap::new(),
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn int(value: &Value) -> i32 {
    let number = value.as_i64().or_else(|| value.as_f64().map(|number| number.round() as i64));
    number.and_then(|number| i32::try_from(number).ok()).unwrap_or_default()
}
