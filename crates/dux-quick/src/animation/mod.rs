//! Animation objects describe a timeline. Each start builds its own jobs,
//! so one Transition can run on many delegates at the same time.

mod behavior;
mod boundary;
mod controller;
mod job;
mod path;
use animation as a;
use dux_engine::{Engine, Interceptor, Native, Obj, Slot, Value, WeakObj, builtin::QT_OBJECT, class};
pub(crate) use job::{Change, Job, Playback, SCRIPT_STRING, Script, is_readonly, reparent, resolve};
pub use path::PATH_ANIMATION;
use property as p;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

class! {
    pub ANIMATION "Animation": QT_OBJECT, mod animation {
        kind: Kind::Abstract("Animation is an abstract class");
        state: |_| Rc::new(Animation::default());
        props {
            RUNNING "running": Ty::Bool, flag::COMPUTED;
            PAUSED "paused": Ty::Bool;
            ALWAYS_RUN_TO_END "alwaysRunToEnd": Ty::Bool;
            LOOPS "loops": Ty::Int => Def::Num(1.);
        }
        signals { STARTED "started"; STOPPED "stopped"; FINISHED "finished"; }
        notify {
            "loopCountChanged" => "loops";
        }
        methods {
            "start()" => |o,_| { o.set(a::RUNNING,true); Ok(Value::Undefined) };
            "stop()" => |o,_| { o.set(a::RUNNING,false); Ok(Value::Undefined) };
            "restart()" => |o,_| { o.set(a::RUNNING,false); o.set(a::RUNNING,true); Ok(Value::Undefined) };
            "pause()" => |o,_| { o.set(a::PAUSED,true); Ok(Value::Undefined) };
            "resume()" => |o,_| { o.set(a::PAUSED,false); Ok(Value::Undefined) };
            "complete()" => |o,_| { state(o).playback.complete(); Ok(Value::Undefined) };
        }
        enums { "Loops" { Infinite = -2 } }
    }
}

