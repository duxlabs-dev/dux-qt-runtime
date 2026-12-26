//! What views, `Repeater` and `Instantiator` read rows from.

use std::rc::Rc;

use crate::atom::Atom;
use crate::value::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Reset,
    Insert {
        at: usize,
        count: usize,
    },
    Remove {
        at: usize,
        count: usize,
    },
    /// `to` is where the first of them ends up.
    Move {
        from: usize,
        to: usize,
        count: usize,
    },
    /// Values of these roles changed, or of all when empty.
    Data {
        at: usize,
        count: usize,
        roles: Vec<Atom>,
    },
}

pub type Watcher = Rc<dyn Fn(&Change)>;

pub trait Model {
    fn count(&self) -> usize;
    fn columns(&self) -> usize {
        1
    }
    /// An empty path names the invisible root. Flat models only have root rows.
    fn child_count(&self, path: &[usize]) -> usize {
        if path.is_empty() { self.count() } else { 0 }
    }
    fn tree_cell(&self, path: &[usize], column: usize, role: usize) -> Value {
        match path {
            [row] => self.cell(*row, column, role),
            _ => Value::Undefined,
        }
    }
    /// Indexed models use Qt's numeric roles. A ListModel numbers its roles from zero.
    fn cell(&self, row: usize, column: usize, role: usize) -> Value {
        if column != 0 {
            return Value::Undefined;
        }
        let role = role.checked_sub(self.first_role()).and_then(|i| self.roles().get(i).copied());
        role.map_or(Value::Undefined, |name| self.data(row, name))
    }
    /// The number of the first role in `dataChanged`, `index.data` and the like.
    fn first_role(&self) -> usize {
        0
    }
    /// The number of a role, as `cell` takes it.
    fn role(&self, name: Atom) -> Option<usize> {
        self.roles().iter().position(|r| *r == name).map(|i| self.first_role() + i)
    }
    /// `setData`. `false` where there is no such role or nothing can be written.
    fn set_cell(&self, row: usize, column: usize, role: usize, value: Value) -> bool {
        let role = role.checked_sub(self.first_role()).and_then(|i| self.roles().get(i).copied());
        column == 0 && role.is_some_and(|name| self.set_data(row, name, value))
    }
    /// The names a delegate gets values under. A model without roles has `modelData` alone.
    fn roles(&self) -> Vec<Atom>;
    fn data(&self, row: usize, role: Atom) -> Value;
    /// A delegate resolved this name at the given position in `roles()`.
    /// Indexed implementations can skip another search after checking the name.
    fn delegate_data(&self, row: usize, _position: usize, role: Atom) -> Value {
        self.data(row, role)
    }
    /// `model.role = value` in a delegate. `false` for a read-only model.
    fn set_data(&self, _row: usize, _role: Atom, _value: Value) -> bool {
        false
    }
    /// Calls `w` after each change, for as long as the caller keeps it.
    fn watch(&self, w: &Watcher);
}

type WeakWatcher = std::rc::Weak<dyn Fn(&Change)>;

/// Who watches a model. Those dropped are forgotten.
#[derive(Default)]
pub struct Watchers(std::cell::RefCell<Vec<WeakWatcher>>);

impl Watchers {
    pub fn add(&self, w: &Watcher) {
        self.0.borrow_mut().push(Rc::downgrade(w));
    }

    pub fn tell(&self, c: &Change) {
        self.0.borrow_mut().retain(|w| w.strong_count() > 0);
        let all: Vec<_> = self.0.borrow().iter().filter_map(std::rc::Weak::upgrade).collect();
        all.iter().for_each(|w| w(c));
    }
}
