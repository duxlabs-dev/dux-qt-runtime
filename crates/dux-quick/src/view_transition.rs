//! Transitions shared by views, positioners and state groups.

use dux_engine::{Engine, Native, Obj, ObjList, Slot, Value, WeakObj, builtin::QT_OBJECT, class};
use dux_scene::Point;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crate::animation::{Change, Job, Playback};
use crate::item::item as i;

class! {
    pub TRANSITION "Transition": QT_OBJECT, mod transition {
        state: |_| Rc::new(Count::default());
        default: "animations";
        props {
            FROM "from": Ty::String => Def::Str("*");
            TO "to": Ty::String => Def::Str("*");
            REVERSIBLE "reversible": Ty::Bool;
            RUNNING "running": Ty::Bool, flag::READONLY;
            ANIMATIONS "animations": Ty::List("Animation"), flag::DEFER_CHILDREN;
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
        }
    }
}
class! {
    pub VIEW_TRANSITION "ViewTransition", mod view_transition {
        kind: Kind::Abstract("ViewTransition is an attached property");
        attached: ATTACHED;
    }
}
class! {
    pub ATTACHED "QQuickViewTransitionAttached", mod attached {
        props {
            INDEX "index": Ty::Int, flag::READONLY | flag::FINAL => Def::Num(-1.);
            ITEM "item": Ty::Object("Item"), flag::READONLY | flag::FINAL;
            DESTINATION "destination": Ty::Point, flag::READONLY | flag::FINAL;
            TARGET_INDEXES "targetIndexes": Ty::Array, flag::READONLY | flag::FINAL;
            TARGET_ITEMS "targetItems": Ty::List("Item"), flag::READONLY | flag::FINAL;
        }
    }
}

#[derive(Default)]
struct Count(Cell<usize>);
impl Native for Count {}

/// Each delegate has its own playback. Only the first start and last stop
/// change the shared Transition.running.
#[derive(Default)]
pub(crate) struct Runner {
    playback: Playback,
    current: RefCell<WeakObj>,
}

impl Runner {
    pub fn stop(&self) {
        self.playback.stop();
        Self::release(self.current.take());
    }
    fn release(transition: WeakObj) {
        if let Some(t) = transition.upgrade() {
            let count = &t.state::<Count>().unwrap().0;
            count.set(count.get() - 1);
            if count.get() == 0 {
                t.set(transition::RUNNING, false);
            }
        }
    }
    pub fn start(self: &Rc<Self>, t: &Obj, job: Job, finished: impl FnOnce() + 'static) {
        self.stop();
        let weak = Rc::downgrade(self);
        let goes_on = self.playback.start(t.engine(), job, move || {
            if let Some(r) = weak.upgrade() {
                let current = r.current.take();
                finished();
                Self::release(current);
            }
        });
        if goes_on {
            self.current.replace(t.downgrade());
            let count = &t.state::<Count>().unwrap().0;
            count.set(count.get() + 1);
            t.set(transition::RUNNING, true);
        }
    }
}

pub(crate) fn build(t: &Obj, changes: &mut [Change], fallback: Option<&Obj>, reverse: bool) -> Job {
    t.execute_deferred();
    Job::parallel(t.objects(transition::ANIMATIONS).iter().map(|a| Job::build(a, changes, fallback, reverse)).collect())
}

/// Drives a property of a control by the transition it has for it.
#[derive(Default)]
pub struct Drive(Rc<Runner>);
impl Drive {
    pub fn stop(&self) {
        self.0.stop();
    }
    pub fn start(&self, t: &Obj, o: &Obj, slot: Slot, to: Value, finished: impl FnOnce() + 'static) {
        self.0.stop();
        if !t.is_class(&TRANSITION) || !t.flag(transition::ENABLED) {
            o.set(slot, to);
            return finished();
        }
        let mut change = [Change::new(o, slot, to)];
        let job = build(t, &mut change, Some(o), false);
        let [change] = change;
        if !change.used {
            o.set(slot, change.to);
        }
        self.0.start(t, job, finished);
    }
}

class! {
    PLAYER "ViewTransitionPlayer", mod player {
        state: |_| Rc::new(Player::default());
    }
}
#[derive(Default)]
struct Player(Rc<Runner>);
impl Native for Player {
    fn leaving(&self, _: &Obj) {
        self.0.stop();
    }
}

/// A delayed ScriptAction must see the delegate that started its job.
/// The next delegate may already have rebound the same Transition.
pub(crate) struct Snapshot(Vec<(usize, Value)>);
impl Snapshot {
    pub fn capture(script: &Obj) -> Option<Self> {
        let attached = script.attached_if(&ATTACHED)?;
        Some(Self((0..ATTACHED.slot_count()).map(|slot| (slot, attached.get(slot))).collect()))
    }
    pub fn apply(&self, script: &Obj) {
        script.attached(&ATTACHED).set_together(&self.0);
    }
}

/// Stop at the current position. A cancelled run doesn't call its completion.
pub fn cancel(item: &Obj) {
    if let Some(owner) = item.attached_if(&PLAYER) {
        owner.state::<Player>().unwrap().0.stop();
    }
}

pub fn active(item: &Obj) -> bool {
    item.attached_if(&PLAYER).is_some_and(|p| p.state::<Player>().unwrap().0.playback.active())
}

