//! `QAbstractItemModel`: the signals and methods that every model has in QML.
//!
//! A model extends [`ITEM_MODEL`] and calls [`before`] and [`after`] around each change, `after` ahead of its watchers.

use std::rc::Rc;

use crate::builtin::QT_OBJECT;
use crate::class;
use crate::error::Error;
use crate::model::{Change, Model, Watcher, Watchers};
use crate::models::index;
use crate::object::Obj;
use crate::types::{Native, SigId};
use crate::value::Value;

type R = Result<Value, Error>;

class! {
    pub ITEM_MODEL "QAbstractItemModel": QT_OBJECT, mod item_model {
        kind: Kind::Abstract("");
        state: |_| Rc::new(Before::default());
        signals {
            DATA_CHANGED "dataChanged"("topLeft", "bottomRight", "roles");
            HEADER_DATA_CHANGED "headerDataChanged"("orientation", "first", "last");
            LAYOUT_CHANGED "layoutChanged"("parents", "hint");
            LAYOUT_ABOUT_TO_BE_CHANGED "layoutAboutToBeChanged"("parents", "hint");
            ROWS_ABOUT_TO_BE_INSERTED "rowsAboutToBeInserted"("parent", "first", "last");
            ROWS_INSERTED "rowsInserted"("parent", "first", "last");
            ROWS_ABOUT_TO_BE_REMOVED "rowsAboutToBeRemoved"("parent", "first", "last");
            ROWS_REMOVED "rowsRemoved"("parent", "first", "last");
            COLUMNS_ABOUT_TO_BE_INSERTED "columnsAboutToBeInserted"("parent", "first", "last");
            COLUMNS_INSERTED "columnsInserted"("parent", "first", "last");
            COLUMNS_ABOUT_TO_BE_REMOVED "columnsAboutToBeRemoved"("parent", "first", "last");
            COLUMNS_REMOVED "columnsRemoved"("parent", "first", "last");
            MODEL_ABOUT_TO_BE_RESET "modelAboutToBeReset";
            MODEL_RESET "modelReset";
            ROWS_ABOUT_TO_BE_MOVED "rowsAboutToBeMoved"(
                "sourceParent", "sourceStart", "sourceEnd", "destinationParent", "destinationRow");
            ROWS_MOVED "rowsMoved"("sourceParent", "sourceStart", "sourceEnd", "destinationParent", "destinationRow");
            COLUMNS_ABOUT_TO_BE_MOVED "columnsAboutToBeMoved"(
                "sourceParent", "sourceStart", "sourceEnd", "destinationParent", "destinationColumn");
            COLUMNS_MOVED "columnsMoved"(
                "sourceParent", "sourceStart", "sourceEnd", "destinationParent", "destinationColumn");
        }
        methods {
            "index(int,int)(int,int,QModelIndex)" => index::make;
            "hasIndex(int,int)(int,int,QModelIndex)" => index::has;
            "parent(QModelIndex)" => |o, a| Ok(index::parent(o, &a[0]));
            "sibling(int,int,QModelIndex)" => index::sibling;
            "rowCount()(QModelIndex)" => |o, a| Ok(model(o, |m| if below(a) { 0 } else { m.count() }));
            "columnCount()(QModelIndex)" => |o, a| Ok(model(o, |m| if below(a) { 0 } else { m.columns() }));
            "hasChildren()(QModelIndex)" => |o, a| {
                let parent = if below(a) { index::path(o, &a[0]).map(|(path, _)| path) } else { Some(Vec::new()) };
                Ok(model(o, |m| parent.is_some_and(|p| m.child_count(&p) > 0 && m.columns() > 0)))
            };
            "data(QModelIndex)(QModelIndex,int)" => index::data;
            "setData(QModelIndex,QVariant)(QModelIndex,QVariant,int)" => |o, a| {
                let Some((row, column)) = index::position(o, &a[0]) else { return Ok(false.into()) };
                let role = a.get(2).map_or(EDIT, Value::number) as usize;
                Ok(model(o, |m| m.set_cell(row, column, role, a[1].clone())))
            };
            "headerData(int,Qt::Orientation)(int,Qt::Orientation,int)" => |_, a| {
                let shown = a.get(2).is_none_or(|r| r.number() == 0.0);
                Ok(if shown { Value::Number(a[0].number() + 1.0) } else { Value::Undefined })
            };
            "flags(QModelIndex)" => index::flags;
            "match(QModelIndex,int,QVariant)(QModelIndex,int,QVariant,int)(QModelIndex,int,QVariant,int,Qt::MatchFlags)" => find;
            "canFetchMore(QModelIndex)" => |_, _| Ok(false.into());
            "fetchMore(QModelIndex)" => |_, _| Ok(Value::Undefined);
            "insertRow(int)(int,QModelIndex)" => |_, _| Ok(false.into());
            "insertRows(int,int)(int,int,QModelIndex)" => |_, _| Ok(false.into());
            "insertColumn(int)(int,QModelIndex)" => |_, _| Ok(false.into());
            "insertColumns(int,int)(int,int,QModelIndex)" => |_, _| Ok(false.into());
            "removeRow(int)(int,QModelIndex)" => |_, _| Ok(false.into());
            "removeRows(int,int)(int,int,QModelIndex)" => |_, _| Ok(false.into());
            "removeColumn(int)(int,QModelIndex)" => |_, _| Ok(false.into());
            "removeColumns(int,int)(int,int,QModelIndex)" => |_, _| Ok(false.into());
            "moveRow(QModelIndex,int,QModelIndex,int)" => |_, _| Ok(false.into());
            "moveRows(QModelIndex,int,int,QModelIndex,int)" => |_, _| Ok(false.into());
            "moveColumn(QModelIndex,int,QModelIndex,int)" => |_, _| Ok(false.into());
            "moveColumns(QModelIndex,int,int,QModelIndex,int)" => |_, _| Ok(false.into());
            "submit()" => |_, _| Ok(true.into());
            "revert()" => |_, _| Ok(Value::Undefined);
            "sort(int)(int,Qt::SortOrder)" => |_, _| Ok(Value::Undefined);
            "resetInternalData()" => |_, _| Ok(Value::Undefined);
        }
    }
}

