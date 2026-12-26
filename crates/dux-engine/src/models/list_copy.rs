//! A `ListModel` as plain data, for a `WorkerScript`, and how a changed copy goes back into the model.

use std::rc::Rc;

use rustc_hash::FxHashSet;

use super::item_model;
use super::list_model::{Kind, LIST_MODEL, Row, list_model, place_of, remove_rows, row_changed, state, tell};
use crate::atom::Atom;
use crate::model::Change;
use crate::object::Obj;
use crate::value::Value;
use crate::worker::{self, Data};

/// Rows are the same ones in the model and its copy when their numbers are.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Table {
    dynamic: bool,
    roles: Vec<(String, Kind)>,
    rows: Vec<(u64, Vec<Data>)>,
}

pub(crate) fn copy(o: &Obj) -> Table {
    let s = state(o);
    let roles = s.roles.borrow().clone();
    let rows = s.rows.borrow().clone();
    let rows = rows.iter().map(|row| {
        if row.id.get() == 0 {
            row.id.set(worker::unique(o.engine()));
        }
        (row.id.get(), roles.iter().enumerate().map(|(i, (_, k))| cell(o, &row.value(i), *k)).collect())
    });
    let rows = rows.collect();
    Table { dynamic: s.dynamic.get(), roles: roles.iter().map(|(n, k)| (n.str().to_string(), *k)).collect(), rows }
}

/// How often the model changed, as far as it knows. `None` where values in it can change without it.
pub(crate) fn edits(o: &Obj) -> Option<u64> {
    let s = state(o);
    let plain = s.roles.borrow().iter().all(|(_, k)| !matches!(k, Kind::List | Kind::VariantMap));
    plain.then(|| s.edits.get())
}

fn cell(o: &Obj, v: &Value, k: Kind) -> Data {
    match (k, v) {
        (Kind::QObject | Kind::Function, _) => Data::Kept,
        (_, Value::Object(m)) if m.is_class(&LIST_MODEL) => Data::List(copy(m)),
        _ => worker::pack(o.engine(), v, &mut |_| Data::Kept, 0),
    }
}

/// Makes the model what the table is, and tells its views only of what is different. Whether anything is.
pub(crate) fn apply(o: &Obj, t: &Table) -> bool {
    let s = state(o);
    let before = s.rows.borrow().len();
    let mut changed = false;
    s.dynamic.set(t.dynamic);
    let roles: Vec<usize> = t.roles.iter().map(|(n, k)| place_of(s, Atom::new(n), *k)).collect();

    let wanted: FxHashSet<u64> = t.rows.iter().map(|r| r.0).collect();
    let mut at = 0;
    loop {
        let Some(id) = s.rows.borrow().get(at).map(|r| r.id.get()) else { break };
        if wanted.contains(&id) {
            at += 1;
        } else {
            remove_rows(o, at..at + 1);
            changed = true;
        }
    }

    let known: FxHashSet<u64> = s.rows.borrow().iter().map(|r| r.id.get()).collect();
    for (i, (id, cells)) in t.rows.iter().enumerate() {
        let from = s.rows.borrow().iter().skip(i).position(|r| r.id.get() == *id).filter(|_| known.contains(id));
        match from {
            Some(0) => {}
            Some(n) => {
                let c = Change::Move { from: i + n, to: i, count: 1 };
                item_model::before(o, &c);
                {
                    let mut rows = s.rows.borrow_mut();
                    let row = rows.remove(i + n);
                    rows.insert(i, row);
                }
                tell(o, &c);
                changed = true;
            }
            None => {
                let row = Rc::new(Row::default());
                row.id.set(*id);
                for (role, d) in roles.iter().zip(cells) {
                    put(o, &row, *role, d);
                }
                let at = i.min(s.rows.borrow().len());
                let c = Change::Insert { at, count: 1 };
                item_model::before(o, &c);
                s.rows.borrow_mut().insert(at, row);
                tell(o, &c);
                changed = true;
                continue;
            }
        }
        // A view may have changed the model.
        let Some(row) = s.rows.borrow().get(i).cloned() else { continue };
        let new: Vec<Atom> = roles
            .iter()
            .zip(cells)
            .filter(|(role, d)| put(o, &row, **role, d))
            .filter_map(|(role, _)| s.roles.borrow().get(*role).map(|r| r.0))
            .collect();
        if !new.is_empty() {
            changed = true;
            row_changed(o, i, &row, new, true);
        }
    }
    if s.rows.borrow().len() != before {
        o.announce(list_model::COUNT);
    }
    changed
}

/// Puts a value in a row, when it is another one.
fn put(o: &Obj, row: &Row, role: usize, d: &Data) -> bool {
    let old = row.value(role);
    let old_list = if let Value::Object(m) = &old { Some(m).filter(|m| m.is_class(&LIST_MODEL)) } else { None };
    let v = match (d, old_list) {
        (Data::Kept, _) => return false,
        (Data::List(t), Some(m)) => return apply(m, t),
        (Data::List(t), None) => {
            let m = Obj::of(o.engine(), &LIST_MODEL);
            m.set_parent(Some(o));
            apply(&m, t);
            Value::Object(m)
        }
        _ => {
            let kind = state(o).roles.borrow().get(role).map_or(Kind::VariantMap, |r| r.1);
            if cell(o, &old, kind) == *d {
                return false;
            }
            worker::unpack(o.engine(), d, &mut |_, _| Value::Undefined)
        }
    };
    let gone = old_list.cloned();
    {
        let mut values = row.values.borrow_mut();
        if values.len() <= role {
            values.resize(role + 1, Value::Undefined);
        }
        values[role] = v;
    }
    if let Some(m) = gone {
        m.destroy_later();
    }
    true
}
