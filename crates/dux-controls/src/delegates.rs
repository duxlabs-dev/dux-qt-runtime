//! Delegate controls and the attached objects used by their children.
use crate::{
    buttons::DELEGATE,
    control::{CONTROL, c},
    done, register_types,
};
use dux_engine::{
    Engine, Native, Obj, SigId, Slot, Value, class,
    model::Change,
    models::{
        delegate_model::{DELEGATE_MODEL, delegate_model as dm},
        delegates::{Event, Listener},
    },
};
use dux_quick::item::{self, item as i};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub fn register(e: &Engine) {
    register_types!(
        e,
        &[
            ("Tumbler", &TUMBLER),
            ("TreeViewDelegate", &TREE),
            ("TableViewDelegate", &TABLE),
            ("SelectionRectangle", &SELECTION),
            ("SwipeDelegate", &SWIPE),
            ("ContextMenu", &CONTEXT)
        ]
    );
    e.register("QtQuick.Templates", &[], &[("HeaderViewDelegate", &HEADER)]);
    for uri in &crate::MODULES[1..] {
        e.register(
            uri,
            &[],
            &[("HorizontalHeaderViewDelegate", &HORIZONTAL), ("VerticalHeaderViewDelegate", &VERTICAL)],
        );
    }
}
class! {
    HEADER "HeaderViewDelegate": DELEGATE,mod header{
        props{
            ORIENTATION "orientation":Ty::Int=>Def::Num(1.);
            VIEW "headerView":Ty::Object("Item"),flag::REQUIRED;
            MODEL "model":Ty::Var,flag::REQUIRED;
        }
    }
}
class! {HORIZONTAL "HorizontalHeaderViewDelegate":HEADER,mod horiz{}}
class! {VERTICAL "VerticalHeaderViewDelegate":HEADER,mod vert{state: |_|Rc::new(Vertical);}}
struct Vertical;
impl Native for Vertical {
    fn begin(&self, o: &Obj) {
        o.set(header::ORIENTATION, 2)
    }
}
class! {
    TABLE "TableViewDelegate":DELEGATE,mod table{
        props{
            VIEW "tableView":Ty::Object("Item"),flag::REQUIRED;
            CURRENT "current":Ty::Bool,flag::REQUIRED;
            SELECTED "selected":Ty::Bool,flag::REQUIRED;
            EDITING "editing":Ty::Bool,flag::REQUIRED;
        }
    }
}
class! {
    TREE "TreeViewDelegate":DELEGATE,mod tree{
        state: |_|Rc::new(TreeDelegate);
        props{
            VIEW "treeView":Ty::Object("Item"),flag::REQUIRED;
            INDENT "indentation":Ty::Real=>Def::Num(20.);
            LEFT "leftMargin":Ty::Real=>Def::Num(4.);
            RIGHT "rightMargin":Ty::Real=>Def::Num(4.);
            NODE "isTreeNode":Ty::Bool,flag::REQUIRED;
            CHILDREN "hasChildren":Ty::Bool,flag::REQUIRED;
            EXPANDED "expanded":Ty::Bool,flag::REQUIRED;
            DEPTH "depth":Ty::Int,flag::REQUIRED;
            CURRENT "current":Ty::Bool,flag::REQUIRED;
            SELECTED "selected":Ty::Bool,flag::REQUIRED;
            EDITING "editing":Ty::Bool,flag::REQUIRED;
        }
        signals{VIEW_CHANGED "treeviewChanged";}
    }
}
struct TreeDelegate;
impl Native for TreeDelegate {
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == tree::VIEW {
            o.emit(tree::VIEW_CHANGED, &[])
        }
    }
}
class! {
    CONTEXT "ContextMenu",mod context{
        attached:CONTEXT_ATT;
    }
}
class! {
    CONTEXT_ATT "ContextMenuAttached",mod context_att{
        state: |_|Rc::new(NoContextMenu);
        props{MENU "menu":Ty::Object("Menu");}
        signals{REQUESTED "requested"("position");}
    }
}
struct NoContextMenu;
impl NoContextMenu {
    fn tell(o: &Obj) {
        o.warn("ContextMenu is not supported yet")
    }
}
impl Native for NoContextMenu {
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == context_att::MENU && o.obj(s).is_some() {
            Self::tell(o)
        }
    }
    fn listened(&self, o: &Obj, signal: SigId, on: bool) {
        if on && signal == context_att::REQUESTED {
            Self::tell(o)
        }
    }
}
class! {
    SELECTION "SelectionRectangle":CONTROL,mod selection{
        state: |_|Rc::new(NoSelection);
        attached:SELECTION_ATT;
        props{
            MODE "selectionMode":Ty::Int=>Def::Num(2.);
            TARGET "target":Ty::Object("Item");
            TL "topLeftHandle":Ty::Component;
            BR "bottomRightHandle":Ty::Component;
            ACTIVE "active":Ty::Bool,flag::READONLY;
            DRAGGING "dragging":Ty::Bool,flag::READONLY;
        }
        enums{"SelectionMode"{Drag=0,PressAndHold=1,Auto=2}}
    }
}
struct NoSelection;
impl Native for NoSelection {
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == selection::TARGET && o.obj(s).is_some() {
            o.warn("SelectionRectangle is not supported yet, nothing can be selected with it")
        }
    }
}
class! {
    SELECTION_ATT "SelectionRectangleAttached",mod selection_att{
        props{
            CONTROL "control":Ty::Object("SelectionRectangle"),flag::READONLY;
            DRAGGING "dragging":Ty::Bool,flag::READONLY;
        }
    }
}
class! {
    pub(crate) SWIPE "SwipeDelegate":DELEGATE,mod swipe{
        attached:SWIPE_ATT;
        props{SWIPE "swipe":Ty::Group(&ACTIONS),flag::READONLY;}
        enums{"Side"{Left=1,Right=-1}}
    }
}
class! {
    SWIPE_ATT "SwipeDelegateAttached",mod swipe_att{
        state: |_|Rc::new(NoSwipeClicks);
        props{PRESSED "pressed":Ty::Bool,flag::READONLY;}
        signals{CLICKED "clicked";}
    }
}
struct NoSwipeClicks;
impl Native for NoSwipeClicks {
    fn listened(&self, o: &Obj, signal: SigId, on: bool) {
        if on && signal == swipe_att::CLICKED {
            o.warn("SwipeDelegate.clicked is not supported yet")
        }
    }
}
class! {
    ACTIONS "Swipe",mod actions{
        props{
            POS "position":Ty::Real,flag::READONLY;
            COMPLETE "complete":Ty::Bool,flag::READONLY;
            LEFT "left":Ty::Component;
            RIGHT "right":Ty::Component;
            BEHIND "behind":Ty::Component;
            LEFT_ITEM "leftItem":Ty::Object("Item"),flag::READONLY;
            RIGHT_ITEM "rightItem":Ty::Object("Item"),flag::READONLY;
            BEHIND_ITEM "behindItem":Ty::Object("Item"),flag::READONLY;
            ENABLED "enabled":Ty::Bool=>Def::Bool(true);
            TRANSITION "transition":Ty::Object("Transition");
        }
        signals{COMPLETED "completed"; OPENED "opened"; CLOSED "closed";}
        methods{
            "open"=>|o,a|{open(o,crate::number(a,0));done()};
            "close"=>|o,_|{open(o,0.);done()};
        }
    }
}
fn open(o: &Obj, side: f64) {
    if !o.flag(actions::ENABLED) || o.num(actions::POS) == side {
        return;
    }
    let Some(owner) = o.parent() else { return };
    let (comp, slot) = if o.obj(actions::BEHIND).is_some() {
        (actions::BEHIND, actions::BEHIND_ITEM)
    } else if side > 0. {
        (actions::LEFT, actions::LEFT_ITEM)
    } else {
        (actions::RIGHT, actions::RIGHT_ITEM)
    };
    let mut offset = 0.;
    if side != 0. {
        if o.obj(slot).is_none()
            && let Some(component) = o.obj(comp)
            && let Some(part) = dux_engine::builtin::recipe(&component)
                .and_then(|r| dux_engine::Making::start(o.engine(), &r, Some(&owner), None, None))
                .and_then(dux_engine::Making::finish)
                .map_err(|e| o.engine().warn(&e))
                .ok()
            && item::is_item(&part)
        {
            o.set(slot, part);
        }
        let Some(part) = o.obj(slot) else { return };
        offset = side * part.num(i::WIDTH);
        part.set(i::Z, -2.);
        part.set(i::X, if side > 0. { 0. } else { owner.num(i::WIDTH) + offset });
    }
    for (s, x) in [(c::CONTENT, owner.num(c::LEFT)), (c::BACKGROUND, owner.num(c::LEFT_INSET))] {
        if let Some(p) = owner.obj(s) {
            p.set(i::X, x + offset)
        }
    }
    o.set_together(&[(actions::POS, side.into()), (actions::COMPLETE, (side != 0.).into())]);
    if side != 0. {
        o.emit(actions::COMPLETED, &[]);
        o.emit(actions::OPENED, &[])
    } else {
        o.emit(actions::CLOSED, &[])
    }
}