/// `Qt.EditRole`, which `setData` writes when it is given none.
const EDIT: f64 = 2.0;

/// Whether the parent that was given is a row.
fn below(a: &[Value]) -> bool {
    a.first().is_some_and(index::is_valid)
}

pub(super) fn int(a: &[Value], i: usize) -> i64 {
    a.get(i).map_or(0, |v| i64::from(crate::coerce::to_int32(v.number())))
}

fn model<T: Into<Value>>(o: &Obj, f: impl FnOnce(&dyn Model) -> T) -> Value {
    o.as_model().map_or(Value::Undefined, |m| f(m).into())
}

// Bits of `Qt.MatchFlag`. The lowest four say how, and `MatchExactly` has none of them.
pub const HOW: i32 = 0x0f;
const CONTAINS: i32 = 1;
const STARTS_WITH: i32 = 2;
const ENDS_WITH: i32 = 3;
pub const REGULAR_EXPRESSION: i32 = 4;
const WILDCARD: i32 = 5;
pub const FIXED_STRING: i32 = 8;
const CASE_SENSITIVE: i32 = 16;
const WRAP: i32 = 32;

/// Which texts `Qt.MatchFlags` other than `MatchExactly` look for.
pub struct TextMatch {
    flags: i32,
    wanted: String,
    pattern: Value,
}

impl TextMatch {
    pub fn new(o: &Obj, wanted: &str, flags: i32) -> Self {
        let case = if flags & CASE_SENSITIVE != 0 { "" } else { "i" };
        let pattern = match flags & HOW {
            REGULAR_EXPRESSION => o.engine().js().regexp(wanted, case),
            WILDCARD => o.engine().js().regexp(&wildcard(wanted), case),
            _ => Value::Undefined,
        };
        Self { flags, wanted: Self::fold(wanted, flags), pattern }
    }

    fn fold(text: &str, flags: i32) -> String {
        if flags & CASE_SENSITIVE != 0 { text.to_owned() } else { text.to_lowercase() }
    }

    pub fn fits(&self, o: &Obj, text: &str) -> Result<bool, Error> {
        let fold = || Self::fold(text, self.flags);
        Ok(match self.flags & HOW {
            CONTAINS => fold().contains(&self.wanted),
            STARTS_WITH => fold().starts_with(&self.wanted),
            ENDS_WITH => fold().ends_with(&self.wanted),
            FIXED_STRING => fold() == self.wanted,
            _ => match &self.pattern {
                Value::Js(r) => {
                    let test = o.engine().js().get(r, "test");
                    o.engine().call(&test, &self.pattern, &[Value::str(text)])?.truthy()
                }
                _ => false,
            },
        })
    }
}

