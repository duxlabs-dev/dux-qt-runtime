//! Ordered, non-overlapping ranges. Expanding a column to individual indices
//! is only necessary when QML asks for selectedIndexes.
use super::*;
use dux_engine::{
    Error, Native, Slot, class,
    model::{Change, Watcher},
    models::index,
};
use std::cell::RefCell;
type R = Result<Value, Error>;
/// The row's path from the root, and the column.
type Pos = (Vec<usize>, usize);

class! {
    pub SELECTION_MODEL "ItemSelectionModel":dux_engine::builtin::QT_OBJECT,mod sel{
        state: |_|Rc::new(Selection::default());
        props{
            MODEL "model":Ty::Object("");
            HAS "hasSelection":Ty::Bool,flag::READONLY|flag::COMPUTED;
            INDEX "currentIndex":Ty::Var,flag::READONLY|flag::COMPUTED;
            RANGES "selection":Ty::Seq(&Ty::Var),flag::READONLY|flag::COMPUTED;
            INDICES "selectedIndexes":Ty::Array,flag::READONLY|flag::COMPUTED;
        }
        signals{
            CHANGED "selectionChanged"("selected","deselected");
            CURRENT "currentChanged"("current","previous");
            ROW "currentRowChanged"("current","previous");
            COLUMN "currentColumnChanged"("current","previous");
        }
        methods{
            "setCurrentIndex"=>|o,a|apply(o,a,true);
            "select"=>|o,a|apply(o,a,false);
            "clear"=>|o,_|{state(o).clear(o,true);Ok(Value::Undefined)};
            "reset"=>|o,_|{state(o).clear(o,false);Ok(Value::Undefined)};
            "clearSelection"=>|o,_|{state(o).select(o,vec![],1);Ok(Value::Undefined)};
            "clearCurrentIndex"=>|o,_|{state(o).current(o,None);Ok(Value::Undefined)};
            "isSelected"=>|o,a|{
                let p=o.obj(MODEL).and_then(|m|index::path(&m,&arg(a,0)));
                Ok(p.is_some_and(|p|state(o).ranges.borrow().iter().any(|r|r.contains(&p))).into())
            };
            "isRowSelected"=>|o,a|Ok(line(o,a,true,true).into());
            "isColumnSelected"=>|o,a|Ok(line(o,a,false,true).into());
            "rowIntersectsSelection"=>|o,a|Ok(line(o,a,true,false).into());
            "columnIntersectsSelection"=>|o,a|Ok(line(o,a,false,false).into());
            "selectedRows"=>|o,a|Ok(selected(o,a,true));
            "selectedColumns"=>|o,a|Ok(selected(o,a,false));
        }
        enums{"SelectionFlags"{NoUpdate=0,Clear=1,Select=2,Deselect=4,Toggle=8,Current=16,Rows=32,Columns=64,SelectCurrent=18,ToggleCurrent=24,ClearAndSelect=3}}
    }
}
use sel::*;
class! {
    RANGE "QItemSelectionRange",mod range{
        props{
            TOP "top":Ty::Int,flag::READONLY;
            LEFT "left":Ty::Int,flag::READONLY;
            BOTTOM "bottom":Ty::Int,flag::READONLY;
            RIGHT "right":Ty::Int,flag::READONLY;
            WIDTH "width":Ty::Int,flag::READONLY;
            HEIGHT "height":Ty::Int,flag::READONLY;
            FIRST "topLeft":Ty::Var,flag::READONLY;
            LAST "bottomRight":Ty::Var,flag::READONLY;
            PARENT "parent":Ty::Var,flag::READONLY;
            VALID "valid":Ty::Bool,flag::READONLY;
            EMPTY "empty":Ty::Bool,flag::READONLY;
            MODEL "model":Ty::Object(""),flag::READONLY;
        }
        methods{
            "contains"=>|o,a|{
                let Some(m)=o.obj(range::MODEL) else{return Ok(false.into())};
                let p=if a.len()>=2{
                    let mut path=below(&m,&arg(a,2));
                    path.push(position(a,0));
                    Some((path,position(a,1)))
                }else{index::path(&m,&arg(a,0))};
                Ok(p.zip(Span::read(o)).is_some_and(|(p,r)|r.contains(&p)).into())
            };
            "intersects"=>|o,a|Ok(overlap(o,a).is_some().into());
            "intersected"=>|o,a|Ok(span_value(o,overlap(o,a)));
        }
    }
}
fn overlap(o: &Obj, a: &[Value]) -> Option<Span> {
    let other = arg(a, 0).as_object()?;
    if !other.is_class(&RANGE) || o.obj(range::MODEL) != other.obj(range::MODEL) {
        return None;
    }
    Span::read(o)?.intersection(&Span::read(&other)?)
}
fn below(m: &Obj, parent: &Value) -> Vec<usize> {
    index::path(m, parent).map(|p| p.0).unwrap_or_default()
}
fn parent(path: &[usize]) -> &[usize] {
    &path[..path.len() - 1]
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Span {
    parent: Vec<usize>,
    top: usize,
    left: usize,
    bottom: usize,
    right: usize,
}
impl Span {
    fn point((mut path, col): Pos) -> Option<Self> {
        let row = path.pop()?;
        Some(Self { parent: path, top: row, left: col, bottom: row, right: col })
    }
    fn contains(&self, (path, c): &Pos) -> bool {
        path.split_last().is_some_and(|(r, parent)| {
            *parent == self.parent && (self.top..=self.bottom).contains(r) && (self.left..=self.right).contains(c)
        })
    }
    fn intersection(&self, b: &Self) -> Option<Self> {
        if self.parent != b.parent {
            return None;
        }
        let r = Self {
            parent: self.parent.clone(),
            top: self.top.max(b.top),
            bottom: self.bottom.min(b.bottom),
            left: self.left.max(b.left),
            right: self.right.min(b.right),
        };
        (r.top <= r.bottom && r.left <= r.right).then_some(r)
    }
    fn subtract(self, b: &Self, out: &mut Vec<Self>) {
        let Some(i) = self.intersection(b) else {
            out.push(self);
            return;
        };
        if self.top < i.top {
            out.push(Self { bottom: i.top - 1, ..self.clone() })
        }
        if self.bottom > i.bottom {
            out.push(Self { top: i.bottom + 1, ..self.clone() })
        }
        if self.left < i.left {
            out.push(Self { left: self.left, right: i.left - 1, ..i.clone() })
        }
        if self.right > i.right {
            out.push(Self { left: i.right + 1, right: self.right, ..i })
        }
    }
    fn at(&self, row: usize) -> Vec<usize> {
        self.parent.iter().copied().chain([row]).collect()
    }
    fn read(o: &Obj) -> Option<Self> {
        let first = index::path(&o.obj(range::MODEL)?, &o.get(range::FIRST))?;
        Some(Self { bottom: o.num(range::BOTTOM) as usize, right: o.num(range::RIGHT) as usize, ..Self::point(first)? })
    }
}
fn span_value(owner: &Obj, r: Option<Span>) -> Value {
    let m = owner.obj(if owner.is_class(&RANGE) { range::MODEL } else { MODEL });
    let o = Obj::of(owner.engine(), &RANGE);
    o.set_script_owned(true);
    if let (Some(m), Some(r)) = (m, r) {
        for (slot, v) in [
            (range::TOP, r.top),
            (range::LEFT, r.left),
            (range::BOTTOM, r.bottom),
            (range::RIGHT, r.right),
            (range::WIDTH, r.right - r.left + 1),
            (range::HEIGHT, r.bottom - r.top + 1),
        ] {
            o.set_quiet(slot, v)
        }
        o.set_quiet(range::PARENT, index::snapshot_at(&m, &r.parent, 0));
        o.set_quiet(range::FIRST, index::snapshot_at(&m, &r.at(r.top), r.left));
        o.set_quiet(range::LAST, index::snapshot_at(&m, &r.at(r.bottom), r.right));
        o.set_quiet(range::VALID, true);
        o.set_quiet(range::MODEL, Value::Object(m));
    } else {
        o.set_quiet(range::PARENT, index::invalid(owner.engine()));
        o.set_quiet(range::EMPTY, true)
    }
    Value::Object(o)
}
fn ranges(o: &Obj, all: &[Span]) -> Value {
    Value::from(all.iter().map(|r| span_value(o, Some(r.clone()))).collect::<Vec<_>>())
}
/// Qt lists the ranges that a cut splits after those it leaves whole.
fn cut(all: Vec<Span>, by: &Span) -> Vec<Span> {
    let (split, mut left): (Vec<_>, Vec<_>) = all.into_iter().partition(|r| r.intersection(by).is_some());
    for r in split {
        r.subtract(by, &mut left)
    }
    left
}
fn difference(a: &[Span], b: &[Span]) -> Vec<Span> {
    b.iter().fold(a.to_vec(), cut)
}
fn dims(o: &Obj, parent: &[usize]) -> (usize, usize) {
    o.obj(MODEL).and_then(|m| m.as_model().map(|m| (m.child_count(parent), m.columns()))).unwrap_or_default()
}
fn line(o: &Obj, a: &[Value], row: bool, whole: bool) -> bool {
    let parent = o.obj(MODEL).map(|m| below(&m, &arg(a, 1))).unwrap_or_default();
    let (h, w) = dims(o, &parent);
    let at = arg(a, 0).number();
    if at < 0. || !at.is_finite() {
        return false;
    }
    covers(&state(o).ranges.borrow(), &parent, at as usize, row, whole, h, w)
}
fn covers(all: &[Span], parent: &[usize], at: usize, row: bool, whole: bool, h: usize, w: usize) -> bool {
    let n = if row { w } else { h };
    let size: usize = all
        .iter()
        .filter(|r| r.parent == parent)
        .map(|r| {
            if row && (r.top..=r.bottom).contains(&at) {
                r.right - r.left + 1
            } else if !row && (r.left..=r.right).contains(&at) {
                r.bottom - r.top + 1
            } else {
                0
            }
        })
        .sum();
    size != 0 && (!whole || size == n)
}
fn selected(o: &Obj, a: &[Value], row: bool) -> Value {
    let mut out = vec![];
    if let Some(m) = o.obj(MODEL) {
        let all = state(o).ranges.borrow();
        let other = position(a, 0);
        for (n, span) in all.iter().enumerate() {
            if all[..n].iter().any(|r| r.parent == span.parent) {
                continue;
            }
            let (h, w) = dims(o, &span.parent);
            for at in 0..if row { h } else { w } {
                if covers(&all, &span.parent, at, row, true, h, w) {
                    let (r, c) = if row { (at, other) } else { (other, at) };
                    out.push(index::at_path(&m, &span.at(r), c))
                }
            }
        }
    }
    Value::from(out)
}
fn apply(o: &Obj, a: &[Value], current: bool) -> R {
    let Some(m) = o.obj(MODEL) else { return Ok(Value::Undefined) };
    let v = arg(a, 0);
    let flags = arg(a, 1).number() as u32;
    let pos = index::path(&m, &v);
    let input = if let Some(p) = &pos {
        Vec::from_iter(Span::point(p.clone()))
    } else {
        array(o, &v)
            .into_iter()
            .filter_map(|v| {
                let r = v.as_object()?;
                if !r.is_class(&RANGE) || r.obj(range::MODEL).as_ref() != Some(&m) {
                    return None;
                }
                Span::read(&r)
            })
            .collect()
    };
    let s = state(o);
    let old = s.current.borrow().clone();
    if current {
        s.current.replace(pos.clone());
    }
    s.select(o, input, flags);
    let kept = *s.current.borrow() == pos;
    if current && kept {
        s.notify_current(o, old, pos)
    }
    Ok(Value::Undefined)
}
#[derive(Default)]
struct Selection {
    current: RefCell<Option<Pos>>,
    ranges: RefCell<Vec<Span>>,
    committed: RefCell<Vec<Span>>,
    watcher: RefCell<Option<Watcher>>,
}
fn state(o: &Obj) -> &Selection {
    o.state().unwrap()
}
fn idx(o: &Obj, pos: &Option<Pos>) -> Value {
    match (o.obj(MODEL), pos) {
        (Some(m), Some((path, c))) => index::snapshot_at(&m, path, *c),
        _ => index::invalid(o.engine()),
    }
}
impl Selection {
    fn select(&self, o: &Obj, input: Vec<Span>, flags: u32) {
        if flags == 0 {
            return;
        }
        if flags & 1 != 0 {
            self.committed.borrow_mut().clear()
        } else if flags & 16 == 0 {
            self.committed.replace(self.ranges.borrow().clone());
        }
        let mut next = self.committed.borrow().clone();
        for mut r in input {
            let (h, w) = dims(o, &r.parent);
            if h == 0 || w == 0 || r.top >= h || r.left >= w {
                continue;
            }
            r.bottom = r.bottom.min(h - 1);
            r.right = r.right.min(w - 1);
            if flags & 32 != 0 {
                r.left = 0;
                r.right = w - 1
            }
            if flags & 64 != 0 {
                r.top = 0;
                r.bottom = h - 1
            }
            if flags & 14 == 0 {
                continue;
            }
            let extra = if flags & 8 != 0 {
                difference(std::slice::from_ref(&r), &next)
            } else if flags & 2 != 0 {
                vec![r.clone()]
            } else {
                vec![]
            };
            next = cut(next, &r);
            next.extend(extra);
        }
        self.update(o, next, true)
    }
    fn update(&self, o: &Obj, next: Vec<Span>, signal: bool) {
        let old = self.ranges.replace(next.clone());
        if old == next {
            return;
        }
        o.announce(HAS);
        o.announce(RANGES);
        o.announce(INDICES);
        if signal {
            let added = difference(&next, &old);
            let removed = difference(&old, &next);
            if !added.is_empty() || !removed.is_empty() {
                o.emit(CHANGED, &[ranges(o, &added), ranges(o, &removed)])
            }
        }
    }
    fn current(&self, o: &Obj, next: Option<Pos>) {
        let old = self.current.replace(next.clone());
        self.notify_current(o, old, next)
    }
    fn notify_current(&self, o: &Obj, old: Option<Pos>, next: Option<Pos>) {
        if old == next {
            return;
        }
        o.announce(INDEX);
        let args = [idx(o, &next), idx(o, &old)];
        o.emit(CURRENT, &args);
        if old.as_ref().map(|p| &p.0) != next.as_ref().map(|p| &p.0) {
            o.emit(ROW, &args)
        }
        let column = |p: &Option<Pos>| p.as_ref().map(|p| (parent(&p.0).to_vec(), p.1));
        if column(&old) != column(&next) {
            o.emit(COLUMN, &args)
        }
    }
    fn clear(&self, o: &Obj, signal: bool) {
        self.committed.borrow_mut().clear();
        self.update(o, vec![], signal);
        if signal {
            self.current(o, None)
        } else {
            self.current.take();
            o.announce(INDEX)
        }
    }
    fn changes(&self, o: &Obj, c: &Change) {
        if matches!(c, Change::Reset) {
            self.clear(o, false);
            return;
        }
        if matches!(c, Change::Data { .. }) {
            return;
        }
        let map = |i: usize| match *c {
            Change::Insert { at, count } if i >= at => Some(i + count),
            Change::Remove { at, count } if i >= at => {
                if i < at + count {
                    None
                } else {
                    Some(i - count)
                }
            }
            Change::Move { from, to, count } if (from..from + count).contains(&i) => Some(to + i - from),
            Change::Move { from, to, count } if from < to && (from + count..to + count).contains(&i) => Some(i - count),
            Change::Move { from, to, count } if to < from && (to..from).contains(&i) => Some(i + count),
            _ => Some(i),
        };
        // A persistent current index follows surviving rows silently. Only
        // removal of the item itself selects a neighbour in the old coordinates.
        let current = self.current.borrow().clone();
        if let Change::Remove { at, count } = *c
            && let Some((path, col)) = current
            && let [r] = path[..]
            && map(r).is_none()
        {
            let neighbor = if at > 0 {
                Some(at - 1)
            } else if dims(o, &[]).0 > 0 {
                Some(count)
            } else {
                None
            };
            self.current(o, neighbor.map(|r| (vec![r], col)));
        }
        let mut removed = vec![];
        let mut shifted = false;
        let mut next: Vec<Span> = vec![];
        // Split at the edit boundaries, independent of the number of rows.
        let cuts: &[usize] = match *c {
            Change::Insert { at, .. } => &[at],
            Change::Remove { at, count } => &[at, at + count],
            Change::Move { from, to, count } if from < to => &[from, from + count, to + count],
            Change::Move { from, to, count } => &[to, from, from + count],
            _ => unreachable!(),
        };
        let follow = |path: &[usize]| {
            let (first, rest) = path.split_first()?;
            Some([&[map(*first)?], rest].concat())
        };
        for span in self.ranges.borrow().iter() {
            if !span.parent.is_empty() {
                match follow(&span.parent) {
                    Some(parent) => {
                        shifted |= parent != span.parent;
                        next.push(Span { parent, ..span.clone() })
                    }
                    None => removed.push(span.clone()),
                }
                continue;
            }
            let mut top = span.top;
            for end in cuts.iter().copied().chain([span.bottom + 1]) {
                let end = end.min(span.bottom + 1);
                if end <= top {
                    continue;
                }
                if let Some(row) = map(top) {
                    shifted |= top == span.top && top != row;
                    let bottom = row + (end - top) - 1;
                    if matches!(c, Change::Move { .. })
                        && let Some(last) = next.last_mut()
                        && last.parent == span.parent
                        && last.bottom + 1 == row
                        && last.left == span.left
                        && last.right == span.right
                    {
                        last.bottom = bottom;
                    } else {
                        next.push(Span { top: row, bottom, ..span.clone() });
                    }
                } else {
                    removed.push(Span { top, bottom: end - 1, ..span.clone() })
                }
                top = end;
            }
        }
        self.committed.replace(next.clone());
        self.update(o, next, false);
        if !removed.is_empty() || shifted && !matches!(c, Change::Move { .. }) {
            o.emit(CHANGED, &[ranges(o, &[]), ranges(o, &removed)])
        }
        let current = self.current.borrow().clone();
        let moved = current.as_ref().and_then(|(path, col)| Some((follow(path)?, *col)));
        if current != moved {
            self.current.replace(moved);
            o.announce(INDEX)
        }
    }
    fn connect(&self, o: &Obj) {
        self.watcher.take();
        self.clear(o, false);
        let Some(m) = o.obj(MODEL) else { return };
        if let Some(model) = m.as_model() {
            let weak = o.downgrade();
            let watcher: Watcher = Rc::new(move |c| {
                if let Some(o) = weak.upgrade() {
                    state(&o).changes(&o, c)
                }
            });
            model.watch(&watcher);
            self.watcher.replace(Some(watcher));
        }
    }
}
impl Native for Selection {
    fn complete(&self, o: &Obj) {
        self.connect(o)
    }
    fn leaving(&self, _: &Obj) {
        self.watcher.take();
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if o.is_complete() && slot == MODEL {
            self.connect(o)
        }
    }
    fn read(&self, o: &Obj, slot: Slot) -> Value {
        match slot {
            INDEX => idx(o, &self.current.borrow()),
            HAS => (!self.ranges.borrow().is_empty()).into(),
            RANGES => ranges(o, &self.ranges.borrow()),
            INDICES => {
                let mut out = vec![];
                if let Some(m) = o.obj(MODEL) {
                    for r in self.ranges.borrow().iter() {
                        for row in r.top..=r.bottom {
                            for col in r.left..=r.right {
                                out.push(index::at_path(&m, &r.at(row), col))
                            }
                        }
                    }
                }
                Value::from(out)
            }
            _ => Value::Undefined,
        }
    }
}
pub fn register(e: &Engine) {
    e.register("QtQml.Models", &[], &[("ItemSelectionModel", &SELECTION_MODEL)])
}
