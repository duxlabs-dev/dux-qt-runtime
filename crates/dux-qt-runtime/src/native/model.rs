use dux_engine::{Atom, WeakEngine, model::Watcher};

use super::*;

fn next_revision() -> u64 {
    thread_local!(static LAST: Cell<u64> = const { Cell::new(0) });
    LAST.set(LAST.get() + 1);
    LAST.get()
}

/// The rows of a QML model, in a `#[qml(model)]` field of a view. The view draws again when they change.
#[derive(Default)]
pub struct QmlModel {
    source: Value,
    revision: u64,
    _watcher: Option<Watcher>,
}

impl QmlModel {
    #[doc(hidden)]
    pub fn follow<S: View>(o: &Obj, slot: Slot) -> Self {
        let source = o.get(slot);
        match &source {
            Value::Array(_) => return Self { source, revision: next_revision(), _watcher: None },
            Value::Js(array) if array.js().is_some_and(|js| js.is_array(array)) => {
                return Self { source, revision: next_revision(), _watcher: None };
            }
            _ => {}
        }
        let Some(object) = source.as_object() else { return Self::default() };
        let Some(model) = object.as_model() else {
            o.warn(&format!("{} is no model", object.ty().class.name));
            return Self::default();
        };
        let owner = o.downgrade();
        let watcher: Watcher = Rc::new(move |_| {
            if let Some(o) = owner.upgrade() {
                Mount::<S>::of(&o).property_changed(&o, slot);
            }
        });
        model.watch(&watcher);
        Self { source, revision: next_revision(), _watcher: Some(watcher) }
    }

    pub fn len(&self) -> usize {
        match &self.source {
            Value::Object(o) => o.as_model().map_or(0, |model| model.count()),
            Value::Array(items) => items.len(),
            Value::Js(array) => array.js().map_or(0, |js| js.get(array, "length").number() as usize),
            _ => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Another number after each change, for what a view keeps about the rows.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// A row or role that isn't there, `undefined` or `null` is the default.
    pub fn get<T: Property + Default>(&self, row: usize, role: &str) -> T {
        let item = match &self.source {
            Value::Object(o) => {
                let Some(model) = o.as_model() else { return T::default() };
                if row >= model.count() {
                    return T::default();
                }
                return match model.data(row, Atom::new(role)) {
                    Value::Undefined | Value::Null => T::default(),
                    value => T::read(&value),
                };
            }
            Value::Array(items) => items.get(row).cloned(),
            Value::Js(array) => array.js().map(|js| js.get(array, &row.to_string())),
            _ => None,
        };
        match item {
            None | Some(Value::Undefined | Value::Null) => T::default(),
            Some(value) if role == "modelData" => T::read(&value),
            Some(value) => Record::read(&value).get(role),
        }
    }
}

/// A function of QML that a view asks while it draws, in a `#[qml(function)]` field.
#[derive(Default)]
pub struct QmlFunction {
    function: Value,
    revision: u64,
    engine: Option<WeakEngine>,
}

impl QmlFunction {
    #[doc(hidden)]
    pub fn new(o: &Obj, slot: Slot) -> Self {
        Self { function: o.get(slot), revision: next_revision(), engine: Some(o.engine().downgrade()) }
    }

    /// Another number when QML gives another function, as a binding does when what it read changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The default while the property has no function. An error is a warning and gives it too.
    pub fn call<T: Property + Default>(&self, arguments: &[Value]) -> T {
        let Some(engine) = self.engine.as_ref().and_then(WeakEngine::upgrade) else { return T::default() };
        if matches!(self.function, Value::Undefined | Value::Null) {
            return T::default();
        }
        match engine.call(&self.function, &Value::Undefined, arguments) {
            Ok(Value::Undefined | Value::Null) => T::default(),
            Ok(value) => T::read(&value),
            Err(error) => {
                engine.warn(&error);
                T::default()
            }
        }
    }
}
