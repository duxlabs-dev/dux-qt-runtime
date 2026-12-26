//! TableModel maps each column and Qt role to a row key or a JS getter.
use super::*;
mod tree;
use dux_engine::{
    Atom, Error, Native, Slot, WeakObj, class,
    model::{Change, Model, Watcher, Watchers},
    models::{
        chooser, index,
        item_model::{self, ITEM_MODEL},
    },
};
type R = Result<Value, Error>;
class! {
    pub TABLE "TableModel":ITEM_MODEL,mod t{
        state: |o|Rc::new(Table{me:o.downgrade(),watchers:Watchers::default(),fields:Default::default()});
        default:"columns";
        props{
            NC "columnCount":Ty::Int,flag::READONLY;
            COLUMNS "columns":Ty::List("TableModelColumn");
            NR "rowCount":Ty::Int,flag::READONLY;
            ROWS "rows":Ty::Array;
        }
        methods{
            "index"=>index::make;
            "hasIndex"=>index::has;
            "flags"=>|_,_|Ok(SELECTABLE_EDITABLE_ENABLED.into());
            "data"=>|o,a|{
                let Some((r,c))=index::position(o,&arg(a,0))else{return Ok(Value::Undefined)};
                Ok(get(o,&[r],c,role(a.get(1))))
            };
            "setData"=>|o,a|{
                let Some((r,c))=index::position(o,&arg(a,0))else{return Ok(false.into())};
                Ok(set(o,r,c,role(a.get(2)),arg(a,1)).into())
            };
            "getRow"=>|o,a|{
                let Some(i)=checked(o,"getRow",arg(a,0).number() as i32,false)else{return Ok(Value::Undefined)};
                Ok(copy(o,&rows(o)[i]))
            };
            "appendRow"=>|o,a|store(o,"appendRow",o.num(NR) as i32,arg(a,0));
            "insertRow"=>|o,a|store(o,"insertRow",arg(a,0).number() as i32,arg(a,1));
            "setRow"=>|o,a|store(o,"setRow",arg(a,0).number() as i32,arg(a,1));
            "moveRow"=>move_rows;
            "removeRow"=>remove;
            "clear"=>|o,_|{if o.num(NR)>0.{publish(o,vec![], Change::Reset)}Ok(Value::Undefined)};
        }
    }
}
use t::*;
const SELECTABLE_EDITABLE_ENABLED: i32 = 1 | 2 | 32;
class! {
    pub COLUMN "TableModelColumn":dux_engine::builtin::QT_OBJECT,mod col{
        props{
            DISPLAY "display":Ty::Var;
            DECORATION "decoration":Ty::Var;
            EDIT "edit":Ty::Var;
            TOOL_TIP "toolTip":Ty::Var;
            STATUS_TIP "statusTip":Ty::Var;
            WHATS_THIS "whatsThis":Ty::Var;
            FONT "font":Ty::Var;
            ALIGN "textAlignment":Ty::Var;
            BACKGROUND "background":Ty::Var;
            FOREGROUND "foreground":Ty::Var;
            CHECK "checkState":Ty::Var;
            TEXT "accessibleText":Ty::Var;
            DESCRIPTION "accessibleDescription":Ty::Var;
            SIZE "sizeHint":Ty::Var;
        }
    }
}
fn role(v: Option<&Value>) -> usize {
    match v {
        Some(Value::String(s)) => COLUMN.props.iter().position(|p| p.name == &**s).unwrap_or(usize::MAX),
        Some(v) => usize::try_from(v.number() as i32).unwrap_or(usize::MAX),
        None => 0,
    }
}
fn rows(o: &Obj) -> Rc<Vec<Value>> {
    if let Value::Array(a) = o.get(ROWS) { a } else { Rc::default() }
}
fn columns(o: &Obj) -> dux_engine::ObjList {
    let Value::List(l) = o.get(COLUMNS) else { unreachable!() };
    l
}
fn copy(o: &Obj, v: &Value) -> Value {
    let js = o.engine().js();
    let Value::Js(r) = v else { return v.clone() };
    if js.is_array(r) {
        return js.array(&array(o, v));
    }
    js.object(&js.entries(r).iter().map(|(k, v)| (&**k, v.clone())).collect::<Vec<_>>())
}
fn mapping(o: &Obj, c: usize, role: usize) -> Value {
    if role >= COLUMN.props.len() {
        return Value::Undefined;
    }
    columns(o).get(c).map_or(Value::Undefined, |col| col.get(col::DISPLAY + role))
}
fn get(o: &Obj, path: &[usize], c: usize, role: usize) -> Value {
    let row = tree::node(o, path);
    if matches!(row, Value::Undefined) {
        return Value::Undefined;
    }
    let js = o.engine().js();
    let key = mapping(o, c, role);
    if js.is_function(&key) {
        return o.engine().call(&key, &Value::Object(o.clone()), &[index::at_path(o, path, c)]).unwrap_or_else(|e| {
            o.engine().warn(&e);
            Value::Undefined
        });
    }
    let Some(key) = key.as_str() else { return Value::Undefined };
    match row {
        Value::Js(obj) => js.get(&obj, key),
        Value::Object(obj) => obj.get_named(key).unwrap_or_default(),
        _ => Value::Undefined,
    }
}
fn set(o: &Obj, r: usize, c: usize, role: usize, v: Value) -> bool {
    let Value::String(key) = mapping(o, c, role) else { return false };
    if let Some(field) = table(o).fields.borrow().get(&key).copied()
        && let Some((text, kind)) = field.invalid(&v)
    {
        let role = COLUMN.props[role].name;
        o.warn(&format!("setData(): failed converting value QVariant(QString, {text:?}) set at row {r} column {c} with role \"{role}\" to \"{kind}\""));
        return false;
    }
    let mut all = rows(o);
    let Some(row) = Rc::make_mut(&mut all).get_mut(r) else { return false };
    let js = o.engine().js();
    *row = copy(o, row);
    let ok = js.with(|ctx| {
        let obj = js.to_js(ctx, row);
        let value = js.to_js(ctx, &v);
        ctx.set(obj, &key, value).is_ok()
    });
    if !ok {
        return false;
    }
    o.set_quiet(ROWS, Value::Array(all));
    let idx = index::at(o, r, c);
    o.emit(item_model::item_model::DATA_CHANGED, &[idx.clone(), idx, Value::from(vec![Value::from(role)])]);
    table(o).watchers.tell(&Change::Data { at: r, count: 1, roles: vec![Atom::new(COLUMN.props[role].name)] });
    o.announce(ROWS);
    true
}
fn checked(o: &Obj, method: &str, i: i32, allow_end: bool) -> Option<usize> {
    let len = o.num(NR) as i32;
    if i < 0 {
        o.warn(&format!("{method}(): \"rowIndex\" cannot be negative"))
    } else if i > len || !allow_end && i == len {
        let kind = if allow_end { "greater than" } else { "greater than or equal to" };
        o.warn(&format!("{method}(): \"rowIndex\" {i} is {kind} rowCount() of {len}"))
    } else {
        return Some(i as usize);
    }
    None
}
fn store(o: &Obj, method: &str, i: i32, v: Value) -> R {
    let Some(at) = checked(o, method, i, true) else { return Ok(Value::Undefined) };
    let js = o.engine().js();
    let entries = if let Value::Js(r) = &v { js.entries(r) } else { vec![] };
    let n = entries.len();
    let required = columns(o).len();
    if n < required {
        o.warn(&format!("{method}(): expected {required} columns, but only got {n}"));
        return Ok(Value::Undefined);
    }
    for c in 0..required {
        for role in 0..COLUMN.props.len() {
            let Value::String(key) = mapping(o, c, role) else { continue };
            let Some(field) = table(o).fields.borrow().get(&key).copied() else { continue };
            let Some((_, value)) = entries.iter().find(|(k, _)| *k == key) else {
                o.warn(&format!("{method}(): expected a property named \"{key}\" in row"));
                return Ok(Value::Undefined);
            };
            if let Some((text, kind)) = field.invalid(value) {
                o.warn(&format!("{method}(): failed converting value \"QVariant(QString, {text})\" set at column {c} with role \"QString\" to \"{kind}\""));
                return Ok(Value::Undefined);
            }
        }
    }
    let v = copy(o, &v);
    let mut all = Rc::unwrap_or_clone(rows(o));
    if at > all.len() {
        return Ok(Value::Undefined);
    }
    if method == "setRow" && at < all.len() {
        all[at] = v;
        publish(o, all, Change::Data { at, count: 1, roles: vec![] })
    } else {
        all.insert(at, v);
        publish(o, all, Change::Insert { at, count: 1 })
    }
    Ok(Value::Undefined)
}
fn remove(o: &Obj, a: &[Value]) -> R {
    let Some(at) = checked(o, "removeRow", arg(a, 0).number() as i32, false) else { return Ok(Value::Undefined) };
    let count = a.get(1).map_or(1, |v| v.number() as usize);
    let mut all = Rc::unwrap_or_clone(rows(o));
    if count == 0 || count > all.len() - at {
        o.warn("removeRow(): invalid row count");
        return Ok(Value::Undefined);
    }
    all.drain(at..at + count);
    publish(o, all, Change::Remove { at, count });
    Ok(Value::Undefined)
}
fn move_rows(o: &Obj, a: &[Value]) -> R {
    let Some(from) = checked(o, "moveRow", arg(a, 0).number() as i32, false) else { return Ok(Value::Undefined) };
    let Some(to) = checked(o, "moveRow", arg(a, 1).number() as i32, false) else { return Ok(Value::Undefined) };
    let count = a.get(2).map_or(1, |v| v.number() as usize);
    let mut all = Rc::unwrap_or_clone(rows(o));
    if count == 0 || count > all.len() - from.max(to) {
        o.warn("moveRow(): invalid row count");
        return Ok(Value::Undefined);
    }
    if from < to {
        all[from..to + count].rotate_left(count)
    } else {
        all[to..from + count].rotate_right(count)
    }
    publish(o, all, Change::Move { from, to, count });
    Ok(Value::Undefined)
}
fn publish(o: &Obj, all: Vec<Value>, change: Change) {
    item_model::before(o, &change);
    let n = all.len();
    o.set_quiet(ROWS, Value::from(all));
    if table(o).fields.borrow().is_empty() {
        table(o).infer(o)
    }
    o.set(NR, n);
    item_model::after(o, &change);
    table(o).watchers.tell(&change);
    o.announce(ROWS)
}
// Qt checks conversion against the original column type, but stores the
// input value (including numeric strings) unchanged.
#[derive(Clone, Copy)]
enum Field {
    Int,
    Double,
    Other,
}
impl Field {
    fn invalid(self, v: &Value) -> Option<(&str, &'static str)> {
        let Value::String(text) = v else { return None };
        match self {
            Self::Int if text.trim().parse::<i32>().is_err() => Some((text, "int")),
            Self::Double if text.trim().parse::<f64>().is_err() => Some((text, "double")),
            _ => None,
        }
    }
}
struct Table {
    me: WeakObj,
    watchers: Watchers,
    fields: std::cell::RefCell<BTreeMap<Rc<str>, Field>>,
}
impl Table {
    fn infer(&self, o: &Obj) {
        let entries = match rows(o).first() {
            Some(Value::Js(r)) => o.engine().js().entries(r),
            _ => vec![],
        };
        self.fields.replace(
            entries
                .into_iter()
                .map(|(key, value)| {
                    let field = match value {
                        Value::Number(x) if x == f64::from(x as i32) => Field::Int,
                        Value::Number(_) => Field::Double,
                        _ => Field::Other,
                    };
                    (key, field)
                })
                .collect(),
        );
    }
}
fn table(o: &Obj) -> &Table {
    o.state().unwrap()
}
impl Model for Table {
    fn count(&self) -> usize {
        self.me.upgrade().map_or(0, |o| rows(&o).len())
    }
    fn columns(&self) -> usize {
        self.me.upgrade().map_or(0, |o| columns(&o).len())
    }
    fn child_count(&self, path: &[usize]) -> usize {
        if path.is_empty() {
            return self.count();
        }
        self.me.upgrade().filter(|o| o.is_class(&tree::TREE)).map_or(0, |o| tree::child_count(&o, path))
    }
    fn tree_cell(&self, path: &[usize], c: usize, role: usize) -> Value {
        if let [r] = path {
            return self.cell(*r, c, role);
        }
        self.me.upgrade().map_or(Value::Undefined, |o| get(&o, path, c, role))
    }
    fn roles(&self) -> Vec<Atom> {
        let Some(o) = self.me.upgrade() else { return vec![] };
        let all = columns(&o).to_vec();
        COLUMN
            .props
            .iter()
            .enumerate()
            .filter(|(i, _)| all.iter().any(|c| !c.get(col::DISPLAY + i).is_nullish()))
            .map(|(_, p)| Atom::new(p.name))
            .collect()
    }
    fn data(&self, r: usize, name: Atom) -> Value {
        self.cell(r, 0, self.role(name).unwrap_or(usize::MAX))
    }
    fn role(&self, name: Atom) -> Option<usize> {
        COLUMN.props.iter().position(|p| *name.str() == *p.name)
    }
    fn set_cell(&self, r: usize, c: usize, role: usize, v: Value) -> bool {
        self.me.upgrade().is_some_and(|o| set(&o, r, c, role, v))
    }
    fn cell(&self, r: usize, c: usize, role: usize) -> Value {
        let Some(o) = self.me.upgrade() else { return Value::Undefined };
        if c >= columns(&o).len() {
            o.warn("data(): invalid QModelIndex");
            return Value::Undefined;
        }
        get(&o, &[r], c, role)
    }
    fn set_data(&self, r: usize, name: Atom, v: Value) -> bool {
        self.set_cell(r, 0, self.role(name).unwrap_or(usize::MAX), v)
    }
    fn watch(&self, w: &Watcher) {
        self.watchers.add(w)
    }
}
impl Native for Table {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
    fn complete(&self, o: &Obj) {
        self.infer(o);
        o.set(NC, self.columns());
        o.set(NR, self.count())
    }
    dux_engine::filter_slots!(|self, o, slot, value| {
        ROWS if o.is_complete() && !o.get(slot).same(&value) => { item_model::before(o, &Change::Reset) }
    });
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if slot == ROWS && o.is_complete() {
            self.infer(o);
            o.set(NR, self.count());
            item_model::after(o, &Change::Reset);
            self.watchers.tell(&Change::Reset)
        }
    }
    fn list_changed(&self, o: &Obj, slot: Slot) {
        if slot == COLUMNS && o.is_complete() {
            o.set(NC, self.columns());
            self.watchers.tell(&Change::Reset)
        }
    }
}
pub fn register(e: &Engine) {
    e.register(
        "Qt.labs.qmlmodels",
        &["QtQml"],
        &[
            ("TableModel", &TABLE),
            ("TreeModel", &tree::TREE),
            ("TableModelColumn", &COLUMN),
            ("DelegateChooser", &chooser::DELEGATE_CHOOSER),
            ("DelegateChoice", &chooser::DELEGATE_CHOICE),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const TABLE: &str = "import Qt.labs.qmlmodels
        TableModel {
            property var cell: data(index(0, 0), 'display')
            TableModelColumn { display: () => { throw new Error('no') } }
            rows: [{ a: 1 }]
        }";
    const TREE: &str = "import Qt.labs.qmlmodels
        TreeModel {
            property var cell: data(index([0], 0), 'display')
            TableModelColumn { display: () => { throw new Error('no') } }
            rows: [{ a: 1 }]
        }";

    #[test]
    fn a_column_that_throws_is_told() {
        for qml in [TABLE, TREE] {
            let e = Engine::new(crate::tests::Document(qml));
            register(&e);
            let told = Rc::new(RefCell::new(vec![]));
            let to = told.clone();
            e.on_warning(move |e| to.borrow_mut().push(e.to_string()));
            let o = e.create("file:///Main.qml").unwrap();
            assert!(!told.borrow().is_empty() && told.borrow().iter().all(|w| w.contains("Error: no")), "{told:?}");
            o.destroy();
            e.shut_down()
        }
    }
}
