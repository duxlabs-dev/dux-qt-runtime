// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_services::variant::{Variant, VariantMap};
pub(crate) fn variant_map(o: &Obj, map: &VariantMap) -> Value {
    o.engine().js().object(&map.iter().map(|(k, v)| (k.as_str(), variant(o, v))).collect::<Vec<_>>())
}
fn variant(o: &Obj, v: &Variant) -> Value {
    match v {
        Variant::Bool(v) => (*v).into(),
        Variant::Int(v) => (*v).into(),
        Variant::UInt(v) => (*v).into(),
        Variant::Double(v) => (*v).into(),
        Variant::String(v) => Value::str(v),
        Variant::Bytes(b) => b.iter().map(|v| Value::from(*v as i32)).collect::<Vec<_>>().into(),
        Variant::List(a) => o.engine().js().array(&a.iter().map(|v| variant(o, v)).collect::<Vec<_>>()),
        Variant::Map(m) => variant_map(o, m),
    }
}
