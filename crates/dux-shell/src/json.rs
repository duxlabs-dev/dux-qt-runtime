// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{
    Making, Recipe, SigId, Ty, WeakObj,
    types::{ObjTy, PropTy},
};
use serde_json::Value as Json;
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
                listen_within(&root, &o.get(slot));
                if !root.state::<Adapter>().unwrap().loading.get() {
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
pub fn encode(o: &Obj, v: Value, depth: u32) -> Json {
    if depth > 64 {
        return Json::Null;
    }
    let enc = |v| encode(o, v, depth + 1);
    match v {
        Value::Bool(b) => b.into(),
        Value::Number(n) if n.fract() == 0. && n.abs() < 9e15 => (n as i64).into(),
        Value::Number(n) => n.into(),
        Value::Null | Value::Undefined => Json::Null,
        Value::Object(c) => {
            Json::Object(c.ty().declared().map(|s| (c.ty().props[s].name.to_string(), enc(c.get(s)))).collect())
        }
        Value::Js(ref r) if !o.engine().js().is_array(r) => {
            Json::Object(o.engine().js().entries(r).into_iter().map(|(k, v)| (k.to_string(), enc(v))).collect())
        }
        Value::Array(_) | Value::Js(_) | Value::List(_) => Json::Array(values(o, &v).into_iter().map(enc).collect()),
        _ => Json::String(v.text().to_string()),
    }
}
pub fn decode(o: &Obj, v: &Json) -> Value {
    match v {
        Json::Null => Value::Null,
        Json::Bool(b) => (*b).into(),
        Json::String(s) => Value::str(s),
        Json::Number(n) => n.as_f64().unwrap_or_default().into(),
        Json::Array(a) => o.engine().js().array(&a.iter().map(|v| decode(o, v)).collect::<Vec<_>>()),
        Json::Object(m) => {
            o.engine().js().object(&m.iter().map(|(k, v)| (k.as_str(), decode(o, v))).collect::<Vec<_>>())
        }
    }
}
pub fn load(o: &Obj, data: &[u8]) {
    if data.is_empty() {
        return;
    }
    let Some(a) = o.state::<Adapter>() else { return };
    match serde_json::from_slice::<Json>(data) {
        Ok(v @ Json::Object(_)) => {
            a.loading.set(true);
            apply(o, &v);
            a.loading.set(false);
            a.start(o)
        }
        _ => o.warn("Expected a JSON object"),
    }
}
fn create(o: &Obj, t: ObjTy) -> Result<Obj, Error> {
    let e = o.engine();
    let ty = match t {
        ObjTy::Class(c) => e.native_type(c),
        ObjTy::Qml(origin) => e.qml_type(origin)?,
    };
    Making::start(e, &Recipe::Type(ty), Some(o), None, o.ctx().as_ref())?.finish()
}
pub fn apply(o: &Obj, json: &Json) {
    for s in o.ty().declared() {
        let prop = &o.ty().props[s];
        let Some(v) = json.get(prop.name.str()) else { continue };
        if let Some(c) = o.obj(s)
            && c.is_class(&OBJECT)
            && v.is_object()
        {
            apply(&c, v);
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
                        match create(o, t) {
                            Ok(c) => c,
                            Err(e) => {
                                o.engine().warn(&e);
                                continue;
                            }
                        }
                    };
                    apply(&c, v);
                    items.push(c)
                }
                // Into the list that is there: a detached one would tell nobody of its changes.
                o.write(s, Value::List(ObjList::detached(items)))
            }
            (PropTy::Object(t), Json::Object(_)) => create(o, t).and_then(|c| {
                apply(&c, v);
                o.write(s, c.into())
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
