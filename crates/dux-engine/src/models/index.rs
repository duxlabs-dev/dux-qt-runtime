//! Model indices with an optional parent path. Like the views, they refer to a model without owning it.
use crate::{Engine, Error, Native, Obj, Slot, Value, WeakObj, class};
use std::cell::RefCell;
use std::rc::Rc;
type R = Result<Value, Error>;
class! {
    INDEX "QModelIndex",mod idx{
        state: |_|Rc::new(Index::default());
        props {
            ROW "row":Ty::Int,flag::READONLY=>Def::Num(-1.);
            COLUMN "column":Ty::Int,flag::READONLY=>Def::Num(-1.);
            PARENT "parent":Ty::Var,flag::READONLY|flag::COMPUTED;
            VALID "valid":Ty::Bool,flag::READONLY;
            MODEL "model":Ty::Object(""),flag::READONLY|flag::COMPUTED;
            INTERNAL "internalId":Ty::Int,flag::READONLY;
        }
        methods{
            "data"=>|o,a|Ok(o.obj(idx::MODEL).map_or(Value::Undefined,|m|read(&m,o,a.first())));
        }
    }
}
#[derive(Default)]
struct Index(RefCell<WeakObj>, RefCell<Vec<usize>>);
impl Native for Index {
    fn printed(&self, o: &Obj) -> Option<String> {
        let Some(m) = self.0.borrow().upgrade() else {
            let kind = if o.num(idx::INTERNAL) == 1.0 { "QPersistentModelIndex" } else { "QModelIndex" };
            return Some(format!("{kind}()"));
        };
        Some(format!("QModelIndex({},{},0x0,{m})", o.num(idx::ROW), o.num(idx::COLUMN)))
    }

    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            idx::PARENT => match self.0.borrow().upgrade() {
                Some(m) if !self.1.borrow().is_empty() => snapshot_at(&m, &self.1.borrow(), 0),
                _ => invalid(o.engine()),
            },
            idx::MODEL => Value::object(self.0.borrow().upgrade()),
            _ => Value::Undefined,
        }
    }
}
fn object(e: &Engine) -> Obj {
    let o = Obj::of(e, &INDEX);
    o.set_script_owned(true);
    o
}
pub fn invalid(e: &Engine) -> Value {
    Value::Object(object(e))
}
pub fn at(model: &Obj, row: usize, column: usize) -> Value {
    if let Some(m) = model.as_model()
        && row < m.count()
        && column < m.columns()
    {
        return snapshot(model, row, column);
    }
    invalid(model.engine())
}
/// Model observers receive removals after the edit. The previous index passed
/// to their signal handlers still refers to the original row.
pub fn snapshot(model: &Obj, row: usize, column: usize) -> Value {
    snapshot_at(model, &[row], column)
}
pub fn snapshot_at(model: &Obj, path: &[usize], column: usize) -> Value {
    let Some((&row, parents)) = path.split_last() else { return invalid(model.engine()) };
    let o = object(model.engine());
    let index = o.state::<Index>().unwrap();
    index.0.replace(model.downgrade());
    index.1.replace(parents.to_vec());
    o.set_quiet(idx::ROW, row);
    o.set_quiet(idx::COLUMN, column);
    o.set_quiet(idx::VALID, true);
    Value::Object(o)
}
pub fn at_path(model: &Obj, path: &[usize], col: usize) -> Value {
    if let Some((&row, parents)) = path.split_last()
        && let Some(m) = model.as_model()
        && col < m.columns()
        && row < m.child_count(parents)
    {
        return snapshot_at(model, path, col);
    }
    invalid(model.engine())
}
pub fn path(model: &Obj, v: &Value) -> Option<(Vec<usize>, usize)> {
    let i = v.as_object()?;
    let index = i.state::<Index>()?;
    if index.0.borrow().upgrade().as_ref() != Some(model) {
        return None;
    }
    let mut path = index.1.borrow().clone();
    let (row, col) = (i.num(idx::ROW) as usize, i.num(idx::COLUMN) as usize);
    let m = model.as_model()?;
    if row >= m.child_count(&path) || col >= m.columns() {
        return None;
    }
    path.push(row);
    Some((path, col))
}
/// The row and column of an index that isn't below a row.
pub fn position(model: &Obj, v: &Value) -> Option<(usize, usize)> {
    let i = v.as_object()?;
    let index = i.state::<Index>()?;
    if index.0.borrow().upgrade().as_ref() != Some(model) || !index.1.borrow().is_empty() {
        return None;
    }
    let m = model.as_model()?;
    let (row, col) = (i.num(idx::ROW) as usize, i.num(idx::COLUMN) as usize);
    (row < m.count() && col < m.columns()).then_some((row, col))
}
fn coords(a: &[Value]) -> (usize, usize) {
    let part = |i: usize| a.get(i).and_then(|v| usize::try_from(v.number() as i32).ok()).unwrap_or(usize::MAX);
    (part(0), part(1))
}
pub fn make(o: &Obj, a: &[Value]) -> R {
    let (row, column) = coords(a);
    Ok(at(o, row, column))
}
pub fn has(o: &Obj, a: &[Value]) -> R {
    let (row, col) = coords(a);
    Ok(o.as_model().is_some_and(|m| row < m.count() && col < m.columns()).into())
}
pub(crate) fn parent(o: &Obj, index: &Value) -> Value {
    let index = index.as_object().filter(|i| i.is_class(&INDEX));
    index.map_or_else(|| invalid(o.engine()), |i| i.get(idx::PARENT))
}
pub(crate) fn sibling(o: &Obj, a: &[Value]) -> R {
    let (row, column) = coords(a);
    let Some(index) = a[2].as_object().filter(|_| is_valid(&a[2])) else { return Ok(invalid(o.engine())) };
    let mut path = index.state::<Index>().unwrap().1.borrow().clone();
    path.push(row);
    Ok(at_path(o, &path, column))
}
fn read(o: &Obj, i: &Obj, role: Option<&Value>) -> Value {
    if let Some(m) = o.as_model() {
        let mut path = i.state::<Index>().unwrap().1.borrow().clone();
        path.push(i.num(idx::ROW) as usize);
        return m.tree_cell(&path, i.num(idx::COLUMN) as usize, role.map_or(0, |v| v.number() as usize));
    }
    Value::Undefined
}
/// An invalid index that prints as one that would follow its row.
pub fn persistent(e: &Engine) -> Value {
    let o = object(e);
    o.set_quiet(idx::INTERNAL, 1);
    Value::Object(o)
}
pub(crate) fn is_valid(v: &Value) -> bool {
    v.as_object().is_some_and(|i| i.is_class(&INDEX) && i.flag(idx::VALID))
}
pub fn flags(o: &Obj, a: &[Value]) -> R {
    // Selectable and enabled, and never with children.
    Ok(if a.first().and_then(|i| position(o, i)).is_some() { 161 } else { 0 }.into())
}
pub fn data(o: &Obj, a: &[Value]) -> R {
    let Some(i) =
        a.first().and_then(Value::as_object).filter(|i| i.is_class(&INDEX) && i.obj(idx::MODEL).as_ref() == Some(o))
    else {
        return Ok(Value::Undefined);
    };
    Ok(read(o, &i, a.get(1)))
}