fn find(o: &Obj, a: &[Value]) -> R {
    let (Some((mut path, column)), Some(m)) = (index::path(o, &a[0]), o.as_model()) else {
        return Ok(o.engine().js().array(&[]));
    };
    let start = path.pop().unwrap_or_default();
    let role = a[1].number() as usize;
    let hits = a.get(3).map_or(1.0, Value::number);
    let flags = a.get(4).map_or(STARTS_WITH | WRAP, |v| v.number() as i32);
    let rule = TextMatch::new(o, &a[2].text(), flags);
    let fits = |v: Value| match flags & HOW {
        _ if v.is_nullish() => Ok(false),
        0 => Ok(v.same(&a[2])),
        _ => rule.fits(o, &v.text()),
    };
    let count = m.child_count(&path);
    let all = (start..count).chain(0..if flags & WRAP != 0 { start } else { 0 });
    let mut found = Vec::new();
    for row in all {
        if hits >= 0.0 && found.len() as f64 >= hits {
            break;
        }
        path.push(row);
        if fits(m.tree_cell(&path, column, role))? {
            found.push(index::at_path(o, &path, column));
        }
        path.pop();
    }
    Ok(o.engine().js().array(&found))
}

/// A regular expression for all of a text that `*`, `?` and `[...]` describe.
fn wildcard(p: &str) -> String {
    let mut out = String::from("^(?:");
    let mut rest = p.chars().peekable();
    while let Some(c) = rest.next() {
        match c {
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            '[' => one_of(&mut rest, &mut out),
            c => itself(c, &mut out),
        }
    }
    out.push_str(")$");
    out
}

/// What follows a `[`: characters that stand for themselves, and ranges.
fn one_of(rest: &mut std::iter::Peekable<std::str::Chars>, out: &mut String) {
    out.push('[');
    if rest.next_if(|c| matches!(c, '!' | '^')).is_some() {
        out.push('^');
    }
    if let Some(c) = rest.next_if_eq(&']') {
        itself(c, out);
    }
    for c in rest {
        match c {
            ']' | '-' => out.push(c),
            c => itself(c, out),
        }
        if c == ']' {
            return;
        }
    }
}

fn itself(c: char, out: &mut String) {
    if !c.is_alphanumeric() && !c.is_whitespace() {
        out.push('\\');
    }
    out.push(c);
}

/// Who hears of changes that are about to be made, after the handlers in QML.
#[derive(Default)]
struct Before(Watchers);

impl Native for Before {}

/// Calls `w` before each change but those of values, for as long as the caller keeps it.
pub fn watch_before(o: &Obj, w: &Watcher) {
    if let Some(b) = o.state::<Before>() {
        b.0.add(w);
    }
}

/// Tells of a change that is about to be made. For what is only data there is nothing to tell yet.
pub fn before(o: &Obj, c: &Change) {
    let signal = match c {
        Change::Data { .. } => return,
        Change::Insert { .. } => item_model::ROWS_ABOUT_TO_BE_INSERTED,
        Change::Remove { .. } => item_model::ROWS_ABOUT_TO_BE_REMOVED,
        Change::Move { .. } => item_model::ROWS_ABOUT_TO_BE_MOVED,
        Change::Reset => item_model::MODEL_ABOUT_TO_BE_RESET,
    };
    emit(o, signal, c);
    if let Some(b) = o.state::<Before>() {
        b.0.tell(c);
    }
}

/// Tells of a change that was made.
pub fn after(o: &Obj, c: &Change) {
    let signal = match c {
        Change::Data { .. } => item_model::DATA_CHANGED,
        Change::Insert { .. } => item_model::ROWS_INSERTED,
        Change::Remove { .. } => item_model::ROWS_REMOVED,
        Change::Move { .. } => item_model::ROWS_MOVED,
        Change::Reset => item_model::MODEL_RESET,
    };
    emit(o, signal, c);
}

fn emit(o: &Obj, signal: SigId, c: &Change) {
    if !o.is_heard(signal) {
        return;
    }
    let none = || index::invalid(o.engine());
    let args = match c {
        Change::Data { at, count, roles } => {
            let Some(m) = o.as_model() else { return };
            let all = m.roles();
            let number = |n| Some(Value::from(m.first_role() + all.iter().position(|r| r == n)?));
            let numbers: Vec<_> = roles.iter().filter_map(number).collect();
            let last = m.columns().saturating_sub(1);
            vec![index::at(o, *at, 0), index::at(o, at + count - 1, last), Value::from(numbers)]
        }
        Change::Insert { at, count } | Change::Remove { at, count } => {
            vec![none(), (*at).into(), (at + count - 1).into()]
        }
        Change::Move { from, to, count } => {
            // Qt names the row they end up before.
            let place = if to > from { to + count } else { *to };
            vec![none(), (*from).into(), (from + count - 1).into(), none(), place.into()]
        }
        Change::Reset => Vec::new(),
    };
    o.emit(signal, &args);
}