class! {
    pub PROPERTY_ANIMATION "PropertyAnimation": ANIMATION, mod property {
        props {
            DURATION "duration": Ty::Int => Def::Num(250.);
            FROM "from": Ty::Var, flag::VIRTUAL;
            TO "to": Ty::Var, flag::VIRTUAL;
            EASING "easing": Ty::Easing;
            TARGET "target": Ty::Object("");
            PROPERTY "property": Ty::String;
            PROPERTIES "properties": Ty::String;
            TARGETS "targets": Ty::List("");
            EXCLUDE "exclude": Ty::List("");
        }
    }
}
class! { pub NUMBER_ANIMATION "NumberAnimation": PROPERTY_ANIMATION, mod number {} }
class! { pub COLOR_ANIMATION "ColorAnimation": PROPERTY_ANIMATION, mod color {} }
class! { pub VECTOR_ANIMATION "Vector3dAnimation": PROPERTY_ANIMATION, mod vector {} }
class! {
    pub ROTATION_ANIMATION "RotationAnimation": PROPERTY_ANIMATION, mod rotation {
        props { DIRECTION "direction": Ty::Enum("RotationDirection"); }
        enums { "RotationDirection" { Numerical = 0, Shortest = 1, Clockwise = 2, Counterclockwise = 3 } }
    }
}
class! {
    pub SMOOTHED_ANIMATION "SmoothedAnimation": NUMBER_ANIMATION, mod smoothed {
        props {
            VELOCITY "velocity": Ty::Real => Def::Num(200.);
            REVERSING_MODE "reversingMode": Ty::Enum("ReversingMode");
            MAXIMUM_EASING_TIME "maximumEasingTime": Ty::Int => Def::Num(-1.);
        }
        enums { "ReversingMode" { Eased = 0, Immediate = 1, Sync = 2 } }
    }
}
class! {
    pub SPRING_ANIMATION "SpringAnimation": NUMBER_ANIMATION, mod spring {
        props {
            VELOCITY "velocity": Ty::Real;
            SPRING "spring": Ty::Real;
            DAMPING "damping": Ty::Real;
            EPSILON "epsilon": Ty::Real => Def::Num(0.01);
            MODULUS "modulus": Ty::Real;
            MASS "mass": Ty::Real => Def::Num(1.);
        }
        signals {
            // Qt declares it and never gives it.
            SYNC_CHANGED "syncChanged";
        }
    }
}
class! {
    pub ANIMATION_GROUP "AnimationGroup": ANIMATION, mod group {
        kind: Kind::Abstract("");
        default: "animations";
        props { ANIMATIONS "animations": Ty::List("Animation"); }
    }
}
class! { pub SEQUENTIAL "SequentialAnimation": ANIMATION_GROUP, mod sequential {} }
class! { pub PARALLEL "ParallelAnimation": ANIMATION_GROUP, mod parallel {} }
class! {
    pub PAUSE "PauseAnimation": ANIMATION, mod pause {
        props { DURATION "duration": Ty::Int => Def::Num(250.); }
    }
}
class! {
    pub SCRIPT_ACTION "ScriptAction": ANIMATION, mod script {
        props {
            SCRIPT "script": Ty::Group(&SCRIPT_STRING), flag::DEFERRED;
            NAME "scriptName": Ty::String;
        }
    }
}
class! {
    pub PROPERTY_ACTION "PropertyAction": ANIMATION, mod action {
        props {
            TARGET "target": Ty::Object("");
            PROPERTY "property": Ty::String;
            PROPERTIES "properties": Ty::String;
            TARGETS "targets": Ty::List("");
            EXCLUDE "exclude": Ty::List("");
            VALUE "value": Ty::Var;
        }
    }
}
class! {
    pub PARENT_ANIMATION "ParentAnimation": ANIMATION_GROUP, mod parent {
        props {
            TARGET "target": Ty::Object("Item");
            NEW_PARENT "newParent": Ty::Object("Item");
            VIA "via": Ty::Object("Item");
        }
    }
}
class! {
    pub ANCHOR_ANIMATION "AnchorAnimation": ANIMATION, mod anchor {
        props {
            TARGETS "targets": Ty::List("Item");
            DURATION "duration": Ty::Int => Def::Num(250.);
            EASING "easing": Ty::Easing;
        }
    }
}
class! {
    pub ANIMATOR "Animator": ANIMATION, mod animator {
        kind: Kind::Abstract("");
        props {
            TARGET "target": Ty::Object("Item");
            EASING "easing": Ty::Easing;
            DURATION "duration": Ty::Int => Def::Num(250.);
            TO "to": Ty::Real;
            FROM "from": Ty::Real;
        }
        notify {
            "targetItemChanged" => "target";
        }
    }
}
class! { pub X_ANIMATOR "XAnimator": ANIMATOR, mod x_animator {} }
class! { pub Y_ANIMATOR "YAnimator": ANIMATOR, mod y_animator {} }
class! { pub OPACITY_ANIMATOR "OpacityAnimator": ANIMATOR, mod opacity_animator {} }
class! { pub SCALE_ANIMATOR "ScaleAnimator": ANIMATOR, mod scale_animator {} }
class! {
    pub ROTATION_ANIMATOR "RotationAnimator": ANIMATOR, mod rotation_animator {
        props { DIRECTION "direction": Ty::Enum("RotationDirection"); }
        enums { "RotationDirection" { Numerical = 0, Shortest = 1, Clockwise = 2, Counterclockwise = 3 } }
    }
}
class! {
    pub UNIFORM_ANIMATOR "UniformAnimator": ANIMATOR, mod uniform {
        props { UNIFORM "uniform": Ty::String; }
    }
}
class! { pub EASING "Easing", mod curves { kind: Kind::Abstract(""); enums { "Type" {
    Linear = 0,
    InQuad = 1,
    OutQuad = 2,
    InOutQuad = 3,
    OutInQuad = 4,
    InCubic = 5,
    OutCubic = 6,
    InOutCubic = 7,
    OutInCubic = 8,
    InQuart = 9,
    OutQuart = 10,
    InOutQuart = 11,
    OutInQuart = 12,
    InQuint = 13,
    OutQuint = 14,
    InOutQuint = 15,
    OutInQuint = 16,
    InSine = 17,
    OutSine = 18,
    InOutSine = 19,
    OutInSine = 20,
    InExpo = 21,
    OutExpo = 22,
    InOutExpo = 23,
    OutInExpo = 24,
    InCirc = 25,
    OutCirc = 26,
    InOutCirc = 27,
    OutInCirc = 28,
    InElastic = 29,
    OutElastic = 30,
    InOutElastic = 31,
    OutInElastic = 32,
    InBack = 33,
    OutBack = 34,
    InOutBack = 35,
    OutInBack = 36,
    InBounce = 37,
    OutBounce = 38,
    InOutBounce = 39,
    OutInBounce = 40,
    InCurve = 41,
    OutCurve = 42,
    SineCurve = 43,
    CosineCurve = 44,
    BezierSpline = 45,
    TCBSpline = 46,
} } } }
pub(crate) fn register(e: &Engine) {
    e.register("Qt.labs.animation", &[], &[("BoundaryRule", &boundary::BOUNDARY_RULE)]);
    e.register(
        "QtQuick",
        &[],
        &[
            ("Animation", &ANIMATION),
            ("PropertyAnimation", &PROPERTY_ANIMATION),
            ("NumberAnimation", &NUMBER_ANIMATION),
            ("ColorAnimation", &COLOR_ANIMATION),
            ("Vector3dAnimation", &VECTOR_ANIMATION),
            ("RotationAnimation", &ROTATION_ANIMATION),
            ("SmoothedAnimation", &SMOOTHED_ANIMATION),
            ("SpringAnimation", &SPRING_ANIMATION),
            ("AnimationGroup", &ANIMATION_GROUP),
            ("SequentialAnimation", &SEQUENTIAL),
            ("ParallelAnimation", &PARALLEL),
            ("PauseAnimation", &PAUSE),
            ("ScriptAction", &SCRIPT_ACTION),
            ("PropertyAction", &PROPERTY_ACTION),
            ("ParentAnimation", &PARENT_ANIMATION),
            ("PathAnimation", &PATH_ANIMATION),
            ("AnchorAnimation", &ANCHOR_ANIMATION),
            ("Animator", &ANIMATOR),
            ("XAnimator", &X_ANIMATOR),
            ("YAnimator", &Y_ANIMATOR),
            ("OpacityAnimator", &OPACITY_ANIMATOR),
            ("ScaleAnimator", &SCALE_ANIMATOR),
            ("RotationAnimator", &ROTATION_ANIMATOR),
            ("UniformAnimator", &UNIFORM_ANIMATOR),
            ("Easing", &EASING),
            ("Behavior", &behavior::BEHAVIOR),
            ("AnimationController", &controller::CONTROLLER),
        ],
    );
}

