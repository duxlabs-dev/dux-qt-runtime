// Ported from dux-qt-runtime (LGPL-3.0-only).
use super::*;
use dux_engine::{
    Making, Recipe, SigId, Ty,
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
    }
}
#[derive(Default)]
struct Adapter {
    loading: Cell<bool>,
    connections: RefCell<Vec<(dux_engine::WeakObj, u64)>>,
}
impl Native for Adapter {
    fn complete(&self, o: &Obj) {
        self.listen(o)
    }
}
impl Adapter {
    fn listen(&self, o: &Obj) {
        for (w, id) in self.connections.take() {
            w.disconnect(id);
        }
        self.connect(o, o, &mut std::collections::HashSet::new())
    }
    fn connect(&self, root: &Obj, o: &Obj, seen: &mut std::collections::HashSet<u64>) {
        if !seen.insert(o.id()) {
            return;
        }
        for i in o.ty().declared() {
            let w = root.downgrade();
            let id = o.on(SigId::changed(i), move |_, _| {
                if let Some(root) = w.upgrade() {
                    let state = root.state::<Adapter>().unwrap();
                    if !state.loading.get() {
                        state.listen(&root);
                        root.emit(base::UPDATE, &[])
                    }
                }
            });
            self.connections.borrow_mut().push((o.downgrade(), id));
            match o.get(i) {
                Value::Object(c) if c.is_class(&OBJECT) => self.connect(root, &c, seen),
                Value::List(l) => {
                    for c in l.to_vec() {
                        if c.is_class(&OBJECT) {
                            self.connect(root, &c, seen)
                        }
                    }
                }
                _ => {}
            }
        }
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
            a.listen(o)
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
                o.set(s, Value::List(ObjList::detached(items)));
                Ok(())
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
