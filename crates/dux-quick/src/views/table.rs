//! A two-dimensional window of delegates over a column-major instance model.
mod edit;
mod model;
mod sync;
mod tracks;
mod tree;
use super::scroll::{self, Axis, FLICKABLE};
use crate::{flickable, item, polish};
use dux_engine::{
    Atom, Mode, Native, Obj, Slot, Value, WeakObj,
    builtin::QT_OBJECT,
    class,
    models::{
        delegates::{Delegates, Event, Instances, Listener},
        index,
    },
};
use dux_scene::{Point, Rect};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};
use tracks::Tracks;
pub use tree::TREE;

class! {pub ATT "TableViewAttached":QT_OBJECT,mod att{
    props{
        VIEW "view":Ty::Object("TableView"),flag::READONLY;
        EDIT "editDelegate":Ty::Component;
    }
    signals{POOLED "pooled";REUSED "reused";COMMIT "commit";}
}}
class! {pub TABLE "TableView":FLICKABLE,mod t{
    state: |o|Rc::new(State::new(o));
    attached:ATT;
    props{
        TRANSPOSE "_transpose":Ty::Bool;
        ROWS "rows":Ty::Int,flag::READONLY;
        COLUMNS "columns":Ty::Int,flag::READONLY;
        ROW_GAP "rowSpacing":Ty::Real;
        COL_GAP "columnSpacing":Ty::Real;
        ROW_PROVIDER "rowHeightProvider":Ty::Var;
        COL_PROVIDER "columnWidthProvider":Ty::Var;
        MODEL "model":Ty::Var;
        DELEGATE "delegate":Ty::Component;
        REUSE "reuseItems":Ty::Bool=>Def::Bool(true);
        SYNC "syncView":Ty::Object("TableView");
        DIRECTION "syncDirection":Ty::Int=>Def::Num(3.);
        LEFT "leftColumn":Ty::Int,flag::READONLY=>Def::Num(-1.);
        RIGHT "rightColumn":Ty::Int,flag::READONLY=>Def::Num(-1.);
        TOP "topRow":Ty::Int,flag::READONLY=>Def::Num(-1.);
        BOTTOM "bottomRow":Ty::Int,flag::READONLY=>Def::Num(-1.);
        SELECTION "selectionModel":Ty::Object("ItemSelectionModel");
        ANIMATE "animate":Ty::Bool=>Def::Bool(true);
        KEYS "keyNavigationEnabled":Ty::Bool=>Def::Bool(true);
        POINTER "pointerNavigationEnabled":Ty::Bool=>Def::Bool(true);
        CURRENT_ROW "currentRow":Ty::Int,flag::READONLY=>Def::Num(-1.);
        CURRENT_COLUMN "currentColumn":Ty::Int,flag::READONLY=>Def::Num(-1.);
        ALTERNATING "alternatingRows":Ty::Bool;
        BEHAVIOR "selectionBehavior":Ty::Enum("SelectionBehavior")=>Def::Num(1.);
        RESIZE_COLS "resizableColumns":Ty::Bool;
        RESIZE_ROWS "resizableRows":Ty::Bool;
        TRIGGERS "editTriggers":Ty::Enum("EditTriggers")=>Def::Num(10.);
        MODE "selectionMode":Ty::Enum("SelectionMode")=>Def::Num(2.);
        ACCESS "delegateModelAccess":Ty::Int;
    }
    signals{
        UPDATED "layoutChanged";
        ROW_MOVED "rowMoved"("logicalIndex","oldVisualIndex","newVisualIndex");
        COL_MOVED "columnMoved"("logicalIndex","oldVisualIndex","newVisualIndex");
    }
    methods{
        "edit"=>|o,a|Ok(edit::open(o,a));
        "closeEditor"=>|o,_|Ok(edit::close(o,false));
        "forceLayout"=>|o,_|{layout(o);Ok(Value::Undefined)};
        "itemAtCell"=>|o,a|Ok(item_at(o,point(a)));
        "itemAtIndex"=>|o,a|Ok(item_at(o,from_index(o,a)));
        "cellAtPosition"=>|o,a|Ok(hit(o,a));
        "cellAtPos"=>|o,a|Ok(hit(o,a));
        "cellAtIndex"=>|o,a|Ok(point_value(from_index(o,a)));
        "rowAtIndex"=>|o,a|Ok(from_index(o,a).1.into());
        "columnAtIndex"=>|o,a|Ok(from_index(o,a).0.into());
        "modelIndex"=>|o,a|Ok(model_index(o,a));
        "index"=>|o,a|Ok(model_index(o,a));
        "positionViewAtCell"=>|o,a|Ok(position(o,point(a),after_cell(a)));
        "positionViewAtIndex"=>|o,a|Ok(position(o,from_index(o,a),a.get(1..).unwrap_or_default()));
        "positionViewAtRow"=>|o,a|Ok(position(o,(-1,num(a,0)),a.get(1..).unwrap_or_default()));
        "positionViewAtColumn"=>|o,a|Ok(position(o,(num(a,0),-1),a.get(1..).unwrap_or_default()));
        "isColumnLoaded"=>|o,a|Ok(loaded(o,0,num(a,0)).into());
        "columnWidth"=>|o,a|Ok(measure(o,0,num(a,0),Size::Actual));
        "implicitColumnWidth"=>|o,a|Ok(measure(o,0,num(a,0),Size::Implicit));
        "explicitColumnWidth"=>|o,a|Ok(measure(o,0,num(a,0),Size::Explicit));
        "setColumnWidth"=>|o,a|Ok(resize(o,0,Some(a)));
        "clearColumnWidths"=>|o,_|Ok(resize(o,0,None));
        "moveColumn"=>|o,a|Ok(reorder(o,0,Some(a)));
        "clearColumnReordering"=>|o,_|Ok(reorder(o,0,None));
        "isRowLoaded"=>|o,a|Ok(loaded(o,1,num(a,0)).into());
        "rowHeight"=>|o,a|Ok(measure(o,1,num(a,0),Size::Actual));
        "implicitRowHeight"=>|o,a|Ok(measure(o,1,num(a,0),Size::Implicit));
        "explicitRowHeight"=>|o,a|Ok(measure(o,1,num(a,0),Size::Explicit));
        "setRowHeight"=>|o,a|Ok(resize(o,1,Some(a)));
        "clearRowHeights"=>|o,_|Ok(resize(o,1,None));
        "moveRow"=>|o,a|Ok(reorder(o,1,Some(a)));
        "clearRowReordering"=>|o,_|Ok(reorder(o,1,None));
    }
    enums{
        "SelectionBehavior"{SelectionDisabled=0,SelectCells=1,SelectRows=2,SelectColumns=3}
        "SelectionMode"{SingleSelection=0,ContiguousSelection=1,ExtendedSelection=2}
        "EditTriggers"{NoEditTriggers=0,SingleTapped=1,DoubleTapped=2,SelectedTapped=4,EditKeyPressed=8,AnyKeyPressed=16}
    }
}}
type Coord = (i32, i32);
fn num(a: &[Value], i: usize) -> i32 {
    a.get(i).map_or(-1, |v| v.number() as i32)
}
fn point(a: &[Value]) -> Coord {
    if let Some(Value::Point(p)) = a.first() { (p.x as i32, p.y as i32) } else { (num(a, 0), num(a, 1)) }
}
fn after_cell(a: &[Value]) -> &[Value] {
    let cell = if matches!(a.first(), Some(Value::Point(_))) { 1 } else { 2 };
    a.get(cell..).unwrap_or_default()
}
fn point_value((c, r): Coord) -> Value {
    Value::Point(Point::new(c as f64, r as f64))
}
fn item_at(o: &Obj, (c, r): Coord) -> Value {
    Value::object(state(o).items.borrow().get(&(c as usize, r as usize)).cloned())
}
fn model_index(o: &Obj, a: &[Value]) -> Value {
    let (c, r) = if matches!(a.first(), Some(Value::Point(_))) { point(a) } else { (num(a, 1), num(a, 0)) };
    let tracks = state(o).tracks.borrow();
    // Qt's TreeView leaves moved rows and columns out of its indices.
    let (r, c) = if o.is_class(&TREE) {
        (r as usize, c as usize)
    } else {
        (tracks[1].logical(r as usize), tracks[0].logical(c as usize))
    };
    if r >= tracks[1].count || c >= tracks[0].count {
        return index::invalid(o.engine());
    }
    let m = o.obj(t::MODEL).or_else(|| state(o).adapter.get().cloned());
    if o.is_class(&TREE)
        && let Some(path) = state(o).adapter().path(r)
        && let Some(m) = &m
    {
        return index::at_path(m, &path, c);
    }
    m.map_or_else(|| index::invalid(o.engine()), |m| index::snapshot(&m, r, c))
}
fn from_index(o: &Obj, a: &[Value]) -> Coord {
    let Some(m) = o.obj(t::MODEL).or_else(|| state(o).adapter.get().cloned()) else { return (-1, -1) };
    if o.is_class(&TREE) && state(o).adapter.get().is_some() {
        let Some((p, c)) = a.first().and_then(|v| index::path(&m, v)) else { return (-1, -1) };
        return state(o)
            .adapter()
            .paths
            .borrow()
            .iter()
            .position(|x| *x == p)
            .map_or((-1, -1), |r| (c as i32, r as i32));
    }
    let Some((r, c)) = a.first().and_then(|v| index::position(&m, v)) else { return (-1, -1) };
    let tracks = state(o).tracks.borrow();
    (tracks[0].visual(c) as i32, tracks[1].visual(r) as i32)
}
fn hit(o: &Obj, a: &[Value]) -> Value {
    let p = if let Some(Value::Point(p)) = a.first() { *p } else { Point::new(num(a, 0) as f64, num(a, 1) as f64) };
    let include = after_cell(a).first().is_some_and(Value::truthy);
    let tracks = state(o).tracks.borrow();
    let cell = tracks[0].at(p.x, include).zip(tracks[1].at(p.y, include));
    point_value(cell.map_or((-1, -1), |(c, r)| (c as i32, r as i32)))
}
fn position(o: &Obj, (c, r): Coord, a: &[Value]) -> Value {
    let s = state(o);
    let mode = num(a, 0);
    for (d, i) in [c, r].into_iter().enumerate() {
        let axis = Axis::from(d);
        let w = scroll::viewport(o, axis);
        let x = scroll::offset(o, axis);
        let offset = match a.get(1) {
            Some(Value::Point(p)) => [p.x, p.y][d],
            Some(v) => v.number(),
            None => 0.,
        };
        let tracks = s.tracks.borrow();
        let t = &tracks[d];
        let i = i as usize;
        if i >= t.count {
            continue;
        }
        let (lo, hi) = (t.start(i), t.start(i) + t.size(i));
        let bits = mode >> (5 * d);
        let to = if bits & 1 != 0 {
            lo
        } else if bits & 2 != 0 {
            hi - w
        } else if bits & 4 != 0 {
            (hi + lo - w) * 0.5
        } else if mode & 4096 != 0 && lo < x + w && hi > x {
            continue;
        } else if mode & 12288 != 0 {
            if lo < x {
                lo
            } else if hi > x + w {
                hi - w
            } else {
                continue;
            }
        } else {
            continue;
        };
        let to = (to + offset).clamp(0., (t.extent() - w).max(0.));
        drop(tracks);
        scroll::move_to(o, &s.track, axis, to);
    }
    polish::request(o);
    Value::Undefined
}
fn loaded(o: &Obj, d: usize, i: i32) -> bool {
    state(o).items.borrow().keys().any(|&(c, r)| [c, r][d] == i as usize)
}
enum Size {
    Actual,
    Implicit,
    Explicit,
}
fn measure(o: &Obj, d: usize, i: i32, size: Size) -> Value {
    let tracks = state(o).tracks.borrow();
    let axis = &tracks[d];
    let map = match size {
        Size::Explicit => &axis.explicit,
        _ if !loaded(o, d, i) => return (-1.).into(),
        Size::Implicit => &axis.implicit,
        Size::Actual => &axis.resolved,
    };
    map.get(&(i as usize)).copied().unwrap_or(-1.).into()
}
fn resize(o: &Obj, d: usize, a: Option<&[Value]>) -> Value {
    if let Some(p) = sync::parent(o, d)
        && sync::parent(&p, d).is_none()
    {
        return resize(&p, d, a);
    }
    let mut tracks = state(o).tracks.borrow_mut();
    let map = &mut tracks[d].explicit;
    if let Some(a) = a {
        let i = num(a, 0);
        if i < 0 {
            return Value::Undefined;
        }
        if let Some(v) = a.get(1).map(Value::number).filter(|v| *v >= 0.) {
            map.insert(i as usize, v);
        } else {
            map.remove(&(i as usize));
        }
    } else {
        map.clear()
    }
    tracks[d].clear();
    drop(tracks);
    polish::request(o);
    Value::Undefined
}
fn reorder(o: &Obj, d: usize, a: Option<&[Value]>) -> Value {
    if let Some(p) = sync::parent(o, d)
        && sync::parent(&p, d).is_none()
    {
        return reorder(&p, d, a);
    }
    let s = state(o);
    let mut tracks = s.tracks.borrow_mut();
    let axis = &mut tracks[d];
    if let Some(a) = a {
        let (from, to) = (num(a, 0) as usize, num(a, 1) as usize);
        if from >= axis.count || to >= axis.count || from == to {
            return Value::Undefined;
        }
        let logical = axis.logical(from);
        axis.reorder(from, to);
        drop(tracks);
        o.emit([t::COL_MOVED, t::ROW_MOVED][d], &[logical.into(), from.into(), to.into()]);
    } else {
        axis.order.clear();
        drop(tracks)
    }
    if s.adapter.get().is_some() {
        s.reset(o)
    }
    Value::Undefined
}
struct State {
    connections: sync::Connections,
    last_tap: Cell<Option<(Coord, u64)>>,
    editor: RefCell<Option<edit::Editor>>,
    track: scroll::Track,
    busy: Cell<bool>,
    pending: Cell<bool>,
    current_moved: Cell<bool>,
    source: Delegates,
    _listener: Listener,
    adapter: OnceCell<Obj>,
    tracks: RefCell<[Tracks; 2]>,
    items: RefCell<BTreeMap<(usize, usize), Obj>>,
}
impl State {
    fn new(o: &Obj) -> Self {
        let weak = o.downgrade();
        let source = Delegates::new(o);
        let listener: Listener = Rc::new(move |event| {
            let Some(o) = weak.upgrade() else { return };
            match event {
                Event::Init(_, p) | Event::Reused(_, p) if item::is_item(p) => {
                    if p.parent().is_none() {
                        p.set_parent(Some(&o))
                    }
                    item::set_parent_item(p, Some(&scroll::content(&o)));
                    p.attached(&ATT).set(att::VIEW, o.clone());
                    if matches!(event, Event::Reused(..)) {
                        p.attached(&ATT).emit(att::REUSED, &[])
                    } else {
                        let weak = o.downgrade();
                        item::watch(p, move |_, c| {
                            if matches!(c, item::Change::ImplicitWidth | item::Change::ImplicitHeight)
                                && let Some(o) = weak.upgrade()
                            {
                                polish::request(&o)
                            }
                        });
                    }
                }
                Event::Pooled(p) => p.attached(&ATT).emit(att::POOLED, &[]),
                _ => {}
            }
        });
        source.watch(&listener);
        Self {
            connections: Default::default(),
            last_tap: Default::default(),
            editor: Default::default(),
            track: Default::default(),
            busy: Cell::new(false),
            pending: Cell::new(false),
            current_moved: Cell::new(false),
            source,
            _listener: listener,
            adapter: OnceCell::new(),
            tracks: Default::default(),
            items: Default::default(),
        }
    }
    fn adapter(&self) -> &model::Cells {
        self.adapter.get().unwrap().state().unwrap()
    }
    fn reset(&self, o: &Obj) {
        if self.busy.replace(true) {
            self.pending.set(true);
            return;
        }
        self.pending.set(false);
        edit::close(o, false);
        self.items.take();
        self.source.clear();
        let (rows, cols) = self.adapter().dimensions(o);
        for (axis, n) in self.tracks.borrow_mut().iter_mut().zip([cols, rows]) {
            axis.clear();
            if axis.count != n {
                axis.order.clear()
            }
            axis.count = n;
        }
        o.set(t::ROWS, rows);
        o.set(t::COLUMNS, cols);
        self.source.set_model(&self.adapter.get().unwrap().clone().into());
        self.source.set_delegate(o.obj(t::DELEGATE));
        self.busy.set(false);
        self.current_moved.set(true);
        polish::request(o);
    }
}
fn state(o: &Obj) -> &State {
    o.state().unwrap()
}
struct View;
impl item::Visual for View {
    fn polish(&self, o: &Obj) {
        layout(o)
    }
}
impl flickable::Content for View {
    fn tapped(&self, o: &Obj, e: &crate::pointer::Pointer) {
        edit::tap(o, e)
    }
    fn key(&self, o: &Obj, e: &dux_scene::KeyEvent) -> bool {
        edit::key(o, e)
    }
    fn moved(&self, o: &Obj) {
        if !state(o).busy.get() {
            for d in 0..2 {
                if let Some(p) = sync::parent(o, d)
                    && !state(&p).busy.get()
                {
                    let axis = Axis::from(d);
                    scroll::move_to(&p, &state(&p).track, axis, scroll::offset(o, axis));
                }
            }
            polish::request(o)
        }
    }
}
impl Native for State {
    fn begin(&self, o: &Obj) {
        item::set_visual(o, &View);
        scroll::set_scroll(o, &View);
        if o.is_class(&TREE) {
            o.set_quiet(t::BEHAVIOR, 2);
            o.set_quiet(tree::tree_view::ROOT, index::invalid(o.engine()));
        }
    }
    fn complete(&self, o: &Obj) {
        let cells = Obj::of(o.engine(), &model::CELLS);
        cells.set_parent(Some(o));
        let _ = self.adapter.set(cells);
        self.adapter().init(o);
        self.reset(o);
        self.connections.bind(o)
    }
    fn changed(&self, o: &Obj, slot: Slot, _: &Value) {
        if self.adapter.get().is_none() {
            return;
        }
        if matches!(slot, t::SELECTION | t::MODEL | t::SYNC) {
            self.connections.bind(o)
        }
        if slot == t::MODEL {
            self.adapter().expanded.take();
            self.adapter().init(o);
        }
        if matches!(slot, t::MODEL | t::DELEGATE | t::TRANSPOSE | tree::tree_view::ROOT) {
            self.reset(o)
        } else if matches!(slot, t::ROW_GAP | t::COL_GAP | t::ROW_PROVIDER | t::COL_PROVIDER | t::SYNC | t::DIRECTION) {
            polish::request(o)
        }
    }
    fn destroyed(&self, _: &Obj) {
        self.connections.clear();
        if let Some(editor) = self.editor.take() {
            editor.source.clear()
        }
        self.items.take();
        self.source.clear()
    }
}
fn layout(o: &Obj) {
    let s = state(o);
    if s.adapter.get().is_none() || s.busy.get() {
        return;
    }
    if s.pending.get() {
        s.reset(o)
    }
    if s.current_moved.take() {
        sync::update(o)
    }
    s.busy.set(true);
    let mut tracks = s.tracks.borrow().clone();
    let mut items = s.items.take();
    let providers = [o.get(t::COL_PROVIDER), o.get(t::ROW_PROVIDER)];
    let axes = [Axis::X, Axis::Y];
    let synced = [0, 1].map(|d| sync::pull(o, d, &mut tracks[d]));
    for (d, track) in tracks.iter_mut().enumerate() {
        track.gap = o.num([t::COL_GAP, t::ROW_GAP][d]);
        track.build();
    }
    let rows = tracks[1].count;
    let window =
        |tracks: &[Tracks; 2]| axes.map(|a| tracks[a as usize].range(scroll::offset(o, a), scroll::viewport(o, a)));
    let mut ranges = window(&tracks);
    // A delegate can change the estimate. Fill the newly exposed strips until stable.
    for _ in 0..16 {
        let mut sizes: [BTreeMap<usize, f64>; 2] = Default::default();
        for c in ranges[0].clone() {
            for r in ranges[1].clone() {
                let Some(i) = c.checked_mul(rows).and_then(|i| i.checked_add(r)) else { continue };
                if let std::collections::btree_map::Entry::Vacant(e) = items.entry((c, r)) {
                    let Some(p) = s.source.object(i, Mode::Now) else { continue };
                    if !item::is_item(&p) {
                        s.source.release(&p, false);
                        continue;
                    }
                    e.insert(p);
                }
                let p = &items[&(c, r)];
                for (d, slot) in [item::item::IMPLICIT_WIDTH, item::item::IMPLICIT_HEIGHT].into_iter().enumerate() {
                    let v = sizes[d].entry([c, r][d]).or_default();
                    *v = v.max(p.num(slot));
                }
            }
        }
        for (d, axis) in tracks.iter_mut().enumerate() {
            for (&i, &implicit) in &sizes[d] {
                axis.implicit.insert(i, implicit);
                if synced[d] {
                    continue;
                }
                let size = if providers[d].is_nullish() {
                    axis.explicit.get(&i).copied()
                } else {
                    o.engine()
                        .call(&providers[d], &o.clone().into(), &[i.into()])
                        .map_err(|e| o.warn(&e.message))
                        .ok()
                        .map(|v| v.number())
                };
                axis.resolved.insert(
                    i,
                    size.filter(|v| *v >= 0. && v.is_finite()).unwrap_or(if implicit > 0. { implicit } else { 50. }),
                );
            }
            axis.build();
        }
        let next = window(&tracks);
        if next == ranges {
            break;
        }
        ranges = next;
    }
    items.retain(|&(c, r), p| {
        let rect = Rect::new(tracks[0].start(c), tracks[1].start(r), tracks[0].size(c), tracks[1].size(r));
        if ranges[0].contains(&c) && ranges[1].contains(&r) && rect.w > 0. && rect.h > 0. {
            item::set_geometry(p, rect);
            true
        } else {
            let editing = s.editor.borrow().as_ref().is_some_and(|e| e.cell == (c, r));
            if editing {
                edit::close(o, false);
            }
            item::set_parent_item(p, None);
            s.source.release(p, o.flag(t::REUSE));
            false
        }
    });
    s.source.drain(1);
    let extents = tracks.each_ref().map(Tracks::extent);
    let updated = *s.tracks.borrow() != tracks;
    s.tracks.replace(tracks);
    s.items.replace(items);
    for (d, axis) in axes.into_iter().enumerate() {
        let limits = s
            .items
            .borrow()
            .keys()
            .map(|&(c, r)| [c, r][d] as i32)
            .fold(None, |limits: Option<(i32, i32)>, i| Some(limits.map_or((i, i), |(lo, hi)| (lo.min(i), hi.max(i)))))
            .unwrap_or((-1, -1));
        o.set([t::LEFT, t::TOP][d], limits.0);
        o.set([t::RIGHT, t::BOTTOM][d], limits.1);
        scroll::set_content_size(o, &s.track, axis, extents[d]);
    }
    s.busy.set(false);
    if updated {
        o.emit(t::UPDATED, &[])
    }
    if s.pending.get() {
        polish::request(o)
    }
}
