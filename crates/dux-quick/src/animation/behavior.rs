use super::*;

class! {
    pub BEHAVIOR "Behavior": QT_OBJECT, mod behavior {
        state: |_| Rc::new(Behavior::default());
        default: "animation";
        props {
            ANIMATION "animation": Ty::Object("Animation"), flag::DEFER_CHILDREN;
            ENABLED "enabled": Ty::Bool => Def::Bool(true);
            TARGET_VALUE "targetValue": Ty::Var, flag::READONLY;
            TARGET_PROPERTY "targetProperty": Ty::Group(&TARGET), flag::READONLY;
        }
    }
}
class! {
    TARGET "QQuickProperty", mod target {
        state: |_| Rc::new(Target);
        props {
            NAME "name": Ty::String, flag::READONLY;
            OBJECT "object": Ty::Object(""), flag::READONLY;
        }
    }
}
// Most behaviors only animate. Keep the intercepted property weak until
// someone asks for the targetProperty group.
#[derive(Default)]
struct Behavior {
    finalized: Cell<bool>,
    initialized: Cell<bool>,
    pending: Cell<Option<(WeakObj, dux_engine::Atom)>>,
}

struct Target;
impl Native for Target {
    fn renew(&mut self) -> bool {
        true
    }

    fn adopted(&self, prop: &Obj, parent: &Obj) {
        if let Some((target, name)) = parent.state::<Behavior>().and_then(|b| b.pending.take()) {
            prop.set(target::NAME, Value::String(name.str().into()));
            prop.set(target::OBJECT, Value::object(target.upgrade()));
        }
    }
}

impl Native for Behavior {
    dux_engine::renew!();

    fn as_interceptor(&self) -> Option<&dyn Interceptor> {
        Some(self)
    }
}
impl Interceptor for Behavior {
    fn finalize(&self) {
        self.finalized.set(true);
    }
    fn attach(&self, o: &Obj, target: &Obj, s: Slot) {
        let name = target.ty().props[s].name;
        if let Some(prop) = o.stored_obj(behavior::TARGET_PROPERTY) {
            prop.set(target::NAME, Value::String(name.str().into()));
            prop.set(target::OBJECT, target.clone());
        } else {
            self.pending.set(Some((target.downgrade(), name)));
        }
    }
    fn intercept(&self, o: &Obj, target: &Obj, slot: Slot, value: &Value) -> bool {
        if !self.finalized.get() {
            // Ordinary bindings install their first result directly. Bindable
            // properties and subsequent writes go through the interceptor.
            if self.initialized.replace(true)
                || target.ty().brief(slot).has(dux_engine::types::flag::BINDABLE)
                || target.binding(slot).is_none()
            {
                o.set(behavior::TARGET_VALUE, value.clone());
            }
            return false;
        }
        let same = o.get(behavior::TARGET_VALUE).same(value);
        o.set(behavior::TARGET_VALUE, value.clone());
        if o.flag(behavior::ENABLED) {
            o.execute_deferred();
        }
        let Some(anim) = o.obj(behavior::ANIMATION) else { return false };
        let state = state(&anim);
        if !o.flag(behavior::ENABLED) {
            state.playback.stop();
            state.managed_running(&anim, false);
            return false;
        }
        if state.playback.active() && same {
            return true;
        }
        if !state.playback.active() && target.get(slot).same(value) {
            return false;
        }
        let mut changes = [Change::new(target, slot, value.clone())];
        let mut job = Job::build(&anim, &mut changes, Some(target), false);
        if state.playback.active() && (anim.is_class(&SPRING_ANIMATION) || anim.is_class(&SMOOTHED_ANIMATION)) {
            let glide = state.playback.carry_velocity(&mut job);
            state.playback.stop();
            state.managed_running(&anim, false);
            if !glide {
                return false;
            }
        }
        state.managed_running(&anim, true);
        let weak = anim.downgrade();
        state.playback.start(o.engine(), job, move || {
            if let Some(a) = weak.upgrade() {
                super::state(&a).managed_running(&a, false);
            }
        });
        changes[0].used
    }
}

#[test]
fn target_property_can_be_read_before_or_after_attach() {
    let o = crate::fixture::create("import QtQuick\nItem {}");
    for early in [false, true] {
        let b = Obj::of(o.engine(), &BEHAVIOR);
        let first = early.then(|| b.group(behavior::TARGET_PROPERTY).unwrap());
        o.intercept(crate::item::item::X, &b);
        assert_eq!(b.has_group(behavior::TARGET_PROPERTY), early);
        let prop = b.group(behavior::TARGET_PROPERTY).unwrap();
        if let Some(first) = first {
            assert_eq!(first, prop);
        }
        assert_eq!(&*prop.string(target::NAME), "x");
        assert_eq!(prop.obj(target::OBJECT).as_ref(), Some(&*o));
        b.destroy();
    }
}
