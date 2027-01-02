// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{
    Making, Recipe, SigId, Ty, WeakObj, flag,
    types::{ObjTy, PropTy},
};
use rustc_hash::FxHashSet;
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use std::{borrow::Cow, fmt};
class! {
    pub(super) BASE "FileViewAdapter", mod base {
        qt: "qs::io::FileViewAdapter";
        kind: Kind::Abstract("use JsonAdapter");
        signals {
            UPDATE "adapterUpdated";
        }
    }
}
class! {
    pub(super) ADAPTER "JsonAdapter": BASE, mod adapter {
        qt: "qs::io::JsonAdapter";
        state: |_| Rc::new(Adapter::default());
    }
}
class! {
    pub(super) OBJECT "JsonObject", mod object {
        qt: "qs::io::JsonObject";
        state: |_| Rc::new(Heard::default());
    }
}
#[derive(Default)]
struct Adapter {
    loading: Cell<bool>,
    listens: Cell<bool>,
    /// What loads made. As in Quickshell, one that went from the adapter ends with the next load.
    made: RefCell<Vec<WeakObj>>,
    loads: Cell<u64>,
    /// Nothing that can hold an object changed since all that it no longer holds was ended.
    is_settled: Cell<bool>,
}
impl Native for Adapter {
    fn complete(&self, o: &Obj) {
        self.start(o)
    }
}
impl Adapter {
    fn start(&self, o: &Obj) {
        if !self.listens.replace(true) {
            // They end with it.
            listen(o, o);
        }
    }
}
/// The adapters that hear of an object's changes, with their connections to it. As in Quickshell, one hears of them as
/// long as both exist, wherever the object is.
#[derive(Default)]
struct Heard(RefCell<Vec<(WeakObj, Vec<u64>)>>);
impl Native for Heard {}
/// Has `root` hear of the changes in `o`. Each one looks only at what the property holds now: a full walk for every
/// change of a large config takes far longer than the change.
fn listen(root: &Obj, o: &Obj) -> Vec<u64> {
    let connect = |slot| {
        let w = root.downgrade();
        o.on(SigId::changed(slot), move |o, _| {
            if let Some(root) = w.upgrade() {
                let a = root.state::<Adapter>().unwrap();
                if can_hold(o, slot) {
                    a.is_settled.set(false)
                }
                listen_within(&root, &o.get(slot));
                if !a.loading.get() {
                    root.emit(base::UPDATE, &[])
                }
            }
        })
    };
    let ids = o.ty().declared().map(connect).collect();
    o.ty().declared().for_each(|slot| listen_within(root, &o.get(slot)));
    ids
}
fn listen_within(root: &Obj, v: &Value) {
    match v {
        Value::Object(c) => listen_once(root, c),
        Value::List(l) => l.to_vec().iter().for_each(|c| listen_once(root, c)),
        _ => {}
    }
}
fn listen_once(root: &Obj, o: &Obj) {
    let Some(Heard(all)) = o.state().filter(|_| o.is_class(&OBJECT)) else { return };
    if all.borrow().iter().any(|(a, _)| a.is(root)) {
        return;
    }
    // Those of adapters that are gone would run at each change.
    let mut gone = Vec::new();
    all.borrow_mut().retain_mut(|(a, ids)| {
        let is_there = a.upgrade().is_some();
        if !is_there {
            gone.append(ids);
        }
        is_there
    });
    if !gone.is_empty() {
        gone.sort_unstable();
        o.disconnect_where(|_, id, _| gone.binary_search(&id).is_ok());
    }
    // It may hold itself.
    all.borrow_mut().push((root.downgrade(), Vec::new()));
    let ids = listen(root, o);
    if let Some(own) = all.borrow_mut().iter_mut().find(|(a, _)| a.is(root)) {
        own.1 = ids;
    }
}
/// Its text is that of the file where nothing in it is escaped, and an object is a list in the order of its names: a
/// tree of owned text takes longer to put together than the objects that are made from it.
pub enum Json<'a> {
    Null,
    Bool(bool),
    Number(f64),
    Text(Cow<'a, str>),
    Array(Vec<Self>),
    Object(Vec<(Cow<'a, str>, Self)>),
}
impl<'a> Json<'a> {
    /// Of two with the same name the last one counts.
    fn object(mut all: Vec<(Cow<'a, str>, Self)>) -> Self {
        if !all.is_sorted_by(|(a, _), (b, _)| a < b) {
            all.reverse();
            all.sort_by(|(a, _), (b, _)| a.cmp(b));
            all.dedup_by(|(a, _), (b, _)| a == b)
        }
        Self::Object(all)
    }
    fn get(&self, name: &str) -> Option<&Self> {
        let Self::Object(all) = self else { return None };
        all.binary_search_by(|(k, _)| (**k).cmp(name)).ok().map(|at| &all[at].1)
    }
}
/// What goes to another process and back is a tree of its own.
impl From<Json<'_>> for serde_json::Value {
    fn from(v: Json) -> Self {
        match v {
            Json::Null => Self::Null,
            Json::Bool(v) => v.into(),
            Json::Number(n) if n.fract() == 0. && n.abs() < 9e15 => (n as i64).into(),
            Json::Number(n) => n.into(),
            Json::Text(v) => v.into_owned().into(),
            Json::Array(all) => all.into_iter().map(Self::from).collect(),
            Json::Object(all) => Self::Object(all.into_iter().map(|(k, v)| (k.into_owned(), v.into())).collect()),
        }
    }
}
struct Reader;
impl<'a> Visitor<'a> for Reader {
    type Value = Json<'a>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("JSON")
    }
    fn visit_unit<E>(self) -> Result<Json<'a>, E> {
        Ok(Json::Null)
    }
    fn visit_bool<E>(self, v: bool) -> Result<Json<'a>, E> {
        Ok(Json::Bool(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Json<'a>, E> {
        Ok(Json::Number(v as f64))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Json<'a>, E> {
        Ok(Json::Number(v as f64))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Json<'a>, E> {
        Ok(Json::Number(v))
    }
    fn visit_borrowed_str<E>(self, v: &'a str) -> Result<Json<'a>, E> {
        Ok(Json::Text(v.into()))
    }
    fn visit_str<E>(self, v: &str) -> Result<Json<'a>, E> {
        Ok(Json::Text(v.to_owned().into()))
    }
    fn visit_seq<A: SeqAccess<'a>>(self, mut from: A) -> Result<Json<'a>, A::Error> {
        let mut all = Vec::new();
        while let Some(v) = from.next_element()? {
            all.push(v)
        }
        Ok(Json::Array(all))
    }
    fn visit_map<A: MapAccess<'a>>(self, mut from: A) -> Result<Json<'a>, A::Error> {
        let mut all = Vec::new();
        while let Some((name, v)) = from.next_entry()? {
            let Json::Text(name) = name else { continue };
            all.push((name, v))
        }
        Ok(Json::object(all))
    }
}
impl<'a> Deserialize<'a> for Json<'a> {
    fn deserialize<D: Deserializer<'a>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(Reader)
    }
}
/// As Qt writes it: a file that Quickshell wrote isn't another one just because it was written here.
pub(super) fn to_text(v: &Json) -> String {
    let mut text = String::new();
    put(&mut text, v, 1);
    text.push('\n');
    text
}
fn put(to: &mut String, v: &Json, depth: usize) {
    let line = |to: &mut String, depth: usize| {
        to.push('\n');
        to.extend(std::iter::repeat_n("    ", depth))
    };
    match v {
        Json::Array(all) => {
            to.push('[');
            for (at, v) in all.iter().enumerate() {
                if at > 0 {
                    to.push(',')
                }
                line(to, depth);
                put(to, v, depth + 1)
            }
            line(to, depth - 1);
            to.push(']')
        }
        Json::Object(all) => {
            to.push('{');
            for (at, (name, v)) in all.iter().enumerate() {
                if at > 0 {
                    to.push(',')
                }
                line(to, depth);
                *to += &quoted(name);
                *to += ": ";
                put(to, v, depth + 1)
            }
            line(to, depth - 1);
            to.push('}')
        }
        Json::Null => *to += "null",
        Json::Bool(v) => *to += if *v { "true" } else { "false" },
        Json::Text(v) => *to += &quoted(v),
        Json::Number(n) if n.fract() == 0. && n.abs() < 9e15 => *to += &(*n as i64).to_string(),
        Json::Number(n) => {
            let text = serde_json::Number::from_f64(*n).map_or_else(|| "null".into(), |n| n.to_string());
            // An exponent has two digits at least.
            let short = |at: &usize| matches!(&text.as_bytes()[*at..], [b'e', b'-' | b'+', _]);
            match text.len().checked_sub(3).filter(short) {
                Some(at) => *to += &format!("{}0{}", &text[..at + 2], &text[at + 2..]),
                None => *to += &text,
            }
        }
    }
}
fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}
pub fn encode(o: &Obj, v: Value, depth: u32) -> Json<'static> {
    encode_if(o, v, depth, &|_| true)
}
/// Leaves out the members of objects that are undefined or functions, as Qt does where it takes a `QJsonValue`.
pub fn encode_set(o: &Obj, v: Value) -> serde_json::Value {
    encode_if(o, v, 0, &|v| !matches!(v, Value::Undefined) && !o.engine().js().is_function(v)).into()
}
fn encode_if(o: &Obj, v: Value, depth: u32, is_kept: &dyn Fn(&Value) -> bool) -> Json<'static> {
    if depth > 64 {
        return Json::Null;
    }
    let enc = |v| encode_if(o, v, depth + 1, is_kept);
    match v {
        Value::Bool(b) => Json::Bool(b),
        Value::Number(n) => Json::Number(n),
        Value::Date(ms) => dux_engine::iso(ms).map_or(Json::Null, |(date, _)| Json::Text(date.into())),
        Value::Null | Value::Undefined => Json::Null,
        Value::Object(c) => {
            let all = c.ty().declared().map(|s| (c.ty().props[s].name.str().into(), c.get(s)));
            Json::object(all.filter(|(_, v)| is_kept(v)).map(|(k, v)| (k, enc(v))).collect())
        }
        Value::Js(ref r) if !o.engine().js().is_array(r) => {
            if let Some(ms) = o.engine().js().date(r) {
                return enc(Value::Date(ms));
            }
            let entries = o.engine().js().entries(r).into_iter().filter(|(_, v)| is_kept(v));
            Json::object(entries.map(|(k, v)| (k.to_string().into(), enc(v))).collect())
        }
        Value::Array(_) | Value::Js(_) | Value::List(_) => Json::Array(values(o, &v).into_iter().map(enc).collect()),
        _ => Json::Text(v.text().to_string().into()),
    }
}
pub fn decode(o: &Obj, v: &Json) -> Value {
    match v {
        Json::Null => Value::Null,
        Json::Bool(b) => (*b).into(),
        Json::Text(s) => Value::str(s),
        Json::Number(n) => (*n).into(),
        Json::Array(a) => o.engine().js().array(&a.iter().map(|v| decode(o, v)).collect::<Vec<_>>()),
        Json::Object(m) => o.engine().js().object(&m.iter().map(|(k, v)| (&**k, decode(o, v))).collect::<Vec<_>>()),
    }
}
pub fn decode_sent(o: &Obj, v: &serde_json::Value) -> Value {
    use serde_json::Value as Sent;
    match v {
        Sent::Null => Value::Null,
        Sent::Bool(b) => (*b).into(),
        Sent::String(s) => Value::str(s),
        Sent::Number(n) => n.as_f64().unwrap_or_default().into(),
        Sent::Array(a) => o.engine().js().array(&a.iter().map(|v| decode_sent(o, v)).collect::<Vec<_>>()),
        Sent::Object(m) => {
            o.engine().js().object(&m.iter().map(|(k, v)| (&**k, decode_sent(o, v))).collect::<Vec<_>>())
        }
    }
}
pub fn load(o: &Obj, data: &[u8]) {
    if data.is_empty() {
        return;
    }
    let Some(a) = o.state::<Adapter>() else { return };
    // Qt reads past a byte order mark too.
    match serde_json::from_slice::<Json>(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)) {
        Ok(v @ Json::Object(_)) => {
            // A handler can load again in the middle of it.
            let is_within = a.loading.replace(true);
            let had_made = !a.made.borrow().is_empty();
            a.loads.set(a.loads.get() + 1);
            apply(o, a.loads.get(), o, &v);
            a.loading.set(is_within);
            a.start(o);
            if had_made && !is_within && !a.is_settled.get() {
                end_unused(o, a)
            }
        }
        _ => o.warn("Expected a JSON object"),
    }
}
/// Ends what loads made and the adapter no longer holds. Quickshell also ends those for a key that is missing now, and
/// leaves null there. Here they keep their values, as all others do.
fn end_unused(o: &Obj, a: &Adapter) {
    a.is_settled.set(true);
    let load = a.loads.get();
    let mut used = FxHashSet::default();
    reach(o, &mut used);
    let made = a.made.borrow().iter().filter_map(WeakObj::upgrade).collect::<Vec<_>>();
    for c in made.iter().rev().filter(|c| !used.contains(&c.id())) {
        // A handler loaded again. That load did this only if it changed what is held.
        if a.loads.get() != load {
            return end_unused(o, a);
        }
        c.destroy()
    }
    a.made.borrow_mut().retain(|c| c.upgrade().is_some_and(|c| !c.is_destroyed()))
}
fn can_hold(o: &Obj, slot: Slot) -> bool {
    match o.ty().props[slot].ty {
        PropTy::Native(ty) => matches!(ty, Ty::Var | Ty::Object(_) | Ty::List(_)),
        PropTy::Object(_) | PropTy::ListOf(_) => true,
        PropTy::QmlEnum => false,
    }
}
fn reach(o: &Obj, used: &mut FxHashSet<u64>) {
    if !used.insert(o.id()) {
        return;
    }
    for s in o.ty().declared().filter(|s| can_hold(o, *s)) {
        match o.get(s) {
            Value::Object(c) if c.is_class(&OBJECT) => reach(&c, used),
            Value::List(l) => l.to_vec().iter().filter(|c| c.is_class(&OBJECT)).for_each(|c| reach(c, used)),
            _ => {}
        }
    }
}
fn create(adapter: &Obj, o: &Obj, t: ObjTy) -> Result<Obj, Error> {
    let e = o.engine();
    let ty = match t {
        ObjTy::Class(c) => e.native_type(c),
        ObjTy::Qml(origin) => e.qml_type(origin)?,
    };
    let made = Making::start(e, &Recipe::Type(ty), Some(adapter), None, o.ctx().as_ref())?.finish()?;
    adapter.state::<Adapter>().unwrap().made.borrow_mut().push(made.downgrade());
    Ok(made)
}
/// `load`: which one it is. Once a handler has had another text loaded, the rest of this one is old.
fn apply(adapter: &Obj, load: u64, o: &Obj, json: &Json) {
    let is_latest = || adapter.state::<Adapter>().is_some_and(|a| a.loads.get() == load);
    for s in o.ty().declared() {
        if !is_latest() {
            return;
        }
        let prop = &o.ty().props[s];
        let Some(v) = json.get(prop.name.str()) else { continue };
        if let Some(c) = o.obj(s)
            && c.is_class(&OBJECT)
            && matches!(v, Json::Object(_))
        {
            apply(adapter, load, &c, v);
            continue;
        }
        // A list of objects is filled all the same, as in Qt.
        if prop.has(flag::READONLY) && !matches!(prop.ty, PropTy::ListOf(_)) {
            continue;
        }
        let result = match (prop.ty, v) {
            (PropTy::ListOf(t), Json::Array(a)) => {
                let mut items = vec![];
                let before = values(o, &o.get(s));
                for (i, v) in a.iter().enumerate() {
                    let c = if let Some(c) = arg(&before, i).as_object() {
                        c
                    } else {
                        match create(adapter, o, t) {
                            Ok(c) => c,
                            Err(e) => {
                                o.engine().warn(&e);
                                continue;
                            }
                        }
                    };
                    apply(adapter, load, &c, v);
                    items.push(c)
                }
                if !is_latest() {
                    return;
                }
                // Into the list that is there: a detached one would tell nobody of its changes.
                o.write(s, Value::List(ObjList::detached(items)))
            }
            (PropTy::Object(t), Json::Object(_)) => create(adapter, o, t).and_then(|c| {
                apply(adapter, load, &c, v);
                if is_latest() { o.write(s, c.into()) } else { Ok(()) }
            }),
            (PropTy::Native(Ty::Seq(_)), Json::Array(a)) => {
                o.write(s, a.iter().map(|v| decode(o, v)).collect::<Vec<_>>().into())
            }
            _ => o.write(s, decode(o, v)),
        };
        if let Err(e) = result {
            o.engine().warn(&e)
        }
    }
}