class! {
    pub(crate) TUMBLER "Tumbler":CONTROL,mod wheel{
        state: |_|Rc::new(Wheel::default());
        attached:WHEEL_ATT;
        props{
            MODEL "model":Ty::Var;
            COUNT "count":Ty::Int,flag::READONLY;
            CURRENT "currentIndex":Ty::Int=>Def::Num(-1.);
            ITEM "currentItem":Ty::Object("Item"),flag::READONLY;
            DELEGATE "delegate":Ty::Component;
            VISIBLE "visibleItemCount":Ty::Int=>Def::Num(5.);
            WRAP "wrap":Ty::Bool=>Def::Bool(true);
            MOVING "moving":Ty::Bool,flag::READONLY;
            DECEL "flickDeceleration":Ty::Real=>Def::Num(100.);
        }
        methods{"positionViewAtIndex"=>|o,a|{
            let half=(o.num(wheel::VISIBLE)/2.).floor();
            let offset=match crate::number(a,1) as i32{0=>half,2=>-half,_=>0.};
            o.set(wheel::CURRENT,crate::number(a,0)+offset);done()
        };}
        enums{"PositionMode"{Beginning=0,Center=1,End=2,Visible=3,Contain=4,SnapPosition=5}}
    }
}
class! {
    WHEEL_ATT "TumblerAttached",mod attached{
        props{
            OWNER "tumbler":Ty::Object("Tumbler"),flag::READONLY;
            OFFSET "displacement":Ty::Real,flag::READONLY;
        }
    }
}
#[derive(Default)]
struct Wheel {
    model: RefCell<Option<Obj>>,
    delegates: RefCell<Vec<(i32, Obj)>>,
    busy: Cell<bool>,
    wrap: Cell<bool>,
    decel: Cell<bool>,
    listener: RefCell<Option<Listener>>,
}
impl Wheel {
    /// The items stay with their rows, and the current index with its item.
    fn rows_changed(&self, o: &Obj) {
        if self.busy.get() {
            return;
        }
        let Some(source) = self.model.borrow().as_ref().and_then(Obj::as_instances) else { return };
        let mut kept = vec![];
        for (_, part) in self.delegates.take() {
            match source.index_of(&part) {
                Some(row) => kept.push((row as i32, part)),
                None => {
                    item::set_parent_item(&part, None);
                    source.release(&part, false)
                }
            }
        }
        let current =
            o.obj(wheel::ITEM).and_then(|item| kept.iter().find(|(_, part)| *part == item)).map(|(row, _)| *row);
        self.delegates.replace(kept);
        self.arrange(o, false, current.unwrap_or(o.num(wheel::CURRENT) as i32))
    }
    fn refresh(&self, o: &Obj, reset: bool) {
        self.arrange(o, reset, o.num(wheel::CURRENT) as i32)
    }
    fn arrange(&self, o: &Obj, reset: bool, current: i32) {
        let Some(dm) = self.model.borrow().clone() else { return };
        if self.busy.replace(true) {
            return;
        }
        let source = dm.as_instances().unwrap();
        let mut old = self.delegates.take();
        if reset {
            for (_, part) in old.drain(..) {
                item::set_parent_item(&part, None);
                source.release(&part, false)
            }
            dm.set(dm::DELEGATE, o.get(wheel::DELEGATE));
            dm.set(dm::MODEL, o.get(wheel::MODEL));
        }
        let count = source.count().min(i32::MAX as usize) as i32;
        let visible = (o.num(wheel::VISIBLE) as i32).max(1);
        let current = if count == 0 { -1 } else { current.clamp(0, count - 1) };
        o.set(wheel::COUNT, count);
        o.set(wheel::CURRENT, current);
        if !self.wrap.get() {
            o.set(wheel::WRAP, count > visible)
        }
        let wrap = o.flag(wheel::WRAP);
        if !self.decel.get() {
            o.set(wheel::DECEL, if wrap { 100. } else { 1500. })
        }
        let h = o.num(c::AVAILABLE_H) / f64::from(visible);
        let mut active = vec![];
        let mut selected = None;
        let radius = (visible / 2 + 1).min(count);
        for delta in -radius..=radius {
            if count == 0 {
                break;
            }
            let index = current.saturating_add(delta);
            let index = if wrap { index.rem_euclid(count) } else { index };
            if !(0..count).contains(&index) || (wrap && (delta < -(count / 2) || delta > (count - 1) / 2)) {
                continue;
            }
            let part = if let Some(p) = old.iter().position(|(i, _)| *i == index) {
                old.swap_remove(p).1
            } else if let Some(part) = source.object(index as usize, dux_engine::Mode::Now) {
                part
            } else {
                continue;
            };
            if !item::is_item(&part) {
                source.release(&part, false);
                continue;
            }
            item::set_parent_item(&part, o.obj(c::CONTENT).as_ref());
            item::set_geometry(
                &part,
                dux_scene::Rect::new(
                    0.,
                    (f64::from(visible - 1) / 2. + f64::from(delta)) * h,
                    o.num(c::AVAILABLE_W),
                    h,
                ),
            );
            let a = part.attached(&WHEEL_ATT);
            a.set(attached::OWNER, o.clone());
            a.set(attached::OFFSET, -delta);
            if index == current {
                selected = Some(part.clone())
            }
            active.push((index, part));
        }
        for (_, p) in old {
            item::set_parent_item(&p, None);
            source.release(&p, false)
        }
        self.delegates.replace(active);
        o.set(wheel::ITEM, Value::object(selected));
        self.busy.set(false)
    }
}
impl Native for Wheel {
    fn complete(&self, o: &Obj) {
        if o.state::<crate::Styled>().is_none() {
            return;
        }
        if o.obj(wheel::DELEGATE).is_none() {
            let recipe = dux_engine::Recipe::Type(o.engine().native_type(&dux_quick::text::TEXT));
            o.set(wheel::DELEGATE, dux_engine::builtin::component(o.engine(), recipe, Some(o)))
        }
        let dm = crate::child(o, &DELEGATE_MODEL);
        let weak = o.downgrade();
        let listener: Listener = Rc::new(move |event| {
            let Event::Rows(changes) = event else { return };
            if changes.iter().all(|c| matches!(c, Change::Data { .. })) {
                return;
            }
            if let Some(o) = weak.upgrade() {
                o.state::<Wheel>().unwrap().rows_changed(&o)
            }
        });
        dm.as_instances().unwrap().watch(&listener);
        self.listener.replace(Some(listener));
        self.model.replace(Some(dm));
        self.refresh(o, true)
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if !self.busy.get() {
            if s == wheel::WRAP {
                self.wrap.set(true)
            }
            if s == wheel::DECEL {
                self.decel.set(true)
            }
            if s == wheel::CURRENT && o.is_complete() && (v.number() < 0. || v.number() >= o.num(wheel::COUNT)) {
                return None;
            }
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if matches!(
            s,
            wheel::MODEL
                | wheel::DELEGATE
                | wheel::CURRENT
                | wheel::VISIBLE
                | wheel::WRAP
                | c::AVAILABLE_W
                | c::AVAILABLE_H
        ) {
            self.refresh(o, matches!(s, wheel::MODEL | wheel::DELEGATE))
        }
    }
}
