use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::Hash;

use dux_engine::model::{Change, Model, Watcher, Watchers};
use dux_engine::{Atom, Native, Value};

pub trait Row: 'static {
    type Key: Eq + Hash;
    fn key(&self) -> &Self::Key;
    fn roles() -> Vec<Atom>;
    fn data(&self, role: Atom) -> Value;
    fn changed(&self, old: &Self) -> Vec<Atom>;
}

pub struct Rows<R> {
    rows: RefCell<Vec<R>>,
    watchers: Watchers,
    updating: Cell<bool>,
    pending: Cell<Option<Vec<R>>>,
}

impl<R> Default for Rows<R> {
    fn default() -> Self {
        Self {
            rows: RefCell::default(),
            watchers: Watchers::default(),
            updating: Cell::default(),
            pending: Cell::default(),
        }
    }
}

impl<R: Row> Rows<R> {
    pub fn replace(&self, rows: Vec<R>) -> Result<(), &'static str> {
        let mut keys = HashSet::with_capacity(rows.len());
        if rows.iter().any(|row| !keys.insert(row.key())) {
            return Err("duplicate row key");
        }
        self.pending.set(Some(rows));
        self.defer_updates(|| ());
        Ok(())
    }

    fn defer_updates<T>(&self, read: impl FnOnce() -> T) -> T {
        if self.updating.replace(true) {
            return read();
        }
        let result = read();
        while let Some(rows) = self.pending.take() {
            self.update(rows);
        }
        self.updating.set(false);
        result
    }

    fn update(&self, next: Vec<R>) {
        let len = next.len();
        for (at, row) in next.into_iter().enumerate() {
            let from = self.rows.borrow()[at..].iter().position(|old| old.key() == row.key());
            let Some(offset) = from else {
                self.rows.borrow_mut().insert(at, row);
                self.watchers.tell(&Change::Insert { at, count: 1 });
                continue;
            };
            if offset != 0 {
                self.rows.borrow_mut()[at..=at + offset].rotate_right(1);
                self.watchers.tell(&Change::Move { from: at + offset, to: at, count: 1 });
            }
            let roles = row.changed(&self.rows.borrow()[at]);
            let old = std::mem::replace(&mut self.rows.borrow_mut()[at], row);
            drop(old);
            if !roles.is_empty() {
                self.watchers.tell(&Change::Data { at, count: 1, roles });
            }
        }
        let count = self.count() - len;
        if count != 0 {
            let removed = self.rows.borrow_mut().split_off(len);
            drop(removed);
            self.watchers.tell(&Change::Remove { at: len, count });
        }
    }
}

impl<R: Row> Model for Rows<R> {
    fn count(&self) -> usize {
        self.rows.borrow().len()
    }

    fn roles(&self) -> Vec<Atom> {
        R::roles()
    }

    fn data(&self, row: usize, role: Atom) -> Value {
        self.defer_updates(|| self.rows.borrow().get(row).map_or(Value::Undefined, |r| r.data(role)))
    }

    fn watch(&self, w: &Watcher) {
        self.watchers.add(w);
    }
}

impl<R: Row> Native for Rows<R> {
    fn as_model(&self) -> Option<&dyn Model> {
        Some(self)
    }
}