#[derive(Default)]
struct Animation {
    playback: Playback,
    running: Cell<bool>,
    requested: Cell<Option<bool>>,
    from: Cell<bool>,
    to: Cell<bool>,
    on: RefCell<Option<(WeakObj, Slot)>>,
    managed: Cell<bool>,
}

fn state(o: &Obj) -> &Animation {
    o.state::<Animation>().unwrap()
}

impl Animation {
    fn start(&self, o: &Obj) {
        self.playback.stop();
        self.running.set(true);
        o.emit(a::STARTED, &[]);
        if !self.running.get() || o.is_destroyed() {
            return;
        }
        if o.is_class(&ANIMATOR) && crate::animator::wait(o, self.source_target()) {
            o.announce(a::RUNNING);
            return;
        }
        self.play(o, true);
    }
    fn source_target(&self) -> Option<Obj> {
        self.on.borrow().as_ref()?.0.upgrade()
    }
    fn play(&self, o: &Obj, notify: bool) {
        // Without loops it does nothing and runs until it is stopped, as in Qt. In a group, a Behavior or a Transition it
        // is over at once instead.
        if o.num(a::LOOPS) == 0. {
            if notify {
                o.announce(a::RUNNING);
            }
            return;
        }
        let mut changes = Vec::new();
        let source = self.on.borrow().clone();
        if let Some((weak, slot)) = source
            && (!o.is_class(&PROPERTY_ANIMATION) || self.to.get())
            && let Some(target) = weak.upgrade()
        {
            changes.push(Change::new(&target, slot, target.get(slot)));
        }
        let job = Job::build(o, &mut changes, None, false);
        let weak = o.downgrade();
        self.playback.start(o.engine(), job, move || {
            if let Some(o) = weak.upgrade() {
                let notify = state(&o).running.replace(false);
                if o.flag(a::PAUSED) {
                    o.set(a::PAUSED, false);
                }
                o.emit(a::STOPPED, &[]);
                if notify {
                    o.announce(a::RUNNING);
                }
                o.emit(a::FINISHED, &[]);
            }
        });
        if self.running.get() {
            if o.flag(a::PAUSED) {
                self.playback.pause();
            }
            if notify {
                o.announce(a::RUNNING);
            }
        }
    }
    fn stop(&self, o: &Obj) {
        self.running.set(false);
        if o.flag(a::PAUSED) {
            o.set(a::PAUSED, false);
        }
        if o.is_class(&ANIMATOR) {
            crate::animator::cancel_wait(o);
        }
        if o.flag(a::ALWAYS_RUN_TO_END) && self.playback.active() {
            self.playback.end_loop();
        } else {
            self.playback.stop();
            o.emit(a::STOPPED, &[]);
        }
        o.announce(a::RUNNING);
    }
    fn managed_running(&self, o: &Obj, on: bool) {
        self.managed.set(true);
        if self.running.replace(on) != on {
            o.announce(a::RUNNING);
        }
    }
}

