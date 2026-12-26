//! Qt.labs.qmlmodels.TreeModel stores a node's children in its "rows" field.
//! Copy the path to the edited node so objects from the original JS array stay intact.
use super::*;
class! {pub TREE "TreeModel":TABLE,mod tree{
    default:"columns";
    methods{
        "index"=>|o,a|{
            let path=array(o,&arg(a,0)).iter().map(|v|v.number()as i32 as usize).collect::<Vec<_>>();
            Ok(index::at_path(o,&path,position(a,1)))
        };
        "rowCount"=>|o,a|Ok(index::path(o,&arg(a,0)).map_or_else(||rows(o).len(),|(p,_)|children(o,&p).len()).into());
        "getRow"=>|o,a|Ok(index::path(o,&arg(a,0)).map_or(Value::Undefined,|(path,_)|copy(o,&node(o,&path))));
        "appendRow"=>|o,a|insert(o,a,None);
        "insertRow"=>|o,a|insert(o,a.get(1..).unwrap_or_default(),Some(arg(a,0).number()as i32 as usize));
        "removeRow"=>|o,a|replace(o,a,None);
        "setRow"=>|o,a|replace(o,a,Some(arg(a,1)));
        "data"=>|o,a|Ok(index::path(o,&arg(a,0)).map_or(Value::Undefined,|(p,c)|get(o,&p,c,role(a.get(1)))));
        "setData"=>|o,a|{
            let Some((p,c))=index::path(o,&arg(a,0))else{return Ok(false.into())};
            let Value::String(key)=mapping(o,c,role(a.get(2)))else{return Ok(false.into())};
            let row=with_field(o,&node(o,&p),&key,arg(a,1));
            replace(o,a,Some(row))?;
            Ok(true.into())
        };
    }
}}
pub(super) fn node(o: &Obj, path: &[usize]) -> Value {
    let mut row = Value::Undefined;
    for (n, &i) in path.iter().enumerate() {
        row = if n == 0 {
            rows(o).get(i).cloned().unwrap_or_default()
        } else {
            let Value::Js(r) = row else { return Value::Undefined };
            let js = o.engine().js();
            let Value::Js(list) = js.get(&r, "rows") else { return Value::Undefined };
            js.get(&list, &i.to_string())
        };
    }
    row
}
fn children(o: &Obj, path: &[usize]) -> Vec<Value> {
    if path.is_empty() {
        return rows(o).as_ref().clone();
    }
    let Value::Js(r) = node(o, path) else { return vec![] };
    array(o, &o.engine().js().get(&r, "rows"))
}
pub(super) fn child_count(o: &Obj, path: &[usize]) -> usize {
    let js = o.engine().js();
    let Value::Js(row) = node(o, path) else { return 0 };
    match js.get(&row, "rows") {
        Value::Js(list) if js.is_array(&list) => js.get(&list, "length").number() as usize,
        _ => 0,
    }
}
fn with_field(o: &Obj, row: &Value, k: &str, v: Value) -> Value {
    let row = copy(o, row);
    let js = o.engine().js();
    js.with(|ctx| {
        let obj = js.to_js(ctx, &row);
        let value = js.to_js(ctx, &v);
        let _ = ctx.set(obj, k, value);
    });
    row
}
fn store_rows(o: &Obj, path: &[usize], mut list: Vec<Value>) {
    for n in (0..path.len()).rev() {
        let mut parent = children(o, &path[..n]);
        let Some(row) = parent.get_mut(path[n]) else { return };
        *row = with_field(o, row, "rows", o.engine().js().array(&list));
        list = parent
    }
    o.set(ROWS, Value::Array(Rc::new(list)))
}
fn store_edit(o: &Obj, path: &[usize], list: Vec<Value>, change: Change) {
    if path.is_empty() {
        return publish(o, list, change);
    }
    // A change can't name a parent, so one below a row is told as a reset.
    store_rows(o, path, list)
}
fn insert(o: &Obj, a: &[Value], at: Option<usize>) -> R {
    let path = if a.len() > 1 { index::path(o, &a[0]).map_or(vec![], |i| i.0) } else { vec![] };
    let mut list = children(o, &path);
    let pos = at.unwrap_or(list.len());
    if pos <= list.len()
        && let Some(v) = a.last()
    {
        list.insert(pos, copy(o, v));
        store_edit(o, &path, list, Change::Insert { at: pos, count: 1 });
    }
    Ok(Value::Undefined)
}
fn replace(o: &Obj, a: &[Value], row: Option<Value>) -> R {
    if let Some((mut p, _)) = index::path(o, &arg(a, 0))
        && let Some(i) = p.pop()
    {
        let mut list = children(o, &p);
        let Some(row) = row else {
            list.remove(i);
            store_edit(o, &p, list, Change::Remove { at: i, count: 1 });
            return Ok(Value::Undefined);
        };
        list[i] = copy(o, &row);
        store_rows(o, &p, list);
    }
    Ok(Value::Undefined)
}