/// Pass the selected add, move, remove, populate or displacement transition.
/// `targets` lists the directly affected indexes and items, even when `item`
/// is a displaced neighbour. Set the destination before layout writes x/y.
/// Completion can be synchronous (disabled or zero-duration transition).
pub fn run(
    t: &Obj,
    item: &Obj,
    index: i32,
    destination: Point,
    targets: &[(i32, Obj)],
    finished: impl FnOnce() + 'static,
) {
    cancel(item);
    if !t.is_class(&TRANSITION) || !t.flag(transition::ENABLED) {
        item.set_together(&[(i::X, destination.x.into()), (i::Y, destination.y.into())]);
        finished();
        return;
    }
    let data = [
        (attached::INDEX, index.into()),
        (attached::ITEM, item.clone().into()),
        (attached::DESTINATION, Value::Point(destination)),
        (attached::TARGET_INDEXES, Value::from(targets.iter().map(|(i, _)| Value::from(*i)).collect::<Vec<_>>())),
        (attached::TARGET_ITEMS, Value::List(ObjList::detached(targets.iter().map(|(_, o)| o.clone()).collect()))),
    ];
    // Attached properties can be read in any nested animation's scope.
    fn publish(obj: &Obj, data: &[(usize, Value)]) {
        obj.attached(&ATTACHED).set_together(data);
        for c in obj.owned_children() {
            publish(&c, data);
        }
    }
    t.execute_deferred();
    publish(t, &data);
    let mut changes = [Change::new(item, i::X, destination.x.into()), Change::new(item, i::Y, destination.y.into())];
    let job = build(t, &mut changes, Some(item), false);
    for c in changes {
        if !c.used {
            item.set(c.slot, c.to);
        }
    }
    let player = item.attached(&PLAYER);
    player.state::<Player>().unwrap().0.start(t, job, finished);
}

pub(crate) fn register(e: &Engine) {
    e.register("QtQuick", &[], &[("Transition", &TRANSITION), ("ViewTransition", &VIEW_TRANSITION)]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock, fixture};
    use std::time::{Duration, Instant};
    #[test]
    fn delayed_scripts_see_their_own_delegate() {
        let root = fixture::create(
            r#"import QtQuick
            Item {
                Item {}
                Item {}
                transitions: Transition {
                    SequentialAnimation {
                        PauseAnimation { duration: 30 }
                        ScriptAction { script: ViewTransition.item.z = ViewTransition.index + ViewTransition.destination.x }
                    }
                }
            }"#,
        );
        let t = root.objects(i::TRANSITIONS).remove(0);
        let items = crate::item::children(&root);
        for (index, item) in items.iter().enumerate() {
            run(&t, item, index as i32, Point::new(index as f64 * 10. + 1., 0.), &[], || {});
        }
        clock::tick(root.engine(), Instant::now() + Duration::from_millis(100));
        assert_eq!(items[0].num(i::Z), 1.);
        assert_eq!(items[1].num(i::Z), 12.);
        assert!(!clock::active(root.engine()));
        root.destroy();
    }

    #[test]
    fn a_failed_animation_leaves_those_before_it() {
        let root = fixture::create(
            r#"import QtQuick
            Item {
                component Broken: NumberAnimation { property Item nothing }
                transitions: Transition {
                    NumberAnimation { duration: 7 }
                    Broken { nothing.x: 1 }
                }
            }"#,
        );
        let told = Rc::new(RefCell::new(Vec::new()));
        let to = told.clone();
        root.engine().on_warning(move |e| to.borrow_mut().push(e.to_string()));
        let t = root.objects(i::TRANSITIONS).remove(0);
        t.execute_deferred();
        let made = t.objects(transition::ANIMATIONS);
        assert_eq!(made.len(), 1);
        assert!(!made[0].is_destroyed() && made[0].is_complete());
        assert_eq!(told.take(), ["file:///Case.qml:6:30: Cannot set properties on nothing as it is null"]);
        root.destroy();
    }

    #[test]
    fn concurrent_delegates() {
        let root = fixture::create(
            r#"import QtQuick
            Item {
                Item {}
                Item {}
                transitions: Transition {
                    NumberAnimation { property: "x"; from: ViewTransition.index * 10; duration: 100 }
                }
            }"#,
        );
        let t = root.objects(i::TRANSITIONS).remove(0);
        let items = crate::item::children(&root);
        let e = root.engine();
        assert!(!clock::active(e));
        let targets = [(1, items[0].clone()), (2, items[1].clone())];
        for (index, item) in &targets {
            run(&t, item, *index, Point::new(100., 50.), &targets, || {});
            assert_eq!(item.num(i::X), (*index * 10) as f64);
            assert_eq!(item.num(i::Y), 50.);
        }
        let now = Instant::now();
        clock::tick(e, now + Duration::from_millis(50));
        assert!(items[0].num(i::X) > 50.);
        cancel(&items[0]);
        assert!(t.flag(transition::RUNNING));
        clock::tick(e, now + Duration::from_millis(110));
        assert_eq!(items[1].num(i::X), 100.);
        assert!(!t.flag(transition::RUNNING));
        assert!(!clock::active(e));
        assert!(e.next_due().is_none());
        root.destroy();
    }
}