impl Native for Animation {
    dux_engine::renew!();

    fn begin(&self, o: &Obj) {
        if o.is_class(&SMOOTHED_ANIMATION) {
            o.set(p::DURATION, -1);
        }
        let default = if o.is_class(&NUMBER_ANIMATION) || o.is_class(&ROTATION_ANIMATION) {
            Value::from(0)
        } else if o.is_class(&COLOR_ANIMATION) {
            Value::Color(dux_scene::Color::BLACK)
        } else if o.is_class(&VECTOR_ANIMATION) {
            Value::Vec3([0.; 3])
        } else {
            return;
        };
        o.set(p::FROM, default.clone());
        o.set(p::TO, default);
        self.from.set(false);
        self.to.set(false);
    }
    fn read(&self, _: &Obj, s: Slot) -> Value {
        if s == a::RUNNING { Value::Bool(self.running.get()) } else { Value::Undefined }
    }
    fn filter(&self, o: &Obj, s: Slot, v: Value) -> Option<Value> {
        if v.as_number().is_some_and(|n| n < 0.)
            && o.ty().props[s].name.str() == "duration"
            && !o.is_class(&SMOOTHED_ANIMATION)
        {
            o.warn("Cannot set a duration of < 0");
            return None;
        }
        if s == a::PAUSED && !self.running.get() && v.truthy() {
            o.warn("setPaused() cannot be used when animation isn't running.");
            return None;
        }
        if s == a::RUNNING {
            let on = v.truthy();
            self.requested.set(Some(on));
            if o.is_complete() && on != self.running.get() && !self.managed.get() {
                if on { self.start(o) } else { self.stop(o) }
            }
            return None;
        }
        if o.is_class(&PROPERTY_ANIMATION) && matches!(s, p::FROM | p::TO) {
            if s == p::FROM { &self.from } else { &self.to }.set(!matches!(v, Value::Undefined));
            if o.is_class(&COLOR_ANIMATION) {
                return v.as_color().map(Value::Color);
            }
        }
        if o.is_class(&ANIMATOR) {
            if s == animator::FROM {
                self.from.set(true)
            }
            if s == animator::TO {
                self.to.set(true)
            }
        }
        Some(v)
    }
    fn changed(&self, o: &Obj, s: Slot, _: &Value) {
        if s == a::PAUSED && self.running.get() {
            if o.flag(s) { self.playback.pause() } else { self.playback.resume(o.engine()) }
        }
    }
    fn complete(&self, o: &Obj) {
        if o.parent().is_some_and(|p| {
            p.is_class(&ANIMATION_GROUP)
                || p.is_class(&behavior::BEHAVIOR)
                || p.is_class(&controller::CONTROLLER)
                || p.ty().class.is_named("Transition")
        }) {
            self.managed.set(true);
        }
        if !self.managed.get() && self.requested.get().unwrap_or_else(|| self.on.borrow().is_some()) {
            self.start(o)
        }
    }
    fn leaving(&self, o: &Obj) {
        if o.is_class(&ANIMATOR) {
            crate::animator::cancel_wait(o);
        }
        self.playback.stop();
    }
    fn as_interceptor(&self) -> Option<&dyn Interceptor> {
        Some(self)
    }
}
impl Interceptor for Animation {
    fn is_source(&self) -> bool {
        true
    }
    fn attach(&self, _: &Obj, target: &Obj, s: Slot) {
        self.on.replace(Some((target.downgrade(), s)));
    }
    fn intercept(&self, _: &Obj, _: &Obj, _: Slot, _: &Value) -> bool {
        false
    }
}

pub(crate) fn ready(o: &Obj) {
    if state(o).running.get() {
        state(o).play(o, false)
    }
}
