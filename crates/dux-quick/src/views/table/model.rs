//! Expose cells to the shared delegate pool. Qt indexes them down each column.
use super::*;
use dux_engine::{
    model::{Change, Model, Watcher, Watchers},
    models::delegates::moved,
};

class! {pub(super) CELLS "TableCells":dux_engine::builtin::QT_OBJECT,mod cells{
    state: |_|Rc::new(Cells::default());
}}
#[derive(Default)]
pub(super) struct Cells {
    owner: RefCell<WeakObj>,
    watchers: Watchers,
    pub source: RefCell<Option<Watcher>>,
    pub root: Cell<usize>,
    pub paths: RefCell<Vec<Vec<usize>>>,
    pub expanded: RefCell<BTreeSet<Vec<usize>>>,
}
impl Native for Cells {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
}
fn shape(o: &Obj, model: &Value) -> (usize, usize) {
    match model {
        Value::Number(n) => (*n as usize, 1),
        Value::Array(v) => (v.len(), 1),
        Value::List(v) => (v.len(), 1),
        Value::Js(r) => (o.engine().js().get(r, "length").number() as usize, 1),
        Value::Object(m) => m.as_model().map_or((0, 0), |m| (m.count(), m.columns())),
        _ => (0, 0),
    }
}
fn numeric(roles: &[Atom], atom: Atom) -> usize {
    match atom.str() {
        "display" => 0,
        "decoration" => 1,
        "edit" => 2,
        "toolTip" => 3,
        "statusTip" => 4,
        "whatsThis" => 5,
        "font" => 6,
        "textAlignment" => 7,
        "background" => 8,
        "foreground" => 9,
        "checkState" => 10,
        "accessibleText" => 11,
        "accessibleDescription" => 12,
        "sizeHint" => 13,
        _ => roles.iter().position(|r| *r == atom).unwrap_or(usize::MAX),
    }
}
fn raw(o: &Obj, model: &Value, index: usize, column: usize, role: &str) -> Value {
    let value = match model {
        Value::Object(m) => {
            let Some(m) = m.as_model() else { return Value::Undefined };
            let roles = m.roles();
            let atom = if role == "modelData" && roles.len() == 1 { roles[0] } else { Atom::new(role) };
            if column == 0 {
                return m.data(index, atom);
            }
            let key = numeric(&roles, atom);
            return m.cell(index, column, key);
        }
        Value::Number(_) => index.into(),
        Value::Array(v) => v.get(index).cloned().unwrap_or_default(),
        Value::Js(r) => o.engine().js().get(r, &index.to_string()),
        Value::List(v) => Value::object(v.get(index)),
        _ => Value::Undefined,
    };
    if role == "modelData" {
        return value;
    }
    match value {
        Value::Js(r) => o.engine().js().get(&r, role),
        Value::Object(p) => p.get_named(role).unwrap_or_default(),
        _ => Value::Undefined,
    }
}
fn row_source(o: &Obj, path: &[usize]) -> Value {
    let mut model = o.get(t::MODEL);
    for &i in path.iter().take(path.len().saturating_sub(1)) {
        model = raw(o, &model, i, 0, "children")
    }
    model
}
impl Cells {
    pub fn init(&self, o: &Obj) {
        self.owner.replace(o.downgrade());
        self.source.take();
        if let Some(m) = o.obj(t::MODEL)
            && let Some(model) = m.as_model()
        {
            let weak = o.downgrade();
            let listener: Watcher = Rc::new(move |change| {
                let Some(o) = weak.upgrade() else { return };
                let state = state(&o);
                if matches!(change, Change::Data { .. }) {
                    state.adapter().notify();
                    polish::request(&o);
                    return;
                }
                state.adapter().shift_expanded(change);
                state.reset(&o)
            });
            model.watch(&listener);
            self.source.replace(Some(listener));
        }
    }
    fn shift_expanded(&self, change: &Change) {
        if *change == Change::Reset {
            return;
        }
        let shift = |mut path: Vec<usize>| {
            path[0] = moved(path[0], change)?;
            Some(path)
        };
        let kept = self.expanded.take().into_iter().filter_map(shift).collect();
        self.expanded.replace(kept);
    }
    pub fn dimensions(&self, o: &Obj) -> (usize, usize) {
        let (mut rows, cols) = shape(o, &o.get(t::MODEL));
        if o.is_class(&TREE) {
            let mut flattened = vec![];
            let root = o
                .obj(t::MODEL)
                .and_then(|m| index::path(&m, &o.get(tree::tree_view::ROOT)))
                .map(|x| x.0)
                .unwrap_or_default();
            self.root.set(root.len());
            if !root.is_empty() {
                rows = self.children(o, &root)
            }
            let mut stack = vec![(root, 0, rows)];
            while let Some((mut path, i, n)) = stack.pop() {
                if i >= n {
                    continue;
                }
                stack.push((path.clone(), i + 1, n));
                path.push(i);
                if self.expanded.borrow().contains(&path) && path.len() < 256 {
                    stack.push((path.clone(), 0, self.children(o, &path)));
                }
                flattened.push(path);
            }
            rows = flattened.len();
            self.paths.replace(flattened);
        }
        if o.flag(t::TRANSPOSE) && cols == 1 { (cols, rows) } else { (rows, cols) }
    }
    pub fn path(&self, row: usize) -> Option<Vec<usize>> {
        self.paths.borrow().get(row).cloned()
    }
    pub fn children(&self, o: &Obj, path: &[usize]) -> usize {
        if let Some(m) = o.obj(t::MODEL)
            && let Some(m) = m.as_model()
        {
            return m.child_count(path);
        }
        let Some(i) = path.last() else { return 0 };
        shape(o, &raw(o, &row_source(o, path), *i, 0, "children")).0
    }
    pub fn notify(&self) {
        self.watchers.tell(&Change::Data { at: 0, count: self.count(), roles: vec![] })
    }
}
impl Model for Cells {
    fn count(&self) -> usize {
        self.owner
            .borrow()
            .upgrade()
            .map_or(0, |o| (o.num(t::ROWS) as usize).saturating_mul(o.num(t::COLUMNS) as usize))
    }
    fn roles(&self) -> Vec<Atom> {
        let mut roles = vec![];
        if let Some(o) = self.owner.borrow().upgrade()
            && let Some(m) = o.obj(t::MODEL)
            && let Some(m) = m.as_model()
        {
            roles = m.roles()
        }
        for name in [
            "display",
            "row",
            "column",
            "modelData",
            "headerView",
            "tableView",
            "treeView",
            "isTreeNode",
            "hasChildren",
            "expanded",
            "depth",
            "current",
            "selected",
            "editing",
        ] {
            let a = Atom::new(name);
            if !roles.contains(&a) {
                roles.push(a)
            }
        }
        roles
    }
    fn data(&self, index: usize, role: Atom) -> Value {
        let Some(o) = self.owner.borrow().upgrade() else { return Value::Undefined };
        let rows = o.num(t::ROWS) as usize;
        if rows == 0 {
            return Value::Undefined;
        }
        let (row, col) = (index % rows, index / rows);
        let path = self.path(row);
        let (src_row, src_col) = {
            let axes = state(&o).tracks.borrow();
            (axes[1].logical(row), axes[0].logical(col))
        };
        match role.str() {
            "row" => row.into(),
            "column" => col.into(),
            "headerView" | "tableView" | "treeView" => o.into(),
            "isTreeNode" => (col == 0).into(),
            "depth" => path.map_or(0, |p| p.len() - 1 - self.root.get()).into(),
            "expanded" => path.is_some_and(|p| self.expanded.borrow().contains(&p)).into(),
            "hasChildren" => path.is_some_and(|p| self.children(&o, &p) > 0).into(),
            "selected" => sync::selected(&o, col, row).into(),
            "current" => (o.num(t::CURRENT_ROW) == row as f64 && o.num(t::CURRENT_COLUMN) == col as f64).into(),
            "editing" => state(&o).editor.borrow().as_ref().is_some_and(|e| e.cell == (col, row)).into(),
            "display" if matches!(o.get(t::MODEL), Value::Number(_)) => (row + col + 1).into(),
            name if o.flag(t::TRANSPOSE) && shape(&o, &o.get(t::MODEL)).1 == 1 => {
                raw(&o, &o.get(t::MODEL), src_col, 0, name)
            }
            name => {
                if let Some(p) = path {
                    if p.len() > 1
                        && let Some(m) = o.obj(t::MODEL)
                        && let Some(m) = m.as_model()
                    {
                        let roles = m.roles();
                        let atom = if name == "modelData" && roles.len() == 1 { roles[0] } else { Atom::new(name) };
                        return m.tree_cell(&p, src_col, numeric(&roles, atom));
                    }
                    raw(&o, &row_source(&o, &p), p[p.len() - 1], src_col, name)
                } else {
                    raw(&o, &o.get(t::MODEL), src_row, src_col, name)
                }
            }
        }
    }
    fn watch(&self, w: &Watcher) {
        self.watchers.add(w)
    }
}
